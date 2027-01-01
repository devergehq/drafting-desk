//! The Drafting Desk store.
//!
//! One SQLite file holds every session. The store owns the rules a package's trust rests
//! on, so that no caller (the CLI an agent drives, the server the developer drives) can
//! skip them:
//!
//! * **Every sheet and decision answers at least one requirement.** Adding one with no
//!   requirement link is refused ([`StoreError::NoRequirementLink`]).
//! * **Confirmed is derived, never stored.** A confirmation records a content hash. An
//!   item is confirmed only while its current content still hashes to a confirmed value,
//!   and a sheet's or decision's hash includes the revisions of the requirements it
//!   answers. So amending a requirement turns everything confirmed against it back into
//!   "needs reconfirm", with nothing to update.
//! * **History is append-only.** Amendments, links and confirmations cannot be updated
//!   or deleted, and requirements, sheets and decisions cannot be deleted (see
//!   [`schema`]). Things are withdrawn or superseded, with a reason. The one exception is
//!   the revision a cross-area link is pinned to, which a confirm moves forward.
//!
//! The store has a [`Store::confirm`] function because the server needs it. The CLI, which
//! is what agent sessions call, never calls it.

pub mod activity;
mod batch;
pub mod caller;
pub mod came_in;
mod changes;
pub mod desk;
pub mod error;
pub mod export;
pub mod findings;
pub mod folder;
mod heard;
mod inbox;
pub mod linear;
pub mod model;
mod once;
pub mod project;
mod render;
mod repeat;
pub mod schema;
mod since;
pub mod util;
mod withdrawal;

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{
    params, Connection, OptionalExtension, Savepoint, Transaction, TransactionBehavior,
};

pub use activity::*;
pub use batch::{Added, Became, Changed, Changes, ItemChange, NewItem};
pub use caller::{Caller, Mac, Writer, Written};
pub use changes::{
    ChangeAnswer, Edited, Replaces, Waiting, WaitingEdit, WaitingLink, WaitingRef, WaitingWhy,
};
pub use desk::*;
pub use error::{Result, StoreError};
pub use heard::Heard;
pub use inbox::Taken;
pub use model::*;
pub use once::Place;
pub use since::{Reply, Said, Since, Step, WhatChanged};
pub use withdrawal::{Withdrawal, WithdrawalAnswer};

use util::{hash_fields, now, slugify, Ask as _};

pub struct Store {
    conn: Connection,
    /// Who it works for, when Macs are joined. See [`Store::work_for`].
    working: Option<caller::Working>,
    /// Whether this connection has the triggers that note them.
    notes: bool,
}

/// Turn on write-ahead logging, which stays on. SQLite does not wait its busy timeout for
/// this one, so when two programs make a store at once the second tries again.
fn use_wal(conn: &Connection) -> Result<()> {
    let start = std::time::Instant::now();
    loop {
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Err(e)
                if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy)
                    && start.elapsed() < schema::BUSY =>
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            r => return Ok(r?),
        }
    }
}

/// One write, all of it or nothing. Undone unless it is committed.
pub(crate) enum Write<'c> {
    Whole(Transaction<'c>),
    /// Part of a larger write, such as an import.
    Part(Savepoint<'c>),
}

/// Begin a write. It takes the store's write lock at once, waiting its turn. One that read
/// first and asked for the lock later would be refused without waiting if another program
/// had written in between. A savepoint of its own would do that too.
///
/// A newer version can have upgraded the store since it was opened, by minutes or by days in
/// a server. The number is read under the lock, so nothing is written to such a store.
pub(crate) fn begin(conn: &mut Connection) -> Result<Write<'_>> {
    Ok(match conn.is_autocommit() {
        true => {
            let t = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            schema::unchanged(&t)?;
            Write::Whole(t)
        }
        false => Write::Part(conn.savepoint()?),
    })
}

impl Write<'_> {
    pub(crate) fn commit(self) -> Result<()> {
        match self {
            Write::Whole(t) => t.commit()?,
            Write::Part(s) => s.commit()?,
        }
        Ok(())
    }
}

impl std::ops::Deref for Write<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        match self {
            Write::Whole(t) => t,
            Write::Part(s) => s,
        }
    }
}

impl Store {
    /// Open (and if need be create or upgrade) the store at `path`. One written by a newer
    /// version is refused before anything is written. One at the known version is opened
    /// and nothing is written to it.
    pub fn open(path: &Path) -> Result<Store> {
        let recovering = match schema::version_at(path) {
            Ok(found) => {
                schema::check(found.unwrap_or(0))?;
                false
            }
            // Opening it to write, below, lets SQLite undo the write that was cut off.
            Err(e) if schema::needs_recovery(&e) => true,
            Err(e) => return Err(e.into()),
        };
        if let Some(dir) = path.parent() {
            if !recovering && !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)?;
            }
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    /// Do several writes as one: all of them, or none. [`begin`] inside it makes a part, and so
    /// does another `whole`.
    ///
    /// Whatever goes wrong, the transaction is over afterwards, also when the commit fails
    /// or `work` panics (the server lives on after a panic). One left open would take in
    /// every later write of this store, and lose them all when the program ends.
    pub(crate) fn whole<T>(&mut self, work: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
        // Inside another one the outer one decides: what fails here fails it too, and undoes both.
        if !self.conn.is_autocommit() {
            return work(self);
        }
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let done = catch_unwind(AssertUnwindSafe(|| {
            // As in [`begin`].
            schema::unchanged(&self.conn)?;
            let v = work(self)?;
            self.conn.execute_batch("COMMIT")?;
            Ok(v)
        }));
        if !self.conn.is_autocommit() {
            let _ = self.conn.execute_batch("ROLLBACK");
        }
        done.unwrap_or_else(|panic| resume_unwind(panic))
    }

    /// Read several things as they are at one moment. Faster too: SQLite locks the file once and
    /// not for each question.
    pub fn at_once<T>(&self, read: impl FnOnce(&Store) -> Result<T>) -> Result<T> {
        if !self.conn.is_autocommit() {
            return read(self);
        }
        let tx = self.conn.unchecked_transaction()?;
        let v = read(self)?;
        tx.commit()?;
        Ok(v)
    }

    /// A number that is another one after any program, or another connection of this one, has
    /// written to the store. It says nothing about writes through this `Store` itself.
    pub fn others_wrote(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    fn init(conn: Connection) -> Result<Store> {
        conn.busy_timeout(schema::BUSY)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
        if fk != 1 {
            return Err(StoreError::Invalid(
                "SQLite foreign keys could not be enabled".into(),
            ));
        }
        // Read again on this connection: the first read may have needed a recovery.
        if schema::check(schema::version(&conn)?)? < schema::SCHEMA_VERSION {
            use_wal(&conn)?;
            schema::migrate(&conn)?;
        }
        // The lists ask the same questions for every session. SQLite works each one out once.
        conn.set_prepared_statement_cache_capacity(128);
        Ok(Store {
            conn,
            working: None,
            notes: false,
        })
    }

    /// Whether a newer version upgraded the store since it was opened here.
    pub fn unchanged(&self) -> Result<()> {
        schema::unchanged(&self.conn)
    }

    /// The version number in the store now, not the one this program was built with.
    pub fn version(&self) -> Result<i64> {
        Ok(schema::version(&self.conn)?)
    }

    /// How many rows the store holds, by name, for a health check. A name keeps its meaning
    /// for good: the Millryte app compares the counts of two versions on one store.
    pub fn counts(&self) -> Result<Vec<(&'static str, i64)>> {
        [
            "sessions",
            "requirements",
            "sheets",
            "decisions",
            "confirmations",
            "messages",
        ]
        .into_iter()
        .map(|t| {
            let sql = format!("SELECT count(*) FROM {t}");
            Ok((t, self.conn.query_row(&sql, [], |r| r.get(0))?))
        })
        .collect()
    }

    // ------------------------------------------------------------------------ sessions

    pub fn create_session(&mut self, new: NewSession) -> Result<Session> {
        let title = new.title.trim();
        if title.is_empty() {
            return Err(StoreError::Invalid("a session needs a title".into()));
        }
        let base = match &new.source_ref {
            Some(r) if !r.trim().is_empty() => slugify(&format!("{r} {title}")),
            _ => slugify(title),
        };
        let tx = begin(&mut self.conn)?;
        let mut slug = base.clone();
        let mut n = 2;
        while tx
            .ask(
                "SELECT 1 FROM sessions WHERE slug = ?1",
                [&slug],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            slug = format!("{base}-{n}");
            n += 1;
        }
        let at = now();
        tx.execute(
            "INSERT INTO sessions (slug, title, source_kind, source_ref, source_text, tier, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                slug,
                title,
                new.source_kind.as_str(),
                new.source_ref.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                new.source_text,
                new.tier.as_str(),
                at
            ],
        )?;
        if let Some(a) = &new.area {
            project::attach_area(&tx, &slug, a)?;
        }
        tx.commit()?;
        self.session(&slug)
    }

