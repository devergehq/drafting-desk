//! The two lists of the front page: what they read, and that they say what the pages say.

use std::path::Path;

use drafting_desk_store::*;
use rusqlite::Connection;

const NEEDED: [&str; 5] = [
    "amendments_by_requirement",
    "confirmations_by_target",
    "links_by_target",
    "messages_by_session",
    "options_by_decision",
];

/// A session with one requirement and one decision that satisfies it.
fn session(s: &mut Store, title: &str) -> String {
    let new = NewSession {
        title: title.into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: String::new(),
        tier: Tier::Full,
        area: None,
    };
    let slug = s.create_session(new).unwrap().slug;
    let items = r#"{"requirements":[{"kind":"criterion","origin":"ticket","text":"Every stop has a roof."}],
        "decisions":[{"title":"The roof","chosen":{"label":"Glass"},"rejected":[{"label":"Steel","reason":"dark"}],"req":["R-1"]}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    slug
}

fn indexes(db: &Path) -> Vec<String> {
    let c = Connection::open(db).unwrap();
    let mut q = c
        .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name LIKE '%\\_by\\_%' ESCAPE '\\' ORDER BY name")
        .unwrap();
    let names = q.query_map([], |r| r.get(0)).unwrap();
    names.map(|n| n.unwrap()).collect()
}

/// Reading every link of the store for each session took most of the time. A link that cannot
/// be read shows who reads it.
#[test]
fn a_session_reads_no_link_of_another_one() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    let (stops, depots) = (session(&mut s, "Stops"), session(&mut s, "Depots"));
    let broken = Connection::open(&db).unwrap();
    let sql = "DROP TRIGGER links_no_update;
        UPDATE links SET rationale = x'00' WHERE requirement_id =
            (SELECT r.id FROM requirements r JOIN sessions s ON s.id = r.session_id WHERE s.slug = 'depots');";
    broken.execute_batch(sql).unwrap();
    assert!(s.package(&depots).is_err(), "the link can still be read");
    assert_eq!(s.package(&stops).unwrap().coverage.covered, 1);
}

#[test]
fn a_store_of_version_16_gets_the_indexes_and_a_copy_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    session(&mut s, "Stops");
    let before = serde_json::to_value(s.list_sessions().unwrap()).unwrap();
    drop(s);
    let drop_all: String = NEEDED.map(|i| format!("DROP INDEX {i};")).concat();
    Connection::open(&db)
        .unwrap()
        .execute_batch(&format!("{drop_all} PRAGMA user_version = 16;"))
        .unwrap();
    assert!(indexes(&db).is_empty());

    let s = Store::open(&db).unwrap();
    assert_eq!(indexes(&db), NEEDED);
    assert_eq!(
        serde_json::to_value(s.list_sessions().unwrap()).unwrap(),
        before
    );
    let copies = std::fs::read_dir(dir.path())
        .unwrap()
        .filter(|f| {
            let name = f.as_ref().unwrap().file_name();
            name.to_string_lossy().contains(".version-16-")
        })
        .count();
    assert_eq!(copies, 1);
}

#[test]
fn what_is_read_at_once_is_of_one_moment() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut other = Store::open(&db).unwrap();
    session(&mut other, "Stops");
    let s = Store::open(&db).unwrap();
    let count = |s: &Store| s.list_sessions().unwrap().len();
    let first = s.others_wrote().unwrap();
    s.at_once(|s| {
        assert_eq!(count(s), 1);
        session(&mut other, "Depots");
        assert_eq!(count(s), 1);
        Ok(())
    })
    .unwrap();
    assert_eq!(count(&s), 2);
    assert_ne!(s.others_wrote().unwrap(), first);
}
