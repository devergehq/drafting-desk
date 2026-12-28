//! Pages of joined Macs, over real HTTP, with the header the Millryte app sets. Every change is
//! asked for from a Mac without the right to sign off, and from one with it.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc;

use drafting_desk_server::{serve, Config};
use drafting_desk_store::*;
use serde_json::{json, Value};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

struct Desk {
    addr: SocketAddr,
    dir: tempfile::TempDir,
    slug: String,
    cookie: String,
}

fn records(role: &str) -> String {
    json!({"format": 1, "role": role, "id": "c".repeat(64), "name": "Tower",
        "records": {"id": "d".repeat(64), "name": "Attic"}, "macs": []})
    .to_string()
}

impl Desk {
    /// `mac_json`: whether this Mac has the records of several.
    fn new(mac_json: bool) -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("desk.db");
        let mut s = Store::open(&db).unwrap();
        s.create_project("bakery", "Bakery", "", "").unwrap();
        let slug = s
            .create_session(NewSession {
                title: "Oven times".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Full,
                area: None,
            })
            .unwrap()
            .slug;
        let r = NewRequirement {
            kind: RequirementKind::Story,
            origin: Origin::Agent,
            source_quote: None,
            text: "Bread at seven".into(),
            spec: None,
        };
        s.add_requirement(&slug, r).unwrap();
        s.agent_says(
            &slug,
            AgentMessage {
                section: "board".into(),
                reference: None,
                body: "One is not enough.".into(),
                proposal: Some(Proposal {
                    title: "Two ovens".into(),
                    touches: vec![],
                }),
                label: None,
            },
        )
        .unwrap();
        let file = dir.path().join("mac.json");
        if mac_json {
            std::fs::write(&file, records("records")).unwrap();
        }
        let (tx, rx) = mpsc::channel();
        let cfg = Config {
            db,
            port: 0,
            hostname: None,
            token: TOKEN.into(),
            developer: "developer".into(),
            mac_file: Some(file),
        };
        std::thread::spawn(move || serve(cfg, |addr| tx.send(addr).unwrap()).unwrap());
        let mut d = Desk {
            addr: rx.recv().unwrap(),
            dir,
            slug,
            cookie: String::new(),
        };
        // Signing in is free from every Mac.
        let r = d.post(
            Some(&laptop(false)),
            "/api/auth",
            &json!({ "token": TOKEN }).to_string(),
        );
        assert_eq!(r.0, 200, "{}", r.1);
        let set = r.2.lines().find_map(|l| {
            l.to_lowercase()
                .starts_with("set-cookie:")
                .then(|| l[11..].trim().to_string())
        });
        d.cookie = set.unwrap().split(';').next().unwrap().to_string();
        d
    }
    fn db(&self) -> PathBuf {
        self.dir.path().join("desk.db")
    }
    fn ask(&self, method: &str, path: &str, headers: &str, body: &str) -> (u16, Value, String) {
        let mut s = TcpStream::connect(self.addr).unwrap();
        let at = format!("127.0.0.1:{}", self.addr.port());
        send(&mut s, &format!("{method} {path} HTTP/1.1\r\nHost: {at}\r\nOrigin: http://{at}\r\nContent-Type: application/json\r\nConnection: close\r\nCookie: {}\r\nContent-Length: {}\r\n{headers}\r\n{body}", self.cookie, body.len()));
        let mut raw = String::new();
        s.read_to_string(&mut raw).unwrap();
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            head.to_string(),
        )
    }
    fn post(&self, who: Option<&Value>, path: &str, body: &str) -> (u16, Value, String) {
        self.ask("POST", path, &header(who), body)
    }
    /// Everything that is stored, but who is known.
    fn rows(&self) -> Vec<(&'static str, i64)> {
        let mut all = Store::open(&self.db()).unwrap().counts().unwrap();
        let c = rusqlite::Connection::open(self.db()).unwrap();
        for t in ["session_events", "questions", "rulings", "written"] {
            let sql = format!("SELECT count(*) FROM {t}");
            all.push((t, c.query_row(&sql, [], |r| r.get(0)).unwrap()));
        }
        all
    }
}

