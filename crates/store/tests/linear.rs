//! The Linear mirror: links from an area's jsonl, ticket states, and what it must not touch.

use drafting_desk_store::linear::{issue_id, parse_links, IssuesFile};
use drafting_desk_store::project::Question;
use drafting_desk_store::*;

fn store() -> (Store, String) {
    let mut s = Store::open_in_memory().unwrap();
    let slug = seed(&mut s);
    (s, slug)
}

fn seed(s: &mut Store) -> String {
    s.create_project("trams", "Tram timetable", "", "").unwrap();
    let slug = area(s, "data");
    s.add_requirement(
        &slug,
        NewRequirement {
            kind: RequirementKind::Functional,
            origin: Origin::Ticket,
            source_quote: None,
            text: "Times are exact".into(),
            spec: None,
        },
    )
    .unwrap();
    import(
        s,
        &slug,
        r#"{"decisions":[{"title":"Integers","alias":"D-21","chosen":{"label":"cents"},"req":["R-1"]}]}"#,
    );
    slug
}

fn area(s: &mut Store, area: &str) -> String {
    s.create_session(NewSession {
        title: format!("Area {area}"),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: String::new(),
        tier: Tier::Full,
        area: Some(NewArea {
            project: "trams".into(),
            area: area.into(),
            hold_reason: None,
        }),
    })
    .unwrap()
    .slug
}

fn import(s: &mut Store, slug: &str, items: &str) {
    s.import(slug, serde_json::from_str(items).unwrap())
        .unwrap();
}

const LINKS: &str = r#"
{"item":"data/D-1","alias":"D-21","linear":"ABC-1","kind":"ticket","role":"implemented-by","note":"builds it"}
{"item":"data/D-1","alias":"D-21","linear":null,"kind":null,"role":"needs-ticket","note":"the check has no ticket"}
{"item":"data/D-1","alias":"D-21","linear":"QST-9","kind":"question","role":"answers-question","note":""}
{"item":"data/D-1","alias":"D-21","linear":"repo#12","kind":"pr","role":"conflicts-with","note":""}
{"item":"data/D-1","alias":"D-21","linear":null,"kind":null,"role":"blocked-by","blocks":"the screen","note":"no ticket"}
"#;

fn load(s: &mut Store, text: &str) -> Result<Vec<linear::LinksImported>> {
    s.import_linear_links("trams", &[("data".into(), parse_links(text)?)])
}

fn issues(id: &str, state: &str) -> IssuesFile {
    serde_json::from_str(&format!(
        r#"{{"found":1,"issues":[{{"identifier":"{id}","title":"Schema","url":"https://linear.app/x/issue/{id}",
            "state":{{"name":"{state}","type":"started"}},"assignee":{{"name":"Sam"}},"projectMilestone":null}}]}}"#
    ))
    .unwrap()
}

#[test]
fn a_gap_is_kept_and_counted_and_links_carry_their_state() {
    let (mut s, _) = store();
    let r = load(&mut s, LINKS).unwrap();
    assert_eq!((r[0].links, r[0].gaps, r[0].replaced), (5, 1, 0));
    // A PR is not an issue, so a refresh does not ask Linear for it.
    assert_eq!(s.linear_issue_ids("trams").unwrap(), ["ABC-1", "QST-9"]);

    let t = s
        .store_linear_tickets(
            "trams",
            &issues("ABC-1", "In Progress"),
            "2026-01-22T10:00:00Z",
        )
        .unwrap();
    assert_eq!((t.stored, t.without_state), (1, vec!["QST-9".to_string()]));

    let m = s.linear_mirror("trams", Some("data")).unwrap();
    let a = &m.areas[0];
    assert_eq!((a.links, a.gaps, a.tickets, a.with_state), (5, 1, 2, 1));
    assert_eq!(a.fetched_at.as_deref(), Some("2026-01-22T10:00:00Z"));
    let ticket = m.links[0].ticket.as_ref().unwrap();
    assert_eq!(ticket.state, "In Progress");
    assert_eq!(ticket.assignee.as_deref(), Some("Sam"));
    assert_eq!(m.links[1].role, "needs-ticket");
    assert!(m.links[1].linear.is_none() && m.links[1].ticket.is_none());
    assert_eq!(m.links[4].blocks.as_deref(), Some("the screen"));
    // Without an area: the counts alone.
    assert!(s.linear_mirror("trams", None).unwrap().links.is_empty());
}

