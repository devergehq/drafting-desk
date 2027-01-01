// The JSON the binary serves. Mirrors crates/store/src/model.rs.

export type Status = 'proposed' | 'confirmed' | 'needs_reconfirm' | 'superseded' | 'withdrawn'
export type Role = 'satisfies' | 'illustrates'

export interface Session {
  slug: string
  title: string
  source_kind: 'ticket' | 'idea'
  source_ref: string | null
  source_text: string
  tier: 'lite' | 'full'
  state: 'open' | 'exported'
  created_at: string
  updated_at: string
  /** How it ended, while it is closed. A closed session is read-only until reopened. */
  closed: Closed | null
  /** The pull request that delivers it (https), set by the agent. */
  pr_url: string | null
  /** Project mode (0.7.0): the project's slug and this session's area, or null for a lone session. */
  project?: string | null
  area?: string | null
  /** Non-empty while the area is held: not dispatched, its keys stay open. */
  hold_reason?: string | null
}

export type Outcome = 'shipped' | 'dropped'
export interface Closed { at: string, outcome: Outcome, note: string }
/** One line of the close-out history. */
export interface SessionEvent { event: 'closed' | 'reopened', outcome: Outcome | null, note: string, by: string, at: string }

export interface Coverage {
  total: number
  covered: number
  gaps: string[]
  proposed: number
  needs_reconfirm: number
}

export interface SessionSummary extends Session {
  coverage: Coverage
  sheets: number
  decisions: number
  /** Open points nobody has answered. */
  open_points: number
  /** The Board's "need you" count, by the same rule. */
  needs_you: number
}

/** Why a confirmed item needs the developer again, read from the record. */
export interface AmendStep { at: string, reason: string, previous_text: string, new_text: string }

/** `role` and `rationale` are this item's own link to the requirement; `role` is null when
 *  the item is the requirement. `previous_text` is the text at the item's last confirm. */
export type AmendedCause = {
  kind: 'amended', requirement: string, previous_text: string, new_text: string, reason: string, at: string
  steps: AmendStep[], role: Role | null, rationale: string
}
export type ReconfirmCause =
  | AmendedCause
  | { kind: 'linked', requirement: string, at: string, role: Role | null, rationale: string }
  | { kind: 'revised', revision: number, at: string | null }
  | { kind: 'unknown' }

/** Fields every confirmable item carries. */
export interface Confirmable {
  ref: string
  status: Status
  content_hash: string
  last_confirmed_at: string | null
  changed: ReconfirmCause[]
}

export interface Amendment {
  revision: number
  previous_text: string
  new_text: string
  reason: string
  at: string
  /** Project mode: why a keyed requirement changed, and the ruling it cites. */
  cause?: 'ruling' | 'spec' | 'developer' | null
  ruling?: string | null
}

/** A keyed requirement's standing against the spec, worked out by the store. */
export type SpecStatus = 'as_spec' | 'varied' | 'open' | 'held'
export type SpecKind = 'story' | 'ac' | 'fr' | 'platform' | 'design_rule'

export interface Requirement {
  ref: string
  kind: 'story' | 'criterion' | 'functional'
  origin: 'ticket' | 'developer' | 'agent'
  source_quote: string | null
  text: string
  revision: number
  /** The change to it that waits for your answer (0.15.0). Until then it is in force. */
  waiting?: Waiting | null
  withdrawn_reason: string | null
  amendments: Amendment[]
  status: Status
  original_text: string | null
  content_hash: string
  last_confirmed_at: string | null
  changed: ReconfirmCause[]
  /** Project mode: the spec key (TRM:FR-T07). A keyed requirement shows origin "spec". */
  key?: string | null
  spec_kind?: SpecKind | null
  /** The frozen spec wording at load; `text` is the effective wording. */
  spec_text?: string | null
  spec_status?: SpecStatus | null
  held?: boolean | null
  /** Read-by-intent note, when set. */
  intent?: string | null
}

