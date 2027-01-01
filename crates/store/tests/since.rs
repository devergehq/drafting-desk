//! What changed on an item since the developer last acted on it, and why.

use drafting_desk_store::project::ImportFile;
use drafting_desk_store::*;
use rusqlite::Connection;

const S: &str = "bakery";

/// R-1, R-2, D-1 and S-1 on a store of its own, all from 08:00.
struct Desk {
    s: Store,
    db: std::path::PathBuf,
    _dir: tempfile::TempDir,
}

fn desk() -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    s.create_session(NewSession {
        title: "Bakery".into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: "Bread.".into(),
        tier: Tier::Full,
        area: None,
    })
    .unwrap();
    let items = r#"{"requirements":[
          {"kind":"functional","origin":"ticket","quote":"One.","text":"Bread is ready at six."},
          {"kind":"functional","origin":"ticket","quote":"Two.","text":"Cakes are ready at ten."}],
        "decisions":[{"title":"Oven","context":"It is old.","chosen":{"label":"gas"},
          "rejected":[{"label":"wood","reason":"slow"}],"req":["R-1"]}],
        "sheets":[{"kind":"workflow","title":"The morning","body":"Bake.","mermaid":"flowchart LR\n A-->B","req":["R-1"]}]}"#;
    s.import(S, serde_json::from_str::<ImportFile>(items).unwrap())
        .unwrap();
    let mut d = Desk { s, db, _dir: dir };
    d.at("08:00:00");
    d
}

impl Desk {
    /// Say that everything written since the last call was written at this time. The store keeps
    /// seconds, and a test does not wait for one.
    fn at(&mut self, time: &str) {
        let c = Connection::open(&self.db).unwrap();
        let triggers: Vec<(String, String)> = c
            .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger'")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        for (name, _) in &triggers {
            c.execute_batch(&format!("DROP TRIGGER \"{name}\""))
                .unwrap();
        }
        let now = format!("2001-01-01T{time}Z");
        for (table, column) in [
            ("requirements", "created_at"),
            ("amendments", "created_at"),
            ("sheets", "created_at"),
            ("sheets", "revised_at"),
            ("decisions", "created_at"),
            ("links", "created_at"),
            ("refs", "created_at"),
            ("messages", "created_at"),
            ("confirmations", "confirmed_at"),
            ("earlier", "kept_at"),
            ("reasons", "at"),
        ] {
            c.execute(
                &format!("UPDATE {table} SET {column} = ?1 WHERE {column} > '2002'"),
                [&now],
            )
            .unwrap();
        }
        for (_, sql) in triggers {
            c.execute_batch(&sql).unwrap();
        }
    }

    fn on(&self, item: &str) -> Option<WhatChanged> {
        self.s.what_changed(S).unwrap().remove(item)
    }

    fn write(&mut self, item: &str, words: &str) {
        let m = DeveloperMessage::Say {
            section: "backend".into(),
            reference: Some(item.into()),
            body: words.into(),
        };
        self.s.developer_says(S, m).unwrap();
    }

    fn redraw(&mut self, body: &str, why: &str) {
        self.s
            .revise_sheet(S, "S-1", Some(body.into()), None, why)
            .unwrap();
    }

    fn replace(&mut self, old: &str, label: &str, why: &str) -> String {
        let new = NewDecision {
            title: "Oven".into(),
            context: "It is old.".into(),
            chosen: NewOption {
                label: label.into(),
                summary: String::new(),
                rejected_reason: None,
            },
            rejected: vec![],
            links: vec![to("R-1")],
            supersedes: Some(Replacing {
                item: old.into(),
                reason: why.into(),
            }),
            meta: DecisionMeta::default(),
            refs: vec![],
        };
        self.s.add_decision(S, new).unwrap()
    }
}

fn to(requirement: &str) -> NewLink {
    NewLink {
        requirement: requirement.into(),
        role: Role::Satisfies,
        rationale: String::new(),
    }
}

fn body(w: &WhatChanged) -> &str {
    match w.was.as_ref().unwrap() {
        Said::Sheet { body, .. } => body,
        other => panic!("{other:?}"),
    }
}

fn reasons(w: &WhatChanged) -> Vec<&str> {
    w.steps.iter().map(|s| s.reason.as_str()).collect()
}

