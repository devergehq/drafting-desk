//! Commands of agents on several Macs. The test plays Millryte, by the examples of the agreement
//! between two Macs: a folder of its own for each call, with the files in it as contents, the
//! caller in `MILLRYTE_CALLER`, and SIGTERM when nobody listens any more. What only the real one
//! can show is the way there and back over the link.

mod common;

use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::Instant;

use common::*;
use drafting_desk_store::schema::{version_at, SCHEMA_VERSION};
use drafting_desk_store::{DeveloperMessage, Store};
use serde_json::{json, Value};

const TOWER: &str = "c01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01d";
const LAPTOP: &str = "3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

fn mac_json(h: &Home, text: &str) {
    std::fs::create_dir_all(h.path(".millryte")).unwrap();
    std::fs::write(h.path(".millryte/mac.json"), text).unwrap();
}

fn has_the_records(h: &Home, id: &str, name: &str) {
    let v = json!({"format": 1, "role": "records", "id": id, "name": name, "new_field": 7,
        "macs": [{"id": LAPTOP, "name": "Laptop", "sign_off": false}]});
    mac_json(h, &v.to_string());
}

/// The object for a call of this number from the laptop.
fn caller(number: u32) -> Value {
    json!({"format": 1, "mac": LAPTOP, "mac_name": "Laptop", "here": false, "project": "bakery",
        "workspace": "9f2c1a7b", "session": "5f0e1d2c-0000-4000-8000-000000000001",
        "agent": {"floor": null, "rulebook": null}, "sign_off": false,
        "call": format!("{number:032x}"), "lost": []})
}

/// A call from the laptop, in a folder of its own that holds only what the agent sent.
struct Call {
    folder: PathBuf,
    command: Command,
}

impl Call {
    fn new(h: &Home, who: &Value, files: &[(&str, &[u8])], args: &[&str]) -> Call {
        let folder = h.path(&format!("call-{}", who["call"].as_str().unwrap()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut command = h.desk();
        for (name, body) in files {
            std::fs::write(folder.join(name), body).unwrap();
        }
        let at = |a: &&str| a.replace("CALL", folder.to_str().unwrap());
        command
            .args(args.iter().map(at))
            .current_dir(&folder)
            .env("MILLRYTE_CALLER", who.to_string());
        Call { folder, command }
    }
    fn run(mut self) -> (Output, PathBuf) {
        (self.command.output().unwrap(), self.folder)
    }
}

/// Run it for the laptop, and expect it to work.
fn laptop(h: &Home, number: u32, files: &[(&str, &[u8])], args: &[&str]) -> Value {
    let (o, folder) = Call::new(h, &caller(number), files, args).run();
    // Millryte deletes what came in when the tool has ended.
    std::fs::remove_dir_all(folder).unwrap();
    said(&o)
}

fn said(o: &Output) -> Value {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).unwrap()
}

fn refused(o: &Output, code: i32, why: &str) {
    let e = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(code), "{e}");
    assert!(e.contains(why), "{e} does not say {why}");
    assert!(o.stdout.is_empty());
}

fn write(h: &Home, body: &str) -> i64 {
    let m = DeveloperMessage::Say {
        section: "board".into(),
        reference: None,
        body: body.into(),
    };
    let mut s = Store::open(&h.db).unwrap();
    s.developer_says(&h.slug, m).unwrap()
}

fn ids(v: &Value) -> Vec<i64> {
    let all = v["messages"].as_array().unwrap();
    all.iter().map(|m| m["id"].as_i64().unwrap()).collect()
}

