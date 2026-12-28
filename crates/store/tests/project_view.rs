//! The project view's counts, the export preview, and questions answered or raised in the dashboard.

use drafting_desk_store::project::{split_req, PreviewFile, Question, Ruling};
use drafting_desk_store::*;

fn store() -> Store {
    let mut s = Store::open_in_memory().unwrap();
    s.create_project("trams", "Tram timetable", "spec v1", "Day lines only")
        .unwrap();
    s
}

fn area(s: &mut Store, area: &str) -> String {
    area_held(s, area, None)
}

fn area_held(s: &mut Store, area: &str, hold: Option<&str>) -> String {
    s.create_session(NewSession {
        title: format!("Area {area}"),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: String::new(),
        tier: Tier::Full,
        area: Some(NewArea {
            project: "trams".into(),
            area: area.into(),
            hold_reason: hold.map(str::to_string),
        }),
    })
    .unwrap()
    .slug
}

fn key(s: &mut Store, slug: &str, k: &str) -> String {
    s.add_requirement(
        slug,
        NewRequirement {
            kind: RequirementKind::Functional,
            origin: Origin::Ticket,
            source_quote: None,
            text: format!("{k} text"),
            spec: Some(NewSpec {
                key: k.into(),
                spec_kind: "fr".into(),
                spec_text: None,
                held: false,
            }),
        },
    )
    .unwrap()
}

fn link(r: &str) -> NewLink {
    let (requirement, rationale) = split_req(r);
    NewLink {
        requirement,
        role: Role::Satisfies,
        rationale,
    }
}

fn decision(
    s: &mut Store,
    slug: &str,
    reqs: &[&str],
    meta: DecisionMeta,
    refs: Vec<NewRef>,
) -> Result<String> {
    s.add_decision(
        slug,
        NewDecision {
            title: "Decide".into(),
            context: String::new(),
            chosen: NewOption {
                label: "A".into(),
                summary: "a".into(),
                rejected_reason: None,
            },
            rejected: vec![],
            links: reqs.iter().map(|r| link(r)).collect(),
            supersedes: None,
            meta,
            refs,
        },
    )
}

fn ruling(s: &mut Store, r: &str, keys: &[&str]) {
    s.add_ruling(
        "trams",
        Ruling {
            reference: r.into(),
            who: "Nora".into(),
            decided_on: "2026-12-14".into(),
            quote: "so ruled".into(),
            url: Some(format!("https://example.com/{r}")),
            keys: keys.iter().map(|k| k.to_string()).collect(),
            source: "test".into(),
        },
    )
    .unwrap();
}

fn confirm(s: &mut Store, slug: &str, refs: &[&str]) {
    let items: Vec<(String, Option<String>)> = refs.iter().map(|r| (r.to_string(), None)).collect();
    s.confirm_items(slug, &items, "dev").unwrap();
}

fn rule(alias: &str) -> DecisionMeta {
    DecisionMeta {
        kind: Some("rule".into()),
        alias: Some(alias.into()),
        layer: Some("database".into()),
        mechanism: Some("unique index".into()),
        ..Default::default()
    }
}

#[test]
fn an_area_counts_its_items_and_how_many_are_confirmed() {
    let mut s = store();
    let a = area(&mut s, "data");
    let k1 = key(&mut s, &a, "K-1");
    let k2 = key(&mut s, &a, "K-2");
    let r = decision(&mut s, &a, &[&k1], rule("INV-01"), vec![]).unwrap();
    decision(&mut s, &a, &[&k2], Default::default(), vec![]).unwrap();
    confirm(&mut s, &a, &[&k1, &r]);
    let v = s.project_view("trams").unwrap();
    let items = &v.areas[0].items;
    assert_eq!(items.total, 4);
    assert_eq!(items.confirmed, 2);
    assert_eq!(items.requirements, 2);
    assert_eq!(items.rules, 1);
    assert_eq!(items.decisions, 1);
    assert_eq!(items.patterns, 0);
}

