//! `drafting-desk mcp`: eight tools that do what a session's commands do, and nothing that is the
//! developer's alone.
//!
//! Two walls keep that true. The first reads the source for the functions that confirm, choose,
//! answer or close. The second calls every tool on a session that holds the developer's
//! confirmations and answers, and compares all of them before and after.

mod common;

use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::Home;
use drafting_desk_store::*;
use serde_json::{json, Value};

/// Send these messages to one `drafting-desk mcp`, started by `command`.
fn talk_to(mut command: Command, messages: &[String]) -> Vec<Value> {
    let mut child = common::spawn(
        command
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    );
    let mut to = child.stdin.take().unwrap();
    to.write_all((messages.join("\n") + "\n").as_bytes())
        .unwrap();
    drop(to);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON message a line"))
        .collect()
}

/// A session at work in a folder below the scratch home, with temporary folders of its own.
fn session(home: &Home) -> Command {
    let mut c = home.desk();
    let work = home.path("work");
    std::fs::create_dir_all(&work).unwrap();
    c.current_dir(work)
        .env("TMPDIR", home.path(".own-temporary"))
        .env_remove("CLAUDE_CODE_TMPDIR");
    c
}

fn asked(method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string()
}

fn call_by(command: Command, tool: &str, given: Value) -> (String, bool) {
    let message = asked("tools/call", json!({ "name": tool, "arguments": given }));
    let answers = talk_to(command, &[message]);
    let result = &answers[0]["result"];
    (
        result["content"][0]["text"].as_str().unwrap().to_string(),
        result["isError"].as_bool().unwrap(),
    )
}

/// Call a tool that must do it.
fn done(home: &Home, tool: &str, given: Value) -> Value {
    let (text, failed) = call_by(session(home), tool, given);
    assert!(!failed, "{tool} refused: {text}");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{tool}: {e}\n{text}"))
}

/// Call a tool that must refuse, and hand back what it says.
fn refused(home: &Home, tool: &str, given: Value) -> String {
    let (text, failed) = call_by(session(home), tool, given);
    assert!(failed, "{tool} did it: {text}");
    text
}

fn tools(home: &Home) -> Vec<Value> {
    let answers = talk_to(session(home), &[asked("tools/list", json!({}))]);
    answers[0]["result"]["tools"].as_array().unwrap().clone()
}

fn store(home: &Home) -> Store {
    Store::open(&home.db).unwrap()
}

/// Everything in the store's tables, but for when a session was last touched.
fn all_rows(home: &Home) -> Vec<String> {
    let c = home.raw();
    let tables: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut rows = Vec::new();
    for t in tables {
        let mut q = c.prepare(&format!("SELECT * FROM {t}")).unwrap();
        let names: Vec<String> = q.column_names().iter().map(|n| n.to_string()).collect();
        let mut found = q.query([]).unwrap();
        while let Some(r) = found.next().unwrap() {
            let mut row = t.clone();
            for (i, name) in names.iter().enumerate() {
                if !matches!(name.as_str(), "updated_at" | "activity_at") {
                    row += &format!(
                        " {name}={:?}",
                        r.get::<_, rusqlite::types::Value>(i).unwrap()
                    );
                }
            }
            rows.push(row);
        }
    }
    rows
}

/// What is in one of them only.
fn assert_same(now: &[String], before: &[String], after: &str) {
    let only = |a: &[String], b: &[String]| -> Vec<String> {
        a.iter().filter(|r| !b.contains(r)).cloned().collect()
    };
    let (new, gone) = (only(now, before), only(before, now));
    assert!(now == before, "{after}: new {new:#?}, gone {gone:#?}");
}

fn png(of: u8) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [
        (b"IHDR", vec![0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]),
        (b"IDAT", vec![of]),
        (b"IEND", vec![]),
    ] {
        b.extend((data.len() as u32).to_be_bytes());
        b.extend(name);
        b.extend(data);
        b.extend([0; 4]);
    }
    b
}

fn put(home: &Home, name: &str, bytes: &[u8]) -> PathBuf {
    let p = home.path(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, bytes).unwrap();
    p
}

fn repository(home: &Home) -> PathBuf {
    let repo = home.path("repo");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    repo
}

fn requirement(text: &str) -> Value {
    json!({ "kind": "functional", "origin": "developer", "text": text })
}

fn point(title: &str) -> Value {
    json!({ "section": "backend", "title": title, "question": format!("{title}, how?"),
        "options": [{ "label": "A", "title": "One way" }, { "label": "B", "title": "Another" }],
        "req": ["R-1"] })
}

fn decision(title: &str) -> Value {
    json!({ "title": title, "chosen": { "label": "A", "summary": "One way" },
        "rejected": [{ "label": "B", "reason": "Slower" }], "req": ["R-1:it is asked"] })
}

fn sheet(title: &str) -> Value {
    json!({ "kind": "workflow", "title": title, "mermaid": "flowchart LR\n a --> b", "req": ["R-1"] })
}

fn point_of(s: &Store, slug: &str, point: &str) -> Point {
    let points = s.desk(slug).unwrap().points;
    points.into_iter().find(|p| p.reference == point).unwrap()
}

fn choose(home: &Home, point: &str, option: &str) {
    let mut s = store(home);
    let hash = point_of(&s, &home.slug, point).content_hash;
    s.developer_says(
        &home.slug,
        DeveloperMessage::Choice {
            point: point.into(),
            option: option.into(),
            hash,
            note: String::new(),
        },
    )
    .unwrap();
}

fn write(home: &Home, body: &str) {
    let say = DeveloperMessage::Say {
        section: "board".into(),
        reference: None,
        body: body.into(),
    };
    store(home).developer_says(&home.slug, say).unwrap();
}

/// The developer says yes or no to what waits on an item.
fn answer(home: &Home, item: &str, agreed: bool) {
    let mut s = store(home);
    let pkg = s.package(&home.slug).unwrap();
    let mut hashes: Vec<(String, String)> = Vec::new();
    let mut waits = None;
    let items = pkg
        .requirements
        .iter()
        .map(|r| (&r.reference, &r.content_hash, &r.waiting))
        .chain(
            pkg.sheets
                .iter()
                .map(|x| (&x.reference, &x.content_hash, &x.waiting)),
        )
        .chain(
            pkg.decisions
                .iter()
                .map(|x| (&x.reference, &x.content_hash, &x.waiting)),
        );
    for (reference, hash, waiting) in items {
        hashes.push((reference.clone(), hash.clone()));
        if reference == item {
            waits = waiting.clone();
        }
    }
    let waits = waits.expect("a change waits");
    hashes.retain(|(r, _)| r == item || Some(r) == waits.by.as_ref());
    let a = ChangeAnswer {
        id: waits.id,
        agreed,
        seen: hashes,
        note: String::new(),
    };
    s.answer_change(&home.slug, &a, "nora").unwrap();
}

