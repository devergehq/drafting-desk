//! `inbox` marks a message as read only once somebody has its text. The test plays the agent that
//! was killed, or that does not read what it asked for.

mod common;

use std::io::{Read, Write};
use std::process::{Child, Command, Output, Stdio};
use std::time::Instant;

use common::*;
use drafting_desk_store::{DeveloperMessage, Store};
use serde_json::{json, Value};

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

/// The agent of these tests: this program once more, because an agent is no shell. It runs `SCRIPT`,
/// goes on living, and says its number in the file `agent`. With `ABOVE`, it is the app that starts it.
#[test]
fn stand_in() {
    let Ok(folder) = std::env::var("STAND_IN") else {
        return;
    };
    let folder = std::path::Path::new(&folder);
    let mut c = if std::env::var_os("ABOVE").is_some() {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "stand_in"]).env_remove("ABOVE");
        c
    } else {
        put(folder, "agent", &std::process::id().to_string());
        let mut c = Command::new("/bin/sh");
        c.args(["-c", &std::env::var("SCRIPT").unwrap()]);
        c
    };
    let mut child = c.spawn().unwrap();
    // Not for ever, should the test end without it.
    let _ = soon(60 * SEC, || child.try_wait().unwrap().is_some());
    std::thread::sleep(60 * SEC);
}

/// Whole or not at all, for somebody who waits for it.
fn put(folder: &std::path::Path, name: &str, text: &str) {
    std::fs::write(folder.join("new"), text).unwrap();
    std::fs::rename(folder.join("new"), folder.join(name)).unwrap();
}

/// An agent with its command. All of it ends with the test.
struct Agent<'a> {
    h: &'a Home,
    first: Child,
}

/// The command, as a shell runs it. What it says goes to files, which take everything, also when
/// nobody will ever read them. None outlives a failed test for long.
const WAITS: &str = r#""$DESK" inbox --session "$SLUG" --wait --timeout 60 > out 2> err"#;
/// The same, and the exit code goes to a file.
const AND_CODE: &str =
    r#""$DESK" inbox --session "$SLUG" --wait --timeout 60 > out 2> err; echo $? > code"#;
/// So that the test knows its number.
const ID: &str = "echo $! > id.new; mv id.new id";

impl Agent<'_> {
    fn start<'a>(h: &'a Home, script: &str, above: bool) -> Agent<'a> {
        let mut c = h.desk();
        let desk = c.get_program().to_owned();
        c = {
            let mut own = Command::new(std::env::current_exe().unwrap());
            for (name, value) in c.get_envs() {
                match value {
                    Some(v) => own.env(name, v),
                    None => own.env_remove(name),
                };
            }
            own
        };
        c.args(["--exact", "stand_in"])
            .env("STAND_IN", h.dir.path())
            .env("SCRIPT", script)
            .env("DESK", desk)
            .env("SLUG", &h.slug)
            .current_dir(h.dir.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        if above {
            c.env("ABOVE", "1");
        }
        let first = spawn(&mut c);
        Agent { h, first }
    }

    /// Start one whose command waits, and see that it does.
    fn waiting<'a>(h: &'a Home, script: &str, above: bool) -> Agent<'a> {
        let a = Agent::start(h, script, above);
        let listening = || {
            let s = Store::open(&h.db).unwrap();
            s.desk(&h.slug).unwrap().activity.listening
        };
        assert!(soon(20 * SEC, || h.path("id").exists() && listening()));
        a
    }

    fn number(&self, name: &str) -> Option<i32> {
        let text = std::fs::read_to_string(self.h.path(name)).ok()?;
        text.trim().parse().ok()
    }

    fn command_runs(&self) -> bool {
        unsafe { libc::kill(self.number("id").unwrap(), 0) == 0 }
    }

    /// SIGKILL: it can tell nobody.
    fn kill(&mut self) {
        unsafe { libc::kill(self.number("agent").unwrap(), libc::SIGKILL) };
        if self.number("agent") == Some(self.first.id() as i32) {
            self.first.wait().unwrap();
        }
    }

    fn kill_the_one_above(&mut self) {
        self.first.kill().unwrap();
        self.first.wait().unwrap();
    }

    /// The user writes, and the command gives it to the agent.
    fn takes_a_message(&self) {
        write(self.h, "Good");
        let said = || std::fs::read_to_string(self.h.path("out")).unwrap();
        let whole = soon(10 * SEC, || said().trim_end().ends_with('}'));
        let why = std::fs::read_to_string(self.h.path("err")).unwrap();
        assert!(whole && said().contains("Good"), "{why}");
        assert!(soon(5 * SEC, || !self.command_runs()));
        assert!(next_look(self.h).is_empty(), "given once");
    }

    /// It ended by itself, and took nothing.
    fn ended_for_nothing(&self) {
        assert!(soon(5 * SEC, || !self.command_runs()), "it still waits");
        assert_eq!(std::fs::read_to_string(self.h.path("out")).unwrap(), "");
        let why = std::fs::read_to_string(self.h.path("err")).unwrap();
        assert!(why.contains("nobody is listening here"), "{why}");
    }
}

