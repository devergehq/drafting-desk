//! What changed on an item since the developer last acted on it, and why.
//!
//! They acted when they confirmed it or wrote about it, whichever came later: sending it back is
//! writing about it. An item they never acted on is compared with the one it replaced, or with
//! its first words. So a page can show the change beside the item, and nobody has to track what
//! was on whose screen.
//!
//! This is the only place that works it out. It is read beside the package and is no part of it:
//! what was agreed does not depend on it, and an export does not have it.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::error::{Result, StoreError};
use crate::model::{
    Decision, DecisionOption, ItemRef, Package, ReconfirmCause, Replacing, Requirement, Sheet,
    Status,
};
use crate::util::now;
use crate::{changes_since, session_id, Amendment, Dep, Store};

/// What an item said before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Said {
    Requirement {
        text: String,
        intent: String,
    },
    Sheet {
        title: String,
        body: String,
        mermaid: String,
    },
    Decision {
        title: String,
        context: String,
        chosen: DecisionOption,
        rejected: Vec<DecisionOption>,
    },
}

/// The moment the change is counted from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Since {
    Confirmed {
        at: String,
    },
    /// They wrote about it, as when they send it back. `words`: what they wrote.
    Wrote {
        at: String,
        words: String,
    },
    /// They never acted on it: since it was first written, or took the place of another.
    Never,
}

/// One change, in the order they were made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub at: String,
    /// The item it replaced. None: it was changed in place.
    pub replaced: Option<String>,
    /// Empty: none was recorded.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WhatChanged {
    pub since: Since,
    /// Which item `was` is about: this one, or one that it replaced.
    pub from: String,
    /// What it said then. None: its own words are the same, and only `causes` changed.
    pub was: Option<Said>,
    pub steps: Vec<Step>,
    /// Requirements it answers that were reworded since, and new links to a requirement.
    pub causes: Vec<ReconfirmCause>,
    /// Items that it refers to since then, such as `data/D-4`.
    pub refs: Vec<String>,
    /// Whether this names everything that can have changed. Not when the item was linked to another
    /// area's requirement, when such a requirement moved on, or when a note stands beside it. A
    /// page may count it as read only then.
    pub whole: bool,
    /// What the agent wrote about the item since then, the newest.
    pub reply: Option<Reply>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reply {
    pub at: String,
    pub body: String,
}

impl Replacing {
    /// From what an agent gave: which item, and why. Both or neither.
    pub fn given(item: Option<String>, reason: Option<String>) -> Result<Option<Replacing>> {
        let reason = reason.unwrap_or_default();
        match item {
            Some(item) => {
                let reason = need_reason(&reason, &format!("replacing {}", item.trim()))?;
                Ok(Some(Replacing { item, reason }))
            }
            None if reason.trim().is_empty() => Ok(None),
            None => Err(StoreError::Invalid(
                "a reason says why the item replaces another: name that one with `supersedes`, or leave the reason out".into(),
            )),
        }
    }
}

/// The reason for a change, which is never empty.
pub(crate) fn need_reason(reason: &str, to: &str) -> Result<String> {
    match reason.trim() {
        "" => Err(StoreError::Invalid(format!(
            "{to} needs a reason: say in one to three sentences what changes and why. The developer reads it beside the change"
        ))),
        r => Ok(r.to_string()),
    }
}

/// Why a sheet's `revision` was made, or, without one, why the item took the place of another.
pub(crate) fn keep_reason(
    c: &Connection,
    kind: &str,
    id: i64,
    revision: Option<i64>,
    reason: &str,
) -> Result<()> {
    c.execute(
        "INSERT INTO reasons (target_kind, target_id, revision, reason, at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![kind, id, revision, reason, now()],
    )?;
    Ok(())
}

