//! A write whose commit fails is undone, and the store goes on working. Left open, it would
//! swallow every later write of the desk, each answered as if it had been kept.

use drafting_desk_store::project::{ImportFile, Question};
use drafting_desk_store::*;

/// Outside WAL mode a reader holds up the commit, not the write before it.
fn after_a_failed_commit(write: fn(&mut Store, &str) -> Result<()>) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut desk = Store::open(&db).unwrap();
    desk.create_project("sample", "Sample", "", "").unwrap();
    let slug = desk
        .create_session(NewSession {
            title: "Snooze a finding".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Lite,
            area: Some(NewArea {
                project: "sample".into(),
                area: "authoring".into(),
                hold_reason: None,
            }),
        })
        .unwrap()
        .slug;
    desk.add_requirement(
        &slug,
        NewRequirement {
            kind: RequirementKind::Criterion,
            origin: Origin::Agent,
            source_quote: None,
            text: "It can be snoozed".into(),
            spec: None,
        },
    )
    .unwrap();
    desk.add_question(
        "sample",
        Question {
            reference: "AUTHORING-Q1".into(),
            question: "Which?".into(),
            owner: "someone".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec![],
        },
    )
    .unwrap();
    drop(desk);
    let reader = rusqlite::Connection::open(&db).unwrap();
    reader
        .pragma_update(None, "journal_mode", "DELETE")
        .unwrap();

    let mut desk = Store::open(&db).unwrap();
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM sessions;")
        .unwrap();
    let e = write(&mut desk, &slug).unwrap_err().to_string();
    assert!(e.contains("locked"), "{e}");
    reader.execute_batch("COMMIT").unwrap();

    let say = DeveloperMessage::Say {
        section: "board".into(),
        reference: None,
        body: "Keep this".into(),
    };
    desk.developer_says(&slug, say).unwrap();
    // Seen by another program while the desk still runs, which can write as well.
    let mut other = Store::open(&db).unwrap();
    let kept = other.desk(&slug).unwrap().messages;
    assert!(kept.iter().any(|m| m.body == "Keep this"), "it was lost");
    other.heard_listening(&slug).unwrap();
    // The write that failed can be made again.
    write(&mut desk, &slug).unwrap();
}

#[test]
fn confirming() {
    after_a_failed_commit(|s, slug| s.confirm(slug, "R-1", "developer").map(drop));
}

#[test]
fn answering() {
    after_a_failed_commit(|s, _| {
        s.answer_question("sample", "AUTHORING-Q1", "This one", "developer", None)
            .map(drop)
    });
}

#[test]
fn importing() {
    after_a_failed_commit(|s, slug| {
        let file: ImportFile = serde_json::from_value(serde_json::json!({
            "requirements": [{"kind": "criterion", "origin": "agent", "text": "Another"}]
        }))
        .unwrap();
        s.import(slug, file).map(drop)
    });
}