/// All at once. A request can be refused before its end has arrived, and what arrives after the
/// server has closed would take the answer away.
fn send(s: &mut TcpStream, request: &str) {
    s.write_all(request.as_bytes()).unwrap();
}

fn header(who: Option<&Value>) -> String {
    who.map(|w| format!("Millryte-Caller: {w}\r\n"))
        .unwrap_or_default()
}

fn laptop(sign_off: bool) -> Value {
    json!({"format": 1, "mac": "3".repeat(64), "mac_name": "Laptop", "here": false,
        "project": null, "workspace": null, "session": null, "agent": {"floor": null, "rulebook": null},
        "sign_off": sign_off, "call": "a".repeat(32), "lost": []})
}

/// The lines of the agreement's list for this tool's pages: whether each is free, and its path.
fn listed() -> Vec<(bool, String)> {
    include_str!("../../cli/tests/agreement-lists.txt")
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w[2] == "POST").then(|| (w[0] == "free", w[3].to_string()))
        })
        .collect()
}

#[test]
fn every_route_that_changes_something_is_on_the_list_of_the_agreement() {
    let source = include_str!("../src/lib.rs");
    let from = source.find("Router::new()").unwrap();
    let routes = &source[from..from + source[from..].find(".fallback(").unwrap()];
    let mut mine: Vec<String> = routes
        .split(".route(")
        .skip(1)
        .filter(|r| !r.contains("get("))
        .map(|r| r.split('"').nth(1).unwrap().to_string())
        .collect();
    let mut theirs: Vec<String> = listed().into_iter().map(|(_, p)| p).collect();
    mine.sort();
    theirs.sort();
    assert_eq!(mine, theirs);
}

#[test]
fn every_decision_is_refused_from_a_mac_without_the_right_and_only_those() {
    let d = Desk::new(true);
    let mut free = 0;
    for (is_free, path) in listed() {
        let path = path
            .replace("/projects/{slug}", "/projects/bakery")
            .replace("{slug}", &d.slug)
            .replace("{id}", "1")
            .replace("{reference}", "Q-1");
        if is_free {
            free += 1;
            continue;
        }
        let before = d.rows();
        // The second one leaves the right out, which counts as not having it.
        let mut left_out = laptop(false);
        left_out.as_object_mut().unwrap().remove("sign_off");
        for who in [laptop(false), left_out] {
            let (status, said, _) = d.post(Some(&who), &path, "{}");
            assert_eq!(status, 403, "{path}: {said}");
            let why = said["error"].as_str().unwrap();
            assert!(
                why.contains("Laptop may not") && why.contains("Millryte on Tower"),
                "{why}"
            );
        }
        assert_eq!(d.rows(), before, "{path}");
        let (status, said, _) = d.post(Some(&laptop(true)), &path, "{}");
        assert!(
            ![401, 403, 404, 405].contains(&status)
                || said["error"]
                    .as_str()
                    .is_some_and(|e| e.starts_with("not found")),
            "{path}: {status} {said}"
        );
        // The right is no sign-in.
        if d.cookie.is_empty() {
            unreachable!()
        }
        let stranger = format!("{}Cookie: none=1\r\n", header(Some(&laptop(true))));
        let mut s = TcpStream::connect(d.addr).unwrap();
        let at = format!("127.0.0.1:{}", d.addr.port());
        send(&mut s, &format!("POST {path} HTTP/1.1\r\nHost: {at}\r\nOrigin: http://{at}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: 2\r\n{stranger}\r\n{{}}"));
        let mut raw = String::new();
        s.read_to_string(&mut raw).unwrap();
        assert!(raw.starts_with("HTTP/1.1 401"), "{path}: {raw}");
        // Reopen, if that closed it.
        d.post(None, &format!("/api/sessions/{}/reopen", d.slug), "{}");
    }
    assert_eq!(free, 4);
}

