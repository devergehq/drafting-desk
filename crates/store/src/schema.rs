//! The database schema.
//!
//! Three tables are append-only, enforced by triggers rather than by convention:
//! `amendments` (what a requirement used to say), `confirmations` (who agreed to what, and
//! to which exact content) and `links` (what answers which requirement). Nothing in the
//! store deletes or rewrites them, and a hand-written `UPDATE` or `DELETE` aborts. That is
//! not tamper-proofing against someone with the file, it is a guard against the store, a
//! future command, or a well-meaning agent quietly rewriting history.
//!
//! One thing about a link may change (v9): the revision a cross-area link is pinned to may
//! move forward to its requirement's current revision, which is what confirming the item
//! records.

use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};

use crate::error::{Result, StoreError};

/// Any change to what is stored raises this, even when no table changes: a new value in an
/// old column, or a new meaning for one. The number is all an older version, and the
/// Millryte app, have to go by.
pub const SCHEMA_VERSION: i64 = 19;

/// How long to wait for another program's write.
pub const BUSY: Duration = Duration::from_secs(5);

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS sessions (
    id          INTEGER PRIMARY KEY,
    slug        TEXT NOT NULL UNIQUE,
    title       TEXT NOT NULL,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('ticket', 'idea')),
    source_ref  TEXT,
    source_text TEXT NOT NULL DEFAULT '',
    tier        TEXT NOT NULL CHECK (tier IN ('lite', 'full')),
    state       TEXT NOT NULL CHECK (state IN ('open', 'exported')) DEFAULT 'open',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS requirements (
    id              INTEGER PRIMARY KEY,
    session_id      INTEGER NOT NULL REFERENCES sessions(id),
    num             INTEGER NOT NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('story', 'criterion', 'functional')),
    origin          TEXT NOT NULL CHECK (origin IN ('ticket', 'developer', 'agent')),
    source_quote    TEXT,
    text            TEXT NOT NULL CHECK (length(trim(text)) > 0),
    revision        INTEGER NOT NULL DEFAULT 1,
    withdrawn_reason TEXT,
    created_at      TEXT NOT NULL,
    UNIQUE (session_id, num)
);

