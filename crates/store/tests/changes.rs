//! What the developer confirmed stays in force until they agree to the change (DEV-1768).

use drafting_desk_store::project::ImportFile;
use drafting_desk_store::*;

const S: &str = "tram-stops";

fn import(s: &mut Store, json: &str) -> Result<project::ImportReport> {
    s.import(S, serde_json::from_str::<ImportFile>(json).unwrap())
}

/// R-1, R-2, D-1 and S-1, and nothing confirmed.
fn proposed() -> Store {
    let mut s = Store::open_in_memory().unwrap();
    s.create_session(NewSession {
        title: "Tram stops".into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: "Shelters.".into(),
        tier: Tier::Full,
        area: None,
    })
    .unwrap();
    import(
        &mut s,
        r#"{"requirements":[
              {"kind":"functional","origin":"ticket","quote":"One.","text":"Every stop has a shelter."},
              {"kind":"functional","origin":"ticket","quote":"Two.","text":"Every stop has a map."}],
            "decisions":[{"title":"Glass","alias":"SHELTER","context":"","chosen":{"label":"glass"},
              "rejected":[{"label":"steel","reason":"dark"}],"req":["R-1"]}],
            "sheets":[{"kind":"workflow","title":"The stop","body":"first","req":["R-1"]}]}"#,
    )
    .unwrap();
    s
}

fn confirmed() -> Store {
    let mut s = proposed();
    s.confirm_all(S, "nora").unwrap();
    s
}

fn decision(title: &str, supersedes: &str) -> NewDecision {
    NewDecision {
        title: title.into(),
        context: String::new(),
        chosen: NewOption {
            label: title.into(),
            summary: String::new(),
            rejected_reason: None,
        },
        rejected: vec![],
        links: vec![to("R-1")],
        supersedes: Some(Replacing {
            item: supersedes.into(),
            reason: "Better.".into(),
        }),
        meta: DecisionMeta::default(),
        refs: vec![],
    }
}

fn sheet(supersedes: &str) -> NewSheet {
    NewSheet {
        kind: SheetKind::Workflow,
        title: "The new stop".into(),
        body: "second".into(),
        mermaid: String::new(),
        author: Author::Agent,
        links: vec![to("R-1")],
        supersedes: Some(Replacing {
            item: supersedes.into(),
            reason: "Better.".into(),
        }),
        alias: None,
        refs: vec![],
    }
}

fn to(requirement: &str) -> NewLink {
    NewLink {
        requirement: requirement.into(),
        role: Role::Satisfies,
        rationale: String::new(),
    }
}

struct Seen {
    status: Status,
    hash: String,
    waiting: Option<Waiting>,
    replaces: Option<Replaces>,
}

fn see(s: &Store, r: &str) -> Seen {
    let p = s.package(S).unwrap();
    let r_ = p.requirements.iter().filter(|x| x.reference == r);
    let s_ = p.sheets.iter().filter(|x| x.reference == r);
    let d_ = p.decisions.iter().filter(|x| x.reference == r);
    let r_ = r_.map(|x| (x.status, &x.content_hash, &x.waiting, None));
    let s_ = s_.map(|x| (x.status, &x.content_hash, &x.waiting, x.replaces.clone()));
    let d_ = d_.map(|x| (x.status, &x.content_hash, &x.waiting, x.replaces.clone()));
    let (status, hash, waiting, replaces) = r_.chain(s_).chain(d_).next().expect(r);
    Seen {
        status,
        hash: hash.clone(),
        waiting: waiting.clone(),
        replaces,
    }
}

/// The developer's answer to the change on `old`, with the items as they are now.
fn answer(s: &Store, old: &str, agreed: bool, note: &str) -> ChangeAnswer {
    let w = see(s, old).waiting.expect("a change waits");
    let mut about = vec![old.to_string()];
    about.extend(w.by);
    ChangeAnswer {
        id: w.id,
        agreed,
        seen: about
            .into_iter()
            .map(|r| (r.clone(), see(s, &r).hash))
            .collect(),
        note: note.into(),
    }
}

fn all_confirmed(s: &Store) -> Vec<String> {
    let p = s.package(S).unwrap();
    let ok = |s: Status| s == Status::Confirmed;
    let r = p
        .requirements
        .iter()
        .filter(|x| ok(x.status))
        .map(|x| &x.reference);
    let s = p
        .sheets
        .iter()
        .filter(|x| ok(x.status))
        .map(|x| &x.reference);
    let d = p
        .decisions
        .iter()
        .filter(|x| ok(x.status))
        .map(|x| &x.reference);
    r.chain(s).chain(d).cloned().collect()
}

