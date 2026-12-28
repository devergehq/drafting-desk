//! Store versions: a newer store is refused untouched, the known one is opened without a
//! write, and an older one is upgraded once, under the write lock.

use std::path::{Path, PathBuf};

use drafting_desk_store::schema::{self, SCHEMA_VERSION};
use drafting_desk_store::*;
use rusqlite::Connection;

fn idea(title: &str) -> NewSession {
    NewSession {
        title: title.into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: String::new(),
        tier: Tier::Lite,
        area: None,
    }
}

fn beside(db: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", db.display()))
}

fn place(name: &str, ends: &[&str]) -> Place {
    Place {
        name: name.into(),
        ends: ends.iter().map(|e| e.to_string()).collect(),
    }
}

fn version_of(db: &Path) -> i64 {
    schema::version_at(db).unwrap().unwrap()
}

/// What a killed program leaves: the files copied while its connection is still open.
fn left_by_a_kill(from: &Path, to: &Path) {
    for s in ["", "-wal", "-journal"] {
        if beside(from, s).exists() {
            std::fs::copy(beside(from, s), beside(to, s)).unwrap();
        }
    }
}

fn refused(db: &Path) {
    let e = Store::open(db).err().expect("a newer store is refused");
    assert!(
        matches!(e, StoreError::Newer { found } if found == SCHEMA_VERSION + 1),
        "{e}"
    );
    let said = e.to_string();
    for part in [
        format!("version {}", SCHEMA_VERSION + 1),
        format!("reads up to {SCHEMA_VERSION}"),
        format!("Drafting Desk {}", env!("CARGO_PKG_VERSION")),
        "Nothing was changed".into(),
    ] {
        assert!(said.contains(&part), "{said}");
    }
}

#[test]
fn a_newer_store_is_refused_and_not_a_byte_changes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    Store::open(&db)
        .unwrap()
        .create_session(idea("Kept"))
        .unwrap();
    Connection::open(&db)
        .unwrap()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    let before = std::fs::read(&db).unwrap();
    refused(&db);
    refused(&db);
    assert_eq!(std::fs::read(&db).unwrap(), before);
}

#[test]
fn a_newer_store_is_refused_when_its_number_is_still_in_the_wal() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live.db");
    let db = dir.path().join("desk.db");
    drop(Store::open(&live).unwrap());
    let newer = Connection::open(&live).unwrap();
    newer
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    left_by_a_kill(&live, &db);
    let read = || {
        (
            std::fs::read(&db).unwrap(),
            std::fs::read(beside(&db, "-wal")).unwrap(),
        )
    };
    let before = read();
    assert!(!before.1.is_empty(), "the number is in the -wal");
    refused(&db);
    refused(&db);
    assert!(read() == before, "the store or its -wal changed");
}

/// A store that is not in WAL mode, with a large write cut off in the middle.
fn cut_off(dir: &Path, version: i64) -> PathBuf {
    let live = dir.join("live.db");
    Store::open(&live)
        .unwrap()
        .create_session(idea("Whole"))
        .unwrap();
    let c = Connection::open(&live).unwrap();
    c.pragma_update(None, "journal_mode", "DELETE").unwrap();
    c.pragma_update(None, "user_version", version).unwrap();
    // A small cache, so the half-done write reaches the file before it is committed.
    c.pragma_update(None, "cache_size", 5).unwrap();
    c.execute_batch(
        "BEGIN IMMEDIATE;
         UPDATE sessions SET source_text = 'half';
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
         INSERT INTO sessions (slug, title, source_kind, tier, source_text, created_at, updated_at)
         SELECT 'half-' || i, 'Half', 'idea', 'lite', hex(zeroblob(200)), '', '' FROM n;",
    )
    .unwrap();
    let db = dir.join("desk.db");
    left_by_a_kill(&live, &db);
    assert!(beside(&db, "-journal").exists());
    let e = schema::version_at(&db).expect_err("a read-only open cannot roll it back");
    assert!(schema::needs_recovery(&e), "{e}");
    db
}