#[test]
fn a_mac_without_the_records_opens_no_store_and_makes_none() {
    let h = Home::new();
    let joined = json!({"format": 1, "role": "joined", "id": LAPTOP, "name": "Laptop",
        "records": {"id": TOWER, "name": "Tower"}, "macs": []});
    let mut no_records = joined.clone();
    no_records.as_object_mut().unwrap().remove("records");
    let before = std::fs::read(&h.db).unwrap();
    for (text, why) in [
        (joined.to_string(), "The records are on Tower"),
        (no_records.to_string(), "cannot be used"),
        ("{ half".into(), "cannot be used"),
        (String::new(), "cannot be used"),
        (r#"{"format":2,"role":"records"}"#.into(), "its format is 2"),
        (
            r#"{"format":1,"role":"new"}"#.into(),
            "its role is not known",
        ),
        (r#"{"format":1,"role":"records"}"#.into(), "cannot be used"),
    ] {
        mac_json(&h, &text);
        refused(
            &h.desk().args(["session", "list"]).output().unwrap(),
            78,
            why,
        );
        let o = h
            .desk()
            .env_remove("DRAFTING_DESK_DB")
            .args(["session", "list"])
            .output();
        refused(&o.unwrap(), 78, why);
        assert!(
            !h.path(".drafting-desk").exists(),
            "it made a store: {text}"
        );
        let o = h
            .desk()
            .args(["serve", "--port", "0", "--no-open"])
            .output();
        refused(&o.unwrap(), 78, why);
        // By its caller it is no other Mac's: the role of this one still counts.
        let (o, _) = Call::new(&h, &caller(1), &[], &["session", "list"]).run();
        refused(&o, 78, why);
        let mut s = Served::start(&h, r#","changes":true"#);
        assert_eq!(ended(&mut s.child, 10 * SEC).code(), Some(78));
    }
    assert_eq!(std::fs::read(&h.db).unwrap(), before);

    // Checking an export opens no store, so it runs there. So does a copy in safe mode.
    mac_json(&h, &joined.to_string());
    let o = h
        .desk()
        .args(["verify", "."])
        .current_dir(h.dir.path())
        .output()
        .unwrap();
    assert_ne!(o.status.code(), Some(78));
    said(
        &h.desk()
            .args(["session", "list"])
            .env("MILLRYTE_SAFE_MODE", "1")
            .output()
            .unwrap(),
    );
}

#[test]
fn a_mac_json_that_leads_nowhere_is_not_taken_for_none() {
    let h = Home::new();
    std::fs::create_dir_all(h.path(".millryte")).unwrap();
    std::os::unix::fs::symlink("gone", h.path(".millryte/mac.json")).unwrap();
    refused(
        &h.desk().args(["session", "list"]).output().unwrap(),
        78,
        "cannot be used",
    );
}

#[test]
fn a_caller_that_is_not_understood_is_refused_before_the_store_is_opened() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let no_store = h.path("none.db");
    let mut no_mac = caller(1);
    no_mac.as_object_mut().unwrap().remove("mac");
    for bad in ["", "{", "[]", r#"{"format":2}"#, &no_mac.to_string()] {
        for args in [
            &["session", "list"][..],
            &["verify", "."],
            &["serve", "--no-open"],
        ] {
            let mut c = h.desk();
            c.env("MILLRYTE_CALLER", bad)
                .env("DRAFTING_DESK_DB", &no_store);
            refused(
                &c.args(args).output().unwrap(),
                78,
                "MILLRYTE_CALLER cannot be used",
            );
        }
    }
    assert!(!no_store.exists());
}

#[test]
fn the_object_says_who_it_is_and_the_folder_only_without_it() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let folder = h.path(".allele/sessions/pantry/1a2b3c4d/deep");
    std::fs::create_dir_all(&folder).unwrap();
    let add = |c: &mut Command| {
        c.args([
            "entry",
            "add",
            "--session",
            &h.slug,
            "--section",
            "backend",
            "--text",
            "x",
        ])
        .env("CLAUDE_CODE_SESSION_ID", "from-the-environment")
        .current_dir(&folder);
        said(&c.output().unwrap())["ref"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let without = add(&mut h.desk());
    let with = add(h.desk().env("MILLRYTE_CALLER", caller(1).to_string()));
    let mut person = caller(2);
    for k in ["project", "workspace", "session"] {
        person[k] = Value::Null;
    }
    let nobody = add(h.desk().env("MILLRYTE_CALLER", person.to_string()));
    let v = said(
        &h.desk()
            .args(["session", "desk", &h.slug])
            .output()
            .unwrap(),
    );
    let w = &v["writers"];
    assert_eq!(
        w[&without],
        json!({"mac": TOWER, "mac_name": "Tower", "project": "pantry", "workspace": "1a2b3c4d", "session": "from-the-environment"})
    );
    assert_eq!(
        w[&with],
        json!({"mac": LAPTOP, "mac_name": "Laptop", "project": "bakery", "workspace": "9f2c1a7b", "session": "5f0e1d2c-0000-4000-8000-000000000001"})
    );
    assert_eq!(w[&nobody], json!({"mac": LAPTOP, "mac_name": "Laptop"}));
    // The session was made before there were several Macs.
    assert_eq!(w["session"], json!({"mac": TOWER, "mac_name": "Tower"}));
}

/// Requirements, a question, a proposal, drawings, pictures and an export, all from the laptop.
#[test]
fn an_agent_on_another_mac_runs_a_whole_session() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let new = laptop(
        &h,
        1,
        &[("t.md", b"The ovens.")],
        &[
            "session",
            "new",
            "--title=Oven times",
            "--source-file=CALL/t.md",
        ],
    );
    let slug = new["slug"].as_str().unwrap().to_string();
    let on = format!("--session={slug}");
    let on = on.as_str();
    laptop(
        &h,
        2,
        &[],
        &[
            "req",
            "add",
            on,
            "--kind=story",
            "--origin=agent",
            "--text=Bread at seven",
        ],
    );
    laptop(
        &h,
        3,
        &[],
        &[
            "point",
            "add",
            on,
            "--section=backend",
            "--title=Clock",
            "--question=Which clock?",
            "--option=A: Wall",
            "--option=B: Oven",
        ],
    );
    laptop(
        &h,
        4,
        &[],
        &[
            "say",
            on,
            "--proposal=Two ovens",
            "--",
            "One is not enough.",
        ],
    );
    laptop(
        &h,
        5,
        &[
            ("s.mmd", b"flowchart LR\n  a --> b"),
            ("s.md", b"The way of a loaf."),
        ],
        &[
            "sheet",
            "add",
            on,
            "--kind=workflow",
            "--title=Loaf",
            "--mermaid-file=CALL/s.mmd",
            "--body-file=CALL/s.md",
            "--req=R-1",
        ],
    );
    laptop(
        &h,
        6,
        &[("f.png", PNG)],
        &[
            "figure",
            "add",
            on,
            "--section=frontend",
            "--title=Screen",
            "--png=CALL/f.png",
        ],
    );
    laptop(&h, 7, &[], &["activity", on, "--", "Drawing"]);

    // The files are gone, and what was in them is there.
    let s = Store::open(&h.db).unwrap();
    assert_eq!(s.figure_png(&slug, "F-1").unwrap(), PNG);
    let sheet = &s.package(&slug).unwrap().sheets[0];
    assert_eq!(
        (sheet.mermaid.as_str(), sheet.body.as_str()),
        ("flowchart LR\n  a --> b", "The way of a loaf.")
    );
    let v = laptop(&h, 8, &[], &["session", "desk", "--", &slug]);
    for r in ["session", "R-1", "Q-1", "S-1", "F-1", "M-1"] {
        assert_eq!(v["writers"][r]["mac_name"], "Laptop", "{r}");
        assert_eq!(v["writers"][r]["workspace"], "9f2c1a7b", "{r}");
    }
    assert_eq!(v["activity"]["said_by"]["mac_name"], "Laptop");

    // An export comes out in the folder of the call, and in no other place.
    for (n, repo) in [(9, &["--repo=CALL"][..]), (10, &[])] {
        let mut args = vec!["export", on];
        args.extend(repo);
        let (o, folder) = Call::new(&h, &caller(n), &[], &args).run();
        said(&o);
        assert!(folder
            .join("docs/desk")
            .join(&slug)
            .join("package.json")
            .is_file());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }
}

#[test]
fn a_path_outside_the_folder_of_the_call_is_neither_read_nor_written() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let secret = h.path("secret.md");
    std::fs::write(&secret, PNG).unwrap();
    std::fs::create_dir_all(h.path("elsewhere/area")).unwrap();
    std::fs::write(h.path("elsewhere/area/linear-links.jsonl"), "{}").unwrap();
    let at = |name: &str| h.path(name).display().to_string();
    let s = format!("--session={}", h.slug);
    let mut store = Store::open(&h.db).unwrap();
    store.create_project("p", "P", "", "").unwrap();
    let before = store.counts().unwrap();
    let tries: Vec<Vec<String>> = vec![
        vec![
            "say".into(),
            s.clone(),
            format!("--body-file={}", at("secret.md")),
        ],
        vec!["say".into(), s.clone(), "--body-file=../secret.md".into()],
        vec!["say".into(), s.clone(), "--body-file=link.md".into()],
        vec![
            "import".into(),
            s.clone(),
            format!("--file={}", at("secret.md")),
        ],
        vec![
            "figure".into(),
            "add".into(),
            s.clone(),
            "--section=frontend".into(),
            "--title=x".into(),
            format!("--png={}", at("secret.md")),
        ],
        vec![
            "linear".into(),
            "import".into(),
            "--project=p".into(),
            format!("--dir={}", at("elsewhere")),
        ],
        vec![
            "linear".into(),
            "refresh".into(),
            "--project=p".into(),
            format!("--file={}", at("secret.md")),
        ],
        vec![
            "export".into(),
            s.clone(),
            format!("--repo={}", at("elsewhere")),
        ],
    ];
    for (n, args) in tries.iter().enumerate() {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let call = Call::new(&h, &caller(n as u32), &[], &args);
        std::os::unix::fs::symlink(&secret, call.folder.join("link.md")).unwrap();
        refused(&call.run().0, 1, "outside the folder of this call");
    }
    assert_eq!(Store::open(&h.db).unwrap().counts().unwrap(), before);
    assert!(!h.path("elsewhere/docs").exists());
    // On this Mac itself a path is a path.
    said(
        &h.desk()
            .args(["say", &s, "--body-file"])
            .arg(h.path("elsewhere/area/linear-links.jsonl"))
            .output()
            .unwrap(),
    );
}

#[test]
fn what_would_use_the_other_macs_folders_or_screen_is_refused() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    for args in [
        &["linear", "refresh", "--project=p"][..],
        &["linear", "refresh", "--project=p", "--out=CALL"],
        &["serve", "--no-open"],
    ] {
        refused(
            &Call::new(&h, &caller(1), &[], args).run().0,
            1,
            "nother Mac",
        );
    }
    assert!(!h.path("linear").exists());
}

