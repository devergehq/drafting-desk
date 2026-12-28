//! `inbox` marks a message as read only once somebody has its text. The test plays the agent that
//! was killed, or that does not read what it asked for.

mod common;

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Output, Stdio};
use std::time::Instant;

use common::*;
use drafting_desk_store::{DeveloperMessage, Store};
use serde_json::Value;

fn write(h: &Home, body: &str) -> i64 {
    let m = DeveloperMessage::Say {
        section: "board".into(),
        reference: None,
        body: body.into(),
    };
    let mut s = Store::open(&h.db).unwrap();
    s.developer_says(&h.slug, m).unwrap()
}

fn inbox(h: &Home) -> Command {
    let mut c = h.desk();
    c.args(["inbox", "--session", &h.slug]);
    c
}

/// What a look that works gives.
fn next_look(h: &Home) -> Vec<i64> {
    ids(&inbox(h).output().unwrap())
}

fn ids(o: &Output) -> Vec<i64> {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let all = v["messages"].as_array().unwrap();
    all.iter().map(|m| m["id"].as_i64().unwrap()).collect()
}

/// A command that waits, with shells between it and this test. It ends with the test.
struct Left {
    shell: Child,
    id: i32,
}

impl Left {
    fn runs(&self) -> bool {
        unsafe { libc::kill(self.id, 0) == 0 }
    }
}

impl Drop for Left {
    fn drop(&mut self) {
        let _ = self.shell.kill();
        let _ = self.shell.wait();
        if self.runs() {
            unsafe { libc::kill(self.id, libc::SIGKILL) };
        }
    }
}

