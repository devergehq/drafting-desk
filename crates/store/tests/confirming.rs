//! What waits on the developer, counted once, and why a confirmed item needs them again.

use drafting_desk_store::*;

fn session() -> (Store, String) {
    fill(Store::open_in_memory().unwrap())
}

fn fill(mut s: Store) -> (Store, String) {
    let slug = s
        .create_session(NewSession {
            title: "Kitchen orders as a list of cards".into(),
            source_kind: SourceKind::Ticket,
            source_ref: Some("DEV-4272".into()),
            source_text: String::new(),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    for text in [
        "An order taken at the till appears here within 2 s",
        "A note added here reaches the kitchen once",
        "Accept on the card lets the kitchen start cooking",
    ] {
        s.add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Criterion,
                origin: Origin::Ticket,
                source_quote: None,
                text: text.into(),
                spec: None,
            },
        )
        .unwrap();
    }
    (s, slug)
}

/// Everything confirmed, and then no longer as it stands: what they confirmed was another
/// version of it. An edit of such an item is made at once.
fn confirmed_before(s: &mut Store, slug: &str, db: &tempfile::TempDir) {
    s.confirm_all(slug, "developer").unwrap();
    rusqlite::Connection::open(db.path().join("desk.db"))
        .unwrap()
        .execute_batch(
            "DROP TRIGGER confirmations_no_update;
             UPDATE confirmations SET content_hash = 'another version';",
        )
        .unwrap();
}

fn on_disk() -> (tempfile::TempDir, Store, String) {
    let dir = tempfile::tempdir().unwrap();
    let (s, slug) = fill(Store::open(&dir.path().join("desk.db")).unwrap());
    (dir, s, slug)
}

/// The developer agrees to the edit that waits on a requirement.
fn agree(s: &mut Store, slug: &str, r: &str) {
    let p = s.package(slug).unwrap();
    let r = p.requirements.iter().find(|x| x.reference == r).unwrap();
    let a = ChangeAnswer {
        id: r.waiting.as_ref().unwrap().id,
        agreed: true,
        seen: vec![(r.reference.clone(), r.content_hash.clone())],
        note: String::new(),
    };
    s.answer_change(slug, &a, "developer").unwrap();
}

fn link(r: &str) -> NewLink {
    NewLink {
        requirement: r.into(),
        role: Role::Satisfies,
        rationale: String::new(),
    }
}

fn decision(s: &mut Store, slug: &str, title: &str, links: &[&str]) -> String {
    s.add_decision(
        slug,
        NewDecision {
            title: title.into(),
            context: String::new(),
            chosen: NewOption {
                label: "B".into(),
                summary: "The tablet sends \"accept this order\"".into(),
                rejected_reason: None,
            },
            rejected: vec![],
            links: links.iter().map(|r| link(r)).collect(),
            supersedes: None,
            meta: Default::default(),
            refs: vec![],
        },
    )
    .unwrap()
}

fn sheet(s: &mut Store, slug: &str) -> String {
    s.add_sheet(
        slug,
        NewSheet {
            kind: SheetKind::Sequence,
            title: "Accept travels as an intent".into(),
            body: "Laptop to host.".into(),
            mermaid: "sequenceDiagram\n  Laptop->>Host: allow".into(),
            author: Author::Agent,
            links: vec![link("R-3")],
            supersedes: None,
            alias: None,
            refs: vec![],
        },
    )
    .unwrap()
}

fn point(s: &mut Store, slug: &str, title: &str) -> String {
    let opt = |l: &str| PointOption {
        label: l.into(),
        title: format!("Option {l}"),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    };
    s.add_point(
        slug,
        NewPoint {
            label: String::new(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: title.into(),
            question: format!("{title}?"),
            context: String::new(),
            options: vec![opt("A"), opt("B")],
            requirements: vec!["R-3".into()],
        },
    )
    .unwrap()
}

fn choose(s: &mut Store, slug: &str, q: &str) {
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
            option: "B".into(),
            hash,
            note: String::new(),
        },
    )
    .unwrap();
}

fn decision_in(p: &Package, r: &str) -> Decision {
    p.decisions
        .iter()
        .find(|d| d.reference == r)
        .unwrap()
        .clone()
}

#[test]
fn needs_you_counts_open_points_and_everything_still_to_confirm() {
    let (mut s, slug) = session();
    point(&mut s, &slug, "Accept path");
    let d = s.desk(&slug).unwrap();
    // One open point, three proposed requirements.
    assert_eq!(d.counts.to_confirm, 3);
    assert_eq!(d.counts.needs_you, 4);
}

#[test]
fn a_point_the_developer_has_answered_no_longer_needs_them() {
    let (mut s, slug) = session();
    let q = point(&mut s, &slug, "Accept path");
    s.confirm_all(&slug, "developer").unwrap();
    assert_eq!(s.desk(&slug).unwrap().counts.needs_you, 1);
    choose(&mut s, &slug, &q);
    assert_eq!(s.desk(&slug).unwrap().counts.needs_you, 0);
}

