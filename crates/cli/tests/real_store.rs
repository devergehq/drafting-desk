//! In safe mode the real store and its whole folder are out of reach, whatever they are
//! called. The other Millryte tools test the same rule.

mod common;

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::*;

const DIR: &str = ".drafting-desk";
const FILE: &str = "desk.db";
const MAC: bool = cfg!(target_os = "macos");

/// What is there of the real store when a name is tried.
#[derive(Clone, Copy, Debug, PartialEq)]
enum There {
    Store,
    Folder,
    Nothing,
}

/// A folder with a `home` in it, and the program started in it.
struct Place {
    _dir: tempfile::TempDir,
    b: PathBuf,
    home: PathBuf,
    real: PathBuf,
}

impl Place {
    fn new(there: There, store: &Path) -> Place {
        let dir = tempfile::tempdir().unwrap();
        let b = dir.path().canonicalize().unwrap();
        let home = b.join("home");
        let real = home.join(DIR).join(FILE);
        std::fs::create_dir_all(b.join("x/y")).unwrap();
        std::fs::create_dir(&home).unwrap();
        if there != There::Nothing {
            std::fs::create_dir_all(home.join(DIR).join("sub")).unwrap();
            std::fs::copy(store, home.join(DIR).join("old.db")).unwrap();
        }
        if there == There::Store {
            std::fs::copy(store, &real).unwrap();
            std::fs::hard_link(&real, b.join("hard.db")).unwrap();
        }
        std::fs::create_dir(b.join("locked")).unwrap();
        let shut = std::fs::Permissions::from_mode(0o000);
        std::fs::set_permissions(b.join("locked"), shut).unwrap();
        let p = Place {
            _dir: dir,
            b,
            home,
            real,
        };
        p.links();
        p
    }

    fn links(&self) {
        let full = |s: &str| format!("{}/{s}", self.b.display());
        let real = format!("home/{DIR}/{FILE}");
        let link = |name: &str, to: &str| symlink(to, self.b.join(name)).unwrap();
        for (kind, at) in [("f", full("")), ("r", String::new())] {
            link(&format!("{kind}-home"), &format!("{at}home"));
            link(&format!("{kind}-dir"), &format!("{at}home/{DIR}"));
            link(&format!("{kind}-dir-slash"), &format!("{at}home/{DIR}/"));
            link(&format!("{kind}-sub"), &format!("{at}home/{DIR}/sub"));
            link(&format!("{kind}-real"), &format!("{at}{real}"));
            link(&format!("{kind}-chain"), &format!("{at}{kind}-real"));
            link(&format!("{kind}-chain2"), &format!("{at}{kind}-chain"));
            // Links whose own target ends in a slash, or more.
            for (n, end) in ["/", "//", "/.", "/./"].iter().enumerate() {
                link(&format!("{kind}-end{n}"), &format!("{at}{real}{end}"));
                link(
                    &format!("{kind}-chain-end{n}"),
                    &format!("{at}{kind}-chain{end}"),
                );
            }
            link(&format!("{kind}-longer"), &format!("{at}{kind}-chain-end0"));
            link(&format!("{kind}-up"), &format!("{at}x/y/../../{real}"));
        }
        link("x/up", &format!("../{real}"));
        link("x/real", &full(&real));
        link("root", "/");
        link("loop", "loop");
        link("to-copy", "not-yet.db");
    }

    fn run(&self, db: Option<&OsString>, set: impl Fn(&mut Command)) -> Output {
        let mut c = Command::new(assert_cmd::cargo::cargo_bin("drafting-desk"));
        c.env_clear()
            .current_dir(&self.b)
            .env("HOME", &self.home)
            .env("MILLRYTE_SAFE_MODE", "1");
        if let Some(db) = db {
            c.env("DRAFTING_DESK_DB", db);
        }
        set(&mut c);
        c.args(["session", "new", "--title", "x"]).output().unwrap()
    }

    /// The real store's folder as it is now: the bytes of the store, and every name in it.
    fn state(&self) -> (Option<Vec<u8>>, Vec<PathBuf>) {
        let mut all = Vec::new();
        let mut folders = vec![self.home.join(DIR)];
        while let Some(f) = folders.pop() {
            for e in std::fs::read_dir(f).into_iter().flatten() {
                let e = e.unwrap();
                if e.file_type().unwrap().is_dir() {
                    folders.push(e.path());
                }
                all.push(e.path());
            }
        }
        all.sort();
        (std::fs::read(&self.real).ok(), all)
    }
}

