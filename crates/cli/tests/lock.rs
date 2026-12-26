//! `inbox --wait` under the lock the Millryte launcher hands over, with the test playing
//! the launcher and the updater, in a scratch folder.

mod common;

use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

use common::*;
use drafting_desk_store::schema::{version_at, SCHEMA_VERSION};
use drafting_desk_store::{DeveloperMessage, Store};
use serde_json::{json, Value};

fn open_lock(h: &Home) -> File {
    std::fs::create_dir_all(h.path("millryte")).unwrap();
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(h.path("millryte/lock"))
        .unwrap()
}

fn flock(f: &File, how: i32) -> bool {
    unsafe { libc::flock(f.as_raw_fd(), how | libc::LOCK_NB) == 0 }
}

fn journal(h: &Home, state: &str, swaps: i64) {
    let stores = json!([{"tool": "drafting-desk", "from": 9, "to": 10}]);
    write_journal(
        h,
        &json!({"format": 1, "state": state, "owner": "app", "swaps": swaps, "stores": stores})
            .to_string(),
    );
}

fn write_journal(h: &Home, text: &str) {
    std::fs::create_dir_all(h.path("millryte")).unwrap();
    std::fs::write(h.path("millryte/new"), text).unwrap();
    std::fs::rename(h.path("millryte/new"), h.path("millryte/journal.json")).unwrap();
}

/// `inbox --wait`, started as the launcher starts it: holding the lock, on swap 4.
fn waiting(h: &Home, timeout: &str) -> Child {
    journal(h, "none", 4);
    let lock = open_lock(h);
    assert!(flock(&lock, libc::LOCK_SH));
    let fd = lock.as_raw_fd();
    let mut c = inbox(h, timeout);
    c.env("MILLRYTE_LOCK_FD", fd.to_string());
    unsafe {
        c.pre_exec(move || {
            libc::fcntl(fd, libc::F_SETFD, 0);
            Ok(())
        });
    }
    spawn(&mut c)
}

fn inbox(h: &Home, timeout: &str) -> Command {
    let mut c = h.desk();
    c.args([
        "inbox",
        "--session",
        &h.slug,
        "--wait",
        "--timeout",
        timeout,
    ])
    .env("MILLRYTE_SAFE_MODE", "1")
    .env("MILLRYTE_HOME", h.path("millryte"))
    .env("MILLRYTE_SWAPS", "4")
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    c
}

/// Whether no program has the store open: only then does SQLite turn WAL off.
fn nobody_has_it_open(h: &Home) -> bool {
    let c = h.raw();
    let off = c.pragma_update(None, "journal_mode", "DELETE").is_ok();
    if off {
        c.pragma_update(None, "journal_mode", "WAL").unwrap();
    }
    off
}

/// Wait until the command has the store open, however long macOS takes to start it, then
/// see that it keeps it open between looks. SQLite keeps this file only while it is open.
fn keeps_it_open(h: &Home) -> bool {
    let shm = h.path("copy.db-shm");
    soon(20 * SEC, || shm.exists()) && !soon(SEC, || !shm.exists())
}

fn said(c: &mut Child) -> Value {
    let status = ended(c, 20 * SEC);
    assert!(status.success(), "{status}");
    serde_json::from_reader(c.stdout.take().unwrap()).unwrap()
}

fn write_to_agent(h: &Home) {
    Store::open(&h.db)
        .unwrap()
        .developer_says(
            &h.slug,
            DeveloperMessage::Say {
                section: "board".into(),
                reference: None,
                body: "What does it cost?".into(),
            },
        )
        .unwrap();
}