#[test]
fn links_in_counts_refs_from_other_areas_to_the_design_here() {
    let mut s = store();
    let data = area(&mut s, "data");
    let review = area(&mut s, "review");
    let kd = key(&mut s, &data, "K-1");
    let kr = key(&mut s, &review, "K-2");
    decision(&mut s, &data, &[&kd], rule("INV-01"), vec![]).unwrap();
    // Inside data: a ref to its own rule does not count.
    decision(
        &mut s,
        &data,
        &[&kd],
        Default::default(),
        vec![NewRef {
            to: "INV-01".into(),
            role: "depends".into(),
        }],
    )
    .unwrap();
    // From review: the ref to INV-01 counts for data; the link to the key K-1 does not.
    decision(
        &mut s,
        &review,
        &[&kr, "K-1:uses it"],
        Default::default(),
        vec![NewRef {
            to: "INV-01".into(),
            role: "depends".into(),
        }],
    )
    .unwrap();
    let v = s.project_view("trams").unwrap();
    let by = |a: &str| v.areas.iter().find(|x| x.area == a).unwrap().links_in;
    assert_eq!(by("data"), 1);
    assert_eq!(by("review"), 0);
}

#[test]
fn a_key_reads_verbatim_while_its_text_is_the_specs() {
    let mut s = store();
    let a = area(&mut s, "data");
    s.add_requirement(
        &a,
        NewRequirement {
            kind: RequirementKind::Functional,
            origin: Origin::Ticket,
            source_quote: None,
            text: "A  version   is locked.".into(),
            spec: Some(NewSpec {
                key: "K-1".into(),
                spec_kind: "fr".into(),
                spec_text: Some("A version is locked.".into()),
                held: false,
            }),
        },
    )
    .unwrap();
    key(&mut s, &a, "K-2");
    ruling(&mut s, "RUL-1", &["K-2"]);
    s.amend_requirement_as(
        &a,
        "K-2",
        "something else",
        "r",
        AmendCause::Ruling("RUL-1".into()),
    )
    .unwrap();
    let v = s.project_view("trams").unwrap();
    let k = |key: &str| {
        v.requirements
            .iter()
            .find(|r| r.key == key)
            .unwrap()
            .verbatim
    };
    assert!(k("K-1"), "whitespace aside, the same words");
    assert!(!k("K-2"), "varied by a ruling");
}

#[test]
fn the_preview_renders_every_file_and_writes_nothing() {
    let mut s = store();
    let a = area(&mut s, "data");
    let k1 = key(&mut s, &a, "K-1");
    let r = decision(&mut s, &a, &[&k1], rule("INV-01"), vec![]).unwrap();
    confirm(&mut s, &a, &[&k1]);
    let files = s.preview_project("trams").unwrap();
    let f = |p: &str| {
        files
            .iter()
            .find(|x| x.path == p)
            .unwrap_or_else(|| panic!("no {p}"))
    };
    assert!(f("README.md").markdown.contains("UNCONFIRMED"));
    assert_eq!(
        (f("README.md").items_confirmed, f("README.md").items_total),
        (1, 2)
    );
    assert_eq!(
        (
            f("01-scope-and-baseline.md").items_confirmed,
            f("01-scope-and-baseline.md").items_total
        ),
        (1, 1)
    );
    assert!(f("01-scope-and-baseline.md").ready);
    assert_eq!(f("02-rules.md").items_total, 1);
    assert!(!f("02-rules.md").ready);
    assert_eq!(
        (f("04-rulings.md").items_total, f("04-rulings.md").ready),
        (0, true)
    );
    assert_eq!(f("areas/data.md").items_total, 2);
    confirm(&mut s, &a, &[&r]);
    assert!(s.preview_project("trams").unwrap().iter().all(|x| x.ready));
    // Nothing on disk: the preview has no repo to write to, and the store is unchanged.
    assert!(s.project_view("trams").unwrap().keys.confirmed == 1);
}

fn question(s: &mut Store, r: &str, state: &str, keys: &[&str]) {
    s.add_question(
        "trams",
        Question {
            reference: r.into(),
            question: "Which?".into(),
            owner: "Ada".into(),
            state: state.into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: keys.iter().map(|k| k.to_string()).collect(),
        },
    )
    .unwrap();
}