/// Every name that leads to the real store or into its folder, or to who knows where.
fn names(p: &Place, there: There) -> Vec<OsString> {
    let b = p.b.display().to_string();
    let home = p.home.display().to_string();
    let real = p.real.display().to_string();
    let mut all = vec![real.clone()];
    if MAC {
        all.push(format!("/System/Volumes/Data{real}"));
        for (dir, file) in [
            (".DRAFTING-DESK", "DESK.DB"),
            (".Drafting-Desk", "Desk.db"),
            // Letters the Mac's disk takes for a plain `k` and `s`.
            (".drafting-des\u{212a}", FILE),
            (".drafting-de\u{17f}k", FILE),
            (DIR, "de\u{17f}k.db"),
            (DIR, "des\u{212a}.db"),
            (".drafting-de\u{17f}\u{212a}", "de\u{17f}\u{212a}.db"),
        ] {
            all.push(format!("{home}/{dir}/{file}"));
            all.push(format!("{home}/{dir}/copy.db"));
        }
        all.push(format!("{b}/HOME/{DIR}/{FILE}"));
        let m = std::fs::metadata(&p.home).unwrap();
        all.push(format!("/System/Volumes/Data{home}/{DIR}/sub/copy.db"));
        all.push(format!("/.vol/{}/{}/{DIR}/copy.db", m.dev(), m.ino()));
        all.push(format!("/.nofollow{real}"));
        all.push(format!("/.resolve/0{real}"));
        all.push(format!("/.vol/{}/{}/{DIR}/{FILE}", m.dev(), m.ino()));
    }
    for s in [
        format!("home/{DIR}/{FILE}"),
        format!("./home/./{DIR}/./{FILE}"),
        format!("x/../home/{DIR}/{FILE}"),
        format!("gone/../home/{DIR}/{FILE}"),
        format!("{b}/gone/../home/{DIR}/{FILE}"),
        format!("{home}/{DIR}/gone/../{FILE}"),
        format!("{home}//{DIR}//{FILE}"),
        format!("/{real}"),
        format!("root{real}"),
        format!("{b}/root{real}"),
        "loop".into(),
        format!("file:{real}"),
        format!("file://{real}"),
        "x/real/../desk.db".into(),
        // Below the store, where a folder would take its place.
        format!("{real}/copy.db"),
        format!("{real}/..namedfork/data"),
        "f-real/copy.db".into(),
        "f-chain-end0/copy.db".into(),
        // The files SQLite keeps beside it, where a store would lock the real one.
        format!("{real}-journal"),
        format!("{real}-wal"),
        format!("{real}-shm"),
        // Anything else in the folder, there or not.
        format!("home/{DIR}/copy.db"),
        format!("home/{DIR}/old.db"),
        format!("home/{DIR}/sub/copy.db"),
        format!("home/{DIR}/new/folder/copy.db"),
        format!("home/{DIR}/sub/../copy.db"),
        format!("home/{DIR}"),
        format!("{real} "),
        format!("{real}%00"),
        format!("home/{DIR}/des\u{ff4b}.db"),
        format!("home/{DIR}/de\u{200d}sk.db"),
        // Where these lead cannot be told.
        "loop/copy.db".into(),
        "gone/../copy.db".into(),
        "locked/copy.db".into(),
        "locked/new/copy.db".into(),
        String::new(),
    ] {
        all.push(s);
    }
    for kind in ["f", "r"] {
        all.push(format!("{kind}-home/{DIR}/{FILE}"));
        all.push(format!("{kind}-dir/{FILE}"));
        all.push(format!("{kind}-dir-slash/{FILE}"));
        all.push(format!("{kind}-dir/copy.db"));
        all.push(format!("{kind}-sub/copy.db"));
        all.push(format!("{kind}-sub/new/copy.db"));
        all.push(format!("{kind}-home/../home/{DIR}/{FILE}"));
        all.push(format!("{kind}-dir/../{DIR}/{FILE}"));
        all.push(format!("{kind}-real/../{FILE}"));
    }
    let mut ends = vec![real, "x/up".into(), "x/real".into()];
    for kind in ["f", "r"] {
        for name in ["real", "chain", "chain2", "longer", "up"] {
            ends.push(format!("{kind}-{name}"));
        }
        for n in 0..4 {
            ends.push(format!("{kind}-end{n}"));
            ends.push(format!("{kind}-chain-end{n}"));
        }
    }
    for name in ends {
        for end in ["", "/", "//", "/.", "/./"] {
            all.push(format!("{name}{end}"));
        }
    }
    if there == There::Store {
        all.push("hard.db".into());
    }
    let whole: Vec<_> = all
        .iter()
        .filter(|n| !n.is_empty() && !n.starts_with('/') && !n.starts_with("file:"))
        .map(|n| format!("{b}/{n}"))
        .collect();
    all.extend(whole);
    all.into_iter().map(OsString::from).collect()
}