    pub fn session(&self, slug: &str) -> Result<Session> {
        self.conn
            .ask(
                "SELECT slug, title, source_kind, source_ref, source_text, tier, state, created_at, updated_at,
                        closed_at, closed_outcome, closed_note, pr_url,
                        (SELECT p.slug FROM projects p WHERE p.id = sessions.project_id), area, hold_reason
                 FROM sessions WHERE slug = ?1",
                [slug],
                |r| {
                    Ok((
                        (
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, Option<String>>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, String>(5)?,
                            r.get::<_, String>(6)?,
                            r.get::<_, String>(7)?,
                            r.get::<_, String>(8)?,
                        ),
                        (
                            r.get::<_, Option<String>>(9)?,
                            r.get::<_, Option<String>>(10)?,
                            r.get::<_, String>(11)?,
                            r.get::<_, Option<String>>(12)?,
                        ),
                        (
                            r.get::<_, Option<String>>(13)?,
                            r.get::<_, Option<String>>(14)?,
                            r.get::<_, Option<String>>(15)?,
                        ),
                    ))
                },
            )
            .optional()?
            .map(|((slug, title, sk, source_ref, source_text, tier, state, created_at, updated_at), (closed_at, outcome, note, pr_url), (project, area, hold_reason))| {
                let closed = match (closed_at, outcome) {
                    (Some(at), Some(o)) => Some(Closed { at, outcome: o.parse()?, note }),
                    _ => None,
                };
                Ok(Session {
                    closed,
                    pr_url,
                    project,
                    area,
                    hold_reason: hold_reason.filter(|h| !h.trim().is_empty()),
                    slug,
                    title,
                    source_kind: sk.parse()?,
                    source_ref,
                    source_text,
                    tier: tier.parse()?,
                    state,
                    created_at,
                    updated_at,
                })
            })
            .unwrap_or_else(|| Err(StoreError::NotFound(format!("session `{slug}`"))))
    }

    pub fn list_sessions(&self) -> Result<Vec<SessionSummary>> {
        let slugs: Vec<String> = self
            .conn
            .prepare_cached("SELECT slug FROM sessions ORDER BY updated_at DESC, id DESC")?
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        slugs
            .iter()
            .map(|slug| {
                let p = self.package(slug)?;
                let d = self.desk_of(&p)?;
                Ok(SessionSummary {
                    open_points: d.points.iter().filter(|x| x.needs_you()).count(),
                    needs_you: d.counts.needs_you,
                    sheets: p.sheets.iter().filter(|s| s.status.is_live()).count(),
                    decisions: p.decisions.iter().filter(|d| d.status.is_live()).count(),
                    session: p.session,
                    coverage: p.coverage,
                })
            })
            .collect()
    }

    pub fn mark_exported(&mut self, slug: &str) -> Result<()> {
        let tx = begin(&mut self.conn)?;
        let id = session_id(&tx, slug)?;
        tx.execute(
            "UPDATE sessions SET state = 'exported', updated_at = ?2 WHERE id = ?1",
            params![id, now()],
        )?;
        tx.commit()
    }

    fn session_id(&self, slug: &str) -> Result<i64> {
        session_id(&self.conn, slug)
    }

    // ---------------------------------------------------------------------- close-out

    /// Refuse when the session is closed, naming how and when it ended. The CLI calls this
    /// before every command that is not on its read list, and the store calls it before
    /// every developer write, so a closed session stays as it was until it is reopened.
    pub fn ensure_open(&self, slug: &str) -> Result<()> {
        match self.session(slug)?.closed {
            None => Ok(()),
            Some(c) => Err(StoreError::Closed {
                slug: slug.to_string(),
                outcome: c.outcome.as_str(),
                date: util::day_month(&c.at),
            }),
        }
    }

    /// Close a session out: Shipped or Dropped, with an optional one-line note. The
    /// developer's, like confirming: only the server calls it, never the CLI.
    pub fn close_session(
        &mut self,
        slug: &str,
        outcome: Outcome,
        note: &str,
        by: &str,
    ) -> Result<Session> {
        self.close_session_as_read(slug, outcome, note, by, None)
    }

    /// [`Store::close_session`], with the unfinished items the developer was shown, each with
    /// its content hash. Refused when one was added or changed since.
    pub fn close_session_as_read(
        &mut self,
        slug: &str,
        outcome: Outcome,
        note: &str,
        by: &str,
        read: Option<&[(String, String)]>,
    ) -> Result<Session> {
        let note = note.trim();
        if note.contains('\n') {
            return Err(StoreError::Invalid("keep the note to one line".into()));
        }
        self.whole(|s| {
            s.ensure_open(slug)?;
            if let Some(read) = read {
                if s.unfinished(slug)?.iter().any(|i| !read.contains(i)) {
                    return Err(StoreError::Changed("The list of what is unfinished".into()));
                }
            }
            let id = s.session_id(slug)?;
            let at = now();
            s.conn.execute(
            "UPDATE sessions SET closed_at = ?2, closed_outcome = ?3, closed_note = ?4, updated_at = ?2 WHERE id = ?1",
            params![id, at, outcome.as_str(), note],
        )?;
            s.conn.execute(
            "INSERT INTO session_events (session_id, event, outcome, note, by, at) VALUES (?1, 'closed', ?2, ?3, ?4, ?5)",
            params![id, outcome.as_str(), note, by, at],
        )?;
            s.session(slug)
        })
    }

    /// What the Close dialog lists, by ref and content hash: items that wait for a confirmation,
    /// items with a change that waits, open points, and requirements that nothing satisfies.
    fn unfinished(&self, slug: &str) -> Result<Vec<(String, String)>> {
        let pkg = self.package(slug)?;
        let waits = changes::waits_on_developer;
        let mut left = Vec::new();
        for r in &pkg.requirements {
            if waits(r.status, &r.waiting) || pkg.coverage.gaps.contains(&r.reference) {
                left.push((r.reference.clone(), r.content_hash.clone()));
            }
        }
        for s in pkg.sheets.iter().filter(|s| waits(s.status, &s.waiting)) {
            left.push((s.reference.clone(), s.content_hash.clone()));
        }
        for d in pkg.decisions.iter().filter(|d| waits(d.status, &d.waiting)) {
            left.push((d.reference.clone(), d.content_hash.clone()));
        }
        for q in self.desk(slug)?.points {
            if q.needs_you() {
                left.push((q.reference, q.content_hash));
            }
        }
        Ok(left)
    }

    /// Reopen a closed session. The closed fields clear; the history keeps both lines.
    /// The developer's: only the server calls it.
    pub fn reopen_session(&mut self, slug: &str, by: &str) -> Result<Session> {
        if self.session(slug)?.closed.is_none() {
            return Err(StoreError::Invalid(format!("session {slug} is not closed")));
        }
        let id = self.session_id(slug)?;
        let at = now();
        let tx = begin(&mut self.conn)?;
        tx.execute(
            "UPDATE sessions SET closed_at = NULL, closed_outcome = NULL, closed_note = '', updated_at = ?2 WHERE id = ?1",
            params![id, at],
        )?;
        tx.execute(
            "INSERT INTO session_events (session_id, event, outcome, note, by, at) VALUES (?1, 'reopened', NULL, '', ?2, ?3)",
            params![id, by, at],
        )?;
        tx.commit()?;
        self.session(slug)
    }

