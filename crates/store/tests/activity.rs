//! The top bar's strip: what the agent is doing, what is queued, and whether anything
//! is listening.

use drafting_desk_store::util::now_secs;
use drafting_desk_store::*;

fn store_with_session() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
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
    // Confirmed, so the only things waiting on the developer are the ones a test adds.
    s.confirm_all(&slug, "developer").unwrap();
    (s, slug)
}

fn opt(label: &str, title: &str) -> PointOption {
    PointOption {
        label: label.into(),
        title: title.into(),
        summary: String::new(),
        cost: String::new(),
        undo: String::new(),
    }
}

fn allow_point(s: &mut Store, slug: &str) -> String {
    s.add_point(
        slug,
        NewPoint {
            label: "2".into(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: "Accept / Decline path".into(),
            question: "How Accept / Decline reaches the kitchen".into(),
            context: String::new(),
            options: vec![
                opt("A", "The tablet sends a plain button press"),
                opt("B", "The tablet sends \"accept this order\""),
            ],
            requirements: vec!["R-3".into()],
        },
    )
    .unwrap()
}

fn link(r: &str) -> NewLink {
    NewLink {
        requirement: r.into(),
        role: Role::Satisfies,
        rationale: String::new(),
    }
}

fn say(s: &mut Store, slug: &str, section: &str, body: &str) -> i64 {
    s.developer_says(
        slug,
        DeveloperMessage::Say {
            section: section.into(),
            reference: None,
            body: body.into(),
        },
    )
    .unwrap()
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

fn decide_b(s: &mut Store, slug: &str) -> String {
    s.add_decision(
        slug,
        NewDecision {
            title: "Accept / Decline reaches the kitchen as an intent".into(),
            context: String::new(),
            chosen: NewOption {
                label: "B".into(),
                summary: "The tablet sends \"accept this order\"".into(),
                rejected_reason: None,
            },
            rejected: vec![NewOption {
                label: "A".into(),
                summary: "A plain button press".into(),
                rejected_reason: Some("A stale tap lands on a changed order".into()),
            }],
            links: vec![link("R-3")],
            supersedes: None,
            meta: Default::default(),
            refs: vec![],
        },
    )
    .unwrap()
}

#[test]
fn with_no_heartbeat_and_nothing_in_hand_the_agent_is_not_listening() {
    let (s, slug) = store_with_session();
    let a = s.desk(&slug).unwrap().activity;
    assert_eq!(a.state, ActivityState::NotListening);
    assert!(!a.listening);
    assert_eq!(a.on, None);
}

#[test]
fn a_heartbeat_older_than_the_threshold_reads_not_listening() {
    let (mut s, slug) = store_with_session();
    s.heard_listening_at(&slug, now_secs() - LISTENING_STALE_SECS - 1)
        .unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().activity.state,
        ActivityState::NotListening
    );
}

#[test]
fn a_fresh_heartbeat_with_nothing_waiting_reads_idle() {
    let (mut s, slug) = store_with_session();
    s.heard_listening(&slug).unwrap();
    let a = s.desk(&slug).unwrap().activity;
    assert_eq!(a.state, ActivityState::Idle);
    assert!(a.listening);
}

#[test]
fn a_fresh_heartbeat_with_an_open_point_reads_waiting_for_you() {
    let (mut s, slug) = store_with_session();
    allow_point(&mut s, &slug);
    s.heard_listening(&slug).unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().activity.state,
        ActivityState::WaitingForYou
    );
}

#[test]
fn the_queue_lists_unread_messages_and_choices_oldest_first() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    say(&mut s, &slug, "frontend", "Does it wrap at 375?");
    choose(&mut s, &slug, &q, "B");
    let a = s.desk(&slug).unwrap().activity;
    let got: Vec<(&str, Option<&str>, &str)> = a
        .queue
        .iter()
        .map(|i| (i.section.as_str(), i.reference.as_deref(), i.text.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            ("frontend", None, "Does it wrap at 375?"),
            (
                "backend",
                Some("Q-1"),
                "Chose B: The tablet sends \"accept this order\""
            ),
        ]
    );
    // Nothing listening, so the queue sits there and the strip says so.
    assert_eq!(a.state, ActivityState::NotListening);
}

