//! How a ruling, or the answer to a project's question, came onto the desk.

use drafting_desk_store::came_in::{By, CameIn};
use drafting_desk_store::project::{Question, QuestionUpdate, Ruling};
use drafting_desk_store::Store;

const LINK: &str = "https://example.com/minutes/7";

struct Desk {
    dir: tempfile::TempDir,
    s: Store,
}

fn desk() -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::open(&dir.path().join("desk.db")).unwrap();
    s.create_project("trams", "Trams", "", "").unwrap();
    Desk { dir, s }
}

fn ruling(reference: &str, url: Option<&str>) -> Ruling {
    Ruling {
        reference: reference.into(),
        who: "Product owner".into(),
        decided_on: "2026-12-14".into(),
        quote: "Closed stops go".into(),
        url: url.map(String::from),
        keys: vec![],
        source: "chat".into(),
    }
}

impl Desk {
    fn asks(&mut self, reference: &str, state: &str, answer: Option<&str>) {
        let q = Question {
            reference: reference.into(),
            question: "Which one?".into(),
            owner: "Nora".into(),
            state: state.into(),
            answer: answer.map(String::from),
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec![],
        };
        self.s.add_question("trams", q).unwrap();
    }
    fn set(&mut self, reference: &str, u: QuestionUpdate) {
        self.s.set_question("trams", reference, u).unwrap();
    }
    fn user_answers(&mut self, reference: &str) {
        self.s
            .answer_question("trams", reference, "The first", "Nora", None)
            .unwrap();
    }
    fn how(&self, item: &str) -> Option<By> {
        let v = self.s.project_view("trams").unwrap();
        v.came_in.get(item).map(|c| c.by)
    }
    fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("desk.db")).unwrap()
    }
    /// As a store from before this was noted.
    fn forget(&self) {
        self.raw()
            .execute_batch("DROP TRIGGER IF EXISTS came_in_no_delete; DELETE FROM came_in;")
            .unwrap();
    }
    fn exported(&self, file: &str) -> String {
        self.s
            .export_project("trams", self.dir.path(), None)
            .unwrap();
        std::fs::read_to_string(self.dir.path().join("docs/solution/trams").join(file)).unwrap()
    }
}

#[test]
fn a_ruling_without_a_link_is_refused_with_what_to_do() {
    let mut d = desk();
    for url in [
        None,
        Some(""),
        Some("  "),
        Some("https://"),
        Some("chat"),
        Some("https://a b"),
        Some("file:///notes"),
    ] {
        let e = d.s.add_ruling("trams", ruling("RUL-1", url)).unwrap_err();
        let e = e.to_string();
        for says in ["--url https://", "question add", "Blockers page"] {
            assert!(e.contains(says), "{url:?}: {e}");
        }
    }
    assert!(d.s.rulings("trams").unwrap().is_empty());
    assert_eq!(d.how("ruling RUL-1"), None);
    d.s.add_ruling("trams", ruling("RUL-1", Some(LINK)))
        .unwrap();
    assert_eq!(d.how("ruling RUL-1"), Some(By::Agent));
}

#[test]
fn an_answer_on_the_page_is_the_users_until_an_agent_changes_it() {
    let mut d = desk();
    d.asks("Q1", "raised", None);
    assert_eq!(d.how("question Q1"), None, "nothing came in yet");
    d.user_answers("Q1");
    assert_eq!(d.how("question Q1"), Some(By::Page));
    assert_eq!(d.how("ruling Q1"), Some(By::Page));
    assert!(d.s.project_check("trams").unwrap().brought_in.is_empty());
    // What is no answer, and the same answer again, leave it the user's.
    d.set(
        "Q1",
        QuestionUpdate {
            owner: Some("Somebody".into()),
            answer: Some("The first".into()),
            state: Some("answered".into()),
            ..Default::default()
        },
    );
    assert_eq!(d.how("question Q1"), Some(By::Page));
    let text = || Some("other".to_string());
    for u in [
        QuestionUpdate {
            answer: text(),
            ..Default::default()
        },
        QuestionUpdate {
            answered_by: text(),
            ..Default::default()
        },
        QuestionUpdate {
            answered_on: text(),
            ..Default::default()
        },
        QuestionUpdate {
            ruling: text(),
            ..Default::default()
        },
    ] {
        let mut d = desk();
        d.asks("Q1", "raised", None);
        d.user_answers("Q1");
        d.set("Q1", u);
        assert_eq!(d.how("question Q1"), Some(By::Agent));
        assert_eq!(d.how("ruling Q1"), Some(By::Page), "that one is untouched");
    }
    // Opened again and closed again by an agent.
    for state in ["raised", "answered"] {
        d.set(
            "Q1",
            QuestionUpdate {
                state: Some(state.into()),
                ..Default::default()
            },
        );
    }
    assert_eq!(d.how("question Q1"), Some(By::Agent));
}

