//! Several programs write to one store at the same time, as agents do all day. Each waits
//! its turn: none is told that the store is locked without having waited.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use drafting_desk_store::project::Question;
use drafting_desk_store::schema::BUSY;
use drafting_desk_store::*;

/// From here on nobody tries again. Only a store that is never free gets this far.
const END: Duration = Duration::from_secs(120);

/// One write. SQLite keeps no queue, so on a busy Mac one of eight that write without a pause can
/// wait for all of [`BUSY`] and still not get its turn. Then it tries again, because that says
/// how fast the disk is. One that is told so sooner has not waited, and that is the mistake.
fn in_turn<T>(mut write: impl FnMut() -> Result<T>) -> Result<T> {
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    let began = BEGAN.get_or_init(Instant::now);
    loop {
        let start = Instant::now();
        match write() {
            Err(e)
                if began.elapsed() < END
                    && start.elapsed() >= BUSY
                    && e.to_string().contains("database is locked") => {}
            done => return done,
        }
    }
}

fn all_at_once(what: &str, write: fn(&mut Store, &str, usize) -> Result<()>) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("desk.db");
    let mut first = Store::open(&db).unwrap();
    first.create_project("sample", "Sample", "", "").unwrap();
    let slug = first
        .create_session(NewSession {
            title: "Snooze a finding".into(),
            source_kind: SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: Tier::Lite,
            area: Some(NewArea {
                project: "sample".into(),
                area: "authoring".into(),
                hold_reason: None,
            }),
        })
        .unwrap()
        .slug;
    let failed: Vec<String> = std::thread::scope(|s| {
        let writers: Vec<_> = (0..8)
            .map(|w| {
                let (db, slug) = (&db, &slug);
                s.spawn(move || {
                    // A connection each, as programs have.
                    let mut store = Store::open(db).unwrap();
                    (0..25)
                        .filter_map(|i| write(&mut store, slug, w * 100 + i).err())
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        writers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    assert!(
        failed.is_empty(),
        "{what}: {} of 200 failed, first with: {}",
        failed.len(),
        failed[0]
    );
}

#[test]
fn messages() {
    all_at_once("say", |s, slug, _| {
        in_turn(|| {
            s.agent_says(
                slug,
                AgentMessage {
                    section: "board".into(),
                    reference: None,
                    body: "Done".into(),
                    proposal: None,
                    label: None,
                },
            )
            .map(drop)
        })
    });
}

/// These can also be part of a larger write (an import), and so begin in another way.
#[test]
fn requirements() {
    all_at_once("req add", |s, slug, n| {
        in_turn(|| {
            s.add_requirement(
                slug,
                NewRequirement {
                    kind: RequirementKind::Criterion,
                    origin: Origin::Agent,
                    source_quote: None,
                    text: format!("Number {n}"),
                    spec: None,
                },
            )
            .map(drop)
        })
    });
}

#[test]
fn answers() {
    all_at_once("answer", |s, _, n| {
        let reference = format!("AUTHORING-Q{n}");
        let question = || Question {
            reference: reference.clone(),
            question: "Which?".into(),
            owner: "someone".into(),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec![],
        };
        in_turn(|| s.add_question("sample", question()))?;
        in_turn(|| {
            s.answer_question("sample", &reference, "This one", "developer", None)
                .map(drop)
        })
    });
}
