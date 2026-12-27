//! The working desk: everything around the package that the dashboard shows while a
//! session runs. Sections and their templates, open points (a question with options and
//! no choice yet), page entries (notes and front-end states), figures (PNG frames) and
//! the conversation between the agent and the developer.
//!
//! None of this is exported and none of it confirms anything. The rules that matter:
//!
//! * **An open point has no chosen option.** It holds a question and two or more
//!   options. The developer *answers* it (a `choice` message, bound to the point's
//!   content hash). The agent then records the real decision, with the reasons the other
//!   options lost, and links it as the point's resolution. Only the developer confirms
//!   that decision, through the existing confirm path.
//! * **Messages are append-only** (trigger). An agent posts `say` and `proposal`; the
//!   developer posts `say`, `choice` and `reply`. The schema refuses the other pairs, so
//!   an agent cannot answer for the developer even through a hand-written insert.
//! * **The agent reads what is new through [`Store::inbox`]**, which marks the developer's
//!   messages read so the dashboard can show whether the agent has seen them.

use crate::util::Ask as _;
use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::activity::{clear_activity_row, Activity};
use crate::begin;
use crate::error::{Result, StoreError};
use crate::model::*;
use crate::util::{hash_fields, now, now_secs, sha256_hex};
use crate::{session_id, touch, Store};

// ---------------------------------------------------------------------------- sections

/// The broad sections every session starts with, in board order. `group` is `shape` for
/// the four areas drawn under Shape.
pub const SECTIONS: [(&str, &str, &str); 10] = [
    ("problem", "Problem", "top"),
    ("today", "How it works today", "top"),
    ("frontend", "Front end", "shape"),
    ("backend", "Back end", "shape"),
    ("data", "Data", "shape"),
    ("workflows", "Workflows", "shape"),
    ("requirements", "Requirements", "top"),
    ("decisions", "Decisions", "top"),
    ("plan", "Plan & dependencies", "top"),
    ("delivery", "Delivery", "top"),
];

/// Page templates the agent can pick for a section.
pub const TEMPLATES: [&str; 5] = ["notes", "frontend", "backend", "requirements", "decisions"];

/// The section key a message can be tied to when it is about the whole record.
pub const BOARD: &str = "board";

pub fn is_section(key: &str) -> bool {
    SECTIONS.iter().any(|(k, _, _)| *k == key)
}

pub(crate) fn check_section(key: &str) -> Result<()> {
    if is_section(key) {
        Ok(())
    } else {
        Err(StoreError::Invalid(format!(
            "`{key}` is not a section; use one of: {}",
            SECTIONS.map(|s| s.0).join(", ")
        )))
    }
}

fn default_template(key: &str) -> &'static str {
    match key {
        "frontend" => "frontend",
        "backend" => "backend",
        "requirements" => "requirements",
        "decisions" => "decisions",
        _ => "notes",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SectionView {
    pub key: String,
    pub label: String,
    pub group: String,
    pub hidden: bool,
    pub template: String,
    /// Whether the agent picked the template, rather than it being the default.
    pub template_picked: bool,
    pub heading: String,
    pub intro: String,
    /// The agent's one line for the section's Board tile. Empty: the tile reads its items.
    pub summary: String,
}

/// A change to one section. `None` leaves a field as it is.
#[derive(Debug, Clone, Default)]
pub struct SectionUpdate {
    pub hidden: Option<bool>,
    pub template: Option<String>,
    pub heading: Option<String>,
    pub intro: Option<String>,
    pub summary: Option<String>,
}

// ------------------------------------------------------------------------- open points

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PointKind {
    Question,
    Scope,
}

impl PointKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PointKind::Question => "question",
            PointKind::Scope => "scope",
        }
    }
}

impl std::str::FromStr for PointKind {
    type Err = StoreError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "question" => Ok(PointKind::Question),
            "scope" => Ok(PointKind::Scope),
            other => Err(StoreError::Invalid(format!(
                "`{other}` is not one of: question, scope"
            ))),
        }
    }
}

/// Where an open point stands. Worked out, never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PointState {
    /// Waiting for the developer.
    Open,
    /// The developer answered; waiting for the agent to record the decision.
    Answered,
    /// A decision that is not withdrawn settles it.
    Resolved,
    Withdrawn,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PointOption {
    pub label: String,
    pub title: String,
    pub summary: String,
    /// What it costs, one point per line.
    pub cost: String,
    /// How hard it is to undo.
    pub undo: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Answer {
    pub option: String,
    pub note: String,
    pub at: String,
    /// Said in the conversation and confirmed on the desk: the words the agent noted.
    pub heard: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Point {
    #[serde(rename = "ref")]
    pub reference: String,
    /// The short label the conversation uses, e.g. `1a`. Defaults to the number.
    pub label: String,
    pub kind: PointKind,
    pub section: String,
    pub title: String,
    pub question: String,
    pub context: String,
    pub options: Vec<PointOption>,
    pub requirements: Vec<String>,
    pub state: PointState,
    pub answer: Option<Answer>,
    /// What the agent noted as their answer from the conversation, while it waits for their yes
    /// or no. The question is open until then.
    pub heard: Option<crate::Heard>,
    /// The agent's request to withdraw it, while it waits for their yes or no. The question and
    /// its answer stand until then.
    pub withdrawal: Option<crate::Withdrawal>,
    /// The decision recorded for it. None while the question is open, also when it is open again.
    pub resolved_by: Option<String>,
    /// Decisions that settled it and were withdrawn, oldest first.
    pub settled_before: Vec<SettledBefore>,
    pub withdrawn_reason: Option<String>,
    /// What a developer's answer is bound to.
    pub content_hash: String,
    pub created_at: String,
}

/// The option with this label. One written in the other case is found too, but only if none has
/// the label exactly: a question can have both `a` and `A`.
pub(crate) fn labelled<'a>(options: &'a [PointOption], label: &str) -> Option<&'a PointOption> {
    let label = label.trim();
    let exact = options.iter().find(|o| o.label.trim() == label);
    exact.or_else(|| {
        options
            .iter()
            .find(|o| o.label.trim().eq_ignore_ascii_case(label))
    })
}

/// The option a decision chooses, which it names by its label or by its title.
fn picked<'a>(options: &'a [PointOption], chosen: &str) -> Option<&'a PointOption> {
    let titled = |o: &&PointOption| o.title.trim().eq_ignore_ascii_case(chosen.trim());
    labelled(options, chosen).or_else(|| options.iter().find(titled))
}

/// What a question is called: its label, or its number.
fn point_label(label: &str, num: i64) -> String {
    match label {
        "" => num.to_string(),
        label => label.to_string(),
    }
}

