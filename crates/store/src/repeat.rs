//! Whether something an agent asks for is there already.
//!
//! An answer can be lost, and then the agent asks once more. These functions find what the first
//! call did, by its content, inside the transaction that would otherwise do it again. What the
//! developer has refused or agreed to withdraw since is found too, so that a repeat never brings
//! it back.

use rusqlite::{params, Connection, OptionalExtension};

use crate::batch::NewItem;
use crate::changes::{self, Edit};
use crate::desk::{AgentMessage, MessageKind, NewEntry, NewFigure, NewPoint, Verdict};
use crate::error::{Result, StoreError};
use crate::model::*;
use crate::project::Question;
use crate::util::sha256_hex;
use crate::{resolve_links, session_id, Store};

/// Whether the developer took this item out: they refused what it would have replaced, or agreed
/// to withdraw it.
fn taken_out_by_them(c: &Connection, kind: &str, id: i64) -> Result<bool> {
    Ok(c.prepare_cached(
        "SELECT 1 FROM changes c WHERE c.target_kind = ?1 AND (
           (c.by_id = ?2 AND c.answer = 'no') OR
           (c.target_id = ?2 AND c.by_id IS NULL AND c.answer = 'yes'
             AND NOT EXISTS (SELECT 1 FROM edits e WHERE e.change_id = c.id)))",
    )?
    .exists(params![kind, id])?)
}

