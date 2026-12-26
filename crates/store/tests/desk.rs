//! The working desk: sections, open points, entries, figures and the conversation.

use drafting_desk_store::*;

fn store_with_session() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Kitchen orders as a list of cards".into(),
            source_kind: SourceKind::Ticket,
            source_ref: Some("DEV-4272".into()),
            source_text: String::new(),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    for text in [
        "An order taken at the till appears here within 2 s",
        "A note added here reaches the kitchen once",
        "Accept on the card lets the kitchen start cooking",
    ] {
        s.add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Criterion,
                origin: Origin::Ticket,
                source_quote: None,
                text: text.into(),
                spec: None,
            },
        )
        .unwrap();
    }
    (s, slug)
}

fn opt(label: &str, title: &str) -> PointOption {
    PointOption {
        label: label.into(),
        title: title.into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    }
}

fn allow_point(s: &mut Store, slug: &str) -> String {
    s.add_point(
        slug,
        NewPoint {
            label: "2".into(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: "Accept / Decline path".into(),
            question: "How Accept / Decline reaches the kitchen".into(),
            context: String::new(),
            options: vec![
                opt("A", "The tablet sends a plain button press"),
                opt("B", "The tablet sends \"accept this order\""),
            ],
            requirements: vec!["R-3".into()],
        },
    )
    .unwrap()
}

fn link(r: &str) -> NewLink {
    NewLink {
        requirement: r.into(),
        role: Role::Satisfies,
        rationale: String::new(),
    }
}

#[test]
fn an_open_point_holds_a_question_with_options_and_no_choice() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    assert_eq!(q, "Q-1");
    let d = s.desk(&slug).unwrap();
    let p = &d.points[0];
    assert_eq!(p.state, PointState::Open);
    assert_eq!(p.options.len(), 2);
    assert!(p.answer.is_none());
    assert!(p.resolved_by.is_none());
    assert_eq!(d.counts.open_points, 1);
}

#[test]
fn an_open_point_needs_two_options() {
    let (mut s, slug) = store_with_session();
    let err = s
        .add_point(
            &slug,
            NewPoint {
                label: String::new(),
                kind: PointKind::Question,
                section: "backend".into(),
                title: "One way".into(),
                question: "Only one?".into(),
                context: String::new(),
                options: vec![opt("A", "only")],
                requirements: vec![],
            },
        )
        .unwrap_err();
    assert!(err.to_string().contains("at least two options"));
}

#[test]
fn an_open_point_must_sit_in_a_known_section() {
    let (mut s, slug) = store_with_session();
    let err = s
        .add_point(
            &slug,
            NewPoint {
                label: String::new(),
                kind: PointKind::Scope,
                section: "../etc".into(),
                title: "t".into(),
                question: "q".into(),
                context: String::new(),
                options: vec![opt("A", "a"), opt("B", "b")],
                requirements: vec![],
            },
        )
        .unwrap_err();
    assert!(err.to_string().contains("is not a section"));
}

#[test]
fn the_developers_choice_answers_the_point_but_does_not_decide_it() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    let hash = s.desk(&slug).unwrap().points[0].content_hash.clone();
    s.developer_says(
        &slug,
        DeveloperMessage::Choice {
            point: q.clone(),
            option: "B".into(),
            hash,
            note: "Guards against a stale tap".into(),
        },
    )
    .unwrap();
    let d = s.desk(&slug).unwrap();
    assert_eq!(d.points[0].state, PointState::Answered);
    assert_eq!(d.points[0].answer.as_ref().unwrap().option, "B");
    // No decision was written: the agent records it, with the reasons A lost.
    assert!(s.package(&slug).unwrap().decisions.is_empty());
}

#[test]
fn a_choice_on_a_point_that_changed_since_it_was_shown_is_refused() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    let err = s
        .developer_says(
            &slug,
            DeveloperMessage::Choice {
                point: q,
                option: "A".into(),
                hash: "not-what-is-there-now".into(),
                note: String::new(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, StoreError::Changed(_)));
    assert!(s.desk(&slug).unwrap().messages.is_empty());
}

