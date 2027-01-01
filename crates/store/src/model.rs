//! What the store hands out. Every type serialises to the JSON the CLI prints and the
//! server serves, so the command line, the API and the dashboard share one vocabulary.

use serde::{Deserialize, Serialize};

use crate::error::StoreError;

/// Where a session started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Ticket,
    Idea,
}

/// How much ceremony a piece of work gets. `lite` is one requirement and one decision,
/// terminal only; `full` is the whole desk. The tier is advice the session skill acts on;
/// the store's rules are the same for both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Lite,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequirementKind {
    Story,
    Criterion,
    Functional,
}

/// Who a requirement came from. A requirement an agent inferred is shown as such
/// everywhere, so it can never pass for one quoted from the ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Ticket,
    Developer,
    Agent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetKind {
    Architecture,
    Erd,
    Uml,
    Sequence,
    State,
    Workflow,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    Agent,
    Developer,
}

/// What a link claims. Only `satisfies` counts toward coverage; `illustrates` is context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Satisfies,
    Illustrates,
}

/// An item's standing. Never stored: it is worked out from the item, its confirmations
/// and the content hash every time it is read, so there is no column to set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Recorded, nobody has agreed to it yet.
    Proposed,
    /// The developer confirmed exactly this content.
    Confirmed,
    /// Confirmed once, then it (or a requirement it answers) changed.
    NeedsReconfirm,
    /// Replaced by a later sheet or decision.
    Superseded,
    /// Taken out, with a reason.
    Withdrawn,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Proposed => "Proposed",
            Status::Confirmed => "Confirmed",
            Status::NeedsReconfirm => "Needs reconfirm",
            Status::Superseded => "Superseded",
            Status::Withdrawn => "Withdrawn",
        }
    }

    /// Whether the item still counts: superseded and withdrawn items stay in the record
    /// but answer nothing.
    pub fn is_live(self) -> bool {
        !matches!(self, Status::Superseded | Status::Withdrawn)
    }
}

macro_rules! text_enum {
    ($ty:ty { $($variant:ident => $text:literal),+ $(,)? }) => {
        impl $ty {
            pub fn as_str(self) -> &'static str {
                match self { $(<$ty>::$variant => $text),+ }
            }
        }
        impl std::str::FromStr for $ty {
            type Err = StoreError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($text => Ok(<$ty>::$variant),)+
                    other => Err(StoreError::Invalid(format!(
                        "`{other}` is not one of: {}",
                        [$($text),+].join(", ")
                    ))),
                }
            }
        }
    };
}

text_enum!(SourceKind { Ticket => "ticket", Idea => "idea" });
text_enum!(Tier { Lite => "lite", Full => "full" });
text_enum!(RequirementKind { Story => "story", Criterion => "criterion", Functional => "functional" });
text_enum!(Origin { Ticket => "ticket", Developer => "developer", Agent => "agent" });
text_enum!(SheetKind {
    Architecture => "architecture", Erd => "erd", Uml => "uml", Sequence => "sequence",
    State => "state", Workflow => "workflow", Other => "other",
});
text_enum!(Author { Agent => "agent", Developer => "developer" });
text_enum!(Role { Satisfies => "satisfies", Illustrates => "illustrates" });

#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub slug: String,
    pub title: String,
    pub source_kind: SourceKind,
    pub source_ref: Option<String>,
    pub source_text: String,
    pub tier: Tier,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
    /// How it ended, while it is closed. A closed session is read-only to agents.
    pub closed: Option<Closed>,
    /// The pull request that delivers it, set by the agent with `session set --pr`.
    pub pr_url: Option<String>,
    /// The project this session is one area of, if any (schema v8).
    pub project: Option<String>,
    /// Its area key within the project, e.g. `clients`.
    pub area: Option<String>,
    /// Why the area is held (not dispatched; its keys stay open).
    pub hold_reason: Option<String>,
}

/// How a session ended: set by the developer in the dashboard, never by the CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Shipped,
    Dropped,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Shipped => "shipped",
            Outcome::Dropped => "dropped",
        }
    }
}