#[test]
fn it_lets_go_and_closes_the_store_between_looks() {
    let h = Home::new();
    let updater = open_lock(&h);
    let mut w = waiting(&h, "30");
    assert!(
        soon(20 * SEC, || flock(&updater, libc::LOCK_EX)),
        "a waiting command holds up an update"
    );
    journal(&h, "holding", 4);
    assert!(nobody_has_it_open(&h), "the store is open");
    // While the updater has it, and while the journal alone says to wait.
    std::thread::sleep(1200 * SEC / 1000);
    flock(&updater, libc::LOCK_UN);
    std::thread::sleep(1200 * SEC / 1000);
    assert!(nobody_has_it_open(&h), "it looked during an update");
    write_journal(&h, "{ half");
    std::thread::sleep(SEC);
    assert!(nobody_has_it_open(&h), "it looked without knowing");
    assert!(w.try_wait().unwrap().is_none());
    // Called off: it goes on, and hears what was written.
    journal(&h, "none", 4);
    write_to_agent(&h);
    let v = said(&mut w);
    assert_eq!(v["messages"][0]["body"], "What does it cost?");
    assert!(v.get("updated").is_none());
}

#[test]
fn without_the_lock_it_waits_as_before() {
    // The control for the test above, and the case of a variable with no file behind it.
    let h = Home::new();
    let _other_file = open_lock(&h);
    journal(&h, "holding", 9);
    for fd in [None, Some("57"), Some("0"), Some("junk")] {
        let mut c = inbox(&h, "3");
        if let Some(fd) = fd {
            c.env("MILLRYTE_LOCK_FD", fd);
        }
        let mut w = spawn(&mut c);
        assert!(keeps_it_open(&h), "{fd:?}: it closed the store");
        let v = said(&mut w);
        assert_eq!(v["timed_out"], true, "{fd:?}: {v}");
    }
}

#[test]
fn it_ends_when_the_app_was_swapped() {
    let h = Home::new();
    let mut w = waiting(&h, "30");
    std::thread::sleep(2 * SEC);
    assert!(w.try_wait().unwrap().is_none());
    journal(&h, "done", 5);
    let v = said(&mut w);
    assert_eq!(v["updated"], true);
    assert_eq!(v["next"], "updated, start me again");
    assert_eq!(v["messages"], json!([]));
}

#[test]
fn it_ends_when_the_stores_version_changed_and_leaves_the_store_alone() {
    for version in [SCHEMA_VERSION + 1, SCHEMA_VERSION - 1] {
        let h = Home::new();
        let mut w = waiting(&h, "30");
        let updater = open_lock(&h);
        assert!(soon(20 * SEC, || flock(&updater, libc::LOCK_EX)));
        h.raw()
            .pragma_update(None, "user_version", version)
            .unwrap();
        flock(&updater, libc::LOCK_UN);
        assert_eq!(said(&mut w)["updated"], true, "version {version}");
        assert_eq!(version_at(&h.db).unwrap(), Some(version));
    }
}

#[test]
fn a_timeout_during_an_update_ends_it_with_75() {
    let h = Home::new();
    let mut w = waiting(&h, "2");
    journal(&h, "backing_up", 4);
    assert_eq!(ended(&mut w, 20 * SEC).code(), Some(75));
    let why = std::io::read_to_string(w.stderr.take().unwrap()).unwrap();
    assert!(why.contains("an update is running"), "{why}");
}

#[test]
fn a_timeout_with_no_update_ends_it_as_before() {
    let h = Home::new();
    let mut w = waiting(&h, "2");
    let v = said(&mut w);
    assert_eq!(v["timed_out"], true);
}

/// The number is open, but it is another file: the variable outlived the lock.
#[test]
fn another_file_at_that_number_is_not_the_lock() {
    let h = Home::new();
    let _lock = open_lock(&h);
    journal(&h, "holding", 9);
    let other = File::open(&h.db).unwrap();
    let fd = other.as_raw_fd();
    let mut c = inbox(&h, "2");
    c.env("MILLRYTE_LOCK_FD", fd.to_string());
    unsafe {
        c.pre_exec(move || {
            libc::fcntl(fd, libc::F_SETFD, 0);
            Ok(())
        });
    }
    let v = said(&mut spawn(&mut c));
    assert_eq!(v["timed_out"], true, "{v}");
}

