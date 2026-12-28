//! Handing the developer's messages to the agent, each once, and once more on request.
//!
//! Which messages are unread and that they are read now is one transaction: two readers at the
//! same moment never get the same message. Only what is handed out is marked, and for a command
//! only once its output is written ([`Store::hand_out`]).

use rusqlite::{params, OptionalExtension};

use crate::activity::LISTENING_STALE_SECS;
use crate::desk::{Desk, Message};
use crate::error::Result;
use crate::model::Author;
use crate::util::{format_utc, now_secs, Ask as _};
use crate::{session_id, Store};

/// What a look at the inbox gave.
#[derive(Debug, Default)]
pub struct Taken {
    /// Marked read now, oldest first. With `again`, the ones that were marked last.
    pub messages: Vec<Message>,
    /// How many unread messages are left.
    pub left: usize,
    /// Something listens on this inbox, so nothing was taken: the messages are for it.
    pub listening: bool,
}

const UNREAD: &str = "SELECT count(*) FROM messages m WHERE m.session_id = ?1
    AND m.author = 'developer' AND NOT EXISTS (SELECT 1 FROM message_reads r WHERE r.message_id = m.id)";

impl Store {
    /// The developer's messages the agent has not read yet, oldest first. Reading marks
    /// them read, which is how the dashboard knows the agent has seen them.
    pub fn inbox(&mut self, slug: &str) -> Result<Vec<Message>> {
        self.inbox_at(slug, now_secs())
    }

    /// [`Store::inbox`], reading at a given time. For tests.
    #[doc(hidden)]
    pub fn inbox_at(&mut self, slug: &str, secs: i64) -> Result<Vec<Message>> {
        self.hand_out_at(slug, secs, |_, new| Ok(new.to_vec()))
    }

    /// Hand the unread messages to `give`, oldest first, and mark them read once it has given them
    /// on. If it fails, they stay unread. The store is held meanwhile, so that no other look gives
    /// them too: `give` must not wait long. Without an unread message it gets none, and nothing is held.
    pub fn hand_out<T>(
        &mut self,
        slug: &str,
        give: impl FnOnce(&Store, &[Message]) -> Result<T>,
    ) -> Result<T> {
        self.hand_out_at(slug, now_secs(), give)
    }

    fn hand_out_at<T>(
        &mut self,
        slug: &str,
        secs: i64,
        give: impl FnOnce(&Store, &[Message]) -> Result<T>,
    ) -> Result<T> {
        // A waiting command looks more than once a second, and must not take the write lock for it.
        if self.unread(slug)? == 0 {
            return give(self, &[]);
        }
        let mut all = |_: &Message, _: &Desk| true;
        self.whole(|s| {
            let new = s.take(slug, secs, &mut all)?.messages;
            give(s, &new)
        })
    }

    /// [`Store::inbox`] for an agent's tool. Nothing is taken while something listens. `fits` is
    /// asked for each message, oldest first, whether it still fits into the answer. The first that
    /// does not stays unread, and so do all after it.
    pub fn inbox_that_fits(
        &mut self,
        slug: &str,
        mut fits: impl FnMut(&Message, &Desk) -> bool,
    ) -> Result<Taken> {
        self.whole(|s| {
            let now = now_secs();
            let sid = session_id(&s.conn, slug)?;
            let heard: Option<String> = s
                .conn
                .ask(
                    "SELECT listening_at FROM presence WHERE session_id = ?1",
                    [sid],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if heard.is_some_and(|t| t >= format_utc(now - LISTENING_STALE_SECS)) {
                return Ok(Taken {
                    left: s.unread(slug)?,
                    listening: true,
                    ..Default::default()
                });
            }
            s.take(slug, now, &mut fits)
        })
    }

    /// The messages that were marked read last, once more. Marks nothing. Those read within the
    /// same second come together: that can be more than the last look gave, and never less.
    pub fn inbox_again(&self, slug: &str) -> Result<Taken> {
        self.at_once(|s| {
            let sid = session_id(&s.conn, slug)?;
            let last: Vec<i64> = s
                .conn
                .prepare_cached(
                    "SELECT r.message_id FROM message_reads r JOIN messages m ON m.id = r.message_id
                     WHERE m.session_id = ?1 AND r.read_at =
                       (SELECT max(r.read_at) FROM message_reads r
                        JOIN messages m ON m.id = r.message_id WHERE m.session_id = ?1)",
                )?
                .query_map([sid], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let mut messages = s.desk(slug)?.messages;
            messages.retain(|m| last.contains(&m.id));
            Ok(Taken {
                messages,
                left: s.unread(slug)?,
                listening: false,
            })
        })
    }

    /// How many of the developer's messages the agent has not read. Marks nothing.
    pub fn unread(&self, slug: &str) -> Result<usize> {
        let sid = session_id(&self.conn, slug)?;
        let n: i64 = self.conn.ask(UNREAD, [sid], |r| r.get(0))?;
        Ok(n as usize)
    }

    /// The one place that marks messages as read. Called inside a write.
    fn take(
        &mut self,
        slug: &str,
        secs: i64,
        fits: &mut dyn FnMut(&Message, &Desk) -> bool,
    ) -> Result<Taken> {
        let desk = self.desk(slug)?;
        let sid = session_id(&self.conn, slug)?;
        let unread: Vec<&Message> = desk
            .messages
            .iter()
            .filter(|m| m.author == Author::Developer && !m.read)
            .collect();
        // Never before the last look, also if the clock was set back: `inbox_again` goes by it.
        let last: Option<String> = self.conn.ask(
            "SELECT max(r.read_at) FROM message_reads r JOIN messages m ON m.id = r.message_id
             WHERE m.session_id = ?1",
            [sid],
            |r| r.get(0),
        )?;
        let at = format_utc(secs).max(last.unwrap_or_default());
        let mut messages = Vec::new();
        for m in &unread {
            if !fits(m, &desk) {
                break;
            }
            self.conn.execute(
                "INSERT INTO message_reads (message_id, read_at) VALUES (?1, ?2)",
                params![m.id, at],
            )?;
            messages.push((*m).clone());
        }
        Ok(Taken {
            left: unread.len() - messages.len(),
            messages,
            listening: false,
        })
    }
}
