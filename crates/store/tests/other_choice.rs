//! A decision that replaces another one can choose another option than the developer did. That is
//! not refused, since decisions are brought in line with what was built, but it is marked.

use drafting_desk_store::*;

/// A question with two options and one requirement.
fn setup() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let new = NewSession {
        title: "Tram stops".into(),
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
        label: String::new(),
        kind: PointKind::Question,
        section: "backend".into(),
        title: "Roofs".into(),
        question: "Which roof?".into(),
        context: String::new(),
        options: vec![option("A", "Glass"), option("B", "Steel")],
        requirements: vec![],
    };
    s.add_point(&slug, point).unwrap();
    (s, slug)
}

fn choose(s: &mut Store, slug: &str, option: &str) {
    let hash = s.desk(slug).unwrap().points[0].content_hash.clone();
    let m = DeveloperMessage::Choice {
        point: "Q-1".into(),
        option: option.into(),
        hash,
        note: String::new(),
    };
    s.developer_says(slug, m).unwrap();
}

/// Through the import, as an agent that brings its decisions in line does it.
fn write(s: &mut Store, slug: &str, chosen: &str, replaces: Option<&str>) {
    let mut d =
        serde_json::json!({ "title": "The roof", "chosen": { "label": chosen }, "req": ["R-1"] });
    if let Some(r) = replaces {
        d["supersedes"] = r.into();
        d["reason"] = "Better.".into();
    }
    let items = serde_json::json!({ "decisions": [d] });
    s.import(slug, serde_json::from_value(items).unwrap())
        .unwrap();
}

/// What is marked on a decision: the choice, and what it chooses instead.
fn marked(s: &Store, slug: &str, d: &str) -> Vec<(String, Option<String>)> {
    let p = s.package(slug).unwrap();
    let d = p.decisions.into_iter().find(|x| x.reference == d).unwrap();
    d.other_choice
        .into_iter()
        .map(|o| {
            assert_eq!(o.point, "1");
            (o.chose, o.decides)
        })
        .collect()
}

fn other(chose: &str, decides: Option<&str>) -> Vec<(String, Option<String>)> {
    vec![(chose.into(), decides.map(Into::into))]
}

#[test]
fn a_chain_of_replacements_is_compared_with_the_choice() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    write(&mut s, &slug, "B", None);
    s.resolve_point(&slug, "Q-1", "D-1").unwrap();
    assert!(marked(&s, &slug, "D-1").is_empty());

    write(&mut s, &slug, "A", Some("D-1"));
    assert_eq!(marked(&s, &slug, "D-2"), other("B", Some("A")));
    assert!(marked(&s, &slug, "D-1").is_empty(), "it is replaced");
    write(&mut s, &slug, "glass", Some("D-2"));
    assert_eq!(marked(&s, &slug, "D-3"), other("B", Some("A")));
    write(&mut s, &slug, "Wood", Some("D-3"));
    assert_eq!(marked(&s, &slug, "D-4"), other("B", None));
    // The same option again, by its title: nothing to say.
    write(&mut s, &slug, "Steel", Some("D-4"));
    assert!(marked(&s, &slug, "D-5").is_empty());
}

#[test]
fn the_choice_that_counts_is_the_last_one() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    choose(&mut s, &slug, "A");
    write(&mut s, &slug, "A", None);
    s.resolve_point(&slug, "Q-1", "D-1").unwrap();
    write(&mut s, &slug, "B", Some("D-1"));
    assert_eq!(marked(&s, &slug, "D-2"), other("A", Some("B")));
    write(&mut s, &slug, "A", Some("D-2"));
    assert!(marked(&s, &slug, "D-3").is_empty());
}

