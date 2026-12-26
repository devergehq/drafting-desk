//! An answer that the developer gave in the conversation instead of on the desk.
//!
//! The agent notes which option they chose and in which words. That is the agent's account and not
//! their answer: the question stays open until they say yes or no to it on the desk. A yes records
//! their choice like any other. After a no the question is open as before, and the agent is told.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::desk::{DeveloperMessage, PointState};
use crate::error::{Result, StoreError};
use crate::util::now;
use crate::{begin, session_id, touch, Store};

/// A note that waits for the developer's yes or no.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Heard {
    /// Its number, which the answer names.
    pub id: i64,
    pub option: String,
    /// What they said, as the agent noted it.
    pub words: String,
    pub at: String,
}

/// The latest note on a question, unless the developer has answered it. A new note takes the place
/// of the one before.
pub(crate) fn waiting(c: &Connection, point: i64) -> Result<Option<Heard>> {
    Ok(c.query_row(
        "SELECT h.id, h.option, h.words, h.heard_at FROM heard h
         WHERE h.id = (SELECT max(id) FROM heard WHERE point_id = ?1)
           AND NOT EXISTS (SELECT 1 FROM heard_answers a WHERE a.heard_id = h.id)",
        [point],
        |r| {
            Ok(Heard {
                id: r.get(0)?,
                option: r.get(1)?,
                words: r.get(2)?,
                at: r.get(3)?,
            })
        },
    )
    .optional()?)
}

/// The words behind a choice that began as a note.
pub(crate) fn words_behind(c: &Connection, message: i64) -> Result<Option<String>> {
    Ok(c.query_row(
        "SELECT h.words FROM heard h JOIN heard_answers a ON a.heard_id = h.id
         WHERE a.message_id = ?1 AND a.agreed = 1",
        [message],
        |r| r.get(0),
    )
    .optional()?)
}

impl Store {
    /// The agent notes what the developer answered in the conversation.
    pub fn hear(&mut self, slug: &str, point: &str, option: &str, words: &str) -> Result<Heard> {
        let words = words.trim();
        if words.is_empty() {
            return Err(StoreError::Invalid(
                "say what the developer said, in their words: --said \"…\"".into(),
            ));
        }
        self.whole(|s| {
            let p = s.point(slug, point)?;
            let q = &p.reference;
            match p.state {
                PointState::Open => {}
                PointState::Answered => {
                    let chose = p.answer.map(|a| a.option).unwrap_or_default();
                    return Err(StoreError::Invalid(format!("The developer has already chosen {chose} on {q}. Only they can change that, on the desk.")));
                }
                PointState::Resolved => {
                    return Err(StoreError::NotLive(q.clone(), "already resolved"))
                }
                PointState::Withdrawn => return Err(StoreError::NotLive(q.clone(), "withdrawn")),
            }
            let option = option.trim();
            let Some(o) = p.options.iter().find(|o| o.label.eq_ignore_ascii_case(option)) else {
                return Err(StoreError::Invalid(format!("{q} has no option `{option}`")));
            };
            // Said again, it is the same note, and what is on the developer's screen stays as it is.
            if let Some(h) = p.heard {
                if h.option == o.label && h.words == words {
                    return Ok(h);
                }
            }
            let tx = begin(&mut s.conn)?;
            let sid = session_id(&tx, slug)?;
            let at = now();
            tx.execute(
                "INSERT INTO heard (point_id, option, words, heard_at)
                 SELECT id, ?3, ?4, ?5 FROM points WHERE session_id = ?1 AND 'Q-' || num = ?2",
                params![sid, q, o.label, words, at],
            )?;
            let id = tx.last_insert_rowid();
            touch(&tx, sid)?;
            tx.commit()?;
            Ok(Heard {
                id,
                option: o.label.clone(),
                words: words.into(),
                at,
            })
        })
    }

    /// The developer says yes or no to what the agent noted. `id` is the note they were shown: one
    /// that is no longer asked is refused. Returns the message that tells the agent.
    pub fn answer_heard(&mut self, slug: &str, point: &str, id: i64, agreed: bool) -> Result<i64> {
        self.whole(|s| {
            let p = s.point(slug, point)?;
            let q = p.reference;
            let Some(h) = p.heard.filter(|h| h.id == id) else {
                return Err(StoreError::Changed(q));
            };
            let says = match agreed {
                true => DeveloperMessage::Choice {
                    point: q,
                    option: h.option,
                    hash: p.content_hash,
                    note: String::new(),
                },
                false => DeveloperMessage::Say {
                    section: p.section,
                    body: format!("I did not choose {} on {q}. It is open again.", h.option),
                    reference: Some(q),
                },
            };
            let message = s.developer_says(slug, says)?;
            s.conn.execute(
                "INSERT INTO heard_answers (heard_id, agreed, message_id) VALUES (?1, ?2, ?3)",
                params![id, agreed, message],
            )?;
            Ok(message)
        })
    }
}
