//! Agents and pages on several Macs: who wrote what, what an agent has read, who is listening.
//! And that a store where no Mac was ever joined gets none of it.

use std::time::Duration;

use drafting_desk_store::came_in::By;
use drafting_desk_store::*;
use rusqlite::Connection;
use serde_json::json;

const TOWER: char = 'c';
const LAPTOP: char = '3';

fn mac(key: char, name: &str) -> Mac {
    Mac {
        id: key.to_string().repeat(64),
        name: Some(name.into()),
    }
}

/// An agent of an Allele session on the laptop, in its call with this number.
fn laptop(call: char, lost: &str) -> Caller {
    let lost: Vec<String> = lost.chars().map(|c| c.to_string().repeat(32)).collect();
    let said = json!({"format": 1, "mac": LAPTOP.to_string().repeat(64), "mac_name": "Laptop", "here": false,
        "project": "bakery", "workspace": "9f2c1a7b", "session": "5f0e1d2c", "agent": {"floor": null, "rulebook": null},
        "sign_off": false, "call": call.to_string().repeat(32), "lost": lost});
    Caller::read(&said.to_string()).unwrap()
}

fn tower() -> Caller {
    Caller {
        project: Some("bakery".into()),
        workspace: Some("9f2c1a7b".into()),
        ..Caller::on(mac(TOWER, "Tower"))
    }
}

struct Desk {
    dir: tempfile::TempDir,
    slug: String,
}

impl Desk {
    fn new() -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("desk.db")).unwrap();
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
        Desk { dir, slug }
    }
    fn open(&self) -> Store {
        Store::open(&self.dir.path().join("desk.db")).unwrap()
    }
    fn by(&self, who: &Caller) -> Store {
        let mut s = self.open();
        s.work_for(Some(who), false).unwrap();
        s
    }
    fn page(&self, who: &Caller) -> Store {
        let mut s = self.open();
        s.work_for(Some(who), true).unwrap();
        s
    }
    fn raw(&self) -> Connection {
        Connection::open(self.dir.path().join("desk.db")).unwrap()
    }
    fn count(&self, table: &str) -> i64 {
        let sql = format!("SELECT count(*) FROM {table}");
        self.raw().query_row(&sql, [], |r| r.get(0)).unwrap()
    }
    fn requirement(&self, s: &mut Store, text: &str) -> String {
        let new = NewRequirement {
            kind: RequirementKind::Story,
            origin: Origin::Agent,
            source_quote: None,
            text: text.into(),
            spec: None,
        };
        s.add_requirement(&self.slug, new).unwrap()
    }
    fn write(&self, s: &mut Store, body: &str) -> i64 {
        let m = DeveloperMessage::Say {
            section: "board".into(),
            reference: None,
            body: body.into(),
        };
        s.developer_says(&self.slug, m).unwrap()
    }
    fn inbox(&self, s: &mut Store) -> Vec<i64> {
        let all = s.inbox(&self.slug).unwrap();
        all.iter().map(|m| m.id).collect()
    }
}

const NEW_TABLES: [&str; 7] = [
    "came_in",
    "macs",
    "old_rows_mac",
    "agents",
    "written",
    "reads_by_call",
    "listeners",
];