    /// Every close and reopen, oldest first.
    pub fn session_events(&self, slug: &str) -> Result<Vec<SessionEvent>> {
        let id = self.session_id(slug)?;
        let rows = self
            .conn
            .prepare_cached("SELECT event, outcome, note, by, at FROM session_events WHERE session_id = ?1 ORDER BY id")?
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(event, outcome, note, by, at)| {
                Ok(SessionEvent {
                    event,
                    outcome: outcome.map(|o| o.parse()).transpose()?,
                    note,
                    by,
                    at,
                })
            })
            .collect()
    }

    /// The pull request that delivers the session: an https URL, or "" to clear it.
    pub fn set_pr(&mut self, slug: &str, url: &str) -> Result<Session> {
        let url = url.trim();
        if !url.is_empty()
            && (!url.starts_with("https://")
                || url.len() <= "https://".len()
                || url.chars().any(char::is_whitespace))
        {
            return Err(StoreError::Invalid(format!(
                "--pr must be an https URL, e.g. https://github.com/org/repo/pull/18, not `{url}`"
            )));
        }
        let tx = begin(&mut self.conn)?;
        let id = session_id(&tx, slug)?;
        tx.execute(
            "UPDATE sessions SET pr_url = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, (!url.is_empty()).then_some(url), now()],
        )?;
        tx.commit()?;
        self.session(slug)
    }

    // -------------------------------------------------------------------- requirements

    pub fn add_requirement(&mut self, slug: &str, new: NewRequirement) -> Result<String> {
        let text = new.text.trim();
        if text.is_empty() {
            return Err(StoreError::Invalid("a requirement needs text".into()));
        }
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        if let Some(spec) = &new.spec {
            project::check_new_key(&tx, sid, &spec.key, &spec.spec_kind)?;
        }
        let num = next_num(&tx, "requirements", sid)?;
        tx.execute(
            "INSERT INTO requirements (session_id, num, kind, origin, source_quote, text, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                sid,
                num,
                new.kind.as_str(),
                new.origin.as_str(),
                new.source_quote.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                text,
                now()
            ],
        )?;
        if let Some(spec) = &new.spec {
            tx.execute(
                "UPDATE requirements SET key = ?2, spec_kind = ?3, spec_text = ?4, held = ?5 WHERE id = ?1",
                params![
                    tx.last_insert_rowid(),
                    spec.key.trim(),
                    spec.spec_kind.trim(),
                    spec.spec_text.as_deref().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(text),
                    spec.held as i64
                ],
            )?;
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(ItemRef::Requirement(num).to_string())
    }

    /// Change what a requirement says. The old text is kept in an amendment with the
    /// reason, and the requirement's revision goes up, which is what turns anything
    /// confirmed against it into "needs reconfirm".
    pub fn amend_requirement(
        &mut self,
        slug: &str,
        reference: &str,
        text: &str,
        reason: &str,
    ) -> Result<i64> {
        self.amend_requirement_as(slug, reference, text, reason, AmendCause::Developer)
    }

    /// Amend with a cause. A requirement loaded from a spec (it has a key) can only be
    /// varied by a ruling recorded in its project, or changed because the spec itself
    /// changed: a developer's edit is not a decision.
    ///
    /// Returns the revision in force afterwards. For a confirmed requirement that is the one it
    /// had: the amendment waits until the developer agrees ([`Store::edit_waits`]).
    pub fn amend_requirement_as(
        &mut self,
        slug: &str,
        reference: &str,
        text: &str,
        reason: &str,
        cause: AmendCause,
    ) -> Result<i64> {
        self.whole(|s| {
            let sid = s.session_id(slug)?;
            let num = project::requirement_num(&s.conn, sid, reference)?;
            let held = s.holds(slug, ItemRef::Requirement(num))?;
            s.amend_now(slug, reference, text, reason, cause, held)
        })
    }

    /// `held`: ask the developer instead.
    pub(crate) fn amend_now(
        &mut self,
        slug: &str,
        reference: &str,
        text: &str,
        reason: &str,
        cause: AmendCause,
        held: bool,
    ) -> Result<i64> {
        let text = text.trim();
        let reason = reason.trim();
        if text.is_empty() || reason.is_empty() {
            return Err(StoreError::Invalid(
                "an amendment needs new text and a reason".into(),
            ));
        }
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let num = project::requirement_num(&tx, sid, reference)?;
        let (rid, old, rev, withdrawn, key): (i64, String, i64, Option<String>, Option<String>) = tx
            .ask(
                "SELECT id, text, revision, withdrawn_reason, key FROM requirements WHERE session_id = ?1 AND num = ?2",
                params![sid, num],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .ok_or_else(|| StoreError::UnknownRequirement(reference.to_string()))?;
        let (cause_text, ruling) = project::check_amend_cause(&tx, sid, key.as_deref(), &cause)?;
        if withdrawn.is_some() {
            return Err(StoreError::NotLive(reference.to_string(), "withdrawn"));
        }
        if held {
            let new = changes::NewText {
                text: text.into(),
                reason: reason.into(),
                cause: cause_text,
                ruling,
            };
            let edit = changes::Edit {
                texts: vec![new],
                ..Default::default()
            };
            changes::hold(&tx, "requirement", rid, reference, edit)?;
            touch(&tx, sid)?;
            tx.commit()?;
            return Ok(rev);
        }
        if old == text {
            return Err(StoreError::Invalid(format!(
                "{reference} already says that"
            )));
        }
        let new_rev = rev + 1;
        tx.execute(
            "INSERT INTO amendments (requirement_id, revision, previous_text, new_text, reason, created_at, cause, ruling)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![rid, new_rev, old, text, reason, now(), cause_text, ruling],
        )?;
        tx.execute(
            "UPDATE requirements SET text = ?2, revision = ?3 WHERE id = ?1",
            params![rid, text, new_rev],
        )?;
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(new_rev)
    }

    // -------------------------------------------------------------------------- sheets

    pub fn add_sheet(&mut self, slug: &str, new: NewSheet) -> Result<String> {
        if new.title.trim().is_empty() {
            return Err(StoreError::Invalid("a sheet needs a title".into()));
        }
        if new.links.is_empty() {
            return Err(StoreError::NoRequirementLink("sheet"));
        }
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let reqs = resolve_links(&tx, sid, &new.links)?;
        let supersedes = match &new.supersedes {
            Some(r) => {
                let reason = since::need_reason(&r.reason, &format!("replacing {}", r.item))?;
                Some((live_target(&tx, sid, &r.item, "sheets")?, reason))
            }
            None => None,
        };
        let frees = match &supersedes {
            Some((old, _)) => changes::may_replace(&tx, "sheet", *old)?,
            None => Vec::new(),
        };
        if let Some(a) = &new.alias {
            project::check_alias(&tx, sid, a, &frees)?;
        }
        let targets = project::resolve_refs(&tx, sid, &new.refs)?;
        let num = next_num(&tx, "sheets", sid)?;
        let at = now();
        tx.execute(
            "INSERT INTO sheets (session_id, num, kind, title, body, mermaid, author, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                sid,
                num,
                new.kind.as_str(),
                new.title.trim(),
                new.body,
                new.mermaid,
                new.author.as_str(),
                at
            ],
        )?;
        let id = tx.last_insert_rowid();
        insert_links(&tx, "sheet", id, &reqs, &at)?;
        if let Some(a) = new
            .alias
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
        {
            tx.execute("UPDATE sheets SET alias = ?2 WHERE id = ?1", params![id, a])?;
        }
        project::insert_refs(&tx, "sheet", id, &targets, &at)?;
        if let Some((old, reason)) = supersedes {
            changes::replace(&tx, "sheet", old, id)?;
            since::keep_reason(&tx, "sheet", id, None, &reason)?;
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(ItemRef::Sheet(num).to_string())
    }

    /// Redraw a sheet in place, and return its revision. `reason`: what changes and why, for the
    /// developer to read beside the change. One that is confirmed stays as it is until they agree
    /// ([`Store::edit_waits`]).
    pub fn revise_sheet(
        &mut self,
        slug: &str,
        reference: &str,
        body: Option<String>,
        mermaid: Option<String>,
        reason: &str,
    ) -> Result<i64> {
        self.whole(|s| {
            let held = match ItemRef::parse(reference)? {
                item @ ItemRef::Sheet(_) => s.holds(slug, item)?,
                _ => false,
            };
            if body.is_some() || mermaid.is_some() {
                since::need_reason(reason, &format!("redrawing {reference}"))?;
            }
            s.revise_now(slug, reference, body, mermaid, reason, held)
        })
    }

    /// `held`: ask the developer instead. `reason` is empty only for an edit that waited since
    /// before reasons were kept.
    pub(crate) fn revise_now(
        &mut self,
        slug: &str,
        reference: &str,
        body: Option<String>,
        mermaid: Option<String>,
        reason: &str,
        held: bool,
    ) -> Result<i64> {
        let reason = reason.trim();
        if body.is_none() && mermaid.is_none() {
            return Err(StoreError::Invalid(
                "revise needs a new body or new Mermaid source".into(),
            ));
        }
        let ItemRef::Sheet(_) = ItemRef::parse(reference)? else {
            return Err(StoreError::Invalid(format!("{reference} is not a sheet")));
        };
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let id = live_target(&tx, sid, reference, "sheets")?;
        let (rev, was, drawn): (i64, String, String) = tx.ask(
            "SELECT revision, body, mermaid FROM sheets WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if held {
            let edit = changes::Edit {
                body,
                mermaid,
                reasons: vec![reason.into()],
                ..Default::default()
            };
            changes::hold(&tx, "sheet", id, reference, edit)?;
            touch(&tx, sid)?;
            tx.commit()?;
            return Ok(rev);
        }
        let said = serde_json::json!({ "body": was, "mermaid": drawn });
        changes::keep_earlier(&tx, "sheet", id, rev, said)?;
        if !reason.is_empty() {
            since::keep_reason(&tx, "sheet", id, Some(rev + 1), reason)?;
        }
        tx.execute(
            "UPDATE sheets SET body = coalesce(?2, body), mermaid = coalesce(?3, mermaid), revision = ?4, revised_at = ?5 WHERE id = ?1",
            params![id, body, mermaid, rev + 1, now()],
        )?;
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(rev + 1)
    }

    // ----------------------------------------------------------------------- decisions

    pub fn add_decision(&mut self, slug: &str, new: NewDecision) -> Result<String> {
        if new.title.trim().is_empty() {
            return Err(StoreError::Invalid("a decision needs a title".into()));
        }
        if new.links.is_empty() {
            return Err(StoreError::NoRequirementLink("decision"));
        }
        if new.chosen.label.trim().is_empty() {
            return Err(StoreError::Invalid(
                "a decision needs a chosen option".into(),
            ));
        }
        for r in &new.rejected {
            if r.label.trim().is_empty() {
                return Err(StoreError::Invalid(
                    "every rejected option needs a label".into(),
                ));
            }
            if r.rejected_reason
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
            {
                return Err(StoreError::Invalid(format!(
                    "rejected option `{}` needs the reason it lost",
                    r.label
                )));
            }
            if r.label.trim() == new.chosen.label.trim() {
                return Err(StoreError::Invalid(format!(
                    "`{}` cannot be both chosen and rejected",
                    r.label
                )));
            }
        }
        project::check_meta(&new.meta)?;
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let reqs = resolve_links(&tx, sid, &new.links)?;
        let supersedes = match &new.supersedes {
            Some(r) => {
                let reason = since::need_reason(&r.reason, &format!("replacing {}", r.item))?;
                Some((live_target(&tx, sid, &r.item, "decisions")?, reason))
            }
            None => None,
        };
        let frees = match &supersedes {
            Some((old, _)) => changes::may_replace(&tx, "decision", *old)?,
            None => Vec::new(),
        };
        if let Some(a) = &new.meta.alias {
            project::check_alias(&tx, sid, a, &frees)?;
        }
        let targets = project::resolve_refs(&tx, sid, &new.refs)?;
        let num = next_num(&tx, "decisions", sid)?;
        let at = now();
        tx.execute(
            "INSERT INTO decisions (session_id, num, title, context, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![sid, num, new.title.trim(), new.context, at],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO options (decision_id, position, label, summary, chosen) VALUES (?1, 0, ?2, ?3, 1)",
            params![id, new.chosen.label.trim(), new.chosen.summary],
        )?;
        for (i, r) in new.rejected.iter().enumerate() {
            tx.execute(
                "INSERT INTO options (decision_id, position, label, summary, chosen, rejected_reason)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![id, i as i64 + 1, r.label.trim(), r.summary, r.rejected_reason.as_deref().map(str::trim)],
            )?;
        }
        insert_links(&tx, "decision", id, &reqs, &at)?;
        project::write_meta(&tx, id, &new.meta)?;
        project::insert_refs(&tx, "decision", id, &targets, &at)?;
        if let Some((old, reason)) = supersedes {
            changes::replace(&tx, "decision", old, id)?;
            since::keep_reason(&tx, "decision", id, None, &reason)?;
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(ItemRef::Decision(num).to_string())
    }

    /// Add a further requirement link to a sheet or decision. Links are append-only: a
    /// link that turns out wrong is answered by superseding the item, not by deleting it.
    /// On a confirmed item it waits until the developer agrees ([`Store::edit_waits`]).
    pub fn add_link(&mut self, slug: &str, target: &str, link: NewLink) -> Result<()> {
        self.whole(|s| s.add_link_in_tx(slug, target, link))
    }

    fn add_link_in_tx(&mut self, slug: &str, target: &str, link: NewLink) -> Result<()> {
        let item = ItemRef::parse(target)?;
        let (kind, table) = match item {
            ItemRef::Sheet(_) => ("sheet", "sheets"),
            ItemRef::Decision(_) => ("decision", "decisions"),
            ItemRef::Requirement(_) => {
                return Err(StoreError::Invalid(
                    "links go from a requirement to a sheet or decision".into(),
                ))
            }
        };
        let held = self.holds(slug, item)?;
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let id = live_target(&tx, sid, target, table)?;
        let reqs = resolve_links(&tx, sid, std::slice::from_ref(&link))?;
        if held {
            let links = reqs
                .into_iter()
                .map(|(requirement, l, pinned)| changes::LinkTo {
                    requirement,
                    role: l.role,
                    rationale: l.rationale.trim().into(),
                    pinned,
                });
            let edit = changes::Edit {
                links: links.collect(),
                ..Default::default()
            };
            changes::hold(&tx, kind, id, target, edit)?;
            touch(&tx, sid)?;
            return tx.commit();
        }
        insert_links(&tx, kind, id, &reqs, &now()).map_err(|e| match e {
            StoreError::Sql(rusqlite::Error::SqliteFailure(f, _))
                if f.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                StoreError::Invalid(format!("{target} already links to {}", link.requirement))
            }
            other => other,
        })?;
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------------- confirmation

    /// Record that the developer agreed to one item as it stands now. Convenience for
    /// [`Store::confirm_items`] without a displayed hash; the server always sends one.
    pub fn confirm(&mut self, slug: &str, reference: &str, by: &str) -> Result<Status> {
        self.confirm_items(slug, &[(reference.to_string(), None)], by)?;
        Ok(Status::Confirmed)
    }

    /// Confirm everything still waiting. Used by tests and tooling; the dashboard sends
    /// the exact items and hashes it showed through [`Store::confirm_items`].
    pub fn confirm_all(&mut self, slug: &str, by: &str) -> Result<Vec<String>> {
        let pkg = self.package(slug)?;
        let items: Vec<(String, Option<String>)> = waiting_items(&pkg)
            .into_iter()
            .map(|(r, _)| (r, None))
            .collect();
        self.confirm_items(slug, &items, by)
    }

    /// Record that the developer agreed to these items. Only the server's authenticated
    /// developer path calls this.
    ///
    /// * **All or nothing.** Every item is checked before anything is written, inside one
    ///   immediate transaction, so a refusal leaves no partial confirmation behind.
    /// * **What was seen is what is confirmed.** Each item may carry the content hash the
    ///   developer was shown. If the item has changed since (an agent revised it while
    ///   the page was open), the whole request is refused with [`StoreError::Changed`].
    ///   The notes beside a decision belong to it: see [`Decision::is_as_shown`].
    /// * **Questions before answers.** A sheet or decision is confirmed only when every
    ///   live requirement it links to is confirmed, already or earlier in this request.
    ///   Requirements in the request are handled first.
    /// * **Confirming re-pins.** Each of the item's links to another area's requirement is
    ///   pinned to that requirement's current revision: the developer has read the item
    ///   against it. The hash shown covers that revision, so one amended since is refused.
    ///
    /// * **What replaces a confirmed item is not among them.** That is a question of its own,
    ///   answered with [`Store::answer_change`].
    ///
    /// Items already confirmed are skipped, unless a link of theirs is pinned to an older
    /// revision: confirming again re-pins it. Returns the refs newly confirmed.
    pub fn confirm_items(
        &mut self,
        slug: &str,
        items: &[(String, Option<String>)],
        by: &str,
    ) -> Result<Vec<String>> {
        self.ensure_open(slug)?;
        self.whole(|s| s.confirm_items_in_tx(slug, items, by, false))
    }

    fn confirm_items_in_tx(
        &self,
        slug: &str,
        items: &[(String, Option<String>)],
        by: &str,
        may_replace: bool,
    ) -> Result<Vec<String>> {
        let pkg = self.package(slug)?;
        let sid = self.session_id(slug)?;
        let mut parsed: Vec<(ItemRef, Option<&String>)> = items
            .iter()
            .map(|(r, h)| Ok((ItemRef::parse(r)?, h.as_ref())))
            .collect::<Result<_>>()?;
        // Requirements first, so answers can rely on questions confirmed in this request.
        parsed.sort_by_key(|(i, _)| !matches!(i, ItemRef::Requirement(_)));

        let mut confirmed_now: std::collections::HashSet<String> = Default::default();
        let mut writes: Vec<(&'static str, ItemRef, String)> = Vec::new();
        let mut repin = false;
        for (item, expected) in parsed {
            let reference = item.to_string();
            let mut replaces = None;
            let mut decision = None;
            let (kind, hash, status, links) = match item {
                ItemRef::Requirement(_) => {
                    let r = find(&pkg.requirements, &reference, |r| &r.reference)?;
                    ("requirement", r.content_hash.clone(), r.status, Vec::new())
                }
                ItemRef::Sheet(_) => {
                    let s = find(&pkg.sheets, &reference, |s| &s.reference)?;
                    replaces = s.replaces.as_ref();
                    ("sheet", s.content_hash.clone(), s.status, s.links.clone())
                }
                ItemRef::Decision(_) => {
                    let d = find(&pkg.decisions, &reference, |d| &d.reference)?;
                    replaces = d.replaces.as_ref();
                    decision = Some(d);
                    (
                        "decision",
                        d.content_hash.clone(),
                        d.status,
                        d.links.clone(),
                    )
                }
            };
            if let Some(expected) = expected {
                if !decision.map_or(*expected == hash, |d| d.is_as_shown(expected)) {
                    return Err(StoreError::Changed(reference));
                }
            }
            if let Some(old) = replaces.filter(|_| !may_replace) {
                return Err(StoreError::Invalid(format!(
                    "{reference} would replace {}, which you confirmed. Answer that on {reference} itself",
                    old.reference
                )));
            }
            match status {
                Status::Confirmed if !links.iter().any(|l| l.newer_revision) => continue,
                Status::Superseded => return Err(StoreError::NotLive(reference, "superseded")),
                Status::Withdrawn => return Err(StoreError::NotLive(reference, "withdrawn")),
                Status::Confirmed | Status::Proposed | Status::NeedsReconfirm => {}
            }
            let unconfirmed: Vec<String> = links
                .iter()
                .filter(|l| {
                    pkg.requirements
                        .iter()
                        .find(|r| r.reference == l.requirement)
                        .map(|r| {
                            r.status.is_live()
                                && r.status != Status::Confirmed
                                && !confirmed_now.contains(&r.reference)
                        })
                        .unwrap_or(false)
                })
                .map(|l| l.requirement.clone())
                .collect();
            if !unconfirmed.is_empty() {
                return Err(StoreError::RequirementsUnconfirmed(unconfirmed));
            }
            repin |= links.iter().any(|l| l.newer_revision);
            confirmed_now.insert(reference);
            writes.push((kind, item, hash));
        }

        let mut targets: Vec<(&'static str, i64, ItemRef, String)> = Vec::new();
        for (kind, item, hash) in writes {
            let (table, num) = table_of(item);
            let id: i64 = self.conn.query_row(
                &format!("SELECT id FROM {table} WHERE session_id = ?1 AND num = ?2"),
                params![sid, num],
                |r| r.get(0),
            )?;
            targets.push((kind, id, item, hash));
        }
        if repin {
            for (kind, id, _, _) in &targets {
                repin_links(&self.conn, kind, *id)?;
            }
            // An item's hash covers the revisions its links are pinned to, so the hash
            // to record is the one it has now.
            let pkg = self.package(slug)?;
            for (_, _, item, hash) in &mut targets {
                let reference = item.to_string();
                *hash = match item {
                    ItemRef::Requirement(_) => {
                        find(&pkg.requirements, &reference, |r| &r.reference)?
                            .content_hash
                            .clone()
                    }
                    ItemRef::Sheet(_) => find(&pkg.sheets, &reference, |s| &s.reference)?
                        .content_hash
                        .clone(),
                    ItemRef::Decision(_) => find(&pkg.decisions, &reference, |d| &d.reference)?
                        .content_hash
                        .clone(),
                };
            }
        }

        let at = now();
        let mut done = Vec::new();
        for (kind, id, item, hash) in targets {
            self.conn.execute(
                "INSERT INTO confirmations (target_kind, target_id, content_hash, confirmed_by, confirmed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![kind, id, hash, by, at],
            )?;
            done.push(item.to_string());
        }
        if !done.is_empty() {
            self.conn.execute(
                "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
                params![sid, at],
            )?;
        }
        Ok(done)
    }

    // ------------------------------------------------------------------------- reading

    /// Everything in a session, with every status and the coverage worked out.
    pub fn package(&self, slug: &str) -> Result<Package> {
        let session = self.session(slug)?;
        let sid = self.session_id(slug)?;
        let c = &self.conn;

        let mut open = changes::open_in(c, sid)?;

        // confirmations: (kind, id) -> [(hash, at)]
        let mut confirmations: HashMap<(String, i64), Vec<(String, String)>> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT c.target_kind, c.target_id, c.content_hash, c.confirmed_at FROM confirmations c
                 WHERE (c.target_kind = 'requirement' AND c.target_id IN (SELECT id FROM requirements WHERE session_id = ?1))
                    OR (c.target_kind = 'sheet' AND c.target_id IN (SELECT id FROM sheets WHERE session_id = ?1))
                    OR (c.target_kind = 'decision' AND c.target_id IN (SELECT id FROM decisions WHERE session_id = ?1))
                 ORDER BY c.id",
            )?;
            let rows = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            for row in rows {
                let (k, id, h, at) = row?;
                confirmations.entry((k, id)).or_default().push((h, at));
            }
        }
        let derive = |kind: &str,
                      id: i64,
                      hash: &str,
                      withdrawn: bool,
                      superseded: bool|
         -> (Status, Option<String>) {
            if withdrawn {
                return (Status::Withdrawn, None);
            }
            if superseded {
                return (Status::Superseded, None);
            }
            match confirmations.get(&(kind.to_string(), id)) {
                Some(list) => match list.iter().rev().find(|(h, _)| h == hash) {
                    Some((_, at)) => (Status::Confirmed, Some(at.clone())),
                    None => (Status::NeedsReconfirm, None),
                },
                None => (Status::Proposed, None),
            }
        };
        // When any version of an item was last confirmed: the baseline its changes are read from.
        let last_confirmed = |kind: &str, id: i64| -> Option<String> {
            confirmations
                .get(&(kind.to_string(), id))
                .and_then(|l| l.last())
                .map(|(_, at)| at.clone())
        };

        // requirements
        let mut amendments: HashMap<i64, Vec<Amendment>> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT a.requirement_id, a.revision, a.previous_text, a.new_text, a.reason, a.created_at, a.cause, a.ruling
                 FROM amendments a JOIN requirements q ON q.id = a.requirement_id
                 WHERE q.session_id = ?1 ORDER BY a.revision",
            )?;
            let rows = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    Amendment {
                        revision: r.get(1)?,
                        previous_text: r.get(2)?,
                        new_text: r.get(3)?,
                        reason: r.get(4)?,
                        at: r.get(5)?,
                        cause: r.get(6)?,
                        ruling: r.get(7)?,
                    },
                ))
            })?;
            for row in rows {
                let (rid, a) = row?;
                amendments.entry(rid).or_default().push(a);
            }
        }
        let mut requirements = Vec::new();
        let mut req_by_id: HashMap<i64, (String, i64)> = HashMap::new();
        let mut req_amends: HashMap<String, Vec<Amendment>> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT id, num, kind, origin, source_quote, text, revision, withdrawn_reason,
                        key, spec_kind, spec_text, held, intent
                 FROM requirements WHERE session_id = ?1 ORDER BY num",
            )?;
            let rows = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    (
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, i64>(11)? == 1,
                        r.get::<_, Option<String>>(12)?,
                    ),
                ))
            })?;
            let open_keys = project::open_question_keys(c, sid)?;
            for row in rows {
                let (id, num, kind, origin, source_quote, text, revision, withdrawn_reason, spec) =
                    row?;
                let (key, spec_kind, spec_text, held, intent) = spec;
                let intent = intent.filter(|i| !i.trim().is_empty());
                let kind: RequirementKind = kind.parse()?;
                let hash = project::requirement_hash_with(kind, &text, revision, intent.as_deref());
                let (status, _) =
                    derive("requirement", id, &hash, withdrawn_reason.is_some(), false);
                let reference = ItemRef::Requirement(num).to_string();
                let amends = amendments.remove(&id).unwrap_or_default();
                let spec_status = key.as_ref().map(|k| {
                    if held {
                        SpecStatus::Held
                    } else if amends.iter().any(|a| a.cause == "ruling") {
                        SpecStatus::Varied
                    } else if open_keys.contains(k) {
                        SpecStatus::Open
                    } else {
                        SpecStatus::AsSpec
                    }
                });
                req_by_id.insert(id, (reference.clone(), revision));
                req_amends.insert(reference.clone(), amends.clone());
                let last_confirmed_at = last_confirmed("requirement", id);
                let changed = if status == Status::NeedsReconfirm {
                    reconfirm_causes(
                        last_confirmed_at.as_deref(),
                        &[Dep::itself(&reference)],
                        &[],
                        &req_amends,
                        None,
                    )
                } else {
                    Vec::new()
                };
                requirements.push(Requirement {
                    reference,
                    kind,
                    origin: origin.parse()?,
                    source_quote,
                    original_text: amends.first().map(|a| a.previous_text.clone()),
                    content_hash: hash,
                    text,
                    revision,
                    withdrawn_reason,
                    amendments: amends,
                    status,
                    last_confirmed_at,
                    changed,
                    key,
                    spec_kind,
                    spec_text,
                    spec_status,
                    held,
                    intent,
                    waiting: open.on.remove(&("requirement".to_string(), id)),
                });
            }
        }

        // links: (kind, target id) -> [Link], and when each was made
        let mut links: HashMap<(String, i64), Vec<Link>> = HashMap::new();
        let mut incoming: std::collections::HashSet<String> = Default::default();
        let mut link_times: HashMap<(String, i64), Vec<(String, String)>> = HashMap::new();
        // (kind, target id) -> "requirement@current revision", for links pinned to an older one
        let mut newer: HashMap<(String, i64), Vec<String>> = HashMap::new();
        {
            // Links whose target is in this session (the requirement may be in another area),
            // and links from this session's requirements to items in other areas, which only
            // count toward this session's coverage.
            let mut stmt = c.prepare_cached(
                "SELECT l.target_kind, l.target_id, l.requirement_id, l.role, l.rationale,
                        CASE WHEN l.created_at > CASE l.target_kind
                            WHEN 'sheet' THEN (SELECT created_at FROM sheets WHERE id = l.target_id)
                            ELSE (SELECT created_at FROM decisions WHERE id = l.target_id) END
                        THEN l.created_at END,
                        l.pinned_revision, q.session_id, q.num, q.revision, q.key,
                        coalesce(s.area, s.slug),
                        CASE l.target_kind
                            WHEN 'sheet' THEN (SELECT session_id FROM sheets WHERE id = l.target_id)
                            ELSE (SELECT session_id FROM decisions WHERE id = l.target_id) END,
                        CASE l.target_kind
                            WHEN 'sheet' THEN (SELECT superseded_by IS NULL AND withdrawn_reason IS NULL FROM sheets WHERE id = l.target_id)
                            ELSE (SELECT superseded_by IS NULL AND withdrawn_reason IS NULL FROM decisions WHERE id = l.target_id) END
                 FROM links l JOIN requirements q ON q.id = l.requirement_id
                 JOIN sessions s ON s.id = q.session_id
                 WHERE l.requirement_id IN (SELECT id FROM requirements WHERE session_id = ?1)
                    OR (l.target_kind = 'sheet' AND l.target_id IN (SELECT id FROM sheets WHERE session_id = ?1))
                    OR (l.target_kind = 'decision' AND l.target_id IN (SELECT id FROM decisions WHERE session_id = ?1))
                 ORDER BY q.session_id, q.num",
            )?;
            let rows = stmt.query_map([sid], |r| {
                Ok((
                    (
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                    ),
                    (
                        r.get::<_, Option<i64>>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, String>(11)?,
                        r.get::<_, i64>(12)?,
                        r.get::<_, i64>(13)? == 1,
                    ),
                ))
            })?;
            for row in rows {
                // `at` is set only for a link added after its item was written: one made
                // with the item is part of what was first proposed, never a change.
                let (
                    (k, tid, rid, role, rationale, at),
                    (pinned, req_sid, req_num, req_rev, key, req_area, target_sid, target_live),
                ) = row?;
                if target_sid != sid {
                    if req_sid == sid && target_live && role == "satisfies" {
                        if let Some((reference, _)) = req_by_id.get(&rid) {
                            incoming.insert(reference.clone());
                        }
                    }
                    continue;
                }
                let link = if req_sid == sid {
                    let (reference, revision) = req_by_id.get(&rid).cloned().ok_or_else(|| {
                        StoreError::Invalid("link to an unknown requirement".into())
                    })?;
                    Link {
                        requirement: reference,
                        role: role.parse()?,
                        rationale,
                        requirement_revision: revision,
                        area: None,
                        key: None,
                        pinned_revision: None,
                        newer_revision: false,
                    }
                } else {
                    let shown = key
                        .clone()
                        .unwrap_or_else(|| format!("{req_area}/{}", ItemRef::Requirement(req_num)));
                    let pinned_rev = pinned.unwrap_or(req_rev);
                    Link {
                        requirement: shown,
                        role: role.parse()?,
                        rationale,
                        requirement_revision: pinned_rev,
                        area: Some(req_area),
                        key,
                        pinned_revision: Some(pinned_rev),
                        newer_revision: req_rev > pinned_rev,
                    }
                };
                if let Some(at) = at {
                    link_times
                        .entry((k.clone(), tid))
                        .or_default()
                        .push((link.requirement.clone(), at));
                }
                if link.newer_revision {
                    newer
                        .entry((k.clone(), tid))
                        .or_default()
                        .push(format!("{}@{req_rev}", link.requirement));
                }
                links.entry((k, tid)).or_default().push(link);
            }
        }
        let item_refs = project::item_refs(c, sid)?;

        // sheets
        let mut sheets = Vec::new();
        let mut sheet_ref: HashMap<i64, String> = HashMap::new();
        let mut sheet_rows = Vec::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT id, num, kind, title, body, mermaid, revision, author, superseded_by, withdrawn_reason, section, revised_at, alias
                 FROM sheets WHERE session_id = ?1 ORDER BY num",
            )?;
            let rows = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                    r.get::<_, Option<String>>(12)?,
                ))
            })?;
            for row in rows {
                let row = row?;
                sheet_ref.insert(row.0, ItemRef::Sheet(row.1).to_string());
                sheet_rows.push(row);
            }
        }
        let mut sheet_supersedes: HashMap<i64, i64> = HashMap::new();
        for row in &sheet_rows {
            // A replacement that waits counts here too, so that the hash is the same before and
            // after the developer agrees.
            let waits = open.new.get(&("sheet".to_string(), row.0)).copied();
            if let Some(by) = row.8.or(waits) {
                sheet_supersedes.insert(by, row.0);
            }
        }
        for (
            id,
            num,
            kind,
            title,
            body,
            mermaid,
            revision,
            author,
            superseded_by,
            withdrawn_reason,
            section,
            revised_at,
            alias,
        ) in sheet_rows
        {
            let kind: SheetKind = kind.parse()?;
            let ls = links.remove(&("sheet".to_string(), id)).unwrap_or_default();
            let refs = item_refs
                .get(&("sheet".to_string(), id))
                .cloned()
                .unwrap_or_default();
            let hash = project::extend_hash(
                sheet_hash(kind, &title, &body, &mermaid, revision, &ls),
                &[alias.as_deref().unwrap_or("")],
                &refs,
            );
            let (status, confirmed_at) = derive(
                "sheet",
                id,
                &hash,
                withdrawn_reason.is_some(),
                superseded_by.is_some(),
            );
            let last_confirmed_at = last_confirmed("sheet", id);
            let changed = if status == Status::NeedsReconfirm {
                let reqs: Vec<Dep> = ls.iter().map(Dep::from).collect();
                reconfirm_causes(
                    last_confirmed_at.as_deref(),
                    &reqs,
                    link_times
                        .get(&("sheet".to_string(), id))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    &req_amends,
                    Some((revision, revised_at)),
                )
            } else {
                Vec::new()
            };
            sheets.push(Sheet {
                reference: ItemRef::Sheet(num).to_string(),
                kind,
                title,
                body,
                mermaid,
                revision,
                author: author.parse()?,
                supersedes: sheet_supersedes
                    .get(&id)
                    .and_then(|o| sheet_ref.get(o))
                    .cloned(),
                superseded_by: superseded_by.and_then(|b| sheet_ref.get(&b)).cloned(),
                withdrawn_reason,
                section,
                alias,
                refs,
                links: ls,
                status,
                content_hash: shown_hash(hash, newer.get(&("sheet".to_string(), id))),
                confirmed_at,
                last_confirmed_at,
                changed,
                waiting: open.on.remove(&("sheet".to_string(), id)),
                replaces: open.by.remove(&("sheet".to_string(), id)),
            });
        }

        // decisions
        let mut options: HashMap<i64, Vec<(bool, DecisionOption)>> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT o.decision_id, o.chosen, o.label, o.summary, o.rejected_reason
                 FROM options o JOIN decisions d ON d.id = o.decision_id
                 WHERE d.session_id = ?1 ORDER BY o.decision_id, o.position",
            )?;
            let rows = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)? == 1,
                    DecisionOption {
                        label: r.get(2)?,
                        summary: r.get(3)?,
                        rejected_reason: r.get(4)?,
                    },
                ))
            })?;
            for row in rows {
                let (did, chosen, o) = row?;
                options.entry(did).or_default().push((chosen, o));
            }
        }
        let mut decision_rows = Vec::new();
        let mut decision_ref: HashMap<i64, String> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT id, num, title, context, superseded_by, withdrawn_reason, created_at,
                        kind, alias, layer, mechanism, prevents, repo
                 FROM decisions WHERE session_id = ?1 ORDER BY num",
            )?;
            let rows = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    (
                        r.get::<_, String>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, Option<String>>(12)?,
                    ),
                ))
            })?;
            for row in rows {
                let row = row?;
                decision_ref.insert(row.0, ItemRef::Decision(row.1).to_string());
                decision_rows.push(row);
            }
        }
        let mut decision_supersedes: HashMap<i64, i64> = HashMap::new();
        for row in &decision_rows {
            // As for the sheets.
            let waits = open.new.get(&("decision".to_string(), row.0)).copied();
            if let Some(by) = row.4.or(waits) {
                decision_supersedes.insert(by, row.0);
            }
        }
        let mut decisions = Vec::new();
        for (id, num, title, context, superseded_by, withdrawn_reason, created_at, meta) in
            decision_rows
        {
            let (dkind, alias, layer, mechanism, prevents, repo) = meta;
            let refs = item_refs
                .get(&("decision".to_string(), id))
                .cloned()
                .unwrap_or_default();
            let opts = options.remove(&id).unwrap_or_default();
            let chosen = opts
                .iter()
                .find(|(c, _)| *c)
                .map(|(_, o)| o.clone())
                .ok_or_else(|| {
                    StoreError::Invalid(format!("decision D-{num} has no chosen option"))
                })?;
            let rejected: Vec<DecisionOption> = opts
                .into_iter()
                .filter(|(c, _)| !*c)
                .map(|(_, o)| o)
                .collect();
            let ls = links
                .remove(&("decision".to_string(), id))
                .unwrap_or_default();
            let supersedes = decision_supersedes
                .get(&id)
                .and_then(|o| decision_ref.get(o))
                .cloned();
            let hash = project::extend_hash(
                decision_hash(
                    &title,
                    &context,
                    &chosen,
                    &rejected,
                    &ls,
                    supersedes.as_deref(),
                ),
                &[
                    if dkind == "design" {
                        ""
                    } else {
                        dkind.as_str()
                    },
                    alias.as_deref().unwrap_or(""),
                    layer.as_deref().unwrap_or(""),
                    mechanism.as_deref().unwrap_or(""),
                    prevents.as_deref().unwrap_or(""),
                    repo.as_deref().unwrap_or(""),
                ],
                &refs,
            );
            let (status, confirmed_at) = derive(
                "decision",
                id,
                &hash,
                withdrawn_reason.is_some(),
                superseded_by.is_some(),
            );
            let last_confirmed_at = last_confirmed("decision", id);
            let changed = if status == Status::NeedsReconfirm {
                let reqs: Vec<Dep> = ls.iter().map(Dep::from).collect();
                reconfirm_causes(
                    last_confirmed_at.as_deref(),
                    &reqs,
                    link_times
                        .get(&("decision".to_string(), id))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    &req_amends,
                    None,
                )
            } else {
                Vec::new()
            };
            decisions.push(Decision {
                reference: ItemRef::Decision(num).to_string(),
                title,
                context,
                chosen,
                rejected,
                supersedes,
                superseded_by: superseded_by.and_then(|b| decision_ref.get(&b)).cloned(),
                withdrawn_reason,
                links: ls,
                status,
                content_hash: shown_hash(hash, newer.get(&("decision".to_string(), id))),
                confirmed_at,
                last_confirmed_at,
                changed,
                created_at,
                kind: dkind,
                alias,
                layer,
                mechanism,
                prevents,
                repo,
                refs,
                waiting: open.on.remove(&("decision".to_string(), id)),
                replaces: open.by.remove(&("decision".to_string(), id)),
                other_choice: vec![],
                noted_hash: None,
            });
        }

        desk::mark_other_choices(c, sid, &mut decisions)?;
        let coverage = coverage_of(&requirements, &sheets, &decisions, &incoming);
        Ok(Package {
            session,
            requirements,
            sheets,
            decisions,
            coverage,
        })
    }

    pub fn coverage(&self, slug: &str) -> Result<Coverage> {
        Ok(self.package(slug)?.coverage)
    }
}

