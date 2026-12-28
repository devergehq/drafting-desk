//! A sign-in link reaches the program macOS says is the app, and no other.
//!
//! This program copies itself, signs the copy (with no certificate, so no key is used) and
//! gives it a named service in a temporary launchd job, removed at the end. The copy asks
//! whoever says hello for a link and writes down all it is sent. The requirement is the
//! tests' own where the link should arrive, and the real one where it should not: nothing
//! here can be signed as the real app.
//!
//! The copy, the job's file and its log are in a folder in the home folder and not in TMPDIR:
//! launchd gives a job no access to an external drive. A second process removes the folder and
//! the jobs once this one has ended, also when it was killed.

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("NOT CHECKED: the sign-in link. This test needs macOS.");
}

#[cfg(target_os = "macos")]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["receive", service, log, want] => mac::receive(service, log, want),
        ["keep", folder] => mac::keep(folder.as_ref()),
        ["wait-to-be-killed"] => mac::wait_to_be_killed(),
        // `cargo test -- --list` and filters: this file is one test.
        ["--list", ..] => println!("the_link_reaches_the_app_only: test"),
        _ => mac::checks(),
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::fd::AsFd;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use block2::{Block, RcBlock};
    use drafting_desk_server::link::{send_to, REQUIREMENT};

    type Obj = *mut c_void;

    extern "C" {
        static _xpc_type_dictionary: c_void;
        static _xpc_type_connection: c_void;
        fn xpc_connection_create_mach_service(name: *const c_char, queue: Obj, flags: u64) -> Obj;
        fn xpc_connection_set_event_handler(c: Obj, handler: &Block<dyn Fn(Obj)>);
        fn xpc_connection_resume(c: Obj);
        fn xpc_connection_send_message_with_reply(
            c: Obj,
            message: Obj,
            queue: Obj,
            handler: &Block<dyn Fn(Obj)>,
        );
        fn xpc_get_type(o: Obj) -> *const c_void;
        fn xpc_retain(o: Obj) -> Obj;
        fn xpc_dictionary_create(keys: *const c_void, values: *const c_void, n: usize) -> Obj;
        fn xpc_dictionary_set_string(o: Obj, key: *const c_char, value: *const c_char);
        fn xpc_copy_description(o: Obj) -> *const c_char;
        fn dispatch_main() -> !;
    }

    const LINK: &str = "http://drafting-desk.localhost:7000/#auth=THE-SECRET";
    const APP: &str = "drafting-desk.test.app";
    /// Followed by the process id of the test: `~/drafting-desk-test-link.<pid>`.
    const FOLDER: &str = "drafting-desk-test-link.";
    /// Names another program to use for launchctl. Set only by `a_killed_test_leaves_nothing`.
    const STAND_IN: &str = "DRAFTING_DESK_TEST_LAUNCHCTL";

    fn is(o: Obj, kind: &'static c_void) -> bool {
        unsafe { xpc_get_type(o) == std::ptr::from_ref(kind) }
    }

    /// Everything in a message, so a secret under any name is seen.
    fn note(log: &str, what: &str, m: Obj) {
        let all = unsafe { CStr::from_ptr(xpc_copy_description(m)) };
        let line = all.to_string_lossy().replace('\n', " ");
        write_down(log, &format!("{what} {line}"));
    }

    fn write_down(log: &str, line: &str) {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(log)
            .unwrap();
        // In one write, since handlers may run at the same time.
        f.write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    /// Hold the service and ask everyone who says hello for the ticket `want`, twice.
    pub fn receive(service: &str, log: &str, want: &str) -> ! {
        let (name, log) = (CString::new(service).unwrap(), log.to_string());
        let ready = log.clone();
        let want = CString::new(want).unwrap();
        unsafe {
            let l = xpc_connection_create_mach_service(name.as_ptr(), std::ptr::null_mut(), 1);
            let accept = RcBlock::new(move |peer: Obj| {
                if !is(peer, &_xpc_type_connection) {
                    std::process::exit(7);
                }
                let peer = xpc_retain(peer) as usize;
                let (log, want) = (log.clone(), want.clone());
                let start = Instant::now();
                let handler = RcBlock::new(move |m: Obj| {
                    if !is(m, &_xpc_type_dictionary) {
                        write_down(&log, &format!("closed {}", start.elapsed().as_millis()));
                        return;
                    }
                    note(&log, "hello", m);
                    for _ in 0..2 {
                        let ask = xpc_dictionary_create(std::ptr::null(), std::ptr::null(), 0);
                        xpc_dictionary_set_string(ask, c"want".as_ptr(), want.as_ptr());
                        let log = log.clone();
                        let answer = RcBlock::new(move |r: Obj| {
                            if is(r, &_xpc_type_dictionary) {
                                note(&log, "reply", r);
                            }
                        });
                        xpc_connection_send_message_with_reply(
                            peer as Obj,
                            ask,
                            std::ptr::null_mut(),
                            &answer,
                        );
                    }
                });
                xpc_connection_set_event_handler(peer as Obj, &handler);
                xpc_connection_resume(peer as Obj);
            });
            xpc_connection_set_event_handler(l, &accept);
            xpc_connection_resume(l);
            write_down(&ready, "ready");
            dispatch_main()
        }
    }

    fn domain() -> String {
        format!("gui/{}", unsafe { libc::getuid() })
    }

    fn launchctl() -> String {
        std::env::var(STAND_IN).unwrap_or("/bin/launchctl".into())
    }

    /// Whether launchd still knows the job.
    fn is_loaded(label: &str) -> bool {
        Command::new(launchctl())
            .args(["print", &format!("{}/{label}", domain())])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    fn end(label: &str) {
        let _ = Command::new(launchctl())
            .args(["bootout", &format!("{}/{label}", domain())])
            .output();
    }

    /// Until `done`. Whether it was: a minute only ends a test that hangs. macOS checks each
    /// new program before its first start, and that alone can take more than ten seconds.
    fn wait_for(done: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while !done() {
            if start.elapsed() > Duration::from_secs(60) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }

    /// The process id in the name of a folder that a test made. None for anything else, and for
    /// a link to a folder.
    fn made_by(folder: &Path) -> Option<i32> {
        let pid = folder.file_name()?.to_str()?.strip_prefix(FOLDER)?;
        let pid = pid
            .parse()
            .ok()
            .filter(|p: &i32| *p > 0 && p.to_string() == pid)?;
        let real = std::fs::symlink_metadata(folder).ok()?.is_dir();
        real.then_some(pid)
    }

    /// The folder and the jobs whose files are in it. The folder stays while a job does, so
    /// that a later run can still find the job.
    fn remove(folder: &Path) -> Result<(), String> {
        made_by(folder).ok_or(format!("not a folder of this test: {}", folder.display()))?;
        let labels: Vec<String> = std::fs::read_dir(folder)
            .map_err(|e| e.to_string())?
            .filter_map(|f| Some(f.ok()?.file_name().to_str()?.strip_suffix(".plist")?.into()))
            .collect();
        for label in &labels {
            end(label);
            if !wait_for(|| !is_loaded(label)) {
                return Err(format!("the job {label} does not end"));
            }
        }
        std::fs::remove_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))
    }

    /// Make the folder, say so, and remove it once the test has ended: the other end of the
    /// pipe closes then, however it ended. The programs of [`Folder::run`] hold it open, too.
    pub fn keep(folder: &Path) {
        // What killed tests have left, if this process was killed with them. A process id may
        // be another program's by now; then the folder waits for a later run.
        for old in std::fs::read_dir(folder.parent().unwrap()).unwrap() {
            let old = old.unwrap().path();
            let ended = |pid| unsafe { libc::kill(pid, 0) } != 0;
            if made_by(&old).is_some_and(ended) {
                if let Err(why) = remove(&old) {
                    eprintln!("left by an earlier run: {why}");
                }
            }
        }
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(folder)
            .unwrap();
        // Nobody may be there to read this any more. Then the next line ends at once.
        let _ = writeln!(std::io::stdout(), "made");
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        if let Err(why) = remove(folder) {
            let _ = writeln!(std::io::stderr(), "still there: {why}");
            std::process::exit(1);
        }
    }

    /// The folder for the jobs. Gone when dropped, and when this process is killed.
    struct Folder {
        path: PathBuf,
        keeper: Child,
    }

    impl Folder {
        fn new() -> Folder {
            let home = std::env::var_os("HOME").expect("HOME to be set");
            let home = PathBuf::from(home).canonicalize().unwrap();
            let path = home.join(format!("{FOLDER}{}", std::process::id()));
            let mut keeper = Command::new(std::env::current_exe().unwrap())
                .arg("keep")
                .arg(&path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                // A group of its own, so Ctrl-C ends the test and not the one that cleans up.
                .process_group(0)
                .spawn()
                .unwrap();
            let mut said = String::new();
            BufReader::new(keeper.stdout.take().unwrap())
                .read_line(&mut said)
                .unwrap();
            assert_eq!(said, "made\n", "no folder {}", path.display());
            Folder { path, keeper }
        }

        /// Run a program that works in the folder. It holds the helper's pipe as well: were
        /// the test killed now, `launchctl bootstrap` could still load a job, and the helper
        /// must not look for jobs before that.
        fn run(&self, program: &str, args: &[&str]) {
            let pipe = self.keeper.stdin.as_ref().unwrap().as_fd();
            let o = Command::new(program)
                .args(args)
                .stdin(pipe.try_clone_to_owned().unwrap())
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&o.stderr).into_owned();
            assert!(o.status.success(), "{program} {args:?}: {said}");
        }

        /// As at every end, and it has to have worked.
        fn close(mut self) {
            assert!(self.end(), "not removed: {}", self.path.display());
        }

        fn end(&mut self) -> bool {
            drop(self.keeper.stdin.take());
            self.keeper.wait().is_ok_and(|s| s.success()) && !self.path.exists()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            self.end();
        }
    }

    /// A temporary launchd job that owns the service. Gone when dropped, also after a panic.
    struct Job {
        label: String,
        log: PathBuf,
    }

    impl Job {
        fn new(folder: &Folder, name: &str, program: &Path, want: &str) -> Job {
            let dir = &folder.path;
            let label = format!("drafting-desk.test.{}.{name}", std::process::id());
            let (log, plist) = (
                dir.join(format!("{name}.log")),
                // Named after the job, so whoever finds the folder can end it.
                dir.join(format!("{label}.plist")),
            );
            let args: String = [
                program.to_str().unwrap(),
                "receive",
                &label,
                log.to_str().unwrap(),
                want,
            ]
            .iter()
            .map(|a| format!("<string>{a}</string>"))
            .collect();
            std::fs::write(
                &plist,
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array>{args}</array>
<key>MachServices</key><dict><key>{label}</key><true/></dict>
</dict></plist>"#
                ),
            )
            .unwrap();
            folder.run(
                &launchctl(),
                &["bootstrap", &domain(), plist.to_str().unwrap()],
            );
            let job = Job { label, log };
            // Running before anything is sent to it: how long it takes to start is no part of
            // what is tested.
            let target = format!("{}/{}", domain(), job.label);
            folder.run(&launchctl(), &["kickstart", &target]);
            assert!(
                wait_for(|| job.read().contains("ready")),
                "{target} does not start"
            );
            job
        }

        fn read(&self) -> String {
            std::fs::read_to_string(&self.log).unwrap_or_default()
        }

        /// What it was sent, once it has said hello and had time to be sent more.
        fn heard(&self) -> String {
            wait_for(|| self.read().contains("hello"));
            std::thread::sleep(Duration::from_millis(400));
            self.read().replacen("ready\n", "", 1)
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            end(&self.label);
        }
    }

    /// The program that the jobs run.
    fn make_app(folder: &Folder) -> PathBuf {
        let app = folder.path.join("app");
        std::fs::copy(std::env::current_exe().unwrap(), &app).unwrap();
        folder.run(
            "/usr/bin/codesign",
            &[
                "--force",
                "--sign",
                "-",
                "--identifier",
                APP,
                app.to_str().unwrap(),
            ],
        );
        app
    }

    /// A test with a folder and a job, for `a_killed_test_leaves_nothing`.
    pub fn wait_to_be_killed() {
        assert!(std::env::var_os(STAND_IN).is_some(), "not with real jobs");
        let folder = Folder::new();
        let _job = Job::new(&folder, "killed", Path::new("app"), "T1");
        // Also ends if the one that should kill it has ended.
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
    }

    /// In a home folder of its own and with a program that stands in for launchctl, so that
    /// nothing real can be left. A loaded job is a file in `jobs`. Loading goes on until the test
    /// has been killed: then the job is there only after the test has gone.
    fn a_killed_test_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::create_dir(at("home")).unwrap();
        std::fs::create_dir(at("jobs")).unwrap();
        std::fs::write(
            at("launchctl"),
            r#"#!/bin/sh
cd "$(dirname "$0")" || exit 1
case "$1" in
  bootstrap) : > loading; n=0
    while [ ! -e killed ] && [ $n -lt 1200 ]; do sleep 0.1; n=$((n+1)); done; : > "jobs/$(basename "$3" .plist)"; : > loaded ;;
  print) test -e "jobs/${2##*/}" ;;
  bootout) rm "jobs/${2##*/}" ;;