#[test]
fn an_answer_is_recorded_on_the_question_and_as_a_ruling() {
    let mut s = store();
    let a = area(&mut s, "data");
    key(&mut s, &a, "K-1");
    question(&mut s, "DATA-Q1", "draft", &["K-1"]);
    let (q, r) = s
        .answer_question("trams", "DATA-Q1", "  Lock it.  ", "Ada", None)
        .unwrap();
    assert_eq!(q.state, "answered");
    assert_eq!(q.answer.as_deref(), Some("Lock it."));
    assert_eq!(q.answered_by.as_deref(), Some("Ada"));
    assert_eq!(q.answered_on.as_ref().map(String::len), Some(10));
    assert_eq!(q.ruling.as_deref(), Some("DATA-Q1"));
    assert_eq!(r.keys, vec!["K-1".to_string()]);
    assert!(s
        .rulings("trams")
        .unwrap()
        .iter()
        .any(|x| x.reference == "DATA-Q1" && x.quote == "Lock it."));
    // Once answered it takes no second answer, and nothing is half-written.
    assert!(s
        .answer_question("trams", "DATA-Q1", "again", "Ada", None)
        .is_err());
    assert!(s
        .answer_question("trams", "DATA-Q1", "   ", "Ada", None)
        .is_err());
    assert!(s
        .answer_question("trams", "NOPE", "x", "Ada", None)
        .is_err());
}

#[test]
fn an_answer_whose_ruling_exists_already_changes_nothing() {
    let mut s = store();
    area(&mut s, "data");
    question(&mut s, "RUL-7", "raised", &[]);
    ruling(&mut s, "RUL-7", &[]);
    assert!(s
        .answer_question("trams", "RUL-7", "Yes", "Ada", None)
        .is_err());
    assert_eq!(
        s.question("trams", "RUL-7").unwrap().state,
        "raised",
        "rolled back"
    );
}

#[test]
fn a_raised_question_takes_the_next_number_in_its_area() {
    let mut s = store();
    let v = area(&mut s, "versions");
    key(&mut s, &v, "K-9");
    question(&mut s, "VERSIONS-Q2", "draft", &[]);
    let q = s
        .raise_question(
            "trams",
            "versions",
            "Who can unlock?",
            "Nora",
            vec!["K-9".into()],
        )
        .unwrap();
    assert_eq!(q.reference, "VERSIONS-Q3");
    assert_eq!(q.state, "draft");
    assert_eq!(q.owner, "Nora");
    assert_eq!(q.keys, vec!["K-9".to_string()]);
    assert!(s
        .raise_question("trams", "versions", "  ", "Nora", vec![])
        .is_err());
}

#[test]
fn a_raised_question_needs_an_area_and_keys_of_the_project() {
    let mut s = store();
    let v = area(&mut s, "versions");
    key(&mut s, &v, "K-1");
    for bad in ["", "  ", "verisons"] {
        let e = s
            .raise_question("trams", bad, "Who?", "Nora", vec![])
            .unwrap_err();
        assert!(e.to_string().contains("no area"), "{bad:?}: {e}");
    }
    let e = s
        .raise_question("trams", "versions", "Who?", "Nora", vec!["K-91".into()])
        .unwrap_err();
    assert!(e.to_string().contains("no key K-91"), "{e}");
    assert!(s.questions("trams").unwrap().is_empty());
    // Blank keys from the form are dropped, not refused.
    let q = s
        .raise_question(
            "trams",
            " versions ",
            "Who?",
            "Nora",
            vec![" K-1 ".into(), "".into()],
        )
        .unwrap();
    assert_eq!(
        (q.reference.as_str(), q.keys.clone()),
        ("VERSIONS-Q1", vec!["K-1".to_string()])
    );
}

fn ask(s: &mut Store, slug: &str) -> String {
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
        title: "Roof".into(),
        question: "Which roof?".into(),
        context: String::new(),
        options: vec![option("A", "Glass"), option("B", "Steel")],
        requirements: vec!["R-1".into()],
    };
    s.add_point(slug, point).unwrap()
}

/// `data` with a question and a rule still open, `sync` with a rule. Closes `data`.
fn closed_with_two_open(hold: Option<&str>) -> (Store, String) {
    let mut s = store();
    let a = area_held(&mut s, "data", hold);
    let b = area(&mut s, "sync");
    let k1 = key(&mut s, &a, "K-1");
    let k2 = key(&mut s, &b, "K-2");
    decision(&mut s, &a, &[&k1], rule("INV-01"), vec![]).unwrap();
    decision(&mut s, &b, &[&k2], rule("INV-02"), vec![]).unwrap();
    confirm(&mut s, &a, &[&k1]);
    confirm(&mut s, &b, &[&k2]);
    ask(&mut s, &a);
    s.close_session(&a, Outcome::Shipped, "", "dev").unwrap();
    (s, a)
}

