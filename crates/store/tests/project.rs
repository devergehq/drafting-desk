//! Project mode (schema v8): areas, spec keys, rulings, questions, cross-area links, refs,
//! import, the project view, the check and the export.

use drafting_desk_store::project::{split_req, ImportFile, Question, QuestionUpdate, Ruling};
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

#[test]
fn a_session_joins_a_project_as_one_area() {
    let mut s = store();
    let a = area(&mut s, "data");
    let sess = s.session(&a).unwrap();
    assert_eq!(sess.project.as_deref(), Some("trams"));
    assert_eq!(sess.area.as_deref(), Some("data"));
    // The same area twice is refused.
    let again = s.create_session(NewSession {
        title: "Dup".into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: String::new(),
        tier: Tier::Full,
        area: Some(NewArea {
            project: "trams".into(),
            area: "data".into(),
            hold_reason: None,
        }),
    });
    assert!(again.is_err());
}

#[test]
fn a_spec_key_has_one_home_in_the_project() {
    let mut s = store();
    let a = area(&mut s, "data");
    let b = area(&mut s, "review");
    key(&mut s, &a, "TRM:FR-T07");
    let dup = s.add_requirement(
        &b,
        NewRequirement {
            kind: RequirementKind::Functional,
            origin: Origin::Ticket,
            source_quote: None,
            text: "x".into(),
            spec: Some(NewSpec {
                key: "TRM:FR-T07".into(),
                spec_kind: "fr".into(),
                spec_text: None,
                held: false,
            }),
        },
    );
    let e = dup.unwrap_err().to_string();
    assert!(e.contains("already lives in area `data`"), "{e}");
}

#[test]
fn a_developer_edit_cannot_vary_a_spec_key() {
    let mut s = store();
    let a = area(&mut s, "data");
    let r = key(&mut s, &a, "TRM:FR-1");
    assert!(s.amend_requirement(&a, &r, "new", "because").is_err());
    // A ruling that is not recorded is refused.
    assert!(s
        .amend_requirement_as(
            &a,
            "TRM:FR-1",
            "new",
            "r",
            AmendCause::Ruling("RUL-1".into())
        )
        .is_err());
    ruling(&mut s, "RUL-1", &["TRM:FR-1"]);
    s.amend_requirement_as(
        &a,
        "TRM:FR-1",
        "new",
        "r",
        AmendCause::Ruling("RUL-1".into()),
    )
    .unwrap();
    let p = s.package(&a).unwrap();
    let req = &p.requirements[0];
    assert_eq!(req.spec_status, Some(SpecStatus::Varied));
    assert_eq!(req.amendments[0].cause, "ruling");
    assert_eq!(req.amendments[0].ruling.as_deref(), Some("RUL-1"));
    assert_eq!(req.spec_text.as_deref(), Some("TRM:FR-1 text"));
    // The spec itself changing is allowed too.
    s.amend_requirement_as(&a, &r, "newer", "spec v2", AmendCause::Spec)
        .unwrap();
}