/// A program that waits. It is killed when its test fails, or it would go on for ever, take the next
/// message and keep the test's output open.
struct Waits(Option<Child>);

impl Waits {
    fn output(mut self) -> Output {
        let c = self.0.take().unwrap();
        let id = c.id() as i32;
        let (done, over) = std::sync::mpsc::channel::<()>();
        // Not for ever, should it never end.
        std::thread::spawn(move || {
            if over.recv_timeout(60 * SEC) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                unsafe { libc::kill(id, libc::SIGKILL) };
            }
        });
        let o = c.wait_with_output().unwrap();
        drop(done);
        o
    }
}

impl std::ops::Deref for Waits {
    type Target = Child;
    fn deref(&self) -> &Child {
        self.0.as_ref().unwrap()
    }
}

impl std::ops::DerefMut for Waits {
    fn deref_mut(&mut self) -> &mut Child {
        self.0.as_mut().unwrap()
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        if let Some(c) = &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn wait(h: &Home, who: &Value) -> Waits {
    let mut c = Call::new(
        h,
        who,
        &[],
        &["inbox", &format!("--session={}", h.slug), "--wait"],
    )
    .command;
    Waits(Some(spawn(c.stdout(Stdio::piped()).stderr(Stdio::piped()))))
}

fn listeners(h: &Home) -> Vec<String> {
    let a = Store::open(&h.db).unwrap().desk(&h.slug).unwrap().activity;
    assert_eq!(a.listening, !a.listeners.is_empty());
    a.listeners.into_iter().map(|w| w.mac_name).collect()
}

#[test]
fn listening_is_shown_while_the_command_runs_and_no_longer() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    assert!(listeners(&h).is_empty());
    let mut c = wait(&h, &caller(1));
    assert!(soon(10 * SEC, || listeners(&h) == ["Laptop"]));
    // Nobody listens there any more.
    let start = Instant::now();
    unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
    assert_eq!(ended(&mut c, 5 * SEC).code(), Some(143));
    assert!(
        listeners(&h).is_empty(),
        "still listening after {:?}",
        start.elapsed()
    );

    // It ends by itself with a message, and then it does not listen either.
    let c = wait(&h, &caller(2));
    assert!(soon(10 * SEC, || listeners(&h) == ["Laptop"]));
    let m = write(&h, "Good");
    let o = c.output();
    assert_eq!(ids(&said(&o)), [m]);
    assert!(listeners(&h).is_empty());
}

#[test]
fn a_command_that_waits_ends_in_time_also_while_the_store_is_busy() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let mut c = wait(&h, &caller(1));
    assert!(soon(10 * SEC, || listeners(&h) == ["Laptop"]));
    let busy = h.raw();
    busy.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::thread::sleep(SEC);
    unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
    ended(&mut c, 5 * SEC);
}

#[test]
fn a_message_reaches_a_waiting_agent_once_and_again_only_if_it_was_lost() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let c = wait(&h, &caller(1));
    assert!(soon(10 * SEC, || listeners(&h) == ["Laptop"]));
    let m = write(&h, "Good");
    assert_eq!(ids(&said(&c.output())), [m]);
    let session = format!("--session={}", h.slug);
    let ask = |number: u32, lost: &[u32], args: &[&str]| {
        let mut who = caller(number);
        who["lost"] = lost.iter().map(|n| format!("{n:032x}")).collect();
        let args = [&["inbox", &session][..], args].concat();
        said(&Call::new(&h, &who, &[], &args).run().0)
    };
    // The first answer arrived.
    assert!(ids(&ask(2, &[], &[])).is_empty());
    // It did not: it comes again, also to one that waits, and then not a third time.
    assert_eq!(ids(&ask(3, &[1], &["--wait", "--timeout=20"])), [m]);
    let v = ask(4, &[1], &["--wait", "--timeout=2"]);
    assert_eq!((ids(&v).len(), &v["timed_out"]), (0, &json!(true)));
}

/// The records move to another Mac while it waits. It must not take what is written here afterwards.
#[test]
fn a_command_that_waits_ends_when_the_records_have_moved() {
    // By hand, and under the lock of Millryte's launcher: two ways to wait.
    for locked in [false, true] {
        let h = Home::new();
        has_the_records(&h, TOWER, "Tower");
        let session = format!("--session={}", h.slug);
        let mut c = h.desk();
        c.args(["inbox", &session, "--wait"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let journal = json!({"format": 1, "state": "none", "owner": "app", "swaps": 4,
            "stores": [{"tool": "drafting-desk", "from": 9, "to": 10}]});
        std::fs::write(h.path(".millryte/journal.json"), journal.to_string()).unwrap();
        let lock = std::fs::File::create(h.path(".millryte/lock")).unwrap();
        if locked {
            let fd = lock.as_raw_fd();
            assert_eq!(unsafe { libc::flock(fd, libc::LOCK_SH | libc::LOCK_NB) }, 0);
            c.env("MILLRYTE_LOCK_FD", fd.to_string())
                .env("MILLRYTE_SWAPS", "4");
            unsafe {
                c.pre_exec(move || {
                    libc::fcntl(fd, libc::F_SETFD, 0);
                    Ok(())
                });
            }
        }
        let c = Waits(Some(spawn(&mut c)));
        drop(lock);
        assert!(soon(10 * SEC, || listeners(&h) == ["Tower"]));
        if locked {
            // Between two looks it lets go of the store, which it does only if it took the lock over.
            let shm = h.path("copy.db-shm");
            assert!(soon(10 * SEC, || !shm.exists()), "it has no lock");
        }
        let joined = json!({"format": 1, "role": "joined", "id": TOWER, "name": "Tower",
            "records": {"id": LAPTOP, "name": "Laptop"}, "macs": []});
        mac_json(&h, &joined.to_string());
        // Longer than two looks.
        std::thread::sleep(2 * SEC);
        write(&h, "Good");
        refused(&c.output(), 78, "The records are on Laptop");
        assert_eq!(Store::open(&h.db).unwrap().unread(&h.slug).unwrap(), 1);
    }
}

/// An upgrade lands before the lost messages are given out. An end with 0 would tell Millryte that
/// they were, and they would never come again.
#[test]
fn a_look_that_meets_an_upgrade_still_owes_what_was_lost() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let m = write(&h, "Good");
    let session = format!("--session={}", h.slug);
    let look = |number: u32, wait: &[&str]| {
        let mut who = caller(number);
        who["lost"] = json!([format!("{:032x}", 1)]);
        let args = [&["inbox", &session][..], wait].concat();
        let mut c = Call::new(&h, &who, &[], &args).command;
        Waits(Some(spawn(c.stdout(Stdio::piped()).stderr(Stdio::piped()))))
    };
    assert_eq!(ids(&laptop(&h, 1, &[], &["inbox", &session])), [m]);
    for (number, wait) in [(2, &["--wait"][..]), (3, &[])] {
        let upgrade = h.raw();
        upgrade.execute_batch("BEGIN IMMEDIATE").unwrap();
        upgrade
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        // It has opened the store as it was, and waits to write.
        let mut c = look(number, wait);
        std::thread::sleep(2 * SEC);
        assert!(c.try_wait().unwrap().is_none(), "it ended too early");
        upgrade.execute_batch("COMMIT").unwrap();
        let o = c.output();
        assert_eq!(o.status.code(), Some(75), "{o:?}");
        assert!(o.stdout.is_empty());
        let back = h.raw();
        back.pragma_update(None, "user_version", SCHEMA_VERSION)
            .unwrap();
    }
    assert_eq!(ids(&said(&look(4, &[]).output())), [m]);
}

#[test]
fn an_agent_is_told_that_a_message_is_no_approval() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let mut s = Store::open(&h.db).unwrap();
    let who = drafting_desk_store::Caller::read(&caller(1).to_string()).unwrap();
    s.work_for(Some(&who), true).unwrap();
    let m = DeveloperMessage::Say {
        section: "board".into(),
        reference: None,
        body: "Yes, do it".into(),
    };
    s.developer_says(&h.slug, m).unwrap();
    let v = said(
        &h.desk()
            .args(["inbox", "--session", &h.slug])
            .output()
            .unwrap(),
    );
    let m = &v["messages"][0];
    assert_eq!(
        (&m["mac_name"], &m["approval"]),
        (&json!("Laptop"), &json!(false))
    );
    assert!(m["next"].as_str().unwrap().contains("no approval"), "{m}");
}

