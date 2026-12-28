//! How a ruling, or the answer to a project's question, came onto the desk: the user gave it on the
//! page, or an agent brought it in with a command (DEV-1750).
//!
//! Who decided is a text that an agent writes, so it proves nothing. What the desk itself knows is the
//! way in, and it is noted here in the same transaction, with or without several Macs. Only
//! [`Store::answer_question`], which only the page calls, notes the page. From before this was
//! noted nothing is known, and nothing is guessed from the texts.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension as _};
use serde::Serialize;

use crate::project::{Question, Ruling};
use crate::util::Ask as _;
use crate::{Result, Store, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Page,
    Agent,
    NotRecorded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CameIn {
    pub by: By,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// The Mac it came from, when several are joined.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac_name: Option<String>,
}

/// One that an agent brought in, as `project check` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BroughtIn {
    /// `ruling <ref>` or `question <ref>`.
    pub item: String,
    /// Who decided, as the agent wrote it.
    pub agent_says: Option<String>,
    /// Where it can be read. `None`: the agent gave no source.
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac_name: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Ruling,
    Question,
}

impl Kind {
    fn word(self) -> &'static str {
        match self {
            Kind::Ruling => "ruling",
            Kind::Question => "question",
        }
    }
}

pub(crate) fn is_answered(q: &Question) -> bool {
    q.state == "answered" || q.answer.as_deref().is_some_and(|a| !a.trim().is_empty())
}

/// Whether what stands as the answer differs: the words, who gave it, when, its ruling, or that
/// the question counts as answered.
pub(crate) fn answer_differs(was: &Question, is: &Question) -> bool {
    was.answer != is.answer
        || was.answered_by != is.answered_by
        || was.answered_on != is.answered_on
        || was.ruling != is.ruling
        || (was.state != is.state && is.state == "answered")
}

/// The source of a ruling that an agent brings in: a link that the user can open.
pub(crate) fn check_source(reference: &str, url: Option<&str>) -> Result<()> {
    let url = url.unwrap_or("").trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    if rest.is_some_and(|r| !r.is_empty() && !r.contains(char::is_whitespace)) {
        return Ok(());
    }
    let given = match url {
        "" => "has no source".to_string(),
        other => format!("needs a link as its source, not `{other}`"),
    };
    Err(StoreError::Invalid(format!(
        "ruling {reference} {given}: pass --url https://… with the message, ticket or page where it was decided. \
         If there is none, do not record it yourself: add it as a question (`question add`, with the user as --owner) \
         and ask them to answer it on the project's Blockers page, which records the ruling"
    )))
}

impl Store {
    /// Note how it came in. Called where it is written, in the same transaction.
    pub(crate) fn note_came_in(&self, kind: Kind, item: i64, by: By) -> Result<()> {
        let by = match by {
            By::Page => "page",
            By::Agent => "agent",
            By::NotRecorded => return Ok(()),
        };
        self.conn.execute(
            "INSERT INTO came_in (kind, item, by, agent, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                kind.word(),
                item,
                by,
                self.working.as_ref().map(|w| w.agent),
                crate::now()
            ],
        )?;
        Ok(())
    }

    /// Whether the answer that stands now is the one that the user gave on the page.
    pub(crate) fn answered_on_the_page(&self, project: &str, q: &Question) -> Result<bool> {
        let by: Option<String> = self
            .conn
            .ask(
                "SELECT c.by FROM came_in c JOIN questions q ON q.id = c.item
                 JOIN projects p ON p.id = q.project_id
                 WHERE c.kind = 'question' AND p.slug = ?1 AND q.ref = ?2 ORDER BY c.id DESC LIMIT 1",
                params![project, q.reference],
                |r| r.get(0),
            )
            .optional()?;
        Ok(is_answered(q) && by.as_deref() == Some("page"))
    }

    /// How each ruling and each answer of a project came in, by `ruling <ref>` and `question <ref>`.
    pub(crate) fn came_in(
        &self,
        project: i64,
        rulings: &[Ruling],
        questions: &[Question],
    ) -> Result<BTreeMap<String, CameIn>> {
        let mut noted = noted(&self.conn, project)?;
        let names = rulings
            .iter()
            .map(|r| format!("ruling {}", r.reference))
            .chain(
                questions
                    .iter()
                    .filter(|q| is_answered(q))
                    .map(|q| format!("question {}", q.reference)),
            );
        Ok(names
            .map(|n| {
                let how = noted.remove(&n).unwrap_or(CameIn {
                    by: By::NotRecorded,
                    at: None,
                    mac_name: None,
                });
                (n, how)
            })
            .collect())
    }
}

fn noted(conn: &Connection, project: i64) -> Result<BTreeMap<String, CameIn>> {
    // The newest counts, so the last one of an item stays in the map.
    let mut stmt = conn.prepare_cached(
        "SELECT c.kind || ' ' || coalesce(r.ref, q.ref), c.by, c.at, m.id, m.name
         FROM came_in c
         LEFT JOIN rulings r ON c.kind = 'ruling' AND r.id = c.item
         LEFT JOIN questions q ON c.kind = 'question' AND q.id = c.item
         LEFT JOIN agents a ON a.id = c.agent
         LEFT JOIN macs m ON m.id = a.mac
         WHERE coalesce(r.project_id, q.project_id) = ?1 ORDER BY c.id",
    )?;
    let rows = stmt.query_map([project], |r| {
        let mac: Option<String> = r.get(3)?;
        let name: Option<String> = r.get(4)?;
        let page = r.get::<_, String>(1)? == "page";
        Ok((
            r.get(0)?,
            CameIn {
                by: if page { By::Page } else { By::Agent },
                at: r.get(2)?,
                mac_name: mac.map(|id| crate::caller::Mac { id, name }.called().to_string()),
            },
        ))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub(crate) fn brought_in(
    came: &BTreeMap<String, CameIn>,
    rulings: &[Ruling],
    questions: &[Question],
) -> Vec<BroughtIn> {
    let filled = |t: &str| Some(t.trim().to_string()).filter(|t| !t.is_empty());
    let all = rulings
        .iter()
        .map(|r| (format!("ruling {}", r.reference), filled(&r.who), &r.url))
        .chain(questions.iter().map(|q| {
            (
                format!("question {}", q.reference),
                q.answered_by.as_deref().and_then(filled),
                &q.url,
            )
        }));
    all.filter_map(|(item, agent_says, url)| {
        let how = came.get(&item).filter(|c| c.by == By::Agent)?;
        Some(BroughtIn {
            item,
            agent_says,
            source: url.as_deref().and_then(filled),
            mac_name: how.mac_name.clone(),
        })
    })
    .collect()
}

/// For the export, which goes into a repository: without the name of a Mac.
pub(crate) fn in_words(how: Option<&CameIn>, url: Option<&str>) -> String {
    match how.map(|h| h.by) {
        Some(By::Agent) => match url.map(str::trim).filter(|u| !u.is_empty()) {
            Some(u) => format!("by an agent, source: {u}"),
            None => "by an agent, no source given".into(),
        },
        Some(By::Page) => "by the user, on the page".into(),
        Some(By::NotRecorded) => "not recorded how".into(),
        None => String::new(),
    }
}
