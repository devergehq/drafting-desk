//! The Linear mirror (schema v10): which ticket, question, decision or PR each design item
//! is linked to, and the last state read from Linear for each ticket.
//!
//! It is a mirror, not design. Nothing here is hashed, exported or confirmed, and importing
//! it never touches an item, a question or a ruling. The desk never calls Linear: an agent
//! reads the tickets with linear-mcp and hands the result to [`Store::store_linear_tickets`].
//! What a question or decision was answered with is read from the project's own questions
//! and rulings, so there is one record of it. The contract is docs/project-mode.md.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::came_in::By;
use crate::error::{Result, StoreError};
use crate::project::project_id;
use crate::util::{format_utc, now, now_secs};
use crate::Store;

/// Every role a link may have, in the order the dashboard lists them.
pub const ROLES: &[&str] = &[
    "needs-ticket",
    "conflicts-with",
    "blocked-by",
    "implemented-by",
    "answers-question",
    "records-decision",
    "supersedes-option",
];
/// How far ahead a fetch time may be: a file's clock and ours can differ by a moment.
const CLOCK_SLACK_SECS: i64 = 60;
const KINDS: &[&str] = &["ticket", "question", "decision", "pr", "issue", "doc"];

/// One line of an area's `linear-links.jsonl`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkLine {
    /// `area/D-n` or `area/S-n`.
    pub item: String,
    #[serde(default)]
    pub alias: Option<String>,
    /// A Linear id, a PR (`repo#12`) or a document. None: nothing in Linear covers it.
    pub linear: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    pub role: String,
    /// For `blocked-by`: what can't ship until it lands.
    #[serde(default)]
    pub blocks: Option<String>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinksImported {
    pub area: String,
    pub links: usize,
    pub gaps: usize,
    /// Links the area had before; they were replaced.
    pub replaced: usize,
}