#[test]
fn a_write_that_was_cut_off_is_undone_and_the_store_opens() {
    let dir = tempfile::tempdir().unwrap();
    let db = cut_off(dir.path(), SCHEMA_VERSION);
    let s = Store::open(&db).unwrap();
    let all = s.list_sessions().unwrap();
    assert_eq!(all.len(), 1, "no half-written rows");
    assert_eq!(s.session("whole").unwrap().source_text, "");
}

#[test]
fn a_newer_store_with_a_write_cut_off_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let db = cut_off(dir.path(), SCHEMA_VERSION + 1);
    refused(&db);
    assert_eq!(version_of(&db), SCHEMA_VERSION + 1);
}

#[test]
fn opening_a_store_at_the_known_version_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    Store::open(&db)
        .unwrap()
        .create_session(idea("Kept"))
        .unwrap();
    // Not in WAL mode, as a restored copy can be: even that is left as it is.
    Connection::open(&db)
        .unwrap()
        .pragma_update(None, "journal_mode", "DELETE")
        .unwrap();
    let before = std::fs::read(&db).unwrap();
    let watcher = Connection::open(&db).unwrap();
    let changes = || -> i64 {
        watcher
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap()
    };
    let was = changes();
    assert_eq!(Store::open(&db).unwrap().list_sessions().unwrap().len(), 1);
    assert_eq!(changes(), was, "another connection committed something");
    assert_eq!(std::fs::read(&db).unwrap(), before);
}

#[test]
fn a_store_at_the_known_version_opens_while_another_program_writes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    drop(Store::open(&db).unwrap());
    let other = Connection::open(&db).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let start = std::time::Instant::now();
    Store::open(&db).unwrap();
    assert!(start.elapsed().as_secs() < 4, "it asked for the write lock");
}

#[test]
fn programs_that_open_a_new_or_old_store_at_once_all_succeed() {
    for old in [false, true] {
        for round in 0..5 {
            let dir = tempfile::tempdir().unwrap();
            let db = dir.path().join("desk.db");
            if old {
                let c = Connection::open(&db).unwrap();
                c.execute_batch(schema::SCHEMA).unwrap();
                c.pragma_update(None, "user_version", 1).unwrap();
            }
            let gate = std::sync::Barrier::new(8);
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| {
                        gate.wait();
                        if let Err(e) = Store::open(&db) {
                            panic!("old {old}, round {round}: {e}");
                        }
                    });
                }
            });
            assert_eq!(version_of(&db), SCHEMA_VERSION);
        }
    }
}

#[test]
fn an_upgrade_that_fails_leaves_the_store_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let c = Connection::open(&db).unwrap();
    c.execute_batch(schema::SCHEMA).unwrap();
    // A view where version 8 wants a table: its guard cannot be put on it.
    c.execute_batch("CREATE VIEW refs AS SELECT 1 AS id; PRAGMA user_version = 1;")
        .unwrap();
    let tables = || -> i64 {
        c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
            .unwrap()
    };
    let before = tables();
    // It was copied first, and each try would leave one more.
    for _ in 0..3 {
        assert!(Store::open(&db).is_err());
        assert_eq!(kept(dir.path()), Vec::<PathBuf>::new());
    }
    assert_eq!(tables(), before, "half an upgrade was kept");
    assert_eq!(version_of(&db), 1);
}

#[test]
fn a_path_is_a_path_and_never_an_address() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.db");
    drop(Store::open(&real).unwrap());
    let before = std::fs::read(&real).unwrap();
    let odd = dir.path().join("file:real.db?mode=rwc");
    Store::open(&odd)
        .unwrap()
        .create_session(idea("Elsewhere"))
        .unwrap();
    assert!(odd.exists());
    assert_eq!(std::fs::read(&real).unwrap(), before);
}

