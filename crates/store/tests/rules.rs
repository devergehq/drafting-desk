//! The rules a package's trust rests on, each as a test that fails if the rule goes.

use drafting_desk_store::*;

fn store_with_session() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let session = s
        .create_session(NewSession {
            title: "Snooze a finding until the next round".into(),
            source_kind: SourceKind::Ticket,
            source_ref: Some("DEV-1290".into()),
            source_text: "Reviewers want to set a finding aside until the next round.".into(),
            tier: Tier::Full,
            area: None,
        })
        .unwrap();
    (s, session.slug)
}

fn req(s: &mut Store, slug: &str, text: &str) -> String {
    s.add_requirement(
        slug,
        NewRequirement {
            kind: RequirementKind::Criterion,
            origin: Origin::Ticket,
            source_quote: None,
            text: text.into(),
            spec: None,
        },
    )
    .unwrap()
}

fn satisfies(r: &str) -> NewLink {
    NewLink {
        requirement: r.into(),
        role: Role::Satisfies,
        rationale: String::new(),
    }
}

fn sheet(links: Vec<NewLink>) -> NewSheet {
    NewSheet {
        kind: SheetKind::State,
        title: "Finding lifecycle".into(),
        body: "How a finding moves.".into(),
        mermaid: "stateDiagram-v2\n  [*] --> Open".into(),
        author: Author::Agent,
        links,
        supersedes: None,
        alias: None,
        refs: vec![],
    }
}

fn decision(links: Vec<NewLink>) -> NewDecision {
    NewDecision {
        title: "Where the snooze lives".into(),
        context: String::new(),
        chosen: NewOption {
            label: "Status column".into(),
            summary: "One place to read.".into(),
            rejected_reason: None,
        },
        rejected: vec![NewOption {
            label: "Snoozes table".into(),
            summary: "History for free.".into(),
            rejected_reason: Some("Every read needs a join.".into()),
        }],
        links,
        supersedes: None,
        meta: Default::default(),
        refs: vec![],
    }
}

#[test]
fn a_session_is_created_from_a_ticket_with_a_safe_slug() {
    let (s, slug) = store_with_session();
    assert_eq!(slug, "dev-1290-snooze-a-finding-until-the-next-round");
    let session = s.session(&slug).unwrap();
    assert_eq!(session.source_kind, SourceKind::Ticket);
    assert_eq!(session.source_ref.as_deref(), Some("DEV-1290"));
}

#[test]
fn a_session_is_created_from_a_bare_idea() {
    let mut s = Store::open_in_memory().unwrap();
    let a = s
        .create_session(NewSession {
            title: "Harvest outcomes from GitLab".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Lite,
            area: None,
        })
        .unwrap();
    let b = s
        .create_session(NewSession {
            title: "Harvest outcomes from GitLab".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Lite,
            area: None,
        })
        .unwrap();
    assert_eq!(a.slug, "harvest-outcomes-from-gitlab");
    assert_eq!(b.slug, "harvest-outcomes-from-gitlab-2");
}

#[test]
fn requirements_are_typed_and_numbered() {
    let (mut s, slug) = store_with_session();
    for (kind, text) in [
        (
            RequirementKind::Story,
            "As a reviewer I can set a finding aside",
        ),
        (
            RequirementKind::Criterion,
            "Snoozed findings are hidden from the posted review",
        ),
        (
            RequirementKind::Functional,
            "A snoozed finding reappears when the next round opens",
        ),
    ] {
        s.add_requirement(
            &slug,
            NewRequirement {
                kind,
                origin: Origin::Ticket,
                source_quote: None,
                text: text.into(),
                spec: None,
            },
        )
        .unwrap();
    }
    let p = s.package(&slug).unwrap();
    let kinds: Vec<_> = p
        .requirements
        .iter()
        .map(|r| (r.reference.as_str(), r.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("R-1", RequirementKind::Story),
            ("R-2", RequirementKind::Criterion),
            ("R-3", RequirementKind::Functional)
        ]
    );
    assert!(p.requirements.iter().all(|r| r.status == Status::Proposed));
}

#[test]
fn the_store_refuses_a_sheet_that_links_to_no_requirement() {
    let (mut s, slug) = store_with_session();
    req(&mut s, &slug, "Snoozed findings are hidden");
    let err = s.add_sheet(&slug, sheet(vec![])).unwrap_err();
    assert!(
        matches!(err, StoreError::NoRequirementLink("sheet")),
        "{err}"
    );
    assert!(
        s.package(&slug).unwrap().sheets.is_empty(),
        "nothing was written"
    );
}