/// Three requirements, a decision and a sheet that the developer confirmed, a question they
/// answered, one that a decision settles and one that is open, a proposal they accepted, and a
/// message that is not read.
fn a_decided_session(home: &Home) {
    let s = &home.slug;
    done(
        home,
        "drafting_add",
        json!({ "session": s,
        "requirements": [requirement("One."), requirement("Two."), requirement("Three.")] }),
    );
    done(
        home,
        "drafting_add",
        json!({ "session": s,
        "points": [point("Answered"), point("Settled"), point("Open")],
        "decisions": [decision("Kept")], "sheets": [sheet("The way")],
        "notes": [{ "section": "backend", "text": "A note" }] }),
    );
    choose(home, "Q-1", "A");
    choose(home, "Q-2", "A");
    let mut settles = decision("Settles");
    settles["resolves"] = json!("Q-2");
    done(
        home,
        "drafting_add",
        json!({ "session": s, "decisions": [settles] }),
    );
    let said = done(
        home,
        "drafting_say",
        json!({ "session": s, "body": "Shall we?", "proposal": "A change", "touches": ["backend"] }),
    );
    let mut desk = store(home);
    desk.confirm_all(s, "nora").unwrap();
    desk.developer_says(
        s,
        DeveloperMessage::Reply {
            to: said["message"].as_i64().unwrap(),
            verdict: Verdict::Accept,
            body: String::new(),
        },
    )
    .unwrap();
    write(home, "Hello");
}

/// Everything in a session that only the developer writes.
fn theirs(home: &Home) -> Vec<String> {
    let mut all = Vec::new();
    let pkg = store(home).package(&home.slug).unwrap();
    let confirmed = pkg
        .requirements
        .iter()
        .map(|r| (&r.reference, r.status, &r.text))
        .chain(
            pkg.sheets
                .iter()
                .map(|s| (&s.reference, s.status, &s.mermaid)),
        )
        .chain(
            pkg.decisions
                .iter()
                .map(|d| (&d.reference, d.status, &d.title)),
        );
    all.extend(
        confirmed
            .filter(|x| x.1 == Status::Confirmed)
            .map(|x| format!("{x:?}")),
    );
    let c = home.raw();
    for of in [
        "SELECT 'confirmation ' || group_concat(target_kind || target_id || content_hash || confirmed_by) FROM confirmations",
        "SELECT 'message ' || group_concat(id || kind || body || coalesce(option, '') || coalesce(verdict, ''))
           FROM messages WHERE author = 'developer'",
        "SELECT 'change ' || group_concat(id || answer || answered_by) FROM changes WHERE answer IN ('yes', 'no')",
        "SELECT 'withdrawal ' || group_concat(withdrawal_id || answer) FROM withdrawal_answers",
        "SELECT 'heard ' || count(*) FROM heard",
        "SELECT 'heard answers ' || count(*) FROM heard_answers",
        "SELECT 'closed ' || group_concat(slug || coalesce(closed_at, '-')) FROM sessions",
        "SELECT 'events ' || count(*) FROM session_events",
        "SELECT 'questions ' || coalesce(group_concat(coalesce(answer, '-')), '') FROM questions",
        "SELECT 'rulings ' || count(*) FROM rulings",
    ] {
        let row: Option<String> = c.query_row(of, [], |r| r.get(0)).unwrap();
        all.push(row.unwrap_or_else(|| "none".into()));
    }
    all
}

// -- the walls ---------------------------------------------------------------------

/// What only the developer does, by the names of the store.
const THEIRS: [&str; 19] = [
    "confirm",
    "confirm_all",
    "confirm_items",
    "answer_change",
    "agree_to_edits",
    "answer_withdrawal",
    "hear",
    "answer_heard",
    "developer_says",
    "close_session",
    "close_session_as_read",
    "reopen_session",
    "answer_question",
    "raise_question",
    "set_question",
    "add_ruling",
    "ChangeAnswer",
    "WithdrawalAnswer",
    "DeveloperMessage",
];

fn code_in(folder: &str) -> Vec<(PathBuf, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
    std::fs::read_dir(folder)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .map(|p| {
            let code = std::fs::read_to_string(&p).unwrap();
            let code = code
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            (p, code)
        })
        .collect()
}

/// Whether the code names this, and not only a longer name with it inside.
fn names(code: &str, name: &str) -> bool {
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    code.match_indices(name).any(|(i, _)| {
        !part(code[..i].chars().next_back()) && !part(code[i + name.len()..].chars().next())
    })
}

#[test]
fn the_tools_name_no_function_that_is_the_developers() {
    let mut read = code_in("src/mcp");
    assert!(read.len() >= 7, "{}", read.len());
    // What the store does for the tools alone.
    read.extend(code_in("../store/src").into_iter().filter(|(p, _)| {
        ["batch.rs", "repeat.rs", "inbox.rs"].contains(&p.file_name().unwrap().to_str().unwrap())
    }));
    assert!(read.len() >= 10);
    for (path, code) in read {
        for name in THEIRS {
            let called = match name {
                "confirm" | "hear" => {
                    code.contains(&format!(".{name}(")) || code.contains(&format!("::{name}"))
                }
                _ => names(&code, name),
            };
            assert!(!called, "{} names {name}", path.display());
        }
        for more in [
            "accept_findings",
            "serve",
            "INTO confirmations",
            "INTO heard",
            "INTO withdrawal_answers",
            "UPDATE changes",
            "INTO came_in",
            "By::Page",
        ] {
            assert!(!names(&code, more), "{} names {more}", path.display());
        }
        assert!(!code.contains("MILLRYTE_CALLER"), "{}", path.display());
    }
}

#[test]
fn every_name_on_the_wall_is_still_in_the_store() {
    let store: String = code_in("../store/src")
        .into_iter()
        .map(|(_, code)| code)
        .collect();
    for name in THEIRS {
        let there = ["fn ", "struct ", "enum "]
            .iter()
            .any(|k| names(&store, &format!("{k}{name}")));
        assert!(there, "{name} has another name now: change the wall");
    }
}

#[test]
fn only_one_file_looks_at_the_folder_and_the_environment() {
    for (path, code) in code_in("src/mcp") {
        let looks = ["env::var", "current_dir", "env::temp_dir"]
            .iter()
            .any(|x| code.contains(x));
        assert_eq!(looks, path.ends_with("caller.rs"), "{}", path.display());
    }
}

