//! Closing a session out (0.6.0): the developer records Shipped or Dropped, the session is
//! read-only until reopened, and every close and reopen stays in its history.

use drafting_desk_store::schema::{SCHEMA, SCHEMA_V2, SCHEMA_V3, SCHEMA_VERSION};
use drafting_desk_store::*;

fn setup() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Snooze a finding".into(),
            source_kind: SourceKind::Ticket,
            source_ref: Some("DEV-1290".into()),
            source_text: String::new(),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    s.add_requirement(
        &slug,
        NewRequirement {
            kind: RequirementKind::Criterion,
            origin: Origin::Ticket,
            source_quote: None,
            text: "A snoozed finding comes back next round".into(),
            spec: None,
        },
    )
    .unwrap();
    (s, slug)
}

#[test]
fn shipped_is_stored_with_its_note_and_date() {
    let (mut s, slug) = setup();
    let c = s
        .close_session(&slug, Outcome::Shipped, "PR #18 merged", "dev")
        .unwrap()
        .closed
        .unwrap();
    assert_eq!(c.outcome, Outcome::Shipped);
    assert_eq!(c.note, "PR #18 merged");
    assert!(c.at.starts_with("20"));
    assert_eq!(s.session(&slug).unwrap().closed, Some(c));
}

#[test]
fn dropped_is_stored() {
    let (mut s, slug) = setup();
    s.close_session(&slug, Outcome::Dropped, "", "dev").unwrap();
    let c = s.session(&slug).unwrap().closed.unwrap();
    assert_eq!((c.outcome, c.note.as_str()), (Outcome::Dropped, ""));
}

#[test]
fn a_closed_session_refuses_the_developers_writes_too() {
    let (mut s, slug) = setup();
    s.close_session(&slug, Outcome::Shipped, "", "dev").unwrap();
    let say = s.developer_says(
        &slug,
        DeveloperMessage::Say {
            section: "board".into(),
            reference: None,
            body: "hello".into(),
        },
    );
    assert!(matches!(say, Err(StoreError::Closed { .. })), "{say:?}");
    let confirm = s.confirm_items(&slug, &[("R-1".into(), None)], "dev");
    assert!(
        matches!(confirm, Err(StoreError::Closed { .. })),
        "{confirm:?}"
    );
    let again = s.close_session(&slug, Outcome::Dropped, "", "dev");
    assert!(matches!(again, Err(StoreError::Closed { .. })));
    let msg = s.ensure_open(&slug).unwrap_err().to_string();
    assert!(
        msg.starts_with(&format!("session {slug} is closed (shipped ")),
        "{msg}"
    );
    assert!(msg.ends_with("; ask the developer to reopen it"), "{msg}");
}

#[test]
fn reopen_clears_the_closed_fields_and_keeps_both_lines_of_history() {
    let (mut s, slug) = setup();
    s.close_session(&slug, Outcome::Shipped, "merged", "dev")
        .unwrap();
    let r = s.reopen_session(&slug, "dev").unwrap();
    assert!(r.closed.is_none());
    s.ensure_open(&slug).unwrap();
    let h = s.session_events(&slug).unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(
        (h[0].event.as_str(), h[0].outcome, h[0].note.as_str()),
        ("closed", Some(Outcome::Shipped), "merged")
    );
    assert_eq!((h[1].event.as_str(), h[1].outcome), ("reopened", None));
    assert_eq!(s.desk(&slug).unwrap().closes, h);
    assert!(
        s.reopen_session(&slug, "dev").is_err(),
        "reopening an open session"
    );
}

#[test]
fn the_close_history_is_append_only() {
    let dir = tempfile_dir("dd-events");
    let db = dir.join("desk.db");
    let slug = {
        let mut s = Store::open(&db).unwrap();
        let slug = s
            .create_session(NewSession {
                title: "x".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Lite,
                area: None,
            })
            .unwrap()
            .slug;
        s.close_session(&slug, Outcome::Dropped, "", "dev").unwrap();
        slug
    };
    let c = rusqlite::Connection::open(&db).unwrap();
    assert!(c
        .execute("UPDATE session_events SET event = 'reopened'", [])
        .is_err());
    assert!(c.execute("DELETE FROM session_events", []).is_err());
    assert_eq!(
        Store::open(&db)
            .unwrap()
            .session_events(&slug)
            .unwrap()
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn tempfile_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "{name}-{}-{}",
        std::process::id(),
        util::now_secs()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_migration_from_v6_keeps_every_existing_session_open() {
    let dir = tempfile_dir("dd-v6");
    let db = dir.join("desk.db");
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(SCHEMA_V2).unwrap();
        c.execute_batch(SCHEMA_V3).unwrap();
        c.execute_batch(
            "ALTER TABLE sheets ADD COLUMN section TEXT;
             ALTER TABLE sheets ADD COLUMN revised_at TEXT;
             ALTER TABLE sections ADD COLUMN summary TEXT NOT NULL DEFAULT '';
             ALTER TABLE messages ADD COLUMN label TEXT NOT NULL DEFAULT '';
             ALTER TABLE figures ADD COLUMN point_id INTEGER REFERENCES points(id);
             ALTER TABLE messages ADD COLUMN intent TEXT NOT NULL DEFAULT '';
             PRAGMA user_version = 6;
             INSERT INTO sessions (slug, title, source_kind, tier, state, created_at, updated_at)
               VALUES ('open-one', 'Open one', 'idea', 'full', 'open', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z'),
                      ('exported-one', 'Exported one', 'idea', 'lite', 'exported', '2026-11-02T00:00:00Z', '2026-11-02T00:00:00Z');",
        )
        .unwrap();
    }
    let mut s = Store::open(&db).unwrap();
    let all = s.list_sessions().unwrap();
    assert_eq!(all.len(), 2);
    for x in &all {
        assert!(
            x.session.closed.is_none(),
            "{} came out closed",
            x.session.slug
        );
        assert!(x.session.pr_url.is_none());
    }
    assert_eq!(s.session("exported-one").unwrap().state, "exported");
    s.ensure_open("exported-one").unwrap();
    s.close_session("open-one", Outcome::Shipped, "", "dev")
        .unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    let v: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, SCHEMA_VERSION);
    assert_eq!(v, 18);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The unfinished work is part of what the developer agrees to when closing.
#[test]
fn a_close_for_a_list_that_has_grown_since_is_refused() {
    let (mut s, slug) = setup();
    let hash = s.package(&slug).unwrap().requirements[0]
        .content_hash
        .clone();
    let close = |s: &mut Store, read: &[(String, String)]| {
        s.close_session_as_read(&slug, Outcome::Shipped, "", "dev", Some(read))
    };
    for read in [vec![], vec![("R-1".to_string(), "other words".to_string())]] {
        let r = close(&mut s, &read);
        assert!(matches!(r, Err(StoreError::Changed(_))), "{r:?}");
        assert!(s.session(&slug).unwrap().closed.is_none());
    }
    // One that is finished in the meantime is no reason to refuse.
    let read = [
        ("R-1".to_string(), hash),
        ("D-9".to_string(), "gone".to_string()),
    ];
    assert!(close(&mut s, &read).unwrap().closed.is_some());
}