/// A live item that waits for the developer, or one that it replaced.
enum Item<'a> {
    Requirement(&'a Requirement),
    Sheet(&'a Sheet),
    Decision(&'a Decision),
}

impl<'a> Item<'a> {
    fn find(p: &'a Package, reference: &str) -> Option<Item<'a>> {
        let r = p.requirements.iter().find(|x| x.reference == reference);
        let s = p.sheets.iter().find(|x| x.reference == reference);
        let d = p.decisions.iter().find(|x| x.reference == reference);
        r.map(Item::Requirement)
            .or(s.map(Item::Sheet))
            .or(d.map(Item::Decision))
    }

    fn reference(&self) -> &'a str {
        match self {
            Item::Requirement(r) => &r.reference,
            Item::Sheet(s) => &s.reference,
            Item::Decision(d) => &d.reference,
        }
    }

    fn confirmed_at(&self) -> Option<&'a str> {
        match self {
            Item::Requirement(r) => r.last_confirmed_at.as_deref(),
            Item::Sheet(s) => s.last_confirmed_at.as_deref(),
            Item::Decision(d) => d.last_confirmed_at.as_deref(),
        }
    }

    fn replaced(&self) -> Option<&'a str> {
        match self {
            Item::Requirement(_) => None,
            Item::Sheet(s) => s.supersedes.as_deref(),
            Item::Decision(d) => d.supersedes.as_deref(),
        }
    }

    fn deps(&self) -> Vec<Dep> {
        match self {
            Item::Requirement(_) => vec![],
            Item::Sheet(s) => s.links.iter().map(Dep::from).collect(),
            Item::Decision(d) => d.links.iter().map(Dep::from).collect(),
        }
    }

    fn says(&self) -> Said {
        match self {
            Item::Requirement(r) => Said::Requirement {
                text: r.text.clone(),
                intent: r.intent.clone().unwrap_or_default(),
            },
            Item::Sheet(s) => Said::Sheet {
                title: s.title.clone(),
                body: s.body.clone(),
                mermaid: s.mermaid.clone(),
            },
            Item::Decision(d) => Said::Decision {
                title: d.title.clone(),
                context: d.context.clone(),
                chosen: d.chosen.clone(),
                rejected: d.rejected.clone(),
            },
        }
    }
}

/// A requirement's new text, or new way to read it. `text` and `intent`: what it replaced.
struct Reworded {
    at: String,
    revision: i64,
    reason: String,
    text: Option<String>,
    intent: Option<String>,
}

/// Changes to an item in place, oldest first: what it said before each, and why.
type Before = Vec<(Step, Said)>;

impl Store {
    /// What changed on each item that waits for the developer, by its ref. An item is left out
    /// when nothing did. So is an edit that itself waits for an answer: it is shown with that.
    pub fn what_changed(&self, slug: &str) -> Result<BTreeMap<String, WhatChanged>> {
        self.at_once(|s| s.what_changed_in(slug))
    }

    fn what_changed_in(&self, slug: &str) -> Result<BTreeMap<String, WhatChanged>> {
        let p = self.package(slug)?;
        let sid = session_id(&self.conn, slug)?;
        let waits = |s: Status| matches!(s, Status::Proposed | Status::NeedsReconfirm);
        let r = p.requirements.iter().filter(|x| waits(x.status));
        let s = p.sheets.iter().filter(|x| waits(x.status));
        let d = p.decisions.iter().filter(|x| waits(x.status));
        let items = (r.map(Item::Requirement))
            .chain(s.map(Item::Sheet))
            .chain(d.map(Item::Decision));
        let mut all = BTreeMap::new();
        for item in items {
            // Times are kept to the second. A change in the second they acted in counts only when
            // nothing came later: see `reconfirm_causes`.
            let changed = match self.changed_on(&p, sid, &item, true)? {
                Some(c) => Some(c),
                None => self.changed_on(&p, sid, &item, false)?,
            };
            if let Some(changed) = changed {
                all.insert(item.reference().to_string(), changed);
            }
        }
        Ok(all)
    }