/// Every way an agent can replace or withdraw, on items that are confirmed.
#[test]
fn nothing_an_agent_does_takes_a_confirmed_item_out_of_force() {
    type Act = (&'static str, &'static str, fn(&mut Store));
    let acts: [Act; 9] = [
        ("withdraw R-1", "R-1", |s| {
            assert!(!s.withdraw(S, "R-1", "old").unwrap())
        }),
        ("withdraw S-1", "S-1", |s| {
            assert!(!s.withdraw(S, "S-1", "old").unwrap())
        }),
        ("withdraw D-1", "D-1", |s| {
            assert!(!s.withdraw(S, "D-1", "old").unwrap())
        }),
        ("decision add", "D-1", |s| {
            s.add_decision(S, decision("steel", "D-1")).unwrap();
        }),
        ("sheet add", "S-1", |s| {
            s.add_sheet(S, sheet("S-1")).unwrap();
        }),
        ("import a decision", "D-1", |s| {
            let r = import(
                s,
                r#"{"decisions":[{"title":"N","context":"","chosen":{"label":"x"},"rejected":[],"req":["R-1"],"supersedes":"D-1","reason":"Better."}]}"#,
            );
            assert_eq!(r.unwrap().waits, ["D-2 waits to replace D-1"]);
        }),
        ("import a rule", "D-1", |s| {
            let r = import(
                s,
                r#"{"rules":[{"statement":"N","layer":"guard","mechanism":"m","req":["R-1"],"supersedes":"D-1","reason":"Better."}]}"#,
            );
            assert_eq!(r.unwrap().waits, ["D-2 waits to replace D-1"]);
        }),
        ("import a sheet", "S-1", |s| {
            let r = import(
                s,
                r#"{"sheets":[{"kind":"workflow","title":"N","body":"b","req":["R-1"],"supersedes":"S-1","reason":"Better."}]}"#,
            );
            assert_eq!(r.unwrap().waits, ["S-2 waits to replace S-1"]);
        }),
        ("a correction of the proposal", "D-1", |s| {
            s.add_decision(S, decision("steel", "D-1")).unwrap();
            s.add_decision(S, decision("wood", "D-2")).unwrap();
        }),
    ];
    for (name, item, act) in acts {
        let mut s = confirmed();
        let before = all_confirmed(&s);
        assert_eq!(before, ["R-1", "R-2", "S-1", "D-1"]);
        act(&mut s);
        assert_eq!(all_confirmed(&s), before, "{name}");
        assert!(see(&s, item).waiting.is_some(), "{name}");
    }
}

#[test]
fn what_was_never_confirmed_is_replaced_and_withdrawn_at_once() {
    let mut s = proposed();
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    s.add_sheet(S, sheet("S-1")).unwrap();
    assert!(s.withdraw(S, "R-2", "not needed").unwrap());
    for r in ["D-1", "S-1"] {
        assert_eq!(see(&s, r).status, Status::Superseded, "{r}");
        assert_eq!(see(&s, r).waiting, None);
    }
    assert_eq!(see(&s, "R-2").status, Status::Withdrawn);
    assert_eq!(see(&s, "D-2").replaces, None);
}

/// Not confirmed as it stands is no way around it.
#[test]
fn one_that_needs_confirming_again_waits_as_well() {
    let mut s = confirmed();
    s.amend_requirement(S, "R-1", "Every stop has a roof.", "shorter")
        .unwrap();
    s.answer_change(S, &answer(&s, "R-1", true, ""), "nora")
        .unwrap();
    for r in ["S-1", "D-1"] {
        assert_eq!(see(&s, r).status, Status::NeedsReconfirm);
        assert!(!s.withdraw(S, r, "old").unwrap(), "{r}");
        assert_eq!(see(&s, r).status, Status::NeedsReconfirm, "{r}");
    }
}

#[test]
fn a_yes_puts_the_new_one_in_force_and_takes_the_old_one_out() {
    let mut s = confirmed();
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    s.add_sheet(S, sheet("S-1")).unwrap();
    for (old, new) in [("D-1", "D-2"), ("S-1", "S-2")] {
        let before = see(&s, new);
        assert_eq!(before.replaces.unwrap().reference, old);
        assert_eq!(see(&s, old).waiting.unwrap().by.as_deref(), Some(new));
        let a = answer(&s, old, true, "");
        s.answer_change(S, &a, "nora").unwrap();
        let after = see(&s, new);
        assert_eq!(after.status, Status::Confirmed, "{new}");
        // The same content: what they confirmed is what counts from now on.
        assert_eq!(after.hash, before.hash, "{new}");
        assert_eq!(after.replaces, None);
        assert_eq!(see(&s, old).status, Status::Superseded, "{old}");
        // Pressed again, it does nothing.
        let e = s.answer_change(S, &a, "nora").unwrap_err();
        assert!(matches!(e, StoreError::Changed(_)), "{e}");
    }
    assert!(s.inbox(S).unwrap().is_empty());
}

