//! The Choose → Confirm trail (0.5.2) is derived from what the store already has: the
//! choice message, the decision that resolves the point (and any that supersedes it), and
//! the confirmation. The one new thing is "That's not why", a developer message that sends
//! a write-up back without reopening the choice.

use drafting_desk_store::*;

fn setup() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Accept / Decline".into(),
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
            text: "Accept lets the kitchen start".into(),
            spec: None,
        },
    )
    .unwrap();
    let opt = |label: &str, title: &str| PointOption {
        label: label.into(),
        title: title.into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    s.add_point(
        &slug,
        NewPoint {
            label: "2".into(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: "Accept / Decline path".into(),
            question: "How does Accept reach the kitchen?".into(),
            context: String::new(),
            options: vec![opt("A", "Plain press"), opt("B", "Accept this order")],
            requirements: vec!["R-1".into()],
        },
    )
    .unwrap();
    (s, slug)
}

fn choose(s: &mut Store, slug: &str, option: &str) {
    let hash = s.desk(slug).unwrap().points[0].content_hash.clone();
    s.developer_says(
        slug,
        DeveloperMessage::Choice {
            point: "Q-1".into(),
            option: option.into(),
            hash,
            note: String::new(),
        },
    )
    .unwrap();
}

fn write_up(s: &mut Store, slug: &str, supersedes: Option<&str>) -> String {
    let r = s
        .add_decision(
            slug,
            NewDecision {
                title: "Accept reaches the kitchen as accept this order".into(),
                context: String::new(),
                chosen: NewOption {
                    label: "B".into(),
                    summary: "Accept this order".into(),
                    rejected_reason: None,
                },
                rejected: vec![NewOption {
                    label: "A".into(),
                    summary: "Plain press".into(),
                    rejected_reason: Some("a stale tap lands on a changed order".into()),
                }],
                links: vec![NewLink {
                    requirement: "R-1".into(),
                    role: Role::Satisfies,
                    rationale: String::new(),
                }],
                supersedes: supersedes.map(|item| Replacing {
                    item: item.into(),
                    reason: "Better.".into(),
                }),
                meta: Default::default(),
                refs: vec![],
            },
        )
        .unwrap();
    if supersedes.is_none() {
        let q = s.desk(slug).unwrap().points.remove(0);
        if q.answer.is_none() {
            choose(s, slug, "B");
        }
        s.resolve_point(slug, "Q-1", &r).unwrap();
    }
    r
}

fn not_why(s: &mut Store, slug: &str, d: &str, note: &str) -> Result<i64> {
    let hash = s
        .package(slug)
        .unwrap()
        .decisions
        .iter()
        .find(|x| x.reference == d)
        .unwrap()
        .content_hash
        .clone();
    s.developer_says(
        slug,
        DeveloperMessage::NotWhy {
            decision: d.into(),
            hash,
            note: note.into(),
        },
    )
}

#[test]
fn a_choice_can_change_until_the_write_up_lands_and_the_latest_one_counts() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "A");
    choose(&mut s, &slug, "B");
    assert_eq!(
        s.desk(&slug).unwrap().points[0]
            .answer
            .as_ref()
            .unwrap()
            .option,
        "B"
    );
    write_up(&mut s, &slug, None);
    let hash = s.desk(&slug).unwrap().points[0].content_hash.clone();
    let err = s
        .developer_says(
            &slug,
            DeveloperMessage::Choice {
                point: "Q-1".into(),
                option: "B".into(),
                hash,
                note: String::new(),
            },
        )
        .unwrap_err();
    assert!(err.to_string().contains("already resolved"), "{err}");
}

#[test]
fn thats_not_why_sends_the_write_up_back_with_the_note_and_the_choice_stands() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    let d = write_up(&mut s, &slug, None);
    not_why(&mut s, &slug, &d, "  It was the stale tap, not speed ").unwrap();
    let desk = s.desk(&slug).unwrap();
    let m = desk.messages.last().unwrap();
    assert_eq!(
        (
            m.author,
            m.intent.as_str(),
            m.reference.as_deref(),
            m.body.as_str()
        ),
        (
            Author::Developer,
            NOT_WHY,
            Some(d.as_str()),
            "It was the stale tap, not speed"
        )
    );
    assert_eq!(desk.points[0].state, PointState::Resolved);
    assert_eq!(desk.points[0].answer.as_ref().unwrap().option, "B");
    // The agent reads it like any message from the developer.
    let read = s.inbox(&slug).unwrap();
    assert_eq!(read.last().unwrap().intent, NOT_WHY);
}

#[test]
fn thats_not_why_with_no_note_still_says_so() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    let d = write_up(&mut s, &slug, None);
    not_why(&mut s, &slug, &d, "").unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().messages.last().unwrap().body,
        "That's not why."
    );
}