#[test]
fn spec_status_follows_held_then_varied_then_open() {
    let mut s = store();
    let a = area(&mut s, "data");
    key(&mut s, &a, "K-1");
    key(&mut s, &a, "K-2");
    s.add_question(
        "trams",
        Question {
            reference: "QRY-1".into(),
            question: "Which?".into(),
            owner: "Nora".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec!["K-2".into()],
        },
    )
    .unwrap();
    let p = s.package(&a).unwrap();
    assert_eq!(p.requirements[0].spec_status, Some(SpecStatus::AsSpec));
    assert_eq!(p.requirements[1].spec_status, Some(SpecStatus::Open));
    s.set_question(
        "trams",
        "QRY-1",
        QuestionUpdate {
            state: Some("answered".into()),
            answer: Some("this one".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let p = s.package(&a).unwrap();
    assert_eq!(p.requirements[1].spec_status, Some(SpecStatus::AsSpec));
}

#[test]
fn a_cross_area_link_is_pinned_and_does_not_cascade() {
    let mut s = store();
    let owner = area(&mut s, "data");
    let user = area(&mut s, "review");
    key(&mut s, &owner, "K-1");
    let local = key(&mut s, &user, "K-2");
    let d = decision(
        &mut s,
        &user,
        &[&local, "K-1:uses the data rule"],
        Default::default(),
        vec![],
    )
    .unwrap();
    confirm(&mut s, &user, &[&local, &d]);
    let p = s.package(&user).unwrap();
    let dec = &p.decisions[0];
    assert_eq!(dec.status, Status::Confirmed);
    let cross = dec.links.iter().find(|l| l.area.is_some()).unwrap();
    assert_eq!(cross.requirement, "K-1");
    assert_eq!(cross.area.as_deref(), Some("data"));
    assert_eq!(cross.pinned_revision, Some(1));
    assert!(!cross.newer_revision);
    assert_eq!(cross.rationale, "uses the data rule");
    // The owning area's coverage counts the satisfying decision in the other area.
    assert!(s.package(&owner).unwrap().coverage.gaps.is_empty());

    ruling(&mut s, "RUL-9", &["K-1"]);
    s.amend_requirement_as(
        &owner,
        "K-1",
        "changed",
        "r",
        AmendCause::Ruling("RUL-9".into()),
    )
    .unwrap();
    let dec = s.package(&user).unwrap().decisions.remove(0);
    assert_eq!(dec.status, Status::Confirmed, "no cascade across areas");
    assert!(dec.links.iter().any(|l| l.newer_revision));
    let check = s.project_check("trams").unwrap();
    assert_eq!(check.newer_revisions.len(), 1);
    assert_eq!(check.newer_revisions[0].pinned, 1);
    assert_eq!(check.newer_revisions[0].now, 2);
    assert!(!check.ok);
}

/// `review/D-1` links to `data`'s K-1, pinned at r1. Returns (data, review, local req, D-1).
fn cross_linked(s: &mut Store) -> (String, String, String, String) {
    let owner = area(s, "data");
    let user = area(s, "review");
    key(s, &owner, "K-1");
    let local = key(s, &user, "K-2");
    let d = decision(s, &user, &[&local, "K-1"], Default::default(), vec![]).unwrap();
    (owner, user, local, d)
}

fn amend(s: &mut Store, owner: &str, text: &str) {
    s.amend_requirement_as(owner, "K-1", text, "spec moved", AmendCause::Spec)
        .unwrap();
}

fn pin(s: &Store, slug: &str) -> (Option<i64>, bool, Status) {
    let d = s.package(slug).unwrap().decisions.remove(0);
    let l = d.links.iter().find(|l| l.area.is_some()).unwrap();
    (l.pinned_revision, l.newer_revision, d.status)
}

#[test]
fn confirming_an_item_repins_its_links_to_the_current_revision() {
    let mut s = store();
    let (owner, user, local, d) = cross_linked(&mut s);
    // Another item in the area, on the same key, which nobody confirms here.
    let sheet = s
        .add_sheet(
            &user,
            NewSheet {
                kind: SheetKind::Workflow,
                title: "Flow".into(),
                body: "b".into(),
                mermaid: String::new(),
                author: Author::Agent,
                links: vec![link("K-1")],
                supersedes: None,
                alias: None,
                refs: vec![],
            },
        )
        .unwrap();
    amend(&mut s, &owner, "second");
    amend(&mut s, &owner, "third");
    assert_eq!(pin(&s, &user), (Some(1), true, Status::Proposed));
    assert_eq!(s.project_check("trams").unwrap().newer_revisions.len(), 2);

    confirm(&mut s, &user, &[&local, &d]);
    // Re-pinned, and confirmed at the new pin rather than straight back for a reconfirm.
    assert_eq!(pin(&s, &user), (Some(3), false, Status::Confirmed));
    let left = s.project_check("trams").unwrap().newer_revisions;
    assert_eq!(left.len(), 1, "only the confirmed item's link moved");
    assert_eq!(left[0].from, format!("review/{sheet}"));

    confirm(&mut s, &user, &[&sheet]);
    assert!(s.project_check("trams").unwrap().newer_revisions.is_empty());
    assert_eq!(
        s.package(&user).unwrap().sheets[0].status,
        Status::Confirmed
    );
}

#[test]
fn confirming_again_repins_an_item_that_was_already_confirmed() {
    let mut s = store();
    let (owner, user, local, d) = cross_linked(&mut s);
    confirm(&mut s, &user, &[&local, &d]);
    amend(&mut s, &owner, "second");
    assert_eq!(pin(&s, &user), (Some(1), true, Status::Confirmed));

    let item = [(d.clone(), None)];
    assert_eq!(s.confirm_items(&user, &item, "dev").unwrap(), vec![d]);
    assert_eq!(pin(&s, &user), (Some(2), false, Status::Confirmed));
    // With nothing left to re-pin it is skipped, as before.
    assert!(s.confirm_items(&user, &item, "dev").unwrap().is_empty());
}

#[test]
fn a_key_amended_after_the_item_was_shown_refuses_the_confirm() {
    let mut s = store();
    let (owner, user, local, d) = cross_linked(&mut s);
    confirm(&mut s, &user, &[&local]);
    let shown = |s: &Store| s.package(&user).unwrap().decisions[0].content_hash.clone();

    // Shown with the pin current, then with r2, and amended again each time.
    for text in ["second", "third"] {
        let hash = shown(&s);
        amend(&mut s, &owner, text);
        let e = s
            .confirm_items(&user, &[(d.clone(), Some(hash))], "dev")
            .unwrap_err();
        assert!(matches!(e, StoreError::Changed(_)), "{e}");
        assert_eq!(pin(&s, &user), (Some(1), true, Status::Proposed));
    }
    let hash = shown(&s);
    s.confirm_items(&user, &[(d, Some(hash))], "dev").unwrap();
    assert_eq!(pin(&s, &user), (Some(3), false, Status::Confirmed));
}

/// A v8 store (0.7.1) keeps its rows and gets the narrower guard, even after a 0.7.1
/// binary has opened it again and set the version back.
#[test]
fn a_v8_store_migrates_and_a_link_may_only_move_its_pin_forward() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.db");
    let (user, d) = {
        let mut s = Store::open(&path).unwrap();
        s.create_project("trams", "Tram timetable", "", "").unwrap();
        let (owner, user, local, d) = cross_linked(&mut s);
        amend(&mut s, &owner, "second");
        confirm(&mut s, &user, &[&local]);
        (user, d)
    };
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute_batch(
        "DROP TRIGGER links_no_update;
         CREATE TRIGGER links_no_update BEFORE UPDATE ON links
         BEGIN SELECT RAISE(ABORT, 'links are append-only'); END;
         PRAGMA user_version = 8;",
    )
    .unwrap();
    let to_current = "UPDATE links SET pinned_revision = 2 WHERE pinned_revision = 1";
    assert!(raw.execute(to_current, []).is_err(), "the v8 guard");

    let mut s = Store::open(&path).unwrap();
    assert_eq!(pin(&s, &user), (Some(1), true, Status::Proposed));
    for sql in [
        "UPDATE links SET pinned_revision = 3 WHERE pinned_revision = 1",
        "UPDATE links SET pinned_revision = 0 WHERE pinned_revision = 1",
        "UPDATE links SET pinned_revision = NULL WHERE pinned_revision = 1",
        "UPDATE links SET pinned_revision = 1 WHERE pinned_revision IS NULL",
        "UPDATE links SET pinned_revision = 2, rationale = 'x' WHERE pinned_revision = 1",
        "DELETE FROM links",
    ] {
        let e = raw.execute(sql, []).expect_err(sql).to_string();
        assert!(e.contains("append-only"), "{sql}: {e}");
    }
    confirm(&mut s, &user, &[&d]);
    assert_eq!(pin(&s, &user), (Some(2), false, Status::Confirmed));
    drop(s);

    // A 0.7.1 binary sets the version back; the guard is still v9's.
    raw.execute_batch("PRAGMA user_version = 8").unwrap();
    let s = Store::open(&path).unwrap();
    assert_eq!(pin(&s, &user), (Some(2), false, Status::Confirmed));
}

#[test]
fn a_refused_confirm_repins_nothing() {
    let mut s = store();
    let (owner, user, _local, d) = cross_linked(&mut s);
    amend(&mut s, &owner, "second");
    // The area's own requirement is not confirmed yet.
    assert!(s.confirm_items(&user, &[(d, None)], "dev").is_err());
    assert_eq!(pin(&s, &user), (Some(1), true, Status::Proposed));
}

#[test]
fn open_but_settled_is_reported_and_does_not_fail_the_check() {
    let mut s = store();
    let a = area(&mut s, "data");
    let k = key(&mut s, &a, "K-1");
    decision(&mut s, &a, &[&k], Default::default(), vec![]).unwrap();
    s.add_question(
        "trams",
        Question {
            reference: "QRY-1".into(),
            question: "Which?".into(),
            owner: "Nora".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec!["K-1".into()],
        },
    )
    .unwrap();
    let check = s.project_check("trams").unwrap();
    assert_eq!(check.open_but_settled.len(), 1);
    assert!(check.ok);
    let readme = &s.preview_project("trams").unwrap()[0];
    assert_eq!(readme.path, "README.md");
    assert!(readme.markdown.contains("As a warning, 1 place(s)"));

    // Any other list still fails it.
    key(&mut s, &a, "K-2");
    let check = s.project_check("trams").unwrap();
    assert_eq!(check.gaps.len(), 1);
    assert!(!check.ok);
}

#[test]
fn an_area_requirement_without_a_key_is_reached_as_area_slash_ref() {
    let mut s = store();
    let owner = area(&mut s, "data");
    let user = area(&mut s, "review");
    let r = s
        .add_requirement(
            &owner,
            NewRequirement {
                kind: RequirementKind::Functional,
                origin: Origin::Agent,
                source_quote: None,
                text: "derived".into(),
                spec: None,
            },
        )
        .unwrap();
    let local = key(&mut s, &user, "K-2");
    decision(
        &mut s,
        &user,
        &[&local, &format!("data/{r}")],
        Default::default(),
        vec![],
    )
    .unwrap();
    let p = s.package(&user).unwrap();
    assert!(p.decisions[0]
        .links
        .iter()
        .any(|l| l.requirement == "data/R-1"));
}

#[test]
fn rules_have_aliases_and_refs_go_stale_when_superseded() {
    let mut s = store();
    let a = area(&mut s, "data");
    let b = area(&mut s, "review");
    let ka = key(&mut s, &a, "K-1");
    let kb = key(&mut s, &b, "K-2");
    let rule_meta = DecisionMeta {
        kind: Some("rule".into()),
        alias: Some("INV-01".into()),
        layer: Some("database".into()),
        mechanism: Some("unique index".into()),
        ..Default::default()
    };
    let rule = decision(&mut s, &a, &[&ka], rule_meta.clone(), vec![]).unwrap();
    // A rule needs a layer.
    assert!(decision(
        &mut s,
        &a,
        &[&ka],
        DecisionMeta {
            kind: Some("rule".into()),
            ..Default::default()
        },
        vec![]
    )
    .is_err());
    // The alias is unique across the project.
    assert!(decision(&mut s, &b, &[&kb], rule_meta.clone(), vec![]).is_err());
    let user = decision(
        &mut s,
        &b,
        &[&kb],
        Default::default(),
        vec![NewRef {
            to: "INV-01".into(),
            role: "depends".into(),
        }],
    )
    .unwrap();
    let p = s.package(&b).unwrap();
    let r = &p.decisions[0].refs[0];
    assert_eq!(r.to, format!("data/{rule}"));
    assert_eq!(r.to_alias.as_deref(), Some("INV-01"));
    assert!(r.stale.is_none());
    let view = s.project_view("trams").unwrap();
    assert_eq!(view.rules.len(), 1);
    // INV-01 is relied on once, so it ranks first in the inbox among decisions.
    let first_decision = view.inbox.iter().find(|i| i.kind == "decision").unwrap();
    assert_eq!(first_decision.label.as_deref(), Some("INV-01"));

    s.withdraw(&a, &rule, "wrong").unwrap();
    let p = s.package(&b).unwrap();
    assert_eq!(p.decisions[0].refs[0].stale.as_deref(), Some("withdrawn"));
    let check = s.project_check("trams").unwrap();
    assert_eq!(check.stale_refs.len(), 1);
    assert_eq!(check.stale_refs[0].from, format!("review/{user}"));
    // A ref is append-only: the same one twice is refused.
    assert!(s.add_ref(&b, &user, "INV-01", "depends").is_err());
}

#[test]
fn import_is_all_or_nothing() {
    let mut s = store();
    let a = area(&mut s, "data");
    let file: ImportFile = serde_json::from_value(serde_json::json!({
        "requirements": [
            {"kind": "functional", "origin": "ticket", "text": "one", "key": "K-1", "spec_kind": "fr"},
            {"kind": "functional", "origin": "ticket", "text": "two", "key": "K-2", "spec_kind": "fr", "intent": "read as the outcome, not the mechanism"}
        ],
        "rules": [
            {"alias": "INV-01", "statement": "One table per line", "layer": "database",
             "mechanism": "unique index", "req": ["K-1:enforces it"]}
        ],
        "decisions": [
            {"title": "Use it", "chosen": {"label": "A", "summary": "a"}, "req": ["K-2"], "depends": ["INV-01"], "repo": "tram-times"}
        ]
    }))
    .unwrap();
    let rep = s.import(&a, file).unwrap();
    assert_eq!(rep.requirements, vec!["K-1", "K-2"]);
    assert_eq!(rep.aliases.get("INV-01").map(String::as_str), Some("D-1"));
    let p = s.package(&a).unwrap();
    assert_eq!(p.decisions[1].refs.len(), 1);
    assert_eq!(p.decisions[1].repo.as_deref(), Some("tram-times"));
    assert_eq!(
        p.requirements[1].intent.as_deref(),
        Some("read as the outcome, not the mechanism")
    );

    // A bad item at the end rolls every earlier one back.
    let bad: ImportFile = serde_json::from_value(serde_json::json!({
        "requirements": [
            {"kind": "functional", "origin": "ticket", "text": "three", "key": "K-3", "spec_kind": "fr"}
        ],
        "decisions": [
            {"title": "Broken", "chosen": {"label": "A"}, "req": ["K-404"]}
        ]
    }))
    .unwrap();
    let e = s.import(&a, bad).unwrap_err().to_string();
    assert!(e.starts_with("decisions[0]"), "{e}");
    let p = s.package(&a).unwrap();
    assert_eq!(p.requirements.len(), 2, "K-3 rolled back");
    assert_eq!(p.decisions.len(), 2);
}

#[test]
fn project_view_counts_keys_and_check_finds_gaps_and_unowned_keys() {
    let mut s = store();
    let a = area(&mut s, "data");
    let h = area_held(&mut s, "transition", Some("waits on the night network"));
    let k1 = key(&mut s, &a, "K-1");
    key(&mut s, &a, "K-2");
    key(&mut s, &h, "K-3");
    decision(&mut s, &a, &[&k1], Default::default(), vec![]).unwrap();
    ruling(&mut s, "RUL-2", &["K-404"]);
    let v = s.project_view("trams").unwrap();
    assert_eq!(v.keys.total, 3);
    assert_eq!(v.keys.covered, 1);
    assert_eq!(v.areas.len(), 2);
    assert_eq!(
        v.areas[1].hold_reason.as_deref(),
        Some("waits on the night network")
    );
    // K-3 sits in a held area, so it is not reported as a gap.
    assert_eq!(v.check.gaps.len(), 1);
    assert_eq!(v.check.gaps[0].key, "K-2");
    assert_eq!(v.check.unowned_keys, vec!["K-404"]);
    let list = s.list_projects().unwrap();
    assert_eq!(list[0].keys.total, 3);
}

#[test]
fn export_writes_the_solution_document() {
    let mut s = store();
    let a = area(&mut s, "data");
    let k1 = key(&mut s, &a, "K-1");
    decision(
        &mut s,
        &a,
        &[&k1],
        DecisionMeta {
            kind: Some("rule".into()),
            alias: Some("INV-01".into()),
            layer: Some("guard".into()),
            mechanism: Some("policy".into()),
            ..Default::default()
        },
        vec![],
    )
    .unwrap();
    let dir = std::env::temp_dir().join(format!("dd-proj-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let r = s.export_project("trams", &dir, None).unwrap();
    let base = dir.join("docs/solution/trams");
    for f in [
        "README.md",
        "01-scope-and-baseline.md",
        "02-rules.md",
        "03-patterns.md",
        "04-rulings.md",
        "05-open-questions.md",
        "06-traceability.md",
        "07-lands-in.md",
        "areas/data.md",
        "package.json",
    ] {
        assert!(base.join(f).exists(), "{f}");
    }
    assert_eq!(r.files, 10);
    let readme = std::fs::read_to_string(base.join("README.md")).unwrap();
    assert!(readme.contains("UNCONFIRMED"));
    let rules = std::fs::read_to_string(base.join("02-rules.md")).unwrap();
    assert!(rules.contains("INV-01"));
    assert!(drafting_desk_store::export::verify(&base).unwrap().ok);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_project_export_is_looked_through_like_a_package() {
    let key_text = format!("lin_api_{}", "a1B2c3D4e5".repeat(3));
    let mut s = store();
    let a = area(&mut s, "data");
    let k1 = key(&mut s, &a, "K-1");
    let dir = tempfile::tempdir().unwrap();
    s.export_project("trams", dir.path(), None).unwrap();
    let readme = dir.path().join("docs/solution/trams/README.md");
    let before = std::fs::read_to_string(&readme).unwrap();

    decision(
        &mut s,
        &a,
        &[&k1],
        DecisionMeta {
            kind: Some("rule".into()),
            layer: Some("guard".into()),
            mechanism: Some("policy".into()),
            prevents: Some(format!("asking without {key_text}")),
            ..Default::default()
        },
        vec![],
    )
    .unwrap();
    s.add_question(
        "trams",
        Question {
            reference: "STOPS-Q1".into(),
            question: "Is it theo@trams.org?".into(),
            owner: "Nora".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec!["K-1".into()],
        },
    )
    .unwrap();
    let no = s
        .export_project("trams", dir.path(), None)
        .unwrap_err()
        .to_string();
    assert!(no.starts_with("Nothing was exported. "), "{no}");
    assert!(
        no.contains("data, D-1, prevents: looks like an access key."),
        "{no}"
    );
    assert!(
        no.contains("question STOPS-Q1, question: looks like a mail address."),
        "{no}"
    );
    assert!(!no.contains(&key_text) && !no.contains("theo"), "{no}");
    assert_eq!(std::fs::read_to_string(&readme).unwrap(), before);

    let Err(StoreError::Findings { code, .. }) = s.export_project("trams", dir.path(), None) else {
        panic!("nothing was found");
    };
    let no = s.export_project("trams", dir.path(), Some("0badc0de"));
    assert!(no.unwrap_err().to_string().contains("`0badc0de` was for"));
    let r = s.export_project("trams", dir.path(), Some(&code)).unwrap();
    assert_eq!(r.accepted.len(), 2);
    let now = std::fs::read_to_string(&readme).unwrap();
    assert!(
        now.contains(
            "Exported although the check found 1 possible key and 1 possible mail address."
        ),
        "{now}"
    );
    assert!(!now.contains("prevents"), "{now}");
}

#[test]
fn a_reason_after_a_spec_key_is_split_off() {
    assert_eq!(split_req("R-3"), ("R-3".into(), "".into()));
    assert_eq!(split_req("R-3:why"), ("R-3".into(), "why".into()));
    assert_eq!(split_req("TRM:FR-T07"), ("TRM:FR-T07".into(), "".into()));
    assert_eq!(
        split_req("TRM:FR-T07:shows who"),
        ("TRM:FR-T07".into(), "shows who".into())
    );
    assert_eq!(
        split_req("data/R-2:Because"),
        ("data/R-2:Because".into(), "".into())
    );
    assert_eq!(
        split_req("data/R-2:Because it is"),
        ("data/R-2".into(), "Because it is".into())
    );
}

#[test]
fn items_without_project_fields_hash_as_before() {
    // A v7 session (no project) keeps every status; and an item gains a new hash only
    // when a project field is set.
    let mut s = Store::open_in_memory().unwrap();
    let slug = s
        .create_session(NewSession {
            title: "Plain".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    let r = s
        .add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Functional,
                origin: Origin::Agent,
                source_quote: None,
                text: "plain".into(),
                spec: None,
            },
        )
        .unwrap();
    let d = decision(&mut s, &slug, &[&r], Default::default(), vec![]).unwrap();
    let p = s.package(&slug).unwrap();
    // Golden values computed by the v0.6.1 store for this exact content.
    assert_eq!(p.requirements[0].content_hash, GOLDEN_REQ);
    assert_eq!(p.decisions[0].content_hash, GOLDEN_DEC);
    let _ = d;
}

const GOLDEN_REQ: &str = "29e55b15bd2a6304dc162ca726e325380607dd14a11accb9f1312156b869aec3";
const GOLDEN_DEC: &str = "c42073c504972acd766a54e1267596c7dfb63fb4f88cd60a9650f5e5f5d9284a";

#[test]
fn a_key_with_spaces_stays_one_key_in_the_registers() {
    let mut s = store();
    let a = area(&mut s, "authoring");
    key(&mut s, &a, "TRM:FR-003 (Night line)");
    s.add_question(
        "trams",
        Question {
            reference: "QRY-0129".into(),
            question: "Custom book?".into(),
            owner: "Nora".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec!["TRM:FR-003 (Night line)".into()],
        },
    )
    .unwrap();
    assert_eq!(
        s.question("trams", "QRY-0129").unwrap().keys,
        vec!["TRM:FR-003 (Night line)"]
    );
    let p = s.package(&a).unwrap();
    assert_eq!(p.requirements[0].spec_status, Some(SpecStatus::Open));
    assert!(s.project_check("trams").unwrap().unowned_keys.is_empty());
}

#[test]
fn a_pack_alias_shaped_like_a_decision_number_resolves_to_the_alias() {
    let mut s = store();
    let data = area(&mut s, "data");
    let review = area(&mut s, "review");
    key(&mut s, &data, "K-1");
    let alias = |a: &str| DecisionMeta {
        alias: Some(a.into()),
        ..Default::default()
    };
    // data's D-1 carries the pack alias D-21; data has no D-21 of its own.
    let d21 = decision(&mut s, &data, &["K-1:x"], alias("D-21"), vec![]).unwrap();
    assert_eq!(d21, "D-1");
    let dep = |to: &str| {
        vec![NewRef {
            to: to.into(),
            role: "depends".into(),
        }]
    };
    // Before the fix, "D-21" looked only for this session's own D-21: not found.
    decision(
        &mut s,
        &data,
        &["K-1:y"],
        DecisionMeta::default(),
        dep("D-21"),
    )
    .unwrap();
    // data's D-3 carries alias D-2, while data's own D-2 is a different item: ambiguous.
    decision(&mut s, &data, &["K-1:z"], alias("D-2"), vec![]).unwrap();
    let err = decision(
        &mut s,
        &data,
        &["K-1:w"],
        DecisionMeta::default(),
        dep("D-2"),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("ambiguous"), "{err}");
    // The qualified form always names the session item.
    decision(
        &mut s,
        &data,
        &["K-1:v"],
        DecisionMeta::default(),
        dep("data/D-2"),
    )
    .unwrap();
    // From another area the alias resolves; that area has no D-21 of its own.
    decision(
        &mut s,
        &review,
        &["K-1:u"],
        DecisionMeta::default(),
        dep("D-21"),
    )
    .unwrap();
}

#[test]
fn a_colon_in_the_reason_is_not_read_as_part_of_the_key() {
    let mut s = store();
    let a = area(&mut s, "data");
    key(&mut s, &a, "TRM:FR-003 (Night line)");
    // A one-word reason, and a reason that itself contains ": ".
    decision(
        &mut s,
        &a,
        &["R-1:Quick-fill"],
        DecisionMeta::default(),
        vec![],
    )
    .unwrap();
    decision(
        &mut s,
        &a,
        &["TRM:FR-003 (Night line):two parts: one and two"],
        DecisionMeta::default(),
        vec![],
    )
    .unwrap();
    let p = s.package(&a).unwrap();
    let reasons: Vec<String> = p
        .decisions
        .iter()
        .flat_map(|d| d.links.iter().map(|l| l.rationale.clone()))
        .collect();
    assert!(reasons.contains(&"Quick-fill".to_string()), "{reasons:?}");
    assert!(
        reasons.iter().any(|r| r.contains("one and two")),
        "{reasons:?}"
    );
}

#[test]
fn an_import_places_a_sheet_in_its_section() {
    let mut s = store();
    let a = area(&mut s, "data");
    key(&mut s, &a, "K-1");
    let f: ImportFile = serde_json::from_str(
        r#"{"sheets":[{"kind":"workflow","title":"W","body":"b","section":"workflows","alias":"W01","req":["K-1:shows it"]}]}"#,
    )
    .unwrap();
    let rep = s.import(&a, f).unwrap();
    assert_eq!(rep.sheets, vec!["S-1".to_string()]);
}

#[test]
fn a_ref_refreshed_to_the_successor_is_not_stale() {
    let mut s = store();
    let a = area(&mut s, "data");
    let b = area(&mut s, "review");
    key(&mut s, &a, "K-1");
    let meta = DecisionMeta {
        alias: Some("I-15".into()),
        ..Default::default()
    };
    let old = decision(&mut s, &a, &["K-1:x"], meta.clone(), vec![]).unwrap();
    let user = decision(
        &mut s,
        &b,
        &["K-1:y"],
        DecisionMeta::default(),
        vec![NewRef {
            to: "I-15".into(),
            role: "depends".into(),
        }],
    )
    .unwrap();
    // Supersede the rule: the alias moves to the new item and the old ref goes stale.
    s.add_decision(
        &a,
        NewDecision {
            title: "Decide again".into(),
            context: String::new(),
            chosen: NewOption {
                label: "B".into(),
                summary: "b".into(),
                rejected_reason: None,
            },
            rejected: vec![],
            links: vec![link("K-1:x")],
            supersedes: Some(Replacing {
                item: old,
                reason: "Better.".into(),
            }),
            meta,
            refs: vec![],
        },
    )
    .unwrap();
    assert_eq!(s.project_check("trams").unwrap().stale_refs.len(), 1);
    // A fresh ref to the successor clears it, without superseding the dependent.
    s.add_ref(&b, &user, "I-15", "depends").unwrap();
    assert!(s.project_check("trams").unwrap().stale_refs.is_empty());
}
