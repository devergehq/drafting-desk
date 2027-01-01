//! What the developer confirmed stays in force until they agree to the change.
//!
//! An agent that edits, replaces or withdraws such an item only asks for it. The request waits in
//! `changes`, and the developer answers it on the page: yes and the change happens, no and the
//! item goes on as it was.
//!
//! For replacing and withdrawing, "confirmed" means that they confirmed any version of it: one
//! that was edited since is no less theirs. An edit waits while the item is confirmed as it
//! stands. One that needs confirming again has no text in force to keep, and the developer is
//! asked about it anyway.
//!
//! At most one change waits for an item, so that a yes never decides more than was shown. A
//! further edit joins the one that waits, and the two are asked as one new question.

use crate::util::Ask as _;
use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::desk::OpenAgain;
use crate::error::{Result, StoreError};
use crate::model::{AmendCause, ItemRef, Role, Status};
use crate::util::now;
use crate::{session_id, table_of, touch, Store};

/// A change that waits for the developer, on the item that stays in force until then.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Waiting {
    /// Its number, which the answer names.
    pub id: i64,
    /// The item that would replace this one. None: the agent asks to withdraw it.
    pub by: Option<String>,
    /// Why it should be withdrawn. Empty for a replacement, whose reasons are in the new item,
    /// and for an edit, which has its own.
    pub reason: String,
    pub asked_at: String,
    /// What the agent wants to change on it. None: it would be replaced or withdrawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit: Option<WaitingEdit>,
}

/// An edit that waits, as the developer is shown it. Only what would change is there.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct WaitingEdit {
    /// A requirement's new text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// How a requirement would be read. Empty: the line goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    /// A sheet's new text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// A sheet's new drawing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mermaid: Option<String>,
    pub links: Vec<WaitingLink>,
    pub refs: Vec<WaitingRef>,
    /// Why, for each new text of a requirement, and each new text or drawing of a sheet.
    pub why: Vec<WaitingWhy>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WaitingLink {
    /// `R-n`, or `area/R-n` of another area.
    pub requirement: String,
    pub role: Role,
    pub rationale: String,
    /// The requirement was withdrawn after the agent asked: a yes would be refused.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub withdrawn: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WaitingRef {
    /// `D-n` or `S-n`, or `area/D-n` of another area.
    pub to: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WaitingWhy {
    pub reason: String,
    pub cause: String,
    pub ruling: Option<String>,
}

/// An edit as `edits` keeps it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Edit {
    /// Each is an amendment of its own once the developer agrees, with its reason.
    pub texts: Vec<NewText>,
    pub intent: Option<String>,
    pub body: Option<String>,
    pub mermaid: Option<String>,
    /// Why, for each new text or drawing of a sheet. None in an edit from before version 19.
    pub reasons: Vec<String>,
    pub links: Vec<LinkTo>,
    pub refs: Vec<RefTo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct NewText {
    pub text: String,
    pub reason: String,
    pub cause: String,
    pub ruling: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LinkTo {
    pub requirement: i64,
    pub role: Role,
    pub rationale: String,
    pub pinned: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct RefTo {
    pub kind: String,
    pub id: i64,
    pub role: String,
}

/// On an item that waits to replace a confirmed one.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Replaces {
    pub id: i64,
    /// The item in force.
    #[serde(rename = "ref")]
    pub reference: String,
}

/// The developer's answer, with what they were shown.
#[derive(Debug, Clone)]
pub struct ChangeAnswer {
    pub id: i64,
    pub agreed: bool,
    /// Every item the question was about, each with its content hash: the one in force, and
    /// the new one if there is one.
    pub seen: Vec<(String, String)>,
    pub note: String,
}

/// Whether the item itself carries a question: the agent asks to edit or to withdraw it.
pub(crate) fn asks_here(waiting: &Option<Waiting>) -> bool {
    matches!(waiting, Some(w) if w.by.is_none())
}

/// Whether an item waits on the developer: to confirm it, or to say whether it goes or changes.
/// One that another would replace does not: that question is asked on the new one.
pub(crate) fn waits_on_developer(status: Status, waiting: &Option<Waiting>) -> bool {
    matches!(status, Status::Proposed | Status::NeedsReconfirm) || asks_here(waiting)
}

/// Whether the developer ever confirmed it, in any version.
pub(crate) fn was_confirmed(c: &Connection, kind: &str, id: i64) -> Result<bool> {
    Ok(
        c.prepare_cached("SELECT 1 FROM confirmations WHERE target_kind = ?1 AND target_id = ?2")?
            .exists(params![kind, id])?,
    )
}

fn kind_of(item: ItemRef) -> &'static str {
    match item {
        ItemRef::Requirement(_) => "requirement",
        ItemRef::Sheet(_) => "sheet",
        ItemRef::Decision(_) => "decision",
    }
}

fn reference(kind: &str, num: i64) -> String {
    match kind {
        "requirement" => ItemRef::Requirement(num),
        "sheet" => ItemRef::Sheet(num),
        _ => ItemRef::Decision(num),
    }
    .to_string()
}

fn table(kind: &str) -> &'static str {
    match kind {
        "requirement" => "requirements",
        "sheet" => "sheets",
        _ => "decisions",
    }
}