/// Version 0.8.0 sets the number back to 9 and leaves the Linear tables in place. A store that
/// it made itself has no such tables. Both come up to date, with every row kept.
#[test]
fn a_version_9_store_is_upgraded_with_or_without_the_linear_tables() {
    for has_tables in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("desk.db");
        let mut s = Store::open(&db).unwrap();
        s.create_project("sample", "Sample", "", "").unwrap();
        s.create_session(idea("Kept")).unwrap();
        drop(s);
        let c = Connection::open(&db).unwrap();
        c.execute_batch(
            "INSERT INTO linear_links (session_id, position, item_kind, item_num, role, imported_at)
             SELECT id, 1, 'sheet', 1, 'ticket', '' FROM sessions;
             INSERT INTO linear_tickets
             SELECT id, 'DEV-1', 'One', 'Todo', 'unstarted', NULL, NULL, '', '' FROM projects;
             PRAGMA user_version = 9;",
        )
        .unwrap();
        if !has_tables {
            c.execute_batch("DROP TABLE linear_links; DROP TABLE linear_tickets;")
                .unwrap();
        }
        let s = Store::open(&db).unwrap();
        assert_eq!(s.list_sessions().unwrap().len(), 1);
        assert_eq!(version_of(&db), SCHEMA_VERSION);
        for table in ["linear_links", "linear_tickets"] {
            let n: i64 = c
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, i64::from(has_tables), "{table}");
        }
    }
}

/// Version 10 has no table for the presses already recorded.
#[test]
fn a_version_10_store_can_note_presses_once_it_is_upgraded() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let slug = Store::open(&db)
        .unwrap()
        .create_session(idea("Kept"))
        .unwrap()
        .slug;
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "DROP INDEX links_by_target; DROP TABLE withdrawal_answers; DROP TABLE withdrawals; DROP TABLE heard_answers; DROP TABLE heard; DROP TABLE settled_before; DROP TABLE edits; DROP TABLE changes; DROP TABLE earlier; DROP TABLE presses; PRAGMA user_version = 10;",
        )
        .unwrap();
    let mut s = Store::open(&db).unwrap();
    assert!(s.session(&slug).is_ok());
    for again in [false, true] {
        let (_, was) = s
            .once(Some("0123456789abcdef"), &place("say", &[]), "x", |_| {
                Ok("done".into())
            })
            .unwrap();
        assert_eq!(was, again);
    }
}

/// Every row of these tables, as text.
fn rows_of(db: &Path, tables: &[String]) -> Vec<String> {
    let c = Connection::open(db).unwrap();
    let mut out = Vec::new();
    for t in tables {
        let mut stmt = c
            .prepare(&format!("SELECT * FROM {t} ORDER BY rowid"))
            .unwrap();
        let n = stmt.column_count();
        let mut rows = stmt.query([]).unwrap();
        while let Some(r) = rows.next().unwrap() {
            let cells: Vec<_> = (0..n).map(|i| r.get_ref(i).unwrap()).collect();
            out.push(format!("{t} {cells:?}"));
        }
    }
    out
}

fn tables_of(db: &Path) -> Vec<String> {
    let c = Connection::open(db).unwrap();
    let mut stmt = c
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    let names = stmt.query_map([], |r| r.get(0)).unwrap();
    names.map(|n| n.unwrap()).collect()
}