#[test]
fn a_decision_written_from_a_choice_needs_the_developer_until_confirmed() {
    let (mut s, slug) = session();
    s.confirm_all(&slug, "developer").unwrap();
    let q = point(&mut s, &slug, "Accept path");
    choose(&mut s, &slug, &q);
    let d = decision(
        &mut s,
        &slug,
        "Accept reaches the kitchen as an intent",
        &["R-3"],
    );
    s.resolve_point(&slug, &q, &d).unwrap();
    // Every point is resolved, and the Board still says one thing needs you.
    assert_eq!(s.desk(&slug).unwrap().counts.open_points, 0);
    assert_eq!(s.desk(&slug).unwrap().counts.needs_you, 1);
    s.confirm(&slug, &d, "developer").unwrap();
    assert_eq!(s.desk(&slug).unwrap().counts.needs_you, 0);
}

#[test]
fn the_sessions_list_and_the_board_count_the_same_things_as_needing_you() {
    let (mut s, slug) = session();
    point(&mut s, &slug, "Accept path");
    decision(&mut s, &slug, "One place to answer", &["R-1"]);
    let board = s.desk(&slug).unwrap().counts.needs_you;
    let listed = s
        .list_sessions()
        .unwrap()
        .into_iter()
        .find(|x| x.session.slug == slug)
        .unwrap();
    assert_eq!(listed.needs_you, board);
    assert_eq!(listed.open_points, 1);
}

#[test]
fn a_listening_agent_with_only_items_to_confirm_is_waiting_for_you() {
    let (mut s, slug) = session();
    s.heard_listening(&slug).unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().activity.state,
        ActivityState::WaitingForYou
    );
    s.confirm_all(&slug, "developer").unwrap();
    assert_eq!(s.desk(&slug).unwrap().activity.state, ActivityState::Idle);
}

#[test]
fn a_decision_needs_reconfirming_because_a_requirement_it_answers_was_amended() {
    let (mut s, slug) = session();
    let d = decision(
        &mut s,
        &slug,
        "Accept reaches the kitchen as an intent",
        &["R-3"],
    );
    s.confirm_all(&slug, "developer").unwrap();
    s.amend_requirement(
        &slug,
        "R-3",
        "Accept on the card lets the kitchen start, once",
        "Double clicks sent two",
    )
    .unwrap();
    agree(&mut s, &slug, "R-3");
    let got = decision_in(&s.package(&slug).unwrap(), &d);
    assert_eq!(got.status, Status::NeedsReconfirm);
    assert!(got.last_confirmed_at.is_some());
    match &got.changed[..] {
        [ReconfirmCause::Amended {
            requirement,
            previous_text,
            new_text,
            reason,
            ..
        }] => {
            assert_eq!(requirement, "R-3");
            assert_eq!(
                previous_text,
                "Accept on the card lets the kitchen start cooking"
            );
            assert_eq!(new_text, "Accept on the card lets the kitchen start, once");
            assert_eq!(reason, "Double clicks sent two");
        }
        other => panic!("expected one amendment, got {other:?}"),
    }
}

#[test]
fn an_amended_requirement_says_what_it_used_to_say() {
    let (db, mut s, slug) = on_disk();
    confirmed_before(&mut s, &slug, &db);
    s.amend_requirement(
        &slug,
        "R-1",
        "A reply appears here within 2 s",
        "1 s was not met on 4G",
    )
    .unwrap();
    let p = s.package(&slug).unwrap();
    let r = p
        .requirements
        .iter()
        .find(|r| r.reference == "R-1")
        .unwrap();
    assert_eq!(r.status, Status::NeedsReconfirm);
    assert!(matches!(
        &r.changed[..],
        [ReconfirmCause::Amended { requirement, .. }] if requirement == "R-1"
    ));
}

#[test]
fn a_decision_linked_to_another_requirement_since_it_was_confirmed_names_it() {
    let (db, mut s, slug) = on_disk();
    let d = decision(&mut s, &slug, "One place to answer", &["R-1"]);
    confirmed_before(&mut s, &slug, &db);
    // A link made in the same second as its item reads as part of the item; step past it.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.add_link(&slug, &d, link("R-2")).unwrap();
    let got = decision_in(&s.package(&slug).unwrap(), &d);
    assert_eq!(got.status, Status::NeedsReconfirm);
    assert!(matches!(
        &got.changed[..],
        [ReconfirmCause::Linked { requirement, .. }] if requirement == "R-2"
    ));
}

#[test]
fn a_revised_sheet_says_the_agent_revised_it_and_when() {
    let (db, mut s, slug) = on_disk();
    let x = sheet(&mut s, &slug);
    confirmed_before(&mut s, &slug, &db);
    s.revise_sheet(
        &slug,
        &x,
        Some("Laptop to host, once.".into()),
        None,
        "Redrawn.",
    )
    .unwrap();
    let p = s.package(&slug).unwrap();
    let got = p.sheets.iter().find(|y| y.reference == x).unwrap();
    assert_eq!(got.status, Status::NeedsReconfirm);
    assert!(matches!(
        &got.changed[..],
        [ReconfirmCause::Revised {
            revision: 2,
            at: Some(_)
        }]
    ));
}