#[test]
fn a_yes_to_a_withdrawal_takes_it_out_with_the_agents_reason() {
    for r in ["R-2", "S-1", "D-1"] {
        let mut s = confirmed();
        s.withdraw(S, r, "no longer\nneeded").unwrap();
        assert_eq!(see(&s, r).waiting.unwrap().reason, "no longer needed");
        s.answer_change(S, &answer(&s, r, true, ""), "nora")
            .unwrap();
        assert_eq!(see(&s, r).status, Status::Withdrawn, "{r}");
        let p = serde_json::to_string(&s.package(S).unwrap()).unwrap();
        assert!(
            p.contains(r#""withdrawn_reason":"no longer needed""#),
            "{r}"
        );
    }
}

#[test]
fn a_no_keeps_what_was_confirmed_and_tells_the_agent() {
    let mut s = confirmed();
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    s.answer_change(S, &answer(&s, "D-1", false, "Too dark."), "nora")
        .unwrap();
    assert_eq!(see(&s, "D-1").status, Status::Confirmed);
    assert_eq!(see(&s, "D-1").waiting, None);
    assert_eq!(see(&s, "D-2").status, Status::Withdrawn);
    s.withdraw(S, "R-2", "old").unwrap();
    s.answer_change(S, &answer(&s, "R-2", false, ""), "nora")
        .unwrap();
    assert_eq!(see(&s, "R-2").status, Status::Confirmed);
    let told: Vec<_> = s
        .inbox(S)
        .unwrap()
        .into_iter()
        .map(|m| (m.reference.unwrap(), m.body))
        .collect();
    assert_eq!(
        told,
        [
            (
                "D-1".to_string(),
                "Keep D-1. D-2 is withdrawn. Too dark.".to_string()
            ),
            (
                "R-2".to_string(),
                "Keep R-2. It is not withdrawn.".to_string()
            ),
        ]
    );
    // It can be asked again, for another reason.
    assert!(!s.withdraw(S, "R-2", "the map moved to the app").unwrap());
}

/// For a no as well: either item may have changed.
#[test]
fn a_press_on_something_that_changed_since_does_nothing() {
    for agreed in [true, false] {
        for changed in ["S-1", "S-2"] {
            let mut s = confirmed();
            s.add_sheet(S, sheet("S-1")).unwrap();
            let mut a = answer(&s, "S-1", agreed, "");
            match changed {
                "S-2" => {
                    s.revise_sheet(S, changed, Some("other".into()), None, "Redrawn.")
                        .unwrap();
                }
                // The one in force cannot be edited meanwhile, but what they saw can be older.
                _ => a.seen[0].1 = "older".into(),
            }
            let e = s.answer_change(S, &a, "nora").unwrap_err();
            assert!(
                matches!(&e, StoreError::Changed(r) if r == changed),
                "{changed}: {e}"
            );
            assert!(see(&s, "S-1").waiting.is_some());
            assert_eq!(see(&s, "S-2").status, Status::Proposed);
        }
        // Without having been shown one of them, too.
        let mut s = confirmed();
        s.add_decision(S, decision("steel", "D-1")).unwrap();
        let mut a = answer(&s, "D-1", agreed, "");
        a.seen.truncate(1);
        assert!(s.answer_change(S, &a, "nora").is_err());
        assert_eq!(see(&s, "D-2").status, Status::Proposed);
    }
}

/// The step fails as a whole: a requirement the new item answers is not confirmed yet.
#[test]
fn a_yes_that_cannot_confirm_the_new_one_leaves_the_old_one_in_force() {
    let mut s = confirmed();
    import(
        &mut s,
        r#"{"requirements":[{"kind":"functional","origin":"agent","text":"Three."}]}"#,
    )
    .unwrap();
    let mut d = decision("steel", "D-1");
    d.links = vec![to("R-3")];
    s.add_decision(S, d).unwrap();
    let e = s
        .answer_change(S, &answer(&s, "D-1", true, ""), "nora")
        .unwrap_err();
    assert!(matches!(e, StoreError::RequirementsUnconfirmed(_)), "{e}");
    assert_eq!(see(&s, "D-1").status, Status::Confirmed);
    assert!(see(&s, "D-1").waiting.is_some());
}

#[test]
fn the_ordinary_confirm_does_not_replace_anything() {
    let mut s = confirmed();
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    let e = s.confirm(S, "D-2", "nora").unwrap_err().to_string();
    assert!(
        e.contains("D-2 would replace D-1, which you confirmed"),
        "{e}"
    );
    s.confirm_all(S, "nora").unwrap();
    assert_eq!(see(&s, "D-2").status, Status::Proposed);
    assert_eq!(see(&s, "D-1").status, Status::Confirmed);
}

#[test]
fn a_corrected_proposal_takes_over_what_the_first_one_asked() {
    let mut s = confirmed();
    let with_alias = |title: &str, old: &str| {
        let mut d = decision(title, old);
        d.meta.alias = Some("SHELTER".into());
        d
    };
    s.add_decision(S, with_alias("steel", "D-1")).unwrap();
    s.add_decision(S, with_alias("wood", "D-2")).unwrap();
    assert_eq!(see(&s, "D-2").status, Status::Superseded);
    assert_eq!(see(&s, "D-1").waiting.unwrap().by.as_deref(), Some("D-3"));
    s.answer_change(S, &answer(&s, "D-1", true, ""), "nora")
        .unwrap();
    assert_eq!(see(&s, "D-3").status, Status::Confirmed);
    assert_eq!(see(&s, "D-1").status, Status::Superseded);
}

#[test]
fn a_withdrawn_proposal_asks_for_nothing() {
    let mut s = confirmed();
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    assert!(s.withdraw(S, "D-2", "a mistake").unwrap());
    assert_eq!(see(&s, "D-1").waiting, None);
    assert_eq!(see(&s, "D-1").status, Status::Confirmed);
}

/// A yes must never decide more than was shown.
#[test]
fn a_second_change_to_the_same_item_is_refused_and_names_the_first() {
    let mut s = confirmed();
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    for e in [
        s.withdraw(S, "D-1", "old").unwrap_err(),
        s.add_decision(S, decision("wood", "D-1")).unwrap_err(),
    ] {
        assert!(
            e.to_string()
                .starts_with("D-2 already waits to replace D-1."),
            "{e}"
        );
    }
    s.withdraw(S, "R-2", "old").unwrap();
    let e = s.withdraw(S, "R-2", "older").unwrap_err().to_string();
    assert!(
        e.contains("has not yet answered whether to withdraw R-2"),
        "{e}"
    );
}

/// While a change waits, both have the alias. A ref to it means the one in force.
#[test]
fn an_alias_means_the_item_in_force() {
    let mut s = confirmed();
    let mut d = decision("steel", "D-1");
    d.meta.alias = Some("SHELTER".into());
    s.add_decision(S, d).unwrap();
    let points_at = |s: &mut Store, new: &str| {
        let r = import(s, r#"{"decisions":[{"title":"Bench","context":"","chosen":{"label":"x"},"rejected":[],"req":["R-1"],"depends":["SHELTER"]}]}"#).unwrap();
        assert_eq!(r.decisions, [new]);
        let p = s.package(S).unwrap();
        p.decisions
            .iter()
            .find(|d| d.reference == new)
            .unwrap()
            .refs[0]
            .to
            .clone()
    };
    assert_eq!(points_at(&mut s, "D-3"), "tram-stops/D-1");
    s.answer_change(S, &answer(&s, "D-1", true, ""), "nora")
        .unwrap();
    assert_eq!(points_at(&mut s, "D-4"), "tram-stops/D-2");
    // Nobody else gets the alias.
    let mut other = decision("wood", "D-3");
    other.meta.alias = Some("SHELTER".into());
    assert!(s.add_decision(S, other).is_err());
}

#[test]
fn closing_lists_what_still_waits() {
    let mut s = confirmed();
    s.add_sheet(
        S,
        NewSheet {
            supersedes: None,
            links: vec![to("R-2")],
            ..sheet("")
        },
    )
    .unwrap();
    s.confirm_all(S, "nora").unwrap();
    s.withdraw(S, "D-1", "old").unwrap();
    let e = s
        .close_session_as_read(S, Outcome::Shipped, "", "nora", Some(&[]))
        .unwrap_err();
    assert!(matches!(e, StoreError::Changed(_)), "{e}");
    let read = [("D-1".to_string(), see(&s, "D-1").hash)];
    s.close_session_as_read(S, Outcome::Shipped, "", "nora", Some(&read))
        .unwrap();
}

#[test]
fn the_package_says_what_is_in_force_and_what_waits() {
    let mut s = confirmed();
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    s.add_sheet(S, sheet("S-1")).unwrap();
    s.withdraw(S, "R-2", "moved to the app").unwrap();
    let repo = tempfile::tempdir().unwrap();
    let dir = export::export(&s.package(S).unwrap(), repo.path())
        .unwrap()
        .dir;
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    for f in ["README.md", "pr-section.md"] {
        for line in [
            "D-2 would replace D-1",
            "S-2 would replace S-1",
            "R-2 would be withdrawn: moved to the app",
        ] {
            assert!(read(f).contains(line), "{f}: {line}");
        }
    }
    assert!(read("decisions/D-1.md").contains("In force. D-2 would replace it"));
    assert!(read("sheets/S-1.md").contains("In force. S-2 would replace it"));
    let d2 = read("decisions/D-2.md");
    assert!(d2.contains(
        "Would replace D-1, which the developer confirmed. D-1 stays in force until they agree."
    ));
    assert!(!d2.contains("Supersedes"), "{d2}");
    assert!(read("requirements.md").contains("In force. The agent asks to withdraw it"));
}

#[test]
fn what_an_edit_overwrites_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.db");
    let mut s = Store::open(&path).unwrap();
    s.create_session(NewSession {
        title: "Tram stops".into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: "x".into(),
        tier: Tier::Full,
        area: None,
    })
    .unwrap();
    import(&mut s, r#"{"requirements":[{"kind":"functional","origin":"agent","text":"One."}],"sheets":[{"kind":"workflow","title":"S","body":"first","req":["R-1"]}]}"#).unwrap();
    s.revise_sheet(S, "S-1", Some("second".into()), None, "Redrawn.")
        .unwrap();
    s.set_intent(S, "R-1", "read so").unwrap();
    s.set_intent(S, "R-1", "read otherwise").unwrap();
    let c = rusqlite::Connection::open(&path).unwrap();
    let mut q = c
        .prepare("SELECT target_kind || ' r' || revision || ' ' || said FROM earlier ORDER BY id")
        .unwrap();
    let kept: Vec<String> = q
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        kept,
        [
            r#"sheet r1 {"body":"first","mermaid":""}"#,
            r#"requirement r1 {"intent":""}"#,
            r#"requirement r1 {"intent":"read so"}"#
        ]
    );
    for sql in ["DELETE FROM earlier", "UPDATE earlier SET said = 'x'"] {
        assert!(c.execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn what_waits_is_counted_once_wherever_it_is_counted() {
    let mut s = confirmed();
    let count = |s: &Store| {
        let d = s.desk(S).unwrap();
        assert_eq!(d.counts.needs_you, d.counts.to_confirm);
        assert_eq!(s.list_sessions().unwrap()[0].needs_you, d.counts.needs_you);
        d.counts.needs_you
    };
    assert_eq!(count(&s), 0);
    // A replacement counts as the new item, and not the old one as well.
    s.add_decision(S, decision("steel", "D-1")).unwrap();
    assert_eq!(count(&s), 1);
    s.withdraw(S, "R-2", "not needed").unwrap();
    assert_eq!(count(&s), 2);
    // An edit counts as the item it is on, and two edits of it as one.
    s.amend_requirement(S, "R-1", "Other words", "why").unwrap();
    s.set_intent(S, "R-1", "read so").unwrap();
    assert_eq!(count(&s), 3);
    // Agreed to: the sheet and the decision linked to it need them again, and D-1 has its question
    // on D-2, which counts already.
    s.answer_change(S, &answer(&s, "R-1", true, ""), "nora")
        .unwrap();
    assert_eq!(count(&s), 4);
}

// ------------------------------------------------------------------------------- edits (DEV-1770)

/// Each command that edits an item, on the item it edits here.
type Act = (&'static str, &'static str, fn(&mut Store));
fn edits() -> [Act; 8] {
    [
        ("req amend", "R-1", |s| {
            let rev = s.amend_requirement(S, "R-1", "Every stop has a roof.", "shorter");
            assert_eq!(rev.unwrap(), 1);
        }),
        ("an amendment in an import", "R-1", |s| {
            let r = import(
                s,
                r#"{"amendments":[{"req":"R-1","text":"Every stop has a roof.","reason":"shorter"}]}"#,
            )
            .unwrap();
            assert_eq!(r.waits, ["the edit of R-1 waits for the developer"]);
            assert!(r.amendments.is_empty());
        }),
        ("req intent", "R-1", |s| {
            s.set_intent(S, "R-1", "read so").unwrap()
        }),
        ("sheet revise", "S-1", |s| {
            let rev = s.revise_sheet(S, "S-1", Some("other".into()), None, "Redrawn.");
            assert_eq!(rev.unwrap(), 1);
        }),
        ("link a sheet", "S-1", |s| {
            s.add_link(S, "S-1", to("R-2")).unwrap()
        }),
        ("link a decision", "D-1", |s| {
            s.add_link(S, "D-1", to("R-2")).unwrap()
        }),
        ("a ref of a sheet", "S-1", |s| {
            s.add_ref(S, "S-1", "D-1", "depends").unwrap()
        }),
        ("a ref of a decision", "D-1", |s| {
            s.add_ref(S, "D-1", "S-1", "depends").unwrap()
        }),
    ]
}

/// The items of the session as JSON, without the questions that wait.
fn items(s: &Store) -> serde_json::Value {
    let p = serde_json::to_value(s.package(S).unwrap()).unwrap();
    let mut out = serde_json::json!({ "coverage": p["coverage"] });
    for list in ["requirements", "sheets", "decisions"] {
        let mut all = p[list].clone();
        for x in all.as_array_mut().unwrap() {
            x.as_object_mut().unwrap().remove("waiting");
        }
        out[list] = all;
    }
    out
}

#[test]
fn no_edit_by_an_agent_changes_a_confirmed_item() {
    for (name, item, act) in edits() {
        let mut s = confirmed();
        let before = items(&s);
        act(&mut s);
        assert_eq!(items(&s), before, "{name}");
        assert!(s.edit_waits(S, item).unwrap(), "{name}");
        let w = see(&s, item).waiting.unwrap();
        assert!(w.edit.is_some() && w.by.is_none(), "{name}");
    }
}

#[test]
fn a_no_to_an_edit_leaves_the_item_as_it_was_and_tells_the_agent() {
    for (name, item, act) in edits() {
        let mut s = confirmed();
        let before = items(&s);
        act(&mut s);
        s.answer_change(S, &answer(&s, item, false, "Not yet."), "nora")
            .unwrap();
        assert_eq!(items(&s), before, "{name}");
        assert_eq!(see(&s, item).waiting, None, "{name}");
        let told = s.inbox(S).unwrap();
        assert_eq!(told.len(), 1, "{name}");
        assert_eq!(told[0].reference.as_deref(), Some(item));
        let says = format!("Keep {item} as it is. Your edit is not used. Not yet.");
        assert_eq!(told[0].body, says, "{name}");
    }
}

/// The result is what the same command makes of an item that nobody confirmed.
#[test]
fn a_yes_makes_the_edit_and_confirms_it_in_one_step() {
    for (name, item, act) in edits() {
        let mut s = confirmed();
        act(&mut s);
        let a = answer(&s, item, true, "");
        s.answer_change(S, &a, "nora").unwrap();
        let now = see(&s, item);
        assert_eq!(now.status, Status::Confirmed, "{name}");
        assert_eq!(now.waiting, None, "{name}");
        assert!(s.inbox(S).unwrap().is_empty(), "{name}");

        let mut plain = proposed();
        match name {
            "req amend" => {
                plain
                    .amend_requirement(S, "R-1", "Every stop has a roof.", "shorter")
                    .unwrap();
            }
            "an amendment in an import" => {
                let json = r#"{"amendments":[{"req":"R-1","text":"Every stop has a roof.","reason":"shorter"}]}"#;
                assert_eq!(import(&mut plain, json).unwrap().amendments, ["R-1@2"]);
            }
            "sheet revise" => {
                plain
                    .revise_sheet(S, "S-1", Some("other".into()), None, "Redrawn.")
                    .unwrap();
            }
            _ => act(&mut plain),
        }
        assert_eq!(now.hash, see(&plain, item).hash, "{name}");

        let e = s.answer_change(S, &a, "nora").unwrap_err();
        assert!(matches!(e, StoreError::Changed(_)), "{name}: {e}");
    }
}

#[test]
fn what_is_linked_to_a_requirement_stays_confirmed_until_the_yes() {
    let mut s = confirmed();
    s.amend_requirement(S, "R-1", "Every stop has a roof.", "shorter")
        .unwrap();
    assert_eq!(all_confirmed(&s), ["R-1", "R-2", "S-1", "D-1"]);
    s.answer_change(S, &answer(&s, "R-1", true, ""), "nora")
        .unwrap();
    assert_eq!(all_confirmed(&s), ["R-1", "R-2"]);
    assert_eq!(see(&s, "D-1").status, Status::NeedsReconfirm);
}

#[test]
fn an_edit_of_what_is_not_confirmed_is_made_at_once() {
    let mut s = proposed();
    assert_eq!(
        s.amend_requirement(S, "R-1", "A roof.", "short").unwrap(),
        2
    );
    assert_eq!(
        s.revise_sheet(S, "S-1", Some("b".into()), None, "Redrawn.")
            .unwrap(),
        2
    );
    s.add_link(S, "D-1", to("R-2")).unwrap();
    assert!(s.package(S).unwrap().waiting_changes().is_empty());

    // And of what needs confirming again: the developer is asked about it anyway.
    let mut s = confirmed();
    s.amend_requirement(S, "R-1", "A roof.", "short").unwrap();
    s.answer_change(S, &answer(&s, "R-1", true, ""), "nora")
        .unwrap();
    assert_eq!(
        s.revise_sheet(S, "S-1", Some("b".into()), None, "Redrawn.")
            .unwrap(),
        2
    );
    assert!(!s.edit_waits(S, "S-1").unwrap());
}

/// Two edits before the answer are one question, and a press on the first one does nothing.
#[test]
fn a_further_edit_joins_the_one_that_waits_and_is_asked_anew() {
    for agreed in [true, false] {
        let mut s = confirmed();
        s.amend_requirement(S, "R-1", "A roof.", "short").unwrap();
        let first = answer(&s, "R-1", agreed, "");
        s.amend_requirement(S, "R-1", "A roof and a wall.", "wind")
            .unwrap();
        s.set_intent(S, "R-1", "read so").unwrap();
        let e = s.answer_change(S, &first, "nora").unwrap_err();
        assert!(matches!(e, StoreError::Changed(_)), "{e}");
        assert_eq!(see(&s, "R-1").status, Status::Confirmed);

        let edit = see(&s, "R-1").waiting.unwrap().edit.unwrap();
        assert_eq!(edit.text.as_deref(), Some("A roof and a wall."));
        assert_eq!(edit.intent.as_deref(), Some("read so"));
        let why: Vec<_> = edit.why.iter().map(|w| w.reason.as_str()).collect();
        assert_eq!(why, ["short", "wind"]);

        s.answer_change(S, &answer(&s, "R-1", agreed, ""), "nora")
            .unwrap();
        let p = s.package(S).unwrap();
        let r = &p.requirements[0];
        assert_eq!(r.status, Status::Confirmed);
        match agreed {
            // Both amendments are in the record, each with its reason.
            true => {
                assert_eq!((r.text.as_str(), r.revision), ("A roof and a wall.", 3));
                let why: Vec<_> = r.amendments.iter().map(|a| a.reason.as_str()).collect();
                assert_eq!(why, ["short", "wind"]);
            }
            false => {
                assert_eq!(r.text, "Every stop has a shelter.");
                assert!(r.amendments.is_empty());
            }
        }
    }
}

#[test]
fn an_edit_back_to_what_is_in_force_asks_nothing_any_more() {
    let mut s = confirmed();
    let before = items(&s);
    // In an import both are in one file, and it doesn't say that it amended.
    let r = import(
        &mut s,
        r#"{"amendments":[{"req":"R-1","text":"A roof.","reason":"short"},
            {"req":"R-1","text":"Every stop has a shelter.","reason":"as it was"}]}"#,
    )
    .unwrap();
    assert_eq!(r.dropped, ["R-1"]);
    assert!(r.amendments.is_empty() && r.waits.is_empty());
    assert!(s.package(S).unwrap().waiting_changes().is_empty());
    s.amend_requirement(S, "R-1", "A roof.", "short").unwrap();
    s.amend_requirement(S, "R-1", "Every stop has a shelter.", "as it was")
        .unwrap();
    s.revise_sheet(S, "S-1", Some("other".into()), None, "Redrawn.")
        .unwrap();
    s.revise_sheet(S, "S-1", Some("first".into()), None, "Redrawn.")
        .unwrap();
    assert!(s.package(S).unwrap().waiting_changes().is_empty());
    assert_eq!(items(&s), before);
    // One that changes nothing in the first place is refused, and so is the same edit twice.
    assert!(s
        .revise_sheet(S, "S-1", Some("first".into()), None, "Redrawn.")
        .is_err());
    s.amend_requirement(S, "R-1", "A roof.", "short").unwrap();
    assert!(s.amend_requirement(S, "R-1", "A roof.", "again").is_err());
    s.answer_change(S, &answer(&s, "R-1", true, ""), "nora")
        .unwrap();
}

#[test]
fn one_question_at_a_time_also_with_edits() {
    // A withdrawal or a replacement waits: no edit of the item in force.
    for (item, edit) in [
        (
            "R-1",
            (|s| s.set_intent(S, "R-1", "read so")) as fn(&mut Store) -> Result<()>,
        ),
        ("D-1", |s| s.add_link(S, "D-1", to("R-2"))),
        ("S-1", |s| s.add_ref(S, "S-1", "D-1", "depends")),
    ] {
        let mut s = confirmed();
        s.withdraw(S, item, "old").unwrap();
        let before = see(&s, item).waiting;
        let e = edit(&mut s).unwrap_err().to_string();
        assert!(e.contains("whether to withdraw"), "{e}");
        assert_eq!(see(&s, item).waiting, before);
    }
    let mut s = confirmed();
    s.add_sheet(S, sheet("S-1")).unwrap();
    let e = s.revise_sheet(S, "S-1", Some("other".into()), None, "Redrawn.");
    assert!(e.unwrap_err().to_string().contains("S-2 already waits"));
    // The proposal itself is edited as before.
    s.revise_sheet(S, "S-2", Some("other".into()), None, "Redrawn.")
        .unwrap();

    // An edit waits: nothing else is asked about the item.
    let mut s = confirmed();
    s.revise_sheet(S, "S-1", Some("other".into()), None, "Redrawn.")
        .unwrap();
    for e in [
        s.withdraw(S, "S-1", "old").map(|_| ()),
        s.add_sheet(S, sheet("S-1")).map(|_| ()),
    ] {
        let e = e.unwrap_err().to_string();
        assert!(e.contains("not yet answered your edit of S-1"), "{e}");
    }
    assert!(s.edit_waits(S, "S-1").unwrap());
}

/// The same refusals as at once, before anything is asked.
#[test]
fn an_edit_that_could_not_be_made_is_not_asked() {
    let mut s = confirmed();
    let tries: [(&str, Result<()>); 6] = [
        (
            "no reason",
            s.amend_requirement(S, "R-1", "x", " ").map(|_| ()),
        ),
        ("linked already", s.add_link(S, "D-1", to("R-1"))),
        ("no such requirement", s.add_link(S, "D-1", to("R-9"))),
        ("no such role", s.add_ref(S, "D-1", "S-1", "likes")),
        ("itself", s.add_ref(S, "D-1", "D-1", "depends")),
        (
            "nothing",
            s.revise_sheet(S, "S-1", None, None, "Redrawn.").map(|_| ()),
        ),
    ];
    for (name, r) in tries {
        assert!(r.is_err(), "{name}");
    }
    s.add_link(S, "D-1", to("R-2")).unwrap();
    assert!(s.add_link(S, "D-1", to("R-2")).is_err());
    s.add_ref(S, "D-1", "S-1", "depends").unwrap();
    assert!(s.add_ref(S, "D-1", "S-1", "depends").is_err());
    assert_eq!(s.package(S).unwrap().waiting_changes().len(), 1);
}

/// A yes that cannot be carried out changes nothing, and the question stays.
#[test]
fn a_yes_to_a_link_needs_a_requirement_that_is_confirmed_and_still_there() {
    for gone in [false, true] {
        let mut s = confirmed();
        import(
            &mut s,
            r#"{"requirements":[{"kind":"functional","origin":"agent","text":"A lamp."}]}"#,
        )
        .unwrap();
        s.add_link(S, "D-1", to("R-3")).unwrap();
        if gone {
            s.withdraw(S, "R-3", "no").unwrap();
        }
        // The page can say so before the press.
        let edit = see(&s, "D-1").waiting.unwrap().edit.unwrap();
        assert_eq!(edit.links[0].withdrawn, gone);
        let before = items(&s);
        let e = s
            .answer_change(S, &answer(&s, "D-1", true, ""), "nora")
            .unwrap_err();
        match gone {
            true => assert!(matches!(e, StoreError::RequirementWithdrawn(_)), "{e}"),
            false => assert!(matches!(e, StoreError::RequirementsUnconfirmed(_)), "{e}"),
        }
        assert_eq!(items(&s), before);
        assert!(s.edit_waits(S, "D-1").unwrap());
    }
}

#[test]
fn the_export_says_that_a_change_waits_and_shows_the_text_in_force() {
    let mut s = confirmed();
    s.amend_requirement(S, "R-1", "A roof.", "short").unwrap();
    s.revise_sheet(S, "S-1", Some("other".into()), None, "Redrawn.")
        .unwrap();
    let repo = tempfile::tempdir().unwrap();
    let dir = export::export(&s.package(S).unwrap(), repo.path())
        .unwrap()
        .dir;
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    for f in ["README.md", "pr-section.md"] {
        for line in ["> - R-1 would be changed", "> - S-1 would be changed"] {
            assert!(read(f).contains(line), "{f}: {line}");
        }
        assert!(!read(f).contains("withdraw"), "{f}");
    }
    let all = read("requirements.md");
    assert!(all.contains("Every stop has a shelter."), "{all}");
    assert!(!all.contains("A roof."), "{all}");
    assert!(all.contains("The agent wants to change it"), "{all}");
    let sheet = read("sheets/S-1.md");
    assert!(
        sheet.contains("first") && !sheet.contains("other"),
        "{sheet}"
    );
    assert!(sheet.contains("The agent wants to change it"), "{sheet}");
}

/// Several edits, each as it is shown now.
fn ticked(s: &Store, items: &[&str]) -> Vec<(i64, Vec<(String, String)>)> {
    let one = |r: &&str| {
        let a = answer(s, r, true, "");
        (a.id, a.seen)
    };
    items.iter().map(one).collect()
}

/// R-1 and R-2 confirmed, and an edit waiting on each.
fn two_edits() -> Store {
    let mut s = confirmed();
    s.amend_requirement(S, "R-1", "Every stop has a roof.", "shorter")
        .unwrap();
    s.amend_requirement(S, "R-2", "Every stop has a clock.", "maps are online")
        .unwrap();
    s
}

#[test]
fn a_yes_to_several_edits_makes_and_confirms_each_as_one_by_one() {
    let mut s = two_edits();
    let these = ticked(&s, &["R-2", "R-1"]);
    assert_eq!(s.agree_to_edits(S, &these, "nora").unwrap(), ["R-2", "R-1"]);
    let mut single = two_edits();
    for r in ["R-1", "R-2"] {
        single
            .answer_change(S, &answer(&single, r, true, ""), "nora")
            .unwrap();
    }
    for r in ["R-1", "R-2", "S-1", "D-1"] {
        assert_eq!(see(&s, r).hash, see(&single, r).hash, "{r}");
        assert_eq!(see(&s, r).status, see(&single, r).status, "{r}");
        assert_eq!(see(&s, r).waiting, None, "{r}");
    }
    assert_eq!(all_confirmed(&s), ["R-1", "R-2"]);
}

/// The first one alone would be fine, and is not recorded either.
#[test]
fn several_edits_are_agreed_to_as_shown_all_or_none() {
    let mut s = two_edits();
    let shown = ticked(&s, &["R-1", "R-2"]);
    let mut other_words = shown.clone();
    other_words[1].1[0].1 = "not what it says".into();
    let mut twice = shown.clone();
    twice.push(shown[0].clone());
    let mut no_words = shown.clone();
    no_words[1].1.clear();
    let mut unknown = shown.clone();
    unknown[1].0 = 999;
    // The words of one edit, for the question about another.
    let mut mixed = shown.clone();
    mixed[1].1 = shown[0].1.clone();
    let before = items(&s);
    for (why, these, names) in [
        ("other words", other_words, "R-2 changed"),
        ("the same one twice", twice, "R-1 changed"),
        ("not shown", no_words, "as it was shown"),
        ("no such question", unknown, "R-2 changed"),
        ("mixed up", mixed, "R-1 changed"),
        ("none", vec![], "no edit was chosen"),
    ] {
        let e = s.agree_to_edits(S, &these, "nora").unwrap_err();
        assert!(e.to_string().contains(names), "{why}: {e}");
        assert_eq!(items(&s), before, "{why}");
        assert!(see(&s, "R-1").waiting.is_some(), "{why}");
        assert!(see(&s, "R-2").waiting.is_some(), "{why}");
    }
    // The agent changes one of them after the list was shown.
    s.amend_requirement(S, "R-2", "Every stop has two clocks.", "both sides")
        .unwrap();
    let e = s.agree_to_edits(S, &shown, "nora").unwrap_err();
    assert!(matches!(&e, StoreError::Changed(r) if r == "R-2"), "{e}");
    assert_eq!(items(&s), before);
}

/// Everything else an agent can ask about something confirmed is a question of its own.
#[test]
fn only_edits_of_requirements_are_agreed_to_together() {
    let mut others: Vec<Act> = edits()
        .into_iter()
        .filter(|(_, item, _)| !item.starts_with('R'))
        .collect();
    assert_eq!(others.len(), 5);
    others.push(("a withdrawal", "R-1", |s| {
        assert!(!s.withdraw(S, "R-1", "Not needed.").unwrap());
    }));
    for (name, item, act) in others {
        let mut s = confirmed();
        s.amend_requirement(S, "R-2", "Every stop has a clock.", "online")
            .unwrap();
        act(&mut s);
        let e = s
            .agree_to_edits(S, &ticked(&s, &["R-2", item]), "nora")
            .unwrap_err();
        assert!(e.to_string().contains("answer it by itself"), "{name}: {e}");
        assert!(see(&s, "R-2").waiting.is_some(), "{name}");
        assert!(see(&s, item).waiting.is_some(), "{name}");
    }
}