fn inbox(s: &Store) -> Vec<String> {
    let v = s.project_view("trams").unwrap();
    let mut all: Vec<_> = v
        .inbox
        .iter()
        .map(|i| format!("{}/{}", i.area, i.reference))
        .collect();
    all.sort();
    all
}

fn readme(s: &Store) -> String {
    s.preview_project("trams").unwrap().remove(0).markdown
}

#[test]
fn a_closed_area_asks_nothing_and_says_what_was_left_open() {
    let (s, _) = closed_with_two_open(None);
    // Only what can be answered.
    assert_eq!(inbox(&s), ["sync/D-1"]);
    let v = s.project_view("trams").unwrap();
    let counts: Vec<_> = v
        .areas
        .iter()
        .map(|a| (a.area.as_str(), a.needs_you, a.open_points, a.left_open))
        .collect();
    assert_eq!(counts, [("data", 0, 0, Some(2)), ("sync", 1, 0, None)]);
    let p = s.list_projects().unwrap().remove(0);
    assert_eq!((p.needs_you, p.left_open), (1, 2));
    let r = readme(&s);
    assert!(r.contains("| 2 left open at close |"), "{r}");
    assert!(r.contains("| 1 need you |"), "{r}");
}

#[test]
fn a_reopened_area_asks_again() {
    let (mut s, a) = closed_with_two_open(None);
    s.reopen_session(&a, "dev").unwrap();
    assert_eq!(inbox(&s), ["data/D-1", "data/Q-1", "sync/D-1"]);
    let v = s.project_view("trams").unwrap();
    assert_eq!((v.areas[0].needs_you, v.areas[0].left_open), (2, None));
    let p = s.list_projects().unwrap().remove(0);
    assert_eq!((p.needs_you, p.left_open), (3, 0));
    assert!(readme(&s).contains("| 2 need you |"));
}

#[test]
fn a_closed_area_with_nothing_left_says_so_with_a_zero() {
    let mut s = store();
    let a = area(&mut s, "data");
    let k1 = key(&mut s, &a, "K-1");
    confirm(&mut s, &a, &[&k1]);
    s.close_session(&a, Outcome::Shipped, "", "dev").unwrap();
    assert_eq!(s.project_view("trams").unwrap().areas[0].left_open, Some(0));
    assert!(!readme(&s).contains("left open"));
}

#[test]
fn a_held_area_says_what_was_left_open_too() {
    let (s, _) = closed_with_two_open(Some("Waits on the depot"));
    let r = readme(&s);
    assert!(
        r.contains("| held: Waits on the depot; 2 left open at close |"),
        "{r}"
    );
}

fn choose(s: &mut Store, slug: &str, q: &str, option: &str) {
    let hash = s
        .desk(slug)
        .unwrap()
        .points
        .iter()
        .find(|p| p.reference == q)
        .unwrap()
        .content_hash
        .clone();
    s.developer_says(
        slug,
        DeveloperMessage::Choice {
            point: q.into(),
            option: option.into(),
            hash,
            note: String::new(),
        },
    )
    .unwrap();
}

fn file(s: &Store, path: &str) -> PreviewFile {
    let all = s.preview_project("trams").unwrap();
    all.into_iter().find(|f| f.path == path).unwrap()
}

#[test]
fn an_open_question_keeps_the_files_about_its_area_from_being_ready() {
    let mut s = store();
    let a = area(&mut s, "data");
    area(&mut s, "sync");
    let k1 = key(&mut s, &a, "K-1");
    confirm(&mut s, &a, &[&k1]);
    assert!(file(&s, "areas/data.md").ready);
    let q = ask(&mut s, &a);
    for path in ["README.md", "areas/data.md"] {
        let f = file(&s, path);
        assert_eq!((f.items_confirmed, f.items_total), (1, 1), "{path}");
        assert_eq!(
            (f.ready, f.open_questions, f.left_open),
            (false, 1, 0),
            "{path}"
        );
    }
    // Another area, and a file of single items, do not wait for it.
    assert!(file(&s, "areas/sync.md").ready);
    assert!(file(&s, "01-scope-and-baseline.md").ready);
    // Answered, it is not written up yet. Then the decision has to be confirmed.
    let counts = |s: &Store| {
        let v = s.project_view("trams").unwrap();
        (v.areas[0].open_points, v.areas[0].answered_points)
    };
    assert_eq!(counts(&s), (1, 0), "for the developer");
    choose(&mut s, &a, &q, "A");
    assert_eq!(counts(&s), (0, 1), "for the agent");
    assert!(!file(&s, "areas/data.md").ready);
    let d = decision(&mut s, &a, &[&k1], rule("INV-01"), vec![]).unwrap();
    s.resolve_point(&a, &q, &d).unwrap();
    assert_eq!(counts(&s), (0, 0), "written up");
    let f = file(&s, "areas/data.md");
    assert_eq!((f.ready, f.open_questions), (false, 0));
    confirm(&mut s, &a, &[&d]);
    assert!(file(&s, "areas/data.md").ready);
    assert!(file(&s, "README.md").ready);
}