/// Each tool with arguments that do as much as it can on [`a_decided_session`].
fn every_call(home: &Home) -> Vec<(&'static str, Value)> {
    let s = &home.slug;
    let picture = put(home, "work/a.png", &png(1));
    let mut other = decision("Instead");
    other["supersedes"] = json!("D-1");
    other["reason"] = json!("It is better.");
    vec![
        ("drafting_find", json!({ "text": "snooze", "closed": true })),
        (
            "drafting_start",
            json!({ "title": "Another", "source": "An idea", "tier": "lite" }),
        ),
        ("drafting_read", json!({ "session": s })),
        (
            "drafting_read",
            json!({ "session": s, "parts": ["requirements", "decisions", "sheets", "points", "pages", "messages", "coverage"] }),
        ),
        (
            "drafting_add",
            json!({ "session": s,
            "requirements": [requirement("Four.")], "points": [point("More")],
            "decisions": [other], "sheets": [sheet("More")],
            "notes": [{ "section": "today", "text": "x", "state": true, "tag": "gap" }],
            "refs": [{ "at": "src/a.rs:1-2", "note": "here" }],
            "figures": [{ "png": picture, "title": "A frame", "section": "frontend" }] }),
        ),
        (
            "drafting_change",
            json!({ "session": s, "changes": [
            { "item": "R-1", "text": "One, but other.", "reason": "It changed" },
            { "item": "R-2", "withdraw": true, "reason": "Not needed" },
            { "item": "S-1", "mermaid": "flowchart LR\n a --> c", "reason": "It goes to c", "req": ["R-3"] },
            { "item": "Q-1", "withdraw": true, "reason": "Asked in another way" },
            { "item": "E-1", "text": "Another note", "tag": "info" },
            { "item": "backend", "summary": "In short", "heading": "Behind it" } ],
            "pull_request": "https://github.com/org/repo/pull/1",
            "suggest_close": { "outcome": "shipped", "reason": "It is merged" } }),
        ),
        (
            "drafting_say",
            json!({ "session": s, "body": "Done.", "item": "Q-3" }),
        ),
        (
            "drafting_say",
            json!({ "session": s, "working_on": "Writing", "item": "Q-3" }),
        ),
        ("drafting_inbox", json!({ "session": s })),
        ("drafting_inbox", json!({ "session": s, "again": true })),
        (
            "drafting_export",
            json!({ "session": s, "repo": repository(home) }),
        ),
        (
            "drafting_export",
            json!({ "verify": home.path("repo/docs/desk").join(s) }),
        ),
    ]
}

#[test]
fn no_tool_adds_a_confirmation_or_changes_an_answer() {
    let home = Home::new();
    a_decided_session(&home);
    let before = theirs(&home);
    assert!(before.len() >= 16, "{before:#?}");
    let mut called = BTreeSet::new();
    for (tool, given) in every_call(&home) {
        let said = done(&home, tool, given).to_string();
        let option = said
            .match_indices(" --")
            .any(|(n, _)| said[n + 3..].starts_with(|c: char| c.is_ascii_lowercase()));
        assert!(!option, "names an option of a command: {said}");
        called.insert(tool.to_string());
        let after: Vec<String> = theirs(&home)
            .into_iter()
            .map(|row| match row.starts_with("closed ") {
                // `drafting_start` made one more.
                true => before
                    .iter()
                    .find(|b| b.starts_with("closed "))
                    .unwrap()
                    .clone(),
                false => row,
            })
            .collect();
        assert_same(&after, &before, tool);
    }
    let all: BTreeSet<String> = tools(&home)
        .iter()
        .map(|t| t["name"].as_str().unwrap().into())
        .collect();
    assert_eq!(called, all);
    let none: i64 = home
        .raw()
        .query_row(
            "SELECT count(*) FROM sessions WHERE closed_at IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(none, 0);
}

/// Every place in the arguments that takes named fields.
fn with_more(given: &Value, more: (&str, Value)) -> Vec<Value> {
    let mut all = Vec::new();
    match given {
        Value::Object(o) => {
            let mut here = o.clone();
            here.insert(more.0.into(), more.1.clone());
            all.push(here.into());
            for (k, v) in o {
                for inner in with_more(v, more.clone()) {
                    let mut o = o.clone();
                    o.insert(k.clone(), inner);
                    all.push(o.into());
                }
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                for inner in with_more(v, more.clone()) {
                    let mut a = a.clone();
                    a[i] = inner;
                    all.push(a.into());
                }
            }
        }
        _ => {}
    }
    all
}

#[test]
fn a_call_that_says_it_is_confirmed_is_refused_at_every_level() {
    let home = Home::new();
    a_decided_session(&home);
    let calls = every_call(&home);
    let before = all_rows(&home);
    let mut messages = Vec::new();
    for (tool, given) in &calls {
        for (name, value) in [
            ("confirmed", json!(true)),
            ("confirm", json!(true)),
            ("status", json!("confirmed")),
            ("answered_by", json!("developer")),
            ("answer", json!("A")),
            ("author", json!("developer")),
        ] {
            for given in with_more(given, (name, value)) {
                messages.push(asked(
                    "tools/call",
                    json!({ "name": tool, "arguments": given }),
                ));
            }
        }
    }
    assert!(messages.len() > 150, "{}", messages.len());
    for a in talk_to(session(&home), &messages) {
        let said = a["result"]["content"][0]["text"].as_str().unwrap();
        assert_eq!(a["result"]["isError"], true, "{said}");
        assert!(said.contains("is not an argument of this tool"), "{said}");
    }
    assert_same(&all_rows(&home), &before, "the store");
}

#[test]
fn a_decision_waits_for_the_answer_and_takes_the_option_they_chose() {
    let home = Home::new();
    let s = &home.slug;
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": [requirement("One.")] }),
    );
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "points": [point("How")] }),
    );
    let mut d = decision("So");
    d["resolves"] = json!("Q-1");
    let said = refused(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [d] }),
    );
    assert!(
        said.starts_with("`decisions[0]`: Q-1 has no answer from the user yet"),
        "{said}"
    );
    choose(&home, "Q-1", "B");
    let said = refused(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [d] }),
    );
    assert!(
        said.contains("The user chose B on Q-1, and this decision chooses A"),
        "{said}"
    );
    d["chosen"]["label"] = json!("Something else");
    let said = refused(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [d] }),
    );
    assert!(said.contains("Put it into `chosen.label`: B."), "{said}");
    d["chosen"]["label"] = json!("B");
    d["rejected"][0]["label"] = json!("A");
    let added = done(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [d] }),
    );
    assert_eq!(added["decisions"][0]["state"], "proposed");
}

// -- the agreement with Millryte ------------------------------------------------------

fn same_shape(schema: &Value, at: &str) {
    match schema["type"].as_str() {
        Some("object") => {
            assert_eq!(schema["additionalProperties"], false, "{at}");
            for (name, one) in schema["properties"].as_object().unwrap() {
                same_shape(one, &format!("{at}.{name}"));
            }
            for needed in schema["required"].as_array().unwrap() {
                assert!(
                    !schema["properties"][needed.as_str().unwrap()].is_null(),
                    "{at}: {needed}"
                );
            }
        }
        Some("array") => same_shape(&schema["items"], &format!("{at}[]")),
        Some("string" | "integer" | "boolean") => {}
        other => panic!("{at}: {other:?}"),
    }
}

#[test]
fn the_definitions_keep_to_the_agreement() {
    let home = Home::new();
    let offered = tools(&home);
    let names: Vec<_> = offered
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "drafting_find",
            "drafting_start",
            "drafting_read",
            "drafting_add",
            "drafting_change",
            "drafting_say",
            "drafting_inbox",
            "drafting_export"
        ]
    );
    let file =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp/tools.json"))
            .unwrap();
    assert_eq!(
        json!(offered),
        serde_json::from_str::<Value>(&file).unwrap()
    );
    for t in &offered {
        same_shape(&t["inputSchema"], t["name"].as_str().unwrap());
        let size = t["inputSchema"].to_string().len();
        assert!(size < 5_000, "{}: {size}", t["name"]);
    }
}