    fn changed_on(
        &self,
        p: &Package,
        sid: i64,
        item: &Item,
        strict: bool,
    ) -> Result<Option<WhatChanged>> {
        // Back through what it replaced, to the newest one that they acted on.
        let mut line = vec![Item::find(p, item.reference()).expect("the item is in the package")];
        let mut since = self.acted(sid, item)?;
        while since == Since::Never {
            let last = line.last().expect("never empty");
            let Some(old) = last.replaced().and_then(|r| Item::find(p, r)) else {
                break;
            };
            since = self.acted(sid, &old)?;
            line.push(old);
        }
        // None of them: then the one just before is what it is compared with.
        if since == Since::Never {
            line.truncate(2);
        }
        let from = line.last().expect("never empty");
        let after = |at: &str| match &since {
            Since::Confirmed { at: t } | Since::Wrote { at: t, .. } => {
                at > t.as_str() || (!strict && at == t)
            }
            Since::Never => true,
        };

        let mut was = (line.len() > 1).then(|| from.says());
        let mut steps = Vec::new();
        for (n, one) in line.iter().enumerate().rev() {
            for (step, said) in self.before(sid, one)? {
                // Of the oldest, what came after they acted. Without that, one that was replaced
                // counts as it was in the end, as nobody read it before.
                let counts =
                    n + 1 < line.len() || (after(&step.at) && (n == 0 || since != Since::Never));
                if !counts {
                    continue;
                }
                if n + 1 == line.len() && !steps.iter().any(|s: &Step| s.replaced.is_none()) {
                    was = Some(said);
                }
                steps.push(step);
            }
            if n > 0 {
                steps.push(self.took_over(sid, &line[n - 1], one)?);
            }
        }

        let causes = match &since {
            Since::Never => vec![],
            Since::Confirmed { at } | Since::Wrote { at, .. } => {
                self.causes(p, sid, item, at, strict)?
            }
        };
        // Changed and changed back is no change of its words.
        let was = was.filter(|w| *w != item.says());
        let refs = self.new_refs(sid, item, &since, strict)?;
        // A reference alone is a change to something they acted on. On an item that is as it was
        // first written, it is part of the writing.
        let only_refs = !refs.is_empty() && since != Since::Never;
        if was.is_none() && causes.is_empty() && line.len() == 1 && !only_refs {
            return Ok(None);
        }
        let reply = self.reply(sid, item.reference(), &since)?;
        Ok(Some(WhatChanged {
            since,
            from: from.reference().to_string(),
            was,
            steps,
            causes,
            refs,
            whole: self.is_whole(sid, item)?,
            reply,
        }))
    }