/// What the user answered is what they read. Another wording is another question.
#[test]
fn a_question_that_the_user_answered_keeps_its_words_and_keys() {
    let words = || QuestionUpdate {
        question: Some("May everything go?".into()),
        ..Default::default()
    };
    let keys = || QuestionUpdate {
        keys: Some(vec!["K9".into()]),
        ..Default::default()
    };
    let with_an_answer = || QuestionUpdate {
        answer: Some("No".into()),
        ..words()
    };
    let mut d = desk();
    d.asks("Q1", "raised", None);
    // Until it is answered, an agent may still put it better.
    d.set("Q1", keys());
    d.set(
        "Q1",
        QuestionUpdate {
            keys: Some(vec![]),
            ..Default::default()
        },
    );
    d.user_answers("Q1");
    // Opened again, it is still the user's answer that stands there.
    for state in ["answered", "raised"] {
        d.set(
            "Q1",
            QuestionUpdate {
                state: Some(state.into()),
                ..Default::default()
            },
        );
        let was = d.s.project_view("trams").unwrap();
        for u in [words(), keys(), with_an_answer()] {
            let e = d.s.set_question("trams", "Q1", u).unwrap_err().to_string();
            assert!(e.contains("question Q1 on the page"), "{e}");
            assert!(e.contains("`question add` with a new ref"), "{e}");
        }
        let is = d.s.project_view("trams").unwrap();
        let json = |v| serde_json::to_value(v).unwrap();
        assert_eq!(json(&is.questions), json(&was.questions));
        assert_eq!(d.how("question Q1"), Some(By::Page));
    }
    // The same words again change nothing, and are no reason to refuse the rest.
    d.set(
        "Q1",
        QuestionUpdate {
            question: Some("Which one?".into()),
            keys: Some(vec![]),
            owner: Some("Somebody".into()),
            ..Default::default()
        },
    );
    // An answer that an agent brought in was never the user's word for these words.
    d.asks("Q2", "answered", Some("The second"));
    d.set("Q2", words());
    assert_eq!(d.how("question Q2"), Some(By::Agent));
}

#[test]
fn a_question_that_an_agent_adds_as_answered_is_marked_too() {
    let mut d = desk();
    d.asks("Q1", "answered", None);
    d.asks("Q2", "raised", Some("The second"));
    d.asks("Q3", "raised", None);
    assert_eq!(d.how("question Q1"), Some(By::Agent));
    assert_eq!(d.how("question Q2"), Some(By::Agent));
    assert_eq!(d.how("question Q3"), None);
}

#[test]
fn what_is_from_before_is_said_to_be_unknown() {
    let mut d = desk();
    d.asks("Q1", "raised", None);
    d.user_answers("Q1");
    d.s.add_ruling("trams", ruling("RUL-1", Some(LINK)))
        .unwrap();
    d.forget();
    let v = d.s.project_view("trams").unwrap();
    for item in ["ruling Q1", "ruling RUL-1", "question Q1"] {
        let unknown = CameIn {
            by: By::NotRecorded,
            at: None,
            mac_name: None,
        };
        // The source of Q1 says "answered in the dashboard". An agent can write that too.
        assert_eq!(v.came_in[item], unknown);
    }
    assert!(v.check.brought_in.is_empty());
}

