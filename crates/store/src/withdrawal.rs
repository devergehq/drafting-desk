//! The agent asks to withdraw a question that the developer has answered.
//!
//! The answer is theirs, so the question stays, with its answer, until they say yes or no on the
//! desk. A decision recorded for the question in the meantime ends the request.

use crate::util::Ask as _;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::desk::DeveloperMessage;
use crate::error::{Result, StoreError};
use crate::util::now;
use crate::{begin, session_id, touch, Store};

/// A request that waits for the developer's yes or no.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Withdrawal {
    /// Its number, which the answer names.
    pub id: i64,
    pub reason: String,
    pub at: String,
}

/// What the developer said to a request, and what was on their screen.
#[derive(Debug, Clone)]
pub struct WithdrawalAnswer {
    pub id: i64,
    /// The option they had chosen, as shown beside the request.
    pub option: String,
    pub agreed: bool,
    /// Why the question stays, for the agent. Not used with a yes.
    pub note: String,
}

/// The latest request on a question, unless it has ended. A new one takes the place of the one
/// before.
pub(crate) fn waiting(c: &Connection, point: i64) -> Result<Option<Withdrawal>> {
    Ok(c.ask(
        "SELECT w.id, w.reason, w.asked_at FROM withdrawals w
         WHERE w.id = (SELECT max(id) FROM withdrawals WHERE point_id = ?1)
           AND NOT EXISTS (SELECT 1 FROM withdrawal_answers a WHERE a.withdrawal_id = w.id)",
        [point],
        |r| {
            Ok(Withdrawal {
                id: r.get(0)?,
                reason: r.get(1)?,
                at: r.get(2)?,
            })
        },
    )
    .optional()?)
}

/// The question was settled instead: what was asked no longer waits, also if it opens again.
pub(crate) fn drop_waiting(c: &Connection, point: i64) -> Result<()> {
    if let Some(w) = waiting(c, point)? {
        end(c, w.id, "dropped", None)?;
    }
    Ok(())
}

fn end(c: &Connection, id: i64, answer: &str, message: Option<i64>) -> Result<()> {
    c.execute(
        "INSERT INTO withdrawal_answers (withdrawal_id, answer, message_id, at) VALUES (?1, ?2, ?3, ?4)",
        params![id, answer, message, now()],
    )?;
    Ok(())
}

impl Store {
    /// The agent asks. Asked again for the same reason it is the same request, and what is on the
    /// developer's screen stays as it is.
    pub(crate) fn ask_to_withdraw(&mut self, slug: &str, point: &str, reason: &str) -> Result<()> {
        self.whole(|s| {
            let p = s.point(slug, point)?;
            if p.withdrawal.is_some_and(|w| w.reason == reason) {
                return Ok(());
            }
            let tx = begin(&mut s.conn)?;
            let sid = session_id(&tx, slug)?;
            tx.execute(
                "INSERT INTO withdrawals (point_id, reason, asked_at)
                 SELECT id, ?3, ?4 FROM points WHERE session_id = ?1 AND 'Q-' || num = ?2",
                params![sid, p.reference, reason, now()],
            )?;
            touch(&tx, sid)?;
            tx.commit()?;
            Ok(())
        })
    }

    /// The developer says yes or no to it. A request that no longer waits is refused, and so is a
    /// press beside another answer than the one that stands now. Returns the message that tells
    /// the agent.
    pub fn answer_withdrawal(
        &mut self,
        slug: &str,
        point: &str,
        a: &WithdrawalAnswer,
    ) -> Result<i64> {
        self.whole(|s| {
            let p = s.point(slug, point)?;
            let q = p.reference;
            let stands = p.answer.map(|x| x.option).unwrap_or_default();
            let Some(w) = p.withdrawal.filter(|w| w.id == a.id && a.option == stands) else {
                return Err(StoreError::Changed(q));
            };
            let note = a.note.split_whitespace().collect::<Vec<_>>().join(" ");
            let body = match (a.agreed, note.as_str()) {
                (true, _) => format!("{q} is withdrawn."),
                (false, "") => format!("Keep {q}. My answer is still {stands}."),
                (false, note) => format!("Keep {q}. My answer is still {stands}. {note}"),
            };
            let says = DeveloperMessage::Say {
                section: p.section,
                body,
                reference: Some(q.clone()),
            };
            let message = s.developer_says(slug, says)?;
            if a.agreed {
                s.conn.execute(
                    "UPDATE points SET withdrawn_reason = ?2 WHERE id = (SELECT point_id FROM withdrawals WHERE id = ?1)",
                    params![w.id, w.reason],
                )?;
            }
            end(&s.conn, w.id, if a.agreed { "yes" } else { "no" }, Some(message))?;
            Ok(message)
        })
    }
}