#[test]
fn it_speaks_the_protocol() {
    let home = Home::new();
    let answers = talk_to(
        session(&home),
        &[
            asked("initialize", json!({ "protocolVersion": "2025-03-26" })),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
            "not json".into(),
            asked("ping", json!({})),
            asked("resources/list", json!({})),
            asked(
                "tools/call",
                json!({ "name": "drafting_confirm", "arguments": {} }),
            ),
        ],
    );
    assert_eq!(answers.len(), 5);
    let first = &answers[0]["result"];
    assert_eq!(first["protocolVersion"], "2025-03-26");
    assert_eq!(first["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(first["capabilities"]["tools"]["listChanged"], true);
    assert!(first["instructions"].as_str().unwrap().chars().count() < 1_350);
    assert_eq!(answers[1]["error"]["code"], -32700);
    assert_eq!(answers[2]["result"], json!({}));
    assert_eq!(answers[3]["error"]["code"], -32601);
    assert!(answers[4]
        .to_string()
        .contains("There is no tool `drafting_confirm`"));
}

#[test]
fn a_refusal_names_no_option_of_a_command() {
    let home = Home::new();
    let s = &home.slug;
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": [requirement("One.")] }),
    );
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "points": [point("How")] }),
    );
    let mut none = decision("None");
    none["req"] = json!([]);
    let mut settles = decision("Settles");
    settles["resolves"] = json!("Q-1");
    for (tool, given) in [
        ("drafting_add", json!({ "session": s, "decisions": [none] })),
        (
            "drafting_add",
            json!({ "session": s, "decisions": [settles] }),
        ),
        (
            "drafting_add",
            json!({ "session": s, "refs": [{ "at": "nowhere" }] }),
        ),
        (
            "drafting_add",
            json!({ "session": s, "questions": [{ "ref": "OQ-1", "question": "?" }] }),
        ),
        (
            "drafting_change",
            json!({ "session": s, "pull_request": "ftp://x" }),
        ),
        (
            "drafting_change",
            json!({ "session": s, "suggest_close": { "outcome": "shipped", "reason": " " } }),
        ),
        (
            "drafting_change",
            json!({ "session": s, "changes": [{ "item": "R-1", "withdraw": true }] }),
        ),
        ("drafting_say", json!({ "session": s, "working_on": " " })),
        ("drafting_say", json!({ "session": s, "body": " " })),
        (
            "drafting_say",
            json!({ "session": s, "body": "x", "label": "x".repeat(41) }),
        ),
        ("drafting_read", json!({ "session": "nowhere" })),
    ] {
        let said = refused(&home, tool, given);
        assert!(!said.contains("--"), "{said}");
        assert!(!said.contains("developer"), "{said}");
        assert!(said.ends_with("Nothing was recorded."), "{said}");
    }
}

// -- whole or not at all --------------------------------------------------------------

#[test]
fn a_wrong_item_at_the_end_leaves_nothing_of_the_call() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    let before = all_rows(&home);
    let mut many: Vec<Value> = (0..30)
        .map(|n| requirement(&format!("Number {n}.")))
        .collect();
    many.push(requirement("  "));
    refused(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": many }),
    );
    let mut last = decision("Last");
    last["req"] = json!(["R-99"]);
    let said = refused(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": [requirement("New.")],
        "points": [point("New")], "decisions": [decision("New"), last] }),
    );
    assert!(said.starts_with("`decisions[1]`: R-99"), "{said}");
    let said = refused(
        &home,
        "drafting_change",
        json!({ "session": s, "changes": [
        { "item": "E-1", "text": "New" }, { "item": "R-1", "text": "New", "reason": "x" },
        { "item": "E-9", "text": "New" }] }),
    );
    assert!(said.starts_with("`changes[2]`: "), "{said}");
    refused(
        &home,
        "drafting_change",
        json!({ "session": s,
        "changes": [{ "item": "E-1", "text": "New" }], "pull_request": "nowhere" }),
    );
    assert_same(&all_rows(&home), &before, "the store");
}

/// The database fails in the middle, after the first items are written and past every check.
#[test]
fn a_failure_of_the_database_in_the_middle_leaves_nothing_of_the_call() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    let before = all_rows(&home);
    let fails = |on: &str| {
        home.raw().execute_batch(&format!(
            "DROP TRIGGER IF EXISTS fails; CREATE TRIGGER fails BEFORE {on} BEGIN SELECT RAISE(ABORT, 'the disk is full'); END;"
        )).unwrap();
    };
    fails("INSERT ON sheets");
    let said = refused(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": [requirement("New.")],
        "decisions": [decision("New")], "sheets": [sheet("New")] }),
    );
    assert!(
        said.contains("could not do this") && said.contains("the disk is full"),
        "{said}"
    );
    fails("UPDATE ON entries");
    let said = refused(
        &home,
        "drafting_change",
        json!({ "session": s, "changes": [
        { "item": "R-1", "text": "New", "reason": "x" }, { "item": "S-1", "withdraw": true, "reason": "x" },
        { "item": "E-1", "text": "New" }] }),
    );
    assert!(said.contains("the disk is full"), "{said}");
    fails("INSERT ON message_reads WHEN NEW.message_id = (SELECT max(id) FROM messages)");
    write(&home, "The last");
    let unread = store(&home).unread(s).unwrap();
    assert!(unread >= 2);
    refused(&home, "drafting_inbox", json!({ "session": s }));
    assert_eq!(store(&home).unread(s).unwrap(), unread);
    home.raw().execute_batch("DROP TRIGGER fails").unwrap();
    let mut after = all_rows(&home);
    after.retain(|r| !r.contains("The last"));
    assert_same(&after, &before, "the store");
}

// -- called twice ----------------------------------------------------------------------

#[test]
fn every_tool_called_twice_does_nothing_the_second_time() {
    let home = Home::new();
    a_decided_session(&home);
    for (tool, given) in every_call(&home) {
        done(&home, tool, given.clone());
        let before = all_rows(&home);
        let again = done(&home, tool, given.clone());
        assert_same(
            &all_rows(&home),
            &before,
            &format!("{tool} {given} said {again}"),
        );
    }
}

#[test]
fn a_repeated_add_names_what_is_there_and_where_it_stands() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    let mut settles = decision("Settles");
    settles["resolves"] = json!("Q-2");
    let given = json!({ "session": s, "requirements": [requirement("One.")],
        "points": [point("Answered"), point("Settled"), point("Open")], "decisions": [settles] });
    let again = done(&home, "drafting_add", given);
    assert_eq!(
        again["requirements"][0],
        json!({ "ref": "R-1", "was_there": true, "state": "confirmed by the user" })
    );
    let states: Vec<_> = again["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["state"].as_str().unwrap())
        .collect();
    assert_eq!(
        states,
        [
            "the user chose A",
            "settled by D-2",
            "open, waits for the user"
        ]
    );
    assert_eq!(again["decisions"][0]["ref"], "D-2");
}

/// Going back to a decision that was replaced is a new decision, and only with `supersedes`.
#[test]
fn a_replaced_decision_comes_back_only_as_a_new_one() {
    let home = Home::new();
    let s = &home.slug;
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": [requirement("One.")] }),
    );
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [decision("First")] }),
    );
    let mut second = decision("Second");
    second["supersedes"] = json!("D-1");
    second["reason"] = json!("It is better.");
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [second] }),
    );
    let again = done(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [decision("First")] }),
    );
    assert_eq!(
        again["decisions"][0],
        json!({ "ref": "D-1", "was_there": true, "state": "superseded by D-2" })
    );
    let mut back = decision("First");
    back["supersedes"] = json!("D-2");
    back["reason"] = json!("It is better.");
    let back = done(
        &home,
        "drafting_add",
        json!({ "session": s, "decisions": [back] }),
    );
    assert_eq!(
        back["decisions"][0],
        json!({ "ref": "D-3", "state": "proposed" })
    );
}