#[test]
fn what_the_right_allows_is_done() {
    let d = Desk::new(true);
    let hash = Store::open(&d.db())
        .unwrap()
        .package(&d.slug)
        .unwrap()
        .requirements[0]
        .content_hash
        .clone();
    let at = |rest: &str| format!("/api/sessions/{}/{rest}", d.slug);
    let items = json!({"items": [{"ref": "R-1", "hash": hash}]}).to_string();
    assert_eq!(d.post(Some(&laptop(false)), &at("confirm"), &items).0, 403);
    assert_eq!(
        d.post(Some(&laptop(true)), &at("confirm"), &items).1["confirmed"],
        json!(["R-1"])
    );
    let accept = json!({"verdict": "accept"}).to_string();
    assert_eq!(
        d.post(Some(&laptop(false)), &at("messages/1/reply"), &accept)
            .0,
        403
    );
    assert_eq!(
        d.post(Some(&laptop(true)), &at("messages/1/reply"), &accept)
            .0,
        200
    );
    let close = json!({"outcome": "shipped", "note": ""}).to_string();
    assert_eq!(d.post(Some(&laptop(false)), &at("close"), &close).0, 403);
    assert_eq!(d.post(None, &at("close"), &close).0, 200);
    assert_eq!(d.post(Some(&laptop(false)), &at("reopen"), "{}").0, 403);
    assert_eq!(d.post(Some(&laptop(true)), &at("reopen"), "{}").0, 200);
}

/// Only this route notes that the user gave it, with and without several Macs.
#[test]
fn an_answer_on_the_page_is_noted_as_the_users() {
    for joined in [false, true] {
        let d = Desk::new(joined);
        let who = joined.then(|| laptop(true));
        let q = project::Question {
            reference: "Q-1".into(),
            question: "Which?".into(),
            owner: "developer".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec![],
        };
        let mut s = Store::open(&d.db()).unwrap();
        s.add_question("bakery", q).unwrap();
        let at = "/api/projects/bakery/questions/Q-1/answer";
        let answer = json!({"answer": "The first", "question": "Which?", "keys": []}).to_string();
        if joined {
            assert_eq!(d.post(Some(&laptop(false)), at, &answer).0, 403);
            assert!(s.project_view("bakery").unwrap().came_in.is_empty());
        }
        assert_eq!(d.post(who.as_ref(), at, &answer).0, 200);
        let v = d
            .ask("GET", "/api/projects/bakery", &header(who.as_ref()), "")
            .1;
        for item in ["question Q-1", "ruling Q-1"] {
            let how = &v["came_in"][item];
            assert_eq!(how["by"], "page", "{v}");
            let mac = if joined { json!("Laptop") } else { Value::Null };
            assert_eq!(how["mac_name"], mac);
        }
    }
}