#[test]
fn where_no_mac_was_joined_nothing_of_it_is_stored_or_shown() {
    let d = Desk::new();
    let mut s = d.open();
    d.requirement(&mut s, "Bread is ready at seven");
    let m = d.write(&mut s, "Good");
    s.heard_listening(&d.slug).unwrap();
    s.set_activity(
        &d.slug,
        NewActivity {
            text: "Baking".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(d.inbox(&mut s), [m]);
    s.stop_listening().unwrap();
    for t in NEW_TABLES {
        assert_eq!(d.count(t), 0, "{t}");
    }
    assert!(s.writers(&d.slug).unwrap().is_empty());
    let desk = serde_json::to_value(s.desk(&d.slug).unwrap()).unwrap();
    for (at, key) in [
        ("/activity", "listeners"),
        ("/activity", "said_by"),
        ("/messages/0", "mac_name"),
        ("/messages/0", "approval"),
    ] {
        let o = desk.pointer(at).unwrap().as_object().unwrap();
        assert!(!o.contains_key(key), "{at} has {key}");
    }
    // As before: the heartbeat goes stale by itself.
    assert_eq!(desk["activity"]["listening"], true);
}

#[test]
fn each_item_shows_its_agent_and_mac_and_old_ones_the_mac_they_were_made_on() {
    let d = Desk::new();
    let old = d.requirement(&mut d.open(), "From before");
    let here = d.requirement(&mut d.by(&tower()), "Made on the tower");
    let there = d.requirement(&mut d.by(&laptop('a', "")), "Made on the laptop");
    let w = d.open().writers(&d.slug).unwrap();
    let is = |r: &str| {
        let b = &w[r].by;
        (b.mac_name.as_str(), b.workspace.as_deref())
    };
    assert_eq!(is("session"), ("Tower", None));
    assert_eq!(is(&old), ("Tower", None));
    // The same project and folder on two Macs are two agents.
    assert_eq!(is(&here), ("Tower", Some("9f2c1a7b")));
    assert_eq!(is(&there), ("Laptop", Some("9f2c1a7b")));
    assert_eq!(d.count("agents"), 2);

    // One edits what the other made.
    let amend = |s: &mut Store| {
        s.amend_requirement(&d.slug, &here, "Changed there", "clearer")
            .unwrap()
    };
    amend(&mut d.by(&laptop('b', "")));
    let w = d.open().writers(&d.slug).unwrap();
    assert_eq!(w[&here].by.mac_name, "Tower");
    assert_eq!(w[&here].changed_by.as_ref().unwrap().mac_name, "Laptop");
    assert_eq!(w[&there].changed_by, None);

    // The newest name counts, and a session that is new after `/clear` is the same agent.
    let mut renamed = laptop('c', "");
    renamed.mac.name = Some("Kitchen".into());
    renamed.session = Some("6a6a".into());
    drop(d.by(&renamed));
    let w = d.open().writers(&d.slug).unwrap();
    let by = &w[&there].by;
    assert_eq!(
        (by.mac_name.as_str(), by.session.as_deref()),
        ("Kitchen", Some("6a6a"))
    );
    assert_eq!(d.count("agents"), 2);
}

#[test]
fn the_mac_of_the_old_rows_is_noted_once_and_only_by_a_mac_with_the_records() {
    let d = Desk::new();
    drop(d.by(&laptop('a', "")));
    assert_eq!(d.open().old_rows_mac().unwrap(), None);
    for (key, name) in [(TOWER, "Tower"), ('b', "Second"), ('d', "Third")] {
        d.open().note_mac(&mac(key, name), true).unwrap();
        let noted = d.open().old_rows_mac().unwrap();
        assert_eq!(noted, Some(TOWER.to_string().repeat(64)), "{name}");
    }
    let change = d.raw().execute("UPDATE old_rows_mac SET noted_at = ''", []);
    assert!(change.is_err());
}

#[test]
fn an_edit_that_the_user_agreed_to_stays_the_agents() {
    let d = Desk::new();
    let r = d.requirement(&mut d.by(&tower()), "Bread at seven");
    let mut page = d.page(&Caller::on(mac(TOWER, "Tower")));
    page.confirm(&d.slug, &r, "developer").unwrap();
    let mut agent = d.by(&laptop('a', ""));
    agent
        .amend_requirement(&d.slug, &r, "Bread at six", "earlier")
        .unwrap();
    let p = page.package(&d.slug).unwrap();
    let change = p.requirements[0].waiting.as_ref().unwrap();
    let asked = &page.writers(&d.slug).unwrap()[&format!("change {}", change.id)];
    assert_eq!(asked.by.mac_name, "Laptop");
    let seen = vec![(r.clone(), p.requirements[0].content_hash.clone())];
    page.agree_to_edits(&d.slug, &[(change.id, seen)], "developer")
        .unwrap();
    assert_eq!(
        page.package(&d.slug).unwrap().requirements[0].text,
        "Bread at six"
    );
    let w = &page.writers(&d.slug).unwrap()[&r];
    let changed = w.changed_by.as_ref().unwrap();
    assert_eq!((changed.mac_name.as_str(), changed.page), ("Laptop", false));
    assert_eq!(w.by.mac_name, "Tower");
}

#[test]
fn a_message_says_from_which_mac_it_came_and_whether_it_can_be_a_yes() {
    let d = Desk::new();
    d.write(&mut d.page(&laptop('a', "")), "Yes, do it");
    let mut may = laptop('b', "");
    may.sign_off = true;
    d.write(&mut d.page(&may), "Yes, do it");
    d.write(&mut d.page(&Caller::on(mac(TOWER, "Tower"))), "Yes, do it");
    let got = d.by(&tower()).inbox(&d.slug).unwrap();
    let is: Vec<_> = got
        .iter()
        .map(|m| (m.mac_name.as_deref().unwrap(), m.approval))
        .collect();
    assert_eq!(
        is,
        [("Laptop", Some(false)), ("Laptop", None), ("Tower", None)]
    );
}

#[test]
fn what_never_arrived_is_given_out_again_and_what_arrived_is_not() {
    let d = Desk::new();
    let first = d.write(&mut d.open(), "One");
    assert_eq!(d.inbox(&mut d.by(&laptop('a', ""))), [first]);
    // It arrived.
    assert!(d.inbox(&mut d.by(&laptop('b', ""))).is_empty());
    let second = d.write(&mut d.open(), "Two");
    assert_eq!(d.inbox(&mut d.by(&laptop('c', ""))), [second]);
    // That one did not, nor did the next one. The number of the message stays the same.
    assert_eq!(d.inbox(&mut d.by(&laptop('d', "c"))), [second]);
    assert_eq!(d.inbox(&mut d.by(&laptop('e', "cd"))), [second]);
    // Taken back already, or never heard of: nothing changes.
    assert!(d.inbox(&mut d.by(&laptop('f', "cd1"))).is_empty());
    // Another Mac cannot take back what this one read.
    let mut other = laptop('1', "e");
    other.mac = mac('4', "Third");
    assert!(d.inbox(&mut d.by(&other)).is_empty());
    assert_eq!(d.inbox(&mut d.by(&laptop('2', "ea"))), [first, second]);
}

#[test]
fn what_was_lost_in_one_drafting_session_comes_back_there() {
    let d = Desk::new();
    let m = d.write(&mut d.open(), "Here");
    assert_eq!(d.inbox(&mut d.by(&laptop('a', ""))), [m]);
    let new = NewSession {
        title: "Another".into(),
        source_kind: SourceKind::Idea,
        source_ref: None,
        source_text: String::new(),
        tier: Tier::Lite,
        area: None,
    };
    let other = d.open().create_session(new).unwrap().slug;
    let got = d.by(&laptop('b', "a")).inbox(&other).unwrap();
    assert!(got.is_empty());
    assert_eq!(d.inbox(&mut d.by(&laptop('c', "a"))), [m]);
}

/// The gap between looking and marking, held open: another program marks the message there.
#[test]
fn of_two_that_ask_at_once_only_one_gets_a_message() {
    let d = Desk::new();
    let m = d.write(&mut d.open(), "Once");
    let other = d.raw();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::thread::scope(|t| {
        let mine = t.spawn(|| d.inbox(&mut d.open()));
        std::thread::sleep(Duration::from_millis(400));
        other
            .execute(
                "INSERT INTO message_reads VALUES (?1, '2026-12-28T00:00:00Z')",
                [m],
            )
            .unwrap();
        other.execute_batch("COMMIT").unwrap();
        assert!(mine.join().unwrap().is_empty(), "it was given out twice");
    });
}

/// The page asks while listeners come and go: it never says "listening" and names nobody.
#[test]
fn whoever_is_shown_as_listening_has_a_name() {
    let d = Desk::new();
    let over = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|t| {
        t.spawn(|| {
            let mut a = d.by(&laptop('a', ""));
            while !over.load(std::sync::atomic::Ordering::SeqCst) {
                a.heard_listening(&d.slug).unwrap();
                a.stop_listening().unwrap();
            }
        });
        let s = d.open();
        let start = std::time::Instant::now();
        let mut seen = [0, 0];
        let mut unnamed = 0;
        while start.elapsed().as_secs() < 3 {
            let a = s.desk(&d.slug).unwrap().activity;
            seen[a.listening as usize] += 1;
            unnamed += (a.listening == a.listeners.is_empty()) as u32;
        }
        over.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(unnamed, 0, "of {seen:?}");
        assert!(seen[0] > 0 && seen[1] > 0, "both were seen: {seen:?}");
    });
}

#[test]
fn listening_is_shown_for_each_that_listens_and_ends_with_it() {
    let d = Desk::new();
    let (mut a, mut b) = (d.by(&laptop('a', "")), d.by(&tower()));
    let who = || {
        let a = d.open().desk(&d.slug).unwrap().activity;
        let names: Vec<String> = a.listeners.iter().map(|w| w.mac_name.clone()).collect();
        assert_eq!(a.listening, !names.is_empty());
        names.concat()
    };
    a.heard_listening(&d.slug).unwrap();
    assert_eq!(who(), "Laptop");
    b.heard_listening_at(&d.slug, util::now_secs() - 1).unwrap();
    assert_eq!(who(), "LaptopTower");
    a.stop_listening().unwrap();
    assert_eq!(who(), "Tower");
    // One that was killed cannot say so. It goes stale.
    b.heard_listening_at(&d.slug, util::now_secs() - 11)
        .unwrap();
    assert_eq!(who(), "");
}

#[test]
fn an_export_names_no_mac_and_no_session() {
    let d = Desk::new();
    let mut s = d.by(&laptop('a', ""));
    d.requirement(&mut s, "Bread at seven");
    let to = tempfile::tempdir().unwrap();
    let pkg = s.package(&d.slug).unwrap();
    export::export_with(&pkg, to.path(), Default::default()).unwrap();
    let mut files = vec![to.path().to_path_buf()];
    let mut read = 0;
    while let Some(f) = files.pop() {
        if f.is_dir() {
            files.extend(std::fs::read_dir(f).unwrap().map(|e| e.unwrap().path()));
            continue;
        }
        read += 1;
        let text = String::from_utf8(std::fs::read(&f).unwrap()).unwrap();
        for name in ["Laptop", "9f2c1a7b", "333333", "5f0e1d2c"] {
            assert!(!text.contains(name), "{} has {name}", f.display());
        }
    }
    assert!(read > 2);
}

/// From a store that 0.24.0 really made, with an answer from its page and rulings in it.
#[test]
fn a_store_of_0_24_0_keeps_every_row_and_a_copy_and_can_go_back() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let raw = || Connection::open(&db).unwrap();
    raw()
        .execute_batch(include_str!("fixtures/store-0.24.0.sql"))
        .unwrap();
    let has = |c: &Connection, table: &str| {
        c.prepare("SELECT 1 FROM sqlite_master WHERE name = ?1")
            .unwrap()
            .exists([table])
            .unwrap()
    };
    assert_eq!(schema::version(&raw()).unwrap(), 17);
    for t in NEW_TABLES {
        assert!(!has(&raw(), t), "{t} is new");
    }
    let rows = |c: &Connection| -> Vec<String> {
        let names: Vec<String> = c
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .filter(|n: &String| !NEW_TABLES.contains(&n.as_str()))
            .collect();
        let mut all = Vec::new();
        for n in names {
            let mut q = c.prepare(&format!("SELECT * FROM {n}")).unwrap();
            let width = q.column_count();
            let got = q.query_map([], |r| {
                let cells: Vec<_> = (0..width)
                    .map(|i| format!("{:?}", r.get_ref(i).unwrap()))
                    .collect();
                Ok(format!("{n} {}", cells.join("|")))
            });
            all.extend(got.unwrap().map(|r| r.unwrap()));
        }
        all
    };
    let before = rows(&raw());
    assert_eq!(before.len(), 15);
    let s = Store::open(&db).unwrap();
    assert_eq!(
        schema::version_at(&db).unwrap(),
        Some(schema::SCHEMA_VERSION)
    );
    assert_eq!(rows(&raw()), before);
    for t in NEW_TABLES {
        let n: i64 = raw()
            .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{t} is made, and empty");
    }
    let came_in = s.project_view("trams").unwrap().came_in;
    let items: Vec<_> = came_in.keys().map(String::as_str).collect();
    let expected = ["Q-1", "RUL-1", "RUL-2"].map(|r| format!("ruling {r}"));
    let expected = [
        vec!["question Q-1".into(), "question Q-2".into()],
        expected.into(),
    ]
    .concat();
    assert_eq!(items, expected);
    assert!(came_in.values().all(|c| c.by == By::NotRecorded));

    let copies: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.to_string_lossy().contains(".version-17-"))
        .collect();
    assert_eq!(copies.len(), 1);
    let copy = Connection::open(&copies[0]).unwrap();
    assert_eq!((schema::version(&copy).unwrap(), rows(&copy)), (17, before));
    for t in NEW_TABLES {
        assert!(!has(&copy, t), "{t} is not in the copy");
    }
}