    /// When they last confirmed the item or wrote about it.
    fn acted(&self, sid: i64, item: &Item) -> Result<Since> {
        let wrote: Option<(String, String)> = self
            .conn
            .prepare_cached(
                "SELECT created_at, body FROM messages
                 WHERE session_id = ?1 AND ref = ?2 AND author = 'developer' ORDER BY id DESC LIMIT 1",
            )?
            .query_row(params![sid, item.reference()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        Ok(match (item.confirmed_at(), wrote) {
            (Some(c), Some((at, words))) if at.as_str() > c => Since::Wrote { at, words },
            (Some(c), _) => Since::Confirmed { at: c.to_string() },
            (None, Some((at, words))) => Since::Wrote { at, words },
            (None, None) => Since::Never,
        })
    }

    fn reply(&self, sid: i64, reference: &str, since: &Since) -> Result<Option<Reply>> {
        let from = match since {
            Since::Confirmed { at } | Since::Wrote { at, .. } => at.as_str(),
            Since::Never => "",
        };
        Ok(self
            .conn
            .prepare_cached(
                "SELECT created_at, body FROM messages
                 WHERE session_id = ?1 AND ref = ?2 AND author = 'agent' AND created_at >= ?3
                 ORDER BY id DESC LIMIT 1",
            )?
            .query_row(params![sid, reference, from], |r| {
                Ok(Reply {
                    at: r.get(0)?,
                    body: r.get(1)?,
                })
            })
            .optional()?)
    }

    fn causes(
        &self,
        p: &Package,
        sid: i64,
        item: &Item,
        since: &str,
        strict: bool,
    ) -> Result<Vec<ReconfirmCause>> {
        let deps = item.deps();
        if deps.is_empty() {
            return Ok(vec![]);
        }
        let amendments: std::collections::HashMap<String, Vec<Amendment>> = p
            .requirements
            .iter()
            .map(|r| (r.reference.clone(), r.amendments.clone()))
            .collect();
        let (kind, id) = self.id_of(sid, item)?;
        // As in the package: a link made with the item is part of what was first proposed.
        let table = format!("{kind}s");
        let links: Vec<(String, String)> = self
            .conn
            .prepare_cached(&format!(
                "SELECT 'R-' || q.num, l.created_at FROM links l
                 JOIN requirements q ON q.id = l.requirement_id JOIN {table} x ON x.id = l.target_id
                 WHERE l.target_kind = ?1 AND l.target_id = ?2 AND q.session_id = ?3 AND l.created_at > x.created_at"
            ))?
            .query_map(params![kind, id, sid], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(changes_since(
            since,
            strict,
            &deps,
            &links,
            &amendments,
            &None,
        ))
    }

    /// The items it refers to since they acted, or since it was written.
    fn new_refs(&self, sid: i64, item: &Item, since: &Since, strict: bool) -> Result<Vec<String>> {
        if matches!(item, Item::Requirement(_)) {
            return Ok(vec![]);
        }
        let (kind, id) = self.id_of(sid, item)?;
        let (from, strict) = match since {
            Since::Confirmed { at } | Since::Wrote { at, .. } => (at.as_str(), strict),
            Since::Never => ("", true),
        };
        let one = |letter: &str| {
            format!(
                "SELECT CASE WHEN y.session_id = ?3 THEN '' ELSE coalesce(s.area, s.slug) || '/' END || '{letter}-' || y.num, r.id
                 FROM refs r JOIN {kind}s x ON x.id = r.from_id JOIN {table} y ON y.id = r.to_id
                 JOIN sessions s ON s.id = y.session_id
                 WHERE r.from_kind = ?1 AND r.from_id = ?2 AND r.to_kind = '{to}' AND r.created_at > x.created_at
                   AND (r.created_at > ?4 OR (NOT ?5 AND r.created_at = ?4))",
                table = if letter == "S" { "sheets" } else { "decisions" },
                to = if letter == "S" { "sheet" } else { "decision" },
            )
        };
        Ok(self
            .conn
            .prepare_cached(&format!("{} UNION ALL {} ORDER BY 2", one("S"), one("D")))?
            .query_map(params![kind, id, sid, from, strict], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn is_whole(&self, sid: i64, item: &Item) -> Result<bool> {
        let (links, noted) = match item {
            Item::Requirement(_) => return Ok(true),
            Item::Sheet(s) => (&s.links, false),
            Item::Decision(d) => (&d.links, !d.other_choice.is_empty()),
        };
        if noted || links.iter().any(|l| l.newer_revision) {
            return Ok(false);
        }
        let (kind, id) = self.id_of(sid, item)?;
        let added: bool = self.conn.query_row(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM links l JOIN requirements q ON q.id = l.requirement_id
                                WHERE l.target_kind = ?1 AND l.target_id = x.id AND q.session_id <> ?3
                                  AND l.created_at > x.created_at)
                 FROM {kind}s x WHERE x.id = ?2"
            ),
            params![kind, id, sid],
            |r| r.get(0),
        )?;
        Ok(!added)
    }

    fn id_of(&self, sid: i64, item: &Item) -> Result<(&'static str, i64)> {
        let parsed = ItemRef::parse(item.reference())?;
        let (table, num) = crate::table_of(parsed);
        let id = self.conn.query_row(
            &format!("SELECT id FROM {table} WHERE session_id = ?1 AND num = ?2"),
            params![sid, num],
            |r| r.get(0),
        )?;
        Ok((parsed.kind(), id))
    }

    /// Every change to the item in place, oldest first. A decision has none: it is replaced.
    fn before(&self, sid: i64, item: &Item) -> Result<Before> {
        match item {
            Item::Requirement(r) => self.reworded(sid, r),
            Item::Sheet(s) => self.redrawn(sid, s),
            Item::Decision(_) => Ok(vec![]),
        }
    }

    /// The text and how it is read are kept in two places, both by the revision they ended.
    fn reworded(&self, sid: i64, r: &Requirement) -> Result<Before> {
        let (_, id) = self.id_of(sid, &Item::Requirement(r))?;
        let intents: Vec<(i64, String, serde_json::Value)> = self.earlier("requirement", id)?;
        let mut all: Vec<Reworded> = r
            .amendments
            .iter()
            .map(|a| Reworded {
                at: a.at.clone(),
                revision: a.revision,
                reason: a.reason.clone(),
                text: Some(a.previous_text.clone()),
                intent: None,
            })
            .collect();
        for (revision, at, said) in intents {
            all.push(Reworded {
                at,
                revision: revision + 1,
                reason: String::new(),
                text: None,
                intent: Some(said["intent"].as_str().unwrap_or_default().to_string()),
            });
        }
        // Reading it another way makes no new revision, so the time orders them.
        all.sort_by(|a, b| (&a.at, a.revision).cmp(&(&b.at, b.revision)));
        // From the newest back: what a step does not name was as it is after it.
        let mut text = r.text.clone();
        let mut intent = r.intent.clone().unwrap_or_default();
        let mut out = Vec::new();
        for one in all.into_iter().rev() {
            text = one.text.unwrap_or(text);
            intent = one.intent.unwrap_or(intent);
            let said = Said::Requirement {
                text: text.clone(),
                intent: intent.clone(),
            };
            out.push((
                Step {
                    at: one.at,
                    replaced: None,
                    reason: one.reason,
                },
                said,
            ));
        }
        out.reverse();
        Ok(out)
    }

    fn redrawn(&self, sid: i64, s: &Sheet) -> Result<Before> {
        let (_, id) = self.id_of(sid, &Item::Sheet(s))?;
        let mut out = Vec::new();
        for (revision, at, said) in self.earlier("sheet", id)? {
            let reason = self.reason("sheet", id, Some(revision + 1))?;
            let text = |k: &str| said[k].as_str().unwrap_or_default().to_string();
            out.push((
                Step {
                    at,
                    replaced: None,
                    reason,
                },
                Said::Sheet {
                    title: s.title.clone(),
                    body: text("body"),
                    mermaid: text("mermaid"),
                },
            ));
        }
        Ok(out)
    }

    fn earlier(&self, kind: &str, id: i64) -> Result<Vec<(i64, String, serde_json::Value)>> {
        let rows: Vec<(i64, String, String)> = self
            .conn
            .prepare_cached(
                "SELECT revision, kept_at, said FROM earlier
                 WHERE target_kind = ?1 AND target_id = ?2 ORDER BY revision",
            )?
            .query_map(params![kind, id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(n, at, said)| Ok((n, at, serde_json::from_str(&said)?)))
            .collect()
    }

    fn reason(&self, kind: &str, id: i64, revision: Option<i64>) -> Result<String> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT reason FROM reasons WHERE target_kind = ?1 AND target_id = ?2 AND revision IS ?3",
            )?
            .query_row(params![kind, id, revision], |r| r.get(0))
            .optional()?
            .unwrap_or_default())
    }

    fn took_over(&self, sid: i64, new: &Item, old: &Item) -> Result<Step> {
        let (kind, id) = self.id_of(sid, new)?;
        let at = self.conn.query_row(
            &format!("SELECT created_at FROM {kind}s WHERE id = ?1"),
            [id],
            |r| r.get(0),
        )?;
        Ok(Step {
            at,
            replaced: Some(old.reference().to_string()),
            reason: self.reason(kind, id, None)?,
        })
    }
}