#[test]
fn nothing_changed_says_nothing() {
    let mut d = desk();
    assert!(d.s.what_changed(S).unwrap().is_empty());
    d.write("S-1", "Is this right?");
    d.at("09:00:00");
    assert_eq!(d.on("S-1"), None);
}

/// The case this is for: never confirmed, sent back, redrawn, and the agent said why.
#[test]
fn a_sheet_that_was_sent_back_is_compared_with_what_it_said_then() {
    let mut d = desk();
    d.redraw("Bake and cool.", "Cooling was missing.");
    d.at("08:30:00");
    d.write("S-1", "Who sells it?");
    d.at("09:00:00");
    d.redraw("Bake, cool and sell.", "Selling was missing.");
    let say = AgentMessage {
        section: "backend".into(),
        reference: Some("S-1".into()),
        body: "I added selling.".into(),
        proposal: None,
        label: None,
    };
    d.s.agent_says(S, say).unwrap();
    d.at("09:01:00");
    let w = d.on("S-1").unwrap();
    assert_eq!(body(&w), "Bake and cool.");
    assert_eq!(reasons(&w), ["Selling was missing."]);
    let since = Since::Wrote {
        at: "2001-01-01T09:00:00Z".into(),
        words: "Who sells it?".into(),
    };
    assert_eq!(w.since, since);
    assert_eq!(w.reply.unwrap().body, "I added selling.");
    assert!(w.whole);
}

#[test]
fn a_confirm_after_the_message_is_where_it_counts_from() {
    let mut d = desk();
    d.write("R-1", "Why six?");
    d.at("09:00:00");
    d.s.amend_requirement(S, "R-1", "Bread is ready at five.", "Earlier.")
        .unwrap();
    d.at("09:10:00");
    d.s.confirm_all(S, "nora").unwrap();
    d.at("10:00:00");
    assert!(d.s.what_changed(S).unwrap().is_empty());
    // A new wording of a confirmed requirement waits: it is shown with its own question.
    d.s.amend_requirement(S, "R-1", "Bread is ready at four.", "Much earlier.")
        .unwrap();
    d.at("11:00:00");
    assert_eq!(d.on("R-1"), None);
}

#[test]
fn what_nobody_acted_on_is_compared_with_its_first_words() {
    let mut d = desk();
    d.s.amend_requirement(S, "R-1", "Bread is ready at five.", "Earlier.")
        .unwrap();
    d.at("09:00:00");
    d.s.amend_requirement(S, "R-1", "Bread is ready at four.", "Much earlier.")
        .unwrap();
    d.at("10:00:00");
    let w = d.on("R-1").unwrap();
    let first = Said::Requirement {
        text: "Bread is ready at six.".into(),
        intent: String::new(),
    };
    assert_eq!(w.was, Some(first));
    assert_eq!(w.since, Since::Never);
    assert_eq!(reasons(&w), ["Earlier.", "Much earlier."]);
}

#[test]
fn another_way_to_read_a_requirement_is_a_change_too() {
    let mut d = desk();
    d.s.set_intent(S, "R-1", "Before the shop opens.").unwrap();
    d.at("09:00:00");
    let w = d.on("R-1").unwrap();
    assert!(matches!(w.was, Some(Said::Requirement { intent, .. }) if intent.is_empty()));
}

#[test]
fn a_new_item_is_compared_with_the_one_it_replaced() {
    let mut d = desk();
    let new = d.replace("D-1", "electric", "Gas is not allowed here.");
    d.at("09:00:00");
    let w = d.on(&new).unwrap();
    assert_eq!(w.from, "D-1");
    assert!(matches!(&w.was, Some(Said::Decision { chosen, .. }) if chosen.label == "gas"));
    assert_eq!(w.steps[0].replaced.as_deref(), Some("D-1"));
    assert_eq!(reasons(&w), ["Gas is not allowed here."]);
    assert_eq!(d.on("D-1"), None);
}