/// Version 11 replaced and withdrew confirmed items at once. What it did stays done: the upgrade
/// adds its tables, changes no row, and asks nothing about it.
#[test]
fn a_version_11_store_keeps_every_row_and_asks_about_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let slug = s.create_session(idea("Tram stops")).unwrap().slug;
    let items = r#"{"requirements":[
        {"kind":"criterion","origin":"ticket","text":"Every stop has a roof."},
        {"kind":"criterion","origin":"ticket","text":"Every stop has a lamp."},
        {"kind":"criterion","origin":"ticket","text":"Every stop has a bench."}],
      "decisions":[
        {"title":"Glass","context":"","chosen":{"label":"glass"},"req":["R-1"]},
        {"title":"Steel","context":"","chosen":{"label":"steel"},"req":["R-1"]}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    s.confirm_all(&slug, "nora").unwrap();
    drop(s);
    let c = Connection::open(&db).unwrap();
    c.execute_batch(
        "INSERT INTO amendments (requirement_id, revision, previous_text, new_text, reason, created_at)
         SELECT id, 2, text, 'Every stop has two lamps.', 'Dark.', created_at FROM requirements WHERE num = 2;
         UPDATE requirements SET text = 'Every stop has two lamps.', revision = 2 WHERE num = 2;
         UPDATE requirements SET withdrawn_reason = 'No budget.' WHERE num = 3;
         UPDATE decisions SET superseded_by = (SELECT id FROM decisions WHERE num = 2) WHERE num = 1;
         DROP INDEX links_by_target; DROP TABLE withdrawal_answers; DROP TABLE withdrawals; DROP TABLE heard_answers; DROP TABLE heard; DROP TABLE settled_before; DROP TABLE edits; DROP TABLE changes; DROP TABLE earlier; PRAGMA user_version = 11;",
    )
    .unwrap();
    drop(c);
    let tables = tables_of(&db);
    let before = rows_of(&db, &tables);
    assert!(before.len() > 6, "{before:?}");

    let s = Store::open(&db).unwrap();
    assert_eq!(version_of(&db), SCHEMA_VERSION);
    assert_eq!(rows_of(&db, &tables), before);
    let added: Vec<String> = tables_of(&db)
        .into_iter()
        .filter(|t| !tables.contains(t))
        .collect();
    assert_eq!(
        added,
        [
            "changes",
            "earlier",
            "edits",
            "heard",
            "heard_answers",
            "settled_before",
            "withdrawal_answers",
            "withdrawals"
        ]
    );
    assert!(rows_of(&db, &added).is_empty());
    let p = s.package(&slug).unwrap();
    assert!(p.waiting_changes().is_empty());
    let status: Vec<Status> = p.requirements.iter().map(|r| r.status).collect();
    use Status::{Confirmed, NeedsReconfirm, Withdrawn};
    assert_eq!(status, [Confirmed, NeedsReconfirm, Withdrawn]);
    assert_eq!(p.decisions[0].status, Status::Superseded);
}

/// Version 12 asked about replacing and withdrawing. What it asked is still asked, as it was.
#[test]
fn a_version_12_store_keeps_every_row_and_what_it_asks() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let slug = s.create_session(idea("Tram stops")).unwrap().slug;
    let items = r#"{"requirements":[
        {"kind":"criterion","origin":"ticket","text":"Every stop has a roof."},
        {"kind":"criterion","origin":"ticket","text":"Every stop has a lamp."}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    s.confirm_all(&slug, "nora").unwrap();
    s.withdraw(&slug, "R-2", "No budget.").unwrap();
    let asked = s.package(&slug).unwrap().requirements[1].waiting.clone();
    assert_eq!(asked.as_ref().unwrap().edit, None);
    drop(s);
    Connection::open(&db)
        .unwrap()
        .execute_batch("DROP INDEX links_by_target; DROP TABLE withdrawal_answers; DROP TABLE withdrawals; DROP TABLE heard_answers; DROP TABLE heard; DROP TABLE settled_before; DROP TABLE edits; PRAGMA user_version = 12;")
        .unwrap();
    let tables = tables_of(&db);
    let before = rows_of(&db, &tables);

    let s = Store::open(&db).unwrap();
    assert_eq!(version_of(&db), SCHEMA_VERSION);
    assert_eq!(rows_of(&db, &tables), before);
    assert!(rows_of(&db, &["edits".to_string()]).is_empty());
    let p = s.package(&slug).unwrap();
    assert_eq!(p.requirements[1].waiting, asked);
    assert!(p.requirements.iter().all(|r| r.status == Status::Confirmed));
    assert_eq!(kept(dir.path()).len(), 1);
}