/// What linear-mcp's `linear_get_issues` returns, as far as the mirror reads it. Fields it
/// doesn't use are ignored: the shape is Linear's, not ours.
#[derive(Debug, Clone, Deserialize)]
pub struct IssuesFile {
    pub issues: Vec<Issue>,
    #[serde(default, rename = "notFound")]
    pub not_found: Vec<serde_json::Value>,
    #[serde(default)]
    pub mismatched: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Issue {
    pub identifier: String,
    pub title: String,
    pub url: String,
    pub state: IssueState,
    // Required but nullable: a projection that leaves these out must not read as "nobody"
    // and "no milestone".
    #[serde(deserialize_with = "Option::deserialize")]
    pub assignee: Option<Named>,
    #[serde(rename = "projectMilestone", deserialize_with = "Option::deserialize")]
    pub milestone: Option<Named>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IssueState {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Named {
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct TicketsStored {
    pub stored: usize,
    /// Not newer than what the desk already holds, so left alone.
    pub older: usize,
    /// In the file, but no link names them.
    pub unlinked: Vec<String>,
    /// Linear did not return these under the id the link uses; their last state is kept.
    pub unresolved: Vec<String>,
    /// Linked tickets with no state yet.
    pub without_state: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Ticket {
    pub title: String,
    pub state: String,
    /// Linear's own grouping: triage, backlog, unstarted, started, completed, canceled.
    pub state_type: String,
    pub assignee: Option<String>,
    pub milestone: Option<String>,
    pub url: String,
    pub fetched_at: String,
}

/// Where the desk's own record of a question or decision stands.
#[derive(Debug, Clone, Serialize)]
pub struct Register {
    /// `question` or `ruling`.
    pub kind: &'static str,
    /// The question's state; `decided` for a ruling.
    pub state: String,
    /// Who must answer, or who ruled.
    pub who: String,
    /// An agent brought the ruling or the answer in, so `who` is what that agent wrote.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub by_agent: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinearLink {
    /// The item as the link recorded it, e.g. `D-14`.
    pub item: String,
    /// The live item that stands for it now: itself, or what superseded it. None once
    /// withdrawn.
    pub current: Option<String>,
    pub alias: Option<String>,
    pub title: String,
    pub role: String,
    pub linear: Option<String>,
    pub kind: Option<String>,
    pub blocks: Option<String>,
    pub note: String,
    pub ticket: Option<Ticket>,
    pub register: Option<Register>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AreaLinks {
    pub area: String,
    pub links: usize,
    /// Links with role `needs-ticket` on a live item: work no ticket covers. One whose item
    /// was withdrawn is still a link, but nothing needs building.
    pub gaps: usize,
    pub by_role: BTreeMap<String, usize>,
    /// Distinct Linear issues linked, and how many have a state.
    pub tickets: usize,
    pub with_state: usize,
    pub imported_at: Option<String>,
    /// The oldest state shown for the area: everything is at least this fresh.
    pub fetched_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinearMirror {
    pub project: String,
    pub areas: Vec<AreaLinks>,
    /// One area's links, when one was asked for.
    pub links: Vec<LinearLink>,
}

/// The issue a link points at: `ABC-12#comment-x` is ABC-12. None for a PR or a document.
pub fn issue_id(linear: &str) -> Option<&str> {
    let id = linear.split('#').next()?;
    let (team, num) = id.split_once('-')?;
    let ok = !team.is_empty()
        && team
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit());
    ok.then_some(id)
}

/// Parse an area's jsonl, naming the line that is wrong. Blank lines are skipped.
pub fn parse_links(text: &str) -> Result<Vec<LinkLine>> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            let line: LinkLine = serde_json::from_str(l)
                .map_err(|e| StoreError::Invalid(format!("line {}: {e}", i + 1)))?;
            check_line(&line).map_err(|e| StoreError::Invalid(format!("line {}: {e}", i + 1)))?;
            Ok(line)
        })
        .collect()
}

fn check_line(l: &LinkLine) -> std::result::Result<(), String> {
    if !ROLES.contains(&l.role.as_str()) {
        return Err(format!(
            "role `{}` is not one of {}",
            l.role,
            ROLES.join(", ")
        ));
    }
    if let Some(k) = l.kind.as_deref().filter(|k| !KINDS.contains(k)) {
        return Err(format!("kind `{k}` is not one of {}", KINDS.join(", ")));
    }
    match l.linear.as_deref().map(str::trim) {
        Some("") => Err("`linear` is empty; use null when there is no ticket".into()),
        Some(id) if l.role == "needs-ticket" => Err(format!(
            "needs-ticket names {id}; it means no ticket covers it"
        )),
        None if l.role == "implemented-by" => {
            Err("implemented-by names no ticket; use needs-ticket".into())
        }
        _ => Ok(()),
    }
}

impl Store {
    /// Replace each area's links with its file's, all the areas or none. An area not named
    /// keeps what it has.
    pub fn import_linear_links(
        &mut self,
        project: &str,
        areas: &[(String, Vec<LinkLine>)],
    ) -> Result<Vec<LinksImported>> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let pid = project_id(&tx, project)?;
        let at = now();
        let mut out = Vec::new();
        for (area, lines) in areas {
            // Half a run of whatever writes these files leaves an empty one behind.
            if lines.is_empty() {
                return Err(StoreError::Invalid(format!(
                    "{area}'s file has no links in it, so the ones it has were kept"
                )));
            }
            let (sid, slug, closed): (i64, String, Option<String>) = tx
                .query_row(
                    "SELECT id, slug, closed_at FROM sessions WHERE project_id = ?1 AND area = ?2",
                    params![pid, area],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or_else(|| StoreError::NotFound(format!("area `{area}` in `{project}`")))?;
            if closed.is_some() {
                return Err(StoreError::Invalid(format!(
                    "session {slug} is closed, so {area}'s links can't change"
                )));
            }
            let replaced = tx.execute("DELETE FROM linear_links WHERE session_id = ?1", [sid])?;
            for (i, l) in lines.iter().enumerate() {
                check_line(l)
                    .map_err(|e| StoreError::Invalid(format!("{area}, {}: {e}", l.item)))?;
                let (kind, num) = item_of(area, &l.item)?;
                let known = tx
                    .prepare(&format!(
                        "SELECT 1 FROM {kind}s WHERE session_id = ?1 AND num = ?2"
                    ))?
                    .exists(params![sid, num])?;
                if !known {
                    return Err(StoreError::NotFound(format!("item {}", l.item)));
                }
                tx.execute(
                    "INSERT INTO linear_links
                       (session_id, position, item_kind, item_num, role, linear, kind, blocks, note, imported_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        sid,
                        i as i64,
                        kind,
                        num,
                        l.role,
                        l.linear.as_deref().map(str::trim),
                        l.kind,
                        l.blocks,
                        l.note.trim(),
                        at
                    ],
                )?;
            }
            out.push(LinksImported {
                area: area.clone(),
                links: lines.len(),
                gaps: lines.iter().filter(|l| l.role == "needs-ticket").count(),
                replaced,
            });
        }
        tx.commit()?;
        Ok(out)
    }

    /// The project's areas whose session is closed: their links can't change.
    pub fn closed_areas(&self, project: &str) -> Result<Vec<String>> {
        let pid = project_id(&self.conn, project)?;
        Ok(self
            .conn
            .prepare(
                "SELECT area FROM sessions WHERE project_id = ?1 AND area IS NOT NULL
                 AND closed_at IS NOT NULL ORDER BY area",
            )?
            .query_map([pid], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// The Linear issues the project's links name, sorted: what a refresh reads.
    pub fn linear_issue_ids(&self, project: &str) -> Result<Vec<String>> {
        let pid = project_id(&self.conn, project)?;
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT l.linear FROM linear_links l JOIN sessions s ON s.id = l.session_id
             WHERE s.project_id = ?1 AND l.linear IS NOT NULL",
        )?;
        let all: Vec<String> = stmt
            .query_map([pid], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let ids: BTreeSet<&str> = all.iter().filter_map(|l| issue_id(l)).collect();
        Ok(ids.into_iter().map(str::to_string).collect())
    }

    /// Record what Linear said about the linked tickets at `fetched_at`. A ticket the file
    /// leaves out, or that Linear could not find, keeps its last state and its age. A time in
    /// the future is refused: every real read after it would look older and be left out.
    pub fn store_linear_tickets(
        &mut self,
        project: &str,
        file: &IssuesFile,
        fetched_at: &str,
    ) -> Result<TicketsStored> {
        if fetched_at > format_utc(now_secs() + CLOCK_SLACK_SECS).as_str() {
            return Err(StoreError::Invalid(format!(
                "the fetch time {fetched_at} is in the future"
            )));
        }
        let linked: BTreeSet<String> = self.linear_issue_ids(project)?.into_iter().collect();
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let pid = project_id(&tx, project)?;
        let mut rep = TicketsStored::default();
        for i in &file.issues {
            if !linked.contains(&i.identifier) {
                rep.unlinked.push(i.identifier.clone());
                continue;
            }
            let n = tx.execute(
                "INSERT INTO linear_tickets
                   (project_id, ref, title, state, state_type, assignee, milestone, url, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (project_id, ref) DO UPDATE SET
                   title = excluded.title, state = excluded.state,
                   state_type = excluded.state_type, assignee = excluded.assignee,
                   milestone = excluded.milestone, url = excluded.url,
                   fetched_at = excluded.fetched_at
                 WHERE excluded.fetched_at > linear_tickets.fetched_at",
                params![
                    pid,
                    i.identifier,
                    i.title,
                    i.state.name,
                    i.state.kind,
                    i.assignee.as_ref().map(|a| &a.name),
                    i.milestone.as_ref().map(|m| &m.name),
                    i.url,
                    fetched_at
                ],
            )?;
            if n == 1 {
                rep.stored += 1;
            } else {
                rep.older += 1;
            }
        }
        rep.unresolved = file
            .not_found
            .iter()
            .chain(&file.mismatched)
            .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
            .collect();
        let have: BTreeSet<String> = tx
            .prepare("SELECT ref FROM linear_tickets WHERE project_id = ?1")?
            .query_map([pid], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        rep.without_state = linked.difference(&have).cloned().collect();
        tx.commit()?;
        Ok(rep)
    }

    /// Every area's counts and, when `area` is given, that area's links.
    pub fn linear_mirror(&self, project: &str, area: Option<&str>) -> Result<LinearMirror> {
        let pid = project_id(&self.conn, project)?;
        let sessions: Vec<(i64, String)> = self
            .conn
            .prepare("SELECT id, area FROM sessions WHERE project_id = ?1 AND area IS NOT NULL ORDER BY id")?
            .query_map([pid], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        if let Some(a) = area {
            if !sessions.iter().any(|(_, x)| x == a) {
                return Err(StoreError::NotFound(format!("area `{a}` in `{project}`")));
            }
        }
        let tickets: HashMap<String, Ticket> = self
            .conn
            .prepare(
                "SELECT ref, title, state, state_type, assignee, milestone, url, fetched_at
                 FROM linear_tickets WHERE project_id = ?1",
            )?
            .query_map([pid], |r| {
                Ok((
                    r.get(0)?,
                    Ticket {
                        title: r.get(1)?,
                        state: r.get(2)?,
                        state_type: r.get(3)?,
                        assignee: r.get(4)?,
                        milestone: r.get(5)?,
                        url: r.get(6)?,
                        fetched_at: r.get(7)?,
                    },
                ))
            })?
            .collect::<std::result::Result<_, _>>()?;

        let registers = self.registers(project)?;
        let mut areas = Vec::new();
        let mut links = Vec::new();
        for (sid, name) in &sessions {
            let mut a = AreaLinks {
                area: name.clone(),
                ..Default::default()
            };
            let mut ids = BTreeSet::new();
            let mine = self.area_links(*sid, &tickets, &registers)?;
            for l in &mine {
                *a.by_role.entry(l.role.clone()).or_default() += 1;
                if let Some(id) = l.linear.as_deref().and_then(issue_id) {
                    ids.insert(id.to_string());
                }
            }
            a.links = mine.len();
            a.gaps = mine
                .iter()
                .filter(|l| l.role == "needs-ticket" && l.current.is_some())
                .count();
            a.imported_at = self.conn.query_row(
                "SELECT max(imported_at) FROM linear_links WHERE session_id = ?1",
                [sid],
                |r| r.get(0),
            )?;
            a.tickets = ids.len();
            let known: Vec<&Ticket> = ids.iter().filter_map(|i| tickets.get(i)).collect();
            a.with_state = known.len();
            a.fetched_at = known.iter().map(|t| t.fetched_at.clone()).min();
            areas.push(a);
            if area == Some(name) {
                links = mine;
            }
        }
        Ok(LinearMirror {
            project: project.to_string(),
            areas,
            links,
        })
    }

    fn registers(&self, project: &str) -> Result<HashMap<String, Register>> {
        let (rulings, questions) = (self.rulings(project)?, self.questions(project)?);
        let id = crate::project::project_id(&self.conn, project)?;
        let came = self.came_in(id, &rulings, &questions)?;
        let by_agent = |item: String| came.get(&item).is_some_and(|c| c.by == By::Agent);
        let mut m: HashMap<String, Register> = rulings
            .into_iter()
            .map(|r| {
                let reg = Register {
                    kind: "ruling",
                    state: "decided".into(),
                    who: r.who,
                    by_agent: by_agent(format!("ruling {}", r.reference)),
                };
                (r.reference, reg)
            })
            .collect();
        // An answered question may share its ref with the ruling it became. The ruling says who
        // decided; a question still open under that ref is the one that matters.
        for q in questions {
            let settled = m.contains_key(&q.reference) && q.state == "answered";
            if !settled {
                let by_agent = by_agent(format!("question {}", q.reference));
                let who = q.answered_by.unwrap_or(q.owner);
                m.insert(
                    q.reference,
                    Register {
                        kind: "question",
                        state: q.state,
                        who,
                        by_agent,
                    },
                );
            }
        }
        Ok(m)
    }

    fn area_links(
        &self,
        sid: i64,
        tickets: &HashMap<String, Ticket>,
        registers: &HashMap<String, Register>,
    ) -> Result<Vec<LinearLink>> {
        struct Item {
            num: i64,
            alias: Option<String>,
            title: String,
            superseded_by: Option<i64>,
            withdrawn: bool,
        }
        let mut items: HashMap<&'static str, HashMap<i64, Item>> = HashMap::new();
        for kind in ["sheet", "decision"] {
            let by_id = self
                .conn
                .prepare(&format!(
                    "SELECT id, num, alias, title, superseded_by, withdrawn_reason IS NOT NULL
                     FROM {kind}s WHERE session_id = ?1"
                ))?
                .query_map([sid], |r| {
                    Ok((
                        r.get(0)?,
                        Item {
                            num: r.get(1)?,
                            alias: r.get(2)?,
                            title: r.get(3)?,
                            superseded_by: r.get(4)?,
                            withdrawn: r.get(5)?,
                        },
                    ))
                })?
                .collect::<std::result::Result<_, _>>()?;
            items.insert(kind, by_id);
        }
        let mut stmt = self.conn.prepare(
            "SELECT item_kind, item_num, role, linear, kind, blocks, note
             FROM linear_links WHERE session_id = ?1 ORDER BY position",
        )?;
        let mut rows = stmt.query([sid])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let kind: String = r.get(0)?;
            let num: i64 = r.get(1)?;
            let of_kind = &items[kind.as_str()];
            let prefix = if kind == "sheet" { "S" } else { "D" };
            let recorded = of_kind
                .values()
                .find(|i| i.num == num)
                .ok_or_else(|| StoreError::NotFound(format!("{prefix}-{num}")))?;
            // A superseding item is always newer, so the chain ends; the bound is a guard.
            let mut now_is = recorded;
            for _ in 0..of_kind.len() {
                match now_is.superseded_by.and_then(|id| of_kind.get(&id)) {
                    Some(next) => now_is = next,
                    None => break,
                }
            }
            let linear: Option<String> = r.get(3)?;
            let issue = linear.as_deref().and_then(issue_id);
            out.push(LinearLink {
                item: format!("{prefix}-{num}"),
                current: (!now_is.withdrawn).then(|| format!("{prefix}-{}", now_is.num)),
                alias: now_is.alias.clone(),
                title: now_is.title.clone(),
                role: r.get(2)?,
                ticket: issue.and_then(|i| tickets.get(i)).cloned(),
                register: linear.as_deref().and_then(|l| registers.get(l)).cloned(),
                linear,
                kind: r.get(4)?,
                blocks: r.get(5)?,
                note: r.get(6)?,
            });
        }
        Ok(out)
    }
}

/// `area/D-14` → (`decision`, 14), refusing another area's item.
fn item_of(area: &str, item: &str) -> Result<(&'static str, i64)> {
    let bad = || {
        StoreError::Invalid(format!(
            "`{item}` is not an item in {area}; expected {area}/D-n or {area}/S-n"
        ))
    };
    let (a, r) = item.split_once('/').ok_or_else(bad)?;
    let (k, n) = r.split_once('-').ok_or_else(bad)?;
    let kind = match k {
        "D" => "decision",
        "S" => "sheet",
        _ => return Err(bad()),
    };
    if a != area {
        return Err(bad());
    }
    Ok((kind, n.parse().map_err(|_| bad())?))
}