/// Refs of live items still waiting for the developer, with their content hashes.
///
/// Without what would replace a confirmed item: that is answered on its own.
pub fn waiting_items(p: &Package) -> Vec<(String, String)> {
    let waiting = |s: Status| matches!(s, Status::Proposed | Status::NeedsReconfirm);
    p.requirements
        .iter()
        .filter(|r| waiting(r.status))
        .map(|r| (r.reference.clone(), r.content_hash.clone()))
        .chain(
            p.sheets
                .iter()
                .filter(|s| waiting(s.status) && s.replaces.is_none())
                .map(|s| (s.reference.clone(), s.content_hash.clone())),
        )
        .chain(
            p.decisions
                .iter()
                .filter(|d| waiting(d.status) && d.replaces.is_none())
                .map(|d| (d.reference.clone(), d.content_hash.clone())),
        )
        .collect()
}

// ------------------------------------------------------------------- reconfirm causes

/// Why an item confirmed at `since` no longer matches what was confirmed, read from the
/// append-only record: amendments to the requirements it answers (or to itself), links
/// added since, and, for a sheet, a revision. Every write that changes a content hash is
/// one of these, so `Unknown` appears only for a sheet revised before schema v4 recorded
/// when, or a record edited by hand.
/// A requirement an item depends on, and how: through a link, or by being it.
#[derive(Clone)]
struct Dep {
    requirement: String,
    role: Option<Role>,
    rationale: String,
}