#[test]
fn one_that_would_replace_a_confirmed_decision_is_marked_while_it_waits() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    write(&mut s, &slug, "B", None);
    s.resolve_point(&slug, "Q-1", "D-1").unwrap();
    s.confirm_all(&slug, "developer").unwrap();
    write(&mut s, &slug, "A", Some("D-1"));
    assert_eq!(marked(&s, &slug, "D-2"), other("B", Some("A")));
    assert!(marked(&s, &slug, "D-1").is_empty(), "in force");
    // One more in its place: it waits for the same confirmed decision.
    write(&mut s, &slug, "Wood", Some("D-2"));
    assert_eq!(marked(&s, &slug, "D-3"), other("B", None));

    let p = s.package(&slug).unwrap();
    let hash = |r: &str| {
        let d = p.decisions.iter().find(|d| d.reference == r).unwrap();
        (r.to_string(), d.as_shown().clone())
    };
    let yes = ChangeAnswer {
        id: p.decisions[0].waiting.as_ref().unwrap().id,
        agreed: true,
        seen: vec![hash("D-1"), hash("D-3")],
        note: String::new(),
    };
    s.answer_change(&slug, &yes, "developer").unwrap();
    // They have agreed to it: nothing waits.
    assert!(marked(&s, &slug, "D-3").is_empty());
}

#[test]
fn a_decision_that_settles_nothing_is_not_marked() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    write(&mut s, &slug, "A", None);
    assert!(marked(&s, &slug, "D-1").is_empty());
}

/// A decision's hash as a page shows it now, or as one from before the notes would.
fn hashes(s: &Store, slug: &str, d: &str) -> (String, String) {
    let p = s.package(slug).unwrap();
    let d = p.decisions.into_iter().find(|x| x.reference == d).unwrap();
    (d.as_shown().clone(), d.content_hash)
}

fn status(s: &Store, slug: &str, d: &str) -> Status {
    let p = s.package(slug).unwrap();
    let d = p.decisions.iter().find(|x| x.reference == d).unwrap();
    d.status
}

/// D-2 chooses A and is marked: B was chosen, and D-1 settled it.
fn with_a_note() -> (Store, String) {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    write(&mut s, &slug, "B", None);
    s.resolve_point(&slug, "Q-1", "D-1").unwrap();
    write(&mut s, &slug, "A", Some("D-1"));
    assert_eq!(marked(&s, &slug, "D-2"), other("B", Some("A")));
    (s, slug)
}