/** What an agent asks for on an item you confirmed. `by`: the item that would replace it, or none
 *  if it would be edited (`edit`, 0.16.0) or withdrawn. */
export interface Waiting { id: number, by: string | null, reason: string, asked_at: string, edit?: WaitingEdit | null }

/** An edit that waits: only what would change is in it. */
export interface WaitingEdit {
  /** A requirement's new text, and how it would be read. */
  text?: string
  intent?: string
  /** A sheet's new text and drawing. */
  body?: string
  mermaid?: string
  /** `withdrawn`: since the agent asked. The desk would refuse a yes. */
  links: { requirement: string, role: Role, rationale: string, withdrawn?: boolean }[]
  refs: { to: string, role: string }[]
  /** Why, for each new text of a requirement. */
  why: { reason: string, cause: string, ruling: string | null }[]
}

export interface Link {
  requirement: string
  role: Role
  rationale: string
  requirement_revision: number
  /** Project mode, cross-area only: the other session's area, the key, and the revision pinned.
   *  `requirement` is then the remote spec key, or `area/R-n` when it has none. */
  area?: string | null
  key?: string | null
  pinned_revision?: number | null
  /** The requirement has moved past the pinned revision: a flag, not a reconfirm. */
  newer_revision?: boolean | null
}

/** A ref from a sheet or decision to another, by alias or `area/D-n`. */
export interface ItemRef {
  to: string
  to_alias: string | null
  to_title: string
  role: 'depends' | 'enforces' | 'contributes'
  /** The target was superseded or withdrawn. */
  stale: boolean
}

export interface Sheet {
  ref: string
  kind: string
  title: string
  body: string
  mermaid: string
  revision: number
  author: 'agent' | 'developer'
  supersedes: string | null
  superseded_by: string | null
  /** The change to it that waits for your answer (0.15.0). Until then it is in force. */
  waiting?: Waiting | null
  /** The confirmed item that this one replaces once you agree (0.15.0). */
  replaces?: { id: number, ref: string } | null
  withdrawn_reason: string | null
  section?: string | null
  /** Project mode: the sheet's handle (W06, SM3) and its refs. */
  alias?: string | null
  refs?: ItemRef[]
  links: Link[]
  status: Status
  content_hash: string
  confirmed_at: string | null
  last_confirmed_at: string | null
  changed: ReconfirmCause[]
}

export interface DecisionOption {
  label: string
  summary: string
  rejected_reason: string | null
}

export interface Decision {
  ref: string
  title: string
  context: string
  chosen: DecisionOption
  rejected: DecisionOption[]
  supersedes: string | null
  superseded_by: string | null
  /** The change to it that waits for your answer (0.15.0). Until then it is in force. */
  waiting?: Waiting | null
  /** The confirmed item that this one replaces once you agree (0.15.0). */
  replaces?: { id: number, ref: string } | null
  /** Questions that it settles with another option than you chose, while it waits for you (0.21.0). */
  other_choice?: OtherChoice[]
  /** `content_hash`, a `+` and the hash of these notes, when there are any: see `shownHash`. */
  noted_hash?: string
  withdrawn_reason: string | null
  links: Link[]
  status: Status
  content_hash: string
  confirmed_at: string | null
  last_confirmed_at: string | null
  changed: ReconfirmCause[]
  /** When the agent wrote it up. */
  created_at: string
  /** Project mode. A rule is a decision of kind `rule`: title is the statement, chosen.label the layer. */
  kind?: DecisionKind | null
  alias?: string | null
  layer?: string | null
  mechanism?: string | null
  prevents?: string | null
  repo?: string | null
  refs?: ItemRef[]
}

/** `decides`: null if the decision names none of the question's options. */
export interface OtherChoice { point: string, chose: string, decides: string | null }

export type DecisionKind = 'design' | 'rule' | 'pattern'

/** An agent, or you on a page, and the Mac. Only where Macs are joined. */
export interface Writer {
  mac: string
  mac_name: string
  project?: string
  workspace?: string
  session?: string
  page?: boolean
}

