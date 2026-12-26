//! Schema v5: words the agent chooses for the dashboard. A section's summary for its Board
//! tile, a message's label, the open point a figure shows, and code refs. Each is optional:
//! an agent that never sets one leaves the field empty and the dashboard falls back.

use drafting_desk_store::schema::{SCHEMA, SCHEMA_V2, SCHEMA_V3};
use drafting_desk_store::*;

fn store_with_session() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Offline field notes".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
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
            text: "A note syncs within a minute of signal".into(),
            spec: None,
        },
    )
    .unwrap();
    (s, slug)
}

fn point(s: &mut Store, slug: &str) -> String {
    let opt = |label: &str, title: &str| PointOption {
        label: label.into(),
        title: title.into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    s.add_point(
        slug,
        NewPoint {
            label: "3".into(),
            kind: PointKind::Question,
            section: "frontend".into(),
            title: "Status icon set".into(),
            question: "Which status icons?".into(),
            context: String::new(),
            options: vec![opt("A", "Three icons"), opt("B", "Text only")],
            requirements: vec!["R-1".into()],
        },
    )
    .unwrap()
}

fn png() -> Vec<u8> {
    [
        &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..],
        b"rest",
    ]
    .concat()
}

fn say(s: &mut Store, slug: &str, label: Option<&str>) -> Result<i64> {
    s.agent_says(
        slug,
        AgentMessage {
            section: "backend".into(),
            reference: None,
            body: "Corrected: the seq restarts at 0.".into(),
            proposal: None,
            label: label.map(str::to_string),
        },
    )
}