#[test]
fn thats_not_why_on_a_write_up_that_changed_since_it_was_shown_is_refused() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    let d = write_up(&mut s, &slug, None);
    let before = s.desk(&slug).unwrap().messages.len();
    let err = s
        .developer_says(
            &slug,
            DeveloperMessage::NotWhy {
                decision: d.clone(),
                hash: "what-was-shown-before".into(),
                note: String::new(),
            },
        )
        .unwrap_err();
    assert!(matches!(err, StoreError::Changed(_)), "{err}");
    assert_eq!(s.desk(&slug).unwrap().messages.len(), before);
}

#[test]
fn thats_not_why_on_a_confirmed_decision_is_refused() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    let d = write_up(&mut s, &slug, None);
    s.confirm_all(&slug, "developer").unwrap();
    let err = not_why(&mut s, &slug, &d, "late").unwrap_err();
    assert!(err.to_string().contains("not waiting on you"), "{err}");
}

#[test]
fn a_rewrite_supersedes_the_write_up_and_the_point_follows_it() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    let d1 = write_up(&mut s, &slug, None);
    not_why(&mut s, &slug, &d1, "It was the stale tap").unwrap();
    let d2 = write_up(&mut s, &slug, Some(&d1));
    let p = s.package(&slug).unwrap();
    let old = p.decisions.iter().find(|x| x.reference == d1).unwrap();
    assert_eq!(old.superseded_by.as_deref(), Some(d2.as_str()));
    // The point still names the first write-up; the dashboard follows superseded_by to D-2.
    assert_eq!(
        s.desk(&slug).unwrap().points[0].resolved_by.as_deref(),
        Some(d1.as_str())
    );
}

fn point(s: &Store, slug: &str) -> Point {
    s.desk(slug).unwrap().points.remove(0)
}

fn before(p: &Point) -> Vec<(&str, &str)> {
    p.settled_before
        .iter()
        .map(|b| (b.decision.as_str(), b.reason.as_str()))
        .collect()
}

/// The developer's answer to the one change that waits on `on`.
fn answer(s: &mut Store, slug: &str, on: &str, agreed: bool) {
    let p = s.package(slug).unwrap();
    let old = p.decisions.iter().find(|d| d.reference == on).unwrap();
    let w = old.waiting.clone().unwrap();
    let mut seen = vec![(on.to_string(), old.content_hash.clone())];
    if let Some(by) = &w.by {
        let new = p.decisions.iter().find(|d| &d.reference == by).unwrap();
        seen.push((by.clone(), new.content_hash.clone()));
    }
    let a = ChangeAnswer {
        id: w.id,
        agreed,
        seen,
        note: String::new(),
    };
    s.answer_change(slug, &a, "developer").unwrap();
}

#[test]
fn a_question_opens_again_when_the_agent_withdraws_its_decision() {
    let (mut s, slug) = setup();
    let d1 = write_up(&mut s, &slug, None);
    assert_eq!(s.desk(&slug).unwrap().counts.open_points, 0);
    assert!(s.questions_opened_by(&slug, &d1).unwrap().is_empty());

    s.withdraw(&slug, &d1, "Asked too early").unwrap();
    let p = point(&s, &slug);
    assert_eq!((p.state, &p.resolved_by), (PointState::Answered, &None));
    assert_eq!(before(&p), [("D-1", "Asked too early")]);
    assert_eq!(s.desk(&slug).unwrap().counts.open_points, 1);
    let open = s.questions_opened_by(&slug, &d1).unwrap();
    let b = Some("B".to_string());
    assert_eq!((open[0].question.as_str(), &open[0].choice), ("Q-1", &b));

    // Their choice stays, and a new decision settles it. What was withdrawn stays, too.
    let d2 = write_up(&mut s, &slug, None);
    let p = point(&s, &slug);
    assert_eq!(p.state, PointState::Resolved);
    assert_eq!(p.resolved_by.as_deref(), Some(d2.as_str()));
    assert_eq!(before(&p), [("D-1", "Asked too early")]);
    assert!(s.questions_opened_by(&slug, &d1).unwrap().is_empty());
    assert!(s.resolve_point(&slug, "Q-1", &d2).is_err());

    s.withdraw(&slug, &d2, "That neither").unwrap();
    let p = point(&s, &slug);
    assert_eq!(
        before(&p),
        [("D-1", "Asked too early"), ("D-2", "That neither")]
    );
}

#[test]
fn a_question_that_opens_again_keeps_the_developers_choice() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    let d = write_up(&mut s, &slug, None);
    s.withdraw(&slug, &d, "Written for the wrong option")
        .unwrap();
    let p = point(&s, &slug);
    assert_eq!(p.state, PointState::Answered);
    assert_eq!(p.answer.unwrap().option, "B");
    let open = s.questions_opened_by(&slug, &d).unwrap();
    assert_eq!(open[0].choice.as_deref(), Some("B"));
    choose(&mut s, &slug, "A");
    assert_eq!(point(&s, &slug).answer.unwrap().option, "A");
}