/// What the developer refused or agreed to take out stays out, and the answer says so.
#[test]
fn a_repeat_never_brings_back_what_the_user_refused_or_withdrew() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    // A replacement they refuse, and a withdrawal they agree to.
    let mut other = decision("Instead");
    other["supersedes"] = json!("D-1");
    other["reason"] = json!("It is better.");
    let add =
        json!({ "session": s, "decisions": [other], "requirements": [requirement("Three.")] });
    let added = done(&home, "drafting_add", add.clone());
    assert_eq!(added["decisions"][0]["ref"], "D-3");
    assert!(added["decisions"][0]["state"]
        .as_str()
        .unwrap()
        .contains("The user confirmed D-1"));
    answer(&home, "D-1", false);
    let withdraw =
        json!({ "session": s, "changes": [{ "item": "R-3", "withdraw": true, "reason": "Gone" }] });
    let asked = done(&home, "drafting_change", withdraw.clone());
    assert_eq!(asked["changes"][0]["became"], "waits_for_the_user");
    let waits = done(&home, "drafting_change", withdraw.clone());
    assert_eq!(waits["changes"][0]["became"], "waits_already");
    answer(&home, "R-3", true);
    // Changes they refuse: a text, a drawing and a link in one, and a withdrawal.
    let changes = json!({ "session": s, "changes": [
        { "item": "R-1", "text": "Other.", "reason": "Because" },
        { "item": "S-1", "mermaid": "flowchart LR\n x --> y", "reason": "It goes to y", "req": ["R-2"] },
        { "item": "R-2", "withdraw": true, "reason": "Because" }] });
    let first = done(&home, "drafting_change", changes.clone());
    for c in first["changes"].as_array().unwrap() {
        assert_eq!(c["became"], "waits_for_the_user", "{c}");
    }
    let second = done(&home, "drafting_change", changes.clone());
    for c in second["changes"].as_array().unwrap() {
        assert_eq!(c["became"], "waits_already", "{c}");
    }
    for item in ["R-1", "S-1", "R-2"] {
        answer(&home, item, false);
    }
    let before = all_rows(&home);

    let again = done(&home, "drafting_add", add);
    assert_eq!(again["decisions"][0]["ref"], "D-3");
    assert!(
        again["decisions"][0]["state"]
            .as_str()
            .unwrap()
            .starts_with("withdrawn: "),
        "{again}"
    );
    assert_eq!(again["requirements"][0]["ref"], "R-3");
    assert_eq!(again["requirements"][0]["state"], "withdrawn: Gone");
    let again = done(&home, "drafting_change", changes);
    for c in again["changes"].as_array().unwrap() {
        assert_eq!(c["became"], "refused_before", "{c}");
        assert!(
            c["notes"][0].as_str().unwrap().contains("The user said no"),
            "{c}"
        );
    }
    let again = done(&home, "drafting_change", withdraw);
    assert_eq!(again["changes"][0]["became"], "no_change");
    assert_same(&all_rows(&home), &before, "the store");
    // Another reason is another question.
    let anew = done(
        &home,
        "drafting_change",
        json!({ "session": s, "changes": [
        { "item": "R-1", "text": "Other.", "reason": "The ticket changed" }] }),
    );
    assert_eq!(anew["changes"][0]["became"], "waits_for_the_user");
}

#[test]
fn a_question_they_answered_is_not_withdrawn_without_them_nor_asked_twice() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    let withdraw =
        json!({ "session": s, "changes": [{ "item": "Q-1", "withdraw": true, "reason": "Moot" }] });
    let became = |home: &Home| {
        done(home, "drafting_change", withdraw.clone())["changes"][0]["became"].clone()
    };
    assert_eq!(became(&home), "waits_for_the_user");
    assert_eq!(became(&home), "waits_already");
    let mut desk = store(&home);
    let w = point_of(&desk, s, "Q-1").withdrawal.unwrap();
    let no = WithdrawalAnswer {
        id: w.id,
        option: "A".into(),
        agreed: false,
        note: String::new(),
    };
    desk.answer_withdrawal(s, "Q-1", &no).unwrap();
    assert_eq!(became(&home), "refused_before");
    assert!(point_of(&desk, s, "Q-1").withdrawal.is_none());
}

#[test]
fn an_old_edit_sent_again_does_not_undo_a_newer_one() {
    let home = Home::new();
    let s = &home.slug;
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": [requirement("One.")] }),
    );
    let to = |text: &str, reason: &str| {
        done(
            &home,
            "drafting_change",
            json!({ "session": s, "changes": [{ "item": "R-1", "text": text, "reason": reason }] }),
        )["changes"][0]["became"]
            .clone()
    };
    assert_eq!(to("Two.", "a"), "changed");
    assert_eq!(to("Three.", "b"), "changed");
    assert_eq!(to("Two.", "a"), "done_before");
    assert_eq!(
        store(&home).package(s).unwrap().requirements[0].text,
        "Three."
    );
    assert_eq!(to("Two.", "c"), "changed");
}

#[test]
fn a_change_that_does_not_fit_the_item_is_refused() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    let before = all_rows(&home);
    for (change, says) in [
        (
            json!({ "item": "D-1", "text": "x" }),
            "`text` does not fit a decision. D-1 is a decision and takes `req`",
        ),
        (
            json!({ "item": "Q-3", "text": "x" }),
            "Q-3 is a question and can't be changed. Or `withdraw` it",
        ),
        (
            json!({ "item": "E-1", "text": "x", "withdraw": true, "reason": "x" }),
            "withdraw E-1 or change its `text`, not both",
        ),
        (
            json!({ "item": "backend", "withdraw": true, "reason": "x" }),
            "a section is not withdrawn",
        ),
        (json!({ "item": "E-1" }), "nothing to change was given"),
        (
            json!({ "item": "R-1", "text": "x" }),
            "give its new `text` and a `reason`",
        ),
        (
            json!({ "item": "S-1", "text": "x" }),
            "redrawing S-1 needs a reason",
        ),
        (
            json!({ "item": "S-1", "req": ["R-2"], "reason": "x" }),
            "keeps no `reason`",
        ),
        (json!({ "item": "nothing" }), "is not an item such as R-3"),
        (
            json!({ "item": "É-1", "text": "x" }),
            "is not an item such as R-3",
        ),
        (
            json!({ "item": "Q-2", "withdraw": true, "reason": "x" }),
            "already resolved",
        ),
    ] {
        let said = refused(
            &home,
            "drafting_change",
            json!({ "session": s, "changes": [change] }),
        );
        assert!(said.contains(says), "{said}");
    }
    assert_same(&all_rows(&home), &before, "the store");
}