#[test]
fn a_section_reads_with_an_empty_summary_until_the_agent_sets_one() {
    let (mut s, slug) = store_with_session();
    let backend = |s: &Store| {
        s.desk(&slug)
            .unwrap()
            .sections
            .into_iter()
            .find(|x| x.key == "backend")
            .unwrap()
    };
    assert_eq!(backend(&s).summary, "");
    s.set_section(
        &slug,
        "backend",
        SectionUpdate {
            summary: Some("  1a: full orders, changed lines or day sheets ".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        backend(&s).summary,
        "1a: full orders, changed lines or day sheets"
    );
    // Setting something else leaves it alone; an empty string clears it.
    s.set_section(
        &slug,
        "backend",
        SectionUpdate {
            heading: Some("What crosses the link".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        backend(&s).summary,
        "1a: full orders, changed lines or day sheets"
    );
    s.set_section(
        &slug,
        "backend",
        SectionUpdate {
            summary: Some(String::new()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(backend(&s).summary, "");
}

#[test]
fn a_section_summary_is_one_line() {
    let (mut s, slug) = store_with_session();
    let err = s
        .set_section(
            &slug,
            "backend",
            SectionUpdate {
                summary: Some("one\ntwo".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(err.to_string().contains("one line"));
}

#[test]
fn a_message_keeps_the_label_the_agent_gave_and_an_unlabelled_one_reads_empty() {
    let (mut s, slug) = store_with_session();
    say(&mut s, &slug, Some(" corrected question ")).unwrap();
    say(&mut s, &slug, None).unwrap();
    let m = s.desk(&slug).unwrap().messages;
    assert_eq!(m[0].label, "corrected question");
    assert_eq!(m[1].label, "");
}

#[test]
fn a_label_longer_than_a_few_words_is_refused_and_nothing_is_posted() {
    let (mut s, slug) = store_with_session();
    let long = "x".repeat(MAX_LABEL_CHARS + 1);
    let err = say(&mut s, &slug, Some(&long)).unwrap_err();
    assert!(err.to_string().contains("a few words"));
    assert!(s.desk(&slug).unwrap().messages.is_empty());
}

#[test]
fn a_figure_can_name_the_open_point_it_shows_when_added_or_later() {
    let (mut s, slug) = store_with_session();
    let q = point(&mut s, &slug);
    let add = |s: &mut Store, point: Option<String>| {
        s.add_figure(
            &slug,
            NewFigure {
                section: "frontend".into(),
                title: "Status icons".into(),
                caption: String::new(),
                tag: String::new(),
                png: png(),
                point,
            },
        )
        .unwrap()
    };
    let f1 = add(&mut s, Some(q.clone()));
    let f2 = add(&mut s, None);
    let figs = s.desk(&slug).unwrap().figures;
    assert_eq!(figs[0].point.as_deref(), Some(q.as_str()));
    assert_eq!(figs[1].point, None);
    s.set_figure_point(&slug, &f2, &q).unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().figures[1].point.as_deref(),
        Some(q.as_str())
    );
    assert_eq!(f1, "F-1");
}

#[test]
fn a_figure_naming_an_open_point_that_does_not_exist_is_refused() {
    let (mut s, slug) = store_with_session();
    let err = s
        .add_figure(
            &slug,
            NewFigure {
                section: "frontend".into(),
                title: "Status icons".into(),
                caption: String::new(),
                tag: String::new(),
                png: png(),
                point: Some("Q-9".into()),
            },
        )
        .unwrap_err();
    assert!(err.to_string().contains("Q-9"));
    assert!(s.desk(&slug).unwrap().figures.is_empty());
}

#[test]
fn a_code_ref_is_a_note_on_the_page_with_what_is_there_as_its_detail() {
    let (mut s, slug) = store_with_session();
    let q = point(&mut s, &slug);
    let r = s
        .add_code_ref(
            &slug,
            "backend",
            " src/orders.rs:120-150 ",
            "local Accept / Decline",
            Some(q.clone()),
        )
        .unwrap();
    let d = s.desk(&slug).unwrap();
    let e = d.entries.iter().find(|e| e.reference == r).unwrap();
    assert_eq!(e.section, "backend");
    assert_eq!(e.kind, "note");
    assert_eq!(e.text, "src/orders.rs:120-150");
    assert_eq!(e.detail, "local Accept / Decline");
    assert_eq!(e.point.as_deref(), Some(q.as_str()));
}

#[test]
fn a_code_ref_without_a_file_and_line_is_refused() {
    let (mut s, slug) = store_with_session();
    for bad in [
        "main.rs",
        "main:12",
        "src/main.rs:",
        "src/main.rs:12-",
        "a b.rs:1",
        "see main.rs:12",
    ] {
        let err = s.add_code_ref(&slug, "backend", bad, "", None).unwrap_err();
        assert!(err.to_string().contains("path:line"), "{bad}: {err}");
    }
    for good in [
        "main.rs:12",
        "crates/x/src/lib.rs:1-40",
        "kitchen/mod.rs:60-62",
    ] {
        assert!(is_code_ref(good), "{good}");
    }
    assert!(s.desk(&slug).unwrap().entries.is_empty());
}

#[test]
fn a_decision_carries_when_the_agent_wrote_it_up() {
    let (mut s, slug) = store_with_session();
    s.add_decision(
        &slug,
        NewDecision {
            title: "Status icons".into(),
            context: String::new(),
            chosen: NewOption {
                label: "Three icons".into(),
                summary: String::new(),
                rejected_reason: None,
            },
            rejected: vec![],
            links: vec![NewLink {
                requirement: "R-1".into(),
                role: Role::Satisfies,
                rationale: String::new(),
            }],
            supersedes: None,
            meta: Default::default(),
            refs: vec![],
        },
    )
    .unwrap();
    let d = &s.package(&slug).unwrap().decisions[0];
    assert!(d.created_at.starts_with("20"), "{}", d.created_at);
}

#[test]
fn a_store_at_schema_4_opens_with_its_messages_and_figures_and_gains_the_new_fields() {
    let dir = std::env::temp_dir().join(format!("dd-v4-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("desk.db");
    let _ = std::fs::remove_file(&db);
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(SCHEMA_V2).unwrap();
        c.execute_batch(SCHEMA_V3).unwrap();
        c.execute_batch(
            "ALTER TABLE sheets ADD COLUMN section TEXT;
             ALTER TABLE sheets ADD COLUMN revised_at TEXT;
             PRAGMA user_version = 4;
             INSERT INTO sessions (slug, title, source_kind, tier, created_at, updated_at)
               VALUES ('old', 'Old one', 'idea', 'full', '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z');
             INSERT INTO sections (session_id, key, heading) VALUES (1, 'backend', 'Kept');
             INSERT INTO messages (session_id, author, kind, section, body, created_at)
               VALUES (1, 'agent', 'say', 'board', 'Said before v5', '2026-11-01T00:00:00Z');",
        )
        .unwrap();
        c.execute(
            "INSERT INTO figures (session_id, num, section, title, png, sha256, created_at)
             VALUES (1, 1, 'frontend', 'Old frame', ?1, 'x', '2026-11-01T00:00:00Z')",
            [png()],
        )
        .unwrap();
    }
    let mut s = Store::open(&db).unwrap();
    let d = s.desk("old").unwrap();
    assert_eq!(d.messages[0].body, "Said before v5");
    assert_eq!(d.messages[0].label, "");
    assert_eq!(d.figures[0].point, None);
    let backend = d.sections.iter().find(|x| x.key == "backend").unwrap();
    assert_eq!(
        (backend.heading.as_str(), backend.summary.as_str()),
        ("Kept", "")
    );
    s.set_section(
        "old",
        "backend",
        SectionUpdate {
            summary: Some("Now it has one".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    let v: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, drafting_desk_store::schema::SCHEMA_VERSION);
    let _ = std::fs::remove_dir_all(&dir);
}
