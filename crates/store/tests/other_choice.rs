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
        (r.to_string(), d.content_hash.clone())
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