/// `inbox --wait` in a shell that this test can kill, or in one more shell inside that one. What it
/// says goes to files, which take everything, also when nobody will ever read them.
fn waiting(h: &Home, one_more: bool) -> Left {
    let inner = r#""$DESK" inbox --session "$SLUG" --wait > out 2> err & echo $!; wait"#;
    let mut c = Command::new("/bin/sh");
    // The second command keeps the outer shell from handing its place to the inner one.
    match one_more {
        true => c.args(["-c", r#"/bin/sh -c "$INNER"; exit"#]),
        false => c.args(["-c", inner]),
    };
    c.env("INNER", inner)
        .env("DESK", h.desk().get_program())
        .env("SLUG", &h.slug)
        .env("HOME", h.dir.path())
        .env("DRAFTING_DESK_DB", &h.db)
        .env_remove("MILLRYTE_LOCK_FD")
        .current_dir(h.dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    let mut shell = spawn(&mut c);
    let mut line = String::new();
    BufReader::new(shell.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let id = line.trim().parse().unwrap();
    let left = Left { shell, id };
    let listening = || {
        let s = Store::open(&h.db).unwrap();
        s.desk(&h.slug).unwrap().activity.listening
    };
    assert!(soon(20 * SEC, listening));
    left
}

#[test]
fn a_command_whose_agent_was_killed_ends_and_takes_no_message() {
    for one_more in [false, true] {
        let h = Home::new();
        let mut left = waiting(&h, one_more);
        // SIGKILL: nothing can tell the command.
        left.shell.kill().unwrap();
        left.shell.wait().unwrap();
        let m = write(&h, "Good");
        assert!(soon(5 * SEC, || !left.runs()), "it still waits");
        assert_eq!(std::fs::read_to_string(h.path("out")).unwrap(), "");
        let why = std::fs::read_to_string(h.path("err")).unwrap();
        assert!(why.contains("nobody is listening here"), "{why}");
        assert_eq!(next_look(&h), [m], "one shell more: {one_more}");
        assert!(next_look(&h).is_empty(), "and only once");
    }
}

/// It ends by itself, also when the user writes nothing.
#[test]
fn a_command_whose_agent_was_killed_ends_without_a_message_too() {
    let h = Home::new();
    let mut left = waiting(&h, false);
    left.shell.kill().unwrap();
    left.shell.wait().unwrap();
    assert!(soon(5 * SEC, || !left.runs()), "it still waits");
}

/// It has taken the messages and writes them out when its agent is killed. More than a pipe holds,
/// so it is in the middle of that until the test reads on.
#[test]
fn a_command_whose_agent_is_killed_while_it_writes_marks_nothing() {
    let h = Home::new();
    let all: Vec<i64> = (0..4)
        .map(|_| write(&h, &"Bread ".repeat(20_000)))
        .collect();
    let mut c = Command::new("/bin/sh");
    c.args([
        "-c",
        r#""$DESK" inbox --session "$SLUG" --wait 2> err & wait"#,
    ])
    .env("DESK", h.desk().get_program())
    .env("SLUG", &h.slug)
    .env("HOME", h.dir.path())
    .env("DRAFTING_DESK_DB", &h.db)
    .env_remove("MILLRYTE_LOCK_FD")
    .current_dir(h.dir.path())
    .stdin(Stdio::null())
    .stdout(Stdio::piped());
    let mut shell = spawn(&mut c);
    let mut out = shell.stdout.take().unwrap();
    // It writes.
    out.read_exact(&mut [0; 1]).unwrap();
    shell.kill().unwrap();
    shell.wait().unwrap();
    // To the end, which comes when the command has ended too.
    let mut rest = Vec::new();
    out.read_to_end(&mut rest).unwrap();
    assert!(rest.len() > 400_000, "all was written: {}", rest.len());
    let why = std::fs::read_to_string(h.path("err")).unwrap();
    assert!(why.contains("nobody is listening here"), "{why}");
    assert_eq!(next_look(&h), all);
    assert!(next_look(&h).is_empty());
}

/// As launchd or `nohup` starts one: it never had an agent above it, so none is missed.
#[test]
fn a_command_that_had_no_parent_when_it_began_goes_on_waiting() {
    let h = Home::new();
    let mut c = Command::new("/bin/sh");
    // The shell has ended for a second when the command begins.
    c.args(["-c", r#"(sleep 1; exec "$DESK" inbox --session "$SLUG" --wait --timeout 30 > out 2> err) & exit"#])
        .env("DESK", h.desk().get_program())
        .env("SLUG", &h.slug)
        .env("HOME", h.dir.path())
        .env("DRAFTING_DESK_DB", &h.db)
        .env_remove("MILLRYTE_LOCK_FD")
        .current_dir(h.dir.path())
        .stdin(Stdio::null());
    assert!(spawn(&mut c).wait().unwrap().success());
    let listening = || {
        let s = Store::open(&h.db).unwrap();
        s.desk(&h.slug).unwrap().activity.listening
    };
    assert!(soon(20 * SEC, listening));
    // Some looks later it still waits, and takes the message.
    std::thread::sleep(3 * SEC);
    write(&h, "Good");
    let said = || std::fs::read_to_string(h.path("out")).unwrap();
    assert!(
        soon(10 * SEC, || said().trim_end().ends_with('}')),
        "{}",
        std::fs::read_to_string(h.path("err")).unwrap()
    );
    assert!(said().contains("Good"));
    assert!(soon(5 * SEC, || next_look(&h).is_empty()));
}

/// It waits for the store while its agent is killed. Then it gets the store, and a message is there.
#[test]
fn a_command_whose_agent_is_killed_while_it_waits_for_the_store_takes_nothing() {
    let h = Home::new();
    let mut left = waiting(&h, false);
    let held = write_and_hold(&h);
    std::thread::sleep(2 * SEC);
    left.shell.kill().unwrap();
    left.shell.wait().unwrap();
    held.execute_batch("COMMIT").unwrap();
    assert!(soon(5 * SEC, || !left.runs()), "it still waits");
    assert_eq!(std::fs::read_to_string(h.path("out")).unwrap(), "");
    assert_eq!(next_look(&h).len(), 1);
}

/// A message that is seen only once the connection is let go. Until then nobody else can write.
fn write_and_hold(h: &Home) -> rusqlite::Connection {
    let c = h.raw();
    c.execute_batch(
        "BEGIN IMMEDIATE;
         INSERT INTO messages (session_id, author, kind, section, body, created_at)
         SELECT id, 'developer', 'say', 'board', 'Good', created_at FROM sessions;",
    )
    .unwrap();
    c
}

#[test]
fn what_could_not_be_written_stays_unread() {
    let h = Home::new();
    let m = write(&h, "Good");
    let mut c = inbox(&h);
    let (reads, writes) = std::io::pipe().unwrap();
    drop(reads);
    c.stdout(writes).stderr(Stdio::piped());
    let o = spawn(&mut c).wait_with_output().unwrap();
    let why = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{why}");
    assert!(why.contains("stays unread"), "{why}");
    assert_eq!(next_look(&h), [m]);
    assert!(next_look(&h).is_empty());
}

/// More than a pipe holds, and nobody reads it. The store must not be held for as long as that lasts.
#[test]
fn a_reader_that_does_not_read_holds_nobody_up_and_loses_nothing() {
    let h = Home::new();
    let all: Vec<i64> = (0..4)
        .map(|_| write(&h, &"Bread ".repeat(20_000)))
        .collect();
    let mut c = inbox(&h);
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut stuck = spawn(&mut c);
    let start = Instant::now();
    assert_eq!(ended(&mut stuck, 20 * SEC).code(), Some(1));
    assert!(start.elapsed() < 10 * SEC, "{:?}", start.elapsed());
    let mut why = String::new();
    stuck
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut why)
        .unwrap();
    assert!(why.contains("nobody reads it"), "{why}");
    // One that is read gets all of it, whole.
    assert_eq!(next_look(&h), all);
    assert!(next_look(&h).is_empty());
}