/// In version 13 a question stayed settled when its decision was withdrawn. It opens with the
/// upgrade, because its state is worked out: no row is changed for it.
#[test]
fn a_version_13_store_keeps_every_row_and_opens_what_nothing_settles() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let slug = s.create_session(idea("Tram stops")).unwrap().slug;
    let items = r#"{"requirements":[{"kind":"criterion","origin":"ticket","text":"Every stop has a roof."}],
        "decisions":[{"title":"Steel roofs","chosen":{"label":"A","summary":"Steel"},
            "req":["R-1"]}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    let option = |label: &str| PointOption {
        label: label.into(),
        title: "A roof".into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    s.add_point(
        &slug,
        NewPoint {
            label: String::new(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: "Roofs".into(),
            question: "Which roof?".into(),
            context: String::new(),
            options: vec![option("A"), option("B")],
            requirements: vec![],
        },
    )
    .unwrap();
    s.withdraw(&slug, "D-1", "No budget.").unwrap();
    drop(s);
    // Before version 15 a decision could settle a question that nobody had answered.
    Connection::open(&db)
        .unwrap()
        .execute_batch("UPDATE points SET resolved_by = 1;")
        .unwrap();
    Connection::open(&db)
        .unwrap()
        .execute_batch("DROP INDEX links_by_target; DROP TABLE withdrawal_answers; DROP TABLE withdrawals; DROP TABLE heard_answers; DROP TABLE heard; DROP TABLE settled_before; PRAGMA user_version = 13;")
        .unwrap();
    let tables = tables_of(&db);
    let before = rows_of(&db, &tables);

    let s = Store::open(&db).unwrap();
    assert_eq!(version_of(&db), SCHEMA_VERSION);
    assert_eq!(rows_of(&db, &tables), before);
    let q = s.desk(&slug).unwrap().points.remove(0);
    assert_eq!((q.state, q.resolved_by), (PointState::Open, None));
    assert_eq!(q.settled_before[0].decision, "D-1");
    assert_eq!(kept(dir.path()).len(), 1);
}

#[test]
fn a_version_14_store_keeps_every_row_and_what_was_settled_without_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let slug = s.create_session(idea("Tram stops")).unwrap().slug;
    let items = r#"{"requirements":[{"kind":"criterion","origin":"ticket","text":"Every stop has a roof."}],
        "decisions":[{"title":"Steel roofs","chosen":{"label":"A","summary":"Steel"},
            "req":["R-1"]}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    let option = |label: &str| PointOption {
        label: label.into(),
        title: "A roof".into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    let ask = |s: &mut Store| {
        let point = NewPoint {
            label: String::new(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: "Roofs".into(),
            question: "Which roof?".into(),
            context: String::new(),
            options: vec![option("A"), option("B")],
            requirements: vec![],
        };
        s.add_point(&slug, point).unwrap()
    };
    ask(&mut s);
    drop(s);
    Connection::open(&db)
        .unwrap()
        .execute_batch("UPDATE points SET resolved_by = 1; DROP INDEX links_by_target; DROP TABLE withdrawal_answers; DROP TABLE withdrawals; DROP TABLE heard_answers; DROP TABLE heard; PRAGMA user_version = 14;")
        .unwrap();
    let tables = tables_of(&db);
    let before = rows_of(&db, &tables);

    let mut s = Store::open(&db).unwrap();
    assert_eq!(version_of(&db), SCHEMA_VERSION);
    assert_eq!(rows_of(&db, &tables), before);
    let q = s.desk(&slug).unwrap().points.remove(0);
    assert_eq!(q.state, PointState::Resolved);
    assert!(q.answer.is_none() && q.heard.is_none());
    assert_eq!(kept(dir.path()).len(), 1);
    // And the new tables work.
    let q = ask(&mut s);
    s.hear(&slug, &q, "A", "Steel, please.").unwrap();
    // Opened again, the old question has no choice that stands: it waits for the developer.
    s.withdraw(&slug, "D-1", "Too heavy").unwrap();
    let open = s.questions_opened_by(&slug, "D-1").unwrap();
    assert_eq!(open[0].choice, None);
    assert_eq!(open[0].to_string(), "Q-1 is open again.");
    let q = s.desk(&slug).unwrap().points.remove(0);
    assert_eq!(q.state, PointState::Open);
}

#[test]
fn a_version_15_store_keeps_every_row_and_can_ask_afterwards() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let slug = s.create_session(idea("Tram stops")).unwrap().slug;
    let option = |label: &str| PointOption {
        label: label.into(),
        title: "A roof".into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    let point = NewPoint {
        label: String::new(),
        kind: PointKind::Question,
        section: "backend".into(),
        title: "Roofs".into(),
        question: "Which roof?".into(),
        context: String::new(),
        options: vec![option("A"), option("B")],
        requirements: vec![],
    };
    let q = s.add_point(&slug, point).unwrap();
    let h = s.hear(&slug, &q, "A", "Steel, please.").unwrap();
    s.answer_heard(&slug, &q, h.id, true).unwrap();
    drop(s);
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "DROP INDEX links_by_target; DROP TABLE withdrawal_answers; DROP TABLE withdrawals; PRAGMA user_version = 15;",
        )
        .unwrap();
    let tables = tables_of(&db);
    let before = rows_of(&db, &tables);

    let mut s = Store::open(&db).unwrap();
    assert_eq!(version_of(&db), SCHEMA_VERSION);
    assert_eq!(rows_of(&db, &tables), before);
    assert_eq!(kept(dir.path()).len(), 1);
    assert!(!s.withdraw_desk_item(&slug, &q, "Not needed").unwrap());
    let p = s.desk(&slug).unwrap().points.remove(0);
    assert_eq!(
        (p.state, p.withdrawal.is_some()),
        (PointState::Answered, true)
    );
}

fn kept(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.to_string_lossy().contains(".version-"))
        .collect();
    all.sort();
    all
}

/// The store as version 10 leaves it, with one session and its last write still in the `-wal`.
fn version_10(dir: &Path) -> PathBuf {
    let live = dir.join("live.db");
    let mut s = Store::open(&live).unwrap();
    s.create_session(idea("Before")).unwrap();
    let c = Connection::open(&live).unwrap();
    c.execute_batch(
        "DROP INDEX links_by_target; DROP TABLE withdrawal_answers; DROP TABLE withdrawals; DROP TABLE heard_answers; DROP TABLE heard; DROP TABLE settled_before; DROP TABLE edits; DROP TABLE changes; DROP TABLE earlier; DROP TABLE presses; PRAGMA user_version = 10;",
    )
    .unwrap();
    let db = dir.join("desk.db");
    left_by_a_kill(&live, &db);
    db
}

#[test]
fn an_upgrade_keeps_the_store_as_it_was_and_one_can_go_back_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = version_10(dir.path());
    let mut s = Store::open(&db).unwrap();
    s.create_session(idea("After")).unwrap();
    drop(s);
    let copies = kept(dir.path());
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert!(copies[0].to_string_lossy().contains("desk.db.version-10-"));

    // Opened again, there is nothing to keep, also when an old version set the number back.
    drop(Store::open(&db).unwrap());
    Connection::open(&db)
        .unwrap()
        .pragma_update(None, "user_version", 10)
        .unwrap();
    drop(Store::open(&db).unwrap());
    assert_eq!(kept(dir.path()).len(), 1);

    // Going back.
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(beside(&db, suffix));
    }
    std::fs::copy(&copies[0], &db).unwrap();
    assert_eq!(version_of(&db), 10);
    let c = Connection::open(&db).unwrap();
    // As a version before does it: it does not turn write-ahead logging on again. So a write
    // must get through while another program is in the middle of reading.
    let reader = Connection::open(&db).unwrap();
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM sessions;")
        .unwrap();
    c.busy_timeout(std::time::Duration::from_millis(200))
        .unwrap();
    c.execute("UPDATE sessions SET title = title", [])
        .expect("a write while another program reads");
    drop(reader);
    let title: String = c
        .query_row("SELECT group_concat(title) FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(title, "Before");
    drop(c);
    // And forward once more: that keeps a copy of its own.
    assert_eq!(Store::open(&db).unwrap().list_sessions().unwrap().len(), 1);
    assert_eq!(kept(dir.path()).len(), 2);
}

#[test]
fn a_new_store_keeps_no_copy() {
    let dir = tempfile::tempdir().unwrap();
    drop(Store::open(&dir.path().join("desk.db")).unwrap());
    assert!(kept(dir.path()).is_empty());
}

#[test]
fn without_a_copy_nothing_is_upgraded() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let db = version_10(dir.path());
    // SQLite needs its own files beside the store; with them open, only a new one is refused.
    let open = Connection::open(&db).unwrap();
    let _: i64 = open
        .query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))
        .unwrap();
    let mode = |m| std::fs::set_permissions(dir.path(), PermissionsExt::from_mode(m)).unwrap();
    mode(0o500);
    let e = Store::open(&db).err();
    mode(0o700);
    let said = e.expect("refused").to_string();
    assert!(said.contains("Nothing was changed"), "{said}");
    assert_eq!(version_of(&db), 10);
    assert!(kept(dir.path()).is_empty());
}