#[test]
fn reading_through_inbox_takes_an_item_off_the_queue_and_puts_it_in_hand() {
    let (mut s, slug) = store_with_session();
    say(&mut s, &slug, "frontend", "Does it wrap at 375?");
    s.inbox(&slug).unwrap();
    let a = s.desk(&slug).unwrap().activity;
    assert!(a.queue.is_empty());
    assert_eq!(a.state, ActivityState::Working);
    let on = a.on.unwrap();
    assert_eq!((on.section.as_str(), on.source), ("frontend", "inbox"));
}

#[test]
fn a_read_item_is_answered_by_any_later_agent_message() {
    let (mut s, slug) = store_with_session();
    say(&mut s, &slug, "frontend", "Does it wrap at 375?");
    s.inbox(&slug).unwrap();
    s.agent_says(
        &slug,
        AgentMessage {
            section: "frontend".into(),
            reference: None,
            body: "Yes, at 375 it stacks.".into(),
            proposal: None,
            label: None,
        },
    )
    .unwrap();
    s.heard_listening(&slug).unwrap();
    assert_eq!(s.desk(&slug).unwrap().activity.state, ActivityState::Idle);
}

#[test]
fn a_choice_is_answered_when_the_agent_writes_the_decision_without_saying_so() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    choose(&mut s, &slug, &q, "B");
    s.inbox(&slug).unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().activity.state,
        ActivityState::Working
    );
    let d = decide_b(&mut s, &slug);
    s.resolve_point(&slug, &q, &d).unwrap();
    s.heard_listening(&slug).unwrap();
    // The agent is done; the decision it wrote now waits for the developer to confirm.
    let a = s.desk(&slug).unwrap().activity;
    assert_eq!(a.state, ActivityState::WaitingForYou);
    assert_eq!(a.on, None);
    s.confirm(&slug, &d, "developer").unwrap();
    assert_eq!(s.desk(&slug).unwrap().activity.state, ActivityState::Idle);
}

#[test]
fn asking_to_withdraw_an_answered_point_waits_for_the_developer() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    choose(&mut s, &slug, &q, "B");
    s.heard_listening(&slug).unwrap();
    s.inbox(&slug).unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().activity.state,
        ActivityState::Working
    );
    s.withdraw_desk_item(&slug, &q, "Out of scope").unwrap();
    let a = s.desk(&slug).unwrap().activity;
    assert_eq!(
        (a.state, a.on.is_none()),
        (ActivityState::WaitingForYou, true)
    );
}

#[test]
fn a_message_is_answered_when_the_agent_changes_its_section() {
    let (mut s, slug) = store_with_session();
    say(&mut s, &slug, "frontend", "Add the blocked state");
    s.inbox_at(&slug, now_secs() - 5).unwrap();
    s.add_entry(
        &slug,
        NewEntry {
            section: "frontend".into(),
            kind: "state".into(),
            text: "The note box refuses while closed".into(),
            detail: String::new(),
            tag: "open".into(),
            point: None,
        },
    )
    .unwrap();
    s.heard_listening(&slug).unwrap();
    assert_eq!(s.desk(&slug).unwrap().activity.state, ActivityState::Idle);
}

#[test]
fn a_change_in_another_section_does_not_answer_a_message() {
    let (mut s, slug) = store_with_session();
    say(&mut s, &slug, "frontend", "Add the blocked state");
    s.inbox_at(&slug, now_secs() - 5).unwrap();
    s.add_entry(
        &slug,
        NewEntry {
            section: "data".into(),
            kind: "note".into(),
            text: "The order number restarts at 0".into(),
            detail: String::new(),
            tag: String::new(),
            point: None,
        },
    )
    .unwrap();
    assert_eq!(
        s.desk(&slug).unwrap().activity.state,
        ActivityState::Working
    );
}

#[test]
fn past_the_working_cap_the_rest_of_the_rules_apply_in_order() {
    let (mut s, slug) = store_with_session();
    allow_point(&mut s, &slug);
    say(&mut s, &slug, "frontend", "Does it wrap at 375?");
    s.inbox(&slug).unwrap();
    let later = now_secs() + WORKING_CAP_SECS + 1;
    // A fresh heartbeat then: an open point waits, so Waiting, not Not listening.
    s.heard_listening_at(&slug, later).unwrap();
    assert_eq!(
        s.desk_at(&slug, later).unwrap().activity.state,
        ActivityState::WaitingForYou
    );
    // A stale one: Not listening.
    let much_later = later + LISTENING_STALE_SECS + 1;
    assert_eq!(
        s.desk_at(&slug, much_later).unwrap().activity.state,
        ActivityState::NotListening
    );
}