#[test]
fn the_check_lists_them_and_finds_no_problem_in_them() {
    let mut d = desk();
    assert!(!serde_json::to_string(&d.s.project_view("trams").unwrap())
        .unwrap()
        .contains("brought_in"));
    let ok = d.s.project_check("trams").unwrap().ok;
    d.s.add_ruling("trams", ruling("RUL-1", Some(LINK)))
        .unwrap();
    d.asks("Q1", "raised", None);
    d.set(
        "Q1",
        QuestionUpdate {
            answer: Some("Yes".into()),
            answered_by: Some("Tech lead".into()),
            state: Some("answered".into()),
            ..Default::default()
        },
    );
    let c = d.s.project_check("trams").unwrap();
    assert_eq!(c.ok, ok);
    let all: Vec<_> = c
        .brought_in
        .iter()
        .map(|b| {
            (
                b.item.as_str(),
                b.agent_says.as_deref(),
                b.source.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        all,
        [
            ("ruling RUL-1", Some("Product owner"), Some(LINK)),
            ("question Q1", Some("Tech lead"), None)
        ]
    );
}

#[test]
fn it_is_noted_with_the_row_or_neither_is_there() {
    let mut d = desk();
    d.asks("Q1", "raised", None);
    d.raw()
        .execute_batch(
            "CREATE TRIGGER fail BEFORE INSERT ON came_in BEGIN SELECT RAISE(ABORT, 'no'); END;",
        )
        .unwrap();
    d.s.add_ruling("trams", ruling("RUL-1", Some(LINK)))
        .unwrap_err();
    let u = QuestionUpdate {
        answer: Some("Yes".into()),
        ..Default::default()
    };
    d.s.set_question("trams", "Q1", u).unwrap_err();
    d.s.answer_question("trams", "Q1", "Yes", "Nora", None)
        .unwrap_err();
    assert!(d.s.rulings("trams").unwrap().is_empty());
    assert_eq!(d.s.question("trams", "Q1").unwrap().answer, None);
}

#[test]
fn it_is_never_rewritten() {
    let mut d = desk();
    d.s.add_ruling("trams", ruling("RUL-1", Some(LINK)))
        .unwrap();
    for sql in ["UPDATE came_in SET by = 'page'", "DELETE FROM came_in"] {
        let e = d.raw().execute(sql, []).unwrap_err().to_string();
        assert!(e.contains("append-only"), "{e}");
    }
}

const PLAIN_RULINGS: &str = "# Rulings\n\nSigned-off decisions the design rests on. Each variation cites one.\n\n| Ref | Who | Date | Keys | Quote |\n|---|---|---|---|---|\n";
const PLAIN_QUESTIONS: &str = "# Open questions\n\nGrouped by owner. A key held by an open question is designed to the spec text.\n\n## Nora\n\n| Ref | State | Question | Keys | Answer |\n|---|---|---|---|---|\n| Q1 | answered | Which one? |  | The first |\n\n";

#[test]
fn an_export_with_nothing_from_an_agent_is_as_it_always_was() {
    let mut d = desk();
    assert_eq!(d.exported("04-rulings.md"), PLAIN_RULINGS);
    d.asks("Q1", "raised", None);
    d.user_answers("Q1");
    let today = d.s.rulings("trams").unwrap()[0].decided_on.clone();
    let rulings = format!("{PLAIN_RULINGS}| Q1 | Nora | {today} |  | The first |\n");
    // Also when it is not known how they came in.
    for _ in 0..2 {
        assert_eq!(d.exported("04-rulings.md"), rulings);
        assert_eq!(d.exported("05-open-questions.md"), PLAIN_QUESTIONS);
        d.forget();
    }
}

#[test]
fn an_export_says_what_an_agent_brought_in() {
    let mut d = desk();
    d.asks("Q0", "raised", None);
    d.user_answers("Q0");
    d.forget();
    d.asks("Q1", "raised", None);
    d.user_answers("Q1");
    // Only the rulings have one from an agent, so only their table changes.
    d.s.add_ruling("trams", ruling("RUL-1", Some(LINK)))
        .unwrap();
    let r = d.exported("04-rulings.md");
    for says in [
        "The desk did not see that person decide.",
        "| Quote | Brought in |\n|---|---|---|---|---|---|\n",
        " |  | The first | not recorded how |\n",
        " |  | The first | by the user, on the page |\n",
        "| RUL-1 | the agent says: Product owner | 2026-12-14 |  | Closed stops go | by an agent, source: https://example.com/minutes/7 |\n",
    ] {
        assert!(r.contains(says), "{r}\ndoes not say {says}");
    }
    assert!(!d.exported("05-open-questions.md").contains("rought in"));
    d.asks("Q2", "answered", Some("No"));
    d.asks("Q3", "raised", None);
    let q = d.exported("05-open-questions.md");
    for says in [
        "| Answer | Answer brought in |\n|---|---|---|---|---|---|\n",
        "| No | by an agent, no source given |\n",
        "| Q3 | raised | Which one? |  |  |  |\n",
    ] {
        assert!(q.contains(says), "{q}\ndoes not say {says}");
    }
}