#[test]
fn a_press_is_forgotten_after_a_week() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let mut press = |n: &str| {
        s.once(Some(n), &place("say", &[]), "x", |_| Ok("done".into()))
            .unwrap()
            .1
    };
    let c = Connection::open(&db).unwrap();
    for (n, days) in [("old-0000000000000", 8), ("new-0000000000000", 6)] {
        press(n);
        c.execute(
            "UPDATE presses SET at = unixepoch() - ?1 * 86400 WHERE id = ?2",
            rusqlite::params![days, n],
        )
        .unwrap();
    }
    press("now-0000000000000");
    let left: String = c
        .query_row(
            "SELECT group_concat(id, ' ') FROM (SELECT id FROM presses ORDER BY id)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, "new-0000000000000 now-0000000000000");
}

fn question() -> project::Question {
    project::Question {
        reference: "OQ-1".into(),
        question: "Why?".into(),
        owner: String::new(),
        state: "raised".into(),
        answer: None,
        answered_by: None,
        answered_on: None,
        ruling: None,
        url: None,
        keys: vec![],
    }
}

/// Upgraded by a newer version after this one opened it: also what asks nothing first.
#[test]
fn an_open_store_takes_no_write_once_a_newer_version_upgraded_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let slug = s.create_session(idea("Kept")).unwrap().slug;
    s.create_project("trams", "Trams", "", "").unwrap();
    let c = Connection::open(&db).unwrap();
    c.pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    let watcher = || -> i64 {
        c.query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap()
    };
    let was = watcher();
    let refused = |e: Option<StoreError>| assert!(matches!(e, Some(StoreError::Upgraded)));
    refused(s.create_session(idea("Too late")).err());
    refused(s.heard_listening(&slug).err());
    refused(s.confirm_items(&slug, &[], "dev").err());
    refused(s.set_pr(&slug, "https://github.com/o/r/pull/1").err());
    refused(s.mark_exported(&slug).err());
    refused(s.clear_activity(&slug).err());
    refused(
        s.set_activity(
            &slug,
            NewActivity {
                text: "Writing".into(),
                section: None,
                reference: None,
            },
        )
        .err(),
    );
    refused(s.add_question("trams", question()).err());
    refused(s.add_all(&slug, vec![]).err());
    refused(s.change_all(&slug, Changes::default()).err());
    refused(s.inbox_that_fits(&slug, |_, _| true).err());
    refused(
        s.once(Some("0123456789abcdef"), &place("say", &[]), "x", |_| {
            Ok("done".into())
        })
        .err(),
    );
    assert_eq!(watcher(), was);
}