export interface Written extends Writer {
  /** Who changed it last, if that was another one. */
  changed_by?: Writer
}

/** What an item said before. Mirrors crates/store/src/since.rs, like the rest of this part. */
export type Said =
  | { kind: 'requirement', text: string, intent: string }
  | { kind: 'sheet', title: string, body: string, mermaid: string }
  | { kind: 'decision', title: string, context: string, chosen: DecisionOption, rejected: DecisionOption[] }

/** What changed on an item that waits for you, since you last acted on it, and why (0.26.0). */
export interface WhatChanged {
  /** `never`: you did not act on it yet, so it is compared with what it replaced or said first. */
  since: { kind: 'confirmed', at: string } | { kind: 'wrote', at: string, words: string } | { kind: 'never' }
  /** The item that `was` is about: this one, or one that it replaced. */
  from: string
  /** None: its own words are the same. */
  was: Said | null
  /** `reason`: empty if none was recorded, as before 0.26.0. */
  steps: { at: string, replaced: string | null, reason: string }[]
  causes: ReconfirmCause[]
  /** Items it refers to since then, such as `data/D-4`. */
  refs: string[]
  /** Whether this is everything that can have changed on it. */
  whole: boolean
  reply: { at: string, body: string } | null
}

export interface Package {
  /** By ref, only for items that wait for you and changed. */
  what_changed?: Record<string, WhatChanged>
  /** By ref; a message is `M-<id>`, a change `change <id>`, the session `session`. */
  writers?: Record<string, Written>
  session: Session
  requirements: Requirement[]
  sheets: Sheet[]
  decisions: Decision[]
  coverage: Coverage
}

// ---------------------------------------------------------------- the working desk
// Mirrors crates/store/src/desk.rs.

export type SectionKey = 'problem' | 'today' | 'frontend' | 'backend' | 'data' | 'workflows' | 'requirements' | 'decisions' | 'plan' | 'delivery'
export type Template = 'notes' | 'frontend' | 'backend' | 'requirements' | 'decisions'
export type Tag = '' | 'agreed' | 'open' | 'gap' | 'info'

export interface SectionView {
  key: SectionKey
  label: string
  group: 'top' | 'shape'
  hidden: boolean
  template: Template
  template_picked: boolean
  heading: string
  intro: string
  /** The agent's one line for the Board tile; empty when it never set one. */
  summary: string
}

export interface PointOption {
  label: string
  title: string
  summary: string
  cost: string
  undo: string
}

export type PointState = 'open' | 'answered' | 'resolved' | 'withdrawn'

export interface Point {
  ref: string
  label: string
  kind: 'question' | 'scope'
  section: SectionKey
  title: string
  question: string
  context: string
  options: PointOption[]
  requirements: string[]
  state: PointState
  /** `heard`: said in the conversation and confirmed here. The words the agent noted. */
  answer: { option: string, note: string, at: string, heard: string | null } | null
  /** The agent's note of an answer from the conversation. No answer until the developer says yes. */
  heard: { id: number, option: string, words: string, at: string } | null
  /** The agent's request to withdraw it although it is answered, while it waits for the yes or no. */
  withdrawal: { id: number, reason: string, at: string } | null
  resolved_by: string | null
  /** Decisions that settled it and were withdrawn, oldest first. */
  settled_before: { decision: string, reason: string }[]
  withdrawn_reason: string | null
  content_hash: string
  created_at: string
}

export interface Entry {
  ref: string
  section: SectionKey
  kind: 'note' | 'state'
  text: string
  detail: string
  tag: Tag
  point: string | null
  withdrawn_reason: string | null
  created_at: string
}

export interface Figure {
  ref: string
  section: SectionKey
  title: string
  caption: string
  tag: Tag
  sha256: string
  bytes: number
  withdrawn_reason: string | null
  /** The open point the frame shows, if the agent said so. */
  point: string | null
}

export type Verdict = 'accept' | 'change' | 'not_now'