/// `MILLRYTE_HOME` moves the folder in safe mode only: elsewhere it could point a command
/// at a lock nobody else uses.
#[test]
fn the_folder_moves_in_safe_mode_only() {
    let h = Home::new();
    let lock = open_lock(&h);
    let fd = lock.as_raw_fd();
    let mut c = inbox(&h, "3");
    c.env_remove("MILLRYTE_SAFE_MODE")
        .env("MILLRYTE_LOCK_FD", fd.to_string());
    unsafe {
        c.pre_exec(move || {
            libc::fcntl(fd, libc::F_SETFD, 0);
            Ok(())
        });
    }
    let mut w = spawn(&mut c);
    assert!(keeps_it_open(&h), "it took that file for the lock");
    said(&mut w);
}

/// A program started by a command must not keep the lock after the command has ended.
#[test]
fn a_program_it_leaves_behind_does_not_keep_the_lock() {
    use std::os::unix::fs::PermissionsExt;
    let h = Home::new();
    let (bin, _) = traps(&h, &["open", "xdg-open"]);
    for n in ["open", "xdg-open"] {
        // Stays after the desk has ended, as a browser would.
        std::fs::write(bin.join(n), "#!/bin/sh\ntouch \"$HOME/started\"\nsleep 8\n").unwrap();
        std::fs::set_permissions(bin.join(n), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::create_dir(h.path(".millryte")).unwrap();
    let lock = File::create(h.path(".millryte/lock")).unwrap();
    assert!(flock(&lock, libc::LOCK_SH));
    let fd = lock.as_raw_fd();
    let mut c = h.desk();
    c.args(["serve", "--port", "0"])
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("MILLRYTE_LOCK_FD", fd.to_string())
        .env("MILLRYTE_SWAPS", "0");
    unsafe {
        c.pre_exec(move || {
            libc::fcntl(fd, libc::F_SETFD, 0);
            Ok(())
        });
    }
    let screen = terminal(&mut c);
    let mut child = spawn(&mut c);
    drop(lock);
    let screen = lines(screen);
    while !screen.recv_timeout(10 * SEC).unwrap().contains("auth=") {}
    let started = h.path("started");
    assert!(
        soon(20 * SEC, || started.exists()),
        "no program was started"
    );
    let updater = File::open(h.path(".millryte/lock")).unwrap();
    assert!(!flock(&updater, libc::LOCK_EX), "the desk holds it");
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(
        soon(3 * SEC, || flock(&updater, libc::LOCK_EX)),
        "the program it left behind has the lock"
    );
}

/// Without the launcher there is no lock to go by, only the store itself.
fn by_hand(h: &Home) -> Child {
    let mut c = Command::new(assert_cmd::cargo::cargo_bin!("drafting-desk"));
    c.args(["--db", h.db.to_str().unwrap()])
        .args(["inbox", "--session", &h.slug, "--wait", "--timeout", "30"])
        .env_remove("MILLRYTE_LOCK_FD")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut w = spawn(&mut c);
    std::thread::sleep(2 * SEC);
    assert!(w.try_wait().unwrap().is_none());
    w
}

#[test]
fn run_by_hand_it_ends_too_when_a_newer_version_upgraded_the_store() {
    let h = Home::new();
    let mut w = by_hand(&h);
    h.raw()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    assert_eq!(said(&mut w)["updated"], true);
}

/// The upgrade takes longer than the time between two looks. One of them finds the store as it
/// was, waits to write, and only then meets the new version.
#[test]
fn run_by_hand_it_ends_as_well_when_the_upgrade_is_slow() {
    let h = Home::new();
    let mut w = by_hand(&h);
    let upgrade = h.raw();
    upgrade.execute_batch("BEGIN IMMEDIATE").unwrap();
    upgrade
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    std::thread::sleep(3 * SEC);
    assert!(w.try_wait().unwrap().is_none(), "it ended too early");
    upgrade.execute_batch("COMMIT").unwrap();
    assert_eq!(said(&mut w)["updated"], true);
}