CREATE TABLE IF NOT EXISTS amendments (
    id             INTEGER PRIMARY KEY,
    requirement_id INTEGER NOT NULL REFERENCES requirements(id),
    revision       INTEGER NOT NULL,
    previous_text  TEXT NOT NULL,
    new_text       TEXT NOT NULL,
    reason         TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_at     TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sheets (
    id               INTEGER PRIMARY KEY,
    session_id       INTEGER NOT NULL REFERENCES sessions(id),
    num              INTEGER NOT NULL,
    kind             TEXT NOT NULL CHECK (kind IN ('architecture', 'erd', 'uml', 'sequence', 'state', 'workflow', 'other')),
    title            TEXT NOT NULL CHECK (length(trim(title)) > 0),
    body             TEXT NOT NULL DEFAULT '',
    mermaid          TEXT NOT NULL DEFAULT '',
    revision         INTEGER NOT NULL DEFAULT 1,
    author           TEXT NOT NULL CHECK (author IN ('agent', 'developer')),
    superseded_by    INTEGER REFERENCES sheets(id),
    withdrawn_reason TEXT,
    created_at       TEXT NOT NULL,
    UNIQUE (session_id, num)
);

CREATE TABLE IF NOT EXISTS decisions (
    id               INTEGER PRIMARY KEY,
    session_id       INTEGER NOT NULL REFERENCES sessions(id),
    num              INTEGER NOT NULL,
    title            TEXT NOT NULL CHECK (length(trim(title)) > 0),
    context          TEXT NOT NULL DEFAULT '',
    superseded_by    INTEGER REFERENCES decisions(id),
    withdrawn_reason TEXT,
    created_at       TEXT NOT NULL,
    UNIQUE (session_id, num)
);

CREATE TABLE IF NOT EXISTS options (
    id              INTEGER PRIMARY KEY,
    decision_id     INTEGER NOT NULL REFERENCES decisions(id),
    position        INTEGER NOT NULL,
    label           TEXT NOT NULL CHECK (length(trim(label)) > 0),
    summary         TEXT NOT NULL DEFAULT '',
    chosen          INTEGER NOT NULL CHECK (chosen IN (0, 1)),
    rejected_reason TEXT,
    CHECK (chosen = 1 OR length(trim(coalesce(rejected_reason, ''))) > 0)
);
CREATE UNIQUE INDEX IF NOT EXISTS one_chosen_option ON options(decision_id) WHERE chosen = 1;

CREATE TABLE IF NOT EXISTS links (
    id             INTEGER PRIMARY KEY,
    requirement_id INTEGER NOT NULL REFERENCES requirements(id),
    target_kind    TEXT NOT NULL CHECK (target_kind IN ('sheet', 'decision')),
    target_id      INTEGER NOT NULL,
    role           TEXT NOT NULL CHECK (role IN ('satisfies', 'illustrates')),
    rationale      TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL,
    UNIQUE (requirement_id, target_kind, target_id)
);

CREATE TABLE IF NOT EXISTS confirmations (
    id           INTEGER PRIMARY KEY,
    target_kind  TEXT NOT NULL CHECK (target_kind IN ('requirement', 'sheet', 'decision')),
    target_id    INTEGER NOT NULL,
    content_hash TEXT NOT NULL,
    confirmed_by TEXT NOT NULL,
    confirmed_at TEXT NOT NULL
);

CREATE TRIGGER IF NOT EXISTS amendments_no_update BEFORE UPDATE ON amendments
BEGIN SELECT RAISE(ABORT, 'amendments are append-only'); END;
CREATE TRIGGER IF NOT EXISTS amendments_no_delete BEFORE DELETE ON amendments
BEGIN SELECT RAISE(ABORT, 'amendments are append-only'); END;
CREATE TRIGGER IF NOT EXISTS confirmations_no_update BEFORE UPDATE ON confirmations
BEGIN SELECT RAISE(ABORT, 'confirmations are append-only'); END;
CREATE TRIGGER IF NOT EXISTS confirmations_no_delete BEFORE DELETE ON confirmations
BEGIN SELECT RAISE(ABORT, 'confirmations are append-only'); END;
CREATE TRIGGER IF NOT EXISTS links_no_update BEFORE UPDATE ON links
BEGIN SELECT RAISE(ABORT, 'links are append-only'); END;
CREATE TRIGGER IF NOT EXISTS links_no_delete BEFORE DELETE ON links
BEGIN SELECT RAISE(ABORT, 'links are append-only'); END;
CREATE TRIGGER IF NOT EXISTS requirements_no_delete BEFORE DELETE ON requirements
BEGIN SELECT RAISE(ABORT, 'withdraw a requirement instead of deleting it'); END;
CREATE TRIGGER IF NOT EXISTS sheets_no_delete BEFORE DELETE ON sheets
BEGIN SELECT RAISE(ABORT, 'withdraw or supersede a sheet instead of deleting it'); END;
CREATE TRIGGER IF NOT EXISTS decisions_no_delete BEFORE DELETE ON decisions
BEGIN SELECT RAISE(ABORT, 'withdraw or supersede a decision instead of deleting it'); END;
"#;

/// Version 2: the working desk around the package. Sections, open points, page entries,
/// figures and the agent conversation. None of it is part of the exported package, and
/// none of it can confirm anything: confirming still only happens through the server.
///
/// Every statement is idempotent, so a version 1 store picks these up on open. The one
/// column added to an existing table (`sheets.section`) is added by [`migrate`].
pub const SCHEMA_V2: &str = r#"
CREATE TABLE IF NOT EXISTS sections (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    key         TEXT NOT NULL,
    hidden      INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    template    TEXT,
    heading     TEXT NOT NULL DEFAULT '',
    intro       TEXT NOT NULL DEFAULT '',
    UNIQUE (session_id, key)
);

CREATE TABLE IF NOT EXISTS points (
    id               INTEGER PRIMARY KEY,
    session_id       INTEGER NOT NULL REFERENCES sessions(id),
    num              INTEGER NOT NULL,
    label            TEXT NOT NULL DEFAULT '',
    kind             TEXT NOT NULL CHECK (kind IN ('question', 'scope')),
    section          TEXT NOT NULL,
    title            TEXT NOT NULL CHECK (length(trim(title)) > 0),
    question         TEXT NOT NULL CHECK (length(trim(question)) > 0),
    context          TEXT NOT NULL DEFAULT '',
    resolved_by      INTEGER REFERENCES decisions(id),
    withdrawn_reason TEXT,
    created_at       TEXT NOT NULL,
    UNIQUE (session_id, num)
);

CREATE TABLE IF NOT EXISTS point_options (
    id        INTEGER PRIMARY KEY,
    point_id  INTEGER NOT NULL REFERENCES points(id),
    position  INTEGER NOT NULL,
    label     TEXT NOT NULL CHECK (length(trim(label)) > 0),
    title     TEXT NOT NULL CHECK (length(trim(title)) > 0),
    summary   TEXT NOT NULL DEFAULT '',
    cost      TEXT NOT NULL DEFAULT '',
    undo      TEXT NOT NULL DEFAULT '',
    UNIQUE (point_id, label)
);

CREATE TABLE IF NOT EXISTS point_reqs (
    point_id       INTEGER NOT NULL REFERENCES points(id),
    requirement_id INTEGER NOT NULL REFERENCES requirements(id),
    UNIQUE (point_id, requirement_id)
);

CREATE TABLE IF NOT EXISTS entries (
    id               INTEGER PRIMARY KEY,
    session_id       INTEGER NOT NULL REFERENCES sessions(id),
    num              INTEGER NOT NULL,
    section          TEXT NOT NULL,
    kind             TEXT NOT NULL CHECK (kind IN ('note', 'state')),
    text             TEXT NOT NULL CHECK (length(trim(text)) > 0),
    detail           TEXT NOT NULL DEFAULT '',
    tag              TEXT NOT NULL DEFAULT '' CHECK (tag IN ('', 'agreed', 'open', 'gap', 'info')),
    point_id         INTEGER REFERENCES points(id),
    withdrawn_reason TEXT,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    UNIQUE (session_id, num)
);

CREATE TABLE IF NOT EXISTS figures (
    id               INTEGER PRIMARY KEY,
    session_id       INTEGER NOT NULL REFERENCES sessions(id),
    num              INTEGER NOT NULL,
    section          TEXT NOT NULL,
    title            TEXT NOT NULL CHECK (length(trim(title)) > 0),
    caption          TEXT NOT NULL DEFAULT '',
    tag              TEXT NOT NULL DEFAULT '' CHECK (tag IN ('', 'agreed', 'open', 'gap', 'info')),
    png              BLOB NOT NULL,
    sha256           TEXT NOT NULL,
    withdrawn_reason TEXT,
    created_at       TEXT NOT NULL,
    UNIQUE (session_id, num)
);

CREATE TABLE IF NOT EXISTS messages (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    author      TEXT NOT NULL CHECK (author IN ('agent', 'developer')),
    kind        TEXT NOT NULL CHECK (kind IN ('say', 'proposal', 'choice', 'reply')),
    section     TEXT NOT NULL,
    ref         TEXT,
    title       TEXT NOT NULL DEFAULT '',
    body        TEXT NOT NULL DEFAULT '',
    touches     TEXT NOT NULL DEFAULT '',
    option      TEXT,
    point_hash  TEXT,
    reply_to    INTEGER REFERENCES messages(id),
    verdict     TEXT CHECK (verdict IS NULL OR verdict IN ('accept', 'change', 'not_now')),
    created_at  TEXT NOT NULL,
    CHECK (author = 'agent' OR kind IN ('say', 'choice', 'reply')),
    CHECK (author = 'developer' OR kind IN ('say', 'proposal'))
);

CREATE TABLE IF NOT EXISTS message_reads (
    message_id INTEGER PRIMARY KEY REFERENCES messages(id),
    read_at    TEXT NOT NULL
);

CREATE TRIGGER IF NOT EXISTS messages_no_update BEFORE UPDATE ON messages
BEGIN SELECT RAISE(ABORT, 'messages are append-only'); END;
CREATE TRIGGER IF NOT EXISTS messages_no_delete BEFORE DELETE ON messages
BEGIN SELECT RAISE(ABORT, 'messages are append-only'); END;
CREATE TRIGGER IF NOT EXISTS points_no_delete BEFORE DELETE ON points
BEGIN SELECT RAISE(ABORT, 'withdraw an open point instead of deleting it'); END;
CREATE TRIGGER IF NOT EXISTS point_options_no_update BEFORE UPDATE ON point_options
BEGIN SELECT RAISE(ABORT, 'an open point''s options are fixed; withdraw it and add a new one'); END;
CREATE TRIGGER IF NOT EXISTS point_options_no_delete BEFORE DELETE ON point_options
BEGIN SELECT RAISE(ABORT, 'an open point''s options are fixed; withdraw it and add a new one'); END;
"#;

/// Version 3: what the agent is doing, for the top bar. One row per session, written only
/// by the CLI the agent drives: a heartbeat stamped while `inbox --wait` is listening, and
/// an optional line the agent sets with `activity`. Neither is hashed, exported or able to
/// confirm anything; both go stale on a clock (see [`crate::activity`]).
pub const SCHEMA_V3: &str = r#"
CREATE TABLE IF NOT EXISTS presence (
    session_id       INTEGER PRIMARY KEY REFERENCES sessions(id),
    listening_at     TEXT,
    activity         TEXT,
    activity_section TEXT,
    activity_ref     TEXT,
    activity_at      TEXT
);
"#;

/// Version 7: closing a session out. Who closed or reopened it, when, and how it ended, kept
/// as an append-only log beside the closed columns on `sessions` (which only say where it
/// stands now). Closing is the developer's: only the server writes here.
pub const SCHEMA_V7: &str = r#"
CREATE TABLE IF NOT EXISTS session_events (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    event       TEXT NOT NULL CHECK (event IN ('closed', 'reopened')),
    outcome     TEXT CHECK (outcome IS NULL OR outcome IN ('shipped', 'dropped')),
    note        TEXT NOT NULL DEFAULT '',
    by          TEXT NOT NULL,
    at          TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS session_events_no_update BEFORE UPDATE ON session_events
BEGIN SELECT RAISE(ABORT, 'session events are append-only'); END;
CREATE TRIGGER IF NOT EXISTS session_events_no_delete BEFORE DELETE ON session_events
BEGIN SELECT RAISE(ABORT, 'session events are append-only'); END;
"#;

/// Version 8: project mode. A project groups the sessions that together design one larger
/// thing, one area each. Rulings and open questions are kept per project; refs point from
/// a sheet or decision to another item, append-only. See docs/project-mode.md.
pub const SCHEMA_V8: &str = r#"
CREATE TABLE IF NOT EXISTS projects (
    id         INTEGER PRIMARY KEY,
    slug       TEXT NOT NULL UNIQUE,
    title      TEXT NOT NULL CHECK (length(trim(title)) > 0),
    spec_ref   TEXT NOT NULL DEFAULT '',
    scope      TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS rulings (
    id         INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    ref        TEXT NOT NULL CHECK (length(trim(ref)) > 0),
    who        TEXT NOT NULL DEFAULT '',
    decided_on TEXT NOT NULL DEFAULT '',
    quote      TEXT NOT NULL DEFAULT '',
    url        TEXT,
    keys       TEXT NOT NULL DEFAULT '',
    source     TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE (project_id, ref)
);

CREATE TABLE IF NOT EXISTS questions (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER NOT NULL REFERENCES projects(id),
    ref         TEXT NOT NULL CHECK (length(trim(ref)) > 0),
    question    TEXT NOT NULL DEFAULT '',
    owner       TEXT NOT NULL DEFAULT '',
    state       TEXT NOT NULL DEFAULT 'raised' CHECK (state IN ('draft', 'raised', 'answered', 'withdrawn')),
    answer      TEXT,
    answered_by TEXT,
    answered_on TEXT,
    ruling      TEXT,
    url         TEXT,
    keys        TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    UNIQUE (project_id, ref)
);

CREATE TABLE IF NOT EXISTS refs (
    id         INTEGER PRIMARY KEY,
    from_kind  TEXT NOT NULL CHECK (from_kind IN ('sheet', 'decision')),
    from_id    INTEGER NOT NULL,
    to_kind    TEXT NOT NULL CHECK (to_kind IN ('sheet', 'decision')),
    to_id      INTEGER NOT NULL,
    role       TEXT NOT NULL CHECK (role IN ('depends', 'enforces', 'contributes')),
    created_at TEXT NOT NULL,
    UNIQUE (from_kind, from_id, to_kind, to_id)
);
CREATE TRIGGER IF NOT EXISTS refs_no_update BEFORE UPDATE ON refs
BEGIN SELECT RAISE(ABORT, 'refs are append-only'); END;
CREATE TRIGGER IF NOT EXISTS refs_no_delete BEFORE DELETE ON refs
BEGIN SELECT RAISE(ABORT, 'refs are append-only'); END;
CREATE TRIGGER IF NOT EXISTS rulings_no_delete BEFORE DELETE ON rulings
BEGIN SELECT RAISE(ABORT, 'rulings are kept'); END;
"#;

/// Version 9: the guard on `links` lets a pin move forward to the requirement's current
/// revision, and nothing else. Every other change to a link still aborts.
const LINKS_GUARD_V9: &str = r#"
DROP TRIGGER IF EXISTS links_no_update;
CREATE TRIGGER links_no_update BEFORE UPDATE ON links
WHEN NOT (
    NEW.id IS OLD.id
    AND NEW.requirement_id IS OLD.requirement_id
    AND NEW.target_kind IS OLD.target_kind
    AND NEW.target_id IS OLD.target_id
    AND NEW.role IS OLD.role
    AND NEW.rationale IS OLD.rationale
    AND NEW.created_at IS OLD.created_at
    AND OLD.pinned_revision IS NOT NULL
    AND NEW.pinned_revision IS NOT NULL
    AND NEW.pinned_revision > OLD.pinned_revision
    AND NEW.pinned_revision = (SELECT revision FROM requirements WHERE id = OLD.requirement_id)
)
BEGIN SELECT RAISE(ABORT, 'links are append-only'); END;
"#;

/// Version 10: the Linear mirror (see [`crate::linear`]). Two new tables and nothing else, so
/// a 0.8.0 binary on the same store carries on as if they weren't there. A link names its
/// item by number, since an import replaces an area's links whole; neither table is hashed,
/// exported or append-only.
pub const SCHEMA_V10: &str = r#"
CREATE TABLE IF NOT EXISTS linear_links (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    position    INTEGER NOT NULL,
    item_kind   TEXT NOT NULL CHECK (item_kind IN ('sheet', 'decision')),
    item_num    INTEGER NOT NULL,
    role        TEXT NOT NULL,
    linear      TEXT,
    kind        TEXT,
    blocks      TEXT,
    note        TEXT NOT NULL DEFAULT '',
    imported_at TEXT NOT NULL,
    UNIQUE (session_id, position)
);

CREATE TABLE IF NOT EXISTS linear_tickets (
    project_id INTEGER NOT NULL REFERENCES projects(id),
    ref        TEXT NOT NULL,
    title      TEXT NOT NULL,
    state      TEXT NOT NULL,
    state_type TEXT NOT NULL,
    assignee   TEXT,
    milestone  TEXT,
    url        TEXT NOT NULL,
    fetched_at TEXT NOT NULL,
    PRIMARY KEY (project_id, ref)
);
"#;

/// Version 11: the presses already recorded (see [`crate::once`]), with what each was answered.
/// Not exported, and forgotten after a week.
pub const SCHEMA_V11: &str = r#"
CREATE TABLE IF NOT EXISTS presses (
    id     TEXT PRIMARY KEY,
    place  TEXT NOT NULL,
    what   TEXT NOT NULL,
    answer TEXT NOT NULL,
    at     INTEGER NOT NULL
);
"#;

/// Version 12: what the developer confirmed stays in force until they agree to a change (see
/// [`crate::changes`]). `changes` holds what was asked and what they answered, and `earlier`
/// what a sheet's drawing or a requirement's intent said before an edit (a requirement's text
/// is in `amendments`).
pub const SCHEMA_V12: &str = r#"
CREATE TABLE IF NOT EXISTS changes (
    id          INTEGER PRIMARY KEY,
    target_kind TEXT NOT NULL CHECK (target_kind IN ('requirement', 'sheet', 'decision')),
    target_id   INTEGER NOT NULL,
    by_id       INTEGER,
    reason      TEXT NOT NULL DEFAULT '',
    asked_at    TEXT NOT NULL,
    answer      TEXT CHECK (answer IN ('yes', 'no', 'dropped')),
    note        TEXT NOT NULL DEFAULT '',
    answered_by TEXT,
    answered_at TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS changes_one_waits ON changes (target_kind, target_id) WHERE answer IS NULL;
CREATE TRIGGER IF NOT EXISTS changes_answered_once BEFORE UPDATE ON changes
WHEN OLD.answer IS NOT NULL OR NEW.answer IS NULL
  OR NEW.target_kind <> OLD.target_kind OR NEW.target_id <> OLD.target_id OR NEW.by_id IS NOT OLD.by_id
  OR NEW.reason <> OLD.reason OR NEW.asked_at <> OLD.asked_at
BEGIN SELECT RAISE(ABORT, 'a change is answered once, and what was asked stays'); END;
CREATE TRIGGER IF NOT EXISTS changes_no_delete BEFORE DELETE ON changes
BEGIN SELECT RAISE(ABORT, 'changes are append-only'); END;

CREATE TABLE IF NOT EXISTS earlier (
    id          INTEGER PRIMARY KEY,
    target_kind TEXT NOT NULL,
    target_id   INTEGER NOT NULL,
    revision    INTEGER NOT NULL,
    said        TEXT NOT NULL,
    kept_at     TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS earlier_no_update BEFORE UPDATE ON earlier
BEGIN SELECT RAISE(ABORT, 'earlier texts are append-only'); END;
CREATE TRIGGER IF NOT EXISTS earlier_no_delete BEFORE DELETE ON earlier
BEGIN SELECT RAISE(ABORT, 'earlier texts are append-only'); END;
"#;

/// Version 13: an edit of something the developer confirmed waits, too. `edits` holds what an
/// open row of `changes` would change, as JSON (see [`crate::changes`]). A version that does not
/// know the table would take such a row for a request to withdraw the item.
pub const SCHEMA_V13: &str = r#"
CREATE TABLE IF NOT EXISTS edits (
    change_id INTEGER PRIMARY KEY REFERENCES changes(id),
    says      TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS edits_no_update BEFORE UPDATE ON edits
BEGIN SELECT RAISE(ABORT, 'edits are append-only'); END;
CREATE TRIGGER IF NOT EXISTS edits_no_delete BEFORE DELETE ON edits
BEGIN SELECT RAISE(ABORT, 'edits are append-only'); END;
"#;

/// Version 14: a question opens again when the decision that settled it is withdrawn. Once a new
/// decision settles it, `settled_before` keeps the one that no longer does.
pub const SCHEMA_V14: &str = r#"
CREATE TABLE IF NOT EXISTS settled_before (
    id          INTEGER PRIMARY KEY,
    point_id    INTEGER NOT NULL REFERENCES points(id),
    decision_id INTEGER NOT NULL REFERENCES decisions(id),
    until       TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS settled_before_no_update BEFORE UPDATE ON settled_before
BEGIN SELECT RAISE(ABORT, 'what settled a question before is append-only'); END;
CREATE TRIGGER IF NOT EXISTS settled_before_no_delete BEFORE DELETE ON settled_before
BEGIN SELECT RAISE(ABORT, 'what settled a question before is append-only'); END;
"#;

/// Version 15: what the developer answered in the conversation, as the agent noted it, and what
/// they said to that on the desk. A question is not answered by a note alone.
pub const SCHEMA_V15: &str = r#"
CREATE TABLE IF NOT EXISTS heard (
    id       INTEGER PRIMARY KEY,
    point_id INTEGER NOT NULL REFERENCES points(id),
    option   TEXT NOT NULL,
    words    TEXT NOT NULL,
    heard_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS heard_answers (
    heard_id   INTEGER PRIMARY KEY REFERENCES heard(id),
    agreed     INTEGER NOT NULL CHECK (agreed IN (0, 1)),
    message_id INTEGER NOT NULL REFERENCES messages(id)
);
CREATE TRIGGER IF NOT EXISTS heard_no_update BEFORE UPDATE ON heard
BEGIN SELECT RAISE(ABORT, 'what was heard is append-only'); END;
CREATE TRIGGER IF NOT EXISTS heard_no_delete BEFORE DELETE ON heard
BEGIN SELECT RAISE(ABORT, 'what was heard is append-only'); END;
CREATE TRIGGER IF NOT EXISTS heard_answers_no_update BEFORE UPDATE ON heard_answers
BEGIN SELECT RAISE(ABORT, 'answers to what was heard are append-only'); END;
CREATE TRIGGER IF NOT EXISTS heard_answers_no_delete BEFORE DELETE ON heard_answers
BEGIN SELECT RAISE(ABORT, 'answers to what was heard are append-only'); END;
"#;

/// Version 16: the agent's requests to withdraw a question that the developer has answered, and how
/// each ended. The question itself changes only with a yes.
pub const SCHEMA_V16: &str = r#"
CREATE TABLE IF NOT EXISTS withdrawals (
    id       INTEGER PRIMARY KEY,
    point_id INTEGER NOT NULL REFERENCES points(id),
    reason   TEXT NOT NULL,
    asked_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS withdrawal_answers (
    withdrawal_id INTEGER PRIMARY KEY REFERENCES withdrawals(id),
    answer        TEXT NOT NULL CHECK (answer IN ('yes', 'no', 'dropped')),
    message_id    INTEGER REFERENCES messages(id),
    at            TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS withdrawals_no_update BEFORE UPDATE ON withdrawals
BEGIN SELECT RAISE(ABORT, 'requests to withdraw are append-only'); END;
CREATE TRIGGER IF NOT EXISTS withdrawals_no_delete BEFORE DELETE ON withdrawals
BEGIN SELECT RAISE(ABORT, 'requests to withdraw are append-only'); END;
CREATE TRIGGER IF NOT EXISTS withdrawal_answers_no_update BEFORE UPDATE ON withdrawal_answers
BEGIN SELECT RAISE(ABORT, 'answers to requests to withdraw are append-only'); END;
CREATE TRIGGER IF NOT EXISTS withdrawal_answers_no_delete BEFORE DELETE ON withdrawal_answers
BEGIN SELECT RAISE(ABORT, 'answers to requests to withdraw are append-only'); END;
"#;

/// Version 17: indexes for what is read by its session or by its item. Without them each session in
/// a list reads whole tables, so the time grows with the square of the number of sessions.
pub const SCHEMA_V17: &str = r#"
CREATE INDEX IF NOT EXISTS amendments_by_requirement ON amendments (requirement_id);
CREATE INDEX IF NOT EXISTS options_by_decision ON options (decision_id);
CREATE INDEX IF NOT EXISTS confirmations_by_target ON confirmations (target_kind, target_id);
CREATE INDEX IF NOT EXISTS messages_by_session ON messages (session_id);
CREATE INDEX IF NOT EXISTS links_by_target ON links (target_kind, target_id);
"#;

/// Version 18: several Macs (see [`crate::caller`]). Who wrote a row, which call read a message, and
/// who is listening. Only new tables, and without Millryte's `mac.json` nothing is ever put in them.
pub const SCHEMA_V18: &str = r#"
CREATE TABLE IF NOT EXISTS macs (
    id   TEXT PRIMARY KEY,
    -- The newest name seen.
    name TEXT
);
-- The Mac that rows without a Mac belong to. Noted once, so it stays when the records move.
CREATE TABLE IF NOT EXISTS old_rows_mac (
    one      INTEGER PRIMARY KEY CHECK (one = 1),
    mac      TEXT NOT NULL REFERENCES macs(id),
    noted_at TEXT NOT NULL
);
CREATE TRIGGER IF NOT EXISTS old_rows_mac_no_update BEFORE UPDATE ON old_rows_mac
BEGIN SELECT RAISE(ABORT, 'the Mac of the old rows is noted once'); END;
CREATE TRIGGER IF NOT EXISTS old_rows_mac_no_delete BEFORE DELETE ON old_rows_mac
BEGIN SELECT RAISE(ABORT, 'the Mac of the old rows is noted once'); END;
CREATE TABLE IF NOT EXISTS agents (
    id        INTEGER PRIMARY KEY,
    mac       TEXT NOT NULL REFERENCES macs(id),
    -- `workspace <id>` in Allele, `session <id>` outside it, `page` for the user on a page.
    known_by  TEXT NOT NULL,
    project   TEXT,
    workspace TEXT,
    session   TEXT,
    UNIQUE (mac, known_by)
);
CREATE TABLE IF NOT EXISTS written (
    id       INTEGER PRIMARY KEY,
    -- The table and the id of the row.
    kind     TEXT NOT NULL,
    item     INTEGER NOT NULL,
    agent    INTEGER NOT NULL REFERENCES agents(id),
    -- From a page: whether its Mac had the right to sign off then.
    sign_off INTEGER,
    act      TEXT NOT NULL CHECK (act IN ('made', 'changed')),
    at       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS written_item ON written (kind, item);
CREATE TRIGGER IF NOT EXISTS written_no_update BEFORE UPDATE ON written
BEGIN SELECT RAISE(ABORT, 'who wrote something is append-only'); END;
CREATE TRIGGER IF NOT EXISTS written_no_delete BEFORE DELETE ON written
BEGIN SELECT RAISE(ABORT, 'who wrote something is append-only'); END;
-- Which call from another Mac marked a message as read, so that a lost answer can be given again.
-- A message that is here and unread was taken back, and nobody has it.
CREATE TABLE IF NOT EXISTS reads_by_call (
    message_id INTEGER PRIMARY KEY REFERENCES messages(id),
    mac        TEXT NOT NULL,
    call       TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS reads_call ON reads_by_call (mac, call);
-- Each `inbox --wait` that runs now. Its row goes when it ends.
CREATE TABLE IF NOT EXISTS listeners (
    session_id INTEGER NOT NULL REFERENCES sessions(id),
    run        TEXT NOT NULL,
    agent      INTEGER NOT NULL REFERENCES agents(id),
    heard_at   TEXT NOT NULL,
    PRIMARY KEY (session_id, run)
);
-- How a ruling or the answer to a project's question came in, newest last. None: from before.
CREATE TABLE IF NOT EXISTS came_in (
    id    INTEGER PRIMARY KEY,
    kind  TEXT NOT NULL CHECK (kind IN ('ruling', 'question')),
    item  INTEGER NOT NULL,
    by    TEXT NOT NULL CHECK (by IN ('page', 'agent')),
    -- Only where several Macs are joined.
    agent INTEGER REFERENCES agents(id),
    at    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS came_in_item ON came_in (kind, item);
CREATE TRIGGER IF NOT EXISTS came_in_no_update BEFORE UPDATE ON came_in
BEGIN SELECT RAISE(ABORT, 'how something came in is append-only'); END;
CREATE TRIGGER IF NOT EXISTS came_in_no_delete BEFORE DELETE ON came_in
BEGIN SELECT RAISE(ABORT, 'how something came in is append-only'); END;
"#;

/// Version 19: why an agent redrew a sheet, or replaced a sheet or decision (see [`crate::since`]).
/// A requirement's reasons are in `amendments`. Beside the items and in no hash: it is about the
/// change, and not part of what is agreed. Only a new table: what was changed before has no reason.
pub const SCHEMA_V19: &str = r#"
CREATE TABLE IF NOT EXISTS reasons (
    id          INTEGER PRIMARY KEY,
    target_kind TEXT NOT NULL CHECK (target_kind IN ('sheet', 'decision')),
    -- The item as it is now: the new one, if it took the place of another.
    target_id   INTEGER NOT NULL,
    -- The revision it was redrawn to. NULL: why it took the place of another.
    revision    INTEGER,
    reason      TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    at          TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS reasons_item ON reasons (target_kind, target_id);
CREATE TRIGGER IF NOT EXISTS reasons_no_update BEFORE UPDATE ON reasons
BEGIN SELECT RAISE(ABORT, 'the reason for a change is append-only'); END;
CREATE TRIGGER IF NOT EXISTS reasons_no_delete BEFORE DELETE ON reasons
BEGIN SELECT RAISE(ABORT, 'the reason for a change is append-only'); END;
"#;

/// The version number the store holds, read through this connection.
pub fn version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

/// Refuse a store written by a newer version. An older one cannot know what it would break.
pub fn check(found: i64) -> Result<i64> {
    if found > SCHEMA_VERSION {
        return Err(StoreError::Newer { found });
    }
    Ok(found)
}

/// Whether a newer version upgraded the store since this connection opened it.
pub fn unchanged(conn: &Connection) -> Result<()> {
    match version(conn)? > SCHEMA_VERSION {
        true => Err(StoreError::Upgraded),
        false => Ok(()),
    }
}

/// The version of the store at `path`, or `None` if there is no store yet. Writes nothing.
///
/// Read-only on purpose: a connection that can write folds a left-over `-wal` into the
/// store when it closes, even if it only read. The one store this cannot read is one with
/// a half-finished write to roll back; see [`needs_recovery`].
pub fn version_at(path: &Path) -> rusqlite::Result<Option<i64>> {
    if !path.exists() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(BUSY)?;
    version(&conn).map(Some)
}

/// Whether a read-only open failed because SQLite first has to undo a write that was cut
/// off, which only a connection that can write may do.
pub fn needs_recovery(e: &rusqlite::Error) -> bool {
    e.sqlite_error_code() == Some(rusqlite::ErrorCode::ReadOnly)
}

/// Bring an older store up to [`SCHEMA_VERSION`], in one transaction that holds the write
/// lock from the start. The number is read again under the lock, so of two programs that
/// open an old store at once, one upgrades it and the other finds it done. No row is
/// rewritten. The store as it was is kept beside it first: see [`keep_as_it_was`].
pub fn migrate(conn: &Connection) -> Result<()> {
    let mut kept = None;
    let done = (|| {
        let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
        if check(version(&tx)?)? < SCHEMA_VERSION {
            kept = keep_as_it_was(&tx)?;
            upgrade(&tx)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(tx.commit()?)
    })();
    // Not upgraded after all, on a full disk for one: then each try would leave one more copy.
    if let (Err(_), Some(copy)) = (&done, kept) {
        if version(conn).is_ok_and(|v| v < SCHEMA_VERSION) {
            let _ = std::fs::remove_file(copy);
        }
    }
    done
}

/// Copy the store to `<store>.version-<n>-<time>` before it is upgraded, because an older
/// Drafting Desk refuses it afterwards. Any command can be the one that upgrades it, also an
/// agent's, so this cannot be left to whoever installs. If the copy cannot be made the store
/// stays as it is. The caller holds the write lock: what is copied is what is upgraded, and no
/// other program is making a copy. Returns where the copy is.
fn keep_as_it_was(conn: &Connection) -> Result<Option<PathBuf>> {
    let has = |name: &str| {
        conn.prepare("SELECT 1 FROM sqlite_master WHERE name = ?1")?
            .exists([name])
    };
    // A new store has nothing to keep. One that has the newest indexes was upgraded before, and
    // a version before 0.10.0 only set its number back, which every command of it does.
    let path = conn.path().unwrap_or_default().to_string();
    if path.is_empty() || !has("sessions")? || (has("links_by_target")? && has("reasons_item")?) {
        return Ok(None);
    }
    remove_parts(Path::new(&path));
    let time: String = crate::util::now()
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    let name = format!("{path}.version-{}-{time}", version(conn)?);
    let kept = (0..)
        .map(|n| match n {
            0 => name.clone(),
            n => format!("{name}-{n}"),
        })
        .find(|p| !Path::new(p).exists())
        .expect("a free name");
    let part = format!("{kept}.part");
    let copy = || -> Result<PathBuf> {
        // A connection of its own: SQLite makes no such copy inside a transaction.
        let from = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        from.busy_timeout(BUSY)?;
        // Empty, and as private as the store, before anything of the store is in it.
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&part)?
            .set_permissions(std::fs::metadata(&path)?.permissions())?;
        from.execute("VACUUM INTO ?1", [&part])?;
        // Put back, it is used as it is, and an older version does not turn this on again:
        // without it a write fails while another program reads.
        let copied = Connection::open(&part)?;
        let mode: String = copied.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        // A copy that nobody can open is none.
        let whole: String = copied.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        if whole != "ok" || mode != "wal" || version(&copied)? != version(conn)? {
            return Err(StoreError::Invalid(format!(
                "the copy is damaged: {whole}, {mode}"
            )));
        }
        // Closing it folds its `-wal` in.
        copied.close().map_err(|(_, e)| e)?;
        if Path::new(&format!("{part}-wal")).exists() {
            return Err(StoreError::Invalid("the copy is not complete".into()));
        }
        std::fs::File::open(&part)?.sync_all()?;
        std::fs::rename(&part, &kept)?;
        // The new name too has to last before the store is changed.
        if let Some(dir) = Path::new(&kept).parent() {
            std::fs::File::open(dir)?.sync_all()?;
        }
        Ok(PathBuf::from(&kept))
    };
    copy().map(Some).map_err(|e| {
        remove_parts(Path::new(&path));
        StoreError::Invalid(format!(
            "this store has to be upgraded, and a copy of it could not be kept first ({e}). Nothing was changed."
        ))
    })
}

/// Remove what copies of this store that were never finished left behind: each can be as large
/// as the store. Only under its write lock, or it could be one that is being made.
fn remove_parts(store: &Path) {
    let (Some(dir), Some(name)) = (store.parent(), store.file_name()) else {
        return;
    };
    let dir = match dir.as_os_str().is_empty() {
        true => Path::new("."),
        false => dir,
    };
    let starts = format!("{}.version-", name.to_string_lossy());
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let ends = ["", "-journal", "-wal", "-shm"]
            .iter()
            .any(|s| name.ends_with(&format!(".part{s}")));
        if ends && name.starts_with(&starts) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// Every step checks for what it adds instead of trusting the number: versions before
/// 0.10.0 set the number of a newer store back, so it can be too low.
fn upgrade(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(SCHEMA_V2)?;
    conn.execute_batch(SCHEMA_V3)?;
    conn.execute_batch(SCHEMA_V7)?;
    conn.execute_batch(SCHEMA_V8)?;
    conn.execute_batch(SCHEMA_V10)?;
    conn.execute_batch(SCHEMA_V11)?;
    conn.execute_batch(SCHEMA_V12)?;
    conn.execute_batch(SCHEMA_V13)?;
    conn.execute_batch(SCHEMA_V14)?;
    conn.execute_batch(SCHEMA_V15)?;
    conn.execute_batch(SCHEMA_V16)?;
    conn.execute_batch(SCHEMA_V17)?;
    conn.execute_batch(SCHEMA_V18)?;
    conn.execute_batch(SCHEMA_V19)?;
    let has_section: bool = conn
        .prepare("SELECT 1 FROM pragma_table_info('sheets') WHERE name = 'section'")?
        .exists([])?;
    if !has_section {
        conn.execute_batch("ALTER TABLE sheets ADD COLUMN section TEXT")?;
    }
    // v4: when a sheet was last revised, so a row can say why it needs confirming again.
    let has_revised_at: bool = conn
        .prepare("SELECT 1 FROM pragma_table_info('sheets') WHERE name = 'revised_at'")?
        .exists([])?;
    if !has_revised_at {
        conn.execute_batch("ALTER TABLE sheets ADD COLUMN revised_at TEXT")?;
    }
    // v5: words the agent chooses for the dashboard. A section's one-line summary for its
    // Board tile, a message's label ("corrected question"), and the open point a figure
    // shows. None is hashed or exported, and each has a fallback when it is empty.
    for (table, column, decl) in [
        ("sections", "summary", "TEXT NOT NULL DEFAULT ''"),
        ("messages", "label", "TEXT NOT NULL DEFAULT ''"),
        ("figures", "point_id", "INTEGER REFERENCES points(id)"),
        // v6: what a developer message is for, beyond its kind. `not_why` sends a decision's
        // write-up back to the agent without reopening the choice.
        ("messages", "intent", "TEXT NOT NULL DEFAULT ''"),
        // v7: how a session ended, while it is closed (NULL while open), and its PR.
        ("sessions", "closed_at", "TEXT"),
        (
            "sessions",
            "closed_outcome",
            "TEXT CHECK (closed_outcome IS NULL OR closed_outcome IN ('shipped', 'dropped'))",
        ),
        ("sessions", "closed_note", "TEXT NOT NULL DEFAULT ''"),
        ("sessions", "pr_url", "TEXT"),
        // v8: project mode. Every column is nullable or defaulted, and none enters an
        // existing item's content hash, so a v7 store reads exactly as before.
        ("sessions", "project_id", "INTEGER REFERENCES projects(id)"),
        ("sessions", "area", "TEXT"),
        ("sessions", "hold_reason", "TEXT"),
        ("requirements", "key", "TEXT"),
        ("requirements", "spec_kind", "TEXT"),
        ("requirements", "spec_text", "TEXT"),
        ("requirements", "held", "INTEGER NOT NULL DEFAULT 0"),
        ("requirements", "intent", "TEXT"),
        ("amendments", "cause", "TEXT NOT NULL DEFAULT 'developer'"),
        ("amendments", "ruling", "TEXT"),
        ("decisions", "kind", "TEXT NOT NULL DEFAULT 'design'"),
        ("decisions", "alias", "TEXT"),
        ("decisions", "layer", "TEXT"),
        ("decisions", "mechanism", "TEXT"),
        ("decisions", "prevents", "TEXT"),
        ("decisions", "repo", "TEXT"),
        ("sheets", "alias", "TEXT"),
        ("links", "pinned_revision", "INTEGER"),
    ] {
        let has: bool = conn
            .prepare(&format!(
                "SELECT 1 FROM pragma_table_info('{table}') WHERE name = '{column}'"
            ))?
            .exists([])?;
        if !has {
            conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"))?;
        }
    }
    // v9, told by the guard itself rather than by `user_version`: an older binary opening
    // this store sets the version back but leaves the trigger as it finds it.
    let has_v9_guard: bool = conn
        .prepare(
            "SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = 'links_no_update'
             AND sql LIKE '%pinned_revision%'",
        )?
        .exists([])?;
    if !has_v9_guard {
        conn.execute_batch(LINKS_GUARD_V9)?;
    }
    Ok(())
}