/// Replaced twice after it was sent back: both reasons, and the one that was read.
#[test]
fn replacements_are_followed_back_to_the_one_that_was_read() {
    let mut d = desk();
    let second = d.replace("D-1", "electric", "No gas.");
    d.at("09:00:00");
    d.write(&second, "Too dear?");
    d.at("10:00:00");
    let third = d.replace(&second, "steam", "Cheaper.");
    d.at("11:00:00");
    let fourth = d.replace(&third, "stone", "Cheaper still.");
    d.at("12:00:00");
    let w = d.on(&fourth).unwrap();
    assert_eq!(w.from, second);
    assert!(matches!(&w.was, Some(Said::Decision { chosen, .. }) if chosen.label == "electric"));
    assert_eq!(reasons(&w), ["Cheaper.", "Cheaper still."]);
    assert!(matches!(w.since, Since::Wrote { .. }));
}

/// Of one they confirmed, the new one waits. It shows the change as well.
#[test]
fn one_that_waits_to_replace_a_confirmed_one_says_what_it_changes() {
    let mut d = desk();
    d.s.confirm_all(S, "nora").unwrap();
    d.at("09:00:00");
    let new = d.replace("D-1", "electric", "No gas.");
    d.at("10:00:00");
    let w = d.on(&new).unwrap();
    assert_eq!(w.from, "D-1");
    assert!(matches!(w.since, Since::Confirmed { .. }));
    assert_eq!(reasons(&w), ["No gas."]);
}

#[test]
fn a_requirement_that_was_reworded_is_named_on_what_answers_it() {
    let mut d = desk();
    d.write("S-1", "Fine so far.");
    d.at("09:00:00");
    d.s.amend_requirement(S, "R-1", "Bread is ready at five.", "Earlier.")
        .unwrap();
    d.at("10:00:00");
    let w = d.on("S-1").unwrap();
    assert_eq!(w.was, None);
    assert!(
        matches!(&w.causes[..], [ReconfirmCause::Amended { requirement, reason, .. }]
            if requirement == "R-1" && reason == "Earlier.")
    );
}

#[test]
fn a_change_that_was_taken_back_is_none() {
    let mut d = desk();
    d.write("S-1", "Hm.");
    d.at("09:00:00");
    d.redraw("Other.", "A try.");
    d.at("09:10:00");
    d.redraw("Bake.", "It was better before.");
    d.at("09:20:00");
    assert_eq!(d.on("S-1"), None);
}

#[test]
fn a_new_reference_to_another_item_is_named() {
    let mut d = desk();
    d.write("S-1", "Hm.");
    d.at("09:00:00");
    d.redraw("Other.", "A try.");
    d.at("09:10:00");
    assert!(d.on("S-1").unwrap().refs.is_empty());
    d.s.add_ref(S, "S-1", "D-1", "depends").unwrap();
    d.at("09:20:00");
    let w = d.on("S-1").unwrap();
    assert_eq!((w.refs, w.whole), (vec!["D-1".to_string()], true));
    d.write("S-1", "Good.");
    d.at("09:30:00");
    assert_eq!(d.on("S-1"), None);
}

/// What the page is not told of must not count as shown.
#[test]
fn a_requirement_of_another_area_that_moved_on_makes_it_less_than_the_whole() {
    let mut d = desk();
    let other =
        d.s.create_session(NewSession {
            title: "Shop".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: "x".into(),
            tier: Tier::Full,
            area: None,
        })
        .unwrap()
        .slug;
    let file =
        r#"{"requirements":[{"kind":"functional","origin":"agent","text":"Open at seven."}]}"#;
    d.s.import(&other, serde_json::from_str(file).unwrap())
        .unwrap();
    d.at("08:30:00");
    d.redraw("Other.", "A try.");
    d.at("09:00:00");
    assert!(d.on("S-1").unwrap().whole);
    // As `link` does it between two areas of a project.
    Connection::open(&d.db)
        .unwrap()
        .execute_batch(
            "INSERT INTO links (requirement_id, target_kind, target_id, role, rationale, created_at, pinned_revision)
             SELECT q.id, 'sheet', 1, 'satisfies', '', '2001-01-01T09:10:00Z', 1 FROM requirements q WHERE q.text = 'Open at seven.'",
        )
        .unwrap();
    assert!(!d.on("S-1").unwrap().whole);
}