#[test]
fn a_change_made_before_the_last_confirm_is_not_a_cause() {
    let (db, mut s, slug) = on_disk();
    s.amend_requirement(&slug, "R-3", "Accept lets the kitchen start", "Shorter")
        .unwrap();
    let d = decision(
        &mut s,
        &slug,
        "Accept reaches the kitchen as an intent",
        &["R-3"],
    );
    confirmed_before(&mut s, &slug, &db);
    // The record keeps time to the second; step past it so "after the confirm" is real.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.add_link(&slug, &d, link("R-2")).unwrap();
    let got = decision_in(&s.package(&slug).unwrap(), &d);
    // Only the link came after the confirm; the earlier amendment is not listed.
    assert!(matches!(
        &got.changed[..],
        [ReconfirmCause::Linked { requirement, .. }] if requirement == "R-2"
    ));
}

#[test]
fn a_proposed_or_confirmed_item_carries_no_cause() {
    let (mut s, slug) = session();
    let d = decision(&mut s, &slug, "One place to answer", &["R-1"]);
    let p = s.package(&slug).unwrap();
    assert!(decision_in(&p, &d).changed.is_empty());
    s.confirm_all(&slug, "developer").unwrap();
    let p = s.package(&slug).unwrap();
    assert!(decision_in(&p, &d).changed.is_empty());
    assert!(p.requirements.iter().all(|r| r.changed.is_empty()));
}

fn amended(c: &[ReconfirmCause]) -> Vec<&ReconfirmCause> {
    c.iter()
        .filter(|c| matches!(c, ReconfirmCause::Amended { .. }))
        .collect()
}

#[test]
fn two_amendments_since_the_last_confirm_read_as_one_change_naming_both() {
    let (mut s, slug) = session();
    s.amend_requirement(&slug, "R-3", "Accept lets the kitchen start", "Shorter")
        .unwrap();
    let d = s
        .add_decision(
            &slug,
            NewDecision {
                title: "Accept reaches the kitchen as an intent".into(),
                context: String::new(),
                chosen: NewOption {
                    label: "B".into(),
                    summary: "An intent".into(),
                    rejected_reason: None,
                },
                rejected: vec![],
                links: vec![NewLink {
                    requirement: "R-3".into(),
                    role: Role::Satisfies,
                    rationale: "the click travels as an intent, not keys".into(),
                }],
                supersedes: None,
                meta: Default::default(),
                refs: vec![],
            },
        )
        .unwrap();
    s.confirm_all(&slug, "developer").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.amend_requirement(
        &slug,
        "R-3",
        "Accept lets the kitchen start once",
        "Double clicks",
    )
    .unwrap();
    s.amend_requirement(
        &slug,
        "R-3",
        "Accept lets the kitchen start once, on the order shown",
        "Stale prompts",
    )
    .unwrap();
    agree(&mut s, &slug, "R-3");
    let got = decision_in(&s.package(&slug).unwrap(), &d);
    let causes = amended(&got.changed);
    assert_eq!(causes.len(), 1, "{:?}", got.changed);
    let ReconfirmCause::Amended {
        previous_text,
        new_text,
        steps,
        reason,
        rationale,
        role,
        ..
    } = causes[0]
    else {
        unreachable!()
    };
    // From the text the decision was confirmed against, not the amendment before it.
    assert_eq!(previous_text, "Accept lets the kitchen start");
    assert_eq!(
        new_text,
        "Accept lets the kitchen start once, on the order shown"
    );
    assert_eq!(
        steps.iter().map(|x| x.reason.as_str()).collect::<Vec<_>>(),
        ["Double clicks", "Stale prompts"]
    );
    assert_eq!(reason, "Stale prompts");
    assert_eq!(rationale, "the click travels as an intent, not keys");
    assert_eq!(*role, Some(Role::Satisfies));
}

#[test]
fn a_dependent_with_no_link_reason_carries_an_empty_one() {
    let (mut s, slug) = session();
    let d = decision(
        &mut s,
        &slug,
        "Accept reaches the kitchen as an intent",
        &["R-3"],
    );
    s.confirm_all(&slug, "developer").unwrap();
    s.amend_requirement(
        &slug,
        "R-3",
        "Accept lets the kitchen start once",
        "Double clicks",
    )
    .unwrap();
    agree(&mut s, &slug, "R-3");
    let got = decision_in(&s.package(&slug).unwrap(), &d);
    assert!(matches!(
        amended(&got.changed)[..],
        [ReconfirmCause::Amended { rationale, role: Some(Role::Satisfies), .. }] if rationale.is_empty()
    ));
}

#[test]
fn the_requirement_itself_carries_no_link_role() {
    let (db, mut s, slug) = on_disk();
    confirmed_before(&mut s, &slug, &db);
    s.amend_requirement(&slug, "R-2", "A prompt arrives once, in order", "Ordering")
        .unwrap();
    let p = s.package(&slug).unwrap();
    let r = p
        .requirements
        .iter()
        .find(|r| r.reference == "R-2")
        .unwrap();
    assert!(matches!(
        &r.changed[..],
        [ReconfirmCause::Amended { role: None, steps, .. }] if steps.len() == 1
    ));
}