impl std::str::FromStr for Outcome {
    type Err = StoreError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "shipped" => Ok(Outcome::Shipped),
            "dropped" => Ok(Outcome::Dropped),
            o => Err(StoreError::Invalid(format!(
                "outcome must be shipped or dropped, not `{o}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Closed {
    pub at: String,
    pub outcome: Outcome,
    pub note: String,
}

/// One line of a session's close-out history: closed (with how) or reopened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionEvent {
    pub event: String,
    pub outcome: Option<Outcome>,
    pub note: String,
    pub by: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Amendment {
    /// The revision this amendment produced.
    pub revision: i64,
    pub previous_text: String,
    pub new_text: String,
    pub reason: String,
    pub at: String,
    /// Why it changed: `developer`, `ruling` (a variation) or `spec` (the spec itself changed).
    pub cause: String,
    /// The ruling a variation cites.
    pub ruling: Option<String>,
}

/// Where a keyed requirement stands against the spec. Worked out, never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpecStatus {
    AsSpec,
    Varied,
    Open,
    Held,
}

#[derive(Debug, Clone, Serialize)]
pub struct Requirement {
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: RequirementKind,
    pub origin: Origin,
    pub source_quote: Option<String>,
    pub text: String,
    pub revision: i64,
    /// The change to it that waits for the developer. Until then it is in force.
    pub waiting: Option<crate::Waiting>,
    pub withdrawn_reason: Option<String>,
    pub amendments: Vec<Amendment>,
    pub status: Status,
    /// The text as first recorded, when it has been amended since.
    pub original_text: Option<String>,
    /// What a confirmation of this requirement is bound to.
    pub content_hash: String,
    /// When the developer last confirmed any version of it.
    pub last_confirmed_at: Option<String>,
    /// Why it needs confirming again. Empty unless the status is needs-reconfirm.
    pub changed: Vec<ReconfirmCause>,
    /// The spec key, e.g. `TRM:FR-T07`, for a requirement loaded from a spec. Origin "spec".
    pub key: Option<String>,
    pub spec_kind: Option<String>,
    /// The spec's own wording at load; `text` is the effective wording.
    pub spec_text: Option<String>,
    pub spec_status: Option<SpecStatus>,
    pub held: bool,
    /// Read by intent: the one-line intent the developer confirms. Part of the hash when set.
    pub intent: Option<String>,
}

/// One amendment inside an [`ReconfirmCause::Amended`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AmendStep {
    pub at: String,
    pub reason: String,
    pub previous_text: String,
    pub new_text: String,
}

/// What changed since the developer last confirmed an item, read from the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReconfirmCause {
    /// A requirement (this one, or one the item answers) was amended, once or more, since
    /// the item was last confirmed. One cause per requirement, however many amendments.
    Amended {
        requirement: String,
        /// The requirement's text when the item was last confirmed.
        previous_text: String,
        /// Its text now.
        new_text: String,
        /// The latest amendment's reason and time; every one is in `steps`.
        reason: String,
        at: String,
        /// Each amendment since the confirm, oldest first.
        steps: Vec<AmendStep>,
        /// How this item answers the requirement. `None` when the item is the requirement.
        role: Option<Role>,
        /// This item's own reason for linking to the requirement; empty if none was recorded.
        rationale: String,
    },
    /// The item was linked to another requirement.
    Linked {
        requirement: String,
        at: String,
        role: Option<Role>,
        rationale: String,
    },
    /// The agent revised the sheet. `at` is missing for revisions made before schema v4.
    Revised { revision: i64, at: Option<String> },
    /// The record does not say. Kept so a row never claims a cause it cannot show.
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub requirement: String,
    pub role: Role,
    pub rationale: String,
    /// The requirement's revision when the target's content hash was last computed. For a
    /// cross-area link, the revision pinned when the link was made.
    pub requirement_revision: i64,
    /// The other session's area, when the requirement lives in another area.
    pub area: Option<String>,
    /// The requirement's spec key, if it has one.
    pub key: Option<String>,
    pub pinned_revision: Option<i64>,
    /// A cross-area requirement was amended after the link pinned it.
    pub newer_revision: bool,
}