impl Dep {
    fn itself(reference: &str) -> Dep {
        Dep {
            requirement: reference.to_string(),
            role: None,
            rationale: String::new(),
        }
    }
}

impl From<&Link> for Dep {
    fn from(l: &Link) -> Dep {
        Dep {
            requirement: l.requirement.clone(),
            role: Some(l.role),
            rationale: l.rationale.clone(),
        }
    }
}

fn reconfirm_causes(
    since: Option<&str>,
    requirements: &[Dep],
    link_times: &[(String, String)],
    amendments: &HashMap<String, Vec<Amendment>>,
    sheet_revision: Option<(i64, Option<String>)>,
) -> Vec<ReconfirmCause> {
    let Some(since) = since else {
        return Vec::new();
    };
    // Strictly after the confirm first. Timestamps are to the second, so when nothing is
    // strictly later, a change in the same second as the confirm is the one that broke it.
    let strict = changes_since(
        since,
        true,
        requirements,
        link_times,
        amendments,
        &sheet_revision,
    );
    let mut out = if strict.is_empty() {
        changes_since(
            since,
            false,
            requirements,
            link_times,
            amendments,
            &sheet_revision,
        )
    } else {
        strict
    };
    if out.is_empty() {
        if let Some((revision, None)) = sheet_revision {
            // Revised before v4 recorded when: with nothing else to explain the change, the
            // revision is the only write left that could have made it.
            if revision > 1 {
                out.push(ReconfirmCause::Revised { revision, at: None });
            }
        }
    }
    out.sort_by(|a, b| cause_at(a).cmp(&cause_at(b)));
    if out.is_empty() {
        out.push(ReconfirmCause::Unknown);
    }
    out
}