/// Refuse a second change to an item that has one waiting.
fn none_waits(c: &Connection, kind: &str, id: i64) -> Result<()> {
    let open: Option<Option<i64>> = c
        .ask(
            "SELECT by_id FROM changes WHERE target_kind = ?1 AND target_id = ?2 AND answer IS NULL",
            params![kind, id],
            |r| r.get(0),
        )
        .optional()?;
    let num = |id: i64| -> Result<String> {
        let sql = format!("SELECT num FROM {} WHERE id = ?1", table(kind));
        Ok(reference(kind, c.query_row(&sql, [id], |r| r.get(0))?))
    };
    match open {
        None => Ok(()),
        Some(None) if waiting_edit(c, kind, id)?.is_some() => Err(StoreError::Invalid(format!(
            "the developer has not yet answered your edit of {}; wait for their answer",
            num(id)?
        ))),
        Some(None) => Err(StoreError::Invalid(format!(
            "the developer has not yet answered whether to withdraw {}; wait for their answer",
            num(id)?
        ))),
        Some(Some(by)) => Err(StoreError::Invalid(format!(
            "{by} already waits to replace {old}. To change the proposal, supersede {by}; to drop it, withdraw {by}",
            by = num(by)?,
            old = num(id)?
        ))),
    }
}

/// The change that this item waits to make: its number, and the item in force.
fn made_by(c: &Connection, kind: &str, id: i64) -> Result<Option<(i64, i64)>> {
    Ok(c.ask(
        "SELECT id, target_id FROM changes WHERE target_kind = ?1 AND by_id = ?2 AND answer IS NULL",
        params![kind, id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?)
}

/// Before a new item takes the place of `old`: the items whose alias it may have.
pub(crate) fn may_replace(c: &Connection, kind: &str, old: i64) -> Result<Vec<i64>> {
    none_waits(c, kind, old)?;
    Ok(std::iter::once(old)
        .chain(made_by(c, kind, old)?.map(|(_, target)| target))
        .collect())
}

/// `new` takes the place of `old`: at once if the developer never confirmed `old`, and
/// otherwise when they agree. If `old` was itself waiting to replace a confirmed item, `new`
/// waits for that in its place.
pub(crate) fn replace(c: &Connection, kind: &str, old: i64, new: i64) -> Result<()> {
    if was_confirmed(c, kind, old)? {
        return ask(c, kind, old, Some(new), "");
    }
    c.execute(
        &format!(
            "UPDATE {} SET superseded_by = ?2 WHERE id = ?1",
            table(kind)
        ),
        params![old, new],
    )?;
    if let Some((change, target)) = made_by(c, kind, old)? {
        close(c, change, "dropped", "", "")?;
        ask(c, kind, target, Some(new), "")?;
    }
    Ok(())
}

fn ask(c: &Connection, kind: &str, target: i64, by: Option<i64>, reason: &str) -> Result<()> {
    none_waits(c, kind, target)?;
    c.execute(
        "INSERT INTO changes (target_kind, target_id, by_id, reason, asked_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![kind, target, by, reason, now()],
    )?;
    Ok(())
}

fn close(c: &Connection, change: i64, answer: &str, note: &str, by: &str) -> Result<()> {
    c.execute(
        "UPDATE changes SET answer = ?2, note = ?3, answered_by = ?4, answered_at = ?5 WHERE id = ?1",
        params![change, answer, note, by, now()],
    )?;
    Ok(())
}

/// The edit that waits on an item, with the number of its change.
pub(crate) fn waiting_edit(c: &Connection, kind: &str, id: i64) -> Result<Option<(i64, Edit)>> {
    let found: Option<(i64, String)> = c
        .ask(
            "SELECT c.id, e.says FROM changes c JOIN edits e ON e.change_id = c.id
             WHERE c.target_kind = ?1 AND c.target_id = ?2 AND c.answer IS NULL",
            params![kind, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    found.map(|(n, says)| Ok((n, read(&says)?))).transpose()
}

pub(crate) fn read(says: &str) -> Result<Edit> {
    serde_json::from_str(says).map_err(|e| {
        StoreError::Invalid(format!("a waiting edit in the store cannot be read: {e}"))
    })
}

/// Ask for an edit instead of making it. It joins the one that waits, if there is one: then the
/// developer is asked anew, about both. If nothing would change any more, nothing is asked.
pub(crate) fn hold(c: &Connection, kind: &str, id: i64, name: &str, add: Edit) -> Result<()> {
    let (was, mut edit) = match waiting_edit(c, kind, id)? {
        Some((n, e)) => (Some(n), e),
        None => (None, Edit::default()),
    };
    edit.join(c, kind, id, name, add)?;
    edit.drop_what_is_in_force(c, kind, id)?;
    if let Some(n) = was {
        close(c, n, "dropped", "", "")?;
    }
    if edit.is_empty() {
        return match was {
            Some(_) => Ok(()),
            None => Err(StoreError::Invalid(format!("{name} already says that"))),
        };
    }
    ask(c, kind, id, None, "")?;
    let says = serde_json::to_string(&edit)
        .map_err(|e| StoreError::Invalid(format!("the edit cannot be kept: {e}")))?;
    c.execute(
        "INSERT INTO edits (change_id, says) VALUES (?1, ?2)",
        params![c.last_insert_rowid(), says],
    )?;
    Ok(())
}

impl Edit {
    fn is_empty(&self) -> bool {
        self.texts.is_empty()
            && self.intent.is_none()
            && self.body.is_none()
            && self.mermaid.is_none()
            && self.links.is_empty()
            && self.refs.is_empty()
    }

    /// Add a further edit. The later text counts; links and refs add up, each once.
    fn join(&mut self, c: &Connection, kind: &str, id: i64, name: &str, add: Edit) -> Result<()> {
        if let (Some(was), Some(new)) = (self.texts.last(), add.texts.first()) {
            if was.text == new.text {
                return Err(StoreError::Invalid(format!(
                    "your edit of {name} already asks for that text"
                )));
            }
        }
        self.texts.extend(add.texts);
        self.intent = add.intent.or(self.intent.take());
        self.body = add.body.or(self.body.take());
        self.mermaid = add.mermaid.or(self.mermaid.take());
        self.reasons.extend(add.reasons);
        for l in add.links {
            let there = c
                .prepare_cached("SELECT 1 FROM links WHERE requirement_id = ?1 AND target_kind = ?2 AND target_id = ?3")?
                .exists(params![l.requirement, kind, id])?;
            if there || self.links.iter().any(|x| x.requirement == l.requirement) {
                return Err(StoreError::Invalid(format!(
                    "{name} already links to that requirement"
                )));
            }
            self.links.push(l);
        }
        for r in add.refs {
            if r.kind == kind && r.id == id {
                return Err(StoreError::Invalid("an item cannot refer to itself".into()));
            }
            let there = c
                .prepare_cached("SELECT 1 FROM refs WHERE from_kind = ?1 AND from_id = ?2 AND to_kind = ?3 AND to_id = ?4")?
                .exists(params![kind, id, r.kind, r.id])?;
            let same = |x: &RefTo| x.kind == r.kind && x.id == r.id;
            if there || self.refs.iter().any(same) {
                return Err(StoreError::Invalid(format!(
                    "{name} already refers to that item"
                )));
            }
            self.refs.push(r);
        }
        Ok(())
    }

    /// Leave out what the item says already.
    fn drop_what_is_in_force(&mut self, c: &Connection, kind: &str, id: i64) -> Result<()> {
        if kind == "requirement" {
            let (text, intent): (String, Option<String>) = c.ask(
                "SELECT text, intent FROM requirements WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if self.texts.last().is_some_and(|t| t.text == text) {
                self.texts.clear();
            }
            self.intent
                .take_if(|i| i.trim() == intent.as_deref().unwrap_or("").trim());
        }
        if kind == "sheet" {
            let (body, mermaid): (String, String) = c.ask(
                "SELECT body, mermaid FROM sheets WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            self.body.take_if(|b| *b == body);
            self.mermaid.take_if(|m| *m == mermaid);
            if self.body.is_none() && self.mermaid.is_none() {
                self.reasons.clear();
            }
        }
        Ok(())
    }

    /// As the developer is shown it.
    fn shown(self, c: &Connection, sid: i64) -> Result<WaitingEdit> {
        // Another area's item is named with its area.
        let name = |table: &str, kind: &str, id: i64| -> Result<String> {
            let (owner, area, num): (i64, String, i64) = c.query_row(
                &format!("SELECT s.id, coalesce(s.area, s.slug), x.num FROM {table} x JOIN sessions s ON s.id = x.session_id WHERE x.id = ?1"),
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            let item = reference(kind, num);
            Ok(match owner == sid {
                true => item,
                false => format!("{area}/{item}"),
            })
        };
        Ok(WaitingEdit {
            text: self.texts.last().map(|t| t.text.clone()),
            intent: self.intent,
            body: self.body,
            mermaid: self.mermaid,
            links: self
                .links
                .into_iter()
                .map(|l| {
                    Ok(WaitingLink {
                        requirement: name("requirements", "requirement", l.requirement)?,
                        withdrawn: c
                            .prepare_cached("SELECT 1 FROM requirements WHERE id = ?1 AND withdrawn_reason IS NOT NULL")?
                            .exists([l.requirement])?,
                        role: l.role,
                        rationale: l.rationale,
                    })
                })
                .collect::<Result<_>>()?,
            refs: self
                .refs
                .into_iter()
                .map(|r| {
                    Ok(WaitingRef {
                        to: name(table(&r.kind), &r.kind, r.id)?,
                        role: r.role,
                    })
                })
                .collect::<Result<_>>()?,
            why: self
                .texts
                .into_iter()
                .map(|t| WaitingWhy {
                    reason: t.reason,
                    cause: t.cause,
                    ruling: t.ruling,
                })
                .chain(self.reasons.into_iter().map(|reason| WaitingWhy {
                    reason,
                    cause: "developer".into(),
                    ruling: None,
                }))
                .collect(),
        })
    }
}

/// New items that wait to replace one in force, for `WHERE id IN (…)`.
pub(crate) fn proposed_ids(kind: &str) -> String {
    format!("SELECT by_id FROM changes WHERE target_kind = '{kind}' AND by_id IS NOT NULL AND answer IS NULL")
}

/// The open changes of a session, by the item in force and by the new one.
#[derive(Default)]
pub(crate) struct Open {
    pub on: HashMap<(String, i64), Waiting>,
    pub by: HashMap<(String, i64), Replaces>,
    /// New item by the id of the one in force.
    pub new: HashMap<(String, i64), i64>,
}

/// The changes that wait on the items of one session, of the kind kept in table `t`. CROSS JOIN:
/// it goes from the session's items to their changes, not through the changes of all sessions.
fn waiting_sql(t: &str) -> String {
    format!(
        "SELECT c.id, c.target_id, x.num, c.by_id, (SELECT num FROM {t} WHERE id = c.by_id), c.reason, c.asked_at
         FROM {t} x CROSS JOIN changes c ON c.target_id = x.id
         WHERE c.target_kind = ?1 AND x.session_id = ?2 AND c.answer IS NULL"
    )
}

pub(crate) fn open_in(c: &Connection, sid: i64) -> Result<Open> {
    let mut open = Open::default();
    for kind in ["requirement", "sheet", "decision"] {
        let t = table(kind);
        let mut stmt = c.prepare_cached(&waiting_sql(t))?;
        type Row = (i64, i64, i64, Option<i64>, Option<i64>, String, String);
        let rows: Vec<Row> = stmt
            .query_map(params![kind, sid], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })?
            .collect::<std::result::Result<_, _>>()?;
        for (id, target, num, by, by_num, reason, asked_at) in rows {
            let at = (kind.to_string(), target);
            let edit = match waiting_edit(c, kind, target)? {
                Some((_, e)) => Some(e.shown(c, sid)?),
                None => None,
            };
            if let Some(by) = by {
                let reference = reference(kind, num);
                open.by
                    .insert((kind.to_string(), by), Replaces { id, reference });
                open.new.insert(at.clone(), by);
            }
            let by = by_num.map(|n| reference(kind, n));
            open.on.insert(
                at,
                Waiting {
                    id,
                    by,
                    reason,
                    asked_at,
                    edit,
                },
            );
        }
    }
    Ok(open)
}

/// Keep what an item says before an edit overwrites it.
pub(crate) fn keep_earlier(
    c: &Connection,
    kind: &str,
    id: i64,
    revision: i64,
    said: serde_json::Value,
) -> Result<()> {
    c.execute(
        "INSERT INTO earlier (target_kind, target_id, revision, said, kept_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![kind, id, revision, said.to_string(), now()],
    )?;
    Ok(())
}

/// What became of an agent's edit.
pub enum Edited<T> {
    /// It counts, with what the edit returned.
    Made(T),
    /// The developer confirmed the item, and is asked.
    Waits,
    /// It took the item back to what the developer confirmed: they are not asked any more.
    Dropped,
}

impl Store {
    /// Run an edit of one item, and say what became of it.
    pub fn edit<T>(
        &mut self,
        slug: &str,
        reference: &str,
        write: impl FnOnce(&mut Store) -> Result<T>,
    ) -> Result<Edited<T>> {
        self.whole(|s| {
            // An item that is not there is for the edit itself to refuse.
            let waited = s.edit_waits(slug, reference).unwrap_or(false);
            let done = write(s)?;
            Ok(match (s.edit_waits(slug, reference)?, waited) {
                (true, _) => Edited::Waits,
                (false, true) => Edited::Dropped,
                (false, false) => Edited::Made(done),
            })
        })
    }

    /// Whether an edit of this item waits for the developer instead of being made: it is
    /// confirmed as it stands, or a change to it waits already. Asked inside the write that
    /// acts on it. An item that cannot be found is for that write to refuse.
    pub(crate) fn holds(&self, slug: &str, item: ItemRef) -> Result<bool> {
        let (table, num) = table_of(item);
        let kind = kind_of(item);
        let id: Option<i64> = self
            .conn
            .query_row(
                &format!("SELECT id FROM {table} WHERE session_id = ?1 AND num = ?2"),
                params![self.session_id(slug)?, num],
                |r| r.get(0),
            )
            .optional()?;
        let Some(id) = id else { return Ok(false) };
        let open = self
            .conn
            .prepare_cached("SELECT 1 FROM changes WHERE target_kind = ?1 AND target_id = ?2 AND answer IS NULL")?
            .exists(params![kind, id])?;
        Ok(open
            || (was_confirmed(&self.conn, kind, id)?
                && self.package(slug)?.is_confirmed(&item.to_string())))
    }

    /// Whether an edit of this item waits for the developer.
    pub fn edit_waits(&self, slug: &str, reference: &str) -> Result<bool> {
        let item = match ItemRef::parse(reference) {
            Ok(i) => i,
            Err(_) => ItemRef::Requirement(crate::project::requirement_num(
                &self.conn,
                self.session_id(slug)?,
                reference,
            )?),
        };
        let name = item.to_string();
        let pkg = self.package(slug)?;
        let edits = |(r, _, w): &(&str, &str, &Waiting)| *r == name && w.edit.is_some();
        Ok(pkg.waiting_changes().iter().any(edits))
    }

    /// Make an edit that the developer agreed to, as the agent's commands would have.
    fn make(&mut self, slug: &str, reference: &str, kind: &str, id: i64, edit: Edit) -> Result<()> {
        for t in edit.texts {
            let cause = match (t.cause.as_str(), t.ruling) {
                (_, Some(r)) => AmendCause::Ruling(r),
                ("spec", None) => AmendCause::Spec,
                _ => AmendCause::Developer,
            };
            self.amend_now(slug, reference, &t.text, &t.reason, cause, false)?;
        }
        if let Some(intent) = &edit.intent {
            self.set_intent_now(slug, reference, intent, false)?;
        }
        if edit.body.is_some() || edit.mermaid.is_some() {
            let why = edit.reasons.join("\n");
            self.revise_now(slug, reference, edit.body, edit.mermaid, &why, false)?;
        }
        for l in edit.links {
            let c = &self.conn;
            let (gone, num): (bool, i64) = c.ask(
                "SELECT withdrawn_reason IS NOT NULL, num FROM requirements WHERE id = ?1",
                [l.requirement],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let requirement = ItemRef::Requirement(num).to_string();
            if gone {
                return Err(StoreError::RequirementWithdrawn(requirement));
            }
            let link = crate::model::NewLink {
                requirement,
                role: l.role,
                rationale: l.rationale,
            };
            crate::insert_links(c, kind, id, &[(l.requirement, link, l.pinned)], &now())?;
        }
        let refs: Vec<_> = edit
            .refs
            .into_iter()
            .map(|r| (r.kind, r.id, r.role))
            .collect();
        crate::project::insert_refs(&self.conn, kind, id, &refs, &now())
    }

    /// Take an item out of the package, keeping it in the record with the reason. One that the
    /// developer confirmed stays until they agree: then this returns `false`.
    pub fn withdraw(&mut self, slug: &str, reference: &str, reason: &str) -> Result<bool> {
        let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
        let reason = reason.as_str();
        if reason.is_empty() {
            return Err(StoreError::Invalid("withdrawing needs a reason".into()));
        }
        let item = ItemRef::parse(reference)?;
        let tx = crate::begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let (table, num) = table_of(item);
        let kind = kind_of(item);
        let id: i64 = tx
            .query_row(
                &format!("SELECT id FROM {table} WHERE session_id = ?1 AND num = ?2 AND withdrawn_reason IS NULL"),
                params![sid, num],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("live item {reference}")))?;
        let superseded = kind != "requirement"
            && tx
                .prepare_cached(&format!(
                    "SELECT 1 FROM {table} WHERE id = ?1 AND superseded_by IS NOT NULL"
                ))?
                .exists([id])?;
        // One that was replaced is no longer in force: there is nothing to ask.
        let asks = !superseded && was_confirmed(&tx, kind, id)?;
        if asks {
            ask(&tx, kind, id, None, reason)?;
        } else {
            take_out(&tx, kind, id, reason)?;
            if let Some((change, _)) = made_by(&tx, kind, id)? {
                close(&tx, change, "dropped", "", "")?;
            }
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(!asks)
    }

    /// Record what the developer decided about a change that waits. Only the server's
    /// authenticated developer path calls this.
    ///
    /// Both items must be as they were shown, for a no as well: otherwise nothing happens and
    /// the answer is [`StoreError::Changed`]. A yes to a replacement confirms the new item and
    /// takes the old one out of force in one step, and a yes to an edit makes it and confirms
    /// the item as it then stands. A no withdraws the new item, or drops the edit. The agent
    /// hears of a no in its inbox.
    pub fn answer_change(&mut self, slug: &str, a: &ChangeAnswer, by: &str) -> Result<()> {
        self.whole(|s| {
            s.ensure_open(slug)?;
            let sid = s.session_id(slug)?;
            let open = open_in(&s.conn, sid)?;
            let Some(((kind, target), w)) = open.on.into_iter().find(|(_, w)| w.id == a.id) else {
                return Err(StoreError::Changed("What you answered".into()));
            };
            let num: i64 = s.conn.query_row(
                &format!("SELECT num FROM {} WHERE id = ?1", table(&kind)),
                [target],
                |r| r.get(0),
            )?;
            let old = reference(&kind, num);
            let pkg = s.package(slug)?;
            let mut about = vec![old.clone()];
            about.extend(w.by.clone());
            for item in &about {
                let seen = a.seen.iter().find(|(r, _)| r == item);
                if !seen.is_some_and(|(_, h)| pkg.is_as_shown(item, h)) {
                    return Err(StoreError::Changed(item.clone()));
                }
            }
            let note = a.note.split_whitespace().collect::<Vec<_>>().join(" ");
            let note = note.as_str();
            let new = open.new.get(&(kind.clone(), target)).copied();
            let edit = waiting_edit(&s.conn, &kind, target)?;
            let edits = edit.is_some();
            if let (Some((_, edit)), true) = (edit, a.agreed) {
                s.make(slug, &old, &kind, target, edit)?;
                s.confirm_items_in_tx(slug, &[(old.clone(), None)], by, true)?;
            }
            let c = &s.conn;
            let says = match (&w.by, new, a.agreed) {
                (Some(by_ref), Some(new), true) => {
                    s.confirm_items_in_tx(slug, &[(by_ref.clone(), None)], by, true)?;
                    c.execute(
                        &format!(
                            "UPDATE {} SET superseded_by = ?2 WHERE id = ?1",
                            table(&kind)
                        ),
                        params![target, new],
                    )?;
                    None
                }
                (Some(by_ref), Some(new), false) => {
                    take_out(
                        c,
                        &kind,
                        new,
                        &with(&format!("The developer keeps {old}."), note),
                    )?;
                    Some(opened(
                        &format!("Keep {old}. {by_ref} is withdrawn."),
                        &opens(c, sid, &kind, new)?,
                    ))
                }
                (_, _, true) if edits => None,
                (_, _, false) if edits => {
                    Some(format!("Keep {old} as it is. Your edit is not used."))
                }
                (_, _, true) => {
                    take_out(c, &kind, target, &w.reason)?;
                    // The agent asked for it. What it may not expect is a question that opens.
                    let open = opens(c, sid, &kind, target)?;
                    (!open.is_empty()).then(|| opened(&format!("{old} is withdrawn."), &open))
                }
                (_, _, false) => Some(format!("Keep {old}. It is not withdrawn.")),
            };
            close(c, w.id, if a.agreed { "yes" } else { "no" }, note, by)?;
            if let Some(says) = says {
                c.execute(
                    "INSERT INTO messages (session_id, author, kind, section, ref, body, created_at)
                     VALUES (?1, 'developer', 'say', ?2, ?3, ?4, ?5)",
                    params![sid, crate::desk::BOARD, old, with(&says, note), now()],
                )?;
            }
            touch(c, sid)
        })
    }

    /// Record a yes to several edits of confirmed requirements, all or none. Each is its number
    /// and what the developer was shown of it, and is made and confirmed as by
    /// [`Store::answer_change`]. Only the server's authenticated developer path calls this.
    ///
    /// Any other question is refused here: the list shows a requirement's words, and not a
    /// drawing, or what would replace an item. Returns the refs, in the order given.
    pub fn agree_to_edits(
        &mut self,
        slug: &str,
        edits: &[(i64, Vec<(String, String)>)],
        by: &str,
    ) -> Result<Vec<String>> {
        if edits.is_empty() {
            return Err(StoreError::Invalid("no edit was chosen".into()));
        }
        self.whole(|s| {
            let mut done = vec![];
            for (id, seen) in edits {
                let [(item, _)] = seen.as_slice() else {
                    return Err(StoreError::Invalid(
                        "each edit is about one requirement, as it was shown".into(),
                    ));
                };
                let is: Option<bool> = s
                    .conn
                    .ask(
                        "SELECT c.target_kind = 'requirement' AND e.change_id IS NOT NULL
                         FROM changes c LEFT JOIN edits e ON e.change_id = c.id WHERE c.id = ?1",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if is == Some(false) {
                    return Err(StoreError::Invalid(format!(
                        "the change to {item} is a question of its own; answer it by itself"
                    )));
                }
                let answer = ChangeAnswer {
                    id: *id,
                    agreed: true,
                    seen: seen.clone(),
                    note: String::new(),
                };
                s.answer_change(slug, &answer, by).map_err(|e| match e {
                    // The question is gone: answered elsewhere, or the agent changed its edit.
                    StoreError::Changed(_) => StoreError::Changed(item.clone()),
                    e => e,
                })?;
                done.push(item.clone());
            }
            Ok(done)
        })
    }
}

/// The questions that are open again now that this item is withdrawn.
fn opens(c: &Connection, sid: i64, kind: &str, id: i64) -> Result<Vec<OpenAgain>> {
    match kind {
        "decision" => crate::desk::opened_by(c, sid, id),
        _ => Ok(vec![]),
    }
}

fn opened(says: &str, questions: &[OpenAgain]) -> String {
    questions
        .iter()
        .fold(says.to_string(), |s, q| format!("{s} {q}"))
}

fn with(says: &str, note: &str) -> String {
    match note {
        "" => says.to_string(),
        note => format!("{says} {note}"),
    }
}

fn take_out(c: &Connection, kind: &str, id: i64, reason: &str) -> Result<()> {
    c.execute(
        &format!(
            "UPDATE {} SET withdrawn_reason = ?2 WHERE id = ?1",
            table(kind)
        ),
        params![id, reason],
    )?;
    Ok(())
}

impl crate::model::Package {
    fn is_confirmed(&self, reference: &str) -> bool {
        let r = self.requirements.iter().map(|x| (&x.reference, x.status));
        let s = self.sheets.iter().map(|x| (&x.reference, x.status));
        let d = self.decisions.iter().map(|x| (&x.reference, x.status));
        r.chain(s)
            .chain(d)
            .any(|(r, s)| r == reference && s == Status::Confirmed)
    }

    /// Whether `seen` is the hash of this live item as the page shows it now.
    fn is_as_shown(&self, reference: &str, seen: &str) -> bool {
        let is = |r: &str, s: Status| r == reference && s.is_live();
        let r = self.requirements.iter();
        let s = self.sheets.iter();
        let d = self.decisions.iter();
        r.filter(|r| is(&r.reference, r.status))
            .any(|r| r.content_hash == seen)
            || s.filter(|s| is(&s.reference, s.status))
                .any(|s| s.content_hash == seen)
            || d.filter(|d| is(&d.reference, d.status))
                .any(|d| d.is_as_shown(seen))
    }

    /// How many items wait on the developer, each once.
    pub fn to_confirm(&self) -> usize {
        let waits = |s: Status, w: &Option<Waiting>| usize::from(waits_on_developer(s, w));
        let r = self
            .requirements
            .iter()
            .map(|r| waits(r.status, &r.waiting));
        let s = self.sheets.iter().map(|s| waits(s.status, &s.waiting));
        let d = self.decisions.iter().map(|d| waits(d.status, &d.waiting));
        r.chain(s).chain(d).sum()
    }

    /// Every change that waits, for a list: the item in force, what it is called, and the change.
    pub fn waiting_changes(&self) -> Vec<(&str, &str, &Waiting)> {
        let r = self.requirements.iter();
        let s = self.sheets.iter();
        let d = self.decisions.iter();
        r.filter_map(|r| Some((&*r.reference, &*r.text, r.waiting.as_ref()?)))
            .chain(s.filter_map(|s| Some((&*s.reference, &*s.title, s.waiting.as_ref()?))))
            .chain(d.filter_map(|d| Some((&*d.reference, &*d.title, d.waiting.as_ref()?))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The front page asks this for every session, so it may not read what waits in the others.
    #[test]
    fn what_waits_is_looked_up_by_item() {
        let s = Store::open_in_memory().unwrap();
        for kind in ["requirement", "sheet", "decision"] {
            let sql = format!("EXPLAIN QUERY PLAN {}", waiting_sql(table(kind)));
            let mut stmt = s.conn.prepare(&sql).unwrap();
            let rows = stmt.query_map(params![kind, 1], |r| r.get::<_, String>(3));
            let plan: Vec<String> = rows.unwrap().map(|r| r.unwrap()).collect();
            let by_item = |l: &String| l.contains("SEARCH c") && l.contains("target_id=?");
            assert!(plan.iter().any(by_item), "{kind}: {plan:?}");
        }
    }
}
