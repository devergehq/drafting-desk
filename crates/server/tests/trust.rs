//! The trust boundary, tested over real HTTP the way an agent's `curl` would hit it.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc;

use drafting_desk_server::{serve, Config, COOKIE};
use drafting_desk_store::*;

const NAME: &str = "app.example.local";
const TOKEN: &str = "0123456789abcdef0123456789abcdef";

struct Fixture {
    addr: SocketAddr,
    db: std::path::PathBuf,
    slug: String,
    _dir: tempfile::TempDir,
}

fn start() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let slug = {
        let mut s = Store::open(&db).unwrap();
        let slug = s
            .create_session(NewSession {
                title: "Snooze a finding".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Lite,
                area: None,
            })
            .unwrap()
            .slug;
        s.add_requirement(
            &slug,
            NewRequirement {
                kind: RequirementKind::Story,
                origin: Origin::Developer,
                source_quote: None,
                text: "x".into(),
                spec: None,
            },
        )
        .unwrap();
        slug
    };
    let (tx, rx) = mpsc::channel();
    let cfg = Config {
        db: db.clone(),
        port: 0,
        hostname: Some(NAME.into()),
        token: TOKEN.into(),
        developer: "developer".into(),
        mac_file: None,
    };
    std::thread::spawn(move || {
        serve(cfg, |addr| tx.send(addr).unwrap()).unwrap();
    });
    let addr = rx.recv().unwrap();
    Fixture {
        addr,
        db,
        slug,
        _dir: dir,
    }
}

struct Reply {
    status: u16,
    headers: String,
    body: String,
}

fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra: &[(&str, String)],
    body: &str,
) -> Reply {
    let mut s = TcpStream::connect(addr).unwrap();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    let has_host = extra.iter().any(|(k, _)| k.eq_ignore_ascii_case("host"));
    if !has_host {
        req.push_str(&format!("Host: 127.0.0.1:{}\r\n", addr.port()));
    }
    for (k, v) in extra {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    s.write_all(req.as_bytes()).unwrap();
    let mut bytes = Vec::new();
    s.read_to_end(&mut bytes).unwrap();
    let raw = String::from_utf8_lossy(&bytes).to_string();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    Reply {
        status,
        headers: head.to_string(),
        body: body.to_string(),
    }
}

fn origin(addr: SocketAddr) -> (&'static str, String) {
    ("Origin", format!("http://127.0.0.1:{}", addr.port()))
}

fn json() -> (&'static str, String) {
    ("Content-Type", "application/json".into())
}

/// Sign in the way the dashboard does, and return the cookie the server set.
fn sign_in(addr: SocketAddr) -> (&'static str, String) {
    let r = request(
        addr,
        "POST",
        "/api/auth",
        &[origin(addr), json()],
        &format!(r#"{{"token":"{TOKEN}"}}"#),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let line = r
        .headers
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("set-cookie:"))
        .expect("a cookie is set")
        .to_string();
    let value = line
        .split_once(&format!("{COOKIE}="))
        .unwrap()
        .1
        .split(';')
        .next()
        .unwrap()
        .to_string();
    ("Cookie", format!("{COOKIE}={value}"))
}

fn hash_of(f: &Fixture, reference: &str) -> String {
    let p = Store::open(&f.db).unwrap().package(&f.slug).unwrap();
    p.requirements
        .iter()
        .find(|r| r.reference == reference)
        .map(|r| r.content_hash.clone())
        .unwrap()
}

fn confirm_body(reference: &str, hash: &str) -> String {
    format!(r#"{{"items":[{{"ref":"{reference}","hash":"{hash}"}}]}}"#)
}

fn status_of_r1(f: &Fixture) -> Status {
    Store::open(&f.db)
        .unwrap()
        .package(&f.slug)
        .unwrap()
        .requirements[0]
        .status
}

#[test]
fn reading_works_without_any_credentials() {
    let f = start();
    let r = request(f.addr, "GET", "/api/sessions", &[], "");
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains(&f.slug));
}

#[test]
fn a_foreign_host_header_is_refused() {
    // DNS rebinding: evil.example resolves to 127.0.0.1, the browser sends its own name.
    let f = start();
    let r = request(
        f.addr,
        "GET",
        "/api/sessions",
        &[("Host", "evil.example:80".into())],
        "",
    );
    assert_eq!(r.status, 421);
}

#[test]
fn confirm_without_the_cookie_is_refused() {
    let f = start();
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let r = request(
        f.addr,
        "POST",
        &path,
        &[origin(f.addr), json()],
        &confirm_body("R-1", &hash_of(&f, "R-1")),
    );
    assert_eq!(r.status, 401, "{}", r.body);
    assert_eq!(status_of_r1(&f), Status::Proposed);
}

#[test]
fn the_token_itself_is_not_a_cookie() {
    // The cookie is a separate random value; presenting the token as one gets nowhere.
    let f = start();
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let r = request(
        f.addr,
        "POST",
        &path,
        &[
            origin(f.addr),
            json(),
            ("Cookie", format!("{COOKIE}={TOKEN}")),
        ],
        &confirm_body("R-1", &hash_of(&f, "R-1")),
    );
    assert_eq!(r.status, 401);
    assert_eq!(status_of_r1(&f), Status::Proposed);
}

#[test]
fn a_post_from_another_origin_is_refused_even_with_the_cookie() {
    let f = start();
    let cookie = sign_in(f.addr);
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let body = confirm_body("R-1", &hash_of(&f, "R-1"));
    let r = request(
        f.addr,
        "POST",
        &path,
        &[
            ("Origin", "https://evil.example".into()),
            json(),
            cookie.clone(),
        ],
        &body,
    );
    assert_eq!(r.status, 403);
    let r = request(f.addr, "POST", &path, &[json(), cookie], &body);
    assert_eq!(r.status, 403, "no Origin at all is refused too");
    assert_eq!(status_of_r1(&f), Status::Proposed);
}

#[test]
fn the_named_host_is_answered_exactly_and_over_https_only() {
    let f = start();
    let get = |host: &str| request(f.addr, "GET", "/api/sessions", &[("Host", host.into())], "");
    assert_eq!(get(NAME).status, 200);
    assert_eq!(get(&format!("evil.{NAME}")).status, 421);
    assert_eq!(get(&format!("{NAME}.evil.example")).status, 421);

    let auth = |origin: String| {
        request(
            f.addr,
            "POST",
            "/api/auth",
            &[("Host", NAME.into()), ("Origin", origin), json()],
            &format!(r#"{{"token":"{TOKEN}"}}"#),
        )
    };
    assert_eq!(auth(format!("http://{NAME}")).status, 403);
    assert_eq!(auth(format!("https://evil.{NAME}")).status, 403);
    assert_eq!(auth(format!("https://{NAME}")).status, 200);
}

#[test]
fn a_hostname_is_one_plain_name() {
    use drafting_desk_server::hostname;
    assert_eq!(hostname("App.Example.local").unwrap(), NAME);
    for bad in [
        "",
        "https://a.local",
        "a.local:80",
        "*.local",
        "a..local",
        "a.local.",
        "-a.local",
        "a b",
        "localhost",
        "LOCALHOST",
        "127.0.0.1",
        "127.1",
        "0x7f.0x1",
        "::1",
    ] {
        assert!(hostname(bad).is_err(), "{bad:?}");
    }
    // DNS allows 63 characters a label and 253 in all.
    let label = "a".repeat(63);
    assert!(hostname(&format!("{label}.local")).is_ok());
    assert!(hostname(&format!("{label}a.local")).is_err());
    assert!(hostname(&[label.as_str(); 4].join(".")).is_err());
}

#[test]
fn a_form_post_is_refused() {
    let f = start();
    let cookie = sign_in(f.addr);
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let r = request(
        f.addr,
        "POST",
        &path,
        &[
            origin(f.addr),
            ("Content-Type", "application/x-www-form-urlencoded".into()),
            cookie,
        ],
        "ref=R-1",
    );
    assert_eq!(r.status, 415);
}

#[test]
fn the_sign_in_token_works_once_and_buys_an_http_only_cookie() {
    let f = start();
    let bad = request(
        f.addr,
        "POST",
        "/api/auth",
        &[origin(f.addr), json()],
        r#"{"token":"nope"}"#,
    );
    assert_eq!(bad.status, 401);

    let good = request(
        f.addr,
        "POST",
        "/api/auth",
        &[origin(f.addr), json()],
        &format!(r#"{{"token":"{TOKEN}"}}"#),
    );
    assert_eq!(good.status, 200);
    let set_cookie = good
        .headers
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("set-cookie:"))
        .unwrap();
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    assert!(set_cookie.contains("SameSite=Strict"), "{set_cookie}");
    assert!(!set_cookie.contains(TOKEN), "the cookie is not the token");

    // A copy of the link left in history or a process listing is now worthless.
    let again = request(
        f.addr,
        "POST",
        "/api/auth",
        &[origin(f.addr), json()],
        &format!(r#"{{"token":"{TOKEN}"}}"#),
    );
    assert_eq!(again.status, 401);
    assert!(
        again.body.contains(
            "That sign-in link has been used or is not from this run of the server. \
             Restart `drafting-desk serve` for a new one."
        ),
        "{}",
        again.body
    );
}

#[test]
fn the_developer_confirms_what_they_were_shown() {
    let f = start();
    let cookie = sign_in(f.addr);
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let r = request(
        f.addr,
        "POST",
        &path,
        &[origin(f.addr), json(), cookie.clone()],
        &confirm_body("R-1", &hash_of(&f, "R-1")),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(status_of_r1(&f), Status::Confirmed);
    let who = request(f.addr, "GET", "/api/whoami", &[cookie], "");
    assert!(who.body.contains(r#""developer":true"#));
}

#[test]
fn content_that_changed_after_it_was_shown_is_not_confirmed() {
    // The page showed R-1; an agent amends it; the developer clicks Confirm on the old view.
    let f = start();
    let cookie = sign_in(f.addr);
    let shown = hash_of(&f, "R-1");
    Store::open(&f.db)
        .unwrap()
        .amend_requirement(&f.slug, "R-1", "y", "agent changed it")
        .unwrap();
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let r = request(
        f.addr,
        "POST",
        &path,
        &[origin(f.addr), json(), cookie],
        &confirm_body("R-1", &shown),
    );
    assert_eq!(r.status, 409, "{}", r.body);
    assert!(r.body.contains("changed since you looked"));
    assert_eq!(status_of_r1(&f), Status::Proposed);
}

#[test]
fn a_confirm_without_the_shown_hash_is_refused() {
    let f = start();
    let cookie = sign_in(f.addr);
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let r = request(
        f.addr,
        "POST",
        &path,
        &[origin(f.addr), json(), cookie],
        r#"{"items":[{"ref":"R-1"}]}"#,
    );
    assert_eq!(r.status, 400);
    assert_eq!(status_of_r1(&f), Status::Proposed);
}

#[test]
fn store_rules_come_back_as_readable_errors() {
    let f = start();
    let cookie = sign_in(f.addr);
    let path = format!("/api/sessions/{}/confirm", f.slug);
    let r = request(
        f.addr,
        "POST",
        &path,
        &[origin(f.addr), json(), cookie],
        &confirm_body("S-7", "x"),
    );
    assert_eq!(r.status, 404, "{}", r.body);
    assert!(r.body.contains("S-7"));
}

fn add_point(f: &Fixture) -> String {
    let mut s = Store::open(&f.db).unwrap();
    s.add_point(
        &f.slug,
        NewPoint {
            label: "2".into(),
            kind: PointKind::Question,
            section: "backend".into(),
            title: "Accept / Decline path".into(),
            question: "How Accept / Decline reaches the kitchen".into(),
            context: String::new(),
            options: ["A", "B"]
                .iter()
                .map(|l| PointOption {
                    label: l.to_string(),
                    title: format!("Option {l}"),
                    summary: String::new(),
                    cost: String::new(),
                    undo: String::new(),
                })
                .collect(),
            requirements: vec!["R-1".into()],
        },
    )
    .unwrap();
    s.desk(&f.slug).unwrap().points[0].content_hash.clone()
}

fn messages(f: &Fixture) -> Vec<Message> {
    Store::open(&f.db).unwrap().desk(&f.slug).unwrap().messages
}

#[test]
fn a_message_without_the_developer_cookie_is_refused() {
    let f = start();
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/messages", f.slug),
        &[origin(f.addr), json()],
        r#"{"section":"board","body":"I choose B"}"#,
    );
    assert_eq!(r.status, 401, "{}", r.body);
    assert!(messages(&f).is_empty());
}

#[test]
fn a_message_from_another_origin_is_refused_even_with_the_cookie() {
    let f = start();
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/messages", f.slug),
        &[("Origin", "http://evil.test".into()), json(), cookie],
        r#"{"section":"board","body":"hi"}"#,
    );
    assert_eq!(r.status, 403);
    assert!(messages(&f).is_empty());
}

#[test]
fn the_developer_writes_to_the_agent_through_the_dashboard() {
    let f = start();
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/messages", f.slug),
        &[origin(f.addr), json(), cookie],
        r#"{"section":"requirements","ref":"R-1","body":"Is this one really a gap?"}"#,
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let m = &messages(&f)[0];
    assert_eq!(m.author, Author::Developer);
    assert_eq!(m.reference.as_deref(), Some("R-1"));
    assert!(!m.read);
}

#[test]
fn choosing_an_option_sends_the_answer_and_records_no_decision() {
    let f = start();
    let hash = add_point(&f);
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/points/Q-1/choose", f.slug),
        &[origin(f.addr), json(), cookie],
        &format!(r#"{{"option":"B","hash":"{hash}"}}"#),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let s = Store::open(&f.db).unwrap();
    assert_eq!(
        s.desk(&f.slug).unwrap().points[0].state,
        PointState::Answered
    );
    assert!(s.package(&f.slug).unwrap().decisions.is_empty());
}

#[test]
fn a_choice_on_a_point_that_changed_is_refused_with_409() {
    let f = start();
    add_point(&f);
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/points/Q-1/choose", f.slug),
        &[origin(f.addr), json(), cookie],
        r#"{"option":"B","hash":"an-older-hash"}"#,
    );
    assert_eq!(r.status, 409, "{}", r.body);
    assert!(messages(&f).is_empty());
}

#[test]
fn choosing_without_the_cookie_is_refused() {
    let f = start();
    let hash = add_point(&f);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/points/Q-1/choose", f.slug),
        &[origin(f.addr), json()],
        &format!(r#"{{"option":"B","hash":"{hash}"}}"#),
    );
    assert_eq!(r.status, 401);
    assert!(messages(&f).is_empty());
}

/// What an agent noted as the developer's answer becomes one by their press alone, for the note
/// they were shown, and once.
#[test]
fn a_noted_answer_is_the_developers_to_confirm_as_shown_and_once() {
    let f = start();
    add_point(&f);
    let mut s = Store::open(&f.db).unwrap();
    let old = s.hear(&f.slug, "Q-1", "A", "The first.").unwrap().id;
    let id = s.hear(&f.slug, "Q-1", "B", "The second.").unwrap().id;
    let state = |s: &Store| s.desk(&f.slug).unwrap().points[0].state;
    let post = |id: i64, body: &str, cookie: Option<&(&'static str, String)>| {
        let path = format!("/api/sessions/{}/points/Q-1/heard/{id}", f.slug);
        let mut headers = vec![origin(f.addr), json()];
        headers.extend(cookie.cloned());
        request(f.addr, "POST", &path, &headers, body)
    };
    let yes = format!(r#"{{"agreed":true,"press":"{:032x}"}}"#, 1);
    assert_eq!(post(id, &yes, None).status, 401);
    let cookie = sign_in(f.addr);
    assert_eq!(post(old, &yes, Some(&cookie)).status, 409);
    assert_eq!(post(id, r#"{"agreed":"yes"}"#, Some(&cookie)).status, 400);
    assert_eq!(state(&s), PointState::Open);
    assert!(messages(&f).is_empty());

    let r = post(id, &yes, Some(&cookie));
    assert_eq!(r.status, 200, "{}", r.body);
    let again = post(id, &yes, Some(&cookie));
    assert!(again.body.contains(r#""again":true"#), "{}", again.body);
    assert_eq!(state(&s), PointState::Answered);
    assert_eq!(messages(&f).len(), 1);
}

#[test]
fn a_request_to_withdraw_an_answered_question_is_the_developers_to_answer_as_shown_and_once() {
    let f = start();
    add_point(&f);
    let mut s = Store::open(&f.db).unwrap();
    let h = s.hear(&f.slug, "Q-1", "B", "The second.").unwrap().id;
    s.answer_heard(&f.slug, "Q-1", h, true).unwrap();
    assert!(!s.withdraw_desk_item(&f.slug, "Q-1", "Not needed").unwrap());
    let point = |s: &Store| s.desk(&f.slug).unwrap().points.remove(0);
    let id = point(&s).withdrawal.unwrap().id;
    let post = |id: i64, body: &str, cookie: Option<&(&'static str, String)>| {
        let path = format!("/api/sessions/{}/points/Q-1/withdrawal/{id}", f.slug);
        let mut headers = vec![origin(f.addr), json()];
        headers.extend(cookie.cloned());
        request(f.addr, "POST", &path, &headers, body)
    };
    let no = |option: &str, press: u8| {
        format!(
            r#"{{"agreed":false,"option":"{option}","note":"We need it.","press":"{press:032x}"}}"#
        )
    };
    assert_eq!(post(id, &no("B", 1), None).status, 401);
    let cookie = sign_in(f.addr);
    assert_eq!(post(id + 1, &no("B", 2), Some(&cookie)).status, 409);
    assert_eq!(post(id, &no("A", 3), Some(&cookie)).status, 409);
    for body in [r#"{"agreed":true}"#, r#"{"option":"B"}"#] {
        assert_eq!(post(id, body, Some(&cookie)).status, 400);
    }
    assert_eq!(point(&s).withdrawal.unwrap().id, id);
    assert_eq!(messages(&f).len(), 1);

    let r = post(id, &no("B", 4), Some(&cookie));
    assert_eq!(r.status, 200, "{}", r.body);
    let again = post(id, &no("B", 4), Some(&cookie));
    assert!(again.body.contains(r#""again":true"#), "{}", again.body);
    assert_eq!(messages(&f).len(), 2);
    assert_eq!(
        (point(&s).state, point(&s).withdrawal),
        (PointState::Answered, None)
    );
    let told = s.inbox(&f.slug).unwrap();
    assert_eq!(
        told.last().unwrap().body,
        "Keep Q-1. My answer is still B. We need it."
    );
}

#[test]
fn the_developer_accepts_a_proposal() {
    let f = start();
    let id = Store::open(&f.db)
        .unwrap()
        .agent_says(
            &f.slug,
            AgentMessage {
                section: "board".into(),
                reference: None,
                body: "Split Q1".into(),
                proposal: Some(Proposal {
                    title: "Revise sheets S-2 and S-3".into(),
                    touches: vec!["backend".into()],
                }),
                label: None,
            },
        )
        .unwrap();
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/messages/{id}/reply", f.slug),
        &[origin(f.addr), json(), cookie],
        r#"{"verdict":"accept"}"#,
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let all = messages(&f);
    assert_eq!(all[0].answered, Some(Verdict::Accept));
}

#[test]
fn a_figure_is_served_only_as_an_image() {
    let f = start();
    let png = [
        &[0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..],
        b"x",
    ]
    .concat();
    Store::open(&f.db)
        .unwrap()
        .add_figure(
            &f.slug,
            NewFigure {
                section: "frontend".into(),
                title: "K2-6".into(),
                caption: String::new(),
                tag: String::new(),
                png,
                point: None,
            },
        )
        .unwrap();
    let r = request(
        f.addr,
        "GET",
        &format!("/api/sessions/{}/figures/F-1.png", f.slug),
        &[],
        "",
    );
    assert_eq!(r.status, 200);
    let h = r.headers.to_ascii_lowercase();
    assert!(h.contains("content-type: image/png"), "{h}");
    assert!(h.contains("sandbox"), "{h}");
    assert!(h.contains("nosniff"), "{h}");
}

#[test]
fn the_desk_is_readable_without_credentials() {
    let f = start();
    add_point(&f);
    let r = request(
        f.addr,
        "GET",
        &format!("/api/sessions/{}/desk", f.slug),
        &[],
        "",
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains(r#""state":"open""#));
}

#[test]
fn about_says_what_is_running_without_credentials() {
    let f = start();
    let r = request(f.addr, "GET", "/api/about", &[], "");
    assert_eq!(r.status, 200);
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(v["schema"], drafting_desk_store::schema::SCHEMA_VERSION);
    assert_eq!(v["address"], format!("http://127.0.0.1:{}", f.addr.port()));
    let store = v["store"].as_str().unwrap();
    assert!(store.ends_with("desk.db"), "{store}");
    assert!(v["started_at"].as_str().unwrap().ends_with('Z'));
    assert!(v["commit"].is_null() || v["commit"].as_str().unwrap().len() >= 7);
    assert_eq!(v["session"], serde_json::Value::Null);
}

#[test]
fn about_names_the_session_it_was_asked_about() {
    let f = start();
    let r = request(
        f.addr,
        "GET",
        &format!("/api/about?session={}", f.slug),
        &[],
        "",
    );
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    assert_eq!(v["session"]["slug"], f.slug.as_str());
    assert_eq!(v["session"]["title"], "Snooze a finding");
    assert_eq!(v["session"]["source_kind"], "idea");
    let missing = request(f.addr, "GET", "/api/about?session=no-such-one", &[], "");
    assert_eq!(missing.status, 404);
}

#[test]
fn about_answers_only_to_loopback_hosts() {
    let f = start();
    let r = request(
        f.addr,
        "GET",
        "/api/about",
        &[("Host", "evil.example".to_string())],
        "",
    );
    assert_eq!(r.status, 421);
}

#[test]
fn the_desk_carries_the_agents_activity() {
    let f = start();
    {
        let mut s = Store::open(&f.db).unwrap();
        s.heard_listening(&f.slug).unwrap();
    }
    let r = request(
        f.addr,
        "GET",
        &format!("/api/sessions/{}/desk", f.slug),
        &[],
        "",
    );
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    // The fixture holds unconfirmed items, so a listening agent is waiting for the developer.
    assert_eq!(v["activity"]["state"], "waiting_for_you");
    assert_eq!(v["counts"]["needs_you"], v["counts"]["to_confirm"]);
    assert_eq!(v["activity"]["listening"], true);
    assert!(v["activity"]["queue"].as_array().unwrap().is_empty());
}

/// A decision the agent wrote up for the developer to confirm. Returns its hash.
fn add_writeup(f: &Fixture) -> String {
    let mut s = Store::open(&f.db).unwrap();
    s.add_decision(
        &f.slug,
        NewDecision {
            title: "Where the snooze lives".into(),
            context: String::new(),
            chosen: NewOption {
                label: "B".into(),
                summary: "A status column".into(),
                rejected_reason: None,
            },
            rejected: vec![],
            links: vec![NewLink {
                requirement: "R-1".into(),
                role: Role::Satisfies,
                rationale: String::new(),
            }],
            supersedes: None,
            meta: Default::default(),
            refs: vec![],
        },
    )
    .unwrap();
    s.package(&f.slug).unwrap().decisions[0]
        .content_hash
        .clone()
}

#[test]
fn thats_not_why_sends_the_writeup_back_and_confirms_nothing() {
    let f = start();
    let hash = add_writeup(&f);
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/decisions/D-1/not-why", f.slug),
        &[origin(f.addr), json(), cookie],
        &format!(r#"{{"hash":"{hash}","note":"It was about one place to read"}}"#),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let m = messages(&f);
    assert_eq!(m.len(), 1);
    assert_eq!(
        (
            m[0].intent.as_str(),
            m[0].reference.as_deref(),
            m[0].body.as_str()
        ),
        ("not_why", Some("D-1"), "It was about one place to read")
    );
    let p = Store::open(&f.db).unwrap().package(&f.slug).unwrap();
    assert_eq!(p.decisions[0].status, Status::Proposed);
}

#[test]
fn thats_not_why_without_the_cookie_is_refused() {
    let f = start();
    let hash = add_writeup(&f);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/decisions/D-1/not-why", f.slug),
        &[origin(f.addr), json()],
        &format!(r#"{{"hash":"{hash}"}}"#),
    );
    assert_eq!(r.status, 401);
    assert!(messages(&f).is_empty());
}

#[test]
fn thats_not_why_on_a_writeup_that_changed_since_it_was_shown_is_refused_with_409() {
    let f = start();
    add_writeup(&f);
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/decisions/D-1/not-why", f.slug),
        &[origin(f.addr), json(), cookie],
        r#"{"hash":"an-older-hash"}"#,
    );
    assert_eq!(r.status, 409, "{}", r.body);
    assert!(messages(&f).is_empty());
}

// ---------------------------------------------------------------- 0.6.0: closing out

fn closed_of(f: &Fixture) -> Option<Closed> {
    Store::open(&f.db).unwrap().session(&f.slug).unwrap().closed
}

#[test]
fn close_and_reopen_without_the_cookie_are_refused() {
    let f = start();
    for what in ["close", "reopen"] {
        let r = request(
            f.addr,
            "POST",
            &format!("/api/sessions/{}/{what}", f.slug),
            &[origin(f.addr), json()],
            r#"{"outcome":"shipped"}"#,
        );
        assert_eq!(r.status, 401, "{what}: {}", r.body);
    }
    assert!(closed_of(&f).is_none());
}

#[test]
fn the_developer_closes_shipped_and_then_every_developer_write_is_refused_until_reopened() {
    let f = start();
    let cookie = sign_in(f.addr);
    let h = [origin(f.addr), json(), cookie];
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/close", f.slug),
        &h,
        r#"{"outcome":"shipped","note":"PR #18 merged"}"#,
    );
    assert_eq!(r.status, 200, "{}", r.body);
    let c = closed_of(&f).unwrap();
    assert_eq!(
        (c.outcome, c.note.as_str()),
        (Outcome::Shipped, "PR #18 merged")
    );

    let say = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/messages", f.slug),
        &h,
        r#"{"section":"board","body":"hello"}"#,
    );
    assert_eq!(say.status, 409, "{}", say.body);
    assert!(say.body.contains("is closed (shipped"), "{}", say.body);
    let confirm = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/confirm", f.slug),
        &h,
        &confirm_body("R-1", &hash_of(&f, "R-1")),
    );
    assert_eq!(confirm.status, 409, "{}", confirm.body);
    assert_eq!(status_of_r1(&f), Status::Proposed);

    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/reopen", f.slug),
        &h,
        "{}",
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(closed_of(&f).is_none());
    let say = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/messages", f.slug),
        &h,
        r#"{"section":"board","body":"hello again"}"#,
    );
    assert_eq!(say.status, 200, "{}", say.body);
}

#[test]
fn a_close_needs_shipped_or_dropped() {
    let f = start();
    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        &format!("/api/sessions/{}/close", f.slug),
        &[origin(f.addr), json(), cookie],
        r#"{"outcome":"done"}"#,
    );
    assert_eq!(r.status, 400, "{}", r.body);
    assert!(closed_of(&f).is_none());
}

#[test]
fn only_the_developer_raises_or_answers_a_project_question() {
    let f = start();
    {
        let mut s = Store::open(&f.db).unwrap();
        s.create_project("trams", "Tram timetable", "", "").unwrap();
        let v = s
            .create_session(NewSession {
                title: "Versions".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Full,
                area: Some(drafting_desk_store::NewArea {
                    project: "trams".into(),
                    area: "versions".into(),
                    hold_reason: None,
                }),
            })
            .unwrap()
            .slug;
        s.add_requirement(
            &v,
            NewRequirement {
                kind: RequirementKind::Functional,
                origin: Origin::Ticket,
                source_quote: None,
                text: "K-1 text".into(),
                spec: Some(drafting_desk_store::NewSpec {
                    key: "K-1".into(),
                    spec_kind: "fr".into(),
                    spec_text: None,
                    held: false,
                }),
            },
        )
        .unwrap();
    }
    let raise = r#"{"area":"versions","question":"Who unlocks?","owner":"Nora","keys":["K-1"],"press":"0000000000000000000000000000000a"}"#;
    let answer = r#"{"answer":"The owner","question":"Who unlocks?","keys":["K-1"],"press":"0000000000000000000000000000000b"}"#;
    // No cookie: refused, and nothing is recorded.
    let r = request(
        f.addr,
        "POST",
        "/api/projects/trams/questions",
        &[origin(f.addr), json()],
        raise,
    );
    assert_eq!(r.status, 401, "{}", r.body);
    let r = request(
        f.addr,
        "POST",
        "/api/projects/trams/questions/VERSIONS-Q1/answer",
        &[origin(f.addr), json()],
        r#"{"answer":"me"}"#,
    );
    assert_eq!(r.status, 401, "{}", r.body);
    assert!(Store::open(&f.db)
        .unwrap()
        .questions("trams")
        .unwrap()
        .is_empty());

    let cookie = sign_in(f.addr);
    let r = request(
        f.addr,
        "POST",
        "/api/projects/trams/questions",
        &[origin(f.addr), json(), cookie.clone()],
        raise,
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains(r#""ref":"VERSIONS-Q1""#), "{}", r.body);
    // Not to words the developer was not shown: an agent changed the question, or its keys.
    for shown in [
        r#"{"answer":"The owner","question":"Who locks?","keys":["K-1"]}"#,
        r#"{"answer":"The owner","question":"Who unlocks?","keys":[]}"#,
    ] {
        let r = request(
            f.addr,
            "POST",
            "/api/projects/trams/questions/VERSIONS-Q1/answer",
            &[origin(f.addr), json(), cookie.clone()],
            shown,
        );
        assert_eq!(r.status, 409, "{}", r.body);
        assert!(
            r.body.contains("changed since you looked at it"),
            "{}",
            r.body
        );
    }
    assert!(Store::open(&f.db)
        .unwrap()
        .rulings("trams")
        .unwrap()
        .is_empty());
    let r = request(
        f.addr,
        "POST",
        "/api/projects/trams/questions/VERSIONS-Q1/answer",
        &[origin(f.addr), json(), cookie.clone()],
        answer,
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(
        r.body.contains(r#""answered_by":"developer""#),
        "{}",
        r.body
    );
    // The same two presses once more: answered as before, and recorded once.
    for (to, body) in [
        ("questions", raise),
        ("questions/VERSIONS-Q1/answer", answer),
    ] {
        let r = request(
            f.addr,
            "POST",
            &format!("/api/projects/trams/{to}"),
            &[origin(f.addr), json(), cookie.clone()],
            body,
        );
        assert_eq!(r.status, 200, "{}", r.body);
        assert!(r.body.contains(r#""again":true"#), "{}", r.body);
    }
    let all = Store::open(&f.db).unwrap().questions("trams").unwrap();
    assert_eq!(all.len(), 1);
    // A second answer is refused.
    let r = request(
        f.addr,
        "POST",
        "/api/projects/trams/questions/VERSIONS-Q1/answer",
        &[origin(f.addr), json(), cookie],
        r#"{"answer":"again"}"#,
    );
    assert_eq!(r.status, 422, "{}", r.body);
    // Reading the preview is open to anyone, like every GET.
    let r = request(f.addr, "GET", "/api/projects/trams/preview", &[], "");
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains(r#""path":"README.md""#), "{}", r.body);
    // So is the Linear mirror, which has no route that writes.
    for (path, status) in [
        ("linear", 200),
        ("linear/versions", 200),
        ("linear/nope", 404),
    ] {
        let path = format!("/api/projects/trams/{path}");
        let r = request(f.addr, "GET", &path, &[], "");
        assert_eq!(r.status, status, "{path}: {}", r.body);
    }
    let who = request(f.addr, "GET", "/api/whoami", &[], "");
    assert!(who.body.contains(r#""name":"developer""#), "{}", who.body);
}

/// The page numbers a press, and sends the same number when it does not know whether the first
/// try arrived. The desk may have been stopped, and updated, between the two.
#[test]
fn a_press_sent_twice_is_recorded_once_also_after_a_restart() {
    let f = start();
    let hash = add_point(&f);
    let press = |n: u8| format!("{n:032x}");
    let places = [
        (
            "messages".to_string(),
            format!(
                r#"{{"section":"board","body":"Yes.","press":"{}"}}"#,
                press(1)
            ),
        ),
        (
            "points/Q-1/choose".to_string(),
            format!(r#"{{"option":"A","hash":"{hash}","press":"{}"}}"#, press(2)),
        ),
    ];
    let post = |addr: SocketAddr, cookie: &(&'static str, String), to: &str, body: &str| {
        request(
            addr,
            "POST",
            &format!("/api/sessions/{}/{to}", f.slug),
            &[origin(addr), json(), cookie.clone()],
            body,
        )
    };
    let cookie = sign_in(f.addr);
    let first: Vec<String> = places
        .iter()
        .map(|(to, body)| {
            let r = post(f.addr, &cookie, to, body);
            assert_eq!(r.status, 200, "{}", r.body);
            assert!(!r.body.contains("again"), "{}", r.body);
            r.body
        })
        .collect();
    assert_eq!(messages(&f).len(), 2);

    let restarted = started_again(&f);
    for addr in [f.addr, restarted] {
        let cookie = if addr == f.addr {
            cookie.clone()
        } else {
            sign_in(addr)
        };
        for ((to, body), was) in places.iter().zip(&first) {
            let r = post(addr, &cookie, to, body);
            assert_eq!(r.status, 200, "{}", r.body);
            let (mut now, was): (serde_json::Value, serde_json::Value) = (
                serde_json::from_str(&r.body).unwrap(),
                serde_json::from_str(was).unwrap(),
            );
            assert_eq!(now["again"], true, "{}", r.body);
            now.as_object_mut().unwrap().remove("again");
            assert_eq!(now, was);
        }
    }
    assert_eq!(messages(&f).len(), 2);

    // A number stands for one press: not for other words, nor for the same ones elsewhere.
    for (to, body) in [
        ("messages", places[0].1.replace("Yes.", "No.")),
        ("points/Q-1/choose", places[0].1.clone()),
        ("messages", r#"{"body":"x","press":"short"}"#.into()),
        ("messages", r#"{"body":"x","press":7}"#.into()),
    ] {
        let r = post(f.addr, &cookie, to, &body);
        assert!([400, 422].contains(&r.status), "{} {}", r.status, r.body);
    }
    assert_eq!(messages(&f).len(), 2);

    // The same words with a number of their own are another message.
    let r = post(
        f.addr,
        &cookie,
        "messages",
        &places[0].1.replace(&press(1), &press(3)),
    );
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(messages(&f).len(), 3);
}

#[test]
fn a_refused_press_is_not_noted_and_counts_once_it_can() {
    let f = start();
    let cookie = sign_in(f.addr);
    let body = r#"{"section":"board","body":"Now.","press":"00000000000000000000000000000009"}"#;
    let post = || {
        request(
            f.addr,
            "POST",
            &format!("/api/sessions/{}/messages", f.slug),
            &[origin(f.addr), json(), cookie.clone()],
            body,
        )
    };
    let mut s = Store::open(&f.db).unwrap();
    s.close_session(&f.slug, Outcome::Dropped, "", "developer")
        .unwrap();
    assert_eq!(post().status, 409);
    assert!(messages(&f).is_empty());
    s.reopen_session(&f.slug, "developer").unwrap();
    let r = post();
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(!r.body.contains("again"), "{}", r.body);
    assert_eq!(messages(&f).len(), 1);
}

#[test]
fn a_running_desk_refuses_a_store_that_a_newer_version_upgraded() {
    let f = start();
    let cookie = sign_in(f.addr);
    let c = rusqlite::Connection::open(&f.db).unwrap();
    let to = |v: i64| c.pragma_update(None, "user_version", v).unwrap();
    let path = format!("/api/sessions/{}/messages", f.slug);
    let post = || {
        request(
            f.addr,
            "POST",
            &path,
            &[origin(f.addr), json(), cookie.clone()],
            r#"{"body":"Too late."}"#,
        )
    };
    to(schema::SCHEMA_VERSION + 1);
    for r in [post(), request(f.addr, "GET", "/api/sessions", &[], "")] {
        assert_eq!(r.status, 503, "{}", r.body);
        assert!(
            r.body
                .contains("Restart Drafting Desk, then sign in with the new link."),
            "{}",
            r.body
        );
    }
    to(schema::SCHEMA_VERSION);
    assert!(messages(&f).is_empty());
    assert_eq!(post().status, 200);
}

/// Another program on the same store, as after a restart.
fn started_again(f: &Fixture) -> SocketAddr {
    let (tx, rx) = mpsc::channel();
    let cfg = Config {
        db: f.db.clone(),
        port: 0,
        hostname: None,
        token: TOKEN.into(),
        developer: "developer".into(),
        mac_file: None,
    };
    std::thread::spawn(move || serve(cfg, |addr| tx.send(addr).unwrap()).unwrap());
    rx.recv().unwrap()
}

/// The answer to the first press was lost, another window gave another answer, and then the first
/// window presses the same once more, with the number it has kept. What was pressed last counts.
#[test]
fn an_older_press_does_not_win_over_a_later_one() {
    let f = start();
    let hash = add_point(&f);
    let proposal = Store::open(&f.db)
        .unwrap()
        .agent_says(
            &f.slug,
            AgentMessage {
                section: "board".into(),
                reference: None,
                body: "A shorter one.".into(),
                proposal: Some(Proposal {
                    title: "Change the title".into(),
                    touches: vec![],
                }),
                label: None,
            },
        )
        .unwrap();
    let cookie = sign_in(f.addr);
    let press = |addr: SocketAddr, cookie: &(&'static str, String), to: &str, body: &str, n: u8| {
        let r = request(
            addr,
            "POST",
            &format!("/api/sessions/{}/{to}", f.slug),
            &[origin(addr), json(), cookie.clone()],
            &format!(r#"{{{body},"press":"{n:032x}"}}"#),
        );
        assert_eq!(r.status, 200, "{}", r.body);
        r.body.contains(r#""again":true"#)
    };
    let option = |o: &str| format!(r#""option":"{o}","hash":"{hash}""#);
    let not_yet = r#""section":"backend","ref":"Q-1","body":"Not yet.","stands":true"#.to_string();
    let word = |on: &str| format!(r#""section":"backend","ref":"{on}","body":"Why?""#);
    let choose = "points/Q-1/choose".to_string();
    let say = "messages".to_string();
    let reply = format!("messages/{proposal}/reply");
    let verdict = |v: &str| format!(r#""verdict":"{v}""#);
    // (what is pressed, what comes between, whether that ends the first press)
    let trials = [
        ((&choose, option("A")), (&choose, option("B")), true),
        (
            (&reply, verdict("accept")),
            (&reply, verdict("not_now")),
            true,
        ),
        ((&say, not_yet.clone()), (&say, word("Q-1")), true),
        ((&say, not_yet.clone()), (&choose, option("A")), true),
        ((&choose, option("B")), (&say, not_yet.clone()), true),
        // A question about it changes no choice, and words elsewhere are about something else.
        ((&choose, option("A")), (&say, word("Q-1")), false),
        ((&say, not_yet), (&say, word("R-1")), false),
        ((&say, word("Q-1")), (&say, word("R-1")), false),
    ];
    let mut n = 0;
    for ((to, first), (other_to, other), ends) in &trials {
        n += 2;
        let what = format!("{first}, then {other}");
        let before = messages(&f).len();
        assert!(!press(f.addr, &cookie, to, first, n), "{what}");
        assert!(press(f.addr, &cookie, to, first, n), "at once: {what}");
        assert!(!press(f.addr, &cookie, other_to, other, n + 1), "{what}");
        // Also when the desk was started again in between.
        let addr = started_again(&f);
        let later = sign_in(addr);
        assert_eq!(press(addr, &later, to, first, n), !ends, "{what}");
        assert!(press(addr, &later, to, first, n), "{what}");
        let new = if *ends { 3 } else { 2 };
        assert_eq!(messages(&f).len() - before, new, "{what}");
    }
}

/// The answer to a change of something confirmed is the developer's alone, for what they were
/// shown, and recorded once.
#[test]
fn a_change_to_a_confirmed_item_is_answered_by_the_developer_as_shown_and_once() {
    let f = start();
    add_writeup(&f);
    let mut s = Store::open(&f.db).unwrap();
    s.confirm_all(&f.slug, "developer").unwrap();
    assert!(!s.withdraw(&f.slug, "D-1", "No longer needed.").unwrap());
    let d1 = |s: &Store| s.package(&f.slug).unwrap().decisions[0].clone();
    let (hash, id) = (d1(&s).content_hash, d1(&s).waiting.unwrap().id);
    let path = format!("/api/sessions/{}/changes/{id}", f.slug);
    let body = |agreed: bool, hash: &str| {
        format!(
            r#"{{"agreed":{agreed},"seen":[{{"ref":"D-1","hash":"{hash}"}}],"note":"We use it.","press":"{:032x}"}}"#,
            7
        )
    };
    let send = |extra: &[(&str, String)], body: &str| request(f.addr, "POST", &path, extra, body);

    let r = send(&[origin(f.addr), json()], &body(true, &hash));
    assert_eq!(r.status, 401, "{}", r.body);
    let me = [origin(f.addr), json(), sign_in(f.addr)];
    let r = send(&me, &body(true, "not what it says"));
    assert_eq!(r.status, 409, "{}", r.body);
    assert!(r.body.contains("D-1 changed since you looked at it"));
    for half in [
        r#"{"agreed":true}"#,
        r#"{"seen":[]}"#,
        r#"{"agreed":true,"seen":[{"ref":"D-1"}]}"#,
    ] {
        assert_eq!(send(&me, half).status, 400, "{half}");
    }
    assert!(messages(&f).is_empty());
    assert_eq!(d1(&s).waiting.unwrap().id, id);

    let r = send(&me, &body(false, &hash));
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(!r.body.contains("again"));
    let r = send(&me, &body(false, &hash));
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains(r#""again":true"#), "{}", r.body);
    let m = messages(&f);
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].body, "Keep D-1. It is not withdrawn. We use it.");
    assert_eq!(d1(&s).status, Status::Confirmed);
    assert_eq!(d1(&s).waiting, None);

    // Answered already: a new press on the old question changes nothing.
    let r = send(&me, &body(true, &hash).replace("7\"", "8\""));
    assert_eq!(r.status, 409, "{}", r.body);
    assert_eq!(d1(&s).status, Status::Confirmed);
}

/// Agreeing to several edits at once is guarded like a single answer.
#[test]
fn several_edits_are_agreed_to_by_the_developer_as_shown_and_once() {
    let f = start();
    let mut s = Store::open(&f.db).unwrap();
    s.confirm_all(&f.slug, "developer").unwrap();
    s.amend_requirement(&f.slug, "R-1", "Another text.", "clearer")
        .unwrap();
    let r1 = |s: &Store| s.package(&f.slug).unwrap().requirements[0].clone();
    let (hash, id) = (r1(&s).content_hash, r1(&s).waiting.unwrap().id);
    let path = format!("/api/sessions/{}/changes", f.slug);
    let body = |hash: &str| {
        format!(
            r#"{{"agreed":[{{"id":{id},"seen":[{{"ref":"R-1","hash":"{hash}"}}]}}],"press":"{:032x}"}}"#,
            9
        )
    };
    let send = |extra: &[(&str, String)], body: &str| request(f.addr, "POST", &path, extra, body);

    let r = send(&[origin(f.addr), json()], &body(&hash));
    assert_eq!(r.status, 401, "{}", r.body);
    let me = [origin(f.addr), json(), sign_in(f.addr)];
    let r = send(&me, &body("not what it says"));
    assert_eq!(r.status, 409, "{}", r.body);
    assert!(r.body.contains("R-1 changed since you looked at it"));
    for half in [
        r#"{}"#.to_string(),
        r#"{"agreed":true}"#.to_string(),
        format!(r#"{{"agreed":[{{"id":{id}}}]}}"#),
    ] {
        let r = send(&me, &half);
        assert_eq!(r.status, 400, "{half}: {}", r.body);
    }
    for nothing in [
        r#"{"agreed":[]}"#.to_string(),
        format!(r#"{{"agreed":[{{"id":{id},"seen":[]}}]}}"#),
    ] {
        let r = send(&me, &nothing);
        assert_eq!(r.status, 422, "{nothing}: {}", r.body);
    }
    assert_eq!(r1(&s).waiting.unwrap().id, id);

    let r = send(&me, &body(&hash));
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body.contains(r#""agreed":["R-1"]"#), "{}", r.body);
    assert_eq!(r1(&s).text, "Another text.");
    assert_eq!(r1(&s).status, Status::Confirmed);
    let r = send(&me, &body(&hash));
    assert!(r.body.contains(r#""again":true"#), "{}", r.body);
}