fn changes_since(
    since: &str,
    strict: bool,
    requirements: &[Dep],
    link_times: &[(String, String)],
    amendments: &HashMap<String, Vec<Amendment>>,
    sheet_revision: &Option<(i64, Option<String>)>,
) -> Vec<ReconfirmCause> {
    let after = |at: &str| if strict { at > since } else { at >= since };
    let mut out: Vec<ReconfirmCause> = Vec::new();
    for d in requirements {
        // Every amendment since the confirm, as one change: from the text that was confirmed
        // to the text now, naming each step.
        let since_confirm: Vec<&Amendment> = amendments
            .get(&d.requirement)
            .into_iter()
            .flatten()
            .filter(|a| after(&a.at))
            .collect();
        if let (Some(first), Some(last)) = (since_confirm.first(), since_confirm.last()) {
            out.push(ReconfirmCause::Amended {
                requirement: d.requirement.clone(),
                previous_text: first.previous_text.clone(),
                new_text: last.new_text.clone(),
                reason: last.reason.clone(),
                at: last.at.clone(),
                steps: since_confirm
                    .iter()
                    .map(|a| AmendStep {
                        at: a.at.clone(),
                        reason: a.reason.clone(),
                        previous_text: a.previous_text.clone(),
                        new_text: a.new_text.clone(),
                    })
                    .collect(),
                role: d.role,
                rationale: d.rationale.clone(),
            });
        }
    }
    for (r, at) in link_times {
        if after(at) {
            let d = requirements.iter().find(|d| &d.requirement == r);
            out.push(ReconfirmCause::Linked {
                requirement: r.clone(),
                at: at.clone(),
                role: d.and_then(|d| d.role),
                rationale: d.map(|d| d.rationale.clone()).unwrap_or_default(),
            });
        }
    }
    if let Some((revision, Some(at))) = sheet_revision {
        if after(at) {
            out.push(ReconfirmCause::Revised {
                revision: *revision,
                at: Some(at.clone()),
            });
        }
    }
    out
}