#[test]
fn the_agent_resolves_a_point_with_a_decision_the_developer_still_confirms() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    let hash = s.desk(&slug).unwrap().points[0].content_hash.clone();
    let b = DeveloperMessage::Choice {
        point: q.clone(),
        option: "B".into(),
        hash,
        note: String::new(),
    };
    s.developer_says(&slug, b).unwrap();
    let d = s
        .add_decision(
            &slug,
            NewDecision {
                title: "Accept / Decline reaches the kitchen as an intent".into(),
                context: String::new(),
                chosen: NewOption {
                    label: "B".into(),
                    summary: "The tablet sends \"accept this order\"".into(),
                    rejected_reason: None,
                },
                rejected: vec![NewOption {
                    label: "A".into(),
                    summary: "A plain button press".into(),
                    rejected_reason: Some("A stale tap lands on a changed order".into()),
                }],
                links: vec![link("R-3")],
                supersedes: None,
                meta: Default::default(),
                refs: vec![],
            },
        )
        .unwrap();
    s.resolve_point(&slug, &q, &d).unwrap();
    let desk = s.desk(&slug).unwrap();
    assert_eq!(desk.points[0].state, PointState::Resolved);
    assert_eq!(desk.points[0].resolved_by.as_deref(), Some("D-1"));
    assert_eq!(desk.counts.open_points, 0);
    let pkg = s.package(&slug).unwrap();
    assert_eq!(pkg.decisions[0].status, Status::Proposed);
    // A resolved point cannot be resolved twice.
    assert!(s.resolve_point(&slug, &q, &d).is_err());
}

