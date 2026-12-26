//! An answer from the conversation: the agent notes it, and it counts once the developer says yes.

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

/// Refused with these words, and no decision is left behind.
fn refused(s: &mut Store, slug: &str, chosen: &str, why: &str) {
    let e = decide(s, slug, chosen).unwrap_err().to_string();
    assert!(e.contains(why), "{e}");
    assert!(s.package(slug).unwrap().decisions.is_empty());
}

#[test]
fn a_decision_settles_a_question_only_with_the_developers_answer() {
    let (mut s, slug) = setup();
    refused(&mut s, &slug, "B", "Q-1 has no answer from the developer yet. Ask on the desk, or record what they said in the conversation with `point heard`.");
    choose(&mut s, &slug, "A");
    refused(&mut s, &slug, "B", "The developer chose A on Q-1, and this decision chooses B. Record the option they chose, or ask again.");
    refused(
        &mut s,
        &slug,
        "steel",
        "The developer chose A on Q-1, and this decision chooses B.",
    );
    refused(&mut s, &slug, "Wood", "doesn't say which option it chooses");
    assert_eq!(q1(&s, &slug).state, PointState::Answered);
    decide(&mut s, &slug, "a").unwrap();
    assert_eq!(q1(&s, &slug).state, PointState::Resolved);
}

#[test]
fn a_decision_can_name_the_option_by_its_title() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "A");
    decide(&mut s, &slug, "Glass").unwrap();
    assert_eq!(q1(&s, &slug).state, PointState::Resolved);
}

#[test]
fn labels_that_differ_only_in_case_are_two_options() {
    let (mut s, slug) = setup();
    let option = |label: &str, title: &str| PointOption {
        label: label.into(),
        title: title.into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    let point = NewPoint {
        label: String::new(),
        kind: PointKind::Question,
        section: "backend".into(),
        title: "The bench".into(),
        question: "Which bench?".into(),
        context: String::new(),
        options: vec![option("a", "Oak"), option("A", "Steel")],
        requirements: vec![],
    };
    let q = s.add_point(&slug, point).unwrap();
    assert_eq!(s.hear(&slug, &q, "A", "Steel.").unwrap().option, "A");
    let note = s.hear(&slug, &q, "a", "Oak, please.").unwrap();
    assert_eq!(note.option, "a");
    s.answer_heard(&slug, &q, note.id, true).unwrap();

    let items = r#"{"decisions":[{"title":"Steel","chosen":{"label":"A"},"req":["R-1"]},
        {"title":"Oak","chosen":{"label":"a"},"req":["R-1"]}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    let e = s.resolve_point(&slug, &q, "D-1").unwrap_err().to_string();
    assert!(
        e.contains("The developer chose a on Q-2, and this decision chooses A."),
        "{e}"
    );
    s.resolve_point(&slug, &q, "D-2").unwrap();
}

#[test]
fn settling_it_with_a_decision_that_is_there_has_the_same_rule() {
    let (mut s, slug) = setup();
    let items = r#"{"decisions":[{"title":"Steel","chosen":{"label":"B"},"req":["R-1"]}]}"#;
    s.import(&slug, serde_json::from_str(items).unwrap())
        .unwrap();
    assert!(s.resolve_point(&slug, "Q-1", "D-1").is_err());
    choose(&mut s, &slug, "A");
    assert!(s.resolve_point(&slug, "Q-1", "D-1").is_err());
    choose(&mut s, &slug, "B");
    s.resolve_point(&slug, "Q-1", "D-1").unwrap();
}

#[test]
fn what_the_agent_heard_is_no_answer_until_the_developer_says_yes() {
    let (mut s, slug) = setup();
    let needed = s.desk(&slug).unwrap().counts.needs_you;
    let h = s.hear(&slug, "Q-1", "b", " The steel one. ").unwrap();
    let p = q1(&s, &slug);
    assert_eq!((p.state, &p.heard), (PointState::Open, &Some(h.clone())));
    assert_eq!(
        (h.option.as_str(), h.words.as_str()),
        ("B", "The steel one.")
    );
    assert!(p.answer.is_none());
    assert_eq!(s.desk(&slug).unwrap().counts.needs_you, needed);
    refused(&mut s, &slug, "B", "waits for their yes on the desk");

    s.answer_heard(&slug, "Q-1", h.id, true).unwrap();
    let p = q1(&s, &slug);
    assert_eq!((p.state, &p.heard), (PointState::Answered, &None));
    let a = p.answer.unwrap();
    assert_eq!(
        (a.option.as_str(), a.heard.as_deref()),
        ("B", Some("The steel one."))
    );
    // The agent reads it like any choice.
    let told = s.inbox(&slug).unwrap();
    assert_eq!((told.len(), told[0].kind), (1, MessageKind::Choice));
    decide(&mut s, &slug, "B").unwrap();
}

#[test]
fn a_no_opens_the_question_and_tells_the_agent() {
    let (mut s, slug) = setup();
    let h = s.hear(&slug, "Q-1", "B", "Steel.").unwrap();
    s.answer_heard(&slug, "Q-1", h.id, false).unwrap();
    let p = q1(&s, &slug);
    assert_eq!((p.state, p.heard), (PointState::Open, None));
    let told = s.inbox(&slug).unwrap();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].body, "I did not choose B on Q-1. It is open again.");
    assert_eq!(told[0].reference.as_deref(), Some("Q-1"));
    refused(&mut s, &slug, "B", "has no answer from the developer yet");
    // Heard again it is a new note, also in the same words.
    let again = s.hear(&slug, "Q-1", "B", "Steel.").unwrap();
    assert_ne!(again.id, h.id);
    assert_eq!(q1(&s, &slug).heard, Some(again));
}