#[test]
fn a_redraw_or_a_replacement_without_a_reason_is_refused_and_changes_nothing() {
    let mut d = desk();
    let before = serde_json::to_value(d.s.package(S).unwrap()).unwrap();
    for why in ["", "  \n"] {
        let e = d.s.revise_sheet(S, "S-1", Some("New.".into()), None, why);
        assert!(e.unwrap_err().to_string().contains("needs a reason"));
        for json in [
            r#"{"decisions":[{"title":"N","chosen":{"label":"x"},"req":["R-1"],"supersedes":"D-1","reason":"WHY"}]}"#,
            r#"{"rules":[{"statement":"N","layer":"guard","mechanism":"m","req":["R-1"],"supersedes":"D-1","reason":"WHY"}]}"#,
            r#"{"sheets":[{"kind":"workflow","title":"N","body":"b","req":["R-1"],"supersedes":"S-1","reason":"WHY"}]}"#,
        ] {
            let mut file: serde_json::Value = serde_json::from_str(json).unwrap();
            for list in ["decisions", "rules", "sheets"] {
                if file[list].is_array() {
                    file[list][0]["reason"] = why.into();
                }
            }
            let e = d.s.import(S, serde_json::from_value(file).unwrap());
            assert!(e.unwrap_err().to_string().contains("needs a reason"));
        }
    }
    assert!(Replacing::given(None, Some("Why.".into())).is_err());
    assert_eq!(Replacing::given(None, Some(" ".into())).unwrap(), None);
    let after = serde_json::to_value(d.s.package(S).unwrap()).unwrap();
    assert_eq!(after, before);
}

/// It is asked with the edit, and kept when they agree.
#[test]
fn the_reason_of_an_edit_that_waits_is_shown_and_kept() {
    let mut d = desk();
    d.s.confirm_all(S, "nora").unwrap();
    d.at("09:00:00");
    d.redraw("Bake and cool.", "Cooling was missing.");
    d.redraw("Bake, cool and sell.", "Selling too.");
    let sheet = d.s.package(S).unwrap().sheets.remove(0);
    let w = sheet.waiting.unwrap();
    let edit = w.edit.unwrap();
    let why: Vec<&str> = edit.why.iter().map(|w| w.reason.as_str()).collect();
    assert_eq!(why, ["Cooling was missing.", "Selling too."]);
    let yes = ChangeAnswer {
        id: w.id,
        agreed: true,
        seen: vec![("S-1".into(), sheet.content_hash)],
        note: String::new(),
    };
    d.s.answer_change(S, &yes, "nora").unwrap();
    let kept: String = Connection::open(&d.db)
        .unwrap()
        .query_row("SELECT reason FROM reasons WHERE revision = 2", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(kept, "Cooling was missing.\nSelling too.");
}

#[test]
fn the_reason_is_in_no_hash_and_not_in_the_package() {
    let hash = |why: &str| {
        let mut d = desk();
        d.redraw("Other.", why);
        let p = d.s.package(S).unwrap();
        assert!(!serde_json::to_string(&p).unwrap().contains(why));
        p.sheets[0].content_hash.clone()
    };
    assert_eq!(hash("One reason."), hash("Quite another."));
}

#[test]
fn a_reason_is_never_changed_or_deleted() {
    let mut d = desk();
    d.redraw("Other.", "Why.");
    let c = Connection::open(&d.db).unwrap();
    for sql in ["DELETE FROM reasons", "UPDATE reasons SET reason = 'x'"] {
        let e = c.execute(sql, []).unwrap_err().to_string();
        assert!(e.contains("append-only"), "{e}");
    }
}

/// What was changed before version 19 has no reason, and says so instead of guessing one.
#[test]
fn a_change_without_a_kept_reason_is_still_shown() {
    let mut d = desk();
    let new = d.replace("D-1", "electric", "No gas.");
    d.redraw("Other.", "Why.");
    let c = Connection::open(&d.db).unwrap();
    c.execute_batch("DROP TABLE reasons; PRAGMA user_version = 18;")
        .unwrap();
    d.s = Store::open(&d.db).unwrap();
    assert_eq!(reasons(&d.on(&new).unwrap()), [""]);
    let w = d.on("S-1").unwrap();
    assert_eq!((body(&w), reasons(&w)), ("Bake.", vec![""]));
}