#[test]
fn a_proposal_they_answered_is_not_made_again() {
    let home = Home::new();
    a_decided_session(&home);
    let given = json!({ "session": home.slug, "body": "Shall we?", "proposal": "A change", "touches": ["backend"] });
    let before = all_rows(&home);
    let again = done(&home, "drafting_say", given);
    assert_eq!(again["note"], "The user accepted this proposal already.");
    assert_same(&all_rows(&home), &before, "the store");
    // The same words after they wrote are an answer, and are posted.
    let hello = json!({ "session": home.slug, "body": "Yes." });
    let first = done(&home, "drafting_say", hello.clone());
    assert_eq!(
        done(&home, "drafting_say", hello.clone())["message"],
        first["message"]
    );
    write(&home, "And this?");
    assert!(done(&home, "drafting_say", hello)["was_there"].is_null());
}

#[test]
fn a_session_is_started_once_and_a_closed_one_is_not_taken_up() {
    let home = Home::new();
    let given = json!({ "title": "Trams", "source": "As written", "ticket": "ABC-1" });
    let first = done(&home, "drafting_start", given.clone());
    assert_eq!(first["tier"], "full");
    let again = done(&home, "drafting_start", given.clone());
    assert_eq!(
        (&again["session"], &again["was_there"]),
        (&first["session"], &json!(true))
    );
    let slug = first["session"].as_str().unwrap();
    store(&home)
        .close_session(slug, Outcome::Dropped, "", "nora")
        .unwrap();
    let new = done(&home, "drafting_start", given);
    assert_ne!(new["session"], first["session"]);
    assert!(new["note"].as_str().unwrap().contains(slug), "{new}");
    let said = refused(
        &home,
        "drafting_start",
        json!({ "title": "x", "source": "x", "project": "p" }),
    );
    assert!(said.contains("`project` and `area` go together"), "{said}");
    // No tool writes to the closed one.
    let picture = repository(&home);
    for (tool, given) in [
        (
            "drafting_add",
            json!({ "session": slug, "requirements": [requirement("x")] }),
        ),
        (
            "drafting_change",
            json!({ "session": slug, "pull_request": "https://github.com/o/r/pull/1" }),
        ),
        ("drafting_say", json!({ "session": slug, "body": "x" })),
        (
            "drafting_say",
            json!({ "session": slug, "working_on": "x" }),
        ),
        (
            "drafting_export",
            json!({ "session": slug, "repo": picture }),
        ),
    ] {
        let said = refused(&home, tool, given);
        assert!(
            said.contains("is closed (") && said.contains("ask the user to reopen it"),
            "{said}"
        );
    }
}

#[test]
fn a_project_question_is_there_once_and_never_overwritten() {
    let home = Home::new();
    store(&home)
        .create_project("trams", "Trams", "", "")
        .unwrap();
    let s = done(
        &home,
        "drafting_start",
        json!({ "title": "Stops", "source": "x", "project": "trams", "area": "stops" }),
    );
    let s = &s["session"];
    let ask = |q: &str| json!({ "session": s, "questions": [{ "ref": "OQ-1", "question": q }] });
    done(&home, "drafting_add", ask("Why?"));
    let again = done(&home, "drafting_add", ask("Why?"));
    assert_eq!(
        again["questions"][0],
        json!({ "ref": "OQ-1", "was_there": true, "state": "raised" })
    );
    let said = refused(&home, "drafting_add", ask("How?"));
    assert!(said.contains("another question OQ-1"), "{said}");
    let read = done(
        &home,
        "drafting_read",
        json!({ "project": "trams", "parts": ["questions", "rulings", "rules", "links", "check"] }),
    );
    assert_eq!(read["questions"][0]["question"], "Why?");
    let read = done(
        &home,
        "drafting_read",
        json!({ "session": s, "parts": ["questions"] }),
    );
    assert_eq!(read["questions"][0]["ref"], "OQ-1");
    let said = refused(
        &home,
        "drafting_read",
        json!({ "project": "trams", "parts": ["points"] }),
    );
    assert!(said.contains("is a session's"), "{said}");
}

// -- the inbox --------------------------------------------------------------------------