fn cause_at(c: &ReconfirmCause) -> Option<&str> {
    match c {
        ReconfirmCause::Amended { at, .. } | ReconfirmCause::Linked { at, .. } => Some(at),
        ReconfirmCause::Revised { at, .. } => at.as_deref(),
        ReconfirmCause::Unknown => None,
    }
}

// ----------------------------------------------------------------------------- hashing

pub(crate) fn requirement_hash(kind: RequirementKind, text: &str, revision: i64) -> String {
    hash_fields(&["requirement", kind.as_str(), text, &revision.to_string()])
}

fn links_fingerprint(links: &[Link]) -> String {
    let mut parts: Vec<String> = links
        .iter()
        .map(|l| {
            format!(
                "{}@{}:{}:{}",
                l.requirement,
                l.requirement_revision,
                l.role.as_str(),
                l.rationale
            )
        })
        .collect();
    parts.sort();
    parts.join(";")
}

/// The hash an item is shown with, and confirmed by. While a link is pinned to an older
/// revision it also covers the revision a confirm would re-pin to, so an amendment made
/// after the page loaded refuses the confirm. Status is worked out from the plain hash:
/// another area's amendment never makes an item need a reconfirm.
fn shown_hash(hash: String, newer: Option<&Vec<String>>) -> String {
    match newer {
        None => hash,
        Some(n) => hash_fields(&["newer", &hash, &n.join(";")]),
    }
}

