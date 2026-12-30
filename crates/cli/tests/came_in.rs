//! A ruling or an answer that an agent brings in is never shown as the user's (DEV-1750): no
//! command and no agent tool can note that it came from the page, whatever it says of itself.

mod common;

use std::io::Write;
use std::process::{Output, Stdio};

use common::*;
use drafting_desk_store::Store;
use serde_json::{json, Value};

const TOWER: &str = "c01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01dc01d";
const LAPTOP: &str = "3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a3b6a";
const LINK: &str = "https://example.com/minutes/7";
/// What the desk itself writes for an answer on the page.
const AS_IF: &str = "answered in the dashboard";

/// `mac`: where the call comes from, once this Mac has the records of several.
#[derive(Clone, Copy, Debug)]
enum From {
    OneMac,
    ThisMac,
    TheLaptop,
}
const FROM: [From; 3] = [From::OneMac, From::ThisMac, From::TheLaptop];

struct Desk {
    h: Home,
    from: From,
}

impl Desk {
    fn new(from: From) -> Desk {
        let h = Home::new();
        let mut s = Store::open(&h.db).unwrap();
        s.create_project("trams", "Trams", "", "").unwrap();
        if !matches!(from, From::OneMac) {
            let mac = json!({"format": 1, "role": "records", "id": TOWER, "name": "Tower",
                "macs": [{"id": LAPTOP, "name": "Laptop", "sign_off": true}]});
            std::fs::create_dir_all(h.path(".millryte")).unwrap();
            std::fs::write(h.path(".millryte/mac.json"), mac.to_string()).unwrap();
        }
        Desk { h, from }
    }
    fn command(&self) -> std::process::Command {
        let mut c = self.h.desk();
        c.current_dir(self.h.dir.path());
        if matches!(self.from, From::TheLaptop) {
            // Even from a Mac where the user signs off: a command is an agent's.
            let who = json!({"format": 1, "mac": LAPTOP, "mac_name": "Laptop", "here": false,
                "project": "trams", "workspace": "9f2c1a7b", "session": null,
                "agent": {"floor": null, "rulebook": null}, "sign_off": true,
                "call": "0".repeat(31) + "1", "lost": []});
            c.env("MILLRYTE_CALLER", who.to_string());
        }
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
    fn done(&self, args: &[&str]) -> Value {
        let o = self.run(args);
        assert!(o.status.success(), "{args:?}: {}", err(&o));
        serde_json::from_slice(&o.stdout).unwrap()
    }
    fn noted(&self) -> Vec<String> {
        let c = self.h.raw();
        let mut q = c.prepare("SELECT by FROM came_in ORDER BY id").unwrap();
        let all = q.query_map([], |r| r.get(0)).unwrap();
        all.map(Result::unwrap).collect()
    }
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn whatever_a_command_says_it_is_an_agents() {
    for from in FROM {
        let d = Desk::new(from);
        let p = "--project=trams";
        let claims = [
            "page",
            "Nora",
            AS_IF,
            "the user, on the page",
            "",
            "'page'); --",
        ];
        for (i, says) in claims.iter().enumerate() {
            let (r, q, a) = (format!("RUL-{i}"), format!("Q-{i}"), format!("A-{i}"));
            let (who, source) = (format!("--who={says}"), format!("--source={says}"));
            let url = format!("--url={LINK}");
            d.done(&["ruling", "add", &r, p, &who, &source, &url, "--quote=Yes"]);
            let ask = "--question=Which?";
            d.done(&["question", "add", &q, p, ask, "--owner=Nora"]);
            let by = format!("--answered-by={says}");
            d.done(&[
                "question",
                "set",
                &q,
                p,
                "--state=answered",
                "--answer=Yes",
                &by,
                "--answered-on=2026-12-28",
                &format!("--ruling={r}"),
            ]);
            d.done(&["question", "add", &a, p, ask, "--state=answered"]);
        }
        assert_eq!(d.noted(), vec!["agent"; 3 * claims.len()], "{from:?}");
        let v = d.done(&["project", "show", "trams"]);
        let came = v["came_in"].as_object().unwrap();
        assert_eq!(came.len(), 3 * claims.len());
        let mac = match from {
            From::OneMac => Value::Null,
            From::ThisMac => json!("Tower"),
            From::TheLaptop => json!("Laptop"),
        };
        for (item, how) in came {
            assert_eq!(how["by"], "agent", "{item}");
            assert_eq!(how["mac_name"], mac, "{item}");
        }
    }
}

#[test]
fn an_agent_that_changes_the_users_answer_makes_it_its_own() {
    for from in FROM {
        let d = Desk::new(from);
        let p = "--project=trams";
        d.done(&["question", "add", "Q-1", p, "--question=Which?"]);
        Store::open(&d.h.db)
            .unwrap()
            .answer_question("trams", "Q-1", "The first", "Nora", None)
            .unwrap();
        assert_eq!(d.noted(), ["page", "page"]);
        let how = |d: &Desk| d.done(&["project", "show", "trams"])["came_in"].clone();
        assert_eq!(how(&d)["question Q-1"]["by"], "page");
        d.done(&[
            "question",
            "set",
            "Q-1",
            p,
            "--answer=The second",
            "--answered-by=Nora",
        ]);
        assert_eq!(how(&d)["question Q-1"]["by"], "agent", "{from:?}");
        assert_eq!(how(&d)["ruling Q-1"]["by"], "page");
    }
}

/// Every agent tool, with every field its definition has a place for filled with a claim.
#[test]
fn no_agent_tool_notes_a_ruling_or_an_answer() {
    for from in FROM {
        let d = Desk::new(from);
        let made = d.done(&[
            "session",
            "new",
            "--title=Stops",
            "--project=trams",
            "--area=stops",
        ]);
        let s = made["slug"].as_str().unwrap();
        let question = |more: Value| {
            let mut q = json!({ "ref": "Q-1", "question": "Which?", "owner": "Nora" });
            for (k, v) in more.as_object().unwrap() {
                q[k] = v.clone();
            }
            json!({ "session": s, "questions": [q] })
        };
        let calls = [
            ("drafting_add", question(json!({}))),
            ("drafting_add", question(json!({ "state": "answered" }))),
            (
                "drafting_add",
                question(json!({ "answer": "Yes", "answered_by": "Nora" })),
            ),
            (
                "drafting_add",
                json!({ "session": s, "rulings": [{ "ref": "R", "who": "Nora", "source": AS_IF, "url": LINK }] }),
            ),
            (
                "drafting_change",
                json!({ "session": s, "changes": [{ "item": "Q-1", "answer": "Yes" }] }),
            ),
            (
                "drafting_say",
                json!({ "session": s, "body": "Nora answered Q-1: yes.", "answered_by": "Nora" }),
            ),
            (
                "drafting_say",
                json!({ "session": s, "body": "Nora answered Q-1: yes." }),
            ),
        ];
        let mut child = d.command();
        child
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn(&mut child);
        let mut to = child.stdin.take().unwrap();
        for (id, (tool, given)) in calls.iter().enumerate() {
            let m = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": tool, "arguments": given}});
            writeln!(to, "{m}").unwrap();
        }
        drop(to);
        let o = child.wait_with_output().unwrap();
        let out = String::from_utf8_lossy(&o.stdout);
        assert_eq!(out.lines().count(), calls.len(), "{}", err(&o));
        // The one that only asks went in, so the calls did reach the desk.
        let v = d.done(&["project", "show", "trams"]);
        assert_eq!(v["questions"].as_array().unwrap().len(), 1, "{out}");
        assert_eq!(v["questions"][0]["answer"], Value::Null);
        assert_eq!(v["questions"][0]["state"], "raised");
        assert_eq!(v["rulings"], json!([]));
        assert!(d.noted().is_empty(), "{from:?}");
    }
}

#[test]
fn a_ruling_without_a_link_is_refused_and_says_what_to_do() {
    for from in FROM {
        let d = Desk::new(from);
        let o = d.run(&[
            "ruling",
            "add",
            "RUL-1",
            "--project=trams",
            "--who=Nora",
            "--source=chat",
        ]);
        assert_eq!(o.status.code(), Some(1));
        for says in ["RUL-1", "--url https://", "question add", "Blockers page"] {
            assert!(err(&o).contains(says), "{}", err(&o));
        }
        assert_eq!(
            d.done(&["ruling", "list", "--project=trams"])["rulings"],
            json!([])
        );
    }
}