impl Drop for Agent<'_> {
    fn drop(&mut self) {
        let _ = self.first.kill();
        let _ = self.first.wait();
        // Only what still runs: a number that is free can be somebody else's soon.
        for name in ["agent", "id"] {
            if let Some(id) = self.number(name).filter(|id| ours(*id)) {
                unsafe { libc::kill(id, libc::SIGKILL) };
            }
        }
    }
}

/// Whether this number is still a program of these tests.
fn ours(id: i32) -> bool {
    let o = Command::new("ps")
        .args(["-o", "command=", "-p", &id.to_string()])
        .output();
    let line = o.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    line.is_ok_and(|l| l.contains("stand_in") || l.contains("drafting-desk"))
}

#[test]
fn a_command_whose_agent_was_killed_ends_and_takes_no_message() {
    let through_a_shell = format!("{WAITS} & {ID}; wait");
    let in_its_place = format!("echo $$ > id; exec {WAITS}");
    let deep = "/bin/sh ./script; exit".to_string();
    for script in [&through_a_shell, &in_its_place, &deep] {
        let h = Home::new();
        let inner = format!("/bin/sh -c '{through_a_shell}'; exit");
        std::fs::write(h.path("script"), inner).unwrap();
        let mut a = Agent::waiting(&h, script, false);
        a.kill();
        let m = write(&h, "Good");
        a.ended_for_nothing();
        assert_eq!(next_look(&h), [m], "{script}");
        assert!(next_look(&h).is_empty(), "and only once");
    }
}

/// It ends by itself, also when the user writes nothing.
#[test]
fn a_command_whose_agent_was_killed_ends_without_a_message_too() {
    let h = Home::new();
    let mut a = Agent::waiting(&h, &format!("{WAITS} & {ID}; wait"), false);
    a.kill();
    a.ended_for_nothing();
}

/// Whoever is still there can start it again: one line, and an exit code that nothing else has.
#[test]
fn a_command_whose_agent_was_killed_says_so_with_a_code_of_its_own() {
    let h = Home::new();
    let mut a = Agent::waiting(&h, &format!("({AND_CODE}) & {ID}; wait"), false);
    a.kill();
    assert!(soon(5 * SEC, || h.path("code").exists()
        && a.number("code").is_some()));
    assert_eq!(a.number("code"), Some(79));
    let why = std::fs::read_to_string(h.path("err")).unwrap();
    assert_eq!(why.lines().count(), 1, "{why}");
    assert!(why.contains("Start it again"), "{why}");
}

/// What stands between them ends, and the agent lives: at once, or while the command waits.
#[test]
fn a_command_goes_on_when_only_the_shell_between_has_ended() {
    for then in ["exit", "sleep 2; exit"] {
        let h = Home::new();
        let a = Agent::waiting(&h, &format!("{WAITS} & {ID}; {then}"), false);
        std::thread::sleep(4 * SEC);
        assert!(a.command_runs(), "after {then}");
        a.takes_a_message();
    }
    // It still knows its agent then.
    let h = Home::new();
    let script = format!("{WAITS} & {ID}; sleep 2; exit");
    let mut a = Agent::waiting(&h, &script, false);
    std::thread::sleep(3 * SEC);
    a.kill();
    a.ended_for_nothing();
}

/// The app that started the agent ends, and the agent goes on without it.
#[test]
fn a_command_goes_on_when_only_the_app_above_its_agent_has_ended() {
    for script in [
        format!("{WAITS} & {ID}; wait"),
        format!("echo $$ > id; exec {WAITS}"),
    ] {
        let h = Home::new();
        let mut a = Agent::waiting(&h, &script, true);
        a.kill_the_one_above();
        std::thread::sleep(3 * SEC);
        assert!(a.command_runs(), "{script}");
        a.takes_a_message();
    }
}

