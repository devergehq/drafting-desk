//! The agent asks to withdraw a question that the developer has answered, and they say yes or no.

use drafting_desk_store::*;

fn setup() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let new = NewSession {
        title: "Accept / Decline".into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: String::new(),
        tier: Tier::Full,
        area: None,
    };
    let slug = s.create_session(new).unwrap().slug;
    let items = r#"{"requirements":[{"kind":"criterion","origin":"ticket","text":"Every stop has a roof."}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    let option = |label: &str, title: &str| PointOption {
        label: label.into(),
        title: title.into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    let point = NewPoint {
        label: "1".into(),
        kind: PointKind::Question,
        section: "backend".into(),
        title: "Roofs".into(),
        question: "Which roof?".into(),
        context: String::new(),
        options: vec![option("A", "Glass"), option("B", "Steel")],
        requirements: vec!["R-1".into()],
    };
    s.add_point(&slug, point).unwrap();
    (s, slug)
}

fn q1(s: &Store, slug: &str) -> Point {
    s.desk(slug).unwrap().points.remove(0)
}

fn choose(s: &mut Store, slug: &str, option: &str) {
    let hash = q1(s, slug).content_hash;
    let m = DeveloperMessage::Choice {
        point: "Q-1".into(),
        option: option.into(),
        hash,
        note: String::new(),
    };
    s.developer_says(slug, m).unwrap();
}

fn decide(s: &mut Store, slug: &str, chosen: &str) -> Result<String> {
    let new = NewDecision {
        title: "The roof".into(),
        context: String::new(),
        chosen: NewOption {
            label: chosen.into(),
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
    };
    s.decide(slug, new, Some("Q-1"))
}

/// Answered with B, and asked to go.
fn asked() -> (Store, String, i64) {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    s.inbox(&slug).unwrap();
    assert!(!s
        .withdraw_desk_item(&slug, "Q-1", " Folded into Q-2 ")
        .unwrap());
    let id = q1(&s, &slug).withdrawal.unwrap().id;
    (s, slug, id)
}

fn say(id: i64, option: &str, agreed: bool, note: &str) -> WithdrawalAnswer {
    WithdrawalAnswer {
        id,
        option: option.into(),
        agreed,
        note: note.into(),
    }
}

fn told(s: &mut Store, slug: &str) -> Vec<String> {
    let all = s.inbox(slug).unwrap();
    assert!(all.iter().all(|m| m.reference.as_deref() == Some("Q-1")));
    all.into_iter().map(|m| m.body).collect()
}

#[test]
fn an_answered_question_stays_until_the_developer_agrees() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    let before = s.desk(&slug).unwrap().counts;
    s.withdraw_desk_item(&slug, "Q-1", " Folded into Q-2 ")
        .unwrap();
    let p = q1(&s, &slug);
    assert_eq!(
        (p.state, p.withdrawn_reason.as_deref()),
        (PointState::Answered, None)
    );
    assert_eq!(p.answer.unwrap().option, "B");
    assert_eq!(p.withdrawal.unwrap().reason, "Folded into Q-2");
    let now = s.desk(&slug).unwrap().counts;
    assert_eq!(now.needs_you, before.needs_you + 1);
    assert_eq!(now.to_confirm, before.to_confirm);
}

#[test]
fn it_counts_wherever_the_developer_is_waited_for() {
    let (mut s, slug, _) = asked();
    assert_eq!(s.list_sessions().unwrap()[0].open_points, 1);
    let q1 = q1(&s, &slug);
    // Closing names what is left unfinished, and is refused with a list that leaves this out.
    let r1 = &s.package(&slug).unwrap().requirements[0];
    let mut read = vec![(r1.reference.clone(), r1.content_hash.clone())];
    let mut close = |read: &[(String, String)]| {
        s.close_session_as_read(&slug, Outcome::Dropped, "", "developer", Some(read))
    };
    assert!(close(&read).is_err());
    read.push(("Q-1".into(), q1.content_hash));
    close(&read).unwrap();
}

