//! What the tests that play the Millryte app and its launcher share. Every program runs
//! with a scratch home, so the real store is never the default one.
#![allow(dead_code)] // Each test file uses a part of it.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::ptr::null_mut;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use drafting_desk_store::*;
use serde_json::Value;

pub const SEC: Duration = Duration::from_secs(1);

pub struct Home {
    pub dir: tempfile::TempDir,
    pub db: PathBuf,
    pub slug: String,
}

impl Home {
    /// A scratch home, with a store beside it that holds one session.
    pub fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("copy.db");
        let slug = Store::open(&db)
            .unwrap()
            .create_session(NewSession {
                title: "Snooze a finding".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Lite,
                area: None,
            })
            .unwrap()
            .slug;
        Home { dir, db, slug }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The program, knowing this home and nothing of the one the tests run in.
    pub fn desk(&self) -> Command {
        let mut c = Command::new(assert_cmd::cargo::cargo_bin("drafting-desk"));
        c.env("HOME", self.dir.path())
            .env("DRAFTING_DESK_DB", &self.db)
            .stdin(Stdio::null());
        for v in [
            "MILLRYTE_LOCK_FD",
            "MILLRYTE_SWAPS",
            "MILLRYTE_SAFE_MODE",
            "MILLRYTE_HOME",
            "MILLRYTE_CALLER",
        ] {
            c.env_remove(v);
        }
        c
    }

    pub fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(&self.db).unwrap()
    }
}

/// Start a program. One at a time: macOS makes a pipe and marks it in two steps, and a
/// program started in between would keep another one's standard input open.
pub fn spawn(c: &mut Command) -> Child {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    c.spawn().unwrap()
}

pub fn soon(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if f() {
            return true;
        }
        if start.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// How the program ended, or a failure if it is still running after `limit`.
pub fn ended(c: &mut Child, limit: Duration) -> ExitStatus {
    if !soon(limit, || c.try_wait().unwrap().is_some()) {
        let _ = c.kill();
        panic!("still running after {limit:?}");
    }
    c.wait().unwrap()
}

/// The app's half: one port on both loopback addresses.
pub fn hold() -> [TcpListener; 2] {
    for _ in 0..50 {
        let v4 = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = v4.local_addr().unwrap().port();
        if let Ok(v6) = TcpListener::bind((Ipv6Addr::LOCALHOST, port)) {
            return [v4, v6];
        }
    }
    panic!("no port is free on both addresses");
}

/// Hand two files to the program as its 3 and 4.
pub fn hand_over(c: &mut Command, fds: [i32; 2]) {
    unsafe {
        c.pre_exec(move || {
            // Copies first, out of the way, so that neither lands on the other's number.
            let a = libc::fcntl(fds[0], libc::F_DUPFD, 100);
            let b = libc::fcntl(fds[1], libc::F_DUPFD, 100);
            for (from, to) in [(a, 3), (b, 4)] {
                if from < 0 || libc::dup2(from, to) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                libc::close(from);
            }
            Ok(())
        });
    }
}

pub struct Served {
    pub child: Child,
    pub at: [SocketAddr; 2],
    pub port: u16,
    pub own: String,
    _held: [TcpListener; 2],
}

impl Served {
    /// Start it as the app does, with `more` added to the start line.
    pub fn start(home: &Home, more: &str) -> Served {
        Served::with(home.desk(), more)
    }

    pub fn with(c: Command, more: &str) -> Served {
        Served::named(c, "drafting-desk", more)
    }

    pub fn named(mut c: Command, name: &str, more: &str) -> Served {
        let held = hold();
        let at = [0, 1].map(|i| held[i].local_addr().unwrap());
        let port = at[0].port();
        hand_over(&mut c, [held[0].as_raw_fd(), held[1].as_raw_fd()]);
        c.args(["serve", "--from-app"]).stdin(Stdio::piped());
        let mut s = Served {
            child: spawn(&mut c),
            at,
            port,
            own: format!("{name}.localhost:{port}"),
            _held: held,
        };
        s.say(&format!(
            r#"{{"agreement":1,"ports":[3,4],"address":"http://{}","new_field":7{more}}}"#,
            s.own
        ));
        s
    }

    pub fn say(&mut self, line: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{line}").unwrap();
    }

    pub fn own_origin(&self) -> String {
        format!("http://{}", self.own)
    }

    pub fn ask(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Reply {
        ask(self.at[0], method, path, headers, body)
    }

    /// A change asked for by this server's own page.
    pub fn post(&self, path: &str, body: &str) -> Reply {
        let origin = self.own_origin();
        let h = [
            ("Host", self.own.as_str()),
            ("Origin", &origin),
            ("Content-Type", "application/json"),
        ];
        self.ask("POST", path, &h, body)
    }

    pub fn health(&self) -> Value {
        health(self.at[0], &self.own).1
    }

    pub fn term(&self) {
        unsafe { libc::kill(self.child.id() as i32, libc::SIGTERM) };
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Reply {
    pub status: u16,
    pub head: String,
    pub body: String,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }
}

pub fn ask(
    at: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Reply {
    let mut s = TcpStream::connect(at).unwrap();
    s.set_read_timeout(Some(15 * SEC)).unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    // In one write. A refusal can come before the end of a request sent in pieces, and the
    // rest then resets the connection.
    s.write_all(format!("{req}\r\n{body}").as_bytes()).unwrap();
    reply(&mut s)
}

pub fn reply(s: &mut TcpStream) -> Reply {
    let mut bytes = Vec::new();
    s.read_to_end(&mut bytes).unwrap();
    let raw = String::from_utf8_lossy(&bytes).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    Reply {
        status: head
            .split(' ')
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        head: head.into(),
        body: body.into(),
    }
}

pub fn health(at: SocketAddr, host: &str) -> (u16, Value) {
    let r = ask(at, "GET", "/health", &[("Host", host)], "");
    (r.status, serde_json::from_str(&r.body).unwrap())
}

/// A terminal for a program to write to. Returns what the program writes, as it comes.
pub fn terminal(c: &mut Command) -> BufReader<File> {
    let (mut ours, mut theirs) = (0, 0);
    unsafe {
        assert_eq!(
            libc::openpty(&mut ours, &mut theirs, null_mut(), null_mut(), null_mut()),
            0
        );
        for fd in [ours, theirs] {
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        c.stdout(Stdio::from(File::from_raw_fd(theirs)));
        BufReader::new(File::from_raw_fd(ours))
    }
}

/// The lines a program writes, sent on as they come. Ends when the program does.
pub fn lines(from: impl Read + Send + 'static) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for l in BufReader::new(from).lines().map_while(|l| l.ok()) {
            let _ = tx.send(l);
        }
    });
    rx
}

/// A folder with a program of each name in it, that only writes down that it was run.
pub fn traps(home: &Home, names: &[&str]) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let (bin, log) = (home.path("bin"), home.path("was-run"));
    std::fs::create_dir_all(&bin).unwrap();
    for n in names {
        let p = bin.join(n);
        std::fs::write(
            &p,
            format!("#!/bin/sh\necho {n} >> '{}'\n", Path::new(&log).display()),
        )
        .unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    (bin, log)
}
