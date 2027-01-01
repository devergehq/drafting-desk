//! Several items added or changed for an agent in one go: all of them, or none.
//!
//! Each item goes through the same function as the command for it. What this adds is one
//! transaction around them all, and a look at what is there first ([`crate::repeat`]), so that
//! the same call sent twice does nothing the second time.

use std::collections::HashMap;

use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::changes::waiting_edit;
use crate::desk::*;
use crate::error::{Result, StoreError};
use crate::model::*;
use crate::project::Question;
use crate::repeat::refused_edits;
use crate::{resolve_links, session_id, Store};

/// One item to add.
#[derive(Debug, Clone)]
pub enum NewItem {
    Requirement(NewRequirement),
    Point(NewPoint),
    /// With the question it settles.
    Decision {
        new: NewDecision,
        resolves: Option<String>,
    },
    Sheet {
        new: NewSheet,
        section: Option<String>,
    },
    Note(NewEntry),
    /// A place in the code.
    Ref {
        section: String,
        at: String,
        note: String,
        point: Option<String>,
    },
    Figure(NewFigure),
    /// An open question of the session's project.
    Question(Question),
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Added {
    #[serde(rename = "ref")]
    pub reference: String,
    /// It was there already and was not added again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub was_there: bool,
    /// Where it stands now, in words.
    pub state: String,
}

/// Changes to one item. `None` leaves a field as it is.
#[derive(Debug, Clone, Default)]
pub struct ItemChange {
    /// `R-3`, `S-1`, `D-2`, `Q-1`, `E-2`, `F-1`, or a section's key.
    pub item: String,
    pub reason: Option<String>,
    pub withdraw: bool,
    pub text: Option<String>,
    pub detail: Option<String>,
    pub mermaid: Option<String>,
    pub tag: Option<String>,
    pub heading: Option<String>,
    pub summary: Option<String>,
    pub hide: Option<bool>,
    pub links: Vec<NewLink>,
}

/// What an agent changes in one go.
#[derive(Debug, Clone, Default)]
pub struct Changes {
    /// Each with the name of its place in the call, for a refusal.
    pub items: Vec<(String, ItemChange)>,
    pub pull_request: Option<String>,
    pub suggest_close: Option<(Outcome, String)>,
}

/// What became of a change.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Became {
    Changed,
    Withdrawn,
    /// The developer confirmed or answered the item, and is asked first.
    WaitsForTheUser,
    /// Nothing was different.
    NoChange,
    /// The same was asked before, and the developer has not answered yet.
    WaitsAlready,
    /// The developer said no to exactly this. They are not asked again.
    RefusedBefore,
    /// Exactly this was done before, and the item was changed again since.
    DoneBefore,
    /// It took the item back to what the developer confirmed: the edit that waited is dropped.
    Dropped,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Changed {
    pub item: String,
    pub became: Became,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Questions that are open again because this decision was withdrawn.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open_again: Vec<OpenAgain>,
}

impl Changed {
    fn new(item: &str, became: Became) -> Changed {
        Changed {
            item: item.into(),
            became,
            notes: vec![],
            open_again: vec![],
        }
    }
}

fn at<T>(place: &str, done: Result<T>) -> Result<T> {
    done.map_err(|e| StoreError::At(place.into(), Box::new(e)))
}

fn plain(reason: &str) -> String {
    reason.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Store {
    /// Add these items, all or none. Each comes with the name of its place in the call. One that
    /// is there already is not added again.
    pub fn add_all(&mut self, slug: &str, items: Vec<(String, NewItem)>) -> Result<Vec<Added>> {
        self.whole(|s| {
            s.ensure_open(slug)?;
            let mut added = Vec::new();
            for (place, item) in items {
                added.push(at(&place, s.add_one(slug, item))?);
            }
            let states = s.states(slug)?;
            Ok(added
                .into_iter()
                .map(|(reference, was_there)| Added {
                    state: states.get(&reference).cloned().unwrap_or_default(),
                    reference,
                    was_there,
                })
                .collect())
        })
    }

    fn add_one(&mut self, slug: &str, item: NewItem) -> Result<(String, bool)> {
        if let Some(there) = self.there_already(slug, &item)? {
            return Ok((there, true));
        }
        let reference = match item {
            NewItem::Requirement(new) => self.add_requirement(slug, new)?,
            NewItem::Point(new) => self.add_point(slug, new)?,
            NewItem::Decision { new, resolves } => self.decide(slug, new, resolves.as_deref())?,
            NewItem::Sheet { new, section } => {
                let reference = self.add_sheet(slug, new)?;
                if let Some(section) = section {
                    self.set_sheet_section(slug, &reference, &section)?;
                }
                reference
            }
            NewItem::Note(new) => self.add_entry(slug, new)?,
            NewItem::Ref {
                section,
                at,
                note,
                point,
            } => self.add_code_ref(slug, &section, &at, &note, point)?,
            NewItem::Figure(new) => self.add_figure(slug, new)?,
            NewItem::Question(new) => {
                let project = self.project_of(slug)?;
                self.add_question(&project, new)?.reference
            }
        };
        Ok((reference, false))
    }

    /// Where every item of a session stands, in words.
    pub fn states(&self, slug: &str) -> Result<HashMap<String, String>> {
        let pkg = self.package(slug)?;
        let desk = self.desk_of(&pkg)?;
        let mut all = HashMap::new();
        let status = |s: Status, by: &Option<String>, why: &Option<String>| match s {
            Status::Proposed => "proposed".to_string(),
            Status::Confirmed => "confirmed by the user".into(),
            Status::NeedsReconfirm => "waits for the user to confirm it again".into(),
            Status::Superseded => format!("superseded by {}", by.as_deref().unwrap_or("another")),
            Status::Withdrawn => format!("withdrawn: {}", why.as_deref().unwrap_or("")),
        };
        let replacing = |r: &crate::Replaces| {
            format!(
                "proposed. The user confirmed {0}, which stays in force until they confirm this one",
                r.reference
            )
        };
        for r in &pkg.requirements {
            all.insert(
                r.reference.clone(),
                status(r.status, &None, &r.withdrawn_reason),
            );
        }
        for s in &pkg.sheets {
            let state = match &s.replaces {
                Some(r) => replacing(r),
                None => status(s.status, &s.superseded_by, &s.withdrawn_reason),
            };
            all.insert(s.reference.clone(), state);
        }
        for d in &pkg.decisions {
            let state = match &d.replaces {
                Some(r) => replacing(r),
                None => status(d.status, &d.superseded_by, &d.withdrawn_reason),
            };
            all.insert(d.reference.clone(), state);
        }
        for p in &desk.points {
            let state = match (p.state, &p.answer) {
                (PointState::Open, _) => "open, waits for the user".to_string(),
                (PointState::Answered, Some(a)) => format!("the user chose {}", a.option),
                (PointState::Answered, None) => "answered".into(),
                (PointState::Resolved, _) => format!(
                    "settled by {}",
                    p.resolved_by.as_deref().unwrap_or("a decision")
                ),
                (PointState::Withdrawn, _) => {
                    format!("withdrawn: {}", p.withdrawn_reason.as_deref().unwrap_or(""))
                }
            };
            all.insert(p.reference.clone(), state);
        }
        for e in &desk.entries {
            all.insert(e.reference.clone(), "on the page".into());
        }
        for f in &desk.figures {
            all.insert(f.reference.clone(), "on the page".into());
        }
        if let Some(project) = &pkg.session.project {
            for q in self.questions(project)? {
                all.insert(q.reference, q.state);
            }
        }
        Ok(all)
    }

    /// Make these changes, all or none. The answer says for each what became of it. A repeat
    /// changes nothing, and never brings back what the developer has refused or withdrawn.
    pub fn change_all(&mut self, slug: &str, changes: Changes) -> Result<Vec<Changed>> {
        self.whole(|s| {
            s.ensure_open(slug)?;
            let mut done = Vec::new();
            for (place, change) in changes.items {
                done.push(at(&place, s.change_one(slug, change))?);
            }
            if let Some(url) = changes.pull_request {
                done.push(at("pull_request", s.set_pr_once(slug, &url))?);
            }
            if let Some((outcome, reason)) = changes.suggest_close {
                done.push(at(
                    "suggest_close",
                    s.suggest_close_once(slug, outcome, &reason),
                )?);
            }
            Ok(done)
        })
    }

    fn set_pr_once(&mut self, slug: &str, url: &str) -> Result<Changed> {
        if url.trim().is_empty() {
            return Err(StoreError::Invalid(
                "it must be the https URL of the pull request".into(),
            ));
        }
        let same = self.session(slug)?.pr_url.as_deref() == Some(url.trim());
        if !same {
            self.set_pr(slug, url)?;
        }
        let became = if same {
            Became::NoChange
        } else {
            Became::Changed
        };
        Ok(Changed::new("pull_request", became))
    }

    /// The same suggestion is made once: the developer has seen it and left the session open.
    fn suggest_close_once(
        &mut self,
        slug: &str,
        outcome: Outcome,
        reason: &str,
    ) -> Result<Changed> {
        let before = self.desk(slug)?.messages.into_iter().rev().find(|m| {
            m.intent == SUGGEST_CLOSE
                && m.option.as_deref() == Some(outcome.as_str())
                && m.body == reason.trim()
        });
        if let Some(m) = before {
            let mut done = Changed::new("suggest_close", Became::NoChange);
            done.notes.push(format!(
                "You suggested this on {} already. The user closes the session, or not.",
                m.created_at
            ));
            return Ok(done);
        }
        self.suggest_close(slug, outcome, reason)?;
        Ok(Changed::new("suggest_close", Became::WaitsForTheUser))
    }

    fn change_one(&mut self, slug: &str, c: ItemChange) -> Result<Changed> {
        let name = c.item.trim().to_string();
        let section = is_section(&name);
        let kind = match name.split_once('-') {
            _ if section => ' ',
            Some((k, n)) if k.len() == 1 && n.parse::<i64>().is_ok_and(|n| n > 0) => {
                k.to_ascii_uppercase().chars().next().unwrap_or('?')
            }
            _ => '?',
        };
        let (what, takes): (&str, &[&str]) = match kind {
            ' ' => (
                "a section",
                &["heading", "text", "summary", "hide"] as &[&str],
            ),
            'R' => ("a requirement", &["text"]),
            'S' => ("a sheet", &["text", "mermaid", "req"]),
            'D' => ("a decision", &["req"]),
            'E' => ("a note", &["text", "detail", "tag"]),
            'F' => ("a figure", &["detail", "tag"]),
            'Q' => ("a question", &[]),
            _ => {
                return Err(StoreError::Invalid(format!(
                "`{name}` is not an item such as R-3, S-1, D-2, Q-1, E-2 or F-1, nor a section's key"
            )))
            }
        };
        let given: Vec<&str> = [
            ("text", c.text.is_some()),
            ("detail", c.detail.is_some()),
            ("mermaid", c.mermaid.is_some()),
            ("tag", c.tag.is_some()),
            ("heading", c.heading.is_some()),
            ("summary", c.summary.is_some()),
            ("hide", c.hide.is_some()),
            ("req", !c.links.is_empty()),
        ]
        .into_iter()
        .filter_map(|(n, is)| is.then_some(n))
        .collect();
        let list = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(|n| format!("`{n}`")).collect();
            names.join(", ")
        };
        // `r-03` is R-3.
        let name = match name.split_once('-') {
            Some((k, n)) if !section => {
                format!("{}-{}", k.to_uppercase(), n.parse::<i64>().unwrap_or(0))
            }
            _ => name,
        };
        if c.withdraw {
            if section {
                return Err(StoreError::Invalid(format!(
                    "a section is not withdrawn; hide {name} with `hide`"
                )));
            }
            if !given.is_empty() {
                return Err(StoreError::Invalid(format!(
                    "withdraw {name} or change its {}, not both",
                    list(&given)
                )));
            }
            let reason = plain(c.reason.as_deref().unwrap_or(""));
            if reason.is_empty() {
                return Err(StoreError::Invalid("withdrawing needs a `reason`".into()));
            }
            return self.withdraw_once(slug, &name, &reason);
        }
        let other: Vec<&str> = given
            .iter()
            .filter(|g| !takes.contains(g))
            .copied()
            .collect();
        if !other.is_empty() || (given.is_empty() && c.reason.is_none()) || takes.is_empty() {
            let withdraw = if section {
                ""
            } else {
                ". Or `withdraw` it, with a `reason`"
            };
            let does = match takes {
                [] => "can't be changed".to_string(),
                takes => format!("takes {}", list(takes)),
            };
            let wrong = match other.as_slice() {
                [] => "nothing to change was given. ".to_string(),
                other => format!("{} does not fit {what}. ", list(other)),
            };
            return Err(StoreError::Invalid(format!(
                "{wrong}{name} is {what} and {does}{withdraw}"
            )));
        }
        let redraws = kind == 'S' && (c.text.is_some() || c.mermaid.is_some());
        if c.reason.is_some() && kind != 'R' && !redraws {
            return Err(StoreError::Invalid(format!(
                "{name} is {what}, and a change to it keeps no `reason`. Say it with drafting_say instead"
            )));
        }
        match kind {
            'R' => self.amend_once(slug, &name, c),
            'S' | 'D' => self.revise_once(slug, &name, c),
            'E' => {
                let same = self
                    .desk(slug)?
                    .entries
                    .into_iter()
                    .find(|e| e.reference == name && e.withdrawn_reason.is_none())
                    .is_some_and(|e| {
                        says(&c.text, &e.text) && says(&c.detail, &e.detail) && says(&c.tag, &e.tag)
                    });
                self.unless(same, &name, |s| {
                    let up = EntryUpdate {
                        text: c.text,
                        detail: c.detail,
                        tag: c.tag,
                    };
                    s.set_entry(slug, &name, up)
                })
            }
            'F' => {
                let same = self
                    .desk(slug)?
                    .figures
                    .into_iter()
                    .find(|f| f.reference == name && f.withdrawn_reason.is_none())
                    .is_some_and(|f| says(&c.detail, &f.caption) && says(&c.tag, &f.tag));
                self.unless(same, &name, |s| s.set_figure(slug, &name, c.detail, c.tag))
            }
            _ => {
                let same = self
                    .desk(slug)?
                    .sections
                    .into_iter()
                    .find(|x| x.key == name)
                    .is_some_and(|x| {
                        says(&c.heading, &x.heading)
                            && says(&c.text, &x.intro)
                            && says(&c.summary, &x.summary)
                            && c.hide.is_none_or(|h| h == x.hidden)
                    });
                self.unless(same, &name, |s| {
                    let up = SectionUpdate {
                        hidden: c.hide,
                        heading: c.heading,
                        intro: c.text,
                        summary: c.summary,
                        template: None,
                    };
                    s.set_section(slug, &name, up).map(|_| ())
                })
            }
        }
    }

    fn unless(
        &mut self,
        same: bool,
        name: &str,
        change: impl FnOnce(&mut Store) -> Result<()>,
    ) -> Result<Changed> {
        if same {
            return Ok(Changed::new(name, Became::NoChange));
        }
        change(self)?;
        Ok(Changed::new(name, Became::Changed))
    }

    /// The row of a requirement, sheet or decision, and why it is withdrawn.
    fn row_of(&self, sid: i64, name: &str) -> Result<(&'static str, i64, Option<String>)> {
        let item = ItemRef::parse(name)?;
        let (table, num) = crate::table_of(item);
        let found: Option<(i64, Option<String>)> = self
            .conn
            .query_row(
                &format!(
                    "SELECT id, withdrawn_reason FROM {table} WHERE session_id = ?1 AND num = ?2"
                ),
                params![sid, num],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (id, withdrawn) =
            found.ok_or_else(|| StoreError::NotFound(format!("{name} in this session")))?;
        Ok((item.kind(), id, withdrawn))
    }

    fn amend_once(&mut self, slug: &str, name: &str, c: ItemChange) -> Result<Changed> {
        let text = c.text.as_deref().unwrap_or("").trim().to_string();
        let reason = c.reason.as_deref().unwrap_or("").trim().to_string();
        if text.is_empty() || reason.is_empty() {
            return Err(StoreError::Invalid(
                "to amend a requirement give its new `text` and a `reason`".into(),
            ));
        }
        let sid = session_id(&self.conn, slug)?;
        let (kind, id, withdrawn) = self.row_of(sid, name)?;
        if withdrawn.is_some() {
            return Err(StoreError::NotLive(name.into(), "withdrawn"));
        }
        let now: String =
            self.conn
                .query_row("SELECT text FROM requirements WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
        let waiting = waiting_edit(&self.conn, kind, id)?.map(|(_, e)| e.texts);
        let asked = waiting.unwrap_or_default();
        match asked.last() {
            Some(t) if t.text == text => return Ok(Changed::new(name, Became::WaitsAlready)),
            None if now == text => return Ok(Changed::new(name, Became::NoChange)),
            _ => {}
        }
        // The reason tells a repeat from a new wish for the same words.
        let this = |t: &crate::changes::NewText| t.text == text && t.reason == reason;
        if refused_edits(&self.conn, kind, id)?
            .iter()
            .any(|e| e.texts.iter().any(this))
        {
            return Ok(refused(name));
        }
        let made = self
            .conn
            .prepare_cached(
                "SELECT 1 FROM amendments WHERE requirement_id = ?1 AND new_text = ?2 AND reason = ?3",
            )?
            .exists(params![id, text, reason])?;
        if made || asked.iter().any(this) {
            let mut done = Changed::new(name, Became::DoneBefore);
            done.notes.push(
                "This text with this reason was recorded before, and it was changed again since. Nothing was done. If you want it back, give another reason.".into(),
            );
            return Ok(done);
        }
        let edited = self.edit(slug, name, |s| {
            s.amend_requirement(slug, name, &text, &reason)
        })?;
        Ok(Changed::new(name, edited.became()))
    }

    /// New words or a new drawing for a sheet, and further requirements for a sheet or decision.
    fn revise_once(&mut self, slug: &str, name: &str, c: ItemChange) -> Result<Changed> {
        let sid = session_id(&self.conn, slug)?;
        let (kind, id, _) = self.row_of(sid, name)?;
        // Withdrawn or superseded: refused, with the words of the commands.
        crate::live_target_pub(&self.conn, sid, name, &format!("{kind}s"))?;
        let waiting = waiting_edit(&self.conn, kind, id)?.map(|(_, e)| e);
        let no = refused_edits(&self.conn, kind, id)?;
        let (mut body, mut mermaid) = (c.text, c.mermaid);
        let reason = c.reason.unwrap_or_default();
        let mut notes = Vec::new();
        let (mut waits, mut was_refused) = (false, false);
        if kind == "sheet" {
            let (is, drawn): (String, String) = self.conn.query_row(
                "SELECT body, mermaid FROM sheets WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let mut open = |given: &mut Option<String>, asked: Option<&String>, is: &str| {
                let there = given
                    .as_deref()
                    .is_some_and(|g| g == asked.map_or(is, |a| a.as_str()));
                if there {
                    waits |= asked.is_some();
                    *given = None;
                }
            };
            open(
                &mut body,
                waiting.as_ref().and_then(|w| w.body.as_ref()),
                &is,
            );
            open(
                &mut mermaid,
                waiting.as_ref().and_then(|w| w.mermaid.as_ref()),
                &drawn,
            );
            let refused =
                |given: &Option<String>, of: fn(&crate::changes::Edit) -> &Option<String>| {
                    given.is_none() || no.iter().any(|e| of(e) == given)
                };
            if (body.is_some() || mermaid.is_some())
                && refused(&body, |e| &e.body)
                && refused(&mermaid, |e| &e.mermaid)
            {
                was_refused = true;
                (body, mermaid) = (None, None);
                notes.push("The user said no to this text or drawing before.".to_string());
            }
        }
        let mut links = Vec::new();
        for (requirement, link, _) in resolve_links(&self.conn, sid, &c.links)? {
            let why = link.rationale.trim();
            let reason: Option<String> = self
                .conn
                .query_row(
                    "SELECT rationale FROM links WHERE requirement_id = ?1 AND target_kind = ?2 AND target_id = ?3",
                    params![requirement, kind, id],
                    |r| r.get(0),
                )
                .optional()?;
            if reason.is_some_and(|r| why.is_empty() || r == why) {
                continue;
            }
            let this = |l: &crate::changes::LinkTo| {
                l.requirement == requirement && (why.is_empty() || l.rationale == why)
            };
            if waiting.as_ref().is_some_and(|w| w.links.iter().any(this)) {
                waits = true;
                continue;
            }
            if no.iter().any(|e| e.links.iter().any(this)) {
                was_refused = true;
                notes.push(format!(
                    "The user said no to linking it to {} before.",
                    link.requirement
                ));
                continue;
            }
            links.push(link);
        }
        if body.is_none() && mermaid.is_none() && links.is_empty() {
            let became = match (was_refused, waits) {
                (true, _) => Became::RefusedBefore,
                (false, true) => Became::WaitsAlready,
                (false, false) => Became::NoChange,
            };
            let mut done = Changed::new(name, became);
            done.notes = notes;
            return Ok(done);
        }
        let edited = self.edit(slug, name, |s| {
            if body.is_some() || mermaid.is_some() {
                s.revise_sheet(slug, name, body, mermaid, &reason)?;
            }
            for link in links {
                s.add_link(slug, name, link)?;
            }
            Ok(())
        })?;
        let mut done = Changed::new(name, edited.became());
        done.notes = notes;
        Ok(done)
    }

    fn withdraw_once(&mut self, slug: &str, name: &str, reason: &str) -> Result<Changed> {
        let sid = session_id(&self.conn, slug)?;
        let gone = |why: &str| {
            let mut done = Changed::new(name, Became::NoChange);
            done.notes.push(format!("It was withdrawn already: {why}"));
            done
        };
        match name.as_bytes()[0] {
            b'Q' => {
                let p = self.point(slug, name)?;
                if let Some(why) = &p.withdrawn_reason {
                    return Ok(gone(why));
                }
                if p.state == PointState::Resolved {
                    return Err(StoreError::NotLive(name.into(), "already resolved"));
                }
                if p.withdrawal.is_some_and(|w| w.reason == reason) {
                    return Ok(Changed::new(name, Became::WaitsAlready));
                }
                let no = self
                    .conn
                    .prepare_cached(
                        "SELECT 1 FROM withdrawals w JOIN withdrawal_answers a ON a.withdrawal_id = w.id
                         JOIN points p ON p.id = w.point_id
                         WHERE p.session_id = ?1 AND 'Q-' || p.num = ?2 AND a.answer = 'no' AND w.reason = ?3",
                    )?
                    .exists(params![sid, p.reference, reason])?;
                if no {
                    return Ok(refused(name));
                }
                self.withdraw_by(slug, name, reason, Store::withdraw_desk_item)
            }
            b'E' | b'F' => {
                let desk = self.desk(slug)?;
                let entries = desk
                    .entries
                    .iter()
                    .map(|e| (&e.reference, &e.withdrawn_reason));
                let figures = desk
                    .figures
                    .iter()
                    .map(|f| (&f.reference, &f.withdrawn_reason));
                if let Some((_, Some(why))) = entries.chain(figures).find(|(r, _)| *r == name) {
                    return Ok(gone(why));
                }
                self.withdraw_by(slug, name, reason, Store::withdraw_desk_item)
            }
            _ => {
                let (kind, id, withdrawn) = self.row_of(sid, name)?;
                if let Some(why) = withdrawn {
                    return Ok(gone(&why));
                }
                let asked: Vec<Option<String>> = self
                    .conn
                    .prepare_cached(
                        "SELECT c.answer FROM changes c WHERE c.target_kind = ?1 AND c.target_id = ?2
                           AND c.by_id IS NULL AND c.reason = ?3
                           AND NOT EXISTS (SELECT 1 FROM edits e WHERE e.change_id = c.id)",
                    )?
                    .query_map(params![kind, id, reason], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                if asked.contains(&None) {
                    return Ok(Changed::new(name, Became::WaitsAlready));
                }
                if asked.iter().flatten().any(|a| a == "no") {
                    return Ok(refused(name));
                }
                self.withdraw_by(slug, name, reason, Store::withdraw)
            }
        }
    }

    fn withdraw_by(
        &mut self,
        slug: &str,
        name: &str,
        reason: &str,
        withdraw: fn(&mut Store, &str, &str, &str) -> Result<bool>,
    ) -> Result<Changed> {
        if !withdraw(self, slug, name, reason)? {
            return Ok(Changed::new(name, Became::WaitsForTheUser));
        }
        let mut done = Changed::new(name, Became::Withdrawn);
        if name.starts_with('D') {
            done.open_again = self.questions_opened_by(slug, name)?;
        }
        Ok(done)
    }
}

/// Whether a field is left as it is, or given as it is already.
fn says(given: &Option<String>, is: &str) -> bool {
    given.as_deref().is_none_or(|g| g.trim() == is)
}

fn refused(name: &str) -> Changed {
    let mut done = Changed::new(name, Became::RefusedBefore);
    done.notes.push(
        "The user said no to exactly this before. They are not asked again. If something has changed, say it with drafting_say, or give another reason.".into(),
    );
    done
}

impl<T> crate::Edited<T> {
    fn became(&self) -> Became {
        match self {
            crate::Edited::Made(_) => Became::Changed,
            crate::Edited::Waits => Became::WaitsForTheUser,
            crate::Edited::Dropped => Became::Dropped,
        }
    }
}