esac
"#,
        )
        .unwrap();
        let program = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(at("launchctl"), program).unwrap();
        let mut test = Command::new(std::env::current_exe().unwrap())
            .arg("wait-to-be-killed")
            .env("HOME", at("home"))
            .env(STAND_IN, at("launchctl"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let loading = wait_for(|| at("loading").exists());
        let early = !at("loaded").exists();
        test.kill().unwrap();
        test.wait().unwrap();
        std::fs::write(at("killed"), "").unwrap();
        assert!(loading && early, "not killed while the job was loading");
        assert!(wait_for(|| at("loaded").exists()), "the job was not loaded");
        let empty = |name: &str| std::fs::read_dir(at(name)).unwrap().next().is_none();
        assert!(wait_for(|| empty("jobs")), "the job is left");
        assert!(wait_for(|| empty("home")), "the folder is left");
        println!("ok  a killed test leaves no folder and no job (with a stand-in for launchctl)");
    }

    pub fn checks() {
        // First, before anything is put in the real home folder.
        a_killed_test_leaves_nothing();

        let folder = Folder::new();
        let app = make_app(&folder);
        let ours = format!("identifier \"{APP}\"");
        let send = |job: &Job, requirement: &str, seconds: u64| {
            let r = send_to(
                &job.label,
                requirement,
                Duration::from_secs(seconds),
                "T1",
                LINK,
            );
            if let Err(why) = &r {
                assert!(!why.contains("SECRET"), "{why}");
            }
            r
        };

        let job = Job::new(&folder, "app", &app, "T1");
        assert_eq!(send(&job, &ours, 3), Ok(()));
        let heard = job.heard();
        let (hello, rest) = heard.split_once('\n').unwrap();
        assert!(!hello.contains("SECRET"), "sent before the check: {hello}");
        assert!(hello.contains("T1") && hello.contains("drafting-desk"));
        assert_eq!(rest.matches("SECRET").count(), 1, "once: {heard}");
        println!("ok  the program that meets the requirement gets the link, once");
        // The app can hear that a connection closed before it gets the reply sent on it, and
        // the link is then lost. On a busy Mac that happened to 1 in 50, so the desk has to
        // keep it open for its whole time. Shown with one desk: a crowd big enough to lose
        // links jams the Mac.
        // It is the desk that closes, never the app. It does so after the time it is given:
        // 3 s here, to keep the test short, and `PATIENCE`, 5 s, in the real program.
        // Sent a second time, when macOS no longer has to start the app first.
        assert_eq!(send(&job, &ours, 3), Ok(()));
        let heard = job.heard();
        drop(job);
        let closed: u64 = heard
            .lines()
            .rev()
            .find_map(|l| l.strip_prefix("closed "))
            .expect("the connection to be closed at the end")
            .parse()
            .unwrap();
        assert!(closed > 1000, "closed after {closed} ms of 3000");
        println!("ok  the connection stays open after the reply");

        let job = Job::new(&folder, "other-ticket", &app, "T2");
        let why = send(&job, &ours, 2).unwrap_err();
        assert!(why.contains("did not answer"), "{why}");
        assert!(!job.heard().contains("SECRET"));
        drop(job);
        println!("ok  asking with another ticket gets nothing");

        let job = Job::new(&folder, "impostor", &app, "T1");
        let why = send(&job, REQUIREMENT, 5).unwrap_err();
        assert!(why.contains("not the Millryte app"), "{why}");
        let heard = job.heard();
        assert!(heard.contains("hello") && !heard.contains("SECRET"));
        drop(job);
        println!("ok  a program that is not the app gets nothing under the real requirement");

        let why = send_to(
            "drafting-desk.test.nobody",
            &ours,
            Duration::from_secs(5),
            "T1",
            LINK,
        )
        .unwrap_err();
        assert!(why.contains("is not there"), "{why}");
        let why = send_to(
            "drafting-desk.test.nobody",
            "not a requirement (",
            Duration::from_secs(5),
            "T1",
            LINK,
        )
        .unwrap_err();
        assert!(why.contains("requirement"), "{why}");
        println!("ok  no service, or a requirement macOS cannot read, sends nothing");
        folder.close();
    }
}