/// As launchd starts one: it never had an agent above it, so none is missed.
#[test]
fn a_command_that_had_no_parent_when_it_began_goes_on_waiting() {
    let h = Home::new();
    // The shells above it have ended for a second when it begins.
    let script = format!("(sleep 1; exec {WAITS}) & {ID}; exit");
    let mut a = Agent::waiting(&h, &script, false);
    a.kill();
    std::thread::sleep(3 * SEC);
    assert!(a.command_runs());
    a.takes_a_message();
}

/// It has taken the messages and writes them out when its agent is killed. More than a pipe holds,
/// so it is in the middle of that until the test reads on.
#[test]
fn a_command_whose_agent_is_killed_while_it_writes_marks_nothing() {
    let h = Home::new();
    let all: Vec<i64> = (0..4)
        .map(|_| write(&h, &"Bread ".repeat(20_000)))
        .collect();
    let out = std::ffi::CString::new(h.path("out").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(out.as_ptr(), 0o600) }, 0);
    let mut a = Agent::start(&h, &format!("{WAITS} & {ID}; wait"), false);
    // It writes.
    let mut out = std::fs::File::open(h.path("out")).unwrap();
    out.read_exact(&mut [0; 1]).unwrap();
    a.kill();
    // To the end, which comes when the command has ended too.
    let mut rest = Vec::new();
    out.read_to_end(&mut rest).unwrap();
    assert!(rest.len() > 400_000, "all was written: {}", rest.len());
    let why = std::fs::read_to_string(h.path("err")).unwrap();
    assert!(why.contains("nobody is listening here"), "{why}");
    assert_eq!(next_look(&h), all);
    assert!(next_look(&h).is_empty());
}

const TOWER: &str = "c01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01d";
const LAPTOP: &str = "3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a";

/// This Mac has the records, and the laptop has joined it.
fn joined(h: &Home) {
    let v = json!({"format": 1, "role": "records", "id": TOWER, "name": "Tower",
        "macs": [{"id": LAPTOP, "name": "Laptop", "sign_off": false}]});
    std::fs::create_dir_all(h.path(".millryte")).unwrap();
    std::fs::write(h.path(".millryte/mac.json"), v.to_string()).unwrap();
}

/// The object for a call of this number from the laptop, with the numbers of its lost answers.
fn from_the_laptop(number: u32, lost: &[u32]) -> String {
    let lost: Vec<String> = lost.iter().map(|n| format!("{n:032x}")).collect();
    json!({"format": 1, "mac": LAPTOP, "mac_name": "Laptop", "here": false, "project": "bakery",
        "workspace": "9f2c1a7b", "session": "5f0e1d2c-0000-4000-8000-000000000001",
        "agent": {"floor": null, "rulebook": null}, "sign_off": false,
        "call": format!("{number:032x}"), "lost": lost})
    .to_string()
}

fn laptop_looks(h: &Home, number: u32, lost: &[u32]) -> Vec<i64> {
    let mut c = inbox(h);
    c.env("MILLRYTE_CALLER", from_the_laptop(number, lost));
    ids(&c.output().unwrap())
}

/// For an agent on another Mac, Millryte is the one that waits here. It is killed while the command
/// waits: what the user writes then stays unread, nobody is shown as listening, and the agent gets
/// it with its next call.
#[test]
fn a_command_for_another_mac_takes_nothing_when_nobody_waits_for_it_any_more() {
    let h = Home::new();
    joined(&h);
    let who = from_the_laptop(1, &[]);
    let script = format!("export MILLRYTE_CALLER='{who}'; ({AND_CODE}) & {ID}; wait");
    let mut millryte = Agent::waiting(&h, &script, false);
    millryte.kill();
    let m = write(&h, "Good");
    assert!(soon(5 * SEC, || millryte.number("code").is_some()));
    assert_eq!(millryte.number("code"), Some(79));
    assert_eq!(std::fs::read_to_string(h.path("out")).unwrap(), "");
    let a = Store::open(&h.db).unwrap().desk(&h.slug).unwrap().activity;
    assert!(!a.listening && a.listeners.is_empty());
    assert_eq!(laptop_looks(&h, 2, &[1]), [m]);
    assert!(laptop_looks(&h, 3, &[]).is_empty(), "and only once");
}