#[test]
fn the_store_refuses_a_decision_that_links_to_no_requirement() {
    let (mut s, slug) = store_with_session();
    req(&mut s, &slug, "Snoozed findings are hidden");
    let err = s.add_decision(&slug, decision(vec![])).unwrap_err();
    assert!(
        matches!(err, StoreError::NoRequirementLink("decision")),
        "{err}"
    );
    assert!(
        s.package(&slug).unwrap().decisions.is_empty(),
        "nothing was written"
    );
}

#[test]
fn the_store_refuses_links_to_requirements_that_do_not_exist() {
    let (mut s, slug) = store_with_session();
    req(&mut s, &slug, "Snoozed findings are hidden");
    let err = s
        .add_sheet(&slug, sheet(vec![satisfies("R-9")]))
        .unwrap_err();
    assert!(
        matches!(err, StoreError::UnknownRequirement(ref r) if r == "R-9"),
        "{err}"
    );
}

#[test]
fn the_store_refuses_links_to_withdrawn_requirements() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "Snoozed findings are hidden");
    s.withdraw(&slug, &r, "Out of scope for this ticket")
        .unwrap();
    let err = s
        .add_decision(&slug, decision(vec![satisfies(&r)]))
        .unwrap_err();
    assert!(matches!(err, StoreError::RequirementWithdrawn(_)), "{err}");
}

#[test]
fn a_decision_keeps_its_chosen_and_rejected_options() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "A snoozed finding reappears next round");
    let d = s
        .add_decision(&slug, decision(vec![satisfies(&r)]))
        .unwrap();
    let p = s.package(&slug).unwrap();
    let d = p.decisions.iter().find(|x| x.reference == d).unwrap();
    assert_eq!(d.chosen.label, "Status column");
    assert_eq!(d.rejected.len(), 1);
    assert_eq!(
        d.rejected[0].rejected_reason.as_deref(),
        Some("Every read needs a join.")
    );
}

#[test]
fn a_rejected_option_needs_the_reason_it_lost() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "A snoozed finding reappears next round");
    let mut d = decision(vec![satisfies(&r)]);
    d.rejected[0].rejected_reason = None;
    assert!(matches!(
        s.add_decision(&slug, d).unwrap_err(),
        StoreError::Invalid(_)
    ));
}

#[test]
fn an_amendment_keeps_the_original_text_and_the_reason() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "The author or reviewer can snooze");
    s.amend_requirement(
        &slug,
        &r,
        "Only the reviewer can snooze",
        "Author snoozing hides their own findings",
    )
    .unwrap();
    let p = s.package(&slug).unwrap();
    let r = &p.requirements[0];
    assert_eq!(r.text, "Only the reviewer can snooze");
    assert_eq!(r.revision, 2);
    assert_eq!(
        r.original_text.as_deref(),
        Some("The author or reviewer can snooze")
    );
    assert_eq!(
        r.amendments[0].reason,
        "Author snoozing hides their own findings"
    );
}

#[test]
fn confirming_records_the_content_and_status_is_derived_from_it() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "Snoozed findings are hidden");
    let sh = s.add_sheet(&slug, sheet(vec![satisfies(&r)])).unwrap();

    // An answer cannot be agreed before its question.
    let err = s.confirm(&slug, &sh, "developer").unwrap_err();
    assert!(
        matches!(err, StoreError::RequirementsUnconfirmed(ref v) if v == &vec![r.clone()]),
        "{err}"
    );

    s.confirm(&slug, &r, "developer").unwrap();
    s.confirm(&slug, &sh, "developer").unwrap();
    let p = s.package(&slug).unwrap();
    assert_eq!(p.sheets[0].status, Status::Confirmed);
    assert!(p.sheets[0].confirmed_at.is_some());

    // Redrawn, it stays confirmed as it was until the developer agrees.
    s.revise_sheet(
        &slug,
        &sh,
        None,
        Some("stateDiagram-v2\n  [*] --> Snoozed".into()),
        "Snoozed comes first.",
    )
    .unwrap();
    let now = s.package(&slug).unwrap().sheets.remove(0);
    assert_eq!(now.status, Status::Confirmed);
    assert_eq!(now.content_hash, p.sheets[0].content_hash);
    assert!(s.edit_waits(&slug, &sh).unwrap());
}

