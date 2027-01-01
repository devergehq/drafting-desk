//! The command line end to end: what an agent session actually types.

use assert_cmd::Command;
use predicates::str::contains;
use serde_json::Value;

struct Desk {
    dir: tempfile::TempDir,
}

impl Desk {
    fn new() -> Desk {
        Desk {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn cmd(&self) -> Command {
        let mut c = Command::cargo_bin("drafting-desk").unwrap();
        c.arg("--db").arg(self.dir.path().join("desk.db"));
        c
    }
    fn json(&self, args: &[&str]) -> Value {
        let out = self.cmd().args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn file(&self, name: &str, body: &str) -> String {
        let p = self.dir.path().join(name);
        std::fs::write(&p, body).unwrap();
        p.to_string_lossy().to_string()
    }
}

#[test]
fn an_agent_records_a_whole_package_and_exports_it() {
    let d = Desk::new();
    let ticket = d.file(
        "ticket.md",
        "Reviewers want to snooze a finding until the next round.",
    );
    let s = d.json(&[
        "session",
        "new",
        "--title",
        "Snooze a finding",
        "--ticket",
        "DEV-1290",
        "--source-file",
        &ticket,
    ]);
    let slug = s["slug"].as_str().unwrap().to_string();
    assert_eq!(slug, "dev-1290-snooze-a-finding");

    let r1 = d.json(&[
        "req",
        "add",
        "--session",
        &slug,
        "--kind",
        "story",
        "--origin",
        "ticket",
        "--quote",
        "snooze a finding",
        "--text",
        "A reviewer can snooze a finding",
    ]);
    assert_eq!(r1["ref"], "R-1");
    d.json(&[
        "req",
        "add",
        "--session",
        &slug,
        "--kind",
        "criterion",
        "--origin",
        "agent",
        "--text",
        "Snooze is recorded in history",
    ]);

    let mermaid = d.file(
        "s1.mmd",
        "stateDiagram-v2\n  [*] --> Open\n  Open --> Snoozed",
    );
    let sh = d.json(&[
        "sheet",
        "add",
        "--session",
        &slug,
        "--kind",
        "state",
        "--title",
        "Finding lifecycle",
        "--mermaid-file",
        &mermaid,
        "--req",
        "R-1:shows the snooze transition",
    ]);
    assert_eq!(sh["ref"], "S-1");

    let dec = d.json(&[
        "decision",
        "add",
        "--session",
        &slug,
        "--title",
        "Where the snooze lives",
        "--chosen",
        "Status column: one place to read",
        "--rejected",
        "Snoozes table: history for free :: every read needs a join",
        "--req",
        "R-1",
    ]);
    assert_eq!(dec["ref"], "D-1");

    let cov = d.json(&["coverage", "--session", &slug]);
    assert_eq!(cov["total"], 2);
    assert_eq!(cov["covered"], 1);
    assert_eq!(cov["gaps"][0], "R-2");
    d.cmd()
        .args(["coverage", "--session", &slug, "--strict"])
        .assert()
        .code(3);

    let amended = d.json(&[
        "req",
        "amend",
        "--session",
        &slug,
        "R-1",
        "--text",
        "Only the reviewer can snooze a finding",
        "--reason",
        "Authors would hide their own findings",
    ]);
    assert_eq!(amended["revision"], 2);

    let repo = tempfile::tempdir().unwrap();
    let report = d.json(&[
        "export",
        "--session",
        &slug,
        "--repo",
        repo.path().to_str().unwrap(),
    ]);
    assert_eq!(report["unconfirmed"], true);
    let dir = repo.path().join("docs/desk").join(&slug);
    let pr = std::fs::read_to_string(dir.join("pr-section.md")).unwrap();
    assert!(pr.contains("Deviations from plan"), "{pr}");
    assert!(std::fs::read_to_string(dir.join("sheets/S-1.md"))
        .unwrap()
        .contains("```mermaid"));

    d.cmd()
        .args(["verify", dir.to_str().unwrap()])
        .assert()
        .success()
        .stdout(contains("\"ok\": true"));
    std::fs::write(dir.join("README.md"), "# edited").unwrap();
    d.cmd()
        .args(["verify", dir.to_str().unwrap()])
        .assert()
        .code(4)
        .stdout(contains("README.md"));

    let list = d.json(&["session", "list"]);
    assert_eq!(list["sessions"][0]["state"], "exported");
}

#[test]
fn a_sheet_with_no_requirement_is_refused_with_a_fix() {
    let d = Desk::new();
    let slug = d.json(&["session", "new", "--title", "Idea"])["slug"]
        .as_str()
        .unwrap()
        .to_string();
    d.json(&[
        "req",
        "add",
        "--session",
        &slug,
        "--kind",
        "story",
        "--origin",
        "developer",
        "--text",
        "x",
    ]);
    d.cmd()
        .args([
            "sheet",
            "add",
            "--session",
            &slug,
            "--kind",
            "erd",
            "--title",
            "Tables",
        ])
        .assert()
        .failure()
        .stderr(contains(
            "must link to at least one requirement; pass --req R-n",
        ));
    d.cmd()
        .args([
            "decision",
            "add",
            "--session",
            &slug,
            "--title",
            "T",
            "--chosen",
            "A",
        ])
        .assert()
        .failure()
        .stderr(contains("a decision must link to at least one requirement"));
}

#[test]
fn a_rejected_option_without_a_reason_is_refused() {
    let d = Desk::new();
    let slug = d.json(&["session", "new", "--title", "Idea"])["slug"]
        .as_str()
        .unwrap()
        .to_string();
    d.json(&[
        "req",
        "add",
        "--session",
        &slug,
        "--kind",
        "story",
        "--origin",
        "developer",
        "--text",
        "x",
    ]);
    d.cmd()
        .args([
            "decision",
            "add",
            "--session",
            &slug,
            "--title",
            "T",
            "--chosen",
            "A",
            "--rejected",
            "B: other",
            "--req",
            "R-1",
        ])
        .assert()
        .failure()
        .stderr(contains("needs the reason it lost"));
}

#[test]
fn the_cli_has_no_close_or_reopen_command() {
    let d = Desk::new();
    for args in [
        vec!["session", "close", "--session", "x"],
        vec!["session", "reopen", "--session", "x"],
        vec!["close", "x"],
        vec!["reopen", "x"],
    ] {
        d.cmd()
            .args(&args)
            .assert()
            .failure()
            .stderr(contains("unrecognized subcommand"));
    }
    let help = d.cmd().args(["session", "--help"]).output().unwrap();
    let help = String::from_utf8_lossy(&help.stdout).to_lowercase();
    assert!(!help.contains("  close"), "{help}");
    assert!(!help.contains("reopen"), "{help}");
}

/// A session the developer has closed, through the store as the server does.
fn closed(d: &Desk, outcome: drafting_desk_store::Outcome) -> String {
    let s = d.json(&[
        "session",
        "new",
        "--title",
        "Snooze a finding",
        "--ticket",
        "DEV-1290",
    ]);
    let slug = s["slug"].as_str().unwrap().to_string();
    d.json(&[
        "req",
        "add",
        "--session",
        &slug,
        "--kind",
        "criterion",
        "--origin",
        "ticket",
        "--text",
        "A snoozed finding comes back next round",
    ]);
    d.json(&["say", "--session", &slug, "Unread when it closed."]);
    let mut store = drafting_desk_store::Store::open(&d.dir.path().join("desk.db")).unwrap();
    store
        .close_session(&slug, outcome, "PR merged", "dev")
        .unwrap();
    slug
}

#[test]
fn a_closed_session_refuses_agent_writes_with_a_message_naming_the_outcome() {
    let d = Desk::new();
    let slug = closed(&d, drafting_desk_store::Outcome::Shipped);
    for args in [
        vec!["say", "--session", &slug, "one more thing"],
        vec![
            "req",
            "add",
            "--session",
            &slug,
            "--kind",
            "criterion",
            "--origin",
            "agent",
            "--text",
            "More",
        ],
        vec![
            "session",
            "set",
            "--session",
            &slug,
            "--pr",
            "https://example.com/pull/1",
        ],
        vec![
            "session",
            "suggest-close",
            "--session",
            &slug,
            "--outcome",
            "shipped",
            "--reason",
            "done",
        ],
        vec!["activity", "--session", &slug, "Working on it"],
    ] {
        d.cmd()
            .args(&args)
            .assert()
            .failure()
            .stderr(contains(format!("session {slug} is closed (shipped ")))
            .stderr(contains("ask the developer to reopen it"));
    }
    let dropped = Desk::new();
    let s2 = closed(&dropped, drafting_desk_store::Outcome::Dropped);
    dropped
        .cmd()
        .args(["say", "--session", &s2, "hello"])
        .assert()
        .failure()
        .stderr(contains("is closed (dropped "));
}

#[test]
fn reads_still_work_on_a_closed_session() {
    let d = Desk::new();
    let slug = closed(&d, drafting_desk_store::Outcome::Shipped);
    let show = d.json(&["session", "show", &slug]);
    assert_eq!(show["session"]["closed"]["outcome"], "shipped");
    assert_eq!(show["session"]["closed"]["note"], "PR merged");
    let desk = d.json(&["session", "desk", &slug]);
    assert_eq!(desk["closes"][0]["event"], "closed");
    d.json(&["coverage", "--session", &slug]);
    d.json(&["section", "list", "--session", &slug]);
    d.json(&["point", "list", "--session", &slug]);
    let list = d.json(&["session", "list"]);
    assert_eq!(list["sessions"][0]["closed"]["outcome"], "shipped");
}

#[test]
fn inbox_wait_on_a_closed_session_returns_closed_at_once() {
    let d = Desk::new();
    let slug = closed(&d, drafting_desk_store::Outcome::Shipped);
    let started = std::time::Instant::now();
    let v = d.json(&["inbox", "--session", &slug, "--wait"]);
    assert!(started.elapsed().as_secs() < 5, "it waited");
    assert_eq!(v["closed"]["outcome"], "shipped");
    assert_eq!(v["timed_out"], false);
    assert!(v["next"].as_str().unwrap().contains("stop listening"));
}

#[test]
fn reopen_re_enables_writes_and_keeps_the_history() {
    let d = Desk::new();
    let slug = closed(&d, drafting_desk_store::Outcome::Dropped);
    let mut store = drafting_desk_store::Store::open(&d.dir.path().join("desk.db")).unwrap();
    let s = store.reopen_session(&slug, "dev").unwrap();
    assert!(s.closed.is_none());
    d.json(&["say", "--session", &slug, "Back on it."]);
    let desk = d.json(&["session", "desk", &slug]);
    let events: Vec<&str> = desk["closes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["event"].as_str().unwrap())
        .collect();
    assert_eq!(events, ["closed", "reopened"]);
    assert_eq!(desk["closes"][0]["outcome"], "dropped");
    assert!(desk["closes"][1]["at"].as_str().unwrap() >= desk["closes"][0]["at"].as_str().unwrap());
}

#[test]
fn the_agent_can_suggest_closing_but_the_session_stays_open() {
    let d = Desk::new();
    let s = d.json(&[
        "session", "new", "--title", "Snooze", "--ticket", "DEV-1290",
    ]);
    let slug = s["slug"].as_str().unwrap();
    d.json(&[
        "session",
        "suggest-close",
        "--session",
        slug,
        "--outcome",
        "shipped",
        "--reason",
        "PR #18 merged",
    ]);
    let desk = d.json(&["session", "desk", slug]);
    let m = desk["messages"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(m["intent"], "suggest_close");
    assert_eq!(m["option"], "shipped");
    assert_eq!(m["body"], "PR #18 merged");
    assert!(d.json(&["session", "show", slug])["session"]["closed"].is_null());
    d.cmd()
        .args([
            "session",
            "suggest-close",
            "--session",
            slug,
            "--outcome",
            "finished",
            "--reason",
            "x",
        ])
        .assert()
        .failure()
        .stderr(contains("shipped or dropped"));
}

#[test]
fn session_set_pr_takes_an_https_url_only() {
    let d = Desk::new();
    let s = d.json(&[
        "session", "new", "--title", "Snooze", "--ticket", "DEV-1290",
    ]);
    let slug = s["slug"].as_str().unwrap();
    let v = d.json(&[
        "session",
        "set",
        "--session",
        slug,
        "--pr",
        "https://github.com/example/repo/pull/18",
    ]);
    assert_eq!(v["pr_url"], "https://github.com/example/repo/pull/18");
    for bad in [
        "http://example.com/pull/1",
        "javascript:alert(1)",
        "github.com/x/pull/1",
        "https://",
    ] {
        d.cmd()
            .args(["session", "set", "--session", slug, "--pr", bad])
            .assert()
            .failure()
            .stderr(contains("must be an https URL"));
    }
    let v = d.json(&["session", "set", "--session", slug, "--pr", ""]);
    assert!(v["pr_url"].is_null());
}

#[test]
fn there_is_no_confirm_command() {
    let d = Desk::new();
    d.cmd()
        .args(["confirm", "R-1"])
        .assert()
        .failure()
        .stderr(contains("unrecognized subcommand"));
    let help = d.cmd().arg("--help").output().unwrap();
    assert!(!String::from_utf8_lossy(&help.stdout)
        .to_lowercase()
        .contains("confirm "));
}

fn desk_session(d: &Desk) -> String {
    let s = d.json(&[
        "session",
        "new",
        "--title",
        "Kitchen orders as a list of cards",
        "--ticket",
        "DEV-4272",
    ]);
    let slug = s["slug"].as_str().unwrap().to_string();
    d.json(&[
        "req",
        "add",
        "--session",
        &slug,
        "--kind",
        "criterion",
        "--origin",
        "ticket",
        "--text",
        "Accept on the card lets the kitchen start cooking; Decline sends the order back",
    ]);
    slug
}

#[test]
fn the_agent_puts_an_open_point_with_costs_on_the_desk() {
    let d = Desk::new();
    let slug = desk_session(&d);
    let opts = d.file(
        "opts.json",
        r#"[{"label":"i","title":"A summary on the status feed","cost":"Every tablet gets it","undo":"Harder: a feed change"},
            {"label":"ii","title":"On the order stream","cost":"Sent only with the order","undo":"Easier: local to the new stream"}]"#,
    );
    let q = d.json(&[
        "point",
        "add",
        "--session",
        &slug,
        "--section",
        "backend",
        "--label",
        "1b",
        "--title",
        "What travels: the table details",
        "--question",
        "Where do the table details travel?",
        "--options-file",
        &opts,
        "--req",
        "R-1",
    ]);
    assert_eq!(q["ref"], "Q-1");
    let desk = d.json(&["session", "desk", &slug]);
    let p = &desk["points"][0];
    assert_eq!(p["label"], "1b");
    assert_eq!(p["state"], "open");
    assert_eq!(p["options"][1]["undo"], "Easier: local to the new stream");
    assert_eq!(desk["criteria"][0]["state"], "open");
}

#[test]
fn a_decision_resolves_an_open_point_through_the_cli() {
    let d = Desk::new();
    let slug = desk_session(&d);
    d.json(&[
        "point",
        "add",
        "--session",
        &slug,
        "--section",
        "backend",
        "--title",
        "Accept / Decline path",
        "--question",
        "How does Accept reach the kitchen?",
        "--option",
        "A: A plain button press",
        "--option",
        "B: Accept this order",
        "--req",
        "R-1",
    ]);
    let decide = |chosen: &str| {
        d.cmd()
            .args([
                "decision",
                "add",
                "--session",
                &slug,
                "--title",
                "Too early",
            ])
            .args(["--chosen", chosen, "--req", "R-1", "--resolves", "Q-1"])
            .assert()
            .failure()
    };
    decide("B: Accept this order").stderr(contains("Q-1 has no answer from the developer yet"));
    let out = d.json(&[
        "point",
        "heard",
        "--session",
        &slug,
        "Q-1",
        "--option",
        "B",
        "--said",
        "The second one.",
    ]);
    assert_eq!(out["heard"]["option"], "B");
    let desk = d.json(&["session", "desk", &slug]);
    assert_eq!(desk["points"][0]["state"], "open");
    assert_eq!(desk["points"][0]["heard"]["words"], "The second one.");
    decide("B: Accept this order").stderr(contains("waits for their yes on the desk"));
    // No command can say yes for the developer.
    let id = out["heard"]["id"].as_i64().unwrap();
    drafting_desk_store::Store::open(&d.dir.path().join("desk.db"))
        .unwrap()
        .answer_heard(&slug, "Q-1", id, true)
        .unwrap();
    // Nor can one withdraw what they answered: it asks them.
    let out = d.json(&[
        "withdraw",
        "--session",
        &slug,
        "Q-1",
        "--reason",
        "Too early",
    ]);
    assert_eq!(out["waits"], "Q-1");
    assert_eq!(
        out["note"],
        "The developer has answered Q-1, so it stays until they agree. They are asked on the desk."
    );
    let desk = d.json(&["session", "desk", &slug]);
    assert_eq!(desk["points"][0]["state"], "answered");
    assert_eq!(desk["points"][0]["withdrawal"]["reason"], "Too early");
    decide("A: A plain button press").stderr(contains(
        "The developer chose B on Q-1, and this decision chooses A.",
    ));
    let pkg = d.json(&["session", "show", &slug]);
    assert!(pkg["decisions"].as_array().unwrap().is_empty());
    let r = d.json(&[
        "decision",
        "add",
        "--session",
        &slug,
        "--title",
        "Accept reaches the kitchen as an intent",
        "--chosen",
        "B: Accept this order",
        "--rejected",
        "A: A plain button press :: a stale tap lands on a changed order",
        "--req",
        "R-1",
        "--resolves",
        "Q-1",
    ]);
    assert_eq!(r["resolves"], "Q-1");
    let desk = d.json(&["session", "desk", &slug]);
    assert_eq!(desk["points"][0]["state"], "resolved");
    assert_eq!(desk["points"][0]["resolved_by"], "D-1");
    // A second decision cannot resolve it again, and is not written.
    d.cmd()
        .args([
            "decision",
            "add",
            "--session",
            &slug,
            "--title",
            "again",
            "--chosen",
            "A: x",
            "--req",
            "R-1",
            "--resolves",
            "Q-1",
        ])
        .assert()
        .failure()
        .stderr(contains("already resolved"));
    let pkg = d.json(&["session", "show", &slug]);
    assert_eq!(pkg["decisions"].as_array().unwrap().len(), 1);

    // Withdrawn again, the question is open, and the answer names it.
    let out = d.json(&[
        "withdraw",
        "--session",
        &slug,
        "D-1",
        "--reason",
        "asked too early",
    ]);
    assert_eq!(out["withdrawn"], "D-1");
    assert_eq!(
        out["open_again"],
        serde_json::json!([{ "question": "Q-1", "choice": "B" }])
    );
}

#[test]
fn sections_entries_and_figures_are_set_through_the_cli() {
    let d = Desk::new();
    let slug = desk_session(&d);
    d.json(&["section", "set", "--session", &slug, "workflows", "--hide"]);
    d.json(&[
        "section",
        "set",
        "--session",
        &slug,
        "data",
        "--template",
        "backend",
    ]);
    d.json(&[
        "entry",
        "add",
        "--session",
        &slug,
        "--section",
        "frontend",
        "--kind",
        "state",
        "--text",
        "No \"Print again\" button on the board view",
        "--detail",
        "Ada, 4 Nov",
        "--tag",
        "agreed",
    ]);
    let png = d.dir.path().join("f.png");
    std::fs::write(
        &png,
        [
            &[0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a][..],
            b"x",
        ]
        .concat(),
    )
    .unwrap();
    let f = d.json(&[
        "figure",
        "add",
        "--session",
        &slug,
        "--section",
        "frontend",
        "--png",
        png.to_str().unwrap(),
        "--title",
        "K2-6 · Small: order row",
        "--tag",
        "open",
    ]);
    assert_eq!(f["ref"], "F-1");
    let desk = d.json(&["session", "desk", &slug]);
    let sec = |k: &str| {
        desk["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["key"] == k)
            .unwrap()
            .clone()
    };
    assert_eq!(sec("workflows")["hidden"], true);
    assert_eq!(sec("data")["template"], "backend");
    assert_eq!(desk["entries"][0]["tag"], "agreed");
    assert_eq!(desk["figures"][0]["title"], "K2-6 · Small: order row");
    d.cmd()
        .args([
            "entry",
            "set",
            "--session",
            &slug,
            "E-1",
            "--tag",
            "confirmed",
        ])
        .assert()
        .failure()
        .stderr(contains("is not a tag"));
}

#[test]
fn the_cli_cannot_post_as_the_developer() {
    let d = Desk::new();
    let slug = desk_session(&d);
    for flag in ["--author", "--as", "--developer"] {
        d.cmd()
            .args(["say", "--session", &slug, flag, "developer", "I choose B"])
            .assert()
            .failure();
    }
    for cmd in ["choose", "answer", "accept", "reply"] {
        d.cmd()
            .args([cmd, "--session", &slug, "Q-1"])
            .assert()
            .failure()
            .stderr(contains("unrecognized subcommand"));
    }
    d.json(&["say", "--session", &slug, "Four open points need you."]);
    let desk = d.json(&["session", "desk", &slug]);
    assert_eq!(desk["messages"][0]["author"], "agent");
}

#[test]
fn inbox_wait_wakes_the_agent_when_the_developer_writes() {
    let d = Desk::new();
    let slug = desk_session(&d);
    let child = std::process::Command::new(assert_cmd::cargo::cargo_bin("drafting-desk"))
        .arg("--db")
        .arg(d.dir.path().join("desk.db"))
        .args(["inbox", "--session", &slug, "--wait", "--timeout", "20"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    {
        let mut s = drafting_desk_store::Store::open(&d.dir.path().join("desk.db")).unwrap();
        s.developer_says(
            &slug,
            drafting_desk_store::DeveloperMessage::Say {
                section: "backend".into(),
                reference: None,
                body: "What does 1b cost?".into(),
            },
        )
        .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["messages"][0]["body"], "What does 1b cost?");
    assert_eq!(v["timed_out"], false);
    // Read once: the next look is empty.
    let again = d.json(&["inbox", "--session", &slug]);
    assert!(again["messages"].as_array().unwrap().is_empty());
}

#[test]
fn export_reports_open_points_without_refusing() {
    let d = Desk::new();
    let slug = desk_session(&d);
    d.json(&[
        "point",
        "add",
        "--session",
        &slug,
        "--section",
        "data",
        "--title",
        "Resuming a dropped link",
        "--question",
        "Resume with no gap or duplicate?",
        "--option",
        "A: Epoch",
        "--option",
        "B: Replay",
    ]);
    let repo = tempfile::tempdir().unwrap();
    let r = d.json(&[
        "export",
        "--session",
        &slug,
        "--repo",
        repo.path().to_str().unwrap(),
    ]);
    assert_eq!(r["open_points"][0], "Q-1");
    let manifest = std::fs::read_to_string(
        repo.path()
            .join("docs/desk")
            .join(&slug)
            .join("package.json"),
    )
    .unwrap();
    assert!(
        !manifest.contains("open_points"),
        "the package format is unchanged"
    );
}

#[test]
fn entry_add_explains_every_argument() {
    let d = Desk::new();
    let out = d.cmd().args(["entry", "add", "--help"]).output().unwrap();
    let help = String::from_utf8_lossy(&out.stdout);
    for line in help.lines().filter(|l| l.trim_start().starts_with("--")) {
        let explained = line
            .split_once('>')
            .map(|(_, rest)| rest.trim())
            .unwrap_or("");
        assert!(!explained.is_empty(), "no help text: {line}");
    }
    assert!(help.contains("Add a note to a section's page"), "{help}");
}

#[test]
fn the_binary_reports_its_version() {
    let d = Desk::new();
    d.cmd()
        .arg("--version")
        .assert()
        .success()
        .stdout(contains(env!("CARGO_PKG_VERSION")));
    assert_eq!(env!("CARGO_PKG_VERSION"), "0.25.0");
}

#[test]
fn inbox_wait_shows_the_agent_as_listening_while_it_waits() {
    let d = Desk::new();
    let slug = desk_session(&d);
    let before = d.json(&["session", "desk", &slug]);
    assert_eq!(before["activity"]["state"], "not_listening");
    let child = std::process::Command::new(assert_cmd::cargo::cargo_bin("drafting-desk"))
        .arg("--db")
        .arg(d.dir.path().join("desk.db"))
        .args(["inbox", "--session", &slug, "--wait", "--timeout", "3"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let during = d.json(&["session", "desk", &slug]);
    assert_eq!(during["activity"]["listening"], true);
    // The session has a requirement to confirm, so a listening agent waits for the developer.
    assert_eq!(during["activity"]["state"], "waiting_for_you");
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
}

#[test]
fn activity_sets_the_line_the_strip_shows_and_clear_removes_it() {
    let d = Desk::new();
    let slug = desk_session(&d);
    let set = d.json(&[
        "activity",
        "--session",
        &slug,
        "--section",
        "requirements",
        "--item",
        "R-1",
        "Splitting R-1 into two criteria",
    ]);
    assert_eq!(set["state"], "working");
    assert_eq!(set["on"]["text"], "Splitting R-1 into two criteria");
    assert_eq!(set["on"]["ref"], "R-1");
    let cleared = d.json(&["activity", "--session", &slug, "--clear"]);
    assert_eq!(cleared["on"], Value::Null);
    assert_eq!(cleared["state"], "not_listening");
}

#[test]
fn activity_confirms_nothing_and_takes_no_confirm_flag() {
    let d = Desk::new();
    let slug = desk_session(&d);
    d.cmd()
        .args([
            "activity",
            "--session",
            &slug,
            "--confirm",
            "R-1",
            "Confirming R-1",
        ])
        .assert()
        .failure();
    d.json(&[
        "activity",
        "--session",
        &slug,
        "--item",
        "R-1",
        "Confirming R-1",
    ]);
    let pkg = d.json(&["session", "show", &slug]);
    assert_eq!(pkg["requirements"][0]["status"], "proposed");
}

#[test]
fn activity_explains_every_argument() {
    let d = Desk::new();
    let help = d.cmd().args(["activity", "--help"]).output().unwrap();
    let text = String::from_utf8_lossy(&help.stdout);
    for line in ["--section", "--item", "--clear", "Writing up D-6"] {
        assert!(text.contains(line), "help is missing {line}:\n{text}");
    }
}

#[test]
fn the_agent_sets_a_tile_summary_a_message_label_a_figure_point_and_a_code_ref() {
    let d = Desk::new();
    let slug = desk_session(&d);
    d.json(&[
        "section",
        "set",
        "--session",
        &slug,
        "backend",
        "--summary",
        "1a: full orders, changed lines or day sheets",
    ]);
    let q = d.json(&[
        "point",
        "add",
        "--session",
        &slug,
        "--section",
        "frontend",
        "--label",
        "4",
        "--title",
        "Stale tap",
        "--question",
        "What does a stale tap do?",
        "--option",
        "A: Nothing",
        "--option",
        "B: Say so",
        "--req",
        "R-1",
    ])["ref"]
        .as_str()
        .unwrap()
        .to_string();
    let png = d.dir.path().join("f.png");
    std::fs::write(&png, [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0]).unwrap();
    let png = png.to_string_lossy().to_string();
    d.json(&[
        "figure",
        "add",
        "--session",
        &slug,
        "--section",
        "frontend",
        "--png",
        &png,
        "--title",
        "K2-6",
        "--point",
        &q,
    ]);
    d.json(&[
        "figure",
        "add",
        "--session",
        &slug,
        "--section",
        "frontend",
        "--png",
        &png,
        "--title",
        "K2-7",
    ]);
    d.json(&["figure", "set", "--session", &slug, "F-2", "--point", &q]);
    d.json(&[
        "say",
        "--session",
        &slug,
        "--section",
        "backend",
        "--label",
        "corrected question",
        "Corrected.",
    ]);
    d.json(&[
        "ref",
        "add",
        "--session",
        &slug,
        "src/orders.rs:120-150",
        "--note",
        "local Accept / Decline",
    ]);

    let desk = d.json(&["session", "desk", &slug]);
    let backend = desk["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "backend")
        .unwrap();
    assert_eq!(
        backend["summary"],
        "1a: full orders, changed lines or day sheets"
    );
    assert_eq!(desk["figures"][0]["point"], q.as_str());
    assert_eq!(desk["figures"][1]["point"], q.as_str());
    assert_eq!(desk["messages"][0]["label"], "corrected question");
    let e = &desk["entries"][0];
    assert_eq!(
        (
            e["section"].as_str(),
            e["text"].as_str(),
            e["detail"].as_str()
        ),
        (
            Some("backend"),
            Some("src/orders.rs:120-150"),
            Some("local Accept / Decline")
        )
    );

    d.cmd()
        .args(["ref", "add", "--session", &slug, "main.rs"])
        .assert()
        .failure()
        .stderr(contains("path:line"));
}

#[test]
fn linear_links_import_and_a_refresh_plans_then_records() {
    let d = Desk::new();
    d.json(&["project", "new", "trams", "--title", "Tram timetable"]);
    let slug = d.json(&[
        "session",
        "new",
        "--title",
        "Data",
        "--project",
        "trams",
        "--area",
        "data",
    ])["slug"]
        .as_str()
        .unwrap()
        .to_string();
    let items = d.file(
        "items.json",
        r#"{"requirements":[{"kind":"functional","origin":"ticket","text":"x"}],
            "decisions":[{"title":"T","chosen":{"label":"a"},"req":["R-1"]}]}"#,
    );
    d.json(&["import", "--session", &slug, "--file", &items]);
    let dir = d.dir.path().join("areas");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    std::fs::write(
        dir.join("data/linear-links.jsonl"),
        "{\"item\":\"data/D-1\",\"linear\":\"ABC-1\",\"kind\":\"ticket\",\"role\":\"implemented-by\",\"note\":\"\"}\n\
         {\"item\":\"data/D-1\",\"linear\":null,\"kind\":null,\"role\":\"needs-ticket\",\"note\":\"gap\"}\n",
    )
    .unwrap();
    let dir = dir.to_string_lossy().to_string();
    let r = d.json(&["linear", "import", "--project", "trams", "--dir", &dir]);
    assert_eq!(
        (r["links"].as_u64(), r["gaps"].as_u64()),
        (Some(2), Some(1))
    );

    let plan = d.json(&[
        "linear",
        "refresh",
        "--project",
        "trams",
        "--workspace",
        "w",
    ]);
    let call = &plan["calls"][0];
    assert_eq!(call["tool"], "linear_get_issues");
    assert_eq!(call["args"]["ids"], serde_json::json!(["ABC-1"]));
    assert_eq!(call["args"]["workspace"], "w");
    let out = call["args"]["outputPath"].as_str().unwrap().to_string();
    std::fs::write(
        &out,
        r#"{"issues":[{"identifier":"ABC-1","title":"Build","url":"https://linear.app/x","state":{"name":"Todo","type":"unstarted"},"assignee":null,"projectMilestone":{"name":"Part 1"}}]}"#,
    )
    .unwrap();
    // The plan's own last line records the results.
    let then: Vec<String> = serde_json::from_value(plan["then"].clone()).unwrap();
    let r = d.json(&then[3..].iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(r["files"][0]["stored"], 1);
    let m = d.json(&["linear", "show", "--project", "trams", "--area", "data"]);
    assert_eq!(m["links"][0]["ticket"]["milestone"], "Part 1");

    // A closed area is skipped by --dir and named, and refused when asked for by itself.
    drafting_desk_store::Store::open(&d.dir.path().join("desk.db"))
        .unwrap()
        .close_session(&slug, drafting_desk_store::Outcome::Shipped, "", "dev")
        .unwrap();
    let r = d.json(&["linear", "import", "--project", "trams", "--dir", &dir]);
    assert_eq!(r["skipped_closed"], serde_json::json!(["data"]));
    let file = format!("{dir}/data/linear-links.jsonl");
    d.cmd()
        .args(["linear", "import", "--project", "trams", "--area", "data"])
        .args(["--file", &file])
        .assert()
        .failure()
        .stderr(contains("is closed"));

    // One bad file among several records nothing.
    let bad = d.file("bad.json", "{}");
    d.cmd()
        .args([
            "linear",
            "refresh",
            "--project",
            "trams",
            "--file",
            &out,
            "--file",
            &bad,
        ])
        .assert()
        .failure()
        .stderr(contains("bad.json"));
}

/// What looks like a key or a mail address stops an export, with the place and not the value.
/// `--accept-findings` with its code writes it all the same, and `--with-source` adds the ticket's own text.
#[test]
fn an_export_stops_at_what_looks_like_a_mail_address() {
    let d = Desk::new();
    let made = d.json(&[
        "session",
        "new",
        "--title",
        "Stops",
        "--source-text",
        "In the ticket's own words.",
    ]);
    let slug = made["slug"].as_str().unwrap().to_string();
    d.json(&[
        "req",
        "add",
        "--session",
        &slug,
        "--kind",
        "functional",
        "--origin",
        "agent",
        "--text",
        "Ask nora@trams.org",
    ]);
    let repo = tempfile::tempdir().unwrap();
    let args = [
        "export",
        "--session",
        &slug,
        "--repo",
        repo.path().to_str().unwrap(),
    ];
    let out = d.cmd().args(args).assert().failure().get_output().clone();
    let said = String::from_utf8_lossy(&out.stderr) + String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("Nothing was exported. R-1, text: looks like a mail address."),
        "{said}"
    );
    assert!(!said.contains("nora"), "{said}");
    assert_eq!(std::fs::read_dir(repo.path()).unwrap().count(), 0);

    let (_, code) = said.rsplit_once("--accept-findings ").unwrap();
    let mut all = args.to_vec();
    all.push("--accept-findings");
    // Never without saying for what.
    d.cmd().args(&all).assert().failure();
    all.push(&code[..8]);
    let report = d.json(&all);
    assert_eq!(report["accepted"][0]["places"][0], "R-1, text");
    assert!(report["source"].as_str().unwrap().contains("--with-source"));
    all.push("--with-source");
    let report = d.json(&all);
    assert!(report.get("source").is_none(), "{report}");
    let readme = repo.path().join("docs/desk").join(&slug).join("README.md");
    assert!(std::fs::read_to_string(readme)
        .unwrap()
        .contains("In the ticket's own words."));
}

/// Every command that edits: once the developer confirmed the item, it says that it only asked.
#[test]
fn an_edit_of_something_confirmed_says_that_it_waits() {
    let d = Desk::new();
    let run = |args: &[&str]| -> Value {
        let out = d.cmd().args(args).assert().success();
        serde_json::from_slice(&out.get_output().stdout).unwrap()
    };
    run(&["project", "new", "trams", "--title", "City Tram Timetable"]);
    let area = ["session", "new", "--title", "Stops", "--project", "trams"];
    let made = run(&[&area[..], &["--area", "stops", "--source-text", "An area."]].concat());
    let s = made["slug"].as_str().unwrap().to_string();
    let file = |name: &str, text: &str| {
        let p = d.dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p.to_string_lossy().into_owned()
    };
    let first = file(
        "area.json",
        r#"{"requirements": [{"kind": "functional", "origin": "agent", "text": "A stop has a name."},
            {"kind": "functional", "origin": "agent", "text": "A stop has a roof."}],
            "decisions": [{"title": "Glass", "context": "", "chosen": {"label": "glass"}, "rejected": [], "req": ["R-1"]}],
            "sheets": [{"kind": "workflow", "title": "Boarding", "body": "Old.", "req": ["R-1"]}]}"#,
    );
    run(&["import", "--session", &s, "--file", &first]);
    let mut store = drafting_desk_store::Store::open(&d.dir.path().join("desk.db")).unwrap();
    store.confirm_all(&s, "developer").unwrap();
    let before = store.package(&s).unwrap();
    let body = file("new.md", "New.");
    let edits: [(&str, Vec<&str>); 5] = [
        (
            "R-1",
            vec![
                "req",
                "amend",
                "--session",
                &s,
                "R-1",
                "--text",
                "Two names.",
                "--reason",
                "Towns",
            ],
        ),
        (
            "R-2",
            vec!["req", "intent", "--session", &s, "R-2", "Any roof."],
        ),
        (
            "S-1",
            vec![
                "sheet",
                "revise",
                "--session",
                &s,
                "--reason",
                "It was old.",
                "S-1",
                "--body-file",
                &body,
            ],
        ),
        ("D-1", vec!["link", "--session", &s, "D-1", "--req", "R-2"]),
        (
            "D-1",
            vec![
                "ref",
                "add",
                "--session",
                &s,
                "D-1",
                "--to",
                "stops/S-1",
                "--role",
                "depends",
            ],
        ),
    ];
    for (item, args) in edits {
        let said = run(&args);
        assert_eq!(said["waits"], item, "{args:?}: {said}");
        assert_eq!(
            said["note"],
            format!(
                "The developer confirmed {item}. It stays as it is until they agree to your edit."
            )
        );
    }
    // Back to the text in force: the question goes, and the command does not say that it edited.
    let back = ["--text", "A stop has a name.", "--reason", "As it was"];
    let said = run(&[&["req", "amend", "--session", &s, "R-1"][..], &back].concat());
    assert_eq!(said["waits"], Value::Null, "{said}");
    assert_eq!(said.get("revision"), None, "{said}");
    assert_eq!(
        said["note"],
        "R-1 says this already, as the developer confirmed it. Your earlier edit is dropped, and they are not asked about it any more."
    );
    let after = store.package(&s).unwrap();
    assert_eq!(after.requirements[0].text, before.requirements[0].text);
    assert_eq!(after.sheets[0].body, "Old.");
    assert_eq!(after.decisions[0].links.len(), 1);
}
