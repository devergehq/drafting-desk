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
                supersedes: supersedes.map(str::to_string),
                meta: Default::default(),
                refs: vec![],
            },
        )
        .unwrap();
    if supersedes.is_none() {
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
    choose(&mut s, &slug, "B");
    choose(&mut s, &slug, "A");
    assert_eq!(
        s.desk(&slug).unwrap().points[0]
            .answer
            .as_ref()
            .unwrap()
            .option,
        "A"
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