#[test]
fn agreeing_to_an_amendment_turns_confirmed_items_linked_to_it_to_needs_reconfirm() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "The author or reviewer can snooze");
    let other = req(&mut s, &slug, "Snoozed findings are hidden");
    let d = s
        .add_decision(&slug, decision(vec![satisfies(&r)]))
        .unwrap();
    let unrelated = s.add_sheet(&slug, sheet(vec![satisfies(&other)])).unwrap();
    s.confirm_all(&slug, "developer").unwrap();
    let p = s.package(&slug).unwrap();
    assert!(!p.coverage.unconfirmed());

    s.amend_requirement(
        &slug,
        &r,
        "Only the reviewer can snooze",
        "Author snoozing hides their own findings",
    )
    .unwrap();
    // Nothing changes until the developer agrees.
    let p = s.package(&slug).unwrap();
    assert!(!p.coverage.unconfirmed());
    let asked = p.requirements.iter().find(|x| x.reference == r).unwrap();
    let a = ChangeAnswer {
        id: asked.waiting.as_ref().unwrap().id,
        agreed: true,
        seen: vec![(r.clone(), asked.content_hash.clone())],
        note: String::new(),
    };
    s.answer_change(&slug, &a, "developer").unwrap();
    let p = s.package(&slug).unwrap();
    let status = |reference: &str| {
        p.requirements
            .iter()
            .map(|x| (&x.reference, x.status))
            .chain(p.decisions.iter().map(|x| (&x.reference, x.status)))
            .chain(p.sheets.iter().map(|x| (&x.reference, x.status)))
            .find(|(x, _)| *x == reference)
            .unwrap()
            .1
    };
    assert_eq!(
        status(&r),
        Status::Confirmed,
        "the developer agreed to the requirement as it now reads"
    );
    assert_eq!(
        status(&d),
        Status::NeedsReconfirm,
        "the decision answers a changed requirement"
    );
    assert_eq!(
        status(&unrelated),
        Status::Confirmed,
        "nothing it answers changed"
    );
    assert_eq!(p.coverage.needs_reconfirm, 1);
}

#[test]
fn superseding_a_decision_takes_the_old_one_out_of_coverage() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "A snoozed finding reappears next round");
    let d1 = s
        .add_decision(&slug, decision(vec![satisfies(&r)]))
        .unwrap();
    let mut second = decision(vec![satisfies(&r)]);
    second.supersedes = Some(Replacing {
        item: d1.clone(),
        reason: "Better.".into(),
    });
    second.chosen.label = "Snoozes table".into();
    second.rejected[0].label = "Status column".into();
    let d2 = s.add_decision(&slug, second).unwrap();
    let p = s.package(&slug).unwrap();
    assert_eq!(p.decisions[0].status, Status::Superseded);
    assert_eq!(p.decisions[0].superseded_by.as_deref(), Some(d2.as_str()));
    assert_eq!(p.decisions[1].supersedes.as_deref(), Some(d1.as_str()));
    assert!(p.coverage.gaps.is_empty());
    // A superseded decision cannot be superseded again or confirmed.
    assert!(matches!(
        s.confirm(&slug, &d1, "developer").unwrap_err(),
        StoreError::NotLive(_, "superseded")
    ));
}

#[test]
fn coverage_counts_only_satisfies_links_from_live_items() {
    let (mut s, slug) = store_with_session();
    let r1 = req(&mut s, &slug, "Snoozed findings are hidden");
    let r2 = req(&mut s, &slug, "Snooze is recorded in history");
    s.add_sheet(
        &slug,
        sheet(vec![
            satisfies(&r1),
            NewLink {
                requirement: r2.clone(),
                role: Role::Illustrates,
                rationale: "context".into(),
            },
        ]),
    )
    .unwrap();
    let c = s.coverage(&slug).unwrap();
    assert_eq!((c.total, c.covered), (2, 1));
    assert_eq!(c.gaps, vec![r2]);
}