#[test]
fn a_page_server_notes_the_mac_of_the_old_rows_before_anybody_uses_it() {
    let h = Home::new();
    let shown = |more: &str| {
        let mut s = Served::start(&h, &format!(r#","changes":true{more}"#));
        let v = s.health();
        s.child.stdin.take();
        ended(&mut s.child, 10 * SEC);
        v
    };
    let v = shown("");
    assert!(v.get("old_rows_mac").is_none(), "{v}");
    for (id, name) in [
        (TOWER, "Tower"),
        (LAPTOP, "Laptop"),
        (&"e".repeat(64), "Third"),
    ] {
        has_the_records(&h, id, name);
        let mac = json!({"id": id, "name": name});
        assert_eq!(shown(&format!(r#","mac":{mac}"#))["old_rows_mac"], TOWER);
        // One that is older than the start line's new field has `mac.json`.
        assert_eq!(shown("")["old_rows_mac"], TOWER);
    }
    let v = said(
        &h.desk()
            .args(["session", "show", &h.slug])
            .output()
            .unwrap(),
    );
    assert_eq!(v["writers"]["session"]["mac_name"], "Tower");
}

#[test]
fn a_start_line_with_a_mac_that_is_not_understood_is_refused() {
    let h = Home::new();
    let mut s = Served::start(&h, r#","changes":true,"mac":{"id":"short"}"#);
    assert_eq!(ended(&mut s.child, 10 * SEC).code(), Some(64));
}

/// On a Mac that never joined another one, a command answers as it always did and notes nothing.
#[test]
fn without_a_mac_json_nothing_is_noted_whatever_the_folder_says() {
    let h = Home::new();
    let folder = h.path(".allele/sessions/pantry/1a2b3c4d");
    std::fs::create_dir_all(&folder).unwrap();
    let desk = |args: &[&str]| {
        let mut c = h.desk();
        c.args(args)
            .current_dir(&folder)
            .env("ALLELE_SESSION_ID", "x");
        said(&c.output().unwrap())
    };
    desk(&["say", "--session", &h.slug, "Hello"]);
    write(&h, "Good");
    let v = desk(&["inbox", "--session", &h.slug, "--wait"]);
    let keys: Vec<&String> = v["messages"][0].as_object().unwrap().keys().collect();
    assert!(
        !keys.iter().any(|k| *k == "mac_name" || *k == "approval"),
        "{keys:?}"
    );
    for show in ["show", "desk"] {
        assert!(desk(&["session", show, &h.slug]).get("writers").is_none());
    }
    for t in [
        "macs",
        "old_rows_mac",
        "agents",
        "written",
        "reads_by_call",
        "listeners",
    ] {
        let sql = format!("SELECT count(*) FROM {t}");
        let n: i64 = h.raw().query_row(&sql, [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "{t}");
    }
    assert!(!Path::new(&h.path(".millryte")).exists());
    assert_eq!(
        version_at(&h.db).unwrap(),
        Some(drafting_desk_store::schema::SCHEMA_VERSION)
    );
}

/// What an id may not look like.
fn bad_ids() -> [String; 6] {
    [
        "x".into(),
        "".into(),
        "a".repeat(63),
        "a".repeat(65),
        TOWER.to_uppercase(),
        format!("{}g", "a".repeat(63)),
    ]
}

#[test]
fn an_id_of_another_form_is_refused_in_each_of_the_three_places() {
    let h = Home::new();
    let list = |c: &mut Command| c.args(["session", "list"]).output().unwrap();
    for id in bad_ids() {
        has_the_records(&h, &id, "Tower");
        refused(&list(&mut h.desk()), 78, "is not the key of a Mac");
        has_the_records(&h, TOWER, "Tower");
        let mut who = caller(1);
        who["mac"] = json!(id);
        refused(
            &list(h.desk().env("MILLRYTE_CALLER", who.to_string())),
            78,
            "is not the key of a Mac",
        );
        let mac = json!({"id": id, "name": "Tower"});
        let mut s = Served::start(&h, &format!(r#","changes":true,"mac":{mac}"#));
        assert_eq!(ended(&mut s.child, 10 * SEC).code(), Some(64), "{id}");
    }
}

#[test]
fn here_is_true_for_the_mac_in_mac_json_and_for_no_other() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let say = |here: bool, mac: &str, safe: bool| {
        let mut who = caller(1);
        who["here"] = json!(here);
        who["mac"] = json!(mac);
        let mut c = h.desk();
        c.env("MILLRYTE_CALLER", who.to_string())
            .current_dir(h.dir.path());
        if safe {
            c.env("MILLRYTE_SAFE_MODE", "1");
        }
        c.args(["say", "--session", &h.slug, "Hello"])
            .output()
            .unwrap()
    };
    let before = std::fs::read(&h.db).unwrap();
    refused(&say(true, LAPTOP, false), 78, "true for another Mac");
    refused(&say(false, TOWER, false), 78, "false for this Mac");
    assert_eq!(std::fs::read(&h.db).unwrap(), before);
    assert!(Store::open(&h.db)
        .unwrap()
        .old_rows_mac()
        .unwrap()
        .is_none());
    said(&say(true, TOWER, false));
    said(&say(false, LAPTOP, false));
    for (here, mac) in [
        (true, TOWER),
        (false, LAPTOP),
        (true, LAPTOP),
        (false, TOWER),
    ] {
        said(&say(here, mac, true));
    }
}

#[test]
fn the_newest_name_of_this_mac_is_the_one_in_mac_json() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let mac = json!({"id": TOWER, "name": "Tower"});
    let s = Served::start(&h, &format!(r#","changes":true,"mac":{mac}"#));
    assert_eq!(s.health()["old_rows_mac"], TOWER);
    has_the_records(&h, TOWER, "Attic");
    let name = || {
        let v = said(
            &h.desk()
                .args(["session", "show", &h.slug])
                .output()
                .unwrap(),
        );
        v["writers"]["session"]["mac_name"].clone()
    };
    assert_eq!(name(), "Attic");
    // The server still has the old name in its start line, and notes this Mac again here.
    let mut s = s;
    s.say(r#"{"changes":false}"#);
    assert!(soon(10 * SEC, || s.health()["changes"] == false));
    s.say(r#"{"changes":true}"#);
    assert!(soon(10 * SEC, || s.health()["changes"] == true));
    assert_eq!(name(), "Attic");
    // The launcher may still say the old one.
    let mut who = caller(1);
    who["here"] = json!(true);
    who["mac"] = json!(TOWER);
    who["mac_name"] = json!("Tower");
    let mut c = h.desk();
    c.args(["session", "show", &h.slug])
        .env("MILLRYTE_CALLER", who.to_string());
    let v = said(&c.output().unwrap());
    assert_eq!(v["writers"]["session"]["mac_name"], "Attic");
}

/// How a copy is checked before the records move to a Mac, which is still a joined one then.
#[test]
fn a_copy_is_checked_in_safe_mode_and_stays_as_it_was() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    said(&h.desk().args(["session", "list"]).output().unwrap());
    let joined = json!({"format": 1, "role": "joined", "id": LAPTOP, "name": "Laptop", "records": {"id": TOWER, "name": "Tower"}});
    mac_json(&h, &joined.to_string());
    let folder = h.path("copy");
    std::fs::create_dir(&folder).unwrap();
    std::fs::copy(&h.db, folder.join("desk.db")).unwrap();
    let files = || -> Vec<(PathBuf, Vec<u8>)> {
        let all = std::fs::read_dir(&folder)
            .unwrap()
            .map(|f| f.unwrap().path());
        let mut all: Vec<_> = all
            .map(|p| (p.clone(), std::fs::read(p).unwrap()))
            .collect();
        all.sort();
        all
    };
    let before = files();
    let mac = json!({"id": LAPTOP, "name": "Laptop"});
    let mut c = h.desk();
    c.env("DRAFTING_DESK_DB", folder.join("desk.db"))
        .env("MILLRYTE_SAFE_MODE", "1");
    let mut s = Served::with(c, &format!(r#","changes":false,"mac":{mac}"#));
    assert_eq!(s.health()["old_rows_mac"], TOWER);
    s.child.stdin.take();
    assert_eq!(ended(&mut s.child, 10 * SEC).code(), Some(0));
    assert!(files() == before, "the copy was changed");
    assert!(!h.path(".drafting-desk").exists());
}

#[test]
fn while_changes_are_off_no_mac_is_noted_and_then_it_is() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let mut s = Served::start(&h, r#","changes":false"#);
    assert_eq!(s.health()["old_rows_mac"], Value::Null);
    s.say(r#"{"changes":true}"#);
    assert!(soon(10 * SEC, || s.health()["old_rows_mac"] == TOWER));
}

#[test]
fn a_start_line_that_names_another_mac_than_mac_json_is_refused() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let mac = json!({"id": LAPTOP, "name": "Laptop"});
    let before = std::fs::read(&h.db).unwrap();
    for changes in [true, false] {
        for db in [h.db.clone(), h.path("none/desk.db")] {
            let mut c = h.desk();
            c.env("DRAFTING_DESK_DB", &db);
            let mut s = Served::with(c, &format!(r#","changes":{changes},"mac":{mac}"#));
            assert_eq!(ended(&mut s.child, 10 * SEC).code(), Some(78), "{changes}");
        }
    }
    assert!(std::fs::read(&h.db).unwrap() == before);
    assert!(!h.path("none").exists());
}

#[test]
fn a_server_that_finds_another_id_in_mac_json_later_answers_nothing() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let mac = json!({"id": TOWER, "name": "Tower"});
    let s = Served::start(&h, &format!(r#","changes":true,"mac":{mac}"#));
    let get = |path: &str| ask(s.at[0], "GET", path, &[("Host", &s.own)], "").status;
    assert_eq!((get("/health"), get("/api/sessions")), (200, 200));
    has_the_records(&h, LAPTOP, "Laptop");
    assert_eq!((get("/health"), get("/api/sessions")), (503, 503));
    has_the_records(&h, TOWER, "Tower");
    assert_eq!(get("/health"), 200);
}

// -- the agent tools, which are a second way in ------------------------------------

/// Call one of the agent tools as Millryte does: a program for this call alone.
fn tool(mut c: Command, name: &str, given: Value) -> Result<Value, String> {
    use std::io::Write;
    let asked = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": given}});
    c.arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = spawn(&mut c);
    writeln!(child.stdin.take().unwrap(), "{asked}").unwrap();
    let o = child.wait_with_output().unwrap();
    assert!(
        o.status.success(),
        "a tool answers, and does not end with a code"
    );
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let text = v["result"]["content"][0]["text"].as_str().unwrap();
    match v["result"]["isError"].as_bool().unwrap() {
        true => Err(text.into()),
        false => Ok(serde_json::from_str(text).unwrap()),
    }
}

fn from_the_laptop(h: &Home, who: &Value, name: &str, given: Value) -> Result<Value, String> {
    tool(Call::new(h, who, &[], &[]).command, name, given)
}

const TOOLS: [&str; 8] = [
    "drafting_find",
    "drafting_start",
    "drafting_read",
    "drafting_add",
    "drafting_change",
    "drafting_say",
    "drafting_inbox",
    "drafting_export",
];

/// Something each tool takes.
fn given(h: &Home, name: &str) -> Value {
    let s = &h.slug;
    match name {
        "drafting_find" => json!({}),
        "drafting_start" => json!({"title": "New", "source": "x"}),
        "drafting_add" => json!({"session": s, "notes": [{"section": "today", "text": "Bread"}]}),
        "drafting_change" => json!({"session": s, "pull_request": "https://example.com/pull/1"}),
        "drafting_say" => json!({"session": s, "body": "Hello"}),
        "drafting_export" => json!({"session": s, "repo": h.path("repo")}),
        _ => json!({"session": s}),
    }
}

#[test]
fn an_agent_tool_opens_no_store_where_a_command_opens_none() {
    let h = Home::new();
    let joined = json!({"format": 1, "role": "joined", "id": LAPTOP, "name": "Laptop",
        "records": {"id": TOWER, "name": "Tower"}});
    let before = std::fs::read(&h.db).unwrap();
    for (text, why) in [
        (joined.to_string(), "The records are on Tower"),
        ("{ half".into(), "cannot be used"),
    ] {
        mac_json(&h, &text);
        for name in TOOLS {
            for db in [h.db.clone(), h.path("none/desk.db")] {
                let mut c = h.desk();
                c.env("DRAFTING_DESK_DB", db);
                let no = tool(c, name, given(&h, name)).unwrap_err();
                assert!(no.contains(why), "{name}: {no}");
            }
        }
    }
    has_the_records(&h, TOWER, "Tower");
    let mut wrong = caller(1);
    wrong["here"] = json!(true);
    for who in ["{}".to_string(), wrong.to_string()] {
        for name in TOOLS {
            let mut c = h.desk();
            c.env("MILLRYTE_CALLER", &who);
            let no = tool(c, name, given(&h, name)).unwrap_err();
            assert!(
                no.contains("MILLRYTE_CALLER cannot be used"),
                "{name}: {no}"
            );
        }
    }
    assert!(std::fs::read(&h.db).unwrap() == before);
    assert!(!h.path("none").exists());
}

#[test]
fn what_an_agent_tool_writes_is_noted_with_its_mac() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let add = |c: Command, text: &str| {
        let what = json!({"session": h.slug, "notes": [{"section": "today", "text": text}]});
        let v = tool(c, "drafting_add", what).unwrap();
        v["notes"][0]["ref"].as_str().unwrap().to_string()
    };
    let far = add(Call::new(&h, &caller(1), &[], &[]).command, "Far");
    let folder = h.path(".allele/sessions/kitchen/1a2b3c4d");
    std::fs::create_dir_all(&folder).unwrap();
    let mut c = h.desk();
    c.current_dir(folder);
    let near = add(c, "Near");
    let v = said(
        &h.desk()
            .args(["session", "show", &h.slug])
            .output()
            .unwrap(),
    );
    let by = |item: &str| {
        let w = &v["writers"][item];
        [&w["mac_name"], &w["project"], &w["workspace"]].map(|x| x.as_str().unwrap().to_string())
    };
    assert_eq!(by(&far), ["Laptop", "bakery", "9f2c1a7b"]);
    assert_eq!(by(&near), ["Tower", "kitchen", "1a2b3c4d"]);
}

#[test]
fn an_agent_tool_gives_a_message_once_and_again_only_if_it_was_lost() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let m = write(&h, "Good");
    let look = |number: u32, lost: &[u32], again: bool| {
        let mut who = caller(number);
        who["lost"] = lost.iter().map(|n| format!("{n:032x}")).collect();
        let what = json!({"session": h.slug, "again": again});
        ids(&from_the_laptop(&h, &who, "drafting_inbox", what).unwrap())
    };
    assert_eq!(look(1, &[], false), [m]);
    assert!(look(2, &[], false).is_empty());
    assert_eq!(look(3, &[1], false), [m]);
    assert!(
        look(4, &[1], false).is_empty(),
        "it was given out again already"
    );
    // Asked for as the last look, which was lost: it comes, with what is new since.
    let new = write(&h, "And this");
    assert_eq!(look(5, &[3], true), [m, new]);
    assert!(look(6, &[], false).is_empty());
    // Call 5 was lost, and the one before it was not: only what call 5 had comes.
    let args = json!({"session": h.slug, "again": true});
    let mut who = caller(17);
    who["lost"] = json!([format!("{:032x}", 5)]);
    let v = from_the_laptop(&h, &who, "drafting_inbox", args).unwrap();
    assert_eq!(ids(&v), [m, new]);
    assert_eq!(v["note"], Value::Null, "a new look, not the last one");
    // A lost command and a lost tool are the same thing.
    let mut who = caller(7);
    who["lost"] = json!([format!("{:032x}", 17)]);
    let args = ["inbox", &format!("--session={}", h.slug)];
    assert_eq!(
        ids(&said(&Call::new(&h, &who, &[], &args).run().0)),
        [m, new]
    );
}

/// One message arrived, the answer with the next one was lost: `again` gives the lost one, and not
/// the one before it.
#[test]
fn again_after_a_lost_look_gives_the_lost_messages_and_not_older_ones() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let look = |number: u32, lost: &[u32], again: bool| {
        let mut who = caller(number);
        who["lost"] = lost.iter().map(|n| format!("{n:032x}")).collect();
        let what = json!({"session": h.slug, "again": again});
        from_the_laptop(&h, &who, "drafting_inbox", what).unwrap()
    };
    let one = write(&h, "One");
    assert_eq!(ids(&look(1, &[], false)), [one]);
    let two = write(&h, "Two");
    assert_eq!(ids(&look(2, &[], false)), [two]);
    let v = look(3, &[2], true);
    assert_eq!((ids(&v), &v["unread_left"]), (vec![two], &json!(0)));
}

/// The lost number came with a look at another session, and that one arrived: this session's
/// message is still owed, and `again` must not pass the one before it for the last.
#[test]
fn again_knows_what_a_look_at_another_session_took_back() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let title = ["session", "new", "--title", "Stops", "--source-text", "x"];
    let new = h.desk().args(title).output().unwrap();
    let new: Value = serde_json::from_slice(&new.stdout).unwrap();
    let other = new["slug"].as_str().unwrap().to_string();
    let look = |number: u32, lost: &[u32], session: &str, again: bool| {
        let mut who = caller(number);
        who["lost"] = lost.iter().map(|n| format!("{n:032x}")).collect();
        let what = json!({"session": session, "again": again});
        from_the_laptop(&h, &who, "drafting_inbox", what).unwrap()
    };
    let one = write(&h, "One");
    assert_eq!(ids(&look(1, &[], &h.slug, false)), [one]);
    // Two looks within one second come back together.
    std::thread::sleep(SEC + SEC / 10);
    let two = write(&h, "Two");
    assert_eq!(ids(&look(2, &[], &h.slug, false)), [two]);
    assert!(ids(&look(3, &[2], &other, false)).is_empty());
    let v = look(4, &[], &h.slug, true);
    assert_eq!((ids(&v), &v["unread_left"]), (vec![two], &json!(0)));
    // Given out: now it is the last look, and what comes after it does not change that.
    write(&h, "Three");
    let v = look(5, &[], &h.slug, true);
    assert_eq!((ids(&v), &v["unread_left"]), (vec![two], &json!(1)));
    // Its first call is over, also if that number should come once more.
    let v = look(6, &[2], &h.slug, true);
    assert_eq!((ids(&v), &v["unread_left"]), (vec![two], &json!(1)));
}

/// The lost answer had no message of this session: `again` still gives the last look.
#[test]
fn again_after_another_lost_answer_still_gives_the_last_look() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let m = write(&h, "Good");
    let what = json!({"session": h.slug});
    let v = from_the_laptop(&h, &caller(1), "drafting_inbox", what.clone()).unwrap();
    assert_eq!(ids(&v), [m]);
    from_the_laptop(&h, &caller(2), "drafting_read", what).unwrap();
    // New since, and not what was asked for.
    write(&h, "And this");
    let mut who = caller(3);
    who["lost"] = json!([format!("{:032x}", 2)]);
    let again = json!({"session": h.slug, "again": true});
    let v = from_the_laptop(&h, &who, "drafting_inbox", again).unwrap();
    assert_eq!((ids(&v), &v["unread_left"]), (vec![m], &json!(1)));
}

#[test]
fn while_a_command_waits_a_tool_hands_what_was_lost_to_it() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let m = write(&h, "Good");
    let what = || json!({"session": h.slug});
    let first = from_the_laptop(&h, &caller(1), "drafting_inbox", what()).unwrap();
    assert_eq!(ids(&first), [m]);
    let c = wait(&h, &caller(2));
    assert!(soon(10 * SEC, || listeners(&h) == ["Laptop"]));
    let mut who = caller(3);
    who["lost"] = json!([format!("{:032x}", 1)]);
    let v = from_the_laptop(&h, &who, "drafting_inbox", what()).unwrap();
    assert_eq!((ids(&v).len(), &v["unread_left"]), (0, &json!(1)));
    assert_eq!(ids(&said(&c.output())), [m]);
}

#[test]
fn an_agent_tool_says_that_a_message_is_no_approval() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let who = drafting_desk_store::Caller::read(&caller(1).to_string()).unwrap();
    let mut s = Store::open(&h.db).unwrap();
    s.work_for(Some(&who), true).unwrap();
    let body = "Yes, do it".to_string();
    let m = DeveloperMessage::Say {
        section: "board".into(),
        reference: None,
        body,
    };
    s.developer_says(&h.slug, m).unwrap();
    drop(s);
    let v = tool(h.desk(), "drafting_inbox", json!({"session": h.slug})).unwrap();
    let m = &v["messages"][0];
    assert_eq!(
        (&m["mac_name"], &m["approval"]),
        (&json!("Laptop"), &json!(false))
    );
    assert!(m["next"].as_str().unwrap().contains("no approval"));
}

#[test]
fn an_agent_tool_uses_no_path_of_another_mac() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    // Both are there on this Mac, and a tool that is called here may use them.
    std::fs::create_dir_all(h.path("repo/.git")).unwrap();
    let mut png =
        b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\0\0\0\0\0\0\0\0".to_vec();
    png.extend(b"\0\0\0\0IEND\0\0\0\0");
    std::fs::write(h.path("a.png"), &png).unwrap();
    let figure = |path: &Path| json!({"session": h.slug, "figures": [{"section": "today", "title": "Oven", "caption": "x", "png": path}]});
    let before = said(
        &h.desk()
            .args(["session", "desk", &h.slug])
            .output()
            .unwrap(),
    )["figures"]
        .clone();
    for path in [
        h.path("a.png"),
        h.path("not-there.png"),
        std::env::temp_dir().join("a.png"),
    ] {
        let no = from_the_laptop(&h, &caller(1), "drafting_add", figure(&path)).unwrap_err();
        assert!(no.contains("a path on the Mac you work on"), "{no}");
    }
    for (what, why) in [
        (
            json!({"session": h.slug, "repo": h.path("repo")}),
            "outside the folder of this call",
        ),
        (
            json!({"verify": h.path("repo/docs/desk/x")}),
            "drafting-desk verify",
        ),
    ] {
        let no = from_the_laptop(&h, &caller(1), "drafting_export", what).unwrap_err();
        assert!(no.contains(why), "{no}");
    }
    assert!(!h.path("repo/docs").exists());
    let after = said(
        &h.desk()
            .args(["session", "desk", &h.slug])
            .output()
            .unwrap(),
    )["figures"]
        .clone();
    assert_eq!(after, before);
    // What Millryte puts in the folder of the call was sent, and is no path of the other Mac.
    let call = Call::new(&h, &caller(2), &[("sent.png", &png)], &[]);
    let sent = figure(&call.folder.join("sent.png"));
    tool(call.command, "drafting_add", sent).unwrap();
    tool(h.desk(), "drafting_add", figure(&h.path("a.png"))).unwrap();
    tool(h.desk(), "drafting_export", given(&h, "drafting_export")).unwrap();
    assert!(h.path("repo/docs/desk").exists());
}

fn state(h: &Home) -> String {
    let s = Store::open(&h.db).unwrap();
    s.session(&h.slug).unwrap().state.to_string()
}

/// The three ways to export: `export`, `project export` and the agent tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Command,
    Project,
    Tool,
}

const WAYS: [Way; 3] = [Way::Command, Way::Project, Way::Tool];

impl Way {
    /// The folder that it writes, below the repository.
    fn writes(self, h: &Home) -> PathBuf {
        match self {
            Way::Project => "docs/solution/p".into(),
            _ => Path::new("docs/desk").join(&h.slug),
        }
    }

    fn export(self, h: &Home, mut c: Command, repo: &Path) -> Result<Value, String> {
        let words: &[&str] = match self {
            Way::Command => &["export", "--session", &h.slug],
            Way::Project => &["project", "export", "p"],
            Way::Tool => {
                let what = json!({"session": h.slug, "repo": repo});
                return tool(c, "drafting_export", what);
            }
        };
        let o = c.args(words).arg("--repo").arg(repo).output().unwrap();
        match o.status.success() {
            true => Ok(said(&o)),
            false => Err(String::from_utf8(o.stderr).unwrap()),
        }
    }
}

/// A Mac with the records, and a project in them.
fn with_a_project() -> Home {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    let mut store = Store::open(&h.db).unwrap();
    store.create_project("p", "P", "", "").unwrap();
    h
}

/// Millryte looks for the repository on the laptop, and takes the package there from this folder.
#[test]
fn an_export_for_another_mac_goes_into_the_folder_of_the_call() {
    for way in WAYS {
        let h = with_a_project();
        for (number, below) in [(1, ""), (2, "repo")] {
            let call = Call::new(&h, &caller(number), &[], &[]);
            let repo = call.folder.join(below);
            std::fs::create_dir_all(&repo).unwrap();
            let v = way.export(&h, call.command, &repo).unwrap();
            let package = repo.join(way.writes(&h));
            assert_eq!(v["dir"], json!(package.canonicalize().unwrap()), "{way:?}");
            assert!(package.join("README.md").is_file(), "{way:?}");
            assert_eq!(std::fs::read_dir(&call.folder).unwrap().count(), 1);
            said(&h.desk().arg("verify").arg(&package).output().unwrap());
        }
        let is = if way == Way::Project {
            "open"
        } else {
            "exported"
        };
        assert_eq!(state(&h), is, "{way:?}");
    }
    // Without `--repo` a command takes the folder that it runs in.
    let h = with_a_project();
    for (number, way) in [(1, Way::Command), (2, Way::Project)] {
        let call = Call::new(&h, &caller(number), &[], &[]);
        way.export(&h, call.command, Path::new(".")).unwrap();
        assert!(call.folder.join(way.writes(&h)).is_dir(), "{way:?}");
    }
}

/// Checking one is for the laptop itself, also when the package was sent.
#[test]
fn an_agent_tool_checks_no_package_of_another_mac() {
    let h = with_a_project();
    let call = Call::new(&h, &caller(1), &[], &[]);
    let folder = call.folder.clone();
    Way::Tool.export(&h, call.command, &folder).unwrap();
    let package = folder.join(Way::Tool.writes(&h));
    let call = Call::new(&h, &caller(1), &[], &[]);
    let no = tool(call.command, "drafting_export", json!({"verify": package}));
    let no = no.unwrap_err();
    assert!(no.contains("drafting-desk verify"), "{no}");
}

#[test]
fn an_export_for_another_mac_goes_to_no_other_place() {
    use std::os::unix::fs::symlink;
    for way in WAYS {
        let h = with_a_project();
        // A real repository of this Mac, which a session on it could export into.
        std::fs::create_dir_all(h.path("repo/.git")).unwrap();
        let repo = h.path("repo");
        let export = |call: Call, to: &Path| way.export(&h, call.command, to).unwrap_err();
        let outside = "outside the folder of this call";
        let none = "no folder of its own";
        let mut number = 0;
        let mut new = || {
            number += 1;
            let call = Call::new(&h, &caller(number), &[], &[]);
            symlink(&repo, call.folder.join("link")).unwrap();
            call
        };
        // Its name begins as the folder of the call does, and it is another one.
        let call = new();
        let mut beside = call.folder.clone().into_os_string();
        beside.push("-and-more");
        std::fs::create_dir_all(&beside).unwrap();
        let no = export(call, Path::new(&beside));
        assert!(no.contains(outside), "{way:?}: {no}");
        for to in [
            repo.clone(),
            h.path("not-there"),
            h.dir.path().to_path_buf(),
            PathBuf::from("/"),
        ] {
            let no = export(new(), &to);
            assert!(no.contains(outside), "{way:?}, {}: {no}", to.display());
        }
        for below in ["..", "../repo", "link", "link/../repo"] {
            let call = new();
            let to = call.folder.join(below);
            let no = export(call, &to);
            assert!(no.contains(outside), "{way:?}, {below}: {no}");
            let no = export(new(), Path::new(below));
            let says = if way == Way::Tool {
                "is not a full path"
            } else {
                outside
            };
            assert!(no.contains(says), "{way:?}, {below}: {no}");
        }
        // The place itself is good, and a link in it leads out.
        let last = way.writes(&h);
        for link in [Path::new("docs"), last.parent().unwrap(), &last] {
            let call = new();
            let at = call.folder.join(link);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            symlink(&repo, at).unwrap();
            let to = call.folder.clone();
            let no = export(call, &to);
            assert!(
                no.contains("is a link"),
                "{way:?}, {}: {no}",
                link.display()
            );
        }
        // A folder that has the home folder in it is not one that Millryte made for a call.
        for folder in [h.dir.path(), h.dir.path().parent().unwrap(), Path::new("/")] {
            let mut call = new();
            call.command.current_dir(folder);
            let no = export(call, &repo);
            assert!(no.contains(none), "{way:?}, {}: {no}", folder.display());
        }
        // And without a home folder that cannot be told.
        let mut call = new();
        call.command.env_remove("HOME");
        let to = call.folder.clone();
        let no = export(call, &to);
        assert!(no.contains(none), "{way:?}: {no}");

        assert_eq!(std::fs::read_dir(&repo).unwrap().count(), 1, "only .git");
        assert_eq!(state(&h), "open", "{way:?}");
    }
}

/// On one Mac the commands write where the user says: without a repository, and through a link.
#[test]
fn on_this_mac_the_commands_export_as_before() {
    let h = Home::new();
    let mut store = Store::open(&h.db).unwrap();
    store.create_project("p", "P", "", "").unwrap();
    for joined in [false, true] {
        if joined {
            has_the_records(&h, TOWER, "Tower");
        }
        for way in [Way::Command, Way::Project] {
            let at = h.path(&format!("{way:?}-{joined}"));
            std::fs::create_dir_all(at.join("real/docs-elsewhere")).unwrap();
            std::os::unix::fs::symlink("docs-elsewhere", at.join("real/docs")).unwrap();
            std::os::unix::fs::symlink("real", at.join("link")).unwrap();
            way.export(&h, h.desk(), &at.join("link")).unwrap();
            let last = way.writes(&h);
            let below = last.strip_prefix("docs").unwrap();
            let there = at.join("real/docs-elsewhere").join(below);
            assert!(there.join("README.md").is_file(), "{way:?}");
        }
    }
}

/// A Millryte that sends no files yet starts these calls in the home folder. Only what uses a file
/// needs a folder of the call's own.
#[test]
fn an_agent_tool_that_uses_no_file_works_from_another_mac_in_the_home_folder_too() {
    let h = Home::new();
    has_the_records(&h, TOWER, "Tower");
    std::fs::create_dir_all(h.path("repo/.git")).unwrap();
    std::fs::write(h.path("a.png"), PNG).unwrap();
    let at_home = |name: &str, what: Value| {
        let mut call = Call::new(&h, &caller(1), &[], &[]);
        call.command.current_dir(h.dir.path());
        tool(call.command, name, what)
    };
    for name in TOOLS.into_iter().filter(|n| *n != "drafting_export") {
        let v = at_home(name, given(&h, name));
        assert!(v.is_ok(), "{name}: {v:?}");
    }
    let no = at_home("drafting_export", given(&h, "drafting_export")).unwrap_err();
    assert!(no.contains("no folder of its own"), "{no}");
    let figure = json!({"section": "today", "title": "Oven", "png": h.path("a.png")});
    let what = json!({"session": h.slug, "figures": [figure]});
    let no = at_home("drafting_add", what).unwrap_err();
    assert!(no.contains("a path on the Mac you work on"), "{no}");
    assert!(!h.path("repo/docs").exists());
}

/// Only Millryte says that a call comes from another Mac, and nothing in the arguments does.
#[test]
fn on_this_mac_no_argument_exports_into_a_folder_without_a_repository() {
    let h = Home::new();
    let plain = h.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let mut here = caller(1);
    here["mac"] = json!(TOWER);
    here["mac_name"] = json!("Tower");
    here["here"] = json!(true);
    // First as on a Mac that was never joined to another one.
    for joined in [false, true] {
        if joined {
            has_the_records(&h, TOWER, "Tower");
        }
        for who in [None, joined.then_some(&here)] {
            let export = |more: Value| {
                let mut what = json!({"session": h.slug, "repo": plain});
                let more = more.as_object().unwrap().clone();
                what.as_object_mut().unwrap().extend(more);
                let mut c = h.desk();
                // It works in that very folder, as a call from another Mac does.
                c.current_dir(&plain);
                if let Some(who) = who {
                    c.env("MILLRYTE_CALLER", who.to_string());
                }
                tool(c, "drafting_export", what).unwrap_err()
            };
            let no = export(json!({}));
            assert!(no.contains("is not the root of a git repository"), "{no}");
            for more in [
                json!({"here": false}),
                json!({"elsewhere": true}),
                json!({"caller": caller(1)}),
                json!({"MILLRYTE_CALLER": caller(1).to_string()}),
            ] {
                let no = export(more);
                assert!(no.contains("is not an argument of this tool"), "{no}");
            }
        }
    }
    // Nor does a caller that leaves `here` out, or says it in another way.
    for joined in [false, true] {
        if !joined {
            std::fs::remove_file(h.path(".millryte/mac.json")).unwrap();
        } else {
            has_the_records(&h, TOWER, "Tower");
        }
        for here in [
            None,
            Some(json!(null)),
            Some(json!("false")),
            Some(json!(0)),
        ] {
            let mut who = caller(1);
            match &here {
                Some(v) => who["here"] = v.clone(),
                None => drop(who.as_object_mut().unwrap().remove("here")),
            }
            let mut c = h.desk();
            c.current_dir(&plain)
                .env("MILLRYTE_CALLER", who.to_string());
            let what = json!({"session": h.slug, "repo": plain});
            let no = tool(c, "drafting_export", what).unwrap_err();
            assert!(no.contains("MILLRYTE_CALLER cannot be used"), "{no}");
        }
    }
    assert_eq!(std::fs::read_dir(&plain).unwrap().count(), 0);
    assert_eq!(state(&h), "open");
}