export interface Message {
  id: number
  author: 'agent' | 'developer'
  kind: 'say' | 'proposal' | 'choice' | 'reply'
  section: SectionKey | 'board'
  ref: string | null
  title: string
  body: string
  touches: SectionKey[]
  option: string | null
  reply_to: number | null
  verdict: Verdict | null
  read: boolean
  answered: Verdict | null
  /** Why the agent posted it, in its words; empty when it gave none. */
  label: string
  /** A developer message's purpose beyond its kind: `not_why` sends a write-up back. */
  intent: string
  created_at: string
  /** The Mac whose page it was written on, where Macs are joined. */
  mac_name?: string
  /** False: that Mac had no right to sign off, so it is no approval. */
  approval?: boolean
}

export type CriterionState = 'covered' | 'open' | 'gap'

export interface CriterionView {
  ref: string
  state: CriterionState
  where: { ref: string, title: string }[]
}

export interface Counts {
  decisions: number
  open_points: number
  scope_questions: number
  gaps: number
  covered: number
  total: number
  to_confirm: number
  /** Open points nobody has answered, plus everything to confirm. */
  needs_you: number
}

export interface Desk {
  sections: SectionView[]
  points: Point[]
  entries: Entry[]
  figures: Figure[]
  messages: Message[]
  criteria: CriterionView[]
  counts: Counts
  agent: 'unread' | 'working' | 'waiting_for_you'
  activity: Activity
  /** Every close and reopen, oldest first. */
  closes: SessionEvent[]
}

/** What the agent is doing now, for the strip in the top bar. Worked out by the server. */
export type ActivityState = 'working' | 'waiting_for_you' | 'idle' | 'not_listening'

export interface ActivityOn {
  /** A section key, or `board`. */
  section: string
  ref: string | null
  text: string
  /** `activity` when the agent said so, `inbox` when derived from what it read. */
  source: 'activity' | 'inbox'
}

export interface QueueItem {
  id: number
  kind: Message['kind']
  section: string
  ref: string | null
  text: string
  created_at: string
}

export interface Activity {
  state: ActivityState
  on: ActivityOn | null
  queue: QueueItem[]
  listening_at: string | null
  listening: boolean
  listeners?: Writer[]
  said_by?: Writer
}

export interface About {
  version: string
  commit: string | null
  store: string
  schema: number
  address: string
  started_at: string
  session: { slug: string, title: string, source_kind: string, source_ref: string | null } | null
}

// ---------------------------------------------------------------- project mode (schema v8)
// Mirrors docs/project-mode.md: GET /api/projects and GET /api/projects/{slug}.

export interface ProjectKeys { total: number, as_spec: number, varied: number, open: number, held: number, covered: number }

export interface ProjectSummary {
  slug: string
  title: string
  areas: number
  needs_you: number
  /** Summed over the closed areas. */
  left_open?: number
  keys: ProjectKeys
}

export interface ProjectArea {
  /** The area's session slug. */
  slug: string
  title: string
  area: string
  hold_reason: string | null
  keys: number
  covered: number
  needs_you: number
  open_points: number
  /** Every open question of the area: its own, and the project's that hold its keys (0.23.7). */
  open_questions?: number
  /** Those of the project among them, by ref (0.23.8). */
  project_questions?: string[]
  /** Questions you answered that the agent has not written up (0.23.8). */
  answered_points?: number
  /** Set while the area's session is closed: what would need you were it open. `needs_you` is 0 then. */
  left_open?: number | null
  rules: number
  decisions: number
  sheets: number
  coverage: Coverage
  /** Every live item in the area and how many are confirmed (0.7.1). */
  items?: ItemCounts
  /** Refs from other areas' items to this area's sheets and decisions: how much of the design leans on it. */
  links_in?: number
}

export interface ItemCounts { total: number, confirmed: number, requirements: number, sheets: number, decisions: number, rules: number, patterns: number }

/** One file `project export` would write, rendered now (GET /api/projects/{slug}/preview). */
export interface PreviewFile { path: string, markdown: string, items_total: number, items_confirmed: number, /** 0.23.7, of the areas it describes as a whole. */ open_questions?: number, left_open?: number, ready: boolean }