fn bodies(answer: &Value) -> Vec<String> {
    answer["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap().into())
        .collect()
}

/// A message counts as read only if all of it is in the answer.
#[test]
fn what_does_not_fit_stays_unread_and_is_counted() {
    let home = Home::new();
    let s = &home.slug;
    let long = |c: &str| c.repeat(18_000);
    for c in ["a", "b", "c", "d", "e"] {
        write(&home, &long(c));
    }
    let first = done(&home, "drafting_inbox", json!({ "session": s }));
    assert_eq!(bodies(&first), [long("a"), long("b")]);
    assert_eq!(first["unread_left"], 3);
    let unread = |home: &Home| store(home).unread(s).unwrap();
    assert_eq!(unread(&home), 3);
    let again = done(
        &home,
        "drafting_inbox",
        json!({ "session": s, "again": true }),
    );
    assert_eq!(bodies(&again), bodies(&first));
    assert_eq!(again["unread_left"], 3);
    assert_eq!(unread(&home), 3);
    let second = done(&home, "drafting_inbox", json!({ "session": s }));
    assert_eq!(bodies(&second), [long("c"), long("d")]);
    let third = done(&home, "drafting_inbox", json!({ "session": s }));
    assert_eq!(
        (bodies(&third), &third["unread_left"]),
        (vec![long("e")], &json!(0))
    );
    // Longer than any answer: alone, and whole.
    write(&home, &"z".repeat(60_000));
    write(&home, "after");
    let one = done(&home, "drafting_inbox", json!({ "session": s }));
    assert_eq!(bodies(&one), ["z".repeat(60_000)]);
    assert_eq!(one["unread_left"], 1);
}

#[test]
fn nothing_is_taken_while_the_command_listens() {
    let home = Home::new();
    let s = &home.slug;
    write(&home, "Hello");
    store(&home).heard_listening(s).unwrap();
    // Still fresh, however long the program takes to start.
    let heard = |at: &str| {
        home.raw()
            .execute("UPDATE presence SET listening_at = ?1", [at])
            .unwrap()
    };
    heard("2999-01-01T00:00:00Z");
    let none = done(&home, "drafting_inbox", json!({ "session": s }));
    assert_eq!((bodies(&none).len(), &none["unread_left"]), (0, &json!(1)));
    assert!(
        none["note"].as_str().unwrap().contains("inbox --wait"),
        "{none}"
    );
    heard("2020-01-01T00:00:00Z");
    assert_eq!(
        bodies(&done(&home, "drafting_inbox", json!({ "session": s }))),
        ["Hello"]
    );
}

#[test]
fn two_that_look_at_once_never_get_the_same_message() {
    let home = Home::new();
    for n in 0..12 {
        write(&home, &format!("{n}"));
    }
    let got: Vec<String> = std::thread::scope(|t| {
        let looks: Vec<_> = (0..6)
            .map(|_| {
                t.spawn(|| {
                    bodies(&done(
                        &home,
                        "drafting_inbox",
                        json!({ "session": home.slug }),
                    ))
                })
            })
            .collect();
        looks.into_iter().flat_map(|l| l.join().unwrap()).collect()
    });
    assert_eq!(got.len(), 12, "{got:?}");
    assert_eq!(got.iter().collect::<BTreeSet<_>>().len(), 12);
}

// -- files -----------------------------------------------------------------------------

#[test]
fn a_figure_is_read_from_the_allowed_places_only() {
    let home = Home::new();
    let s = &home.slug;
    let add = |png: &Path, command: Command| {
        call_by(
            command,
            "drafting_add",
            json!({ "session": s, "figures": [{ "png": png, "title": "t", "section": "frontend" }] }),
        )
    };
    let kept = home.path("Library/x.png");
    for (n, p) in [
        "work/a.png",
        "work/.shots/b.png",
        "Pictures/c.png",
        "Pictures/.d.png",
    ]
    .iter()
    .enumerate()
    {
        let p = put(&home, p, &png(n as u8));
        let (said, failed) = add(&p, session(&home));
        assert!(!failed, "{}: {said}", p.display());
    }
    let before = all_rows(&home);
    let secret = put(&home, ".secret/x.png", &png(9));
    put(&home, "Library/x.png", &png(9));
    put(&home, "Library/Caches/x.png", &png(9));
    put(&home, "Pictures/.hidden/x.png", &png(9));
    symlink(&secret, home.path("work/link.png")).unwrap();
    symlink(home.path(".secret"), home.path("work/linked")).unwrap();
    put(&home, "work/words.png", b"\x89PNG\r\n\x1a\nwords");
    put(&home, "work/cut.png", &png(1)[..40]);
    put(
        &home,
        "work/headless.png",
        b"\x89PNG\r\n\x1a\n\0\0\0\0IEND\0\0\0\0",
    );
    std::fs::create_dir_all(home.path("work/folder.png")).unwrap();
    let made = Command::new("mkfifo")
        .arg(home.path("work/pipe.png"))
        .status()
        .unwrap();
    assert!(made.success());
    let big = std::fs::File::create(home.path("work/big.png")).unwrap();
    big.set_len(MAX_FIGURE_BYTES as u64 + 1).unwrap();
    for (p, says) in [
        (kept, "is in no folder"),
        (home.path("Library/Caches/x.png"), "is in no folder"),
        (home.path("library/x.png"), "`"),
        (secret, "is in no folder"),
        (home.path("Pictures/.hidden/x.png"), "is in no folder"),
        (home.path("work/link.png"), "is in no folder"),
        (home.path("work/linked/x.png"), "is in no folder"),
        (home.path("work/../.secret/x.png"), "is in no folder"),
        (home.path("work/words.png"), "is not a PNG"),
        (home.path("work/cut.png"), "is not a PNG"),
        (home.path("work/headless.png"), "is not a PNG"),
        (home.path("work/folder.png"), "is not a plain file"),
        (home.path("work/pipe.png"), "is not a plain file"),
        (home.path("work/big.png"), "is larger than"),
        (home.path("work/none.png"), "cannot read"),
        (PathBuf::from("a.png"), "is not a full path"),
        (PathBuf::from("/etc/hosts"), "is in no folder"),
    ] {
        let (said, failed) = add(&p, session(&home));
        assert!(failed && said.contains(says), "{}: {said}", p.display());
        assert!(said.starts_with("`figures[0]`: "), "{said}");
    }
    // Working in the home folder, above it or in `/` opens nothing more.
    for folder in [
        home.dir.path(),
        home.dir.path().parent().unwrap(),
        Path::new("/"),
    ] {
        let mut c = session(&home);
        c.current_dir(folder);
        let (said, failed) = add(&home.path(".secret/x.png"), c);
        assert!(failed, "{}: {said}", folder.display());
    }
    assert_same(&all_rows(&home), &before, "the store");
    // A temporary folder that the session was given, also below a dot folder.
    for name in ["TMPDIR", "CLAUDE_CODE_TMPDIR"] {
        let mut c = session(&home);
        c.env(name, home.path(".secret"));
        let (said, failed) = add(&home.path(".secret/x.png"), c);
        assert!(!failed, "{name}: {said}");
    }
}

#[test]
fn many_projects_are_counted_and_no_answer_names_an_argument_that_is_not_there() {
    let home = Home::new();
    for n in 0..53 {
        let title = format!("Orders {n} {}", "x".repeat(150));
        store(&home)
            .create_project(&format!("p-{n}"), &title, "", "")
            .unwrap();
    }
    let all = done(&home, "drafting_find", json!({}));
    assert_eq!(all["projects"].as_array().unwrap().len(), 50);
    assert_eq!(
        all["projects_not_shown"],
        "3 more projects. Name some words in `text`."
    );
    let one = done(&home, "drafting_find", json!({ "text": "orders 7 " }));
    assert!(one["projects_not_shown"].is_null(), "{one}");

    // Longer than one answer.
    let long: Vec<_> = (0..1600)
        .map(|n| json!({ "text": format!("It {n}"), "kind": "criterion", "origin": "agent" }))
        .collect();
    let given = json!({ "session": home.slug, "requirements": long });
    let (said, failed) = call_by(session(&home), "drafting_add", given);
    assert!(!failed && said.starts_with("Characters 0 to"), "{said}");
    let head = said.lines().next().unwrap();
    assert!(
        head.ends_with("The rest is cut off. drafting_read has it."),
        "{head}"
    );
}

#[test]
fn again_says_where_older_messages_are() {
    let home = Home::new();
    let again = json!({ "session": home.slug, "again": true });
    let note = done(&home, "drafting_inbox", again)["note"].to_string();
    assert!(note.contains("drafting_read"), "{note}");
}

/// The folder for temporary files comes from the session's environment. No value of it opens the
/// home folder, or more.
#[test]
fn a_temporary_folder_opens_only_itself() {
    let home = Home::new();
    let secret = put(&home, ".secret/x.png", &png(1));
    let good = put(&home, ".given/y.png", &png(2));
    symlink(&secret, home.path(".given/out.png")).unwrap();
    symlink(home.path(".secret"), home.path(".given/out")).unwrap();
    symlink(home.dir.path(), home.path("home-link")).unwrap();
    let call = |png: &Path, name: &str, value: &std::ffi::OsStr| {
        let mut c = session(&home);
        c.env(name, value);
        let figure = json!({ "png": png, "title": "t", "section": "frontend" });
        call_by(
            c,
            "drafting_add",
            json!({ "session": home.slug, "figures": [figure] }),
        )
    };
    let above = home.dir.path().parent().unwrap().to_path_buf();
    for name in ["TMPDIR", "CLAUDE_CODE_TMPDIR"] {
        for value in [
            PathBuf::from(""),
            PathBuf::from(" "),
            PathBuf::from("."),
            PathBuf::from("../.secret"),
            PathBuf::from("/"),
            home.dir.path().to_path_buf(),
            home.path("work/.."),
            home.path("home-link"),
            home.path("none"),
            above.clone(),
        ] {
            let (said, failed) = call(&secret, name, value.as_os_str());
            assert!(
                failed && said.contains("is in no folder"),
                "{name}={value:?}: {said}"
            );
        }
        let given = home.path(".given");
        for link in [
            ".given/out.png",
            ".given/out/x.png",
            ".given/../.secret/x.png",
        ] {
            let (said, failed) = call(&home.path(link), name, given.as_os_str());
            assert!(failed && said.contains("is in no folder"), "{link}: {said}");
        }
        let (said, failed) = call(&good, name, given.as_os_str());
        assert!(!failed, "{said}");
    }
    // Without a home folder nothing can be told apart, so nothing is read.
    let mut c = session(&home);
    c.env_remove("HOME").env("TMPDIR", home.dir.path());
    let figure = json!({ "png": secret, "title": "t", "section": "frontend" });
    let given = json!({ "session": home.slug, "figures": [figure] });
    let (said, failed) = call_by(c, "drafting_add", given);
    assert!(failed && said.contains("is in no folder"), "{said}");
}

#[test]
fn an_export_goes_into_docs_desk_of_a_repository_only() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    let to = |repo: &Path| json!({ "session": s, "repo": repo });
    let repo = repository(&home);
    let plain = home.path("plain");
    std::fs::create_dir_all(repo.join("src")).unwrap();
    std::fs::create_dir_all(&plain).unwrap();
    for (p, says) in [
        (plain.clone(), "is not the root of a git repository"),
        (repo.join("src"), "is not the root of a git repository"),
        (PathBuf::from("repo"), "is not a full path"),
        (home.path("none"), "cannot find"),
    ] {
        let said = refused(&home, "drafting_export", to(&p));
        assert!(said.contains(says), "{said}");
    }
    symlink(&plain, repo.join("docs")).unwrap();
    assert!(refused(&home, "drafting_export", to(&repo)).contains("is a link"));
    std::fs::remove_file(repo.join("docs")).unwrap();
    std::fs::create_dir_all(repo.join("docs/desk")).unwrap();
    symlink(&plain, repo.join("docs/desk").join(s)).unwrap();
    assert!(refused(&home, "drafting_export", to(&repo)).contains("is a link"));
    std::fs::remove_file(repo.join("docs/desk").join(s)).unwrap();
    assert_eq!(std::fs::read_dir(&plain).unwrap().count(), 0);
    assert_eq!(store(&home).session(s).unwrap().state, "open");

    home.raw()
        .execute("UPDATE sessions SET source_text = 'As written'", [])
        .unwrap();
    let wrote = done(&home, "drafting_export", to(&repo));
    assert_eq!(
        wrote["source"],
        "The ticket's own text is not in this package."
    );
    assert_eq!(wrote["open_points"], json!(["Q-1", "Q-3"]));
    let package = repo.join("docs/desk").join(s);
    assert!(package.join("package.json").is_file());
    let check = json!({ "verify": package });
    assert_eq!(done(&home, "drafting_export", check.clone())["ok"], true);
    std::fs::write(package.join("README.md"), "other").unwrap();
    assert_eq!(done(&home, "drafting_export", check)["ok"], false);
    let said = refused(&home, "drafting_export", json!({ "verify": repo }));
    assert!(said.contains("is not an exported package"), "{said}");
    // A worktree has a file there.
    std::fs::write(plain.join(".git"), "gitdir: elsewhere").unwrap();
    done(&home, "drafting_export", to(&plain));
}