/// A pointer from a sheet or decision to another item, possibly in another area.
#[derive(Debug, Clone, Serialize)]
pub struct ItemLink {
    /// `area/D-n` or `area/S-n` (the session slug when the session has no area).
    pub to: String,
    pub to_alias: Option<String>,
    pub to_title: String,
    pub role: String,
    /// The target was superseded or withdrawn after the ref was made.
    pub stale: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sheet {
    #[serde(rename = "ref")]
    pub reference: String,
    pub kind: SheetKind,
    pub title: String,
    pub body: String,
    pub mermaid: String,
    pub revision: i64,
    pub author: Author,
    pub supersedes: Option<String>,
    pub superseded_by: Option<String>,
    /// The change to this item that waits for the developer. Until then it is in force.
    pub waiting: Option<crate::Waiting>,
    /// The item this one replaces as soon as the developer agrees.
    pub replaces: Option<crate::Replaces>,
    pub withdrawn_reason: Option<String>,
    /// The desk section the sheet is drawn for, e.g. `backend`. Not part of its content
    /// hash: moving a sheet between pages does not change what was agreed.
    pub section: Option<String>,
    pub alias: Option<String>,
    pub refs: Vec<ItemLink>,
    pub links: Vec<Link>,
    pub status: Status,
    pub content_hash: String,
    pub confirmed_at: Option<String>,
    /// When the developer last confirmed any version of it.
    pub last_confirmed_at: Option<String>,
    /// Why it needs confirming again. Empty unless the status is needs-reconfirm.
    pub changed: Vec<ReconfirmCause>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionOption {
    pub label: String,
    pub summary: String,
    pub rejected_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Decision {
    #[serde(rename = "ref")]
    pub reference: String,
    pub title: String,
    pub context: String,
    pub chosen: DecisionOption,
    pub rejected: Vec<DecisionOption>,
    pub supersedes: Option<String>,
    pub superseded_by: Option<String>,
    /// The change to this item that waits for the developer. Until then it is in force.
    pub waiting: Option<crate::Waiting>,
    /// The item this one replaces as soon as the developer agrees.
    pub replaces: Option<crate::Replaces>,
    /// Questions it settles, or would settle, with another option than the developer chose. Only
    /// while it waits for them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other_choice: Vec<crate::OtherChoice>,
    /// What a yes to this decision is for: `content_hash`, a `+`, and the hash of the notes in
    /// `other_choice`. Absent without a note. It is compared and never stored, or a note would
    /// make what was confirmed look changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noted_hash: Option<String>,
    pub withdrawn_reason: Option<String>,
    pub links: Vec<Link>,
    pub status: Status,
    pub content_hash: String,
    pub confirmed_at: Option<String>,
    /// When the developer last confirmed any version of it.
    pub last_confirmed_at: Option<String>,
    /// Why it needs confirming again. Empty unless the status is needs-reconfirm.
    pub changed: Vec<ReconfirmCause>,
    /// When the agent wrote it up.
    pub created_at: String,
    /// `design`, `rule` (a rules-register entry: the title is its one statement) or `pattern`.
    pub kind: String,
    pub alias: Option<String>,
    pub layer: Option<String>,
    pub mechanism: Option<String>,
    pub prevents: Option<String>,
    pub repo: Option<String>,
    pub refs: Vec<ItemLink>,
}

/// How much of the requirement list is answered.
#[derive(Debug, Clone, Serialize)]
pub struct Coverage {
    /// Live requirements.
    pub total: usize,
    /// Live requirements with at least one live `satisfies` link.
    pub covered: usize,
    /// Refs of live requirements nothing satisfies.
    pub gaps: Vec<String>,
    /// Live items (requirements, sheets, decisions) nobody has confirmed yet.
    pub proposed: usize,
    /// Live items confirmed once and changed since.
    pub needs_reconfirm: usize,
}

impl Coverage {
    /// Whether anything in the package still lacks the developer's agreement.
    pub fn unconfirmed(&self) -> bool {
        self.proposed + self.needs_reconfirm > 0
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Package {
    pub session: Session,
    pub requirements: Vec<Requirement>,
    pub sheets: Vec<Sheet>,
    pub decisions: Vec<Decision>,
    pub coverage: Coverage,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionSummary {
    #[serde(flatten)]
    pub session: Session,
    pub coverage: Coverage,
    pub sheets: usize,
    pub decisions: usize,
    /// Open points nobody has answered yet.
    pub open_points: usize,
    /// The Board's "need you" count, by the same rule.
    pub needs_you: usize,
}

// ----------------------------------------------------------------------------- inputs

#[derive(Debug, Clone)]
pub struct NewSession {
    pub title: String,
    pub source_kind: SourceKind,
    pub source_ref: Option<String>,
    pub source_text: String,
    pub tier: Tier,
    /// Project mode: the project, area key and hold reason. All empty for a lone session.
    pub area: Option<NewArea>,
}

#[derive(Debug, Clone, Default)]
pub struct NewArea {
    pub project: String,
    pub area: String,
    pub hold_reason: Option<String>,
}

/// The spec side of a requirement loaded from a spec.
#[derive(Debug, Clone, Default)]
pub struct NewSpec {
    pub key: String,
    pub spec_kind: String,
    /// Defaults to the requirement's text.
    pub spec_text: Option<String>,
    pub held: bool,
}

/// Why a requirement is amended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmendCause {
    Developer,
    /// A variation, citing a ruling recorded in the project.
    Ruling(String),
    /// The spec itself changed; the reason names the source.
    Spec,
}

/// The project-mode fields of a decision. All empty for a plain design decision.
#[derive(Debug, Clone, Default)]
pub struct DecisionMeta {
    /// `design` (default), `rule` or `pattern`.
    pub kind: Option<String>,
    pub alias: Option<String>,
    pub layer: Option<String>,
    pub mechanism: Option<String>,
    pub prevents: Option<String>,
    pub repo: Option<String>,
}

/// A ref to add with an item: the target (alias or `area/D-n`) and its role.
#[derive(Debug, Clone)]
pub struct NewRef {
    pub to: String,
    pub role: String,
}

#[derive(Debug, Clone)]
pub struct NewRequirement {
    pub kind: RequirementKind,
    pub origin: Origin,
    pub source_quote: Option<String>,
    pub text: String,
    pub spec: Option<NewSpec>,
}

#[derive(Debug, Clone)]
pub struct NewLink {
    pub requirement: String,
    pub role: Role,
    pub rationale: String,
}

/// The item that a new one takes the place of, and why. The developer reads the reason beside the
/// change. It is no part of the new item's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacing {
    pub item: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct NewSheet {
    pub kind: SheetKind,
    pub title: String,
    pub body: String,
    pub mermaid: String,
    pub author: Author,
    pub links: Vec<NewLink>,
    pub supersedes: Option<Replacing>,
    pub alias: Option<String>,
    pub refs: Vec<NewRef>,
}

#[derive(Debug, Clone)]
pub struct NewOption {
    pub label: String,
    pub summary: String,
    /// Required for a rejected option, ignored for the chosen one.
    pub rejected_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewDecision {
    pub title: String,
    pub context: String,
    pub chosen: NewOption,
    pub rejected: Vec<NewOption>,
    pub links: Vec<NewLink>,
    pub supersedes: Option<Replacing>,
    pub meta: DecisionMeta,
    pub refs: Vec<NewRef>,
}

/// A reference to one item: `R-3`, `S-2` or `D-1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemRef {
    Requirement(i64),
    Sheet(i64),
    Decision(i64),
}

impl ItemRef {
    pub fn parse(s: &str) -> Result<Self, StoreError> {
        let s = s.trim();
        let (prefix, num) = s.split_once('-').ok_or_else(|| {
            StoreError::Invalid(format!("`{s}` is not a ref like R-1, S-1 or D-1"))
        })?;
        let num: i64 = num.parse().ok().filter(|n| *n > 0).ok_or_else(|| {
            StoreError::Invalid(format!("`{s}` is not a ref like R-1, S-1 or D-1"))
        })?;
        match prefix {
            "R" | "r" => Ok(ItemRef::Requirement(num)),
            "S" | "s" => Ok(ItemRef::Sheet(num)),
            "D" | "d" => Ok(ItemRef::Decision(num)),
            _ => Err(StoreError::Invalid(format!(
                "`{s}` is not a ref like R-1, S-1 or D-1"
            ))),
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            ItemRef::Requirement(_) => "requirement",
            ItemRef::Sheet(_) => "sheet",
            ItemRef::Decision(_) => "decision",
        }
    }
}

impl std::fmt::Display for ItemRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ItemRef::Requirement(n) => write!(f, "R-{n}"),
            ItemRef::Sheet(n) => write!(f, "S-{n}"),
            ItemRef::Decision(n) => write!(f, "D-{n}"),
        }
    }
}

impl Decision {
    /// What the developer is shown to say yes to: its content, and the notes beside it.
    pub fn as_shown(&self) -> &String {
        self.noted_hash.as_ref().unwrap_or(&self.content_hash)
    }

    /// Whether `seen` is what counts now. The notes count while the decision waits. They go with
    /// the yes, so afterwards only the words are compared.
    pub fn is_as_shown(&self, seen: &str) -> bool {
        if matches!(self.status, Status::Proposed | Status::NeedsReconfirm) {
            return seen == self.as_shown();
        }
        seen.split('+').next() == Some(self.content_hash.as_str())
    }
}