export interface ProjectRequirement {
  key: string
  ref: string
  area: string
  session: string
  spec_kind: string
  spec_status: SpecStatus
  status: Status
  covered: boolean
  text: string
  spec_text: string
  intent: string | null
  rulings: string[]
  questions: string[]
  /** The effective text is the spec's word for word (0.7.1). */
  verbatim?: boolean
}

export interface Ruling { ref: string, who: string, decided_on: string, quote: string, url: string | null, keys: string[], source: string }

export interface ProjectQuestion {
  ref: string
  question: string
  owner: string
  state: string
  answer: string | null
  answered_by: string | null
  answered_on: string | null
  ruling: string | null
  url: string | null
  keys: string[]
}

export interface ProjectRule { alias: string | null, ref: string, area: string, session: string, kind: DecisionKind, title: string, layer: string | null, status: Status }

/** `ref` is the item's own ref (Q-n for a point); `label` is a point's short label ("1a"), for display. */
export interface InboxItem { session: string, area: string, ref: string, label?: string | null, kind: 'point' | 'requirement' | 'sheet' | 'decision', title: string, why: string, blocks: number }

/** How a ruling or an answer came in: the user gave it on the page, or an agent brought it in. */
export interface CameIn { by: 'page' | 'agent' | 'not_recorded', at?: string, mac_name?: string }

/** One an agent brought in. `agent_says`: who decided, as the agent wrote it. */
export interface BroughtInItem { item: string, agent_says: string | null, source: string | null, mac_name?: string }

export interface ProjectCheck {
  ok: boolean
  /** Keys in a ruling or question that no area holds. */
  unowned_keys: string[]
  gaps: { key: string, area: string }[]
  stale_refs: { from: string, to: string, why: 'superseded' | 'withdrawn' }[]
  newer_revisions: { from: string, key: string, pinned: number, now: number }[]
  unruled_amendments: { key: string, revision: number }[]
  open_but_settled: { key: string, question: string, by: string }[]
  duplicate_aliases: string[]
  /** A list to read, and no problem. */
  brought_in?: BroughtInItem[]
}

export interface ProjectView {
  /** `ruling <ref>` and `question <ref>`. */
  writers?: Record<string, Written>
  /** The same names, for each ruling and each question with an answer. */
  came_in?: Record<string, CameIn>
  project: { slug: string, title: string, spec_ref: string, scope: string }
  keys: ProjectKeys & { confirmed: number }
  areas: ProjectArea[]
  requirements: ProjectRequirement[]
  rulings: Ruling[]
  questions: ProjectQuestion[]
  rules: ProjectRule[]
  inbox: InboxItem[]
  check: ProjectCheck
}

export type LinearRole = 'needs-ticket' | 'conflicts-with' | 'blocked-by' | 'implemented-by' | 'answers-question' | 'records-decision' | 'supersedes-option'

/** A Linear issue as it was when last read. */
export interface LinearTicket { title: string, state: string, state_type: string, assignee: string | null, milestone: string | null, url: string, fetched_at: string }

export interface LinearLink {
  /** The item the link was recorded on, and the live item standing for it now (null once withdrawn). */
  item: string
  current: string | null
  alias: string | null
  title: string
  role: LinearRole
  /** Null: nothing in Linear covers it. */
  linear: string | null
  kind: string | null
  blocks: string | null
  note: string
  ticket: LinearTicket | null
  /** The desk's own record of the question or decision it names. */
  register: { kind: 'question' | 'ruling', state: string, who: string, by_agent?: boolean } | null
}

export interface LinearArea { area: string, links: number, gaps: number, by_role: Partial<Record<LinearRole, number>>, tickets: number, with_state: number, imported_at: string | null, fetched_at: string | null }

/** GET /api/projects/{slug}/linear (counts), and /linear/{area} (that area's links too). */
export interface LinearMirror { project: string, areas: LinearArea[], links: LinearLink[] }