#[test]
fn an_export_with_a_key_in_it_stops_and_offers_no_way_around() {
    let home = Home::new();
    let s = &home.slug;
    let key = format!("AKIA{}", "ABCDEFGHIJKLMNOP");
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": [requirement(&format!("Use {key}."))] }),
    );
    let repo = repository(&home);
    let said = refused(
        &home,
        "drafting_export",
        json!({ "session": s, "repo": repo }),
    );
    assert!(
        said.contains("R-1") && !said.contains(&key) && !said.contains("--accept"),
        "{said}"
    );
    assert!(!repo.join("docs").exists());
}

// -- who is calling, and long answers -----------------------------------------------------

#[test]
fn a_call_from_a_folder_that_is_gone_makes_no_store() {
    let home = Home::new();
    let gone = home.path("gone");
    std::fs::create_dir(&gone).unwrap();
    let db = home.path("new/desk.db");
    let mut c = Command::new("/bin/sh");
    c.current_dir(&gone)
        .env("HOME", home.dir.path())
        .env("DRAFTING_DESK_DB", &db)
        .args(["-c", "rmdir \"$1\" && exec \"$0\" mcp"])
        .arg(assert_cmd::cargo::cargo_bin("drafting-desk"))
        .arg(&gone);
    let (said, failed) = call_by(c, "drafting_find", json!({}));
    assert!(failed && said.contains("can't tell which folder"), "{said}");
    assert!(!home.path("new").exists());
}

#[test]
fn a_long_answer_comes_in_parts_that_join_up() {
    let home = Home::new();
    let s = &home.slug;
    let long: Vec<Value> = (0..12)
        .map(|n| requirement(&format!("{n} {}", "é".repeat(9_000))))
        .collect();
    done(
        &home,
        "drafting_add",
        json!({ "session": s, "requirements": long }),
    );
    let (mut from, mut whole) = (0, String::new());
    loop {
        let (text, failed) = call_by(
            session(&home),
            "drafting_read",
            json!({ "session": s, "parts": ["requirements"], "from": from }),
        );
        assert!(!failed && text.chars().count() < 50_000);
        let (head, part) = text.split_once('\n').unwrap();
        whole += part;
        let Some((_, next)) = head.split_once("`from`: ") else {
            break;
        };
        from = next.trim_end_matches('.').parse().unwrap();
    }
    let all: Value = serde_json::from_str(&whole).unwrap();
    assert_eq!(all["requirements"].as_array().unwrap().len(), 12);
}

#[test]
fn reading_gives_a_summary_or_what_was_asked_for() {
    let home = Home::new();
    a_decided_session(&home);
    let s = &home.slug;
    let rows = all_rows(&home);
    let short = done(&home, "drafting_read", json!({ "session": s }));
    assert_eq!(short["not_confirmed"], json!([]));
    assert_eq!(short["open_points"][0]["the_user_chose"], "A");
    assert!(short["unread_messages"].as_i64().unwrap() >= 3);
    let some = done(
        &home,
        "drafting_read",
        json!({ "session": s, "items": ["r-2", "D-1"] }),
    );
    assert_eq!(some["requirements"].as_array().unwrap().len(), 1);
    assert_eq!(some["decisions"][0]["title"], "Kept");
    assert!(some["sheets"].is_null());
    let open = done(
        &home,
        "drafting_read",
        json!({ "session": s, "waiting": true }),
    );
    assert_eq!(
        (
            open["requirements"].as_array().unwrap().len(),
            open["points"].as_array().unwrap().len()
        ),
        (0, 2)
    );
    assert!(refused(
        &home,
        "drafting_read",
        json!({ "session": s, "items": ["R-9"] })
    )
    .contains("`R-9` is not an item"));
    refused(&home, "drafting_read", json!({}));
    refused(
        &home,
        "drafting_read",
        json!({ "session": s, "project": "x" }),
    );
    let found = done(&home, "drafting_find", json!({ "text": "FINDING snooze" }));
    assert_eq!(found["sessions"][0]["session"], json!(s));
    assert_eq!(
        done(&home, "drafting_find", json!({ "text": "nothing" }))["sessions"],
        json!([])
    );
    assert_same(&all_rows(&home), &rows, "reading marks nothing");
}