/// Every edit of an item that the developer said no to.
pub(crate) fn refused_edits(c: &Connection, kind: &str, id: i64) -> Result<Vec<Edit>> {
    let says: Vec<String> = c
        .prepare_cached(
            "SELECT e.says FROM changes c JOIN edits e ON e.change_id = c.id
             WHERE c.target_kind = ?1 AND c.target_id = ?2 AND c.answer = 'no'",
        )?
        .query_map(params![kind, id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    says.iter().map(|s| changes::read(s)).collect()
}

/// The first of these that counts: not withdrawn, or withdrawn by the developer.
fn counts(
    found: Vec<(i64, String, bool)>,
    theirs: impl Fn(i64) -> Result<bool>,
) -> Result<Option<String>> {
    // One in the record before one that is out of it.
    for (_, reference, withdrawn) in &found {
        if !withdrawn {
            return Ok(Some(reference.clone()));
        }
    }
    for (id, reference, _) in found {
        if theirs(id)? {
            return Ok(Some(reference));
        }
    }
    Ok(None)
}

impl Store {
    /// The item that says exactly this, by its ref.
    pub(crate) fn there_already(&self, slug: &str, new: &NewItem) -> Result<Option<String>> {
        let sid = session_id(&self.conn, slug)?;
        match new {
            NewItem::Requirement(r) => self.same_requirement(sid, r),
            NewItem::Point(p) => self.same_point(sid, p),
            NewItem::Decision { new, resolves } => {
                self.same_decision(sid, new, resolves.as_deref())
            }
            NewItem::Sheet { new, section } => self.same_sheet(sid, new, section.as_deref()),
            NewItem::Note(n) => self.same_note(sid, n),
            NewItem::Ref {
                section,
                at,
                note,
                point,
            } => self.same_note(
                sid,
                &NewEntry {
                    section: section.clone(),
                    kind: "note".into(),
                    text: at.clone(),
                    detail: note.clone(),
                    tag: String::new(),
                    point: point.clone(),
                },
            ),
            NewItem::Figure(f) => self.same_figure(sid, f),
            NewItem::Question(q) => self.same_question(slug, q),
        }
    }

    /// Also one whose text was amended since: it was added with these words.
    fn same_requirement(&self, sid: i64, new: &NewRequirement) -> Result<Option<String>> {
        let found = self
            .conn
            .prepare_cached(
                "SELECT id, num, withdrawn_reason IS NOT NULL FROM requirements r
                 WHERE session_id = ?1 AND kind = ?2 AND origin = ?3 AND key IS NULL
                   AND coalesce(source_quote, '') = ?4
                   AND (text = ?5 OR ?5 = (SELECT previous_text FROM amendments a
                          WHERE a.requirement_id = r.id ORDER BY a.revision LIMIT 1))
                 ORDER BY num DESC",
            )?
            .query_map(
                params![
                    sid,
                    new.kind.as_str(),
                    new.origin.as_str(),
                    new.source_quote.as_deref().unwrap_or("").trim(),
                    new.text.trim()
                ],
                |r| Ok((r.get(0)?, format!("R-{}", r.get::<_, i64>(1)?), r.get(2)?)),
            )?
            .collect::<rusqlite::Result<_>>()?;
        counts(found, |id| taken_out_by_them(&self.conn, "requirement", id))
    }

    fn same_point(&self, sid: i64, new: &NewPoint) -> Result<Option<String>> {
        let c = &self.conn;
        let mut found: Vec<(i64, String, bool)> = c
            .prepare_cached(
                "SELECT id, num, withdrawn_reason IS NOT NULL FROM points
                 WHERE session_id = ?1 AND kind = ?2 AND section = ?3 AND title = ?4
                   AND question = ?5 AND context = ?6 ORDER BY num DESC",
            )?
            .query_map(
                params![
                    sid,
                    new.kind.as_str(),
                    new.section,
                    new.title.trim(),
                    new.question.trim(),
                    new.context.trim()
                ],
                |r| Ok((r.get(0)?, format!("Q-{}", r.get::<_, i64>(1)?), r.get(2)?)),
            )?
            .collect::<rusqlite::Result<_>>()?;
        let options: Vec<[String; 5]> = new
            .options
            .iter()
            .map(|o| {
                [&o.label, &o.title, &o.summary, &o.cost, &o.undo].map(|s| s.trim().to_string())
            })
            .collect();
        let mut reqs: Vec<String> = new
            .requirements
            .iter()
            .map(|r| r.trim().to_uppercase())
            .collect();
        reqs.sort();
        reqs.dedup();
        let mut same = Vec::new();
        for f in found.drain(..) {
            let its: Vec<[String; 5]> = c
                .prepare_cached(
                    "SELECT label, title, summary, cost, undo FROM point_options
                     WHERE point_id = ?1 ORDER BY position",
                )?
                .query_map([f.0], |r| {
                    Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?])
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut about: Vec<String> = c
                .prepare_cached(
                    "SELECT 'R-' || r.num FROM point_reqs p JOIN requirements r ON r.id = p.requirement_id
                     WHERE p.point_id = ?1",
                )?
                .query_map([f.0], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            about.sort();
            if its == options && about == reqs {
                same.push(f);
            }
        }
        counts(same, |id| {
            Ok(c.prepare_cached(
                "SELECT 1 FROM withdrawals w JOIN withdrawal_answers a ON a.withdrawal_id = w.id
                 WHERE w.point_id = ?1 AND a.answer = 'yes'",
            )?
            .exists([id])?)
        })
    }

    /// Whether the item answers each of these requirements. It can answer more by now.
    fn links_all(&self, sid: i64, kind: &str, id: i64, links: &[NewLink]) -> Result<bool> {
        for (requirement, l, _) in resolve_links(&self.conn, sid, links)? {
            let there = self
                .conn
                .prepare_cached(
                    "SELECT 1 FROM links WHERE requirement_id = ?1 AND target_kind = ?2
                       AND target_id = ?3 AND role = ?4 AND rationale = ?5",
                )?
                .exists(params![
                    requirement,
                    kind,
                    id,
                    l.role.as_str(),
                    l.rationale.trim()
                ])?;
            if !there {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the item was added to replace exactly this one, or none.
    fn replaces(&self, kind: &str, id: i64, old: Option<&str>) -> Result<bool> {
        let table = format!("{kind}s");
        let nums: Vec<i64> = self
            .conn
            .prepare_cached(&format!(
                "SELECT num FROM {table} WHERE superseded_by = ?1
                 UNION SELECT x.num FROM changes c JOIN {table} x ON x.id = c.target_id
                   WHERE c.target_kind = ?2 AND c.by_id = ?1"
            ))?
            .query_map(params![id, kind], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let Some(old) = old else {
            return Ok(nums.is_empty());
        };
        let (named, num) = crate::table_of(ItemRef::parse(old)?);
        Ok(named == table && nums.contains(&num))
    }

    fn same_sheet(
        &self,
        sid: i64,
        new: &NewSheet,
        section: Option<&str>,
    ) -> Result<Option<String>> {
        // The drawing it was added with, also if it was redrawn since.
        type Row = (i64, i64, bool, String, String, Option<String>);
        let rows: Vec<Row> = self
            .conn
            .prepare_cached(
                "SELECT id, num, withdrawn_reason IS NOT NULL, body, mermaid,
                   (SELECT said FROM earlier e WHERE e.target_kind = 'sheet' AND e.target_id = s.id
                    ORDER BY e.revision LIMIT 1)
                 FROM sheets s WHERE session_id = ?1 AND kind = ?2 AND title = ?3
                   AND coalesce(alias, '') = ?4 AND (?5 IS NULL OR section = ?5) ORDER BY num DESC",
            )?
            .query_map(
                params![
                    sid,
                    new.kind.as_str(),
                    new.title.trim(),
                    new.alias.as_deref().unwrap_or("").trim(),
                    section
                ],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )?
            .collect::<rusqlite::Result<_>>()?;
        let mut same = Vec::new();
        for (id, num, withdrawn, body, mermaid, first) in rows {
            let now = body == new.body && mermaid == new.mermaid;
            let then = match first {
                Some(said) => {
                    let said: serde_json::Value = serde_json::from_str(&said)?;
                    said["body"] == new.body.as_str() && said["mermaid"] == new.mermaid.as_str()
                }
                None => false,
            };
            if (now || then)
                && self.links_all(sid, "sheet", id, &new.links)?
                && self.replaces(
                    "sheet",
                    id,
                    new.supersedes.as_ref().map(|r| r.item.as_str()),
                )?
            {
                same.push((id, format!("S-{num}"), withdrawn));
            }
        }
        counts(same, |id| taken_out_by_them(&self.conn, "sheet", id))
    }

    fn same_decision(
        &self,
        sid: i64,
        new: &NewDecision,
        resolves: Option<&str>,
    ) -> Result<Option<String>> {
        let c = &self.conn;
        let rows: Vec<(i64, String, bool)> = c
            .prepare_cached(
                "SELECT id, num, withdrawn_reason IS NOT NULL FROM decisions
                 WHERE session_id = ?1 AND title = ?2 AND context = ?3 AND kind = ?4
                   AND coalesce(alias, '') = ?5 ORDER BY num DESC",
            )?
            .query_map(
                params![
                    sid,
                    new.title.trim(),
                    new.context,
                    new.meta.kind.as_deref().unwrap_or("design"),
                    new.meta.alias.as_deref().unwrap_or("").trim()
                ],
                |r| Ok((r.get(0)?, format!("D-{}", r.get::<_, i64>(1)?), r.get(2)?)),
            )?
            .collect::<rusqlite::Result<_>>()?;
        let mut options = vec![(
            new.chosen.label.trim().to_string(),
            new.chosen.summary.clone(),
            String::new(),
        )];
        options.extend(new.rejected.iter().map(|r| {
            (
                r.label.trim().to_string(),
                r.summary.clone(),
                r.rejected_reason.as_deref().unwrap_or("").trim().into(),
            )
        }));
        let mut same = Vec::new();
        for f in rows {
            let its: Vec<(String, String, String)> = c
                .prepare_cached(
                    "SELECT label, summary, coalesce(rejected_reason, '') FROM options
                     WHERE decision_id = ?1 ORDER BY position",
                )?
                .query_map([f.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let settled = match resolves {
                None => true,
                Some(q) => c
                    .prepare_cached(
                        "SELECT 1 FROM points p WHERE p.session_id = ?1 AND 'Q-' || p.num = ?2
                         AND (p.resolved_by = ?3 OR EXISTS (SELECT 1 FROM settled_before b
                              WHERE b.point_id = p.id AND b.decision_id = ?3))",
                    )?
                    .exists(params![sid, q.trim().to_uppercase(), f.0])?,
            };
            if its == options
                && settled
                && self.links_all(sid, "decision", f.0, &new.links)?
                && self.replaces(
                    "decision",
                    f.0,
                    new.supersedes.as_ref().map(|r| r.item.as_str()),
                )?
            {
                same.push(f);
            }
        }
        counts(same, |id| taken_out_by_them(c, "decision", id))
    }

    fn same_note(&self, sid: i64, new: &NewEntry) -> Result<Option<String>> {
        let num: Option<i64> = self
            .conn
            .prepare_cached(
                "SELECT num FROM entries e WHERE session_id = ?1 AND section = ?2 AND kind = ?3
                   AND text = ?4 AND detail = ?5 AND tag = ?6 AND withdrawn_reason IS NULL
                   AND coalesce((SELECT 'Q-' || num FROM points WHERE id = e.point_id), '') = ?7
                 ORDER BY num DESC LIMIT 1",
            )?
            .query_row(
                params![
                    sid,
                    new.section,
                    new.kind,
                    new.text.trim(),
                    new.detail.trim(),
                    new.tag,
                    new.point.as_deref().unwrap_or("").trim().to_uppercase()
                ],
                |r| r.get(0),
            )
            .optional()?;
        Ok(num.map(|n| format!("E-{n}")))
    }

    fn same_figure(&self, sid: i64, new: &NewFigure) -> Result<Option<String>> {
        let num: Option<i64> = self
            .conn
            .prepare_cached(
                "SELECT num FROM figures f WHERE session_id = ?1 AND section = ?2 AND title = ?3
                   AND caption = ?4 AND tag = ?5 AND sha256 = ?6 AND withdrawn_reason IS NULL
                   AND coalesce((SELECT 'Q-' || num FROM points WHERE id = f.point_id), '') = ?7
                 ORDER BY num DESC LIMIT 1",
            )?
            .query_row(
                params![
                    sid,
                    new.section,
                    new.title.trim(),
                    new.caption.trim(),
                    new.tag,
                    sha256_hex(&new.png),
                    new.point.as_deref().unwrap_or("").trim().to_uppercase()
                ],
                |r| r.get(0),
            )
            .optional()?;
        Ok(num.map(|n| format!("F-{n}")))
    }

    /// A project's question has a ref that the agent chose, and there is only one of each.
    fn same_question(&self, slug: &str, new: &Question) -> Result<Option<String>> {
        let project = self.project_of(slug)?;
        let reference = new.reference.trim();
        let questions = self.questions(&project)?;
        let Some(there) = questions.into_iter().find(|q| q.reference == reference) else {
            return Ok(None);
        };
        if there.question == new.question.trim()
            && (new.owner.trim().is_empty() || there.owner == new.owner.trim())
        {
            return Ok(Some(there.reference));
        }
        Err(StoreError::Invalid(format!(
            "the project has another question {reference}, in other words. Give yours another ref"
        )))
    }

    pub(crate) fn project_of(&self, slug: &str) -> Result<String> {
        self.session(slug)?.project.ok_or_else(|| {
            StoreError::Invalid(format!(
                "session `{slug}` is not part of a project, so it has no project questions"
            ))
        })
    }

    /// Start a session, or give back the open one with the same title, source and place in a
    /// project. `true`: it was there.
    pub fn start_once(&mut self, new: NewSession) -> Result<(Session, bool)> {
        self.whole(|s| {
            let given = |t: &Option<String>| t.as_deref().unwrap_or("").trim().to_string();
            let (project, area) = match &new.area {
                Some(a) => (a.project.trim(), a.area.trim()),
                None => ("", ""),
            };
            let slug: Option<String> = s
                .conn
                .query_row(
                    "SELECT slug FROM sessions x WHERE title = ?1 AND source_kind = ?2
                       AND coalesce(source_ref, '') = ?3 AND source_text = ?4
                       AND coalesce((SELECT slug FROM projects WHERE id = x.project_id), '') = ?5
                       AND coalesce(area, '') = ?6 AND closed_at IS NULL
                     ORDER BY id DESC LIMIT 1",
                    params![
                        new.title.trim(),
                        new.source_kind.as_str(),
                        given(&new.source_ref),
                        new.source_text,
                        project,
                        area
                    ],
                    |r| r.get(0),
                )
                .optional()?;
            match slug {
                Some(slug) => Ok((s.session(&slug)?, true)),
                None => Ok((s.create_session(new)?, false)),
            }
        })
    }

    /// The agent says something, unless its last message there says the same and the developer has
    /// written nothing since. A proposal that the developer has answered is not made again at all.
    ///
    /// Returns the message's number, whether it was there, and the answer it has.
    pub fn say_once(
        &mut self,
        slug: &str,
        m: AgentMessage,
    ) -> Result<(i64, bool, Option<Verdict>)> {
        self.whole(|s| {
            s.ensure_open(slug)?;
            let text = |t: &str| t.trim().to_string();
            let about = m.reference.as_deref().map(|r| r.trim().to_uppercase());
            let label = text(m.label.as_deref().unwrap_or(""));
            let (kind, title, touches) = match &m.proposal {
                Some(p) => (MessageKind::Proposal, text(&p.title), p.touches.clone()),
                None => (MessageKind::Say, String::new(), vec![]),
            };
            let messages = s.desk(slug)?.messages;
            let there: Vec<_> = messages
                .iter()
                .filter(|x| {
                    x.author == Author::Agent
                        && x.intent.is_empty()
                        && x.section == m.section
                        && x.reference == about
                })
                .collect();
            let same = |x: &crate::desk::Message| {
                x.kind == kind
                    && x.title == title
                    && x.body == m.body.trim()
                    && x.touches == touches
                    && x.label == label
            };
            if kind == MessageKind::Proposal {
                if let Some(x) = there.iter().rev().find(|x| same(x) && x.answered.is_some()) {
                    return Ok((x.id, true, x.answered));
                }
            }
            let spoke = messages
                .iter()
                .filter(|x| x.author == Author::Developer)
                .map(|x| x.id)
                .max();
            if let Some(x) = there.last().filter(|x| same(x) && Some(x.id) > spoke) {
                return Ok((x.id, true, None));
            }
            Ok((s.agent_says(slug, m)?, false, None))
        })
    }
}