#[test]
fn a_yes_withdraws_it_for_the_agents_reason() {
    let (mut s, slug, id) = asked();
    s.answer_withdrawal(&slug, "Q-1", &say(id, "B", true, "not sent"))
        .unwrap();
    let p = q1(&s, &slug);
    assert_eq!((p.state, p.withdrawal), (PointState::Withdrawn, None));
    assert_eq!(p.withdrawn_reason.as_deref(), Some("Folded into Q-2"));
    assert_eq!(told(&mut s, &slug), ["Q-1 is withdrawn."]);
}

#[test]
fn a_no_keeps_it_with_its_answer_and_tells_the_agent() {
    let (mut s, slug, id) = asked();
    s.answer_withdrawal(&slug, "Q-1", &say(id, "B", false, " "))
        .unwrap();
    let p = q1(&s, &slug);
    assert_eq!((p.state, p.withdrawal), (PointState::Answered, None));
    assert_eq!(p.answer.unwrap().option, "B");
    assert_eq!(told(&mut s, &slug), ["Keep Q-1. My answer is still B."]);
    // Asked again it is a new request, also for the same reason, and this one has a reason back.
    s.withdraw_desk_item(&slug, "Q-1", "Folded into Q-2")
        .unwrap();
    let again = q1(&s, &slug).withdrawal.unwrap().id;
    assert_ne!(again, id);
    s.answer_withdrawal(&slug, "Q-1", &say(again, "B", false, " We need\nit. "))
        .unwrap();
    assert_eq!(
        told(&mut s, &slug),
        ["Keep Q-1. My answer is still B. We need it."]
    );
    decide(&mut s, &slug, "B").unwrap();
}

#[test]
fn a_press_counts_only_for_the_request_that_was_shown() {
    let (mut s, slug, first) = asked();
    s.withdraw_desk_item(&slug, "Q-1", "Folded into Q-2")
        .unwrap();
    assert_eq!(q1(&s, &slug).withdrawal.unwrap().id, first);
    s.withdraw_desk_item(&slug, "Q-1", "Out of scope").unwrap();
    let second = q1(&s, &slug).withdrawal.unwrap().id;
    for agreed in [true, false] {
        let e = s
            .answer_withdrawal(&slug, "Q-1", &say(first, "B", agreed, ""))
            .unwrap_err();
        assert!(matches!(e, StoreError::Changed(_)));
    }
    assert_eq!(q1(&s, &slug).withdrawal.unwrap().id, second);
    assert!(told(&mut s, &slug).is_empty());
    s.answer_withdrawal(&slug, "Q-1", &say(second, "B", false, ""))
        .unwrap();
    assert!(s
        .answer_withdrawal(&slug, "Q-1", &say(second, "B", true, ""))
        .is_err());
}

#[test]
fn a_press_beside_an_answer_that_changed_is_refused() {
    let (mut s, slug, id) = asked();
    choose(&mut s, &slug, "A");
    assert_eq!(q1(&s, &slug).withdrawal.unwrap().id, id);
    for agreed in [true, false] {
        let e = s
            .answer_withdrawal(&slug, "Q-1", &say(id, "B", agreed, ""))
            .unwrap_err();
        assert!(matches!(e, StoreError::Changed(_)));
    }
    assert_eq!(q1(&s, &slug).state, PointState::Answered);
    s.answer_withdrawal(&slug, "Q-1", &say(id, "A", true, ""))
        .unwrap();
}

#[test]
fn a_decision_ends_the_request_for_good() {
    let (mut s, slug, id) = asked();
    let d = decide(&mut s, &slug, "B").unwrap();
    assert_eq!(q1(&s, &slug).withdrawal, None);
    assert!(s
        .answer_withdrawal(&slug, "Q-1", &say(id, "B", true, ""))
        .is_err());
    // The question opens again, and the old request does not come back with it.
    s.withdraw(&slug, &d, "Too early").unwrap();
    let p = q1(&s, &slug);
    assert_eq!((p.state, p.withdrawal), (PointState::Answered, None));
}

#[test]
fn a_question_nobody_answered_is_withdrawn_at_once() {
    let (mut s, slug) = setup();
    assert!(s
        .withdraw_desk_item(&slug, "Q-1", "Folded into Q-2")
        .unwrap());
    assert_eq!(q1(&s, &slug).state, PointState::Withdrawn);
    // Gone is gone: nothing is asked about it afterwards.
    assert!(s.withdraw_desk_item(&slug, "Q-1", "Again").is_err());
}