#[test]
fn an_object_that_is_not_understood_is_refused() {
    let good = json!({"format": 1, "mac": "3".repeat(64), "mac_name": "Laptop", "here": false});
    let c = Caller::read(&good.to_string()).unwrap();
    assert!(!c.may_sign_off() && c.lost.is_empty() && c.call.is_none());
    let with = |key: &str, v: serde_json::Value| {
        let mut o = good.clone();
        o[key] = v;
        o.to_string()
    };
    let twice = good
        .to_string()
        .replace("\"here\":false", "\"here\":false,\"here\":true");
    for bad in [
        String::new(),
        "{".into(),
        "[]".into(),
        "null".into(),
        twice,
        with("format", json!(2)),
        with("format", json!("1")),
        with("mac", json!(null)),
        with("mac", json!("3".repeat(63))),
        with("mac", json!("A".repeat(64))),
        with("here", json!("yes")),
        with("here", json!("false")),
        with("here", json!(0)),
        with("here", json!(null)),
        good.to_string().replace(",\"here\":false", ""),
        good.to_string().replace("\"here\":false,", ""),
        with("sign_off", json!(1)),
        with("workspace", json!(7)),
        with("call", json!("x")),
        with("lost", json!(["x"])),
        with("lost", json!("a")),
    ] {
        assert!(Caller::read(&bad).is_err(), "{bad}");
    }
}
