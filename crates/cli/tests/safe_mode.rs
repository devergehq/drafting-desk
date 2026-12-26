//! `MILLRYTE_SAFE_MODE`: a copy never touches the real store and never acts outside itself.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use common::*;

/// A home with a real store at the default path.
fn with_real_store() -> (Home, PathBuf) {
    let h = Home::new();
    std::fs::create_dir(h.path(".drafting-desk")).unwrap();
    let real = h.path(".drafting-desk/desk.db");
    std::fs::copy(&h.db, &real).unwrap();
    (h, real)
}

fn safe(h: &Home) -> Command {
    let mut c = h.desk();
    c.env("MILLRYTE_SAFE_MODE", "1");
    c
}

fn refused(c: &mut Command, why: &str) {
    // With a limit: a server that is not refused would run for ever.
    c.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = spawn(c);
    let status = ended(&mut child, 10 * SEC);
    let said = std::io::read_to_string(child.stderr.take().unwrap()).unwrap();
    assert_eq!(status.code(), Some(1), "{why}: {said}");
    assert!(said.contains("safe mode: "), "{why}: {said}");
}

#[test]
fn the_real_store_is_refused_by_every_name() {
    let (h, real) = with_real_store();
    let link = h.path("link.db");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let hard = h.path("hard.db");
    std::fs::hard_link(&real, &hard).unwrap();
    let round = h.path(".drafting-desk/../.drafting-desk/desk.db");
    let before = std::fs::read(&real).unwrap();
    let new = ["session", "new", "--title", "x"];
    for p in [&real, &link, &hard, &round] {
        let why = p.display().to_string();
        refused(safe(&h).arg("--db").arg(p).args(new), &why);
        refused(safe(&h).env("DRAFTING_DESK_DB", p).args(new), &why);
        // A read is refused too, and `--db` wins over a variable that names a copy.
        refused(safe(&h).arg("--db").arg(p).args(["session", "list"]), &why);
        refused(
            safe(&h).arg("--db").arg(p).args(["serve", "--port", "0"]),
            &why,
        );
    }
    // SQLite would read this as an address, and open the real store.
    for more in ["", "?mode=ro"] {
        let p = format!("file:{}{more}", real.display());
        refused(safe(&h).args(["--db", &p, "session", "list"]), &p);
        refused(safe(&h).env("DRAFTING_DESK_DB", &p).args(new), &p);
    }
    refused(
        safe(&h).env_remove("DRAFTING_DESK_DB").args(new),
        "not named",
    );
    refused(
        safe(&h).env("DRAFTING_DESK_DB", "").args(new),
        "named as nothing",
    );
    assert_eq!(std::fs::read(&real).unwrap(), before);
    assert!(!h.path(".drafting-desk/desk.db-wal").exists());
    // The copy works.
    assert!(safe(&h).args(new).output().unwrap().status.success());
}

#[test]
fn a_real_store_that_is_not_there_yet_is_not_made() {
    let h = Home::new();
    let real = h.path(".drafting-desk/desk.db");
    let new = ["session", "new", "--title", "x"];
    let far = h.path("far.db");
    std::os::unix::fs::symlink("loop", h.path("loop")).unwrap();
    let home = h.dir.path().canonicalize().unwrap();
    let other_name = match cfg!(target_os = "macos") {
        true => Path::new("/System/Volumes/Data")
            .join(home.strip_prefix("/").unwrap())
            .join(".drafting-desk/desk.db"),
        false => real.clone(),
    };
    std::os::unix::fs::symlink(&real, &far).unwrap();
    for p in [
        &real,
        &far,
        &h.path(".DRAFTING-DESK/desk.db"),
        &h.path("x/../.drafting-desk/desk.db"),
        &h.path(".drafting-desk/../.drafting-desk/desk.db"),
        &PathBuf::from(".drafting-desk/desk.db"),
        &h.path("missing/../.drafting-desk/desk.db"),
        &h.path("loop"),
        // The other name macOS has for the same folder. Elsewhere it is not there at all.
        &other_name,
        // Letters the Mac's file system takes for a plain `s` and `k`.
        &h.path(".drafting-de\u{17f}k/desk.db"),
        &h.path(".drafting-des\u{212a}/desk.db"),
        &h.path(".drafting-desk/de\u{17f}\u{212a}.db"),
    ] {
        let mut c = safe(&h);
        c.current_dir(h.dir.path()).arg("--db").arg(p).args(new);
        refused(&mut c, &format!("no folder yet: {}", p.display()));
    }
    assert!(!h.path(".drafting-desk").exists(), "it made the folder");
    std::fs::create_dir(h.path(".drafting-desk")).unwrap();
    let link = h.path("link.db");
    std::os::unix::fs::symlink(Path::new(".drafting-desk/desk.db"), &link).unwrap();
    for p in [
        &real,
        &link,
        &h.path(".drafting-desk/../.drafting-desk/desk.db"),
        &h.path(".drafting-desk/DESK.db"),
    ] {
        refused(
            safe(&h).arg("--db").arg(p).args(new),
            &p.display().to_string(),
        );
    }
    assert!(!real.exists());
}

#[test]
fn the_real_store_ends_from_app_with_78() {
    let (h, real) = with_real_store();
    let mut c = safe(&h);
    c.env("DRAFTING_DESK_DB", &real);
    let mut s = Served::with(c, r#","changes":false"#);
    assert_eq!(ended(&mut s.child, 5 * SEC).code(), Some(78));
}

#[test]
fn by_hand_a_copy_takes_no_real_desks_name() {
    let h = Home::new();
    for name in [
        "drafting-desk.localhost",
        "floor.localhost",
        "dd.example.local",
    ] {
        refused(
            safe(&h).args(["serve", "--port", "0", "--hostname", name]),
            name,
        );
    }
    let mut c = safe(&h);
    c.args(["serve", "--port", "0", "--hostname", "dd-1642.localhost"])
        .stdout(Stdio::piped());
    let mut child = spawn(&mut c);
    let out = lines(child.stdout.take().unwrap());
    let first = out.recv_timeout(10 * SEC);
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(first.unwrap().contains("dd-1642.localhost"));
}

#[test]
fn it_is_off_when_empty_or_0() {
    let (h, real) = with_real_store();
    for (v, code) in [("", 0), ("0", 0), ("1", 1), ("no", 1)] {
        let out = h
            .desk()
            .env("DRAFTING_DESK_DB", &real)
            .env("MILLRYTE_SAFE_MODE", v)
            .args(["session", "list"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{v:?}");
    }
}

/// By hand at a terminal the copy still prints its link, and leaves the browser alone.
#[test]
fn no_browser_is_opened() {
    // First without safe mode, to see how long this machine takes to start one.
    let mut took = SEC;
    for on in [false, true] {
        let h = Home::new();
        let (bin, ran) = traps(&h, &["open", "xdg-open", "gh", "git", "floor"]);
        let mut c = h.desk();
        c.args(["serve", "--port", "0"])
            .env("MILLRYTE_SAFE_MODE", if on { "1" } else { "" })
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()));
        let screen = terminal(&mut c);
        let mut child = spawn(&mut c);
        let screen = lines(screen);
        while !screen.recv_timeout(10 * SEC).unwrap().contains("auth=") {}
        let start = Instant::now();
        let limit = if on { SEC + 3 * took } else { 20 * SEC };
        let opened = soon(limit, || ran.exists());
        took = start.elapsed();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(opened, !on, "safe mode {on}");
    }
}