#[test]
fn a_press_counts_only_for_the_note_that_was_shown() {
    let (mut s, slug) = setup();
    let first = s.hear(&slug, "Q-1", "A", "Glass.").unwrap();
    assert_eq!(s.hear(&slug, "Q-1", "A", "Glass.").unwrap(), first);
    let second = s.hear(&slug, "Q-1", "B", "No, steel.").unwrap();
    for agreed in [true, false] {
        let e = s.answer_heard(&slug, "Q-1", first.id, agreed).unwrap_err();
        assert!(matches!(e, StoreError::Changed(_)));
    }
    assert_eq!(q1(&s, &slug).heard, Some(second.clone()));
    assert!(s.inbox(&slug).unwrap().is_empty());
    s.answer_heard(&slug, "Q-1", second.id, true).unwrap();
    assert!(s.answer_heard(&slug, "Q-1", second.id, false).is_err());
}

#[test]
fn an_option_chosen_on_the_desk_takes_the_place_of_a_note() {
    let (mut s, slug) = setup();
    let h = s.hear(&slug, "Q-1", "B", "Steel.").unwrap();
    choose(&mut s, &slug, "A");
    let p = q1(&s, &slug);
    assert_eq!((p.state, p.heard), (PointState::Answered, None));
    let a = p.answer.unwrap();
    assert_eq!((a.option.as_str(), a.heard), ("A", None));
    assert!(s.answer_heard(&slug, "Q-1", h.id, true).is_err());
    let e = s.hear(&slug, "Q-1", "B", "Steel.").unwrap_err().to_string();
    assert!(e.contains("already chosen A on Q-1"), "{e}");
}

#[test]
fn a_note_needs_an_option_of_the_question_and_words() {
    let (mut s, slug) = setup();
    for (option, words) in [("C", "Wood."), ("B", "  ")] {
        assert!(s.hear(&slug, "Q-1", option, words).is_err());
    }
    assert!(q1(&s, &slug).heard.is_none());
}

#[test]
fn a_question_with_a_note_cannot_be_withdrawn() {
    let (mut s, slug) = setup();
    let gone = |s: &mut Store| s.withdraw_desk_item(&slug, "Q-1", "Not needed");
    let h = s.hear(&slug, "Q-1", "B", "Steel.").unwrap();
    let e = gone(&mut s).unwrap_err().to_string();
    assert!(
        e.contains("waits for their yes or no on the desk, so it can't be withdrawn"),
        "{e}"
    );
    // After a yes it is an answer like any other, and withdrawing it asks them.
    s.answer_heard(&slug, "Q-1", h.id, true).unwrap();
    assert!(!gone(&mut s).unwrap());
    assert_eq!(q1(&s, &slug).state, PointState::Answered);
}

#[test]
fn a_question_can_be_withdrawn_after_a_no() {
    let (mut s, slug) = setup();
    let h = s.hear(&slug, "Q-1", "B", "Steel.").unwrap();
    s.answer_heard(&slug, "Q-1", h.id, false).unwrap();
    s.withdraw_desk_item(&slug, "Q-1", "Not needed").unwrap();
    assert_eq!(q1(&s, &slug).state, PointState::Withdrawn);
}
