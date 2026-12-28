//! Handing the developer's messages to the agent, each once, and once more on request.
//!
//! Which messages are unread and that they are read now is one transaction: two readers at the
//! same moment never get the same message. Only what is handed out is marked, and for a command
//! only once its output is written ([`Store::hand_out`]).
//!
//! From another Mac, an answer can be lost on the way. The next call names the lost one, and what
//! that had marked is unread again first, in the same transaction ([`Store::taking`]). So if the
//! next answer cannot be given either, everything is as before it, and still owed.

use rusqlite::params;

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
    /// them too: `give` must not wait long. Without an unread message it gets none, and nothing is
    /// held unless something was lost.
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
        if !self.has_lost() && self.unread(slug)? == 0 {
            return give(self, &[]);
        }
        let mut all = |_: &Message, _: &Desk| true;
        self.taking(|s| {
            let new = s.take(slug, secs, &mut all)?.messages;
            give(s, &new)
        })
    }

    /// Take back what this caller's lost answers had marked, as each look does first. Whether a
    /// message of this session was taken back and not given out since, by this call or by any
    /// before it: a look at another session takes back the messages of this one too.
    pub fn take_back_lost(&mut self, slug: &str) -> Result<bool> {
        if self.has_lost() {
            self.whole(|s| s.take_back())?;
            self.nothing_lost_now();
        }
        let sid = session_id(&self.conn, slug)?;
        Ok(self.conn.ask(
            "SELECT EXISTS (SELECT 1 FROM messages m JOIN reads_by_call c ON c.message_id = m.id
             WHERE m.session_id = ?1
               AND NOT EXISTS (SELECT 1 FROM message_reads r WHERE r.message_id = m.id))",
            [sid],
            |r| r.get(0),
        )?)
    }

    /// Whether this caller has lost answers that were not taken back yet.
    fn has_lost(&self) -> bool {
        self.working.as_ref().is_some_and(|w| !w.lost.is_empty())
    }

    /// Once the marks are back, and not before: a write that failed is tried again whole.
    fn nothing_lost_now(&mut self) {
        if let Some(w) = &mut self.working {
            w.lost.clear();
        }
    }

    /// One look, in one transaction, after what was lost is unread again. That is done once.
    fn taking<T>(&mut self, look: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        let done = self.whole(|s| {
            s.take_back()?;
            look(s)
        })?;
        self.nothing_lost_now();
        Ok(done)
    }

    /// [`Store::inbox`] for an agent's tool. Nothing is taken while something listens. `fits` is
    /// asked for each message, oldest first, whether it still fits into the answer. The first that
    /// does not stays unread, and so do all after it.
    pub fn inbox_that_fits(
        &mut self,
        slug: &str,
        mut fits: impl FnMut(&Message, &Desk) -> bool,
    ) -> Result<Taken> {
        self.taking(|s| {
            let now = now_secs();
            let sid = session_id(&s.conn, slug)?;
            if s.last_heard(sid)?
                .is_some_and(|t| t >= format_utc(now - LISTENING_STALE_SECS))
            {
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
            // Whoever had it before, from now on only this look counts.
            self.conn
                .execute("DELETE FROM reads_by_call WHERE message_id = ?1", [m.id])?;
            if let Some(w) = &self.working {
                if let Some(call) = &w.call {
                    self.conn.execute(
                        "INSERT INTO reads_by_call (message_id, mac, call) VALUES (?1, ?2, ?3)",
                        params![m.id, w.mac, call],
                    )?;
                }
            }
            messages.push((*m).clone());
        }
        Ok(Taken {
            left: unread.len() - messages.len(),
            messages,
            listening: false,
        })
    }
}