#[test]
fn a_message_is_free_and_no_approval_and_an_answer_that_stands_is_a_decision() {
    let d = Desk::new(true);
    let path = format!("/api/sessions/{}/messages", d.slug);
    let no = laptop(false);
    for stands in ["true", "null", "1", "\"no\""] {
        let body = format!(r#"{{"section":"board","body":"Not yet","stands":{stands}}}"#);
        assert_eq!(d.post(Some(&no), &path, &body).0, 403, "{stands}");
    }
    for body in ["[]", "x", r#"{"body":"x","stands":false,"stands":true}"#] {
        assert_eq!(d.post(Some(&no), &path, body).0, 400, "{body}");
    }
    let yes = r#"{"section":"board","body":"Yes, do it","stands":false}"#;
    assert_eq!(d.post(Some(&no), &path, yes).0, 200);
    assert_eq!(d.post(None, &path, yes).0, 200);
    let raise =
        json!({"area": "", "question": "Which flour?", "owner": "", "keys": []}).to_string();
    assert_ne!(
        d.post(Some(&no), "/api/projects/bakery/questions", &raise)
            .0,
        403
    );
    let desk = d
        .ask("GET", &format!("/api/sessions/{}/desk", d.slug), "", "")
        .1;
    let m = desk["messages"].as_array().unwrap();
    assert_eq!(m.len(), 3);
    assert_eq!(
        (&m[1]["mac_name"], &m[1]["approval"]),
        (&json!("Laptop"), &json!(false))
    );
    assert_eq!(
        (&m[2]["mac_name"], m[2].get("approval")),
        (&json!("Tower"), None)
    );
}

#[test]
fn a_page_learns_whether_it_may_decide() {
    let d = Desk::new(true);
    let who = |w: Option<&Value>| d.ask("GET", "/api/whoami", &header(w), "").1;
    let v = who(Some(&laptop(false)));
    assert_eq!(v["developer"], true);
    assert!(
        v["no_sign_off"]
            .as_str()
            .unwrap()
            .contains("Laptop may not"),
        "{v}"
    );
    for w in [Some(&laptop(true)), None] {
        assert!(who(w).get("no_sign_off").is_none());
    }
}

#[test]
fn a_header_that_is_not_understood_is_refused_for_every_request() {
    let d = Desk::new(true);
    let good = header(Some(&laptop(true)));
    let before = d.rows();
    for bad in [
        "Millryte-Caller: {\r\n",
        "Millryte-Caller:\r\n",
        "millryte-caller: {\"format\":2}\r\n",
        &format!("{good}{good}"),
    ] {
        assert_eq!(d.ask("GET", "/api/sessions", bad, "").0, 400, "{bad}");
        let path = format!("/api/sessions/{}/messages", d.slug);
        assert_eq!(d.ask("POST", &path, bad, r#"{"body":"x"}"#).0, 400, "{bad}");
    }
    assert_eq!(d.rows(), before);
    // A name outside ASCII arrives as the app writes it.
    let named = good.replace("Laptop", "K\\u00fcche");
    let path = format!("/api/sessions/{}/messages", d.slug);
    assert_eq!(d.ask("POST", &path, &named, r#"{"body":"x"}"#).0, 200);
    let desk = d
        .ask("GET", &format!("/api/sessions/{}/desk", d.slug), "", "")
        .1;
    assert_eq!(desk["messages"][1]["mac_name"], "Küche");
}

#[test]
fn the_role_of_this_mac_is_read_for_each_request() {
    let d = Desk::new(true);
    let list = || d.ask("GET", "/api/sessions", "", "").0;
    assert_eq!(list(), 200);
    let file = d.dir.path().join("mac.json");
    for text in [records("joined"), "{".into(), records("new")] {
        std::fs::write(&file, text).unwrap();
        assert_eq!(list(), 503);
    }
    std::fs::remove_file(&file).unwrap();
    assert_eq!(list(), 200);
}

#[test]
fn without_a_mac_json_the_page_gets_nothing_new_and_nothing_is_noted() {
    let d = Desk::new(false);
    // The sign-in of the helper came from the laptop. Everything else is as on a single Mac.
    let path = format!("/api/sessions/{}/messages", d.slug);
    assert_eq!(
        d.post(None, &path, r#"{"body":"Good","stands":true}"#).0,
        200
    );
    let get = |p: &str| d.ask("GET", p, "", "").1;
    assert!(get("/health").get("old_rows_mac").is_none());
    assert!(get("/api/whoami").get("no_sign_off").is_none());
    assert!(get(&format!("/api/sessions/{}", d.slug))
        .get("writers")
        .is_none());
    let desk = get(&format!("/api/sessions/{}/desk", d.slug));
    assert!(desk["messages"][1].get("mac_name").is_none());
    assert_eq!(d.rows().last(), Some(&("written", 0)));
}

#[test]
fn a_header_is_held_against_mac_json() {
    let d = Desk::new(true);
    let path = format!("/api/sessions/{}/messages", d.slug);
    let before = d.rows();
    let post = |here: bool, mac: char| {
        let mut who = laptop(true);
        who["here"] = json!(here);
        who["mac"] = json!(mac.to_string().repeat(64));
        d.post(Some(&who), &path, r#"{"body":"x"}"#).0
    };
    assert_eq!((post(true, '3'), post(false, 'c')), (400, 400));
    assert_eq!(d.rows(), before);
    assert_eq!((post(true, 'c'), post(false, '3')), (200, 200));
}