#[test]
fn history_tables_cannot_be_rewritten_even_with_raw_sql() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.db");
    {
        let mut s = Store::open(&path).unwrap();
        let slug = s
            .create_session(NewSession {
                title: "t".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Lite,
                area: None,
            })
            .unwrap()
            .slug;
        let r = req(&mut s, &slug, "a");
        s.amend_requirement(&slug, &r, "b", "because").unwrap();
        s.add_sheet(&slug, sheet(vec![satisfies(&r)])).unwrap();
        s.confirm(&slug, &r, "developer").unwrap();
        // This one waits.
        s.amend_requirement(&slug, &r, "c", "because").unwrap();
    }
    let raw = rusqlite_open(&path);
    raw.execute(
        "INSERT INTO earlier (target_kind, target_id, revision, said, kept_at) VALUES ('requirement', 1, 1, '{}', 'now')",
        [],
    )
    .unwrap();
    for sql in [
        "UPDATE edits SET says = '{}'",
        "DELETE FROM edits",
        "UPDATE earlier SET said = '{}'",
        "DELETE FROM earlier",
        "UPDATE amendments SET reason = 'x'",
        "DELETE FROM amendments",
        "UPDATE confirmations SET content_hash = 'x'",
        "DELETE FROM confirmations",
        "DELETE FROM links",
        "UPDATE links SET role = 'illustrates'",
        "DELETE FROM requirements",
        "DELETE FROM sheets",
    ] {
        let err = raw.execute(sql, []).expect_err(sql);
        assert!(
            err.to_string().contains("append-only")
                || err.to_string().contains("instead of deleting"),
            "{sql}: {err}"
        );
    }
}

fn rusqlite_open(path: &std::path::Path) -> rusqlite::Connection {
    rusqlite::Connection::open(path).unwrap()
}

#[test]
fn a_status_column_does_not_exist_to_be_set() {
    // The forgery the red team named first: `UPDATE ... SET status = 'confirmed'`.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.db");
    Store::open(&path).unwrap();
    let raw = rusqlite_open(&path);
    for table in ["requirements", "sheets", "decisions"] {
        let err = raw
            .execute(&format!("UPDATE {table} SET status = 'confirmed'"), [])
            .unwrap_err();
        assert!(err.to_string().contains("no such column"), "{table}: {err}");
    }
}

#[test]
fn a_forged_confirmation_with_the_wrong_hash_does_not_confirm() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.db");
    let slug;
    {
        let (mut s, sl) = (Store::open(&path).unwrap(), String::new());
        let _ = sl;
        slug = s
            .create_session(NewSession {
                title: "t".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Lite,
                area: None,
            })
            .unwrap()
            .slug;
        req(&mut s, &slug, "a");
    }
    let raw = rusqlite_open(&path);
    raw.execute(
        "INSERT INTO confirmations (target_kind, target_id, content_hash, confirmed_by, confirmed_at)
         VALUES ('requirement', 1, 'guessed', 'agent', '2026-11-03T00:00:00Z')",
        [],
    )
    .unwrap();
    let s = Store::open(&path).unwrap();
    assert_eq!(
        s.package(&slug).unwrap().requirements[0].status,
        Status::NeedsReconfirm
    );
}

#[test]
fn confirming_a_batch_is_all_or_nothing() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "Snoozed findings are hidden");
    let p = s.package(&slug).unwrap();
    let good = p.requirements[0].content_hash.clone();
    // The second item does not exist: nothing in the batch may be written.
    let err = s
        .confirm_items(
            &slug,
            &[(r.clone(), Some(good)), ("S-9".into(), None)],
            "developer",
        )
        .unwrap_err();
    assert!(matches!(err, StoreError::NotFound(_)), "{err}");
    assert_eq!(
        s.package(&slug).unwrap().requirements[0].status,
        Status::Proposed
    );
}

#[test]
fn a_stale_hash_is_refused_and_nothing_is_confirmed() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "The author or reviewer can snooze");
    let shown = s.package(&slug).unwrap().requirements[0]
        .content_hash
        .clone();
    s.amend_requirement(&slug, &r, "Only the reviewer can snooze", "changed")
        .unwrap();
    let err = s
        .confirm_items(&slug, &[(r.clone(), Some(shown))], "developer")
        .unwrap_err();
    assert!(
        matches!(err, StoreError::Changed(ref x) if x == &r),
        "{err}"
    );
    assert_eq!(
        s.package(&slug).unwrap().requirements[0].status,
        Status::Proposed
    );
}

#[test]
fn a_batch_confirms_questions_before_answers() {
    let (mut s, slug) = store_with_session();
    let r = req(&mut s, &slug, "Snoozed findings are hidden");
    let sh = s.add_sheet(&slug, sheet(vec![satisfies(&r)])).unwrap();
    // Sheet listed first; the store still confirms the requirement first.
    let done = s
        .confirm_items(&slug, &[(sh.clone(), None), (r.clone(), None)], "developer")
        .unwrap();
    assert_eq!(done, vec![r, sh]);
}