#[test]
fn the_agent_can_say_what_it_is_doing_and_its_next_say_clears_it() {
    let (mut s, slug) = store_with_session();
    let q = allow_point(&mut s, &slug);
    s.set_activity(
        &slug,
        NewActivity {
            text: "Writing up D-1 for Q-1".into(),
            section: Some("backend".into()),
            reference: Some(q),
        },
    )
    .unwrap();
    let a = s.desk(&slug).unwrap().activity;
    assert_eq!(a.state, ActivityState::Working);
    let on = a.on.unwrap();
    assert_eq!(
        (
            on.text.as_str(),
            on.section.as_str(),
            on.reference.as_deref(),
            on.source
        ),
        ("Writing up D-1 for Q-1", "backend", Some("Q-1"), "activity")
    );
    s.agent_says(
        &slug,
        AgentMessage {
            section: "backend".into(),
            reference: None,
            body: "D-1 is up for you to confirm.".into(),
            proposal: None,
            label: None,
        },
    )
    .unwrap();
    assert_eq!(s.desk(&slug).unwrap().activity.on, None);
}

#[test]
fn an_activity_line_goes_stale_after_its_timeout() {
    let (mut s, slug) = store_with_session();
    s.set_activity_at(
        &slug,
        NewActivity {
            text: "Reading the ticket".into(),
            ..Default::default()
        },
        now_secs() - ACTIVITY_STALE_SECS - 1,
    )
    .unwrap();
    let a = s.desk(&slug).unwrap().activity;
    assert_eq!(a.on, None);
    assert_eq!(a.state, ActivityState::NotListening);
}

#[test]
fn activity_clear_removes_the_line() {
    let (mut s, slug) = store_with_session();
    s.set_activity(
        &slug,
        NewActivity {
            text: "Reading the ticket".into(),
            ..Default::default()
        },
    )
    .unwrap();
    s.clear_activity(&slug).unwrap();
    assert_eq!(s.desk(&slug).unwrap().activity.on, None);
}

#[test]
fn an_activity_line_must_name_a_real_section_and_item() {
    let (mut s, slug) = store_with_session();
    let bad_section = s.set_activity(
        &slug,
        NewActivity {
            text: "x".into(),
            section: Some("nowhere".into()),
            reference: None,
        },
    );
    assert!(bad_section.is_err());
    let bad_ref = s.set_activity(
        &slug,
        NewActivity {
            text: "x".into(),
            section: None,
            reference: Some("Q-9".into()),
        },
    );
    assert!(bad_ref.is_err());
    let empty = s.set_activity(&slug, NewActivity::default());
    assert!(empty.is_err());
}

#[test]
fn activity_and_heartbeat_confirm_nothing() {
    let (mut s, slug) = store_with_session();
    let r = s
        .add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Criterion,
                origin: Origin::Agent,
                source_quote: None,
                text: "The card shows who asked".into(),
                spec: None,
            },
        )
        .unwrap();
    s.heard_listening(&slug).unwrap();
    s.set_activity(
        &slug,
        NewActivity {
            text: format!("Confirming {r}"),
            section: Some("requirements".into()),
            reference: Some(r.clone()),
        },
    )
    .unwrap();
    let pkg = s.package(&slug).unwrap();
    let added = pkg.requirements.iter().find(|x| x.reference == r).unwrap();
    assert_eq!(added.status, Status::Proposed);
}

#[test]
fn a_change_made_before_the_read_does_not_answer_the_message() {
    let (mut s, slug) = store_with_session();
    say(&mut s, &slug, "frontend", "Add the blocked state");
    s.add_entry(
        &slug,
        NewEntry {
            section: "frontend".into(),
            kind: "note".into(),
            text: "Written before the agent read the message".into(),
            detail: String::new(),
            tag: String::new(),
            point: None,
        },
    )
    .unwrap();
    s.inbox_at(&slug, now_secs() + 5).unwrap();
    assert_eq!(
        s.desk_at(&slug, now_secs() + 6).unwrap().activity.state,
        ActivityState::Working
    );
}