#[test]
fn a_criterion_is_covered_open_or_a_gap() {
    let (mut s, slug) = store_with_session();
    allow_point(&mut s, &slug); // about R-3
    s.add_decision(
        &slug,
        NewDecision {
            title: "Replies ride the conversation stream".into(),
            context: String::new(),
            chosen: NewOption {
                label: "Stream".into(),
                summary: String::new(),
                rejected_reason: None,
            },
            rejected: vec![],
            links: vec![link("R-1")],
            supersedes: None,
            meta: Default::default(),
            refs: vec![],
        },
    )
    .unwrap();
    let d = s.desk(&slug).unwrap();
    let state = |r: &str| d.criteria.iter().find(|c| c.reference == r).unwrap().state;
    assert_eq!(state("R-1"), CriterionState::Covered);
    assert_eq!(state("R-2"), CriterionState::Gap);
    assert_eq!(state("R-3"), CriterionState::Open);
    let r3 = d.criteria.iter().find(|c| c.reference == "R-3").unwrap();
    assert_eq!(r3.r#where[0].reference, "Q-1");
    assert_eq!(d.counts.gaps, 1);
    assert_eq!(d.counts.covered, 1);
}

#[test]
fn sections_can_be_hidden_and_given_a_template_per_session() {
    let (mut s, slug) = store_with_session();
    let before = s.desk(&slug).unwrap();
    assert_eq!(before.sections.len(), 10);
    assert!(before.sections.iter().all(|x| !x.hidden));
    let data = before.sections.iter().find(|x| x.key == "data").unwrap();
    assert_eq!(data.template, "notes");
    assert!(!data.template_picked);

    s.set_section(
        &slug,
        "workflows",
        SectionUpdate {
            hidden: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let v = s
        .set_section(
            &slug,
            "data",
            SectionUpdate {
                template: Some("backend".into()),
                heading: Some("Resuming a dropped link".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(v.template, "backend");
    assert!(v.template_picked);
    assert_eq!(v.heading, "Resuming a dropped link");
    let after = s.desk(&slug).unwrap();
    assert!(
        after
            .sections
            .iter()
            .find(|x| x.key == "workflows")
            .unwrap()
            .hidden
    );
    assert!(s
        .set_section(
            &slug,
            "data",
            SectionUpdate {
                template: Some("gantt".into()),
                ..Default::default()
            }
        )
        .is_err());
}

#[test]
fn a_figure_must_be_a_png() {
    let (mut s, slug) = store_with_session();
    let err = s
        .add_figure(
            &slug,
            NewFigure {
                section: "frontend".into(),
                title: "K2-6".into(),
                caption: String::new(),
                tag: "open".into(),
                png: b"<svg onload=alert(1)>".to_vec(),
                point: None,
            },
        )
        .unwrap_err();
    assert!(err.to_string().contains("PNG"));
    let png = [
        &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..],
        b"rest",
    ]
    .concat();
    let f = s
        .add_figure(
            &slug,
            NewFigure {
                section: "frontend".into(),
                title: "K2-6 · Small: order row".into(),
                caption: "Row under the session".into(),
                tag: "open".into(),
                png: png.clone(),
                point: None,
            },
        )
        .unwrap();
    assert_eq!(s.figure_png(&slug, &f).unwrap(), png);
    s.set_figure(&slug, &f, None, Some("agreed".into()))
        .unwrap();
    assert_eq!(s.desk(&slug).unwrap().figures[0].tag, "agreed");
}

#[test]
fn entries_carry_an_agent_set_tag_that_can_change() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    let e = s
        .add_entry(
            &slug,
            NewEntry {
                section: "frontend".into(),
                kind: "state".into(),
                text: "Accept / Decline answers the order in the kitchen".into(),
                detail: "Open point 2".into(),
                tag: "open".into(),
                point: Some(q),
            },
        )
        .unwrap();
    s.set_entry(
        &slug,
        &e,
        EntryUpdate {
            tag: Some("agreed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let d = s.desk(&slug).unwrap();
    assert_eq!(d.entries[0].tag, "agreed");
    assert_eq!(d.entries[0].point.as_deref(), Some("Q-1"));
    assert!(s
        .set_entry(
            &slug,
            &e,
            EntryUpdate {
                tag: Some("confirmed".into()),
                ..Default::default()
            }
        )
        .is_err());
}

#[test]
fn the_agent_reads_what_is_new_once_and_the_desk_shows_it_was_read() {
    let (mut s, slug) = store_with_session();
    s.agent_says(
        &slug,
        AgentMessage {
            section: "board".into(),
            reference: None,
            body: "Four open points need you.".into(),
            proposal: None,
            label: None,
        },
    )
    .unwrap();
    assert_eq!(s.desk(&slug).unwrap().agent, AgentState::WaitingForYou);
    s.developer_says(
        &slug,
        DeveloperMessage::Say {
            section: "backend".into(),
            reference: None,
            body: "What does 1b cost us?".into(),
        },
    )
    .unwrap();
    assert_eq!(s.desk(&slug).unwrap().agent, AgentState::Unread);
    let new = s.inbox(&slug).unwrap();
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].body, "What does 1b cost us?");
    assert_eq!(s.desk(&slug).unwrap().agent, AgentState::Working);
    assert!(s.inbox(&slug).unwrap().is_empty());
    s.agent_says(
        &slug,
        AgentMessage {
            section: "backend".into(),
            reference: None,
            body: "A wire change every peer reads.".into(),
            proposal: None,
            label: None,
        },
    )
    .unwrap();
    assert_eq!(s.desk(&slug).unwrap().agent, AgentState::WaitingForYou);
}

#[test]
fn a_proposal_shows_the_developers_verdict() {
    let (mut s, slug) = store_with_session();
    let id = s
        .agent_says(
            &slug,
            AgentMessage {
                section: "board".into(),
                reference: None,
                body: "S-2: split Q1 into 1a and 1b.".into(),
                proposal: Some(Proposal {
                    title: "Revise sheets S-2 and S-3".into(),
                    touches: vec!["backend".into(), "data".into()],
                }),
                label: None,
            },
        )
        .unwrap();
    s.developer_says(
        &slug,
        DeveloperMessage::Reply {
            to: id,
            verdict: Verdict::Accept,
            body: String::new(),
        },
    )
    .unwrap();
    let d = s.desk(&slug).unwrap();
    let p = d.messages.iter().find(|m| m.id == id).unwrap();
    assert_eq!(p.answered, Some(Verdict::Accept));
    assert_eq!(p.touches, vec!["backend", "data"]);
}

#[test]
fn a_message_must_point_at_an_item_in_the_session() {
    let (mut s, slug) = store_with_session();
    let err = s
        .agent_says(
            &slug,
            AgentMessage {
                section: "requirements".into(),
                reference: Some("R-99".into()),
                body: "?".into(),
                proposal: None,
                label: None,
            },
        )
        .unwrap_err();
    assert!(matches!(err, StoreError::NotFound(_)));
}

#[test]
fn messages_cannot_be_rewritten_even_with_raw_sql() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    {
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
        s.agent_says(
            &slug,
            AgentMessage {
                section: "board".into(),
                reference: None,
                body: "hello".into(),
                proposal: None,
                label: None,
            },
        )
        .unwrap();
    }
    let c = rusqlite::Connection::open(&db).unwrap();
    assert!(c
        .execute("UPDATE messages SET body = 'edited'", [])
        .is_err());
    assert!(c.execute("DELETE FROM messages", []).is_err());
    // An agent cannot answer for the developer, even by hand.
    let forged = c.execute(
        "INSERT INTO messages (session_id, author, kind, section, body, created_at) VALUES (1, 'agent', 'choice', 'board', 'A', 'now')",
        [],
    );
    assert!(forged.is_err());
}

#[test]
fn a_version_1_store_opens_at_the_current_version_and_keeps_its_rows() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch(drafting_desk_store::schema::SCHEMA)
            .unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute(
            "INSERT INTO sessions (slug, title, source_kind, tier, created_at, updated_at) VALUES ('old', 'Old one', 'idea', 'full', 'then', 'then')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO requirements (session_id, num, kind, origin, text, created_at) VALUES (1, 1, 'story', 'ticket', 'Still here', 'then')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO sheets (session_id, num, kind, title, author, created_at) VALUES (1, 1, 'other', 'Old sheet', 'agent', 'then')",
            [],
        )
        .unwrap();
    }
    let s = Store::open(&db).unwrap();
    let p = s.package("old").unwrap();
    assert_eq!(p.requirements[0].text, "Still here");
    assert_eq!(p.sheets[0].section, None);
    assert_eq!(s.desk("old").unwrap().sections.len(), 10);
    let c = rusqlite::Connection::open(&db).unwrap();
    let v: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, drafting_desk_store::schema::SCHEMA_VERSION);
}

#[test]
fn withdrawing_an_open_point_takes_it_off_the_counts() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    s.withdraw_desk_item(&slug, &q, "folded into 1b").unwrap();
    let d = s.desk(&slug).unwrap();
    assert_eq!(d.points[0].state, PointState::Withdrawn);
    assert_eq!(d.counts.open_points, 0);
    let r3 = d.criteria.iter().find(|c| c.reference == "R-3").unwrap();
    assert_eq!(r3.state, CriterionState::Gap);
}

#[test]
fn moving_a_sheet_to_a_section_page_does_not_reopen_it() {
    let (mut s, slug) = store_with_session();
    let sh = s
        .add_sheet(
            &slug,
            NewSheet {
                kind: SheetKind::Architecture,
                title: "Host, link, viewer".into(),
                body: String::new(),
                mermaid: "flowchart LR\n  H --> L --> V".into(),
                author: Author::Agent,
                links: vec![link("R-1")],
                supersedes: None,
                alias: None,
                refs: vec![],
            },
        )
        .unwrap();
    s.confirm_all(&slug, "dev").unwrap();
    s.set_sheet_section(&slug, &sh, "backend").unwrap();
    let p = s.package(&slug).unwrap();
    assert_eq!(p.sheets[0].section.as_deref(), Some("backend"));
    assert_eq!(p.sheets[0].status, Status::Confirmed);
}