fn sheet_hash(
    kind: SheetKind,
    title: &str,
    body: &str,
    mermaid: &str,
    revision: i64,
    links: &[Link],
) -> String {
    hash_fields(&[
        "sheet",
        kind.as_str(),
        title,
        body,
        mermaid,
        &revision.to_string(),
        &links_fingerprint(links),
    ])
}

fn decision_hash(
    title: &str,
    context: &str,
    chosen: &DecisionOption,
    rejected: &[DecisionOption],
    links: &[Link],
    supersedes: Option<&str>,
) -> String {
    let rejected: Vec<String> = rejected
        .iter()
        .map(|o| {
            format!(
                "{}|{}|{}",
                o.label,
                o.summary,
                o.rejected_reason.as_deref().unwrap_or("")
            )
        })
        .collect();
    hash_fields(&[
        "decision",
        title,
        context,
        &chosen.label,
        &chosen.summary,
        &rejected.join("\u{1f}"),
        &links_fingerprint(links),
        supersedes.unwrap_or(""),
    ])
}

// --------------------------------------------------------------------------- coverage

fn coverage_of(
    requirements: &[Requirement],
    sheets: &[Sheet],
    decisions: &[Decision],
    incoming: &std::collections::HashSet<String>,
) -> Coverage {
    let live_links = sheets
        .iter()
        .filter(|s| s.status.is_live())
        .flat_map(|s| s.links.iter())
        .chain(
            decisions
                .iter()
                .filter(|d| d.status.is_live())
                .flat_map(|d| d.links.iter()),
        );
    let satisfied: std::collections::HashSet<&str> = live_links
        .filter(|l| l.role == Role::Satisfies && l.area.is_none())
        .map(|l| l.requirement.as_str())
        .chain(incoming.iter().map(String::as_str))
        .collect();
    let live: Vec<&Requirement> = requirements.iter().filter(|r| r.status.is_live()).collect();
    let gaps: Vec<String> = live
        .iter()
        .filter(|r| !satisfied.contains(r.reference.as_str()))
        .map(|r| r.reference.clone())
        .collect();
    let statuses = requirements
        .iter()
        .map(|r| r.status)
        .chain(sheets.iter().map(|s| s.status))
        .chain(decisions.iter().map(|d| d.status));
    let (mut proposed, mut needs_reconfirm) = (0, 0);
    for s in statuses {
        match s {
            Status::Proposed => proposed += 1,
            Status::NeedsReconfirm => needs_reconfirm += 1,
            _ => {}
        }
    }
    Coverage {
        total: live.len(),
        covered: live.len() - gaps.len(),
        gaps,
        proposed,
        needs_reconfirm,
    }
}

// ---------------------------------------------------------------------------- helpers

fn session_id(c: &Connection, slug: &str) -> Result<i64> {
    c.ask("SELECT id FROM sessions WHERE slug = ?1", [slug], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| StoreError::NotFound(format!("session `{slug}`")))
}

fn next_num(tx: &Connection, table: &str, sid: i64) -> Result<i64> {
    Ok(tx.query_row(
        &format!("SELECT coalesce(max(num), 0) + 1 FROM {table} WHERE session_id = ?1"),
        [sid],
        |r| r.get(0),
    )?)
}

fn touch(tx: &Connection, sid: i64) -> Result<()> {
    tx.execute(
        "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
        params![sid, now()],
    )?;
    Ok(())
}

fn table_of(item: ItemRef) -> (&'static str, i64) {
    match item {
        ItemRef::Requirement(n) => ("requirements", n),
        ItemRef::Sheet(n) => ("sheets", n),
        ItemRef::Decision(n) => ("decisions", n),
    }
}

/// Resolve requirement refs to ids, refusing unknown and withdrawn ones. A ref is `R-n`
/// (this session), a spec key or `area/R-n` (any session of this session's project). A
/// requirement in another session comes back with its current revision, which the link
/// pins.
fn resolve_links(
    tx: &Connection,
    sid: i64,
    links: &[NewLink],
) -> Result<Vec<(i64, NewLink, Option<i64>)>> {
    let mut out: Vec<(i64, NewLink, Option<i64>)> = Vec::new();
    for l in links {
        let (l, (id, owner, revision, withdrawn)) =
            match project::find_requirement(tx, sid, &l.requirement) {
                Ok(found) => (l.clone(), found),
                // A ":" in the reason may have been read as part of the key: try each split of
                // "key:reason" from the left until the head is a requirement.
                Err(first) if l.requirement.contains(':') || !l.rationale.is_empty() => {
                    let whole = if l.rationale.is_empty() {
                        l.requirement.clone()
                    } else {
                        format!("{}:{}", l.requirement, l.rationale)
                    };
                    let mut hit = None;
                    for (i, ch) in whole.char_indices() {
                        if ch != ':' {
                            continue;
                        }
                        let head = whole[..i].trim();
                        if let Ok(found) = project::find_requirement(tx, sid, head) {
                            let fixed = NewLink {
                                requirement: head.to_string(),
                                role: l.role,
                                rationale: whole[i + 1..].trim().to_string(),
                            };
                            hit = Some((fixed, found));
                            break;
                        }
                    }
                    hit.ok_or(first)?
                }
                Err(e) => return Err(e),
            };
        let l = &l;
        if withdrawn {
            return Err(StoreError::RequirementWithdrawn(l.requirement.clone()));
        }
        if out.iter().any(|(existing, _, _)| *existing == id) {
            return Err(StoreError::Invalid(format!(
                "{} is listed twice",
                l.requirement
            )));
        }
        out.push((id, l.clone(), (owner != sid).then_some(revision)));
    }
    Ok(out)
}

/// Pin an item's links to other areas' requirements to the revisions they are at now.
/// Links inside a session have no pin: they always follow their requirement.
fn repin_links(tx: &Connection, kind: &str, target: i64) -> Result<()> {
    tx.execute(
        "UPDATE links
         SET pinned_revision = (SELECT revision FROM requirements WHERE id = links.requirement_id)
         WHERE target_kind = ?1 AND target_id = ?2
           AND pinned_revision < (SELECT revision FROM requirements WHERE id = links.requirement_id)",
        params![kind, target],
    )?;
    Ok(())
}

fn insert_links(
    tx: &Connection,
    kind: &str,
    target: i64,
    reqs: &[(i64, NewLink, Option<i64>)],
    at: &str,
) -> Result<()> {
    for (rid, l, pinned) in reqs {
        tx.execute(
            "INSERT INTO links (requirement_id, target_kind, target_id, role, rationale, created_at, pinned_revision)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![rid, kind, target, l.role.as_str(), l.rationale.trim(), at, pinned],
        )?;
    }
    Ok(())
}

/// The id of a live (not withdrawn, not superseded) sheet or decision.
pub(crate) fn live_target_pub(
    tx: &Connection,
    sid: i64,
    reference: &str,
    table: &str,
) -> Result<i64> {
    live_target(tx, sid, reference, table)
}

fn live_target(tx: &Connection, sid: i64, reference: &str, table: &str) -> Result<i64> {
    let item = ItemRef::parse(reference)?;
    let num = match (item, table) {
        (ItemRef::Sheet(n), "sheets") | (ItemRef::Decision(n), "decisions") => n,
        _ => {
            return Err(StoreError::Invalid(format!(
                "{reference} is not one of the {table}"
            )))
        }
    };
    let (id, superseded, withdrawn): (i64, Option<i64>, Option<String>) = tx
        .query_row(
            &format!("SELECT id, superseded_by, withdrawn_reason FROM {table} WHERE session_id = ?1 AND num = ?2"),
            params![sid, num],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(reference.to_string()))?;
    if superseded.is_some() {
        return Err(StoreError::NotLive(reference.to_string(), "superseded"));
    }
    if withdrawn.is_some() {
        return Err(StoreError::NotLive(reference.to_string(), "withdrawn"));
    }
    Ok(id)
}

fn find<'a, T>(items: &'a [T], reference: &str, key: impl Fn(&T) -> &String) -> Result<&'a T> {
    let wanted = ItemRef::parse(reference)?.to_string();
    items
        .iter()
        .find(|i| *key(i) == wanted)
        .ok_or_else(|| StoreError::NotFound(reference.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_leaves_no_transaction_open() {
        let mut s = Store::open_in_memory().unwrap();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            s.whole(|s| -> Result<()> {
                s.create_project("sample", "Sample", "", "")?;
                panic!("on purpose")
            })
        }));
        assert!(r.is_err());
        assert!(s.conn.is_autocommit());
        // Undone, so it can be made again.
        s.create_project("sample", "Sample", "", "").unwrap();
    }
}
