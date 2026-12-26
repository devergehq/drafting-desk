//! `serve --from-app`, with the test playing the Millryte app.

mod common;

use std::io::Write;
use std::net::TcpStream;
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::*;
use drafting_desk_store::schema::SCHEMA_VERSION;

const ON: &str = r#","changes":true,"end_sign_ins":false"#;

#[test]
fn both_addresses_answer_and_health_says_what_is_there() {
    let h = Home::new();
    let s = Served::start(&h, &format!(r#"{ON},"hostname":null"#));
    for at in s.at {
        let (status, v) = health(at, &s.own);
        assert_eq!(status, 200, "{at}");
        assert_eq!(v["agreement"], 1);
        assert_eq!(v["tool"], "drafting-desk");
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(v["status"], "ok");
        assert_eq!(v["pid"], s.child.id());
        assert_eq!(
            v["store"]["path"],
            h.db.canonicalize().unwrap().to_str().unwrap()
        );
        assert_eq!(v["store"]["version"], SCHEMA_VERSION);
        assert_eq!(
            v["store"]["counts"],
            serde_json::json!({"sessions": 1, "requirements": 0, "sheets": 0,
                "decisions": 0, "confirmations": 0, "messages": 0})
        );
        assert_eq!(v["safe_mode"], false);
        assert_eq!(v["changes"], true);
        assert!(v["last_use"].is_null());
        assert_eq!(v["unsent"], false);
    }
    let about = s.ask("GET", "/api/about", &[("Host", &s.own)], "");
    assert!(about.body.contains(&s.own_origin()), "{}", about.body);
}

#[test]
fn health_reads_the_store_each_time() {
    let h = Home::new();
    let s = Served::start(&h, ON);
    assert_eq!(s.health()["store"]["version"], SCHEMA_VERSION);
    h.raw()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 7)
        .unwrap();
    assert_eq!(s.health()["store"]["version"], SCHEMA_VERSION + 7);

    // Damaged under the open store, which still has the first page in memory.
    let len = std::fs::metadata(&h.db).unwrap().len() as usize;
    std::fs::write(&h.db, vec![b'x'; len]).unwrap();
    for f in ["copy.db-wal", "copy.db-shm"] {
        let _ = std::fs::remove_file(h.path(f));
    }
    let (status, v) = health(s.at[0], &s.own);
    assert_eq!((status, v["status"].as_str()), (503, Some("failing")));
    assert!(!v["error"].as_str().unwrap().is_empty());

    std::fs::remove_file(&h.db).unwrap();
    assert_eq!(health(s.at[0], &s.own).0, 503);
    assert!(!h.db.exists(), "a health check made a store");
}

#[test]
fn a_store_that_a_newer_version_upgraded_needs_a_newer_app() {
    let h = Home::new();
    let s = Served::start(&h, ON);
    // Only once it runs: it does not start on such a store.
    assert_eq!(s.health()["store"]["version"], SCHEMA_VERSION);
    h.raw()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    let r = s.ask("GET", "/api/sessions", &[("Host", &s.own)], "");
    assert_eq!(r.status, 503);
    assert!(
        r.body
            .contains("Update Millryte, then click Drafting Desk in its menu."),
        "{}",
        r.body
    );
    // A restart does not help: the store is refused then, too.
    assert!(!r.body.contains("Restart"), "{}", r.body);
}

#[test]
fn each_host_gets_what_the_agreement_says() {
    let h = Home::new();
    let name = "app.example.local";
    let s = Served::start(&h, &format!(r#"{ON},"hostname":"{name}""#));
    let (own, port) = (s.own.as_str(), s.port);
    let https = format!("https://{name}");
    let http = s.own_origin();
    let use_from = |host: &str, origin: &str| {
        let head = [
            ("Host", host),
            ("Origin", origin),
            ("Content-Type", "application/json"),
        ];
        s.ask("POST", "/use", &head, r#"{"unsent":false}"#).status
    };
    for (host, right, wrong) in [(own, &http, &https), (name, &https, &http)] {
        let get = s.ask("GET", "/api/sessions", &[("Host", host)], "");
        assert_eq!(get.status, 200, "{host}");
        assert_eq!(use_from(host, right), 204, "{host}");
        assert_eq!(use_from(host, wrong), 403, "{host} from {wrong}");
        assert_eq!(use_from(host, ""), 403, "{host} from nowhere");
    }
    for shared in ["127.0.0.1", "localhost", "[::1]"] {
        let host = format!("{shared}:{port}");
        for at in s.at {
            let r = ask(at, "GET", "/wall?a=1&b=%20", &[("Host", &host)], "");
            assert_eq!(r.status, 307, "{host}");
            let to = format!("{http}/wall?a=1&b=%20");
            assert_eq!(r.header("location"), Some(to.as_str()));
            assert_eq!(r.header("cache-control"), Some("no-store"));
        }
        assert_eq!(use_from(&host, &format!("http://{host}")), 403, "{host}");
        assert_eq!(use_from(&host, &http), 403, "{host}");
    }
    for other in [
        "evil.example",
        "127.0.0.1",
        "localhost:1",
        "drafting-desk.localhost",
        "floor.localhost",
        &format!("evil.{own}"),
        &format!("{own}.evil.example"),
        "",
    ] {
        let r = s.ask("GET", "/", &[("Host", other)], "");
        assert_eq!(r.status, 421, "{other:?}");
        assert_eq!(use_from(other, &http), 421, "{other:?}");
    }
    // A change is anything but a read, whatever the method is called.
    let r = s.ask("DELETE", "/api/sessions", &[("Host", own)], "");
    assert_eq!(r.status, 403);
    // And it needs the sign-in, which here is a click in the app's menu.
    let r = s.post(&format!("/api/sessions/{}/reopen", h.slug), "{}");
    assert_eq!(r.status, 401);
    assert!(
        r.body.contains("Click Drafting Desk in the Millryte menu"),
        "{}",
        r.body
    );
    let r = s.post("/api/auth", r#"{"token":"nope"}"#);
    assert_eq!(r.status, 401);
    assert!(
        r.body.contains("Click Drafting Desk in the Millryte menu"),
        "{}",
        r.body
    );
}

#[test]
fn changes_are_refused_while_the_app_says_so() {
    let h = Home::new();
    let mut s = Served::start(&h, r#","changes":false"#);
    let change = format!("/api/sessions/{}/reopen", h.slug);
    let r = s.post(&change, "{}");
    assert_eq!(r.status, 503);
    assert_eq!(r.header("retry-after"), Some("5"));
    assert!(r.body.contains("updating, try again in a moment"));
    assert_eq!(s.health()["changes"], false);
    // Whom the request is for and where it comes from are looked at first.
    for (host, origin, status) in [
        (s.own.as_str(), "http://evil.example", 403),
        (s.own.as_str(), "", 403),
        ("evil.example", "http://evil.example", 421),
    ] {
        let head = [
            ("Host", host),
            ("Origin", origin),
            ("Content-Type", "application/json"),
        ];
        let r = s.ask("POST", &change, &head, "{}");
        assert_eq!(r.status, status, "{host} from {origin:?}");
    }
    // Reading, saying the page is in use and trading a link go on.
    let r = s.ask("GET", "/api/sessions", &[("Host", &s.own)], "");
    assert_eq!(r.status, 200);
    assert_eq!(s.post("/use", r#"{"unsent":true}"#).status, 204);
    assert_eq!(s.post("/api/auth", r#"{"token":"nope"}"#).status, 401);

    // Lines it does not know are passed over.
    for line in [
        "not json",
        "",
        "[1]",
        r#"{"later":1}"#,
        r#"{"changes":"no"}"#,
    ] {
        s.say(line);
    }
    s.say(r#"{"changes":true}"#);
    assert!(soon(3 * SEC, || s.health()["changes"] == true));
    assert_eq!(s.post(&change, "{}").status, 401, "now only the sign-in");
    s.say(r#"{"changes":false}"#);
    assert!(soon(3 * SEC, || s.post(&change, "{}").status == 503));
}

#[test]
fn a_page_says_when_it_was_used() {
    let h = Home::new();
    let s = Served::start(&h, ON);
    for _ in 0..3 {
        s.ask("GET", "/api/sessions", &[("Host", &s.own)], "");
    }
    assert!(s.health()["last_use"].is_null(), "reading is not use");
    let r = s.post("/use", r#"{"unsent":true}"#);
    assert_eq!((r.status, r.body.as_str()), (204, ""));
    let v = s.health();
    assert!(v["last_use"].as_str().unwrap().ends_with('Z'));
    assert_eq!(v["unsent"], true);
    assert_eq!(s.post("/use", "{}").status, 400);
    assert_eq!(s.health()["unsent"], true);
    s.post("/use", r#"{"unsent":false}"#);
    assert_eq!(s.health()["unsent"], false);
}

/// Run it with this start line and nothing after it.
fn code(h: &Home, line: &str, fds: Option<[i32; 2]>) -> (Option<i32>, String) {
    let mut c = h.desk();
    if let Some(fds) = fds {
        hand_over(&mut c, fds);
    }
    c.args(["serve", "--from-app"])
        .stdin(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn(&mut c);
    let _ = child.stdin.take().unwrap().write_all(line.as_bytes());
    let status = ended(&mut child, 10 * SEC);
    let said = std::io::read_to_string(child.stderr.take().unwrap()).unwrap();
    (status.code(), said)
}

#[test]
fn a_wrong_start_line_or_listener_ends_it_with_64() {
    use std::os::fd::AsRawFd;
    let h = Home::new();
    let held = hold();
    let port = held[0].local_addr().unwrap().port();
    let fds = [held[0].as_raw_fd(), held[1].as_raw_fd()];
    let line = |agreement: i64, ports: &str, address: &str, rest: &str| {
        format!(r#"{{"agreement":{agreement},"ports":{ports},"address":"{address}"{rest}}}"#) + "\n"
    };
    let right = format!("http://drafting-desk.localhost:{port}");
    let good = line(1, "[3,4]", &right, ON);
    // Standard input ends straight after it, so a good one ends with 0.
    assert_eq!(code(&h, &good, Some(fds)).0, Some(0));
    assert_eq!(code(&h, "", Some(fds)).0, Some(0), "no start line at all");

    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let wide = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let wide_port = wide.local_addr().unwrap().port();
    let file = std::fs::File::open(&h.db).unwrap();
    let client = TcpStream::connect(held[0].local_addr().unwrap()).unwrap();
    for (why, line, fds) in [
        ("not JSON", "hello\n".into(), Some(fds)),
        ("agreement 2", line(2, "[3,4]", &right, ON), Some(fds)),
        ("one port", line(1, "[3]", &right, ON), Some(fds)),
        ("one twice", line(1, "[3,3]", &right, ON), Some(fds)),
        ("no changes", line(1, "[3,4]", &right, ""), Some(fds)),
        (
            "another tool's address",
            line(1, "[3,4]", &format!("http://floor.localhost:{port}"), ON),
            Some(fds),
        ),
        (
            "an address with a path",
            line(1, "[3,4]", &format!("{right}/x"), ON),
            Some(fds),
        ),
        (
            "a hostname that is a URL",
            line(
                1,
                "[3,4]",
                &right,
                &format!(r#"{ON},"hostname":"https://a.local""#),
            ),
            Some(fds),
        ),
        ("no listeners", good.clone(), None),
        (
            "a file",
            good.clone(),
            Some([held[0].as_raw_fd(), file.as_raw_fd()]),
        ),
        (
            "a connection",
            good.clone(),
            Some([held[0].as_raw_fd(), client.as_raw_fd()]),
        ),
        (
            "another port",
            good.clone(),
            Some([held[0].as_raw_fd(), other.as_raw_fd()]),
        ),
        (
            "every address",
            line(
                1,
                "[3,4]",
                &format!("http://drafting-desk.localhost:{wide_port}"),
                ON,
            ),
            Some([wide.as_raw_fd(), wide.as_raw_fd()]),
        ),
    ] {
        let (code, said) = code(&h, &line, fds);
        assert_eq!(code, Some(64), "{why}: {said}");
        assert!(said.trim_end().lines().last().is_some(), "{why}: no reason");
    }
}

/// A copy in safe mode has a name of its own. A trial has the tool's, and takes no change.
#[test]
fn in_safe_mode_a_copy_never_has_a_real_desks_name() {
    let h = Home::new();
    let safe = || {
        let mut c = h.desk();
        c.env("MILLRYTE_SAFE_MODE", "1");
        c
    };
    let copy = Served::named(safe(), "dd-1642", ON);
    for at in copy.at {
        assert_eq!(health(at, &copy.own).1["changes"], true);
    }
    let tools = format!("drafting-desk.localhost:{}", copy.port);
    assert_eq!(copy.ask("GET", "/", &[("Host", &tools)], "").status, 421);
    let shared = format!("127.0.0.1:{}", copy.port);
    let r = copy.ask("GET", "/wall", &[("Host", &shared)], "");
    let to = format!("http://{}/wall", copy.own);
    assert_eq!(r.header("location"), Some(to.as_str()));

    let mut trial = Served::named(safe(), "drafting-desk", r#","changes":false"#);
    assert_eq!(trial.health()["changes"], false);
    trial.say(r#"{"changes":true}"#);
    std::thread::sleep(SEC);
    assert_eq!(trial.health()["changes"], false, "a trial took changes");

    for (safe_mode, name, more) in [
        (true, "drafting-desk", ON),
        (true, "floor", ON),
        (true, "floor", r#","changes":false"#),
        (true, "a.b", ON),
        (
            true,
            "dd-1642",
            r#","changes":true,"hostname":"dd-1642.localhost""#,
        ),
        (false, "dd-1642", ON),
        (false, "floor", ON),
    ] {
        let mut s = Served::named(if safe_mode { safe() } else { h.desk() }, name, more);
        let code = ended(&mut s.child, 10 * SEC).code();
        assert_eq!(code, Some(64), "{name}{more}, safe mode {safe_mode}");
    }
}

#[test]
fn a_refused_store_ends_it_with_78() {
    use std::os::fd::AsRawFd;
    let h = Home::new();
    h.raw()
        .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
        .unwrap();
    let before = std::fs::read(&h.db).unwrap();
    let held = hold();
    let line = format!(
        r#"{{"agreement":1,"ports":[3,4],"address":"http://drafting-desk.localhost:{}"{ON}}}"#,
        held[0].local_addr().unwrap().port()
    ) + "\n";
    let (code, said) = code(&h, &line, Some([held[0].as_raw_fd(), held[1].as_raw_fd()]));
    assert_eq!(code, Some(78), "{said}");
    let last = said.trim_end().lines().last().unwrap();
    assert!(last.contains("reads up to"), "{said}");
    assert_eq!(std::fs::read(&h.db).unwrap(), before);
}

/// Ask for something and leave the request half sent.
fn half_a_request(s: &Served) -> TcpStream {
    let mut c = TcpStream::connect(s.at[1]).unwrap();
    c.set_read_timeout(Some(10 * SEC)).unwrap();
    write!(
        c,
        "POST /use HTTP/1.1\r\nHost: {0}\r\nOrigin: http://{0}\r\nContent-Type: application/json\r\nContent-Length: 15\r\n\r\n{{\"uns",
        s.own
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    c
}

/// `changes: false` holds from the moment it is said, also for a change whose first half
/// was already here.
#[test]
fn a_change_that_has_begun_is_refused_too() {
    let h = Home::new();
    let mut s = Served::start(&h, ON);
    s.health(); // It is up, and so looks at the first half at once.
    let mut c = TcpStream::connect(s.at[0]).unwrap();
    c.set_read_timeout(Some(10 * SEC)).unwrap();
    write!(
        c,
        "POST /api/sessions/{}/reopen HTTP/1.1\r\nHost: {1}\r\nOrigin: http://{1}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{",
        h.slug, s.own
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    s.say(r#"{"changes":false}"#);
    assert!(soon(5 * SEC, || s.health()["changes"] == false));
    c.write_all(b"}").unwrap();
    let r = reply(&mut c);
    assert_eq!(r.status, 503, "{}", r.body);
    assert_eq!(r.header("retry-after"), Some("5"));
}

fn finishes_what_it_is_answering(stop: impl FnOnce(&mut Served)) {
    let h = Home::new();
    let mut s = Served::start(&h, ON);
    s.health();
    let mut c = half_a_request(&s);
    stop(&mut s);
    std::thread::sleep(Duration::from_millis(500));
    c.write_all(b"ent\":true}").unwrap();
    let r = reply(&mut c);
    assert_eq!(r.status, 204, "the answer was cut off: {:?}", r.head);
    assert_eq!(ended(&mut s.child, 2 * SEC).code(), Some(0));
    assert!(!h.path("copy.db-wal").exists(), "the store was not closed");
}

#[test]
fn when_standard_input_ends_it_finishes_and_ends_with_0() {
    finishes_what_it_is_answering(|s| drop(s.child.stdin.take()));
}

#[test]
fn sigterm_means_the_same_and_a_second_one_nothing() {
    finishes_what_it_is_answering(|s| {
        s.term();
        std::thread::sleep(Duration::from_millis(100));
        s.term();
        s.term();
    });
}

#[test]
fn sigterm_before_the_start_line_ends_it_with_0() {
    use std::os::fd::AsRawFd;
    let h = Home::new();
    let (read, mut write) = std::io::pipe().unwrap();
    let mut c = h.desk();
    c.args(["serve", "--from-app"])
        .stdin(read.try_clone().unwrap());
    let mut child = spawn(&mut c);
    // On a busy machine the program can take seconds to begin. It has begun, and listens
    // for the signal, once it has taken the first byte of a start line that never ends.
    write.write_all(b" ").unwrap();
    let taken = || {
        let mut p = libc::pollfd {
            fd: read.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        unsafe { libc::poll(&mut p, 1, 0) == 0 }
    };
    assert!(soon(20 * SEC, taken), "it never read the start line");
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    let status = ended(&mut child, 5 * SEC);
    assert_eq!(status.code(), Some(0), "{status}");
}

#[test]
fn a_request_that_does_not_end_is_given_three_seconds() {
    let h = Home::new();
    let mut s = Served::start(&h, ON);
    s.health();
    let _c = half_a_request(&s);
    let start = Instant::now();
    drop(s.child.stdin.take());
    assert_eq!(ended(&mut s.child, 5 * SEC).code(), Some(0));
    assert!(start.elapsed() > 2 * SEC, "it did not wait");
}

#[test]
fn a_request_stuck_on_another_programs_write_does_not_hold_it() {
    let h = Home::new();
    let other = h.raw();
    other.pragma_update(None, "journal_mode", "DELETE").unwrap();
    let mut s = Served::start(&h, ON);
    s.health();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let mut c = TcpStream::connect(s.at[0]).unwrap();
    write!(c, "GET /api/sessions HTTP/1.1\r\nHost: {}\r\n\r\n", s.own).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop(s.child.stdin.take());
    assert_eq!(ended(&mut s.child, 4500 * SEC / 1000).code(), Some(0));
}

/// The app asks for a link and nothing answers at its service, or in safe mode it is not
/// even asked. Nothing the desk writes or answers may hold the link.
#[test]
fn a_link_that_cannot_be_sent_is_shown_nowhere() {
    for safe in [false, true] {
        let h = Home::new();
        let (bin, ran) = traps(&h, &["open", "xdg-open"]);
        let mut c = h.desk();
        c.env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("MILLRYTE_SAFE_MODE", if safe { "1" } else { "" })
            .stderr(Stdio::piped());
        // Even when it writes to a terminal.
        let screen = terminal(&mut c);
        let name = if safe { "dd-1642" } else { "drafting-desk" };
        let mut s = Served::named(c, name, ON);
        assert_eq!(s.health()["safe_mode"], safe);
        let errors = lines(s.child.stderr.take().unwrap());
        s.say(r#"{"open":"a-ticket"}"#);
        let said = errors.recv_timeout(8 * SEC).expect("one line to say so");
        assert!(said.starts_with("no sign-in link was sent"), "{said}");
        assert_eq!(said.contains("safe mode"), safe, "{said}");
        let v = s.health().to_string();
        drop(s.child.stdin.take());
        ended(&mut s.child, 5 * SEC);
        let mut seen = vec![v, said];
        seen.extend(errors.iter());
        assert_eq!(seen.len(), 2, "more than one line: {seen:?}");
        drop(s);
        seen.extend(lines(screen).iter());
        for text in &seen {
            let secret = text
                .split(|c: char| !c.is_ascii_hexdigit())
                .any(|w| w.len() >= 32);
            assert!(!secret && !text.contains("auth="), "{text}");
        }
        assert_eq!(seen.len(), 2, "it wrote to the terminal: {seen:?}");
        assert!(!ran.exists(), "it opened a browser");
    }
}

#[test]
fn from_app_takes_no_other_option() {
    let h = Home::new();
    for more in [
        ["--port", "7000"],
        ["--hostname", "a.local"],
        ["--developer", "x"],
    ] {
        let out = h
            .desk()
            .args(["serve", "--from-app"])
            .args(more)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{more:?}");
    }
}

/// By hand, with no app: standard input is closed and the desk stays up, at the loopback
/// address, with no name of its own.
#[test]
fn by_hand_it_serves_as_before() {
    let h = Home::new();
    let mut c = h.desk();
    c.args(["serve", "--port", "0", "--no-open"])
        .stdout(Stdio::piped());
    let mut child = spawn(&mut c);
    let out = lines(child.stdout.take().unwrap());
    let first = out.recv_timeout(10 * SEC).unwrap();
    let port: u16 = first
        .split("http://127.0.0.1:")
        .nth(1)
        .and_then(|s| s.split(' ').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("{first}"));
    assert!(!first.contains("auth="), "a link went to a pipe: {first}");
    std::thread::sleep(SEC);
    assert!(child.try_wait().unwrap().is_none(), "it ended by itself");
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    for host in ["127.0.0.1", "localhost"] {
        let (status, v) = health(at, &format!("{host}:{port}"));
        assert_eq!((status, v["changes"].as_bool()), (200, Some(true)));
    }
    let own = format!("drafting-desk.localhost:{port}");
    assert_eq!(ask(at, "GET", "/", &[("Host", &own)], "").status, 421);
    assert!(
        TcpStream::connect(("::1", port)).is_err(),
        "it took ::1 too"
    );
    child.kill().unwrap();
    child.wait().unwrap();
}