fn changed<T: std::fmt::Debug>(r: Result<T>, what: &str) {
    match r {
        Err(StoreError::Changed(d)) => assert_eq!(d, what),
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn a_confirm_is_for_the_notes_that_were_shown() {
    let (mut s, slug) = with_a_note();
    s.confirm(&slug, "R-1", "developer").unwrap();
    let (shown, words) = hashes(&s, &slug, "D-2");
    assert_ne!(shown, words);
    // As a page sends it that knows of no notes.
    let without = [("D-2".to_string(), Some(words.clone()))];
    changed(s.confirm_items(&slug, &without, "developer"), "D-2");
    assert_eq!(status(&s, &slug, "D-2"), Status::Proposed);

    let with = [("D-2".to_string(), Some(shown))];
    s.confirm_items(&slug, &with, "developer").unwrap();
    // What is recorded is the content: without the note it does not look changed.
    assert_eq!(status(&s, &slug, "D-2"), Status::Confirmed);
    assert_eq!(hashes(&s, &slug, "D-2"), (words.clone(), words));
}

#[test]
fn several_confirms_are_refused_together() {
    let (mut s, slug) = with_a_note();
    let r = s.package(&slug).unwrap().requirements[0]
        .content_hash
        .clone();
    let (shown, words) = hashes(&s, &slug, "D-2");
    let all = |d: &str| {
        [
            ("R-1".to_string(), Some(r.clone())),
            ("D-2".to_string(), Some(d.to_string())),
        ]
    };
    changed(s.confirm_items(&slug, &all(&words), "developer"), "D-2");
    let p = s.package(&slug).unwrap();
    assert_eq!(p.requirements[0].status, Status::Proposed);
    s.confirm_items(&slug, &all(&shown), "developer").unwrap();
}

#[test]
fn a_yes_to_a_replacement_is_for_the_notes_that_were_shown() {
    let (mut s, slug) = setup();
    choose(&mut s, &slug, "B");
    write(&mut s, &slug, "B", None);
    s.confirm_all(&slug, "developer").unwrap();
    write(&mut s, &slug, "A", Some("D-1"));
    // Nothing settles the question yet, so there is no note.
    assert!(marked(&s, &slug, "D-2").is_empty());
    let answer = |s: &Store, agreed: bool| ChangeAnswer {
        id: s.package(&slug).unwrap().decisions[0]
            .waiting
            .as_ref()
            .unwrap()
            .id,
        agreed,
        seen: ["D-1", "D-2"]
            .map(|d| (d.to_string(), hashes(s, &slug, d).0))
            .to_vec(),
        note: String::new(),
    };
    let (yes, no) = (answer(&s, true), answer(&s, false));
    let words = hashes(&s, &slug, "D-2").1;
    s.resolve_point(&slug, "Q-1", "D-1").unwrap();
    assert_eq!(marked(&s, &slug, "D-2"), other("B", Some("A")));
    assert_eq!(hashes(&s, &slug, "D-2").1, words, "its words are the same");

    changed(s.answer_change(&slug, &yes, "developer"), "D-2");
    changed(s.answer_change(&slug, &no, "developer"), "D-2");
    assert_eq!(status(&s, &slug, "D-1"), Status::Confirmed);
    assert_eq!(status(&s, &slug, "D-2"), Status::Proposed);

    let yes = answer(&s, true);
    s.answer_change(&slug, &yes, "developer").unwrap();
    assert_eq!(status(&s, &slug, "D-2"), Status::Confirmed);
}

#[test]
fn a_note_that_went_is_a_change_too() {
    let (mut s, slug) = with_a_note();
    s.confirm(&slug, "R-1", "developer").unwrap();
    let (shown, words) = hashes(&s, &slug, "D-2");
    s.withdraw(&slug, "D-2", "Not needed").unwrap();
    write(&mut s, &slug, "A", None);
    // The same words with no question behind them.
    assert!(marked(&s, &slug, "D-3").is_empty());
    let (now, plain) = hashes(&s, &slug, "D-3");
    assert_eq!(now, plain);
    assert_ne!(shown, words);
    changed(
        s.confirm_items(&slug, &[("D-3".into(), Some(shown))], "developer"),
        "D-3",
    );
}

#[test]
fn thats_not_why_is_for_the_notes_that_were_shown() {
    let (mut s, slug) = with_a_note();
    let (shown, words) = hashes(&s, &slug, "D-2");
    let not_why = |hash: String| DeveloperMessage::NotWhy {
        decision: "D-2".into(),
        hash,
        note: String::new(),
    };
    changed(s.developer_says(&slug, not_why(words)), "D-2");
    s.developer_says(&slug, not_why(shown)).unwrap();
}

#[test]
fn the_note_goes_with_the_yes_and_that_is_no_change() {
    let (mut s, slug) = with_a_note();
    s.confirm(&slug, "R-1", "developer").unwrap();
    let (shown, words) = hashes(&s, &slug, "D-2");
    let press = |h: &str| [("D-2".to_string(), Some(h.to_string()))];
    let done = s.confirm_items(&slug, &press(&shown), "developer").unwrap();
    assert_eq!(done, ["D-2"]);
    // The same press again: it is confirmed, and nothing is recorded twice.
    let again = s.confirm_items(&slug, &press(&shown), "developer").unwrap();
    assert!(again.is_empty());
    changed(
        s.confirm_items(&slug, &press("other words"), "developer"),
        "D-2",
    );

    // The answer to what would replace it, from a page that showed it with its note.
    write(&mut s, &slug, "B", Some("D-2"));
    let yes = |d2: &str| ChangeAnswer {
        id: s.package(&slug).unwrap().decisions[1]
            .waiting
            .as_ref()
            .unwrap()
            .id,
        agreed: true,
        seen: vec![
            ("D-2".into(), d2.into()),
            ("D-3".into(), hashes(&s, &slug, "D-3").0),
        ],
        note: String::new(),
    };
    let (right, wrong) = (yes(&shown), yes(&shown.replace(&words, "other words")));
    changed(s.answer_change(&slug, &wrong, "developer"), "D-2");
    s.answer_change(&slug, &right, "developer").unwrap();
    assert_eq!(status(&s, &slug, "D-3"), Status::Confirmed);
}