impl Point {
    /// Whether it waits for the developer: for an answer, or for their yes or no to withdrawing it.
    pub fn needs_you(&self) -> bool {
        self.state == PointState::Open || self.withdrawal.is_some()
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SettledBefore {
    /// The one that was withdrawn, which may have replaced the one first recorded.
    pub decision: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct NewPoint {
    pub label: String,
    pub kind: PointKind,
    pub section: String,
    pub title: String,
    pub question: String,
    pub context: String,
    pub options: Vec<PointOption>,
    pub requirements: Vec<String>,
}

fn point_hash(
    kind: PointKind,
    title: &str,
    question: &str,
    context: &str,
    options: &[PointOption],
    reqs: &[String],
) -> String {
    let opts: Vec<String> = options
        .iter()
        .map(|o| {
            [&o.label, &o.title, &o.summary, &o.cost, &o.undo]
                .map(|s| s.as_str())
                .join("|")
        })
        .collect();
    let mut reqs = reqs.to_vec();
    reqs.sort();
    hash_fields(&[
        "point",
        kind.as_str(),
        title,
        question,
        context,
        &opts.join("\u{1f}"),
        &reqs.join(","),
    ])
}

// ----------------------------------------------------------------- entries and figures

/// The agent's label on an entry or figure. Agent-set in v1: it says what the agent
/// believes, and is not a confirmation.
pub const TAGS: [&str; 5] = ["", "agreed", "open", "gap", "info"];

fn check_tag(tag: &str) -> Result<()> {
    if TAGS.contains(&tag) {
        Ok(())
    } else {
        Err(StoreError::Invalid(format!(
            "`{tag}` is not a tag; use agreed, open, gap or info"
        )))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    #[serde(rename = "ref")]
    pub reference: String,
    pub section: String,
    /// `note` (a line on a page or board tile) or `state` (a row in a states table).
    pub kind: String,
    pub text: String,
    /// Who agreed it, where it lives, what it waits on.
    pub detail: String,
    pub tag: String,
    pub point: Option<String>,
    pub withdrawn_reason: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewEntry {
    pub section: String,
    pub kind: String,
    pub text: String,
    pub detail: String,
    pub tag: String,
    pub point: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct EntryUpdate {
    pub text: Option<String>,
    pub detail: Option<String>,
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Figure {
    #[serde(rename = "ref")]
    pub reference: String,
    pub section: String,
    pub title: String,
    pub caption: String,
    pub tag: String,
    pub sha256: String,
    pub bytes: i64,
    pub withdrawn_reason: Option<String>,
    /// The open point the frame shows, if the agent said so. The Conversation view puts it
    /// beside that point's thread.
    pub point: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewFigure {
    pub section: String,
    pub title: String,
    pub caption: String,
    pub tag: String,
    pub png: Vec<u8>,
    pub point: Option<String>,
}

/// Figures are shown in a browser, so they are held to what a browser will draw from a
/// PNG and nothing else, at a size a page can carry.
pub const MAX_FIGURE_BYTES: usize = 8 * 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

// ---------------------------------------------------------------------------- messages

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    /// Plain words, either way.
    Say,
    /// The agent proposes a change; the developer accepts, asks for a change, or defers.
    Proposal,
    /// The developer answers an open point with one of its options.
    Choice,
    /// The developer's verdict on a proposal.
    Reply,
}

impl MessageKind {
    fn as_str(self) -> &'static str {
        match self {
            MessageKind::Say => "say",
            MessageKind::Proposal => "proposal",
            MessageKind::Choice => "choice",
            MessageKind::Reply => "reply",
        }
    }
    fn parse(s: &str) -> Result<Self> {
        match s {
            "say" => Ok(MessageKind::Say),
            "proposal" => Ok(MessageKind::Proposal),
            "choice" => Ok(MessageKind::Choice),
            "reply" => Ok(MessageKind::Reply),
            other => Err(StoreError::Invalid(format!(
                "unknown message kind `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Accept,
    Change,
    NotNow,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Accept => "accept",
            Verdict::Change => "change",
            Verdict::NotNow => "not_now",
        }
    }
}

impl std::str::FromStr for Verdict {
    type Err = StoreError;
    fn from_str(s: &str) -> Result<Self> {
        match s {
            "accept" => Ok(Verdict::Accept),
            "change" => Ok(Verdict::Change),
            "not_now" => Ok(Verdict::NotNow),
            other => Err(StoreError::Invalid(format!(
                "`{other}` is not one of: accept, change, not_now"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Message {
    pub id: i64,
    pub author: Author,
    pub kind: MessageKind,
    /// A section key, or `board` for the whole record.
    pub section: String,
    /// The item it is about, e.g. `Q-2`, `R-5` or `S-1`.
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub title: String,
    pub body: String,
    /// For a proposal: the sections it would change.
    pub touches: Vec<String>,
    /// For a choice: the option label chosen.
    pub option: Option<String>,
    pub reply_to: Option<i64>,
    pub verdict: Option<Verdict>,
    /// For a developer's message: whether the agent has read it through `inbox`.
    pub read: bool,
    /// For a proposal: the developer's latest verdict on it, if any.
    pub answered: Option<Verdict>,
    /// Why the agent posted it, in its words ("corrected question"). Empty: the dashboard
    /// works one out.
    pub label: String,
    /// For a developer's message, what it is for beyond its kind: `not_why` sends a
    /// decision's write-up back (the ref is the decision). Empty otherwise.
    pub intent: String,
    pub created_at: String,
    /// The Mac whose page it was written on, when Macs are joined.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac_name: Option<String>,
    /// `false`: that Mac had no right to sign off, so this is no approval, whatever it says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<bool>,
}

/// What the agent posts through the CLI.
#[derive(Debug, Clone)]
pub struct AgentMessage {
    pub section: String,
    pub reference: Option<String>,
    pub body: String,
    /// Set for a proposal.
    pub proposal: Option<Proposal>,
    /// A few words on why it is there, e.g. "corrected question".
    pub label: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Proposal {
    pub title: String,
    pub touches: Vec<String>,
}

/// What the developer posts through the dashboard.
#[derive(Debug, Clone)]
pub enum DeveloperMessage {
    Say {
        section: String,
        reference: Option<String>,
        body: String,
    },
    /// Answer an open point. `hash` is the point's content hash as shown.
    Choice {
        point: String,
        option: String,
        hash: String,
        note: String,
    },
    Reply {
        to: i64,
        verdict: Verdict,
        body: String,
    },
    /// "That's not why": the decision's write-up does not say why the developer chose it.
    /// It goes back to the agent with the note; the choice itself stands. `hash` is the
    /// decision's content hash as shown, so a write-up that changed meanwhile is refused.
    NotWhy {
        decision: String,
        hash: String,
        note: String,
    },
}

/// The intent of a "That's not why" message.
pub const NOT_WHY: &str = "not_why";
/// The intent of an agent's suggestion that the session is done. The outcome it suggests
/// is in `option`, its reason in the body. Only the developer can act on it.
pub const SUGGEST_CLOSE: &str = "suggest_close";

/// kind, section, ref, body, option, point hash, reply to, verdict
type MessageRow = (
    MessageKind,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<Verdict>,
);

// ------------------------------------------------------------------------- desk view

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CriterionState {
    /// A live sheet or decision satisfies it.
    Covered,
    /// Nothing satisfies it yet, but an open point is about it.
    Open,
    /// Nothing satisfies it and nothing is in hand.
    Gap,
}

#[derive(Debug, Clone, Serialize)]
pub struct Where {
    #[serde(rename = "ref")]
    pub reference: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CriterionView {
    #[serde(rename = "ref")]
    pub reference: String,
    pub state: CriterionState,
    /// What covers it, or the open points about it.
    pub r#where: Vec<Where>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Counts {
    pub decisions: usize,
    pub open_points: usize,
    pub scope_questions: usize,
    pub gaps: usize,
    pub covered: usize,
    pub total: usize,
    /// Live items waiting for the developer: to confirm, or to say whether they go.
    pub to_confirm: usize,
    /// Everything waiting on the developer: open points they have not answered, plus
    /// [`Counts::to_confirm`]. One rule for the sessions list, the Board and the strip.
    pub needs_you: usize,
}

/// The one "needs you" rule: open points nobody has answered or that would be withdrawn, and every live requirement,
/// sheet and decision that is proposed, needs confirming again or would be withdrawn.
pub fn needs_you(points: &[Point], pkg: &Package) -> usize {
    points.iter().filter(|p| p.needs_you()).count() + pkg.to_confirm()
}

/// Whether the agent is keeping up with the developer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    /// The developer said something the agent has not read.
    Unread,
    /// The agent read it and has not answered since.
    Working,
    /// The agent spoke last, or nobody has spoken.
    WaitingForYou,
}

#[derive(Debug, Clone, Serialize)]
pub struct Desk {
    pub sections: Vec<SectionView>,
    pub points: Vec<Point>,
    pub entries: Vec<Entry>,
    pub figures: Vec<Figure>,
    pub messages: Vec<Message>,
    pub criteria: Vec<CriterionView>,
    pub counts: Counts,
    pub agent: AgentState,
    /// What the agent is doing now, for the top bar.
    pub activity: Activity,
    /// Every close and reopen, oldest first.
    pub closes: Vec<SessionEvent>,
}

// ------------------------------------------------------------------------------ refs

/// How long a message label may be: a few words, for an eyebrow.
pub const MAX_LABEL_CHARS: usize = 40;

/// One line of text, trimmed. An empty string clears a field.
fn one_line(s: &str) -> Result<String> {
    let s = s.trim();
    if s.contains('\n') {
        return Err(StoreError::Invalid("keep it to one line".into()));
    }
    Ok(s.to_string())
}

/// Whether a note reads as a place in the code: `path:line` or `path:start-end`, where the
/// path has a file extension, e.g. `src/main.rs:466-496`.
pub fn is_code_ref(s: &str) -> bool {
    let Some((path, lines)) = s.rsplit_once(':') else {
        return false;
    };
    let file = path.rsplit('/').next().unwrap_or(path);
    let path_ok = !path.is_empty()
        && !path.contains(char::is_whitespace)
        && file.contains('.')
        && !file.ends_with('.');
    let mut parts = lines.splitn(2, '-');
    let num =
        |p: Option<&str>| p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let first = parts.next();
    let lines_ok = num(first) && parts.next().is_none_or(|p| num(Some(p)));
    path_ok && lines_ok
}

fn parse_desk_ref(s: &str, prefix: char) -> Result<i64> {
    let s = s.trim();
    let bad = || StoreError::Invalid(format!("`{s}` is not a ref like {prefix}-1"));
    let (p, n) = s.split_once('-').ok_or_else(bad)?;
    if !p.eq_ignore_ascii_case(&prefix.to_string()) {
        return Err(bad());
    }
    n.parse::<i64>().ok().filter(|n| *n > 0).ok_or_else(bad)
}

fn next_num(tx: &Connection, table: &str, sid: i64) -> Result<i64> {
    Ok(tx.query_row(
        &format!("SELECT coalesce(max(num), 0) + 1 FROM {table} WHERE session_id = ?1"),
        [sid],
        |r| r.get(0),
    )?)
}

fn point_id(tx: &Connection, sid: i64, reference: &str) -> Result<i64> {
    let num = parse_desk_ref(reference, 'Q')?;
    tx.ask(
        "SELECT id FROM points WHERE session_id = ?1 AND num = ?2",
        params![sid, num],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound(format!("open point {reference}")))
}

/// Whether a message may point at this ref: an item in the session.
pub(crate) fn check_message_ref(store: &Store, slug: &str, reference: &str) -> Result<String> {
    let r = reference.trim();
    let upper = r.to_ascii_uppercase();
    let known = match upper.chars().next() {
        Some('R') => store
            .package(slug)?
            .requirements
            .iter()
            .any(|x| x.reference == upper),
        Some('S') => store
            .package(slug)?
            .sheets
            .iter()
            .any(|x| x.reference == upper),
        Some('D') => store
            .package(slug)?
            .decisions
            .iter()
            .any(|x| x.reference == upper),
        Some('Q') | Some('E') | Some('F') => {
            let d = store.desk(slug)?;
            d.points.iter().any(|x| x.reference == upper)
                || d.entries.iter().any(|x| x.reference == upper)
                || d.figures.iter().any(|x| x.reference == upper)
        }
        _ => false,
    };
    if known {
        Ok(upper)
    } else {
        Err(StoreError::NotFound(format!("{r} in this session")))
    }
}

/// The decision that stands now for `id`: itself, or the last that replaced it. A question is
/// settled as long as this one is not withdrawn, and this is the one place that decides it.
struct Stands {
    id: i64,
    reference: String,
    withdrawn: Option<String>,
}

fn stands(c: &Connection, mut id: i64) -> Result<Stands> {
    loop {
        let (num, by, withdrawn): (i64, Option<i64>, Option<String>) = c.ask(
            "SELECT num, superseded_by, withdrawn_reason FROM decisions WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        match by {
            // What replaces a decision is always newer, so this ends.
            Some(next) if next > id => id = next,
            _ => {
                return Ok(Stands {
                    id,
                    reference: format!("D-{num}"),
                    withdrawn,
                })
            }
        }
    }
}

/// A question that is open again because the decision that settled it was withdrawn.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OpenAgain {
    pub question: String,
    /// What the developer chose, which still stands: the agent writes the next decision. Without
    /// a choice, the question waits for the developer.
    pub choice: Option<String>,
}

impl std::fmt::Display for OpenAgain {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} is open again.", self.question)?;
        match &self.choice {
            Some(o) => write!(
                f,
                " The developer's choice {o} still stands: write a new decision for it."
            ),
            None => Ok(()),
        }
    }
}

/// The option the developer chose last on a question.
fn last_choice(c: &Connection, sid: i64, question: &str) -> Result<Option<String>> {
    Ok(c.ask(
        "SELECT option FROM messages
         WHERE session_id = ?1 AND kind = 'choice' AND ref = ?2 ORDER BY id DESC LIMIT 1",
        params![sid, question],
        |r| r.get(0),
    )
    .optional()?)
}

/// A question that a decision settles, or would settle, with another option than the developer
/// chose. Only a replacement can: see [`Store::resolve_point`].
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OtherChoice {
    /// The question's label, e.g. `1a`.
    pub point: String,
    /// The option they chose.
    pub chose: String,
    /// The option the decision chooses. None if it names none of the question's.
    pub decides: Option<String>,
}

/// Mark each decision that waits for the developer and settles a question with another option than
/// the one they chose last, itself or once it replaces the one that settles it now.
pub(crate) fn mark_other_choices(
    c: &Connection,
    sid: i64,
    decisions: &mut [Decision],
) -> Result<()> {
    let points: Vec<(i64, i64, String, i64)> = c
        .prepare_cached(
            "SELECT id, num, label, resolved_by FROM points
             WHERE session_id = ?1 AND resolved_by IS NOT NULL AND withdrawn_reason IS NULL ORDER BY num",
        )?
        .query_map([sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, num, label, by) in points {
        let now = stands(c, by)?;
        let Some(chose) = last_choice(c, sid, &format!("Q-{num}"))? else {
            continue;
        };
        if now.withdrawn.is_some() {
            continue;
        }
        let options: Vec<PointOption> = c
            .prepare_cached(
                "SELECT label, title FROM point_options WHERE point_id = ?1 ORDER BY position",
            )?
            .query_map([id], |r| {
                Ok(PointOption {
                    label: r.get(0)?,
                    title: r.get(1)?,
                    summary: String::new(),
                    cost: String::new(),
                    undo: String::new(),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        for d in decisions.iter_mut() {
            let settles = d.reference == now.reference
                || d.replaces
                    .as_ref()
                    .is_some_and(|r| r.reference == now.reference);
            if !settles || !matches!(d.status, Status::Proposed | Status::NeedsReconfirm) {
                continue;
            }
            let decides = picked(&options, &d.chosen.label).map(|o| o.label.clone());
            if decides.as_ref() != Some(&chose) {
                d.other_choice.push(OtherChoice {
                    point: point_label(&label, num),
                    chose: chose.clone(),
                    decides,
                });
            }
        }
    }
    for d in decisions.iter_mut().filter(|d| !d.other_choice.is_empty()) {
        let mut parts = Vec::new();
        for o in &d.other_choice {
            let decides = o.decides.as_deref();
            let named = if decides.is_some() { "yes" } else { "no" };
            parts.extend([
                o.point.as_str(),
                &o.chose,
                named,
                decides.unwrap_or_default(),
            ]);
        }
        d.noted_hash = Some(format!("{}+{}", d.content_hash, hash_fields(&parts)));
    }
    Ok(())
}

/// The questions that are open again because decision `id` was withdrawn.
pub(crate) fn opened_by(c: &Connection, sid: i64, id: i64) -> Result<Vec<OpenAgain>> {
    let points: Vec<(i64, i64)> = c
        .prepare_cached(
            "SELECT num, resolved_by FROM points
             WHERE session_id = ?1 AND resolved_by IS NOT NULL AND withdrawn_reason IS NULL ORDER BY num",
        )?
        .query_map([sid], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut open = Vec::new();
    for (num, by) in points {
        let now = stands(c, by)?;
        if now.id == id && now.withdrawn.is_some() {
            let question = format!("Q-{num}");
            let choice = last_choice(c, sid, &question)?;
            open.push(OpenAgain { question, choice });
        }
    }
    Ok(open)
}

// ------------------------------------------------------------------------------ store

impl Store {
    /// The questions that are open again because this decision was withdrawn.
    pub fn questions_opened_by(&self, slug: &str, decision: &str) -> Result<Vec<OpenAgain>> {
        let ItemRef::Decision(num) = ItemRef::parse(decision)? else {
            return Ok(vec![]);
        };
        let sid = session_id(&self.conn, slug)?;
        let id = self.conn.ask(
            "SELECT id FROM decisions WHERE session_id = ?1 AND num = ?2",
            params![sid, num],
            |r| r.get(0),
        )?;
        opened_by(&self.conn, sid, id)
    }

    /// Change a section: hide or show it, pick its template, set its heading or intro.
    pub fn set_section(&mut self, slug: &str, key: &str, up: SectionUpdate) -> Result<SectionView> {
        check_section(key)?;
        if let Some(t) = &up.template {
            if !TEMPLATES.contains(&t.as_str()) {
                return Err(StoreError::Invalid(format!(
                    "`{t}` is not a template; use one of: {}",
                    TEMPLATES.join(", ")
                )));
            }
        }
        let summary = up.summary.map(|s| one_line(&s)).transpose()?;
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        tx.execute(
            "INSERT INTO sections (session_id, key) VALUES (?1, ?2) ON CONFLICT (session_id, key) DO NOTHING",
            params![sid, key],
        )?;
        tx.execute(
            "UPDATE sections SET
                hidden = coalesce(?3, hidden),
                template = coalesce(?4, template),
                heading = coalesce(?5, heading),
                intro = coalesce(?6, intro),
                summary = coalesce(?7, summary)
             WHERE session_id = ?1 AND key = ?2",
            params![
                sid,
                key,
                up.hidden.map(i64::from),
                up.template,
                up.heading.map(|s| s.trim().to_string()),
                up.intro.map(|s| s.trim().to_string()),
                summary,
            ],
        )?;
        touch(&tx, sid)?;
        tx.commit()?;
        self.desk(slug)?
            .sections
            .into_iter()
            .find(|s| s.key == key)
            .ok_or_else(|| StoreError::NotFound(format!("section {key}")))
    }

    /// Put a question to the developer: two or more options, none chosen.
    pub fn add_point(&mut self, slug: &str, new: NewPoint) -> Result<String> {
        check_section(&new.section)?;
        if new.title.trim().is_empty() || new.question.trim().is_empty() {
            return Err(StoreError::Invalid(
                "an open point needs a short title and the question".into(),
            ));
        }
        if new.options.len() < 2 {
            return Err(StoreError::Invalid(
                "an open point needs at least two options to choose between".into(),
            ));
        }
        let mut seen = HashSet::new();
        for o in &new.options {
            if o.label.trim().is_empty() || o.title.trim().is_empty() {
                return Err(StoreError::Invalid(
                    "every option needs a label and a title: `A: title`".into(),
                ));
            }
            if !seen.insert(o.label.trim().to_string()) {
                return Err(StoreError::Invalid(format!(
                    "option `{}` is listed twice",
                    o.label
                )));
            }
        }
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let mut req_ids = Vec::new();
        for r in &new.requirements {
            let ItemRef::Requirement(n) =
                ItemRef::parse(r).map_err(|_| StoreError::UnknownRequirement(r.clone()))?
            else {
                return Err(StoreError::UnknownRequirement(r.clone()));
            };
            let (id, withdrawn): (i64, Option<String>) = tx
                .ask(
                    "SELECT id, withdrawn_reason FROM requirements WHERE session_id = ?1 AND num = ?2",
                    params![sid, n],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
                .ok_or_else(|| StoreError::UnknownRequirement(r.clone()))?;
            if withdrawn.is_some() {
                return Err(StoreError::RequirementWithdrawn(r.clone()));
            }
            if !req_ids.contains(&id) {
                req_ids.push(id);
            }
        }
        let num = next_num(&tx, "points", sid)?;
        tx.execute(
            "INSERT INTO points (session_id, num, label, kind, section, title, question, context, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                sid,
                num,
                new.label.trim(),
                new.kind.as_str(),
                new.section,
                new.title.trim(),
                new.question.trim(),
                new.context.trim(),
                now()
            ],
        )?;
        let pid = tx.last_insert_rowid();
        for (i, o) in new.options.iter().enumerate() {
            tx.execute(
                "INSERT INTO point_options (point_id, position, label, title, summary, cost, undo)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    pid,
                    i as i64,
                    o.label.trim(),
                    o.title.trim(),
                    o.summary.trim(),
                    o.cost.trim(),
                    o.undo.trim()
                ],
            )?;
        }
        for rid in req_ids {
            tx.execute(
                "INSERT INTO point_reqs (point_id, requirement_id) VALUES (?1, ?2)",
                params![pid, rid],
            )?;
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(format!("Q-{num}"))
    }

    /// Add a decision, and with `resolves` settle that open point with it: both or neither.
    pub fn decide(
        &mut self,
        slug: &str,
        new: NewDecision,
        resolves: Option<&str>,
    ) -> Result<String> {
        self.whole(|s| {
            // Whether it can be settled at all is said before anything about the decision.
            if let Some(q) = resolves {
                s.may_settle(slug, q, &new.chosen.label)?;
            }
            let d = s.add_decision(slug, new)?;
            if let Some(q) = resolves {
                s.resolve_point(slug, q, &d)?;
            }
            Ok(d)
        })
    }

    /// Record that a decision settles an open point. The decision is the agent's record
    /// of the developer's answer, with the reasons the other options lost; it is
    /// confirmed, like any decision, only by the developer.
    ///
    /// Only their own answer lets a decision settle it, and the decision chooses that option.
    pub fn resolve_point(&mut self, slug: &str, point: &str, decision: &str) -> Result<()> {
        let decision = ItemRef::parse(decision)?;
        if !matches!(decision, ItemRef::Decision(_)) {
            return Err(StoreError::Invalid(format!("{decision} is not a decision")));
        }
        let decision = decision.to_string();
        self.whole(|s| {
            let d = s
                .package(slug)?
                .decisions
                .into_iter()
                .find(|d| d.reference == decision && d.status.is_live())
                .ok_or_else(|| StoreError::NotFound(format!("live decision {decision}")))?;
            s.may_settle(slug, point, &d.chosen.label)?;
            let tx = begin(&mut s.conn)?;
            let sid = session_id(&tx, slug)?;
            let pid = point_id(&tx, sid, point)?;
            // What settled it before no longer does, or it could not be settled now.
            tx.execute(
                "INSERT INTO settled_before (point_id, decision_id, until)
                 SELECT id, resolved_by, ?2 FROM points WHERE id = ?1 AND resolved_by IS NOT NULL",
                params![pid, now()],
            )?;
            tx.execute(
                "UPDATE points SET resolved_by =
                    (SELECT id FROM decisions WHERE session_id = ?2 AND 'D-' || num = ?3)
                 WHERE id = ?1",
                params![pid, sid, decision],
            )?;
            crate::withdrawal::drop_waiting(&tx, pid)?;
            touch(&tx, sid)?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Whether a decision that chooses this option can settle the point. If not, why.
    fn may_settle(&self, slug: &str, point: &str, chosen: &str) -> Result<()> {
        let p = self.point(slug, point)?;
        let q = &p.reference;
        let answer = match p.state {
            PointState::Resolved => return Err(StoreError::NotLive(q.clone(), "already resolved")),
            PointState::Withdrawn => return Err(StoreError::NotLive(q.clone(), "withdrawn")),
            PointState::Open | PointState::Answered => p.answer,
        };
        let Some(answer) = answer else {
            return Err(StoreError::Invalid(match p.heard {
                Some(_) => format!("What the developer said about {q} waits for their yes on the desk. A decision can settle it once they have answered."),
                None => format!("{q} has no answer from the developer yet. Ask on the desk, or record what they said in the conversation with `point heard`. A decision can settle it once they have answered."),
            }));
        };
        match picked(&p.options, chosen) {
            Some(o) if o.label == answer.option => Ok(()),
            Some(o) => Err(StoreError::Invalid(format!(
                "The developer chose {} on {q}, and this decision chooses {}. Record the option they chose, or ask again.",
                answer.option, o.label
            ))),
            None => Err(StoreError::Invalid(format!(
                "The developer chose {0} on {q}, and this decision doesn't say which option it chooses. Write it as `--chosen \"{0}: …\"`.",
                answer.option
            ))),
        }
    }

    /// One open point, by its ref.
    pub(crate) fn point(&self, slug: &str, point: &str) -> Result<Point> {
        let wanted = format!("Q-{}", parse_desk_ref(point, 'Q')?);
        self.desk(slug)?
            .points
            .into_iter()
            .find(|p| p.reference == wanted)
            .ok_or_else(|| StoreError::NotFound(format!("open point {point}")))
    }

    pub fn add_entry(&mut self, slug: &str, new: NewEntry) -> Result<String> {
        check_section(&new.section)?;
        check_tag(&new.tag)?;
        if !matches!(new.kind.as_str(), "note" | "state") {
            return Err(StoreError::Invalid(format!(
                "`{}` is not an entry kind; use note or state",
                new.kind
            )));
        }
        if new.text.trim().is_empty() {
            return Err(StoreError::Invalid("an entry needs text".into()));
        }
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let pid = match &new.point {
            Some(p) => Some(point_id(&tx, sid, p)?),
            None => None,
        };
        let num = next_num(&tx, "entries", sid)?;
        let at = now();
        tx.execute(
            "INSERT INTO entries (session_id, num, section, kind, text, detail, tag, point_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                sid,
                num,
                new.section,
                new.kind,
                new.text.trim(),
                new.detail.trim(),
                new.tag,
                pid,
                at
            ],
        )?;
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(format!("E-{num}"))
    }

    pub fn set_entry(&mut self, slug: &str, reference: &str, up: EntryUpdate) -> Result<()> {
        if let Some(t) = &up.tag {
            check_tag(t)?;
        }
        if up.text.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(StoreError::Invalid("an entry needs text".into()));
        }
        let num = parse_desk_ref(reference, 'E')?;
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let changed = tx.execute(
            "UPDATE entries SET text = coalesce(?3, text), detail = coalesce(?4, detail), tag = coalesce(?5, tag), updated_at = ?6
             WHERE session_id = ?1 AND num = ?2 AND withdrawn_reason IS NULL",
            params![
                sid,
                num,
                up.text.map(|s| s.trim().to_string()),
                up.detail.map(|s| s.trim().to_string()),
                up.tag,
                now()
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("live entry {reference}")));
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(())
    }

    pub fn add_figure(&mut self, slug: &str, new: NewFigure) -> Result<String> {
        check_section(&new.section)?;
        check_tag(&new.tag)?;
        if new.title.trim().is_empty() {
            return Err(StoreError::Invalid("a figure needs a title".into()));
        }
        if !new.png.starts_with(&PNG_SIGNATURE) {
            return Err(StoreError::Invalid(
                "a figure must be a PNG file (export the frame from pen as PNG)".into(),
            ));
        }
        if new.png.len() > MAX_FIGURE_BYTES {
            return Err(StoreError::Invalid(format!(
                "a figure must be at most {} MiB",
                MAX_FIGURE_BYTES / 1024 / 1024
            )));
        }
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let num = next_num(&tx, "figures", sid)?;
        let pid = match &new.point {
            Some(p) => Some(point_id(&tx, sid, p)?),
            None => None,
        };
        tx.execute(
            "INSERT INTO figures (session_id, num, section, title, caption, tag, png, sha256, created_at, point_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                sid,
                num,
                new.section,
                new.title.trim(),
                new.caption.trim(),
                new.tag,
                new.png,
                sha256_hex(&new.png),
                now(),
                pid
            ],
        )?;
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(format!("F-{num}"))
    }

    pub fn set_figure(
        &mut self,
        slug: &str,
        reference: &str,
        caption: Option<String>,
        tag: Option<String>,
    ) -> Result<()> {
        if let Some(t) = &tag {
            check_tag(t)?;
        }
        let num = parse_desk_ref(reference, 'F')?;
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let changed = tx.execute(
            "UPDATE figures SET caption = coalesce(?3, caption), tag = coalesce(?4, tag)
             WHERE session_id = ?1 AND num = ?2 AND withdrawn_reason IS NULL",
            params![sid, num, caption.map(|s| s.trim().to_string()), tag],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("live figure {reference}")));
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(())
    }

    /// Say which open point a figure shows, so the Conversation view puts it beside that
    /// point. Not hashed; the figure itself does not change.
    pub fn set_figure_point(&mut self, slug: &str, reference: &str, point: &str) -> Result<()> {
        let num = parse_desk_ref(reference, 'F')?;
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let pid = point_id(&tx, sid, point)?;
        let changed = tx.execute(
            "UPDATE figures SET point_id = ?3 WHERE session_id = ?1 AND num = ?2 AND withdrawn_reason IS NULL",
            params![sid, num, pid],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("live figure {reference}")));
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(())
    }

    /// Note where something lives in the code, as `path:line` or `path:start-end`. It is a
    /// page entry like any other note, so it shows on the page and its Board tile; the
    /// back-end page lists these under its diagram.
    pub fn add_code_ref(
        &mut self,
        slug: &str,
        section: &str,
        at: &str,
        note: &str,
        point: Option<String>,
    ) -> Result<String> {
        let at = at.trim();
        if !is_code_ref(at) {
            return Err(StoreError::Invalid(format!(
                "`{at}` is not a code ref; write it as path:line or path:start-end, e.g. src/main.rs:466-496"
            )));
        }
        self.add_entry(
            slug,
            NewEntry {
                section: section.to_string(),
                kind: "note".into(),
                text: at.to_string(),
                detail: note.trim().to_string(),
                tag: String::new(),
                point,
            },
        )
    }

    /// Put a sheet on a section's page (e.g. the back-end diagram). Not part of the
    /// sheet's content hash, so it does not reopen a confirmed sheet.
    pub fn set_sheet_section(&mut self, slug: &str, reference: &str, section: &str) -> Result<()> {
        check_section(section)?;
        let ItemRef::Sheet(num) = ItemRef::parse(reference)? else {
            return Err(StoreError::Invalid(format!("{reference} is not a sheet")));
        };
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        let changed = tx.execute(
            "UPDATE sheets SET section = ?3 WHERE session_id = ?1 AND num = ?2",
            params![sid, num, section],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(reference.to_string()));
        }
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(())
    }

    /// The PNG bytes of a figure.
    pub fn figure_png(&self, slug: &str, reference: &str) -> Result<Vec<u8>> {
        let num = parse_desk_ref(reference, 'F')?;
        let sid = session_id(&self.conn, slug)?;
        self.conn
            .ask(
                "SELECT png FROM figures WHERE session_id = ?1 AND num = ?2",
                params![sid, num],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("figure {reference}")))
    }

    /// Withdraw an open point, entry or figure (`Q-n`, `E-n`, `F-n`), keeping it.
    pub fn withdraw_desk_item(
        &mut self,
        slug: &str,
        reference: &str,
        reason: &str,
    ) -> Result<bool> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Err(StoreError::Invalid("withdrawing needs a reason".into()));
        }
        let first = reference
            .trim()
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase());
        let (table, num) = match first {
            Some('Q') => ("points", parse_desk_ref(reference, 'Q')?),
            Some('E') => ("entries", parse_desk_ref(reference, 'E')?),
            Some('F') => ("figures", parse_desk_ref(reference, 'F')?),
            _ => {
                return Err(StoreError::Invalid(format!(
                    "`{reference}` is not an open point, entry or figure"
                )))
            }
        };
        self.whole(|s| {
            if table == "points" {
                let p = s.point(slug, reference)?;
                let q = &p.reference;
                match p.state {
                    PointState::Answered => {
                        s.ask_to_withdraw(slug, q, reason)?;
                        return Ok(false);
                    }
                    PointState::Open if p.heard.is_some() => {
                        return Err(StoreError::Invalid(format!("What the developer said about {q} waits for their yes or no on the desk, so it can't be withdrawn. Ask them.")))
                    }
                    PointState::Open => {}
                    PointState::Resolved | PointState::Withdrawn => {
                        return Err(StoreError::NotFound(format!("live item {reference}")))
                    }
                }
            }
            let tx = begin(&mut s.conn)?;
            let sid = session_id(&tx, slug)?;
            let changed = tx.execute(
                &format!("UPDATE {table} SET withdrawn_reason = ?3 WHERE session_id = ?1 AND num = ?2 AND withdrawn_reason IS NULL"),
                params![sid, num, reason],
            )?;
            if changed == 0 {
                return Err(StoreError::NotFound(format!("live item {reference}")));
            }
            touch(&tx, sid)?;
            tx.commit()?;
            Ok(true)
        })
    }

    /// The agent says something, tied to a section (or `board`) and optionally an item.
    /// There is no way to post as the developer from here.
    pub fn agent_says(&mut self, slug: &str, m: AgentMessage) -> Result<i64> {
        if m.section != BOARD {
            check_section(&m.section)?;
        }
        let reference = match &m.reference {
            Some(r) => Some(check_message_ref(self, slug, r)?),
            None => None,
        };
        let (kind, title, touches) = match &m.proposal {
            Some(p) => {
                if p.title.trim().is_empty() {
                    return Err(StoreError::Invalid("a proposal needs a title".into()));
                }
                for t in &p.touches {
                    check_section(t)?;
                }
                (
                    MessageKind::Proposal,
                    p.title.trim().to_string(),
                    p.touches.join(","),
                )
            }
            None => (MessageKind::Say, String::new(), String::new()),
        };
        if m.body.trim().is_empty() && m.proposal.is_none() {
            return Err(StoreError::Invalid(
                "say something: the message is empty".into(),
            ));
        }
        let label = match &m.label {
            Some(l) => {
                let l = one_line(l)?;
                if l.chars().count() > MAX_LABEL_CHARS {
                    return Err(StoreError::Invalid(format!(
                        "a label is a few words, at most {MAX_LABEL_CHARS} characters"
                    )));
                }
                l
            }
            None => String::new(),
        };
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        tx.execute(
            "INSERT INTO messages (session_id, author, kind, section, ref, title, body, touches, created_at, label)
             VALUES (?1, 'agent', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![sid, kind.as_str(), m.section, reference, title, m.body.trim(), touches, now(), label],
        )?;
        let id = tx.last_insert_rowid();
        // Saying something ends whatever the agent said it was doing.
        clear_activity_row(&tx, sid)?;
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(id)
    }

    /// The agent suggests the session is done, with how it ended and why. It closes
    /// nothing: it shows as a card and a chip that open the developer's Close sheet.
    pub fn suggest_close(&mut self, slug: &str, outcome: Outcome, reason: &str) -> Result<i64> {
        let reason = one_line(reason)?;
        if reason.is_empty() {
            return Err(StoreError::Invalid(
                "say why it is done, e.g. --reason \"PR #18 merged\"".into(),
            ));
        }
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        tx.execute(
            "INSERT INTO messages (session_id, author, kind, section, body, option, created_at, intent)
             VALUES (?1, 'agent', 'say', ?2, ?3, ?4, ?5, ?6)",
            params![sid, BOARD, reason, outcome.as_str(), now(), SUGGEST_CLOSE],
        )?;
        let id = tx.last_insert_rowid();
        clear_activity_row(&tx, sid)?;
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(id)
    }

    /// The developer writes in the dashboard. Only the server's developer path calls this.
    ///
    /// A choice is bound to the open point as it was shown: if the agent changed or
    /// resolved it since, the answer is refused with [`StoreError::Changed`] and nothing
    /// is written.
    pub fn developer_says(&mut self, slug: &str, m: DeveloperMessage) -> Result<i64> {
        self.ensure_open(slug)?;
        let at = now();
        let mut intent = "";
        let row: MessageRow = match m {
            DeveloperMessage::NotWhy {
                decision,
                hash,
                note,
            } => {
                let wanted = match ItemRef::parse(&decision)? {
                    d @ ItemRef::Decision(_) => d.to_string(),
                    _ => return Err(StoreError::Invalid(format!("{decision} is not a decision"))),
                };
                let pkg = self.package(slug)?;
                let d = pkg
                    .decisions
                    .iter()
                    .find(|d| d.reference == wanted)
                    .ok_or_else(|| StoreError::NotFound(format!("decision {wanted}")))?;
                if !d.is_as_shown(&hash) {
                    return Err(StoreError::Changed(wanted));
                }
                if !matches!(d.status, Status::Proposed | Status::NeedsReconfirm) {
                    return Err(StoreError::NotLive(
                        wanted,
                        "not waiting on you; only a write-up still to confirm goes back",
                    ));
                }
                intent = NOT_WHY;
                let body = if note.trim().is_empty() {
                    "That's not why.".to_string()
                } else {
                    note.trim().to_string()
                };
                (
                    MessageKind::Say,
                    "decisions".to_string(),
                    Some(wanted),
                    body,
                    None,
                    None,
                    None,
                    None,
                )
            }
            DeveloperMessage::Say {
                section,
                reference,
                body,
            } => {
                if section != BOARD {
                    check_section(&section)?;
                }
                if body.trim().is_empty() {
                    return Err(StoreError::Invalid("the message is empty".into()));
                }
                let reference = match reference {
                    Some(r) => Some(check_message_ref(self, slug, &r)?),
                    None => None,
                };
                (
                    MessageKind::Say,
                    section,
                    reference,
                    body.trim().to_string(),
                    None,
                    None,
                    None,
                    None,
                )
            }
            DeveloperMessage::Choice {
                point,
                option,
                hash,
                note,
            } => {
                let wanted = format!("Q-{}", parse_desk_ref(&point, 'Q')?);
                let desk = self.desk(slug)?;
                let p = desk
                    .points
                    .iter()
                    .find(|p| p.reference == wanted)
                    .ok_or_else(|| StoreError::NotFound(format!("open point {point}")))?;
                if p.content_hash != hash {
                    return Err(StoreError::Changed(wanted));
                }
                match p.state {
                    PointState::Resolved => {
                        return Err(StoreError::NotLive(wanted, "already resolved"))
                    }
                    PointState::Withdrawn => return Err(StoreError::NotLive(wanted, "withdrawn")),
                    PointState::Open | PointState::Answered => {}
                }
                let o = p
                    .options
                    .iter()
                    .find(|o| o.label == option.trim())
                    .ok_or_else(|| {
                        StoreError::Invalid(format!("{wanted} has no option `{option}`"))
                    })?;
                let body = if note.trim().is_empty() {
                    format!("{}: {}", o.label, o.title)
                } else {
                    format!("{}: {}. {}", o.label, o.title, note.trim())
                };
                (
                    MessageKind::Choice,
                    p.section.clone(),
                    Some(wanted),
                    body,
                    Some(o.label.clone()),
                    Some(hash),
                    None,
                    None,
                )
            }
            DeveloperMessage::Reply { to, verdict, body } => {
                let sid = session_id(&self.conn, slug)?;
                let (section, kind): (String, String) = self
                    .conn
                    .ask(
                        "SELECT section, kind FROM messages WHERE id = ?1 AND session_id = ?2",
                        params![to, sid],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?
                    .ok_or_else(|| StoreError::NotFound(format!("message {to}")))?;
                if kind != "proposal" {
                    return Err(StoreError::Invalid("only a proposal takes a reply".into()));
                }
                if verdict == Verdict::Change && body.trim().is_empty() {
                    return Err(StoreError::Invalid("say what to change".into()));
                }
                (
                    MessageKind::Reply,
                    section,
                    None,
                    body.trim().to_string(),
                    None,
                    None,
                    Some(to),
                    Some(verdict),
                )
            }
        };
        let (kind, section, reference, body, option, point_hash, reply_to, verdict) = row;
        let tx = begin(&mut self.conn)?;
        let sid = session_id(&tx, slug)?;
        tx.execute(
            "INSERT INTO messages (session_id, author, kind, section, ref, body, option, point_hash, reply_to, verdict, created_at, intent)
             VALUES (?1, 'developer', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                sid,
                kind.as_str(),
                section,
                reference,
                body,
                option,
                point_hash,
                reply_to,
                verdict.map(|v| v.as_str()),
                at,
                intent
            ],
        )?;
        let id = tx.last_insert_rowid();
        touch(&tx, sid)?;
        tx.commit()?;
        Ok(id)
    }

    /// The developer's messages the agent has not read yet, oldest first. Reading marks
    /// them read, which is how the dashboard knows the agent has seen them.
    pub fn inbox(&mut self, slug: &str) -> Result<Vec<Message>> {
        self.inbox_at(slug, now_secs())
    }

    /// [`Store::inbox`], reading at a given time. For tests.
    #[doc(hidden)]
    pub fn inbox_at(&mut self, slug: &str, secs: i64) -> Result<Vec<Message>> {
        let unread = |s: &Store| -> Result<Vec<Message>> {
            let all = s.desk(slug)?.messages.into_iter();
            Ok(all
                .filter(|m| m.author == Author::Developer && !m.read)
                .collect())
        };
        let lost = self.working.as_ref().is_some_and(|w| !w.lost.is_empty());
        if !lost && unread(self)?.is_empty() {
            return Ok(Vec::new());
        }
        // Looked at again under the write lock: of two that ask at once, one gets a message.
        let new = self.whole(|s| {
            if let Some(w) = &s.working {
                s.take_back(&w.mac, &w.lost)?;
            }
            let new = unread(s)?;
            let at = crate::util::format_utc(secs);
            for m in &new {
                s.conn.execute(
                    "INSERT INTO message_reads (message_id, read_at) VALUES (?1, ?2)",
                    params![m.id, at],
                )?;
                if let Some((mac, call)) = s
                    .working
                    .as_ref()
                    .and_then(|w| Some((&w.mac, w.call.as_ref()?)))
                {
                    s.conn.execute(
                        "INSERT INTO reads_by_call (message_id, mac, call) VALUES (?1, ?2, ?3)",
                        params![m.id, mac, call],
                    )?;
                }
            }
            Ok(new)
        })?;
        if let Some(w) = &mut self.working {
            w.lost.clear();
        }
        Ok(new)
    }

    /// Everything the dashboard shows around the package, worked out now.
    pub fn desk(&self, slug: &str) -> Result<Desk> {
        self.desk_at(slug, now_secs())
    }

    /// [`Store::desk`] as it reads at `now`, seconds since the epoch. For tests of what
    /// goes stale.
    #[doc(hidden)]
    pub fn desk_at(&self, slug: &str, now: i64) -> Result<Desk> {
        let mut desk = self.desk_of(&self.package(slug)?)?;
        desk.closes = self.session_events(slug)?;
        let sid = session_id(&self.conn, slug)?;
        let from = self.page_messages(sid)?;
        for m in &mut desk.messages {
            if let Some((w, may)) = from.get(&m.id) {
                m.mac_name = Some(w.mac_name.clone());
                m.approval = (!may).then_some(false);
            }
        }
        desk.activity = self.activity_at(sid, &desk, now)?;
        Ok(desk)
    }

    /// The desk of a package that is already loaded, for the lists. It leaves out what they do
    /// not show: `activity`, and `closes`, the times it was closed or reopened.
    pub(crate) fn desk_of(&self, pkg: &Package) -> Result<Desk> {
        let c = &self.conn;
        let sid = session_id(c, &pkg.session.slug)?;

        // sections
        type SectionRow = (bool, Option<String>, String, String, String);
        let mut rows: HashMap<String, SectionRow> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT key, hidden, template, heading, intro, summary FROM sections WHERE session_id = ?1",
            )?;
            let it = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (
                        r.get::<_, i64>(1)? == 1,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                    ),
                ))
            })?;
            for row in it {
                let (k, v) = row?;
                rows.insert(k, v);
            }
        }
        let sections =
            SECTIONS
                .iter()
                .map(|(key, label, group)| {
                    let (hidden, template, heading, intro, summary) = rows
                        .remove(*key)
                        .unwrap_or((false, None, String::new(), String::new(), String::new()));
                    SectionView {
                        key: key.to_string(),
                        label: label.to_string(),
                        group: group.to_string(),
                        hidden,
                        template_picked: template.is_some(),
                        template: template.unwrap_or_else(|| default_template(key).to_string()),
                        heading,
                        intro,
                        summary,
                    }
                })
                .collect();

        // messages
        let mut messages: Vec<Message> = Vec::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT m.id, m.author, m.kind, m.section, m.ref, m.title, m.body, m.touches, m.option,
                        m.reply_to, m.verdict, m.created_at, r.message_id IS NOT NULL, m.label, m.intent
                 FROM messages m LEFT JOIN message_reads r ON r.message_id = m.id
                 WHERE m.session_id = ?1 ORDER BY m.id",
            )?;
            let it = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, bool>(12)?,
                    r.get::<_, String>(13)?,
                    r.get::<_, String>(14)?,
                ))
            })?;
            for row in it {
                let (
                    id,
                    author,
                    kind,
                    section,
                    reference,
                    title,
                    body,
                    touches,
                    option,
                    reply_to,
                    verdict,
                    created_at,
                    read,
                    label,
                    intent,
                ) = row?;
                messages.push(Message {
                    id,
                    author: author.parse()?,
                    kind: MessageKind::parse(&kind)?,
                    section,
                    reference,
                    title,
                    body,
                    touches: touches
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                    option,
                    reply_to,
                    verdict: verdict.map(|v| v.parse()).transpose()?,
                    read,
                    answered: None,
                    label,
                    intent,
                    created_at,
                    mac_name: None,
                    approval: None,
                });
            }
        }
        let verdicts: HashMap<i64, Verdict> = messages
            .iter()
            .filter_map(|m| Some((m.reply_to?, m.verdict?)))
            .collect();
        for m in messages
            .iter_mut()
            .filter(|m| m.kind == MessageKind::Proposal)
        {
            m.answered = verdicts.get(&m.id).copied();
        }

        // open points
        let decision_ref: HashMap<i64, String> = {
            let mut stmt =
                c.prepare_cached("SELECT id, num FROM decisions WHERE session_id = ?1")?;
            let it = stmt.query_map([sid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            it.map(|r| r.map(|(id, n)| (id, format!("D-{n}"))))
                .collect::<std::result::Result<_, _>>()?
        };
        let mut options: HashMap<i64, Vec<PointOption>> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT o.point_id, o.label, o.title, o.summary, o.cost, o.undo
                 FROM point_options o JOIN points p ON p.id = o.point_id
                 WHERE p.session_id = ?1 ORDER BY o.point_id, o.position",
            )?;
            let it = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    PointOption {
                        label: r.get(1)?,
                        title: r.get(2)?,
                        summary: r.get(3)?,
                        cost: r.get(4)?,
                        undo: r.get(5)?,
                    },
                ))
            })?;
            for row in it {
                let (pid, o) = row?;
                options.entry(pid).or_default().push(o);
            }
        }
        let mut point_reqs: HashMap<i64, Vec<String>> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT pr.point_id, q.num FROM point_reqs pr
                 JOIN requirements q ON q.id = pr.requirement_id
                 JOIN points p ON p.id = pr.point_id
                 WHERE p.session_id = ?1 ORDER BY q.num",
            )?;
            let it = stmt.query_map([sid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in it {
                let (pid, n) = row?;
                point_reqs.entry(pid).or_default().push(format!("R-{n}"));
            }
        }
        let mut settled_before: HashMap<i64, Vec<i64>> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT b.point_id, b.decision_id FROM settled_before b
                 JOIN points p ON p.id = b.point_id WHERE p.session_id = ?1 ORDER BY b.id",
            )?;
            let it = stmt.query_map([sid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in it {
                let (pid, did) = row?;
                settled_before.entry(pid).or_default().push(did);
            }
        }
        let mut points = Vec::new();
        let mut point_ref_by_id: HashMap<i64, String> = HashMap::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT id, num, label, kind, section, title, question, context, resolved_by, withdrawn_reason, created_at
                 FROM points WHERE session_id = ?1 ORDER BY num",
            )?;
            let it = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, String>(10)?,
                ))
            })?;
            for row in it {
                let (
                    id,
                    num,
                    label,
                    kind,
                    section,
                    title,
                    question,
                    context,
                    resolved_by,
                    withdrawn_reason,
                    created_at,
                ) = row?;
                let kind: PointKind = kind.parse()?;
                let reference = format!("Q-{num}");
                point_ref_by_id.insert(id, reference.clone());
                let opts = options.remove(&id).unwrap_or_default();
                let reqs = point_reqs.remove(&id).unwrap_or_default();
                let content_hash = point_hash(kind, &title, &question, &context, &opts, &reqs);
                // The latest answer the developer gave to this exact content.
                let answer = messages
                    .iter()
                    .rev()
                    .find(|m| {
                        m.kind == MessageKind::Choice && m.reference.as_deref() == Some(&reference)
                    })
                    .map(|m| {
                        Ok::<_, StoreError>(Answer {
                            option: m.option.clone().unwrap_or_default(),
                            note: m.body.clone(),
                            at: m.created_at.clone(),
                            heard: crate::heard::words_behind(c, m.id)?,
                        })
                    })
                    .transpose()?;
                let mut before = settled_before.remove(&id).unwrap_or_default();
                before.extend(resolved_by);
                let mut settled_before = Vec::new();
                for d in before {
                    let d = stands(c, d)?;
                    if let Some(reason) = d.withdrawn {
                        settled_before.push(SettledBefore {
                            decision: d.reference,
                            reason,
                        });
                    }
                }
                let resolved_by = match resolved_by {
                    Some(d) if stands(c, d)?.withdrawn.is_none() => decision_ref.get(&d).cloned(),
                    _ => None,
                };
                let state = if withdrawn_reason.is_some() {
                    PointState::Withdrawn
                } else if resolved_by.is_some() {
                    PointState::Resolved
                } else if answer.is_some() {
                    PointState::Answered
                } else {
                    PointState::Open
                };
                let heard = match state {
                    PointState::Open => crate::heard::waiting(c, id)?,
                    _ => None,
                };
                let withdrawal = match state {
                    PointState::Answered => crate::withdrawal::waiting(c, id)?,
                    _ => None,
                };
                points.push(Point {
                    reference,
                    label: point_label(&label, num),
                    kind,
                    section,
                    title,
                    question,
                    context,
                    options: opts,
                    requirements: reqs,
                    state,
                    answer,
                    heard,
                    withdrawal,
                    resolved_by,
                    settled_before,
                    withdrawn_reason,
                    content_hash,
                    created_at,
                });
            }
        }

        // entries
        let mut entries = Vec::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT num, section, kind, text, detail, tag, point_id, withdrawn_reason, created_at
                 FROM entries WHERE session_id = ?1 ORDER BY num",
            )?;
            let it = stmt.query_map([sid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, String>(8)?,
                ))
            })?;
            for row in it {
                let (num, section, kind, text, detail, tag, pid, withdrawn_reason, created_at) =
                    row?;
                entries.push(Entry {
                    reference: format!("E-{num}"),
                    section,
                    kind,
                    text,
                    detail,
                    tag,
                    point: pid.and_then(|p| point_ref_by_id.get(&p).cloned()),
                    withdrawn_reason,
                    created_at,
                });
            }
        }

        // figures (without their bytes)
        let mut figures = Vec::new();
        {
            let mut stmt = c.prepare_cached(
                "SELECT num, section, title, caption, tag, sha256, length(png), withdrawn_reason, point_id
                 FROM figures WHERE session_id = ?1 ORDER BY num",
            )?;
            let it = stmt.query_map([sid], |r| {
                Ok(Figure {
                    point: r
                        .get::<_, Option<i64>>(8)?
                        .and_then(|p| point_ref_by_id.get(&p).cloned()),
                    reference: format!("F-{}", r.get::<_, i64>(0)?),
                    section: r.get(1)?,
                    title: r.get(2)?,
                    caption: r.get(3)?,
                    tag: r.get(4)?,
                    sha256: r.get(5)?,
                    bytes: r.get(6)?,
                    withdrawn_reason: r.get(7)?,
                })
            })?;
            for f in it {
                figures.push(f?);
            }
        }

        // criteria: covered, open or gap, and where
        let coverage = &pkg.coverage;
        let mut criteria = Vec::new();
        for r in pkg.requirements.iter().filter(|r| r.status.is_live()) {
            let covering: Vec<Where> = pkg
                .sheets
                .iter()
                .filter(|s| s.status.is_live())
                .filter(|s| {
                    s.links
                        .iter()
                        .any(|l| l.requirement == r.reference && l.role == Role::Satisfies)
                })
                .map(|s| Where {
                    reference: s.reference.clone(),
                    title: s.title.clone(),
                })
                .chain(
                    pkg.decisions
                        .iter()
                        .filter(|d| d.status.is_live())
                        .filter(|d| {
                            d.links
                                .iter()
                                .any(|l| l.requirement == r.reference && l.role == Role::Satisfies)
                        })
                        .map(|d| Where {
                            reference: d.reference.clone(),
                            title: d.title.clone(),
                        }),
                )
                .collect();
            let (state, r#where) = if !coverage.gaps.contains(&r.reference) {
                (CriterionState::Covered, covering)
            } else {
                let open: Vec<Where> = points
                    .iter()
                    .filter(|p| matches!(p.state, PointState::Open | PointState::Answered))
                    .filter(|p| p.requirements.contains(&r.reference))
                    .map(|p| Where {
                        reference: p.reference.clone(),
                        title: p.title.clone(),
                    })
                    .collect();
                if open.is_empty() {
                    (CriterionState::Gap, open)
                } else {
                    (CriterionState::Open, open)
                }
            };
            criteria.push(CriterionView {
                reference: r.reference.clone(),
                state,
                r#where,
            });
        }

        let waiting_points = points
            .iter()
            .filter(|p| matches!(p.state, PointState::Open | PointState::Answered));
        let (scope, questions): (Vec<&Point>, Vec<&Point>) =
            waiting_points.partition(|p| p.kind == PointKind::Scope);
        let counts = Counts {
            decisions: pkg.decisions.iter().filter(|d| d.status.is_live()).count(),
            open_points: questions.len(),
            scope_questions: scope.len(),
            gaps: criteria
                .iter()
                .filter(|c| c.state == CriterionState::Gap)
                .count(),
            covered: coverage.covered,
            total: coverage.total,
            to_confirm: pkg.to_confirm(),
            needs_you: needs_you(&points, pkg),
        };

        let agent = match messages.iter().rposition(|m| m.author == Author::Agent) {
            _ if messages
                .iter()
                .any(|m| m.author == Author::Developer && !m.read) =>
            {
                AgentState::Unread
            }
            Some(last_agent)
                if messages[last_agent + 1..]
                    .iter()
                    .any(|m| m.author == Author::Developer) =>
            {
                AgentState::Working
            }
            None if messages.iter().any(|m| m.author == Author::Developer) => AgentState::Working,
            _ => AgentState::WaitingForYou,
        };

        Ok(Desk {
            sections,
            points,
            entries,
            figures,
            messages,
            criteria,
            counts,
            agent,
            activity: Activity::default(),
            closes: Vec::new(),
        })
    }
}