#[test]
fn what_a_closed_area_left_open_keeps_its_files_from_being_ready() {
    let mut s = store();
    let a = area(&mut s, "data");
    let k1 = key(&mut s, &a, "K-1");
    confirm(&mut s, &a, &[&k1]);
    let q = ask(&mut s, &a);
    let close = |s: &mut Store| s.close_session(&a, Outcome::Shipped, "", "dev").unwrap();
    close(&mut s);
    for path in ["README.md", "areas/data.md"] {
        let f = file(&s, path);
        assert_eq!(
            (f.ready, f.open_questions, f.left_open),
            (false, 0, 1),
            "{path}"
        );
    }
    // The number is the area's own.
    let v = s.project_view("trams").unwrap();
    assert_eq!(v.areas[0].left_open, Some(1));
    // Answered and never written up: nothing is left for the developer, and still it is not settled.
    s.reopen_session(&a, "dev").unwrap();
    choose(&mut s, &a, &q, "A");
    close(&mut s);
    let f = file(&s, "areas/data.md");
    assert_eq!((f.ready, f.open_questions, f.left_open), (false, 1, 0));
}

#[test]
fn a_question_of_the_project_counts_in_each_area_whose_keys_it_holds_and_once_in_readme() {
    let mut s = store();
    let (a, b) = (area(&mut s, "data"), area(&mut s, "sync"));
    let (k1, k2) = (key(&mut s, &a, "K-1"), key(&mut s, &b, "K-2"));
    confirm(&mut s, &a, &[&k1]);
    confirm(&mut s, &b, &[&k2]);
    let open = |s: &Store| {
        let of = |path| {
            let f = file(s, path);
            assert_eq!(f.ready, f.open_questions + f.left_open == 0, "{path}");
            f.open_questions
        };
        let v = s.project_view("trams").unwrap();
        let rows: Vec<_> = v.areas.iter().map(|a| a.open_questions).collect();
        let files = [of("areas/data.md"), of("areas/sync.md")];
        assert_eq!(rows, files, "the home page and the files say the same");
        (files[0], files[1], of("README.md"))
    };
    question(&mut s, "ALL-Q1", "raised", &["K-1", "K-2"]);
    assert_eq!(open(&s), (1, 1, 1), "one question in two areas");
    question(&mut s, "DATA-Q1", "draft", &["K-1"]);
    assert_eq!(open(&s), (2, 1, 2));
    question(&mut s, "RUL-7", "raised", &[]);
    assert_eq!(open(&s), (2, 1, 3), "one without keys is README's only");
    let q = ask(&mut s, &a);
    assert_eq!(open(&s), (3, 1, 4), "beside the area's own");
    // Closed, its own question is what was left open; the project's stay.
    s.close_session(&a, Outcome::Shipped, "", "dev").unwrap();
    assert_eq!(open(&s), (2, 1, 3));
    assert_eq!(file(&s, "areas/data.md").left_open, 1);
    s.reopen_session(&a, "dev").unwrap();
    choose(&mut s, &a, &q, "A");
    let d = decision(&mut s, &a, &[&k1], rule("INV-01"), vec![]).unwrap();
    s.resolve_point(&a, &q, &d).unwrap();
    confirm(&mut s, &a, &[&d]);
    // Answered or withdrawn, they hold nothing back.
    question(&mut s, "ALL-Q2", "withdrawn", &["K-1"]);
    for r in ["ALL-Q1", "DATA-Q1", "RUL-7"] {
        s.answer_question("trams", r, "Yes", "Ada", None).unwrap();
    }
    assert_eq!(open(&s), (0, 0, 0));
}