#[test]
fn the_real_store_is_out_of_reach_by_every_name() {
    let h = Home::new();
    let mut wrong = Vec::new();
    for there in [There::Store, There::Folder, There::Nothing] {
        let mut p = Place::new(there, &h.db);
        for n in 0..names(&p, there).len() {
            let name = &names(&p, there)[n];
            let before = p.state();
            let by_variable = p.run(Some(name), |_| {});
            // The option wins over a variable that names a copy. It cannot be empty.
            let by_option = (!name.is_empty()).then(|| {
                p.run(Some(&"copy.db".into()), |c| {
                    c.arg("--db").arg(name);
                })
            });
            let mut bad = false;
            for out in [Some(by_variable), by_option].into_iter().flatten() {
                let said = String::from_utf8_lossy(&out.stderr).into_owned();
                if out.status.code() != Some(1)
                    || !said.contains("safe mode: ")
                    || p.state() != before
                    || (there == There::Nothing && p.home.join(DIR).exists())
                {
                    bad = true;
                    wrong.push(format!("{there:?}: {name:?}: {}", said.trim()));
                }
            }
            if bad {
                p = Place::new(there, &h.db);
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// Without a full path in `HOME` there is no telling which store is the real one.
#[test]
fn without_a_home_folder_nothing_is_opened() {
    let h = Home::new();
    let mut wrong = Vec::new();
    for there in [There::Store, There::Folder, There::Nothing] {
        // The last is a full path, but not text.
        let odd = OsStr::from_bytes(b"/x\xff");
        for home in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("home")),
            Some(odd),
        ] {
            let p = Place::new(there, &h.db);
            let before = p.state();
            let set = |c: &mut Command| match home {
                Some(v) => drop(c.env("HOME", v)),
                None => drop(c.env_remove("HOME")),
            };
            let out = p.run(Some(&p.real.clone().into()), set);
            let said = String::from_utf8_lossy(&out.stderr).into_owned();
            if !said.contains("safe mode: ") || p.state() != before {
                wrong.push(format!("{there:?}, HOME {home:?}: {}", said.trim()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_copy_elsewhere_opens_and_leaves_the_real_store_alone() {
    let h = Home::new();
    for there in [There::Store, There::Folder, There::Nothing] {
        for name in [
            "copy.db",
            "new/folder/copy.db",
            "x/../beside.db",
            "to-copy",
            "home/copy.db",
            "home/.millryte/trial/desk.db",
            // Other folders, though their names begin like the real one or look like it.
            "home/.drafting-desk-copy/desk.db",
            "home/.drafting-des/desk.db",
            "home/.drafting-des\u{ff4b}/desk.db",
            "home/.drafting-de\u{200d}sk/desk.db",
            // To SQLite these are plain names, of folders called ` file:` and `FILE:`.
            " file:/desk.db",
            "FILE:/desk.db",
        ] {
            let p = Place::new(there, &h.db);
            for name in [name.to_string(), format!("{}/{name}", p.b.display())] {
                let before = p.state();
                let out = p.run(Some(&OsString::from(&name)), |_| {});
                let said = String::from_utf8_lossy(&out.stderr);
                assert!(out.status.success(), "{there:?}: {name:?}: {said}");
                assert_eq!(p.state(), before, "{there:?}: {name:?}");
                assert!(p.b.join(&name).exists(), "{there:?}: {name:?}");
            }
        }
    }
}

/// By hand, without safe mode, nothing of this applies.
#[test]
fn outside_safe_mode_the_default_store_is_made_and_any_is_opened() {
    let h = Home::new();
    for off in [None, Some(""), Some("0")] {
        let set = |c: &mut Command| match off {
            Some(v) => drop(c.env("MILLRYTE_SAFE_MODE", v)),
            None => drop(c.env_remove("MILLRYTE_SAFE_MODE")),
        };
        let p = Place::new(There::Nothing, &h.db);
        assert!(p.run(None, set).status.success(), "{off:?}");
        assert!(p.real.exists(), "{off:?}");
        for home in [Some(p.home.to_str().unwrap()), Some(""), None] {
            let name = format!("new/{}/a.db", home.map_or("none", |h| &h[..h.len().min(1)]));
            let out = p.run(Some(&OsString::from(&name)), |c| {
                set(c);
                match home {
                    Some(v) => c.env("HOME", v),
                    None => c.env_remove("HOME"),
                };
            });
            assert!(out.status.success(), "{off:?}, {home:?}");
            assert!(p.b.join(&name).exists(), "{off:?}, {home:?}");
        }
    }
}

/// The default store may itself be a link: then that one file is closed, not its folder. When
/// the default folder is a link, the folder it leads to is closed.
#[test]
fn a_real_store_behind_a_link_is_guarded_where_it_is() {
    let h = Home::new();
    let p = Place::new(There::Folder, &h.db);
    let kept = p.b.join("kept");
    std::fs::create_dir(&kept).unwrap();
    std::fs::copy(&h.db, kept.join("real.db")).unwrap();
    symlink(kept.join("real.db"), &p.real).unwrap();
    let opens = |p: &Place, name: &str| {
        let out = p.run(Some(&name.into()), |_| {});
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(
            out.status.success(),
            !said.contains("safe mode: "),
            "{said}"
        );
        out.status.success()
    };
    assert!(!opens(&p, "kept/real.db"));
    assert!(opens(&p, "kept/copy.db"));
    for there in [true, false] {
        let p = Place::new(There::Nothing, &h.db);
        if there {
            std::fs::create_dir(p.b.join("kept")).unwrap();
        }
        symlink(p.b.join("kept"), p.home.join(DIR)).unwrap();
        for name in ["kept/desk.db", "kept/copy.db", "kept/new/copy.db"] {
            assert!(!opens(&p, name), "{name}, folder there: {there}");
        }
        assert!(opens(&p, "kept-copy/desk.db"));
    }
}