#[test]
fn a_question_follows_its_decision_to_the_one_that_replaced_it() {
    let (mut s, slug) = setup();
    let d1 = write_up(&mut s, &slug, None);
    let d2 = write_up(&mut s, &slug, Some(&d1));
    assert_eq!(point(&s, &slug).state, PointState::Resolved);
    // The old one was already replaced: that it goes changes nothing.
    s.withdraw(&slug, &d1, "Old").unwrap();
    assert_eq!(point(&s, &slug).state, PointState::Resolved);
    assert!(s.withdraw_desk_item(&slug, "Q-1", "Not needed").is_err());

    s.withdraw(&slug, &d2, "Not this either").unwrap();
    let p = point(&s, &slug);
    assert_eq!(p.state, PointState::Answered);
    assert_eq!(before(&p), [("D-2", "Not this either")]);
}

#[test]
fn the_developers_no_opens_the_question_and_tells_the_agent() {
    let (mut s, slug) = setup();
    // A confirmed decision that no question asked for, and one that would replace it.
    let d1 = write_up(&mut s, &slug, None);
    s.confirm_all(&slug, "developer").unwrap();
    s.add_point(
        &slug,
        NewPoint {
            label: "3".into(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: "Accept twice".into(),
            question: "What does a second press do?".into(),
            context: String::new(),
            options: ["A", "B"]
                .map(|l| PointOption {
                    label: l.into(),
                    title: format!("Way {l}"),
                    summary: String::new(),
                    cost: String::new(),
                    undo: String::new(),
                })
                .to_vec(),
            requirements: vec![],
        },
    )
    .unwrap();
    let hash = s.desk(&slug).unwrap().points[1].content_hash.clone();
    let b = DeveloperMessage::Choice {
        point: "Q-2".into(),
        option: "B".into(),
        hash,
        note: String::new(),
    };
    s.developer_says(&slug, b).unwrap();
    let d2 = write_up(&mut s, &slug, Some(&d1));
    s.resolve_point(&slug, "Q-2", &d2).unwrap();
    s.inbox(&slug).unwrap();

    answer(&mut s, &slug, &d1, false);
    let points = s.desk(&slug).unwrap().points;
    assert_eq!(points[0].state, PointState::Resolved, "D-1 still stands");
    assert_eq!(points[1].state, PointState::Answered);
    assert_eq!(points[1].settled_before[0].decision, d2);
    let told = s.inbox(&slug).unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(
        told[0].body,
        "Keep D-1. D-2 is withdrawn. Q-2 is open again. The developer's choice B still stands: write a new decision for it."
    );
}

#[test]
fn the_developers_yes_to_a_withdrawal_opens_the_question_and_tells_the_agent() {
    let (mut s, slug) = setup();
    let d = write_up(&mut s, &slug, None);
    s.confirm_all(&slug, "developer").unwrap();
    s.inbox(&slug).unwrap();
    s.withdraw(&slug, &d, "The kitchen has no tablet").unwrap();
    assert_eq!(
        point(&s, &slug).state,
        PointState::Resolved,
        "only asked for"
    );
    answer(&mut s, &slug, &d, true);
    assert_eq!(point(&s, &slug).state, PointState::Answered);
    let told = s.inbox(&slug).unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(
        told[0].body,
        "D-1 is withdrawn. Q-1 is open again. The developer's choice B still stands: write a new decision for it."
    );
}

#[test]
fn the_agent_is_told_that_a_choice_still_stands() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "A");
    choose(&mut s, &slug, "B");
    let d = write_up(&mut s, &slug, None);
    s.confirm_all(&slug, "developer").unwrap();
    s.withdraw(&slug, &d, "The kitchen has no tablet").unwrap();
    s.inbox(&slug).unwrap();
    answer(&mut s, &slug, &d, true);
    // Nothing waits for the developer, so the agent must not wait for them either.
    assert_eq!(point(&s, &slug).state, PointState::Answered);
    assert_eq!(s.desk(&slug).unwrap().counts.needs_you, 0);
    assert_eq!(
        s.inbox(&slug).unwrap()[0].body,
        "D-1 is withdrawn. Q-1 is open again. The developer's choice B still stands: write a new decision for it."
    );
}

#[test]
fn what_settled_a_question_before_cannot_be_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    drop(Store::open(&db).unwrap());
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute_batch(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO settled_before (point_id, decision_id, until) VALUES (1, 1, 'x');",
    )
    .unwrap();
    assert!(c
        .execute("UPDATE settled_before SET until = 'y'", [])
        .is_err());
    assert!(c.execute("DELETE FROM settled_before", []).is_err());
}