/// An answer was lost, and the one that gives it again is cut off in the middle. Taking back,
/// giving out and marking are one step, so all of it is still owed to the call after that.
#[test]
fn a_lost_answer_counts_as_given_again_only_once_it_is_written() {
    let h = Home::new();
    joined(&h);
    let all: Vec<i64> = (0..4)
        .map(|_| write(&h, &"Bread ".repeat(20_000)))
        .collect();
    assert_eq!(laptop_looks(&h, 1, &[]), all);
    // What is read, and the call that it is noted with.
    let marks = || -> Vec<(i64, String)> {
        let c = h.raw();
        let mut q = c
            .prepare("SELECT message_id, call FROM message_reads JOIN reads_by_call USING (message_id) ORDER BY message_id")
            .unwrap();
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    let before = marks();
    assert_eq!(before.len(), 4);

    let out = std::ffi::CString::new(h.path("out").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(out.as_ptr(), 0o600) }, 0);
    let who = from_the_laptop(2, &[1]);
    let script = format!("export MILLRYTE_CALLER='{who}'; ({AND_CODE}) & {ID}; wait");
    let mut millryte = Agent::start(&h, &script, false);
    let mut out = std::fs::File::open(h.path("out")).unwrap();
    out.read_exact(&mut [0; 1]).unwrap();
    millryte.kill();
    out.read_to_end(&mut Vec::new()).unwrap();
    assert!(soon(5 * SEC, || millryte.number("code").is_some()));
    // Not 0, which would tell Millryte that the first answer is no longer owed.
    assert_eq!(millryte.number("code"), Some(79));
    assert_eq!(marks(), before, "as if the second call had never been");

    assert_eq!(laptop_looks(&h, 3, &[1, 2]), all);
    assert!(laptop_looks(&h, 4, &[]).is_empty(), "and only once");
}

/// SIGTERM comes in the middle of the answer, because nobody listens on the other Mac any more. That
/// says nothing about the reader here: one that is only slow gets all of it, and without one the
/// command ends by itself, before the alarm that would end it, and everything is still owed.
#[test]
fn a_command_that_is_told_to_end_while_it_writes_still_goes_by_its_reader() {
    for reads_on in [true, false] {
        let h = Home::new();
        joined(&h);
        let all: Vec<i64> = (0..4)
            .map(|_| write(&h, &"Bread ".repeat(20_000)))
            .collect();
        // macOS makes a pipe larger when a write finds it full. This one has grown already, so a
        // write that does not wait for its reader is stuck.
        let (mut out, mut writes) = std::io::pipe().unwrap();
        writes.write_all(&[0; 65536]).unwrap();
        out.read_exact(&mut [0; 65536]).unwrap();
        let mut command = inbox(&h);
        command
            .arg("--wait")
            .env("MILLRYTE_CALLER", from_the_laptop(1, &[]))
            .stdout(writes)
            .stderr(Stdio::piped());
        let mut c = spawn(&mut command);
        // It holds the writing end too.
        drop(command);
        let mut said = vec![0; 1];
        out.read_exact(&mut said).unwrap();
        // The pipe is full by then, and the command waits for its reader.
        std::thread::sleep(SEC / 2);
        unsafe { libc::kill(c.id() as i32, libc::SIGTERM) };
        std::thread::sleep(SEC / 2);
        if reads_on {
            out.read_to_end(&mut said).unwrap();
            assert_eq!(ended(&mut c, 5 * SEC).code(), Some(0));
            let v: Value = serde_json::from_slice(&said).unwrap();
            assert_eq!(v["messages"].as_array().unwrap().len(), all.len());
            assert!(laptop_looks(&h, 2, &[]).is_empty(), "marked once");
        } else {
            // With a code of its own, and not ended by a signal.
            assert_eq!(ended(&mut c, 5 * SEC).code(), Some(1));
            let mut why = String::new();
            let mut err = c.stderr.take().unwrap();
            err.read_to_string(&mut why).unwrap();
            assert!(why.contains("nobody reads it"), "{why}");
            assert_eq!(laptop_looks(&h, 2, &[1]), all);
        }
    }
}

/// It waits for the store while its agent is killed. Then it gets the store, and a message is there.
#[test]
fn a_command_whose_agent_is_killed_while_it_waits_for_the_store_takes_nothing() {
    let h = Home::new();
    let mut a = Agent::waiting(&h, &format!("{WAITS} & {ID}; wait"), false);
    let held = write_and_hold(&h);
    std::thread::sleep(2 * SEC);
    a.kill();
    held.execute_batch("COMMIT").unwrap();
    a.ended_for_nothing();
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