/// Killed while it was copying, and started again, also within the same second.
#[test]
fn what_a_killed_copy_left_is_removed_and_does_not_stop_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let db = version_10(dir.path());
    let file = |name: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, "left").unwrap();
        p
    };
    let now = util::now_secs();
    let mut left = Vec::new();
    for t in now - 1..now + 30 {
        let time: String = util::format_utc(t)
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        for end in ["", "-journal", "-wal", "-shm"] {
            left.push(file(&format!("desk.db.version-10-{time}.part{end}")));
        }
    }
    let others = [
        file("desk.db.version-9-20260101000000"),
        file("other.db.version-10-20260101000000.part"),
        file("desk.db.version-10-20260101000000.part.txt"),
        file("desk.db.part"),
    ];
    assert_eq!(Store::open(&db).unwrap().list_sessions().unwrap().len(), 1);
    assert!(left.iter().all(|p| !p.exists()), "{:?}", kept(dir.path()));
    assert!(others.iter().all(|p| p.exists()), "{:?}", kept(dir.path()));
}

/// The store can be readable by its owner alone. Its copy must not be more open, not even while
/// it is written: a program killed then leaves it like that.
#[test]
fn a_copy_is_never_readable_by_more_people_than_the_store() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let db = version_10(dir.path());
    // Large enough to be seen while it is written.
    Connection::open(&db)
        .unwrap()
        .execute(
            "UPDATE sessions SET source_text = hex(zeroblob(20000000))",
            [],
        )
        .unwrap();
    for f in ["", "-wal", "-shm"] {
        let f = beside(&db, f);
        if f.exists() {
            std::fs::set_permissions(f, PermissionsExt::from_mode(0o600)).unwrap();
        }
    }
    let modes = || -> Vec<(PathBuf, u32)> {
        let all = kept(dir.path()).into_iter();
        all.filter_map(|p| {
            let mode = p.metadata().ok()?.permissions().mode() & 0o777;
            Some((p, mode))
        })
        .collect()
    };
    let done = std::sync::atomic::AtomicBool::new(false);
    let seen = std::thread::scope(|s| {
        let look = s.spawn(|| {
            let mut seen = Vec::new();
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                seen.extend(modes());
            }
            seen
        });
        let opened = Store::open(&db).map(drop);
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        opened.unwrap();
        look.join().unwrap()
    });
    let part = |p: &Path| p.to_string_lossy().ends_with(".part");
    assert!(seen.iter().any(|(p, _)| part(p)), "it was never seen");
    for (p, mode) in seen.into_iter().chain(modes()) {
        assert_eq!(mode, 0o600, "{p:?}");
    }
}

/// Where one answer replaces another, a number ends when another answer is recorded.
#[test]
fn an_older_press_does_not_stand_for_a_later_one() {
    let mut s = Store::open_in_memory().unwrap();
    let a = "a-00000000000000";
    let b = "b-00000000000000";
    let point = place("choose Q-1", &["choose Q-1", "not-yet Q-1"]);
    let elsewhere = place("choose Q-2", &["choose Q-2", "not-yet Q-2"]);
    let mut again =
        |press, at: &Place, what: &str| s.once(press, at, what, |_| Ok("done".into())).unwrap().1;
    assert!(!again(Some(a), &point, "A"));
    assert!(again(Some(a), &point, "A"), "at once: the same press");
    assert!(!again(Some("c-00000000000000"), &elsewhere, "B"));
    assert!(
        again(Some(a), &point, "A"),
        "another point ends nothing here"
    );
    assert!(!again(Some(b), &point, "B"));
    assert!(!again(Some(a), &point, "A"), "B came between");
    assert!(again(Some(a), &point, "A"));
    // A page from before the update sends no number.
    assert!(!again(None, &point, "B"));
    assert!(!again(Some(a), &point, "A"));
}