#[test]
fn importing_again_replaces_the_area_and_leaves_the_others() {
    let (mut s, _) = store();
    let other = area(&mut s, "api");
    import(
        &mut s,
        &other,
        r#"{"requirements":[{"kind":"functional","origin":"ticket","text":"x"}],
            "decisions":[{"title":"T","chosen":{"label":"a"},"req":["R-1"]}]}"#,
    );
    let api = parse_links(r#"{"item":"api/D-1","linear":null,"role":"needs-ticket","note":"n"}"#)
        .unwrap();
    s.import_linear_links("trams", &[("api".into(), api)])
        .unwrap();
    load(&mut s, LINKS).unwrap();
    let one = r#"{"item":"data/D-1","linear":"ABC-2","kind":"ticket","role":"implemented-by"}"#;
    assert_eq!(load(&mut s, one).unwrap()[0].replaced, 5);
    let m = s.linear_mirror("trams", None).unwrap();
    let n = |a: &str| m.areas.iter().find(|x| x.area == a).unwrap().links;
    assert_eq!((n("data"), n("api")), (1, 1));
}

#[test]
fn a_bad_line_or_item_changes_nothing() {
    let (mut s, slug) = store();
    load(&mut s, LINKS).unwrap();
    let line = |item: &str, linear: &str, role: &str| {
        format!(r#"{{"item":"{item}","linear":{linear},"role":"{role}","note":""}}"#)
    };
    for (text, why) in [
        (
            line("data/D-1", "\"X-1\"", "implements"),
            "line 1: role `implements`",
        ),
        (
            line("data/D-1", "\"X-1\"", "needs-ticket"),
            "no ticket covers it",
        ),
        (
            line("data/D-1", "null", "implemented-by"),
            "use needs-ticket",
        ),
        (line("data/D-1", "\"\"", "blocked-by"), "use null"),
        (line("data/D-9", "null", "needs-ticket"), "item data/D-9"),
        (
            line("api/D-1", "null", "needs-ticket"),
            "not an item in data",
        ),
        (
            line("data/R-1", "null", "needs-ticket"),
            "not an item in data",
        ),
        ("{\"item\":".to_string(), "line 1:"),
    ] {
        let good = line("data/D-1", "null", "needs-ticket");
        let text = if why.starts_with("line 1") {
            text
        } else {
            format!("{good}\n{text}")
        };
        let e = load(&mut s, &text).unwrap_err().to_string();
        assert!(e.contains(why), "{e} should say {why}");
        assert_eq!(s.linear_mirror("trams", None).unwrap().areas[0].links, 5);
    }
    s.close_session(&slug, Outcome::Shipped, "", "dev").unwrap();
    assert!(load(&mut s, LINKS)
        .unwrap_err()
        .to_string()
        .contains("is closed"));
}

#[test]
fn an_older_or_missing_read_never_replaces_a_newer_state() {
    let (mut s, _) = store();
    load(&mut s, LINKS).unwrap();
    let mut put = |state: &str, at: &str| {
        s.store_linear_tickets("trams", &issues("ABC-1", state), at)
            .unwrap()
    };
    put("Done", "2026-01-22T10:00:00Z");
    assert_eq!(put("Todo", "2026-01-21T10:00:00Z").older, 1);
    let nothing: IssuesFile =
        serde_json::from_str(r#"{"issues":[],"notFound":["ABC-1"]}"#).unwrap();
    let r = s
        .store_linear_tickets("trams", &nothing, "2026-01-23T10:00:00Z")
        .unwrap();
    assert_eq!(r.unresolved, ["ABC-1"]);
    let r = s
        .store_linear_tickets("trams", &issues("ZZZ-1", "Todo"), "2026-01-23T10:00:00Z")
        .unwrap();
    assert_eq!((r.stored, r.unlinked), (0, vec!["ZZZ-1".to_string()]));
    let m = s.linear_mirror("trams", Some("data")).unwrap();
    assert_eq!(m.links[0].ticket.as_ref().unwrap().state, "Done");
}

#[test]
fn a_projection_without_the_assignee_or_milestone_is_refused() {
    let e = serde_json::from_str::<IssuesFile>(
        r#"{"issues":[{"identifier":"ABC-1","title":"t","url":"u","state":{"name":"a","type":"b"},"projectMilestone":null}]}"#,
    )
    .unwrap_err();
    assert!(e.to_string().contains("assignee"), "{e}");
}

#[test]
fn a_link_follows_its_item_when_it_is_superseded_and_says_when_it_is_withdrawn() {
    let (mut s, slug) = store();
    load(&mut s, LINKS).unwrap();
    import(
        &mut s,
        &slug,
        r#"{"decisions":[{"title":"Integers, checked","chosen":{"label":"cents"},"req":["R-1"],"supersedes":"D-1","reason":"Checked."}]}"#,
    );
    let first = |s: &Store| s.linear_mirror("trams", Some("data")).unwrap().links[0].clone();
    let l = first(&s);
    assert_eq!(
        (l.item.as_str(), l.current.as_deref()),
        ("D-1", Some("D-2"))
    );
    assert_eq!(l.title, "Integers, checked");
    s.withdraw(&slug, "D-2", "dropped").unwrap();
    assert_eq!(first(&s).current, None);
}

#[test]
fn the_desks_own_question_says_where_a_question_stands() {
    let (mut s, _) = store();
    load(&mut s, LINKS).unwrap();
    s.add_question(
        "trams",
        Question {
            reference: "QST-9".into(),
            question: "Exact?".into(),
            owner: "Product owner".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec![],
        },
    )
    .unwrap();
    let m = s.linear_mirror("trams", Some("data")).unwrap();
    let r = m.links[2].register.as_ref().unwrap();
    assert_eq!(
        (r.kind, r.state.as_str(), r.who.as_str()),
        ("question", "raised", "Product owner")
    );
}

#[test]
fn the_mirror_leaves_every_item_as_it_was() {
    let (mut s, slug) = store();
    s.confirm(&slug, "R-1", "dev").unwrap();
    s.confirm(&slug, "D-1", "dev").unwrap();
    let before = serde_json::to_string(&s.package(&slug).unwrap()).unwrap();
    load(&mut s, LINKS).unwrap();
    s.store_linear_tickets("trams", &issues("ABC-1", "Todo"), "2026-01-22T10:00:00Z")
        .unwrap();
    assert_eq!(
        serde_json::to_string(&s.package(&slug).unwrap()).unwrap(),
        before
    );
}

#[test]
fn issue_ids_are_told_from_prs_and_documents() {
    assert_eq!(issue_id("ABC-20"), Some("ABC-20"));
    assert_eq!(issue_id("ABC-12#comment-x"), Some("ABC-12"));
    for other in [
        "some-repo#73",
        "some-repo:NOTES.md#x-1",
        "ABC-",
        "-1",
        "ABC",
    ] {
        assert_eq!(issue_id(other), None, "{other}");
    }
}

#[test]
fn an_empty_file_does_not_clear_an_area() {
    let (mut s, _) = store();
    load(&mut s, LINKS).unwrap();
    let e = load(&mut s, "\n\n").unwrap_err().to_string();
    assert!(e.contains("has no links"), "{e}");
    assert_eq!(s.linear_mirror("trams", None).unwrap().areas[0].links, 5);
}

#[test]
fn a_fetch_time_in_the_future_is_refused() {
    let (mut s, _) = store();
    load(&mut s, LINKS).unwrap();
    let ahead = util::format_utc(util::now_secs() + 30 * 86_400);
    let e = s
        .store_linear_tickets("trams", &issues("ABC-1", "Done"), &ahead)
        .unwrap_err();
    assert!(e.to_string().contains("in the future"), "{e}");
    let now = util::now();
    let r = s
        .store_linear_tickets("trams", &issues("ABC-1", "Todo"), &now)
        .unwrap();
    assert_eq!(r.stored, 1);
}

#[test]
fn a_gap_on_a_withdrawn_item_is_listed_but_not_counted() {
    let (mut s, slug) = store();
    load(&mut s, LINKS).unwrap();
    s.withdraw(&slug, "D-1", "dropped").unwrap();
    let m = s.linear_mirror("trams", Some("data")).unwrap();
    assert_eq!((m.areas[0].links, m.areas[0].gaps), (5, 0));
    assert!(m.links.iter().all(|l| l.current.is_none()));
}

#[test]
fn refreshes_at_the_same_time_wait_for_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut s = Store::open(&db).unwrap();
    seed(&mut s);
    load(&mut s, LINKS).unwrap();
    drop(s);
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let db = db.clone();
            std::thread::spawn(move || {
                let mut s = Store::open(&db).unwrap();
                for _ in 0..50 {
                    s.store_linear_tickets("trams", &issues("ABC-1", "Todo"), &util::now())
                        .unwrap();
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
}
