//! Project mode (schema v8): a project groups the sessions that together design one larger
//! thing, one area each. Items still live in one session and are confirmed there. What a
//! project adds is shared: spec keys unique across its areas, rulings, open questions with
//! owners, refs between items in different areas, a project view, a check and an export.
//! The contract is docs/project-mode.md.

use crate::util::Ask as _;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::begin;
use crate::came_in::{self, BroughtIn, By, CameIn, Kind};
use crate::changes::{asks_here, Edited};
use crate::error::{Result, StoreError};
use crate::export::{put, Place, Repo, Step};
use crate::folder::Folder;
use crate::model::*;
use crate::util::{hash_fields, now};
use crate::Store;

// ---------------------------------------------------------------------------- types

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub slug: String,
    pub title: String,
    pub spec_ref: String,
    pub scope: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct KeyCounts {
    pub total: usize,
    pub as_spec: usize,
    pub varied: usize,
    pub open: usize,
    pub held: usize,
    pub covered: usize,
    pub confirmed: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummary {
    pub slug: String,
    pub title: String,
    pub areas: usize,
    pub needs_you: usize,
    /// Summed over the closed areas: [`AreaView::left_open`].
    pub left_open: usize,
    pub keys: KeyCounts,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ruling {
    #[serde(rename = "ref")]
    pub reference: String,
    pub who: String,
    pub decided_on: String,
    pub quote: String,
    pub url: Option<String>,
    pub keys: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    #[serde(rename = "ref")]
    pub reference: String,
    pub question: String,
    pub owner: String,
    pub state: String,
    pub answer: Option<String>,
    pub answered_by: Option<String>,
    pub answered_on: Option<String>,
    pub ruling: Option<String>,
    pub url: Option<String>,
    pub keys: Vec<String>,
}

impl Question {
    /// Whether nobody has answered or withdrawn it.
    pub fn is_open(&self) -> bool {
        matches!(self.state.as_str(), "draft" | "raised")
    }
}

/// Changes to an open question. `None` leaves a field as it is.
#[derive(Debug, Clone, Default)]
pub struct QuestionUpdate {
    pub question: Option<String>,
    pub owner: Option<String>,
    pub state: Option<String>,
    pub answer: Option<String>,
    pub answered_by: Option<String>,
    pub answered_on: Option<String>,
    pub ruling: Option<String>,
    pub url: Option<String>,
    pub keys: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AreaView {
    pub slug: String,
    pub title: String,
    pub area: String,
    pub hold_reason: Option<String>,
    pub keys: usize,
    pub covered: usize,
    pub needs_you: usize,
    pub open_points: usize,
    /// Set while the area's session is closed, and then what would need the developer were it
    /// open. `needs_you` and `open_points` are 0 then, and the inbox has nothing from it: an
    /// answer would be refused.
    pub left_open: Option<usize>,
    /// Its questions that the developer has answered and the agent has not written up: they wait
    /// for the agent. Also while the session is closed. None of them is in `open_points`.
    pub answered_points: usize,
    /// Its own questions that no decision settles yet, one that is answered and not written up
    /// too. While the session is closed only the latter: the others are in `left_open`.
    #[serde(skip)]
    pub unsettled: usize,
    /// The project's open questions that hold one of its keys, by ref.
    pub project_questions: Vec<String>,
    /// `unsettled` and `project_questions` together. The one count of
    /// an area's open questions, for its row on the project's page and for its file.
    pub open_questions: usize,
    pub rules: usize,
    pub decisions: usize,
    pub sheets: usize,
    pub coverage: Coverage,
    /// Every live item in the area (requirements, sheets, decisions, rules, patterns) and
    /// how many of them are confirmed: the area's share of the project's confirms.
    pub items: ItemCounts,
    /// Refs (depends, enforces, contributes) from live items in other areas to this area's
    /// sheets and decisions: how much of the rest of the design leans on the design here.
    /// A change here sends that work back, so the project page reviews it first. A
    /// cross-area link to a key is not counted: it says another area satisfies the key.
    pub links_in: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ItemCounts {
    pub total: usize,
    pub confirmed: usize,
    pub requirements: usize,
    pub sheets: usize,
    pub decisions: usize,
    pub rules: usize,
    pub patterns: usize,
}

/// One file the project export would write, rendered now: nothing is written to disk.
#[derive(Debug, Clone, Serialize)]
pub struct PreviewFile {
    pub path: String,
    pub markdown: String,
    /// The live items this file shows, and how many are confirmed. A file showing no
    /// items (rulings, open questions, traceability) counts 0 of 0 and is ready.
    pub items_total: usize,
    pub items_confirmed: usize,
    /// For a file that describes a whole area, or all of them: questions that nothing settles yet.
    pub open_questions: usize,
    /// The same for closed areas: their [`AreaView::left_open`].
    pub left_open: usize,
    /// All items confirmed, no open question, and nothing left open.
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyView {
    pub key: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub area: String,
    pub session: String,
    pub spec_kind: String,
    pub spec_status: SpecStatus,
    pub status: Status,
    pub covered: bool,
    pub text: String,
    pub spec_text: String,
    pub intent: Option<String>,
    pub rulings: Vec<String>,
    pub questions: Vec<String>,
    /// The effective text is the spec's word for word (whitespace aside): nothing to read
    /// against, so it can be confirmed in a batch.
    pub verbatim: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuleView {
    pub alias: Option<String>,
    #[serde(rename = "ref")]
    pub reference: String,
    pub area: String,
    pub session: String,
    pub kind: String,
    pub title: String,
    pub layer: Option<String>,
    pub status: Status,
}

#[derive(Debug, Clone, Serialize)]
pub struct InboxItem {
    pub session: String,
    pub area: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub label: Option<String>,
    pub kind: String,
    pub title: String,
    pub why: String,
    pub blocks: usize,
    #[serde(skip)]
    order: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StaleRef {
    pub from: String,
    pub to: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct NewerRevision {
    pub from: String,
    pub key: String,
    pub pinned: i64,
    pub now: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnruledAmendment {
    pub key: String,
    pub revision: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenButSettled {
    pub key: String,
    pub question: String,
    pub by: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct KeyGap {
    pub key: String,
    pub area: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ProjectCheck {
    pub ok: bool,
    pub unowned_keys: Vec<String>,
    pub gaps: Vec<KeyGap>,
    pub stale_refs: Vec<StaleRef>,
    pub newer_revisions: Vec<NewerRevision>,
    pub unruled_amendments: Vec<UnruledAmendment>,
    pub open_but_settled: Vec<OpenButSettled>,
    pub duplicate_aliases: Vec<String>,
    /// Rulings and answers that an agent brought in: a list to read, no problem.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub brought_in: Vec<BroughtIn>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectView {
    pub project: Project,
    pub keys: KeyCounts,
    pub areas: Vec<AreaView>,
    pub requirements: Vec<KeyView>,
    pub rulings: Vec<Ruling>,
    pub questions: Vec<Question>,
    pub rules: Vec<RuleView>,
    pub inbox: Vec<InboxItem>,
    pub check: ProjectCheck,
    /// How each ruling and each answer came in, by `ruling <ref>` and `question <ref>`: beside the
    /// record and not in it.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub came_in: BTreeMap<String, CameIn>,
}

// ---------------------------------------------------------------------- import file

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportFile {
    #[serde(default)]
    pub requirements: Vec<ImportRequirement>,
    #[serde(default)]
    pub amendments: Vec<ImportAmendment>,
    #[serde(default)]
    pub rules: Vec<ImportRule>,
    #[serde(default)]
    pub decisions: Vec<ImportDecision>,
    #[serde(default)]
    pub sheets: Vec<ImportSheet>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRequirement {
    pub kind: String,
    pub origin: String,
    pub text: String,
    #[serde(default)]
    pub quote: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub spec_kind: Option<String>,
    #[serde(default)]
    pub spec_text: Option<String>,
    #[serde(default)]
    pub held: bool,
    /// Read by intent: how an engineering-flavoured spec sentence is read.
    #[serde(default)]
    pub intent: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportAmendment {
    pub req: String,
    pub text: String,
    pub reason: String,
    #[serde(default)]
    pub ruling: Option<String>,
    /// `spec` when the spec itself changed; otherwise the ruling decides the cause.
    #[serde(default)]
    pub cause: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportOption {
    pub label: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportRule {
    #[serde(default)]
    pub alias: Option<String>,
    pub statement: String,
    pub layer: String,
    #[serde(default)]
    pub mechanism: String,
    #[serde(default)]
    pub prevents: Option<String>,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub rejected: Vec<ImportOption>,
    pub req: Vec<String>,
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub supersedes: Option<String>,
    /// Why it replaces that one. Needed with `supersedes`.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportDecision {
    pub title: String,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
    pub chosen: ImportOption,
    #[serde(default)]
    pub rejected: Vec<ImportOption>,
    pub req: Vec<String>,
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub supersedes: Option<String>,
    /// Why it replaces that one. Needed with `supersedes`.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportSheet {
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub mermaid: String,
    #[serde(default)]
    pub section: Option<String>,
    pub req: Vec<String>,
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub supersedes: Option<String>,
    /// Why it replaces that one. Needed with `supersedes`.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub requirements: Vec<String>,
    pub amendments: Vec<String>,
    pub rules: Vec<String>,
    pub decisions: Vec<String>,
    pub sheets: Vec<String>,
    /// Alias → ref, for every item created with an alias.
    pub aliases: HashMap<String, String>,
    /// New items that would replace one the developer confirmed, which stays in force until
    /// they agree.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<String>,
    /// Requirements that an amendment took back to the confirmed text: the edit that waited is
    /// dropped, and the developer is not asked any more.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<String>,
}

/// `R-3`, `TRM:FR-T07:why it answers` or `area/R-2:why`: split off the reason. A spec key
/// contains colons itself, so the reason is whatever follows the last `:` that is followed
/// by a space or by text that cannot be part of a key.
pub fn split_req(s: &str) -> (String, String) {
    let s = s.trim();
    // A reason is separated by ":" and starts with a space or a lowercase word.
    let bytes: Vec<(usize, char)> = s.char_indices().collect();
    for (i, c) in bytes.iter().rev() {
        if *c == ':' {
            let head = &s[..*i];
            let tail = &s[*i + 1..];
            let looks_like_key_part = tail
                .chars()
                .next()
                .map(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
                .unwrap_or(false)
                && !tail.contains(' ');
            if !looks_like_key_part && !head.is_empty() {
                return (head.trim().to_string(), tail.trim().to_string());
            }
        }
    }
    (s.to_string(), String::new())
}

// ---------------------------------------------------------------- helpers for lib.rs

fn session_project(c: &Connection, sid: i64) -> Result<Option<i64>> {
    Ok(c.ask(
        "SELECT project_id FROM sessions WHERE id = ?1",
        [sid],
        |r| r.get(0),
    )?)
}

pub(crate) fn project_id(c: &Connection, slug: &str) -> Result<i64> {
    c.ask("SELECT id FROM projects WHERE slug = ?1", [slug], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| StoreError::NotFound(format!("project `{slug}`")))
}

/// Sessions searched for a key or alias: the project's, or just this one when it has none.
fn scope_sessions(c: &Connection, sid: i64) -> Result<Vec<i64>> {
    match session_project(c, sid)? {
        Some(p) => Ok(c
            .prepare_cached("SELECT id FROM sessions WHERE project_id = ?1")?
            .query_map([p], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?),
        None => Ok(vec![sid]),
    }
}

fn in_list(ids: &[i64]) -> String {
    ids.iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn attach_area(c: &Connection, slug: &str, a: &NewArea) -> Result<()> {
    let area = a.area.trim();
    if area.is_empty()
        || !area
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
    {
        return Err(StoreError::Invalid(format!(
            "area `{area}` must be lowercase letters, digits and dashes"
        )));
    }
    let pid = project_id(c, a.project.trim())?;
    let taken: Option<String> = c
        .ask(
            "SELECT slug FROM sessions WHERE project_id = ?1 AND area = ?2",
            params![pid, area],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(other) = taken {
        return Err(StoreError::Invalid(format!(
            "area `{area}` already belongs to session `{other}`"
        )));
    }
    c.execute(
        "UPDATE sessions SET project_id = ?2, area = ?3, hold_reason = ?4 WHERE slug = ?1",
        params![
            slug,
            pid,
            area,
            a.hold_reason
                .as_deref()
                .map(str::trim)
                .filter(|h| !h.is_empty())
        ],
    )?;
    Ok(())
}

const SPEC_KINDS: [&str; 5] = ["story", "ac", "fr", "platform", "design_rule"];

pub(crate) fn check_new_key(c: &Connection, sid: i64, key: &str, spec_kind: &str) -> Result<()> {
    let key = key.trim();
    if key.is_empty() {
        return Err(StoreError::Invalid("a spec key cannot be empty".into()));
    }
    if key.contains('/') || ItemRef::parse(key).is_ok() {
        return Err(StoreError::Invalid(format!(
            "`{key}` cannot be a spec key: it reads as a ref"
        )));
    }
    if !SPEC_KINDS.contains(&spec_kind.trim()) {
        return Err(StoreError::Invalid(format!(
            "spec kind `{spec_kind}` is not one of: {}",
            SPEC_KINDS.join(", ")
        )));
    }
    let ids = scope_sessions(c, sid)?;
    let owner: Option<String> = c
        .query_row(
            &format!(
                "SELECT coalesce(s.area, s.slug) FROM requirements r JOIN sessions s ON s.id = r.session_id
                 WHERE r.key = ?1 AND r.session_id IN ({})",
                in_list(&ids)
            ),
            [key],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(owner) = owner {
        return Err(StoreError::Invalid(format!(
            "key {key} already lives in area `{owner}`: a key has one home"
        )));
    }
    Ok(())
}

/// `R-n`, or a spec key held by this session.
pub(crate) fn requirement_num(c: &Connection, sid: i64, reference: &str) -> Result<i64> {
    if let Ok(ItemRef::Requirement(n)) = ItemRef::parse(reference) {
        return Ok(n);
    }
    c.ask(
        "SELECT num FROM requirements WHERE session_id = ?1 AND key = ?2",
        params![sid, reference.trim()],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| StoreError::UnknownRequirement(reference.to_string()))
}

/// The requirement a link names: `(id, session id, revision, withdrawn)`.
pub(crate) fn find_requirement(
    c: &Connection,
    sid: i64,
    reference: &str,
) -> Result<(i64, i64, i64, bool)> {
    let reference = reference.trim();
    let unknown = || StoreError::UnknownRequirement(reference.to_string());
    let row = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Result<Option<(i64, i64, i64, bool)>> {
        Ok(c.query_row(sql, p, |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, Option<String>>(3)?.is_some(),
            ))
        })
        .optional()?)
    };
    if let Ok(ItemRef::Requirement(n)) = ItemRef::parse(reference) {
        return row(
            "SELECT id, session_id, revision, withdrawn_reason FROM requirements WHERE session_id = ?1 AND num = ?2",
            &[&sid, &n],
        )?
        .ok_or_else(unknown);
    }
    let ids = scope_sessions(c, sid)?;
    if let Some((area, rest)) = reference.split_once('/') {
        let Ok(ItemRef::Requirement(n)) = ItemRef::parse(rest) else {
            return Err(unknown());
        };
        return row(
            &format!(
                "SELECT r.id, r.session_id, r.revision, r.withdrawn_reason FROM requirements r JOIN sessions s ON s.id = r.session_id
                 WHERE (s.area = ?1 OR s.slug = ?1) AND r.num = ?2 AND s.id IN ({})",
                in_list(&ids)
            ),
            &[&area, &n],
        )?
        .ok_or_else(unknown);
    }
    row(
        &format!(
            "SELECT id, session_id, revision, withdrawn_reason FROM requirements WHERE key = ?1 AND session_id IN ({})",
            in_list(&ids)
        ),
        &[&reference],
    )?
    .ok_or_else(unknown)
}

pub(crate) fn check_amend_cause(
    c: &Connection,
    sid: i64,
    key: Option<&str>,
    cause: &AmendCause,
) -> Result<(String, Option<String>)> {
    match cause {
        AmendCause::Developer => {
            if let Some(key) = key {
                return Err(StoreError::Invalid(format!(
                    "{key} comes from the spec: vary it with --ruling (a ruling recorded in the project), \
                     or use --cause spec when the spec itself changed. A developer's edit is not a decision"
                )));
            }
            Ok(("developer".into(), None))
        }
        AmendCause::Spec => {
            if key.is_none() {
                return Err(StoreError::Invalid(
                    "--cause spec is for a requirement loaded from a spec (it has a key)".into(),
                ));
            }
            Ok(("spec".into(), None))
        }
        AmendCause::Ruling(r) => {
            let r = r.trim();
            let pid = session_project(c, sid)?.ok_or_else(|| {
                StoreError::Invalid("a ruling needs the session to be part of a project".into())
            })?;
            let exists = c
                .ask(
                    "SELECT 1 FROM rulings WHERE project_id = ?1 AND ref = ?2",
                    params![pid, r],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if !exists {
                return Err(StoreError::Invalid(format!(
                    "ruling {r} is not recorded in this project: add it with `ruling add` first"
                )));
            }
            Ok(("ruling".into(), Some(r.to_string())))
        }
    }
}

const KINDS: [&str; 3] = ["design", "rule", "pattern"];
const LAYERS: [&str; 6] = ["database", "guard", "policy", "outbox", "job", "derived"];

pub(crate) fn check_meta(m: &DecisionMeta) -> Result<()> {
    let kind = m.kind.as_deref().unwrap_or("design");
    if !KINDS.contains(&kind) {
        return Err(StoreError::Invalid(format!(
            "decision kind `{kind}` is not one of: {}",
            KINDS.join(", ")
        )));
    }
    if kind == "rule" {
        let layer = m.layer.as_deref().unwrap_or("").trim();
        if !LAYERS.contains(&layer) {
            return Err(StoreError::Invalid(format!(
                "a rule needs --layer, one of: {}",
                LAYERS.join(", ")
            )));
        }
    }
    Ok(())
}

pub(crate) fn write_meta(c: &Connection, id: i64, m: &DecisionMeta) -> Result<()> {
    let t = |v: &Option<String>| -> Option<String> {
        v.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    c.execute(
        "UPDATE decisions SET kind = ?2, alias = ?3, layer = ?4, mechanism = ?5, prevents = ?6, repo = ?7 WHERE id = ?1",
        params![
            id,
            m.kind.as_deref().unwrap_or("design"),
            t(&m.alias),
            t(&m.layer),
            t(&m.mechanism),
            t(&m.prevents),
            t(&m.repo)
        ],
    )?;
    Ok(())
}

/// An alias is unique among the live items of a project. `except` are the
/// items being replaced, which may hand their alias on. While a replacement waits for the
/// developer, the item in force and the new one both have it.
pub(crate) fn check_alias(c: &Connection, sid: i64, alias: &str, except: &[i64]) -> Result<()> {
    let alias = alias.trim();
    if alias.is_empty() {
        return Ok(());
    }
    if alias.contains('/') || alias.contains(' ') {
        return Err(StoreError::Invalid(format!(
            "alias `{alias}` cannot contain a slash or a space"
        )));
    }
    let ids = in_list(&scope_sessions(c, sid)?);
    let holders = |table: &str| -> Result<Vec<i64>> {
        let mut stmt = c.prepare_cached(&format!("SELECT id FROM {table} WHERE alias = ?1 AND superseded_by IS NULL AND withdrawn_reason IS NULL AND session_id IN ({ids})"))?;
        let found = stmt.query_map([alias], |r| r.get(0))?;
        Ok(found.collect::<std::result::Result<_, _>>()?)
    };
    let (decisions, sheets) = (holders("decisions")?, holders("sheets")?);
    // The ids of the two tables overlap: what is replaced is all of one kind.
    let free = |held: &[i64]| held.iter().all(|id| except.contains(id));
    if (decisions.is_empty() && free(&sheets)) || (sheets.is_empty() && free(&decisions)) {
        return Ok(());
    }
    Err(StoreError::Invalid(format!(
        "alias {alias} is already used by a live item in this project"
    )))
}

const ROLES: [&str; 3] = ["depends", "enforces", "contributes"];

/// Resolve ref targets: an alias (the holder in force first, before one that waits to replace it) or `area/D-n` / `area/S-n`.
pub(crate) fn resolve_refs(
    c: &Connection,
    sid: i64,
    refs: &[NewRef],
) -> Result<Vec<(String, i64, String)>> {
    let ids = in_list(&scope_sessions(c, sid)?);
    let mut out: Vec<(String, i64, String)> = Vec::new();
    for r in refs {
        let role = r.role.trim();
        if !ROLES.contains(&role) {
            return Err(StoreError::Invalid(format!(
                "ref role `{role}` is not one of: {}",
                ROLES.join(", ")
            )));
        }
        let to = r.to.trim();
        let by_alias = || -> Result<Option<(String, i64)>> {
            let pick = |table: &str| -> Result<Option<i64>> {
                let proposed = crate::changes::proposed_ids(table.trim_end_matches('s'));
                Ok(c.query_row(
                    &format!("SELECT id FROM {table} WHERE alias = ?1 AND session_id IN ({ids})
                              ORDER BY (superseded_by IS NULL AND withdrawn_reason IS NULL) DESC, id IN ({proposed}), id DESC LIMIT 1"),
                    [to],
                    |row| row.get(0),
                )
                .optional()?)
            };
            Ok(match (pick("decisions")?, pick("sheets")?) {
                (Some(d), _) => Some(("decision".into(), d)),
                (None, Some(s)) => Some(("sheet".into(), s)),
                _ => None,
            })
        };
        let found: Option<(String, i64)> = if let Some((area, rest)) = to.split_once('/') {
            let (table, kind) = match ItemRef::parse(rest)? {
                ItemRef::Decision(_) => ("decisions", "decision"),
                ItemRef::Sheet(_) => ("sheets", "sheet"),
                ItemRef::Requirement(_) => {
                    return Err(StoreError::Invalid(format!(
                        "{to}: a ref points at a sheet or decision; link requirements with --req"
                    )))
                }
            };
            let num = match ItemRef::parse(rest)? {
                ItemRef::Decision(n) | ItemRef::Sheet(n) | ItemRef::Requirement(n) => n,
            };
            c.query_row(
                &format!("SELECT x.id FROM {table} x JOIN sessions s ON s.id = x.session_id WHERE (s.area = ?1 OR s.slug = ?1) AND x.num = ?2 AND s.id IN ({ids})"),
                params![area, num],
                |row| row.get(0),
            )
            .optional()?
            .map(|id| (kind.to_string(), id))
        } else if let Ok(item) = ItemRef::parse(to) {
            let (table, kind, num) = match item {
                ItemRef::Decision(n) => ("decisions", "decision", n),
                ItemRef::Sheet(n) => ("sheets", "sheet", n),
                ItemRef::Requirement(_) => {
                    return Err(StoreError::Invalid(format!(
                        "{to}: a ref points at a sheet or decision; link requirements with --req"
                    )))
                }
            };
            // A text shaped like D-n / S-n may also be an alias (pack ids are). The alias
            // wins; when it names a different item from this session's own number, the
            // text is ambiguous and must be written as area/D-n.
            let local: Option<(String, i64)> = c
                .query_row(
                    &format!("SELECT id FROM {table} WHERE session_id = ?1 AND num = ?2"),
                    params![sid, num],
                    |row| row.get(0),
                )
                .optional()?
                .map(|id| (kind.to_string(), id));
            match (by_alias()?, local) {
                (Some(a), Some(l)) if a != l => {
                    return Err(StoreError::Invalid(format!(
                        "{to} is ambiguous: it is an alias and also this session's own {to}; write area/{to} for the session item"
                    )))
                }
                (Some(a), _) => Some(a),
                (None, l) => l,
            }
        } else {
            by_alias()?
        };
        let (kind, id) = found.ok_or_else(|| StoreError::NotFound(format!("ref target {to}")))?;
        if out.iter().any(|(k, i, _)| *k == kind && *i == id) {
            return Err(StoreError::Invalid(format!("{to} is listed twice")));
        }
        out.push((kind, id, role.to_string()));
    }
    Ok(out)
}

pub(crate) fn insert_refs(
    c: &Connection,
    from_kind: &str,
    from_id: i64,
    targets: &[(String, i64, String)],
    at: &str,
) -> Result<()> {
    for (kind, id, role) in targets {
        if kind == from_kind && *id == from_id {
            return Err(StoreError::Invalid("an item cannot refer to itself".into()));
        }
        c.execute(
            "INSERT INTO refs (from_kind, from_id, to_kind, to_id, role, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![from_kind, from_id, kind, id, role, at],
        )?;
    }
    Ok(())
}

/// Keys named by a question still in draft or raised, in this session's project.
pub(crate) fn open_question_keys(c: &Connection, sid: i64) -> Result<HashSet<String>> {
    let Some(pid) = session_project(c, sid)? else {
        return Ok(HashSet::new());
    };
    let rows: Vec<String> = c
        .prepare_cached(
            "SELECT keys FROM questions WHERE project_id = ?1 AND state IN ('draft', 'raised')",
        )?
        .query_map([pid], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(rows.iter().flat_map(|k| keys_of(k)).collect())
}

pub(crate) fn requirement_hash_with(
    kind: RequirementKind,
    text: &str,
    revision: i64,
    intent: Option<&str>,
) -> String {
    match intent {
        None => crate::requirement_hash(kind, text, revision),
        Some(i) => hash_fields(&[
            "requirement",
            kind.as_str(),
            text,
            &revision.to_string(),
            "intent",
            i,
        ]),
    }
}

/// Fold project-mode fields into an item's hash. When none is set the hash is the one a v7
/// store computed, so migrating changes no item's status.
pub(crate) fn extend_hash(base: String, fields: &[&str], refs: &[ItemLink]) -> String {
    if fields.iter().all(|f| f.is_empty()) && refs.is_empty() {
        return base;
    }
    let mut r: Vec<String> = refs
        .iter()
        .map(|x| format!("{}:{}", x.to, x.role))
        .collect();
    r.sort();
    let joined = r.join(";");
    let mut all: Vec<&str> = vec!["v8", base.as_str()];
    all.extend_from_slice(fields);
    all.push(&joined);
    hash_fields(&all)
}

/// Refs out of this session's sheets and decisions, keyed by (kind, id).
pub(crate) fn item_refs(c: &Connection, sid: i64) -> Result<HashMap<(String, i64), Vec<ItemLink>>> {
    let mut stmt = c.prepare_cached(
        "SELECT r.from_kind, r.from_id, r.role, r.to_kind,
                coalesce(s.area, s.slug), x.num, x.alias, x.title, x.superseded_by, x.withdrawn_reason, r.to_id
         FROM refs r
         JOIN (SELECT 'decision' AS k, id, session_id, num, alias, title, superseded_by, withdrawn_reason FROM decisions
               UNION ALL
               SELECT 'sheet', id, session_id, num, alias, title, superseded_by, withdrawn_reason FROM sheets) x
           ON x.k = r.to_kind AND x.id = r.to_id
         JOIN sessions s ON s.id = x.session_id
         WHERE (r.from_kind = 'decision' AND r.from_id IN (SELECT id FROM decisions WHERE session_id = ?1))
            OR (r.from_kind = 'sheet' AND r.from_id IN (SELECT id FROM sheets WHERE session_id = ?1))
         ORDER BY r.id",
    )?;
    let rows = stmt.query_map([sid], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, Option<i64>>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, i64>(10)?,
        ))
    })?;
    let rows: Vec<_> = rows.collect::<std::result::Result<_, _>>()?;
    // Targets each item refers to, so a ref to a superseded item is not stale when the
    // same item also refers to that item's successor (refs are append-only).
    let mut targets: HashMap<(String, i64), HashSet<(String, i64)>> = HashMap::new();
    for (fk, fid, _, tk, _, _, _, _, _, _, tid) in &rows {
        targets
            .entry((fk.clone(), *fid))
            .or_default()
            .insert((tk.clone(), *tid));
    }
    let successor_named = |fk: &str, fid: i64, tk: &str, first: i64| -> Result<bool> {
        let table = if tk == "decision" {
            "decisions"
        } else {
            "sheets"
        };
        let mut next = Some(first);
        let mut hops = 0;
        while let Some(id) = next {
            if targets
                .get(&(fk.to_string(), fid))
                .is_some_and(|t| t.contains(&(tk.to_string(), id)))
            {
                return Ok(true);
            }
            hops += 1;
            if hops > 50 {
                break;
            }
            next = c
                .query_row(
                    &format!("SELECT superseded_by FROM {table} WHERE id = ?1"),
                    [id],
                    |r| r.get::<_, Option<i64>>(0),
                )
                .optional()?
                .flatten();
        }
        Ok(false)
    };
    let mut out: HashMap<(String, i64), Vec<ItemLink>> = HashMap::new();
    for (fk, fid, role, tk, area, num, alias, title, sup, wd, _) in rows {
        let refreshed = match sup {
            Some(next) if wd.is_none() => successor_named(&fk, fid, &tk, next)?,
            _ => false,
        };
        let item = if tk == "decision" {
            ItemRef::Decision(num)
        } else {
            ItemRef::Sheet(num)
        };
        out.entry((fk, fid)).or_default().push(ItemLink {
            to: format!("{area}/{item}"),
            to_alias: alias,
            to_title: title,
            role,
            stale: if wd.is_some() {
                Some("withdrawn".into())
            } else if sup.is_some() && !refreshed {
                Some("superseded".into())
            } else {
                None
            },
        });
    }
    Ok(out)
}

/// Keys a ruling or question names, stored as a JSON array: a spec key may hold spaces,
/// e.g. `TRM:FR-003 (Night line)`.
fn keys_of(s: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(s).unwrap_or_else(|_| {
        // Anything not written as an array: one key per whitespace-separated word.
        s.split_whitespace().map(str::to_string).collect()
    })
}

fn keys_text(keys: &[String]) -> String {
    let k: Vec<&str> = keys
        .iter()
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
        .collect();
    serde_json::to_string(&k).unwrap_or_else(|_| "[]".into())
}

fn opt(s: Option<String>) -> Option<String> {
    s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

// -------------------------------------------------------------------------- Store

impl Store {
    pub fn create_project(
        &mut self,
        slug: &str,
        title: &str,
        spec_ref: &str,
        scope: &str,
    ) -> Result<Project> {
        let slug = slug.trim();
        if slug.is_empty()
            || slug.len() > 64
            || !slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(StoreError::Invalid(format!(
                "project slug `{slug}` must be 1-64 lowercase letters, digits and dashes"
            )));
        }
        if title.trim().is_empty() {
            return Err(StoreError::Invalid("a project needs a title".into()));
        }
        self.conn
            .execute(
                "INSERT INTO projects (slug, title, spec_ref, scope, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![slug, title.trim(), spec_ref.trim(), scope.trim(), now()],
            )
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _)
                    if f.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    StoreError::Invalid(format!("project `{slug}` already exists"))
                }
                other => other.into(),
            })?;
        self.project(slug)
    }

    pub fn project(&self, slug: &str) -> Result<Project> {
        self.conn
            .ask(
                "SELECT slug, title, spec_ref, scope, created_at FROM projects WHERE slug = ?1",
                [slug],
                |r| {
                    Ok(Project {
                        slug: r.get(0)?,
                        title: r.get(1)?,
                        spec_ref: r.get(2)?,
                        scope: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("project `{slug}`")))
    }

    pub fn list_projects(&self) -> Result<Vec<ProjectSummary>> {
        let slugs: Vec<String> = self
            .conn
            .prepare_cached("SELECT slug FROM projects ORDER BY id")?
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        slugs
            .iter()
            .map(|s| {
                let v = self.project_view(s)?;
                Ok(ProjectSummary {
                    slug: v.project.slug,
                    title: v.project.title,
                    areas: v.areas.len(),
                    needs_you: v.areas.iter().map(|a| a.needs_you).sum(),
                    left_open: v.areas.iter().filter_map(|a| a.left_open).sum(),
                    keys: v.keys,
                })
            })
            .collect()
    }

    fn area_slugs(&self, project: &str) -> Result<Vec<String>> {
        let pid = project_id(&self.conn, project)?;
        Ok(self
            .conn
            .prepare_cached("SELECT slug FROM sessions WHERE project_id = ?1 ORDER BY id")?
            .query_map([pid], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }

    // ------------------------------------------------------------------ registers

    /// An agent brings a ruling in. It needs a source, and is marked as brought in by an agent.
    pub fn add_ruling(&mut self, project: &str, r: Ruling) -> Result<Ruling> {
        self.record_ruling(project, r, By::Agent)
    }

    fn record_ruling(&mut self, project: &str, r: Ruling, by: By) -> Result<Ruling> {
        self.whole(|s| {
        let pid = project_id(&s.conn, project)?;
        let reference = r.reference.trim();
        if reference.is_empty() {
            return Err(StoreError::Invalid("a ruling needs a ref".into()));
        }
        if by == By::Agent {
            came_in::check_source(reference, r.url.as_deref())?;
        }
        s.conn
            .execute(
                "INSERT INTO rulings (project_id, ref, who, decided_on, quote, url, keys, source, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    pid,
                    reference,
                    r.who.trim(),
                    r.decided_on.trim(),
                    r.quote.trim(),
                    opt(r.url.clone()),
                    keys_text(&r.keys),
                    r.source.trim(),
                    now()
                ],
            )
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _)
                    if f.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    StoreError::Invalid(format!("ruling {reference} is already recorded"))
                }
                other => other.into(),
            })?;
        s.note_came_in(Kind::Ruling, s.conn.last_insert_rowid(), by)?;
        Ok(r)
        })
    }

    pub fn rulings(&self, project: &str) -> Result<Vec<Ruling>> {
        let pid = project_id(&self.conn, project)?;
        let mut stmt = self.conn.prepare_cached(
            "SELECT ref, who, decided_on, quote, url, keys, source FROM rulings WHERE project_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([pid], |r| {
            Ok(Ruling {
                reference: r.get(0)?,
                who: r.get(1)?,
                decided_on: r.get(2)?,
                quote: r.get(3)?,
                url: r.get(4)?,
                keys: keys_of(&r.get::<_, String>(5)?),
                source: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn add_question(&mut self, project: &str, q: Question) -> Result<Question> {
        // Said first, as before.
        project_id(&self.conn, project)?;
        check_state(&q.state)?;
        let reference = q.reference.trim().to_string();
        if reference.is_empty() {
            return Err(StoreError::Invalid("a question needs a ref".into()));
        }
        let at = now();
        self.whole(|s| {
        let pid = project_id(&s.conn, project)?;
        s.conn
            .execute(
                "INSERT INTO questions (project_id, ref, question, owner, state, answer, answered_by, answered_on, ruling, url, keys, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
                params![
                    pid,
                    reference,
                    q.question.trim(),
                    q.owner.trim(),
                    q.state,
                    opt(q.answer.clone()),
                    opt(q.answered_by.clone()),
                    opt(q.answered_on.clone()),
                    opt(q.ruling.clone()),
                    opt(q.url.clone()),
                    keys_text(&q.keys),
                    at
                ],
            )
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _)
                    if f.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    StoreError::Invalid(format!(
                        "question {reference} is already recorded: change it with `question set`"
                    ))
                }
                other => other.into(),
            })?;
        let id = s.conn.last_insert_rowid();
        let q = s.question(project, &reference)?;
        if came_in::is_answered(&q) {
            s.note_came_in(Kind::Question, id, By::Agent)?;
        }
        Ok(q)
        })
    }

    /// An agent changes a question. An answer that it gives or changes is marked as brought in by
    /// an agent. While the answer is the one that the user gave on the page, the question stays as
    /// they read it: its words and its keys, which [`Store::answer_question`] compares too.
    pub fn set_question(
        &mut self,
        project: &str,
        reference: &str,
        u: QuestionUpdate,
    ) -> Result<Question> {
        self.whole(|s| {
            let was = s.question(project, reference)?;
            let reworded = u.question.as_ref().is_some_and(|q| *q != was.question)
                || u.keys.as_ref().is_some_and(|k| keys_text(k) != keys_text(&was.keys));
            if reworded && s.answered_on_the_page(project, &was)? {
                return Err(StoreError::Invalid(format!(
                    "the user answered question {} on the page, so its words and keys stay as they read them. \
                     Nothing was changed. Ask the new wording as a question of its own: `question add` with a new ref",
                    was.reference
                )));
            }
            s.change_question(project, reference, u, By::Agent)
        })
    }

    fn change_question(
        &mut self,
        project: &str,
        reference: &str,
        u: QuestionUpdate,
        by: By,
    ) -> Result<Question> {
        self.whole(|s| {
        let pid = project_id(&s.conn, project)?;
        if let Some(state) = &u.state {
            check_state(state)?;
        }
        let was = s.question(project, reference)?;
        s.conn.execute(
            "UPDATE questions SET
                question = coalesce(?3, question), owner = coalesce(?4, owner), state = coalesce(?5, state),
                answer = coalesce(?6, answer), answered_by = coalesce(?7, answered_by),
                answered_on = coalesce(?8, answered_on), ruling = coalesce(?9, ruling),
                url = coalesce(?10, url), keys = coalesce(?11, keys), updated_at = ?12
             WHERE project_id = ?1 AND ref = ?2",
            params![
                pid,
                reference.trim(),
                u.question,
                u.owner,
                u.state,
                u.answer,
                u.answered_by,
                u.answered_on,
                u.ruling,
                u.url,
                u.keys.map(|k| keys_text(&k)),
                now()
            ],
        )?;
        let is = s.question(project, reference)?;
        if came_in::answer_differs(&was, &is) {
            let id = s.conn.ask(
                "SELECT id FROM questions WHERE project_id = ?1 AND ref = ?2",
                params![pid, is.reference],
                |r| r.get(0),
            )?;
            s.note_came_in(Kind::Question, id, by)?;
        }
        Ok(is)
        })
    }

    /// The developer answers a question from the dashboard. The answer is recorded on the
    /// question and as a ruling with the same ref and keys, so the area agents can cite it
    /// when they vary a key. Refused for a question already answered or withdrawn, and, when
    /// `read` says what the developer was shown, for one whose words or keys changed since.
    pub fn answer_question(
        &mut self,
        project: &str,
        reference: &str,
        answer: &str,
        by: &str,
        read: Option<(&str, &[String])>,
    ) -> Result<(Question, Ruling)> {
        let answer = answer.trim();
        if answer.is_empty() {
            return Err(StoreError::Invalid("an answer needs some text".into()));
        }
        let today = now().chars().take(10).collect::<String>();
        // Both or neither.
        self.whole(|s| {
            let q = s.question(project, reference)?;
            if !q.is_open() {
                return Err(StoreError::Invalid(format!(
                    "question {} is {}: only a draft or raised question takes an answer",
                    q.reference, q.state
                )));
            }
            if read.is_some_and(|(words, keys)| words != q.question || keys != q.keys) {
                return Err(StoreError::Changed(q.reference));
            }
            let ruling = s.record_ruling(
                project,
                Ruling {
                    reference: q.reference.clone(),
                    who: by.to_string(),
                    decided_on: today.clone(),
                    quote: answer.to_string(),
                    url: q.url.clone(),
                    keys: q.keys.clone(),
                    source: "answered in the dashboard".into(),
                },
                By::Page,
            )?;
            let q = s.change_question(
                project,
                &q.reference,
                QuestionUpdate {
                    state: Some("answered".into()),
                    answer: Some(answer.to_string()),
                    answered_by: Some(by.to_string()),
                    answered_on: Some(today),
                    ruling: Some(ruling.reference.clone()),
                    ..Default::default()
                },
                By::Page,
            )?;
            Ok((q, ruling))
        })
    }

    /// The developer raises a question from the dashboard, as a draft for its owner. The
    /// ref is the first area's `AREA-Qn` with the next free n, as the area agents write
    /// them.
    pub fn raise_question(
        &mut self,
        project: &str,
        area: &str,
        question: &str,
        owner: &str,
        keys: Vec<String>,
    ) -> Result<Question> {
        let question = question.trim();
        if question.is_empty() {
            return Err(StoreError::Invalid("a question needs some text".into()));
        }
        // The area must be one of the project's, or the ref would be "-Q1" or a typo's.
        let area = area.trim();
        let mut areas = Vec::new();
        let mut known_keys = HashSet::new();
        for s in self.area_slugs(project)? {
            let p = self.package(&s)?;
            areas.push(p.session.area.clone().unwrap_or(p.session.slug.clone()));
            known_keys.extend(p.requirements.iter().filter_map(|r| r.key.clone()));
        }
        if !areas.iter().any(|a| a == area) {
            return Err(StoreError::Invalid(format!(
                "no area {area:?} in project {project}: one of {}",
                areas.join(", ")
            )));
        }
        // A key it holds open must be a spec key here: an answer copies the keys into a ruling.
        let keys: Vec<String> = keys
            .iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect();
        if let Some(k) = keys.iter().find(|k| !known_keys.contains(*k)) {
            return Err(StoreError::Invalid(format!(
                "no key {k} in project {project}"
            )));
        }
        let prefix = format!("{}-Q", area.to_uppercase().replace(' ', "-"));
        let next = self
            .questions(project)?
            .iter()
            .filter_map(|q| q.reference.strip_prefix(&prefix)?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            + 1;
        self.add_question(
            project,
            Question {
                reference: format!("{prefix}{next}"),
                question: question.to_string(),
                owner: owner.trim().to_string(),
                state: "draft".into(),
                answer: None,
                answered_by: None,
                answered_on: None,
                ruling: None,
                url: None,
                keys,
            },
        )
    }

    pub fn question(&self, project: &str, reference: &str) -> Result<Question> {
        self.questions(project)?
            .into_iter()
            .find(|q| q.reference == reference.trim())
            .ok_or_else(|| StoreError::NotFound(format!("question {reference}")))
    }

    pub fn questions(&self, project: &str) -> Result<Vec<Question>> {
        let pid = project_id(&self.conn, project)?;
        let mut stmt = self.conn.prepare_cached(
            "SELECT ref, question, owner, state, answer, answered_by, answered_on, ruling, url, keys
             FROM questions WHERE project_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map([pid], |r| {
            Ok(Question {
                reference: r.get(0)?,
                question: r.get(1)?,
                owner: r.get(2)?,
                state: r.get(3)?,
                answer: r.get(4)?,
                answered_by: r.get(5)?,
                answered_on: r.get(6)?,
                ruling: r.get(7)?,
                url: r.get(8)?,
                keys: keys_of(&r.get::<_, String>(9)?),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Read by intent: the one line saying how an engineering-flavoured spec sentence is
    /// read. Part of the requirement's hash, so the developer confirms it, and on a confirmed
    /// requirement it waits until they agree ([`Store::edit_waits`]).
    pub fn set_intent(&mut self, slug: &str, reference: &str, intent: &str) -> Result<()> {
        self.whole(|s| {
            let sid = s.session_id(slug)?;
            let num = requirement_num(&s.conn, sid, reference)?;
            let held = s.holds(slug, ItemRef::Requirement(num))?;
            s.set_intent_now(slug, reference, intent, held)
        })
    }

    /// `held`: ask the developer instead.
    pub(crate) fn set_intent_now(
        &mut self,
        slug: &str,
        reference: &str,
        intent: &str,
        held: bool,
    ) -> Result<()> {
        self.ensure_open(slug)?;
        let tx = begin(&mut self.conn)?;
        let sid = crate::session_id(&tx, slug)?;
        let num = requirement_num(&tx, sid, reference)?;
        let (id, revision, was): (i64, i64, Option<String>) = tx
            .ask(
                "SELECT id, revision, intent FROM requirements WHERE session_id = ?1 AND num = ?2 AND withdrawn_reason IS NULL",
                params![sid, num],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("live requirement {reference}")))?;
        if held {
            let edit = crate::changes::Edit {
                intent: Some(intent.trim().into()),
                ..Default::default()
            };
            crate::changes::hold(&tx, "requirement", id, reference, edit)?;
            return tx.commit();
        }
        // Also the first time: then it was read as written.
        let was = was.unwrap_or_default();
        if was.trim() != intent.trim() {
            let said = serde_json::json!({ "intent": was });
            crate::changes::keep_earlier(&tx, "requirement", id, revision, said)?;
        }
        tx.execute(
            "UPDATE requirements SET intent = ?2 WHERE id = ?1",
            params![id, intent.trim()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// One more ref from a sheet or decision. Append-only, like links. On a confirmed item it
    /// waits until the developer agrees ([`Store::edit_waits`]).
    pub fn add_ref(&mut self, slug: &str, from: &str, to: &str, role: &str) -> Result<()> {
        self.whole(|s| s.add_ref_in_tx(slug, from, to, role))
    }

    fn add_ref_in_tx(&mut self, slug: &str, from: &str, to: &str, role: &str) -> Result<()> {
        let sid = self.session_id(slug)?;
        let item = ItemRef::parse(from)?;
        let (kind, table) = match item {
            ItemRef::Sheet(_) => ("sheet", "sheets"),
            ItemRef::Decision(_) => ("decision", "decisions"),
            ItemRef::Requirement(_) => {
                return Err(StoreError::Invalid(
                    "refs go from a sheet or decision".into(),
                ))
            }
        };
        let held = self.holds(slug, item)?;
        let tx = begin(&mut self.conn)?;
        let id = crate::live_target_pub(&tx, sid, from, table)?;
        let targets = resolve_refs(
            &tx,
            sid,
            &[NewRef {
                to: to.to_string(),
                role: role.to_string(),
            }],
        )?;
        if held {
            let refs = targets.into_iter();
            let edit = crate::changes::Edit {
                refs: refs
                    .map(|(kind, id, role)| crate::changes::RefTo { kind, id, role })
                    .collect(),
                ..Default::default()
            };
            crate::changes::hold(&tx, kind, id, from, edit)?;
            return tx.commit();
        }
        insert_refs(&tx, kind, id, &targets, &now()).map_err(|e| match e {
            StoreError::Sql(rusqlite::Error::SqliteFailure(f, _))
                if f.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                StoreError::Invalid(format!("{from} already refers to {to}"))
            }
            other => other,
        })?;
        tx.commit()?;
        Ok(())
    }

    // --------------------------------------------------------------------- import

    /// Add many items to one session in one transaction: all of them or none.
    pub fn import(&mut self, slug: &str, file: ImportFile) -> Result<ImportReport> {
        self.ensure_open(slug)?;
        self.whole(|s| s.import_in_tx(slug, file))
    }

    fn import_in_tx(&mut self, slug: &str, f: ImportFile) -> Result<ImportReport> {
        let mut rep = ImportReport::default();
        let links = |reqs: &[String]| -> Vec<NewLink> {
            reqs.iter()
                .map(|r| {
                    let (requirement, rationale) = split_req(r);
                    NewLink {
                        requirement,
                        role: Role::Satisfies,
                        rationale,
                    }
                })
                .collect()
        };
        let refs = |deps: &[String]| -> Vec<NewRef> {
            deps.iter()
                .map(|d| NewRef {
                    to: d.clone(),
                    role: "depends".into(),
                })
                .collect()
        };
        let rejected = |opts: &[ImportOption]| -> Vec<NewOption> {
            opts.iter()
                .map(|o| NewOption {
                    label: o.label.clone(),
                    summary: o.summary.clone(),
                    rejected_reason: o.reason.clone(),
                })
                .collect()
        };
        for (i, r) in f.requirements.iter().enumerate() {
            let at = |e: StoreError| StoreError::Invalid(format!("requirements[{i}]: {e}"));
            let spec = r.key.as_ref().map(|k| NewSpec {
                key: k.clone(),
                spec_kind: r.spec_kind.clone().unwrap_or_default(),
                spec_text: r.spec_text.clone(),
                held: r.held,
            });
            let reference = self
                .add_requirement(
                    slug,
                    NewRequirement {
                        kind: r.kind.parse().map_err(at)?,
                        origin: r.origin.parse().map_err(at)?,
                        source_quote: r.quote.clone(),
                        text: r.text.clone(),
                        spec,
                    },
                )
                .map_err(at)?;
            if let Some(intent) = r.intent.as_deref().filter(|i| !i.trim().is_empty()) {
                self.set_intent(slug, &reference, intent).map_err(at)?;
            }
            rep.requirements.push(r.key.clone().unwrap_or(reference));
        }
        let mut held = Vec::new();
        for (i, a) in f.amendments.iter().enumerate() {
            let at = |e: StoreError| StoreError::Invalid(format!("amendments[{i}]: {e}"));
            let cause = match (a.cause.as_deref(), &a.ruling) {
                (Some("spec"), _) => AmendCause::Spec,
                (_, Some(r)) => AmendCause::Ruling(r.clone()),
                (Some("developer") | None, None) => AmendCause::Developer,
                (Some(other), None) => {
                    return Err(at(StoreError::Invalid(format!(
                        "cause `{other}` is not one of: spec, developer (or give a ruling)"
                    ))))
                }
            };
            let amend =
                |s: &mut Store| s.amend_requirement_as(slug, &a.req, &a.text, &a.reason, cause);
            let waits = format!("the edit of {} waits for the developer", a.req);
            let edited = self.edit(slug, &a.req, amend).map_err(at)?;
            if !matches!(edited, Edited::Made(_)) {
                // One file can amend a requirement more than once: say how it ended.
                held.retain(|w| *w != waits);
                rep.dropped.retain(|r| *r != a.req);
            }
            match edited {
                Edited::Waits => held.push(waits),
                Edited::Dropped => rep.dropped.push(a.req.clone()),
                Edited::Made(rev) => rep.amendments.push(format!("{}@{rev}", a.req)),
            }
        }
        for (i, r) in f.rules.iter().enumerate() {
            let at = |e: StoreError| StoreError::Invalid(format!("rules[{i}]: {e}"));
            let reference = self
                .add_decision(
                    slug,
                    NewDecision {
                        title: r.statement.clone(),
                        context: r.context.clone(),
                        chosen: NewOption {
                            label: r.layer.clone(),
                            summary: r.mechanism.clone(),
                            rejected_reason: None,
                        },
                        rejected: rejected(&r.rejected),
                        links: links(&r.req),
                        supersedes: Replacing::given(r.supersedes.clone(), r.reason.clone())
                            .map_err(at)?,
                        meta: DecisionMeta {
                            kind: Some("rule".into()),
                            alias: r.alias.clone(),
                            layer: Some(r.layer.clone()),
                            mechanism: Some(r.mechanism.clone()),
                            prevents: r.prevents.clone(),
                            repo: None,
                        },
                        refs: refs(&r.depends),
                    },
                )
                .map_err(at)?;
            if let Some(a) = &r.alias {
                rep.aliases.insert(a.clone(), reference.clone());
            }
            rep.rules.push(reference);
        }
        for (i, d) in f.decisions.iter().enumerate() {
            let at = |e: StoreError| StoreError::Invalid(format!("decisions[{i}]: {e}"));
            let reference = self
                .add_decision(
                    slug,
                    NewDecision {
                        title: d.title.clone(),
                        context: d.context.clone(),
                        chosen: NewOption {
                            label: d.chosen.label.clone(),
                            summary: d.chosen.summary.clone(),
                            rejected_reason: None,
                        },
                        rejected: rejected(&d.rejected),
                        links: links(&d.req),
                        supersedes: Replacing::given(d.supersedes.clone(), d.reason.clone())
                            .map_err(at)?,
                        meta: DecisionMeta {
                            kind: d.kind.clone(),
                            alias: d.alias.clone(),
                            repo: d.repo.clone(),
                            ..Default::default()
                        },
                        refs: refs(&d.depends),
                    },
                )
                .map_err(at)?;
            if let Some(a) = &d.alias {
                rep.aliases.insert(a.clone(), reference.clone());
            }
            rep.decisions.push(reference);
        }
        for (i, s) in f.sheets.iter().enumerate() {
            let at = |e: StoreError| StoreError::Invalid(format!("sheets[{i}]: {e}"));
            let reference = self
                .add_sheet(
                    slug,
                    NewSheet {
                        kind: s.kind.parse().map_err(at)?,
                        title: s.title.clone(),
                        body: s.body.clone(),
                        mermaid: s.mermaid.clone(),
                        author: Author::Agent,
                        links: links(&s.req),
                        supersedes: Replacing::given(s.supersedes.clone(), s.reason.clone())
                            .map_err(at)?,
                        alias: s.alias.clone(),
                        refs: refs(&s.depends),
                    },
                )
                .map_err(at)?;
            if let Some(section) = &s.section {
                self.set_sheet_section(slug, &reference, section)
                    .map_err(at)?;
            }
            if let Some(a) = &s.alias {
                rep.aliases.insert(a.clone(), reference.clone());
            }
            rep.sheets.push(reference);
        }
        let new = |r: &String| {
            [&rep.rules, &rep.decisions, &rep.sheets]
                .iter()
                .any(|l| l.contains(r))
        };
        rep.waits = self
            .package(slug)?
            .waiting_changes()
            .into_iter()
            .filter_map(|(old, _, w)| Some((old, w.by.as_ref()?)))
            .filter(|(_, by)| new(by))
            .map(|(old, by)| format!("{by} waits to replace {old}"))
            .chain(held)
            .collect();
        Ok(rep)
    }

    // ----------------------------------------------------------------------- view

    pub fn project_view(&self, slug: &str) -> Result<ProjectView> {
        Ok(self.project_view_and_packages(slug)?.0)
    }

    /// The view, and the area packages it was built from, so a caller that renders from both
    /// (the preview) loads each package once.
    fn project_view_and_packages(&self, slug: &str) -> Result<(ProjectView, Vec<Package>)> {
        let project = self.project(slug)?;
        let rulings = self.rulings(slug)?;
        let questions = self.questions(slug)?;
        let mut packages = Vec::new();
        for s in self.area_slugs(slug)? {
            let p = self.package(&s)?;
            let d = self.desk_of(&p)?;
            packages.push((p, d));
        }

        // How many items in the project lean on each requirement or decision.
        let mut leaning: HashMap<String, usize> = HashMap::new();
        for (p, _) in &packages {
            let area = p
                .session
                .area
                .clone()
                .unwrap_or_else(|| p.session.slug.clone());
            let live_links = p
                .sheets
                .iter()
                .filter(|s| s.status.is_live())
                .flat_map(|s| s.links.iter())
                .chain(
                    p.decisions
                        .iter()
                        .filter(|d| d.status.is_live())
                        .flat_map(|d| d.links.iter()),
                );
            for l in live_links {
                let k = match &l.area {
                    Some(a) => l
                        .key
                        .clone()
                        .unwrap_or_else(|| format!("{a}/{}", l.requirement)),
                    None => format!("{area}/{}", l.requirement),
                };
                *leaning.entry(k).or_default() += 1;
            }
            for r in p
                .sheets
                .iter()
                .filter(|s| s.status.is_live())
                .flat_map(|s| s.refs.iter())
                .chain(
                    p.decisions
                        .iter()
                        .filter(|d| d.status.is_live())
                        .flat_map(|d| d.refs.iter()),
                )
            {
                *leaning.entry(r.to.clone()).or_default() += 1;
            }
        }

        let links_in = links_into_areas(&packages.iter().map(|(p, _)| p).collect::<Vec<_>>());

        let mut keys = KeyCounts::default();
        let mut areas = Vec::new();
        let mut requirements = Vec::new();
        let mut rules = Vec::new();
        let mut inbox = Vec::new();
        for (p, d) in &packages {
            let area = p
                .session
                .area
                .clone()
                .unwrap_or_else(|| p.session.slug.clone());
            let session = p.session.slug.clone();
            let gaps: HashSet<&str> = p.coverage.gaps.iter().map(String::as_str).collect();
            let mut area_keys = 0;
            let mut area_covered = 0;
            for r in &p.requirements {
                let (Some(key), Some(spec_status)) = (&r.key, r.spec_status) else {
                    continue;
                };
                if !r.status.is_live() {
                    continue;
                }
                let covered = !gaps.contains(r.reference.as_str());
                area_keys += 1;
                keys.total += 1;
                if covered {
                    area_covered += 1;
                    keys.covered += 1;
                }
                if r.status == Status::Confirmed {
                    keys.confirmed += 1;
                }
                match spec_status {
                    SpecStatus::AsSpec => keys.as_spec += 1,
                    SpecStatus::Varied => keys.varied += 1,
                    SpecStatus::Open => keys.open += 1,
                    SpecStatus::Held => keys.held += 1,
                }
                requirements.push(KeyView {
                    key: key.clone(),
                    reference: r.reference.clone(),
                    area: area.clone(),
                    session: session.clone(),
                    spec_kind: r.spec_kind.clone().unwrap_or_default(),
                    spec_status,
                    status: r.status,
                    covered,
                    text: r.text.clone(),
                    spec_text: r.spec_text.clone().unwrap_or_default(),
                    intent: r.intent.clone(),
                    rulings: rulings
                        .iter()
                        .filter(|x| x.keys.contains(key))
                        .map(|x| x.reference.clone())
                        .chain(r.amendments.iter().filter_map(|a| a.ruling.clone()))
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    questions: questions
                        .iter()
                        .filter(|q| q.keys.contains(key))
                        .map(|q| q.reference.clone())
                        .collect(),
                    verbatim: r
                        .spec_text
                        .as_deref()
                        .is_some_and(|t| same_words(t, &r.text)),
                });
            }
            for dcs in &p.decisions {
                if dcs.kind != "design" {
                    rules.push(RuleView {
                        alias: dcs.alias.clone(),
                        reference: dcs.reference.clone(),
                        area: area.clone(),
                        session: session.clone(),
                        kind: dcs.kind.clone(),
                        title: dcs.title.clone(),
                        layer: dcs.layer.clone(),
                        status: dcs.status,
                    });
                }
            }
            // Inbox: open points nobody answered, then everything waiting on a confirm.
            for pt in d.points.iter().filter(|x| x.needs_you()) {
                inbox.push(InboxItem {
                    session: session.clone(),
                    area: area.clone(),
                    reference: pt.reference.clone(),
                    label: Some(pt.label.clone()).filter(|l| !l.is_empty()),
                    kind: "point".into(),
                    title: pt.title.clone(),
                    why: "open point to answer".into(),
                    blocks: pt.requirements.len(),
                    order: pt.created_at.clone(),
                });
            }
            let why = |s: Status| match s {
                Status::NeedsReconfirm => "changed since you confirmed it",
                _ => "waiting for your confirm",
            };
            // A change to something they confirmed is a question of its own.
            for (reference, title, w) in p.waiting_changes() {
                let kind = match reference.as_bytes()[0] {
                    b'R' => "requirement",
                    b'S' => "sheet",
                    _ => "decision",
                };
                // Of a replacement, the new item is listed below.
                if w.by.is_none() {
                    inbox.push(InboxItem {
                        session: session.clone(),
                        area: area.clone(),
                        reference: reference.to_string(),
                        label: None,
                        kind: kind.into(),
                        title: title.to_string(),
                        why: match w.edit {
                            Some(_) => "confirmed, and the agent wants to change it",
                            None => "the agent asks to withdraw it",
                        }
                        .into(),
                        blocks: 0,
                        order: w.asked_at.clone(),
                    });
                }
            }
            let instead = |r: &Option<crate::Replaces>, s: Status| match r {
                Some(r) => format!("would replace {}, which you confirmed", r.reference),
                None => why(s).to_string(),
            };
            for r in &p.requirements {
                if !asks_here(&r.waiting)
                    && matches!(r.status, Status::Proposed | Status::NeedsReconfirm)
                {
                    let k = r
                        .key
                        .clone()
                        .unwrap_or_else(|| format!("{area}/{}", r.reference));
                    inbox.push(InboxItem {
                        session: session.clone(),
                        area: area.clone(),
                        reference: r.reference.clone(),
                        label: r.key.clone(),
                        kind: "requirement".into(),
                        title: r.text.clone(),
                        why: why(r.status).into(),
                        blocks: leaning.get(&k).copied().unwrap_or(0)
                            + leaning
                                .get(&format!("{area}/{}", r.reference))
                                .copied()
                                .unwrap_or(0),
                        order: String::new(),
                    });
                }
            }
            for s in &p.sheets {
                if !asks_here(&s.waiting)
                    && matches!(s.status, Status::Proposed | Status::NeedsReconfirm)
                {
                    inbox.push(InboxItem {
                        session: session.clone(),
                        area: area.clone(),
                        reference: s.reference.clone(),
                        label: s.alias.clone(),
                        kind: "sheet".into(),
                        title: s.title.clone(),
                        why: instead(&s.replaces, s.status),
                        blocks: leaning
                            .get(&format!("{area}/{}", s.reference))
                            .copied()
                            .unwrap_or(0),
                        order: String::new(),
                    });
                }
            }
            for x in &p.decisions {
                if !asks_here(&x.waiting)
                    && matches!(x.status, Status::Proposed | Status::NeedsReconfirm)
                {
                    inbox.push(InboxItem {
                        session: session.clone(),
                        area: area.clone(),
                        reference: x.reference.clone(),
                        label: x.alias.clone(),
                        kind: "decision".into(),
                        title: x.title.clone(),
                        why: instead(&x.replaces, x.status),
                        blocks: leaning
                            .get(&format!("{area}/{}", x.reference))
                            .copied()
                            .unwrap_or(0),
                        order: x.created_at.clone(),
                    });
                }
            }
            let closed = p.session.closed.is_some();
            let asks = |n: usize| if closed { 0 } else { n };
            areas.push(AreaView {
                slug: session.clone(),
                title: p.session.title.clone(),
                area: area.clone(),
                hold_reason: p.session.hold_reason.clone(),
                keys: area_keys,
                covered: area_covered,
                needs_you: asks(d.counts.needs_you),
                open_points: asks(d.points.iter().filter(|x| x.needs_you()).count()),
                left_open: closed.then_some(d.counts.needs_you),
                answered_points: d
                    .points
                    .iter()
                    .filter(|x| !x.needs_you() && x.state == crate::desk::PointState::Answered)
                    .count(),
                unsettled: d
                    .points
                    .iter()
                    .filter(|x| {
                        if x.needs_you() {
                            !closed
                        } else {
                            x.state == crate::desk::PointState::Answered
                        }
                    })
                    .count(),
                project_questions: Vec::new(),
                open_questions: 0,
                rules: p
                    .decisions
                    .iter()
                    .filter(|x| x.status.is_live() && x.kind != "design")
                    .count(),
                decisions: p
                    .decisions
                    .iter()
                    .filter(|x| x.status.is_live() && x.kind == "design")
                    .count(),
                sheets: p.sheets.iter().filter(|x| x.status.is_live()).count(),
                coverage: p.coverage.clone(),
                items: item_counts(p),
                links_in: links_in.get(&area).copied().unwrap_or(0),
            });
        }
        let open: Vec<&Question> = questions.iter().filter(|q| q.is_open()).collect();
        for a in &mut areas {
            let holds = |q: &&&Question| {
                requirements
                    .iter()
                    .any(|r| r.area == a.area && q.keys.contains(&r.key))
            };
            a.project_questions = open
                .iter()
                .filter(holds)
                .map(|q| q.reference.clone())
                .collect();
            a.open_questions = a.unsettled + a.project_questions.len();
        }
        // A closed session refuses every answer, so nothing in it asks for one.
        let closed: HashSet<&str> = areas
            .iter()
            .filter(|a| a.left_open.is_some())
            .map(|a| a.slug.as_str())
            .collect();
        inbox.retain(|i| !closed.contains(i.session.as_str()));
        inbox.sort_by(|a, b| b.blocks.cmp(&a.blocks).then(a.order.cmp(&b.order)));
        let mut check = self.check_from(
            &packages.iter().map(|(p, _)| p).collect::<Vec<_>>(),
            &rulings,
            &questions,
        );
        let came_in = self.came_in(project_id(&self.conn, slug)?, &rulings, &questions)?;
        check.brought_in = came_in::brought_in(&came_in, &rulings, &questions);
        let view = ProjectView {
            project,
            keys,
            areas,
            requirements,
            rulings,
            questions,
            rules,
            inbox,
            check,
            came_in,
        };
        Ok((view, packages.into_iter().map(|(p, _)| p).collect()))
    }

    pub fn project_check(&self, slug: &str) -> Result<ProjectCheck> {
        Ok(self.project_view(slug)?.check)
    }

    fn check_from(
        &self,
        packages: &[&Package],
        rulings: &[Ruling],
        questions: &[Question],
    ) -> ProjectCheck {
        let mut c = ProjectCheck::default();
        let mut held_keys: HashSet<String> = HashSet::new();
        let mut owned: HashSet<String> = HashSet::new();
        let mut aliases: HashMap<String, usize> = HashMap::new();
        // Current revision of every requirement, by key and by area/R-n.
        let mut current: HashMap<String, i64> = HashMap::new();
        for p in packages {
            let area = p
                .session
                .area
                .clone()
                .unwrap_or_else(|| p.session.slug.clone());
            for r in &p.requirements {
                let rev = r.revision;
                current.insert(format!("{area}/{}", r.reference), rev);
                if let Some(k) = &r.key {
                    current.insert(k.clone(), rev);
                }
            }
        }
        for p in packages {
            let area = p
                .session
                .area
                .clone()
                .unwrap_or_else(|| p.session.slug.clone());
            let gaps: HashSet<&str> = p.coverage.gaps.iter().map(String::as_str).collect();
            let held_area = p.session.hold_reason.is_some();
            for r in &p.requirements {
                let Some(key) = &r.key else { continue };
                owned.insert(key.clone());
                if !r.status.is_live() {
                    continue;
                }
                if r.held || held_area {
                    held_keys.insert(key.clone());
                }
                if gaps.contains(r.reference.as_str()) && !held_area {
                    c.gaps.push(KeyGap {
                        key: key.clone(),
                        area: area.clone(),
                    });
                }
                for a in &r.amendments {
                    if a.cause == "developer" {
                        c.unruled_amendments.push(UnruledAmendment {
                            key: key.clone(),
                            revision: a.revision,
                        });
                    }
                }
            }
            for s in p.sheets.iter().filter(|s| s.status.is_live()) {
                let from = format!("{area}/{}", s.reference);
                // One that waits to replace another may have its alias.
                if let Some(a) = s.alias.as_ref().filter(|_| s.replaces.is_none()) {
                    *aliases.entry(a.clone()).or_default() += 1;
                }
                push_flags(&mut c, &from, &s.links, &s.refs, &current);
            }
            for d in p.decisions.iter().filter(|d| d.status.is_live()) {
                let from = format!("{area}/{}", d.reference);
                if let Some(a) = d.alias.as_ref().filter(|_| d.replaces.is_none()) {
                    *aliases.entry(a.clone()).or_default() += 1;
                }
                push_flags(&mut c, &from, &d.links, &d.refs, &current);
            }
        }
        // A key a question holds open, answered by a live satisfying item, is flagged so
        // the item says "designed to the spec text" rather than treating it as settled.
        let open_q: Vec<&Question> = questions.iter().filter(|q| q.is_open()).collect();
        for p in packages {
            let area = p
                .session
                .area
                .clone()
                .unwrap_or_else(|| p.session.slug.clone());
            for d in p.decisions.iter().filter(|d| d.status.is_live()) {
                for l in d.links.iter().filter(|l| l.role == Role::Satisfies) {
                    let key = match &l.key {
                        Some(k) => Some(k.clone()),
                        None => p
                            .requirements
                            .iter()
                            .find(|r| r.reference == l.requirement)
                            .and_then(|r| r.key.clone()),
                    };
                    if let Some(key) = key {
                        for q in open_q.iter().filter(|q| q.keys.contains(&key)) {
                            if !d.context.contains(&q.reference) && !d.title.contains(&q.reference)
                            {
                                c.open_but_settled.push(OpenButSettled {
                                    key: key.clone(),
                                    question: q.reference.clone(),
                                    by: format!("{area}/{}", d.reference),
                                });
                            }
                        }
                    }
                }
            }
        }
        let mut unowned: std::collections::BTreeSet<String> = Default::default();
        for k in rulings
            .iter()
            .flat_map(|r| r.keys.iter())
            .chain(questions.iter().flat_map(|q| q.keys.iter()))
        {
            if !owned.contains(k) {
                unowned.insert(k.clone());
            }
        }
        c.unowned_keys = unowned.into_iter().collect();
        c.duplicate_aliases = aliases
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|(a, _)| a)
            .collect();
        c.duplicate_aliases.sort();
        // `open_but_settled` is a warning: listed, never a reason the check fails.
        c.ok = c.unowned_keys.is_empty()
            && c.gaps.is_empty()
            && c.stale_refs.is_empty()
            && c.newer_revisions.is_empty()
            && c.unruled_amendments.is_empty()
            && c.duplicate_aliases.is_empty();
        let _ = held_keys;
        c
    }

    // --------------------------------------------------------------------- export

    /// What `project export` would write now, file by file, with how many of each file's
    /// items are confirmed. Writes nothing: the export itself stays on the CLI.
    pub fn preview_project(&self, slug: &str) -> Result<Vec<PreviewFile>> {
        let (v, packages) = self.project_view_and_packages(slug)?;
        let files = render_project(&v, &packages);
        Ok(files
            .into_iter()
            .map(|(path, markdown)| {
                let (items_total, items_confirmed) = file_items(&path, &packages);
                let (open_questions, left_open) = file_open(&path, &v);
                PreviewFile {
                    ready: items_confirmed == items_total && open_questions + left_open == 0,
                    path,
                    markdown,
                    items_total,
                    items_confirmed,
                    open_questions,
                    left_open,
                }
            })
            .collect())
    }

    /// Write the project's solution document to `<repo>/docs/solution/<slug>/`. Generated
    /// from the record; never edit it by hand. Re-export instead.
    /// Keys and mail addresses are looked for first, as for a session's package: if there are
    /// any and they are not accepted, nothing is written and an earlier export stays.
    pub fn export_project(
        &self,
        slug: &str,
        repo: &Path,
        accept_findings: Option<&str>,
    ) -> Result<ProjectExport> {
        self.export_project_while(slug, Repo::Named(repo), accept_findings, |_| {})
    }

    /// The same, into a folder that the caller has opened and looked at. No link in it is followed.
    pub fn export_project_into(
        &self,
        slug: &str,
        repo: &Folder,
        accept_findings: Option<&str>,
    ) -> Result<ProjectExport> {
        self.export_project_while(slug, Repo::Opened(repo), accept_findings, |_| {})
    }

    /// The same, and a test can do something in between.
    pub(crate) fn export_project_while(
        &self,
        slug: &str,
        repo: Repo<'_>,
        accept_findings: Option<&str>,
        at: impl FnMut(Step),
    ) -> Result<ProjectExport> {
        let v = self.project_view(slug)?;
        let mut packages = Vec::new();
        for s in self.area_slugs(slug)? {
            packages.push(self.package(&s)?);
        }
        let mut record = vec![("the project".to_string(), serde_json::to_value(&v.project)?)];
        for r in &v.rulings {
            record.push((format!("ruling {}", r.reference), serde_json::to_value(r)?));
        }
        for q in &v.questions {
            record.push((
                format!("question {}", q.reference),
                serde_json::to_value(q)?,
            ));
        }
        for p in &packages {
            let area = p.session.area.as_deref().unwrap_or(&p.session.slug);
            record.extend(crate::export::record_of(p, &format!("{area}, "), false));
        }
        let (files, accepted) = crate::export::checked(accept_findings, &record, |accepted| {
            solution_files(&v, &packages, accepted)
        })?;
        let named;
        let (repo, follow_links) = match repo {
            // As with the command for a session's package.
            Repo::Named(path) => {
                std::fs::create_dir_all(path)?;
                named = Folder::open(path)?;
                (&named, true)
            }
            Repo::Opened(repo) => (repo, false),
        };
        let place = Place {
            repo,
            within: "solution",
            name: &v.project.slug,
            follow_links,
        };
        let dir = put(&place, &files, at)?;
        Ok(ProjectExport {
            dir,
            files: files.len(),
            keys: v.keys,
            check_ok: v.check.ok,
            accepted,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectExport {
    pub dir: PathBuf,
    pub files: usize,
    pub keys: KeyCounts,
    pub check_ok: bool,
    /// What looks like a key or a mail address and was let through, with its places.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accepted: Vec<crate::findings::Finding>,
}

/// Every file of a project's export, `package.json` last.
fn solution_files(
    v: &ProjectView,
    packages: &[Package],
    accepted: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let mut files = render_project(v, packages);
    if let (Some(n), Some((_, readme))) = (accepted, files.first_mut()) {
        // Under the title.
        let at = readme.find("\n\n").map_or(0, |i| i + 2);
        readme.insert_str(at, &format!("{}\n", crate::render::accepted_banner(n)));
    }
    let mut pkg = serde_json::json!({
        "schema": crate::export::SOLUTION_SCHEMA,
        "tool": format!("drafting-desk {}", env!("CARGO_PKG_VERSION")),
        "project": v.project,
        "exported_at": now(),
        "keys": v.keys,
        "check_ok": v.check.ok,
        "files": crate::export::listing(&files),
    });
    let (digest, listed) = crate::export::seal(&pkg, &mut files)?;
    pkg["package_digest"] = digest.into();
    pkg["files"] = serde_json::to_value(listed)?;
    files.push(("package.json".into(), serde_json::to_string_pretty(&pkg)?));
    Ok(files)
}

/// The live items an export file shows, and how many are confirmed, by the file's place
/// in the layout `render_project` writes.
fn file_items(path: &str, packages: &[Package]) -> (usize, usize) {
    let mut total = 0;
    let mut confirmed = 0;
    let mut add = |s: Status| {
        total += 1;
        if s == Status::Confirmed {
            confirmed += 1;
        }
    };
    let area_file = path
        .strip_prefix("areas/")
        .and_then(|f| f.strip_suffix(".md"));
    for p in packages {
        let in_area = area_file.is_none_or(|a| a == area_of(p));
        let requirements = p.requirements.iter().filter(|r| r.status.is_live());
        let sheets = p.sheets.iter().filter(|s| s.status.is_live());
        let decisions = p.decisions.iter().filter(|d| d.status.is_live());
        match path {
            "README.md" => {
                requirements.for_each(|r| add(r.status));
                sheets.for_each(|s| add(s.status));
                decisions.for_each(|d| add(d.status));
            }
            "01-scope-and-baseline.md" => requirements
                .filter(|r| r.key.is_some())
                .for_each(|r| add(r.status)),
            "02-rules.md" => decisions
                .filter(|d| d.kind == "rule")
                .for_each(|d| add(d.status)),
            "03-patterns.md" => decisions
                .filter(|d| d.kind == "pattern")
                .for_each(|d| add(d.status)),
            "07-lands-in.md" => decisions.for_each(|d| add(d.status)),
            _ if area_file.is_some() && in_area => {
                requirements.for_each(|r| add(r.status));
                sheets.for_each(|s| add(s.status));
                decisions.for_each(|d| add(d.status));
            }
            _ => {}
        }
    }
    (total, confirmed)
}

/// What is open in the areas a file describes as a whole: questions, and what closed areas left open.
/// README describes all of them, and waits for every open question of the project: each counts once
/// there, whether it holds keys of several areas or of none. The other files show single items of an
/// area, and only those count for them.
fn file_open(path: &str, v: &ProjectView) -> (usize, usize) {
    if path == "README.md" {
        let of_project = v.questions.iter().filter(|q| q.is_open()).count();
        return (
            of_project + v.areas.iter().map(|a| a.unsettled).sum::<usize>(),
            v.areas.iter().filter_map(|a| a.left_open).sum(),
        );
    }
    path.strip_prefix("areas/")
        .and_then(|f| f.strip_suffix(".md"))
        .and_then(|f| v.areas.iter().find(|a| a.area == f))
        .map_or((0, 0), |a| (a.open_questions, a.left_open.unwrap_or(0)))
}

/// The same words in the same order, whitespace aside.
fn same_words(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// Where an area stands, for the export's table.
fn area_status(a: &AreaView) -> String {
    let left = a
        .left_open
        .filter(|n| *n > 0)
        .map(|n| format!("{n} left open at close"));
    let held = a
        .hold_reason
        .as_ref()
        .map(|h| format!("held: {}", one_line(h)));
    match (held, left) {
        (Some(h), Some(l)) => format!("{h}; {l}"),
        (Some(one), None) | (None, Some(one)) => one,
        (None, None) => format!("{} need you", a.needs_you),
    }
}

fn area_of(p: &Package) -> String {
    p.session
        .area
        .clone()
        .unwrap_or_else(|| p.session.slug.clone())
}

/// Live items in one area by kind, and how many are confirmed.
fn item_counts(p: &Package) -> ItemCounts {
    let mut c = ItemCounts::default();
    let mut count = |status: Status| {
        c.total += 1;
        if status == Status::Confirmed {
            c.confirmed += 1;
        }
    };
    for r in p.requirements.iter().filter(|r| r.status.is_live()) {
        count(r.status);
    }
    for s in p.sheets.iter().filter(|s| s.status.is_live()) {
        count(s.status);
    }
    for d in p.decisions.iter().filter(|d| d.status.is_live()) {
        count(d.status);
    }
    c.requirements = p.requirements.iter().filter(|r| r.status.is_live()).count();
    c.sheets = p.sheets.iter().filter(|s| s.status.is_live()).count();
    for d in p.decisions.iter().filter(|d| d.status.is_live()) {
        match d.kind.as_str() {
            "rule" => c.rules += 1,
            "pattern" => c.patterns += 1,
            _ => c.decisions += 1,
        }
    }
    c
}

/// For each area, how many refs from live items in *other* areas point at its sheets and
/// decisions. A ref names `area/D-n` or an alias, looked up here.
fn links_into_areas(packages: &[&Package]) -> HashMap<String, usize> {
    let mut alias_area: HashMap<String, String> = HashMap::new();
    for p in packages {
        let area = area_of(p);
        for a in p
            .sheets
            .iter()
            .filter_map(|s| s.alias.clone())
            .chain(p.decisions.iter().filter_map(|d| d.alias.clone()))
        {
            alias_area.insert(a, area.clone());
        }
    }
    let mut into: HashMap<String, usize> = HashMap::new();
    for p in packages {
        let own = area_of(p);
        let live_sheets = p.sheets.iter().filter(|s| s.status.is_live());
        let live_decisions = p.decisions.iter().filter(|d| d.status.is_live());
        let refs = live_sheets
            .flat_map(|s| s.refs.iter())
            .chain(live_decisions.flat_map(|d| d.refs.iter()));
        for r in refs {
            let target = match r.to.split_once('/') {
                Some((a, _)) => Some(a.to_string()),
                None => alias_area.get(&r.to).cloned(),
            };
            if let Some(a) = target.filter(|a| *a != own) {
                *into.entry(a).or_default() += 1;
            }
        }
    }
    into
}

fn check_state(s: &str) -> Result<()> {
    if ["draft", "raised", "answered", "withdrawn"].contains(&s) {
        Ok(())
    } else {
        Err(StoreError::Invalid(format!(
            "question state `{s}` is not one of: draft, raised, answered, withdrawn"
        )))
    }
}

fn push_flags(
    c: &mut ProjectCheck,
    from: &str,
    links: &[Link],
    refs: &[ItemLink],
    current: &HashMap<String, i64>,
) {
    for l in links {
        if l.newer_revision {
            let pinned = l.pinned_revision.unwrap_or(l.requirement_revision);
            c.newer_revisions.push(NewerRevision {
                from: from.to_string(),
                key: l.requirement.clone(),
                pinned,
                now: current.get(&l.requirement).copied().unwrap_or(pinned + 1),
            });
        }
    }
    for r in refs {
        if let Some(why) = &r.stale {
            c.stale_refs.push(StaleRef {
                from: from.to_string(),
                to: r.to_alias.clone().unwrap_or_else(|| r.to.clone()),
                why: why.clone(),
            });
        }
    }
}

// --------------------------------------------------------------------------- render

fn one_line(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

fn status_word(s: Status) -> &'static str {
    s.label()
}

fn spec_word(s: SpecStatus) -> &'static str {
    match s {
        SpecStatus::AsSpec => "as spec",
        SpecStatus::Varied => "varied",
        SpecStatus::Open => "open",
        SpecStatus::Held => "held",
    }
}

fn anchor(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Links as a reader knows them: the spec key where there is one, else the ref.
fn shown_links(p: &Package, links: &[Link]) -> Vec<String> {
    links
        .iter()
        .map(|l| {
            let base = if l.area.is_some() {
                l.requirement.clone()
            } else {
                p.requirements
                    .iter()
                    .find(|r| r.reference == l.requirement)
                    .and_then(|r| r.key.clone())
                    .unwrap_or_else(|| l.requirement.clone())
            };
            if l.role == Role::Illustrates {
                format!("{base} (context)")
            } else {
                base
            }
        })
        .collect()
}

fn render_project(v: &ProjectView, packages: &[Package]) -> Vec<(String, String)> {
    let mut files = Vec::new();
    let all_items: usize = packages
        .iter()
        .map(|p| {
            p.requirements.iter().filter(|r| r.status.is_live()).count()
                + p.sheets.iter().filter(|s| s.status.is_live()).count()
                + p.decisions.iter().filter(|d| d.status.is_live()).count()
        })
        .sum();
    let confirmed: usize = packages
        .iter()
        .map(|p| {
            p.requirements
                .iter()
                .filter(|r| r.status == Status::Confirmed)
                .count()
                + p.sheets
                    .iter()
                    .filter(|s| s.status == Status::Confirmed)
                    .count()
                + p.decisions
                    .iter()
                    .filter(|d| d.status == Status::Confirmed)
                    .count()
        })
        .sum();

    // README
    let mut r = String::new();
    r.push_str(&format!(
        "# {}: solution design\n\n",
        one_line(&v.project.title)
    ));
    if confirmed < all_items {
        r.push_str(&format!(
            "> [!WARNING]\n> **UNCONFIRMED.** {confirmed} of {all_items} items are confirmed. An item not marked Confirmed is proposed.\n\n"
        ));
    } else {
        r.push_str(&format!("All {all_items} items are confirmed.\n\n"));
    }
    for p in packages {
        if let Some(b) = crate::render::waiting_changes(p, &format!("{}/", area_of(p))) {
            r.push_str(&format!("{b}\n"));
        }
    }
    r.push_str("Generated by Drafting Desk from the project record. Do not edit by hand: fix the record and export again.\n\n");
    if !v.project.spec_ref.is_empty() {
        r.push_str(&format!("**Spec:** {}\n\n", one_line(&v.project.spec_ref)));
    }
    if !v.project.scope.is_empty() {
        r.push_str(&format!("**Scope:** {}\n\n", one_line(&v.project.scope)));
    }
    r.push_str(&format!(
        "**Keys:** {} in all: {} as spec, {} varied, {} open, {} held. {} covered, {} confirmed.\n\n",
        v.keys.total, v.keys.as_spec, v.keys.varied, v.keys.open, v.keys.held, v.keys.covered, v.keys.confirmed
    ));
    r.push_str("## Contents\n\n- [Scope and baseline](01-scope-and-baseline.md)\n- [Rules](02-rules.md)\n- [Patterns](03-patterns.md)\n- [Rulings](04-rulings.md)\n- [Open questions](05-open-questions.md)\n- [Traceability](06-traceability.md)\n- [Lands in](07-lands-in.md)\n\n## Areas\n\n| Area | Keys | Covered | Rules | Decisions | Sheets | Status |\n|---|---|---|---|---|---|---|\n");
    for a in &v.areas {
        r.push_str(&format!(
            "| [{}](areas/{}.md) | {} | {} | {} | {} | {} | {} |\n",
            one_line(&a.title),
            a.area,
            a.keys,
            a.covered,
            a.rules,
            a.decisions,
            a.sheets,
            area_status(a)
        ));
    }
    if !v.check.ok {
        r.push_str("\n## Check\n\nThe project check found problems; see `drafting-desk project check`.\n\n");
        r.push_str(&format!(
            "- gaps: {}\n- stale refs: {}\n- newer revisions: {}\n- unruled amendments: {}\n- open but settled: {}\n- unowned keys: {}\n- duplicate aliases: {}\n",
            v.check.gaps.len(), v.check.stale_refs.len(), v.check.newer_revisions.len(), v.check.unruled_amendments.len(),
            v.check.open_but_settled.len(), v.check.unowned_keys.len(), v.check.duplicate_aliases.len()
        ));
    } else if !v.check.open_but_settled.is_empty() {
        r.push_str(&format!(
            "\n## Check\n\nThe project check found no problems. As a warning, {} place(s) treat an open question as settled; see `drafting-desk project check`.\n",
            v.check.open_but_settled.len()
        ));
    }
    files.push(("README.md".to_string(), r));

    // 01 scope and baseline
    let mut b = String::from("# Scope and baseline\n\nEvery spec key, its standing against the spec, and its effective wording.\n\n| Key | Area | Spec | Status | Effective text | Rulings | Questions |\n|---|---|---|---|---|---|---|\n");
    for k in &v.requirements {
        b.push_str(&format!(
            "| <a id=\"{}\"></a>{} | {} | {} | {} | {} | {} | {} |\n",
            anchor(&k.key),
            one_line(&k.key),
            k.area,
            spec_word(k.spec_status),
            status_word(k.status),
            one_line(&k.text),
            k.rulings.join(", "),
            k.questions.join(", ")
        ));
    }
    b.push_str("\n## Variations\n\n");
    for p in packages {
        for req in &p.requirements {
            if let Some(key) = &req.key {
                for a in req.amendments.iter().filter(|a| a.cause == "ruling") {
                    b.push_str(&format!(
                        "- **{}** r{} by {}: {} → {}\n",
                        one_line(key),
                        a.revision,
                        a.ruling.as_deref().unwrap_or(""),
                        one_line(&a.previous_text),
                        one_line(&a.new_text)
                    ));
                }
            }
        }
    }
    b.push_str("\n## Read by intent\n\n");
    for k in v.requirements.iter().filter(|k| k.intent.is_some()) {
        b.push_str(&format!(
            "- **{}** ({}): {}\n",
            one_line(&k.key),
            status_word(k.status),
            one_line(k.intent.as_deref().unwrap_or(""))
        ));
    }
    files.push(("01-scope-and-baseline.md".to_string(), b));

    // 02 rules, 03 patterns
    for (file, kind, heading) in [
        ("02-rules.md", "rule", "Rules"),
        ("03-patterns.md", "pattern", "Patterns"),
    ] {
        let mut s = format!(
            "# {heading}\n\nEach is stated here once; everything else refers to it by its id.\n\n"
        );
        for p in packages {
            let area = p
                .session
                .area
                .clone()
                .unwrap_or_else(|| p.session.slug.clone());
            for d in p
                .decisions
                .iter()
                .filter(|d| d.kind == kind && d.status.is_live())
            {
                let id = d
                    .alias
                    .clone()
                    .unwrap_or_else(|| format!("{area}/{}", d.reference));
                s.push_str(&format!(
                    "## <a id=\"{}\"></a>{}: {}\n\n*{} · area {} · {}*\n\n",
                    anchor(&id),
                    one_line(&id),
                    one_line(&d.title),
                    status_word(d.status),
                    area,
                    d.reference
                ));
                if let Some(l) = &d.layer {
                    s.push_str(&format!("- **Layer:** {}\n", one_line(l)));
                }
                if !d.chosen.summary.is_empty() {
                    s.push_str(&format!("- **How:** {}\n", one_line(&d.chosen.summary)));
                }
                if let Some(x) = &d.prevents {
                    s.push_str(&format!("- **Prevents:** {}\n", one_line(x)));
                }
                for o in &d.rejected {
                    s.push_str(&format!(
                        "- **Not {}:** {}\n",
                        one_line(&o.label),
                        one_line(o.rejected_reason.as_deref().unwrap_or(""))
                    ));
                }
                let answers = shown_links(p, &d.links);
                if !answers.is_empty() {
                    s.push_str(&format!("- **Answers:** {}\n", answers.join(", ")));
                }
                if !d.context.trim().is_empty() {
                    s.push_str(&format!("\n{}\n", d.context.trim()));
                }
                s.push('\n');
            }
        }
        files.push((file.to_string(), s));
    }

    // 04 rulings
    // What an agent brought in is said beside it, in a column that is there only then.
    let agent = |item: &str| v.check.brought_in.iter().any(|b| b.item.starts_with(item));
    let how = |item: String, url: &Option<String>| {
        let words = came_in::in_words(v.came_in.get(&item), url.as_deref());
        format!(" {} |", one_line(&words))
    };
    let by_agent = agent("ruling ");
    let mut s = String::from(
        "# Rulings\n\nSigned-off decisions the design rests on. Each variation cites one.\n\n",
    );
    if by_agent {
        s.push_str("Where an agent brought a ruling in, its words and who decided are what the agent wrote. The desk did not see that person decide.\n\n");
    }
    s.push_str("| Ref | Who | Date | Keys | Quote |");
    s.push_str(if by_agent {
        " Brought in |\n|---|---|---|---|---|---|\n"
    } else {
        "\n|---|---|---|---|---|\n"
    });
    for x in &v.rulings {
        let item = format!("ruling {}", x.reference);
        let says = match v.came_in.get(&item) {
            Some(c) if c.by == By::Agent => "the agent says: ",
            _ => "",
        };
        s.push_str(&format!(
            "| {} | {says}{} | {} | {} | {} |",
            one_line(&x.reference),
            one_line(&x.who),
            one_line(&x.decided_on),
            x.keys.join(" "),
            one_line(&x.quote)
        ));
        if by_agent {
            s.push_str(&how(item, &x.url));
        }
        s.push('\n');
    }
    files.push(("04-rulings.md".to_string(), s));

    // 05 open questions, by owner
    let by_agent = agent("question ");
    let mut s = String::from("# Open questions\n\nGrouped by owner. A key held by an open question is designed to the spec text.\n\n");
    let mut owners: Vec<String> = v
        .questions
        .iter()
        .map(|q| {
            if q.owner.is_empty() {
                "No owner".into()
            } else {
                q.owner.clone()
            }
        })
        .collect();
    owners.sort();
    owners.dedup();
    for o in owners {
        s.push_str(&format!(
            "## {}\n\n| Ref | State | Question | Keys | Answer |{}\n",
            one_line(&o),
            if by_agent {
                " Answer brought in |\n|---|---|---|---|---|---|"
            } else {
                "\n|---|---|---|---|---|"
            }
        ));
        for q in v.questions.iter().filter(|q| {
            (if q.owner.is_empty() {
                "No owner"
            } else {
                q.owner.as_str()
            }) == o
        }) {
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} |",
                one_line(&q.reference),
                q.state,
                one_line(&q.question),
                q.keys.join(" "),
                one_line(q.answer.as_deref().unwrap_or(""))
            ));
            if by_agent {
                s.push_str(&how(format!("question {}", q.reference), &q.url));
            }
            s.push('\n');
        }
        s.push('\n');
    }
    files.push(("05-open-questions.md".to_string(), s));

    // 06 traceability
    let mut by_key: HashMap<String, Vec<String>> = HashMap::new();
    for p in packages {
        let area = p
            .session
            .area
            .clone()
            .unwrap_or_else(|| p.session.slug.clone());
        let local: HashMap<&str, &str> = p
            .requirements
            .iter()
            .filter_map(|r| r.key.as_deref().map(|k| (r.reference.as_str(), k)))
            .collect();
        let items = p
            .sheets
            .iter()
            .filter(|s| s.status.is_live())
            .map(|s| (format!("{area}/{}", s.reference), s.alias.clone(), &s.links))
            .chain(
                p.decisions
                    .iter()
                    .filter(|d| d.status.is_live())
                    .map(|d| (format!("{area}/{}", d.reference), d.alias.clone(), &d.links)),
            );
        for (id, alias, links) in items {
            for l in links.iter().filter(|l| l.role == Role::Satisfies) {
                let key = l
                    .key
                    .clone()
                    .or_else(|| local.get(l.requirement.as_str()).map(|k| k.to_string()));
                if let Some(key) = key {
                    by_key.entry(key).or_default().push(match &alias {
                        Some(a) => format!("{a} ({id})"),
                        None => id.clone(),
                    });
                }
            }
        }
    }
    let mut s = String::from("# Traceability\n\n| Key | Area | Answered by |\n|---|---|---|\n");
    for k in &v.requirements {
        s.push_str(&format!(
            "| {} | {} | {} |\n",
            one_line(&k.key),
            k.area,
            by_key
                .get(&k.key)
                .map(|v| v.join(", "))
                .unwrap_or_else(|| "**gap**".into())
        ));
    }
    files.push(("06-traceability.md".to_string(), s));

    // 07 lands in
    let mut s =
        String::from("# Lands in\n\nDecisions grouped by the repository the change lands in.\n\n");
    let mut repos: Vec<String> = packages
        .iter()
        .flat_map(|p| {
            p.decisions
                .iter()
                .filter(|d| d.status.is_live())
                .map(|d| d.repo.clone().unwrap_or_else(|| "unspecified".into()))
        })
        .collect();
    repos.sort();
    repos.dedup();
    for repo in repos {
        s.push_str(&format!("## {}\n\n", one_line(&repo)));
        for p in packages {
            let area = p
                .session
                .area
                .clone()
                .unwrap_or_else(|| p.session.slug.clone());
            for d in p.decisions.iter().filter(|d| {
                d.status.is_live() && d.repo.clone().unwrap_or_else(|| "unspecified".into()) == repo
            }) {
                s.push_str(&format!(
                    "- {} {}: {} ({})\n",
                    d.alias
                        .clone()
                        .unwrap_or_else(|| format!("{area}/{}", d.reference)),
                    d.kind,
                    one_line(&d.title),
                    status_word(d.status)
                ));
            }
        }
        s.push('\n');
    }
    files.push(("07-lands-in.md".to_string(), s));

    // areas
    for p in packages {
        let area = p
            .session
            .area
            .clone()
            .unwrap_or_else(|| p.session.slug.clone());
        let mut s = format!("# {}\n\n", one_line(&p.session.title));
        if let Some(h) = &p.session.hold_reason {
            s.push_str(&format!("> **Held:** {}\n\n", one_line(h)));
        }
        s.push_str(&format!(
            "Keys: {} live, {} covered. Proposed {}, needs reconfirm {}.\n\n",
            p.coverage.total, p.coverage.covered, p.coverage.proposed, p.coverage.needs_reconfirm
        ));
        let rules: Vec<&Decision> = p
            .decisions
            .iter()
            .filter(|d| d.status.is_live() && d.kind != "design")
            .collect();
        if !rules.is_empty() {
            s.push_str("## Rules and patterns owned here\n\n");
            for d in rules {
                let id = d
                    .alias
                    .clone()
                    .unwrap_or_else(|| format!("{area}/{}", d.reference));
                let file = if d.kind == "rule" {
                    "02-rules.md"
                } else {
                    "03-patterns.md"
                };
                s.push_str(&format!(
                    "- [{}](../{}#{}): {} ({})\n",
                    one_line(&id),
                    file,
                    anchor(&id),
                    one_line(&d.title),
                    status_word(d.status)
                ));
            }
            s.push('\n');
        }
        let decisions: Vec<&Decision> = p
            .decisions
            .iter()
            .filter(|d| d.status.is_live() && d.kind == "design")
            .collect();
        if !decisions.is_empty() {
            s.push_str("## Decisions\n\n");
            for d in decisions {
                let id = d
                    .alias
                    .clone()
                    .map(|a| format!("{a} · "))
                    .unwrap_or_default();
                s.push_str(&format!(
                    "### {}{}: {}\n\n*{}{}*\n\n**Chosen: {}.** {}\n\n",
                    id,
                    d.reference,
                    one_line(&d.title),
                    status_word(d.status),
                    d.repo
                        .as_deref()
                        .map(|r| format!(" · lands in {r}"))
                        .unwrap_or_default(),
                    one_line(&d.chosen.label),
                    one_line(&d.chosen.summary)
                ));
                for o in &d.rejected {
                    s.push_str(&format!(
                        "- Not **{}**: {}\n",
                        one_line(&o.label),
                        one_line(o.rejected_reason.as_deref().unwrap_or(""))
                    ));
                }
                if !d.context.trim().is_empty() {
                    s.push_str(&format!("\n{}\n", d.context.trim()));
                }
                s.push_str(&format!(
                    "\nAnswers: {}\n",
                    shown_links(p, &d.links).join(", ")
                ));
                if !d.refs.is_empty() {
                    let r: Vec<String> = d
                        .refs
                        .iter()
                        .map(|x| x.to_alias.clone().unwrap_or_else(|| x.to.clone()))
                        .collect();
                    s.push_str(&format!("Relies on: {}\n", r.join(", ")));
                }
                s.push('\n');
            }
        }
        let sheets: Vec<&Sheet> = p.sheets.iter().filter(|s| s.status.is_live()).collect();
        if !sheets.is_empty() {
            s.push_str("## Sheets\n\n");
            for sh in sheets {
                let id = sh
                    .alias
                    .clone()
                    .map(|a| format!("{a} · "))
                    .unwrap_or_default();
                s.push_str(&format!(
                    "### {}{}: {}\n\n*{} · {}*\n\n{}\n\n",
                    id,
                    sh.reference,
                    one_line(&sh.title),
                    sh.kind.as_str(),
                    status_word(sh.status),
                    sh.body.trim()
                ));
                if !sh.mermaid.trim().is_empty() {
                    s.push_str(&format!("```mermaid\n{}\n```\n\n", sh.mermaid.trim()));
                }
            }
        }
        s.push_str(
            "## Requirements\n\n| Ref | Key | Spec | Status | Text |\n|---|---|---|---|---|\n",
        );
        for req in p.requirements.iter().filter(|r| r.status.is_live()) {
            s.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                req.reference,
                req.key.as_deref().map(one_line).unwrap_or_default(),
                req.spec_status.map(spec_word).unwrap_or(""),
                status_word(req.status),
                one_line(&req.text)
            ));
        }
        files.push((format!("areas/{area}.md"), s));
    }
    files
}
