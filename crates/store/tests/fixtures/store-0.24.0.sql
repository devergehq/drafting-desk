-- A made-up store as Drafting Desk 0.24.0 left it (version 17): made with its commands, and
-- Q-1 answered on its page. Written with sqlite3's .dump.
PRAGMA foreign_keys=OFF;
BEGIN TRANSACTION;
CREATE TABLE sessions (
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
, closed_at TEXT, closed_outcome TEXT CHECK (closed_outcome IS NULL OR closed_outcome IN ('shipped', 'dropped')), closed_note TEXT NOT NULL DEFAULT '', pr_url TEXT, project_id INTEGER REFERENCES projects(id), area TEXT, hold_reason TEXT);
INSERT INTO sessions VALUES(1,'oven-times','Oven times','idea',NULL,'Bread at seven','full','open','2026-12-28T07:49:11Z','2026-12-28T07:49:12Z',NULL,NULL,'',NULL,NULL,NULL,NULL);
INSERT INTO sessions VALUES(2,'stops','Stops','idea',NULL,'Stops','full','open','2026-12-28T07:49:11Z','2026-12-28T07:49:11Z',NULL,NULL,'',NULL,1,'stops',NULL);
CREATE TABLE requirements (
    id              INTEGER PRIMARY KEY,
    session_id      INTEGER NOT NULL REFERENCES sessions(id),
    num             INTEGER NOT NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('story', 'criterion', 'functional')),
    origin          TEXT NOT NULL CHECK (origin IN ('ticket', 'developer', 'agent')),
    source_quote    TEXT,
    text            TEXT NOT NULL CHECK (length(trim(text)) > 0),
    revision        INTEGER NOT NULL DEFAULT 1,
    withdrawn_reason TEXT,
    created_at      TEXT NOT NULL, key TEXT, spec_kind TEXT, spec_text TEXT, held INTEGER NOT NULL DEFAULT 0, intent TEXT,
    UNIQUE (session_id, num)
);
INSERT INTO requirements VALUES(1,1,1,'criterion','ticket',NULL,'Bread at seven',1,NULL,'2026-12-28T07:49:11Z',NULL,NULL,NULL,0,NULL);
CREATE TABLE amendments (
    id             INTEGER PRIMARY KEY,
    requirement_id INTEGER NOT NULL REFERENCES requirements(id),
    revision       INTEGER NOT NULL,
    previous_text  TEXT NOT NULL,
    new_text       TEXT NOT NULL,
    reason         TEXT NOT NULL CHECK (length(trim(reason)) > 0),
    created_at     TEXT NOT NULL
, cause TEXT NOT NULL DEFAULT 'developer', ruling TEXT);
CREATE TABLE sheets (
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
    created_at       TEXT NOT NULL, section TEXT, revised_at TEXT, alias TEXT,
    UNIQUE (session_id, num)
);
CREATE TABLE decisions (
    id               INTEGER PRIMARY KEY,
    session_id       INTEGER NOT NULL REFERENCES sessions(id),
    num              INTEGER NOT NULL,
    title            TEXT NOT NULL CHECK (length(trim(title)) > 0),
    context          TEXT NOT NULL DEFAULT '',
    superseded_by    INTEGER REFERENCES decisions(id),
    withdrawn_reason TEXT,
    created_at       TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'design', alias TEXT, layer TEXT, mechanism TEXT, prevents TEXT, repo TEXT,
    UNIQUE (session_id, num)
);
INSERT INTO decisions VALUES(1,1,1,'Clock','',NULL,NULL,'2026-12-28T07:49:11Z','design',NULL,NULL,NULL,NULL,NULL);
CREATE TABLE options (
    id              INTEGER PRIMARY KEY,
    decision_id     INTEGER NOT NULL REFERENCES decisions(id),
    position        INTEGER NOT NULL,
    label           TEXT NOT NULL CHECK (length(trim(label)) > 0),
    summary         TEXT NOT NULL DEFAULT '',
    chosen          INTEGER NOT NULL CHECK (chosen IN (0, 1)),
    rejected_reason TEXT,
    CHECK (chosen = 1 OR length(trim(coalesce(rejected_reason, ''))) > 0)
);
INSERT INTO options VALUES(1,1,0,'Wall','seen',1,NULL);
INSERT INTO options VALUES(2,1,1,'Oven','near',0,'hot');
CREATE TABLE links (
    id             INTEGER PRIMARY KEY,
    requirement_id INTEGER NOT NULL REFERENCES requirements(id),
    target_kind    TEXT NOT NULL CHECK (target_kind IN ('sheet', 'decision')),
    target_id      INTEGER NOT NULL,
    role           TEXT NOT NULL CHECK (role IN ('satisfies', 'illustrates')),
    rationale      TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL, pinned_revision INTEGER,
    UNIQUE (requirement_id, target_kind, target_id)
);
INSERT INTO links VALUES(1,1,'decision',1,'satisfies','','2026-12-28T07:49:11Z',NULL);
CREATE TABLE confirmations (
    id           INTEGER PRIMARY KEY,
    target_kind  TEXT NOT NULL CHECK (target_kind IN ('requirement', 'sheet', 'decision')),
    target_id    INTEGER NOT NULL,
    content_hash TEXT NOT NULL,
    confirmed_by TEXT NOT NULL,
    confirmed_at TEXT NOT NULL
);
CREATE TABLE sections (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    key         TEXT NOT NULL,
    hidden      INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    template    TEXT,
    heading     TEXT NOT NULL DEFAULT '',
    intro       TEXT NOT NULL DEFAULT '', summary TEXT NOT NULL DEFAULT '',
    UNIQUE (session_id, key)
);
CREATE TABLE points (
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
CREATE TABLE point_options (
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
CREATE TABLE point_reqs (
    point_id       INTEGER NOT NULL REFERENCES points(id),
    requirement_id INTEGER NOT NULL REFERENCES requirements(id),
    UNIQUE (point_id, requirement_id)
);
CREATE TABLE entries (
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
CREATE TABLE figures (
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
    created_at       TEXT NOT NULL, point_id INTEGER REFERENCES points(id),
    UNIQUE (session_id, num)
);
CREATE TABLE messages (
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
    created_at  TEXT NOT NULL, label TEXT NOT NULL DEFAULT '', intent TEXT NOT NULL DEFAULT '',
    CHECK (author = 'agent' OR kind IN ('say', 'choice', 'reply')),
    CHECK (author = 'developer' OR kind IN ('say', 'proposal'))
);
INSERT INTO messages VALUES(1,1,'developer','say','board',NULL,'','Good','',NULL,NULL,NULL,NULL,'2026-12-28T07:49:12Z','','');
CREATE TABLE message_reads (
    message_id INTEGER PRIMARY KEY REFERENCES messages(id),
    read_at    TEXT NOT NULL
);
INSERT INTO message_reads VALUES(1,'2026-12-28T07:49:12Z');
CREATE TABLE presence (
    session_id       INTEGER PRIMARY KEY REFERENCES sessions(id),
    listening_at     TEXT,
    activity         TEXT,
    activity_section TEXT,
    activity_ref     TEXT,
    activity_at      TEXT
);
CREATE TABLE session_events (
    id          INTEGER PRIMARY KEY,
    session_id  INTEGER NOT NULL REFERENCES sessions(id),
    event       TEXT NOT NULL CHECK (event IN ('closed', 'reopened')),
    outcome     TEXT CHECK (outcome IS NULL OR outcome IN ('shipped', 'dropped')),
    note        TEXT NOT NULL DEFAULT '',
    by          TEXT NOT NULL,
    at          TEXT NOT NULL
);
CREATE TABLE projects (
    id         INTEGER PRIMARY KEY,
    slug       TEXT NOT NULL UNIQUE,
    title      TEXT NOT NULL CHECK (length(trim(title)) > 0),
    spec_ref   TEXT NOT NULL DEFAULT '',
    scope      TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
INSERT INTO projects VALUES(1,'trams','Trams','','','2026-12-28T07:49:11Z');
CREATE TABLE rulings (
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
INSERT INTO rulings VALUES(1,1,'RUL-1','Product owner','2026-12-14','Closed stops go','https://example.com/1','[]','','2026-12-28T07:49:11Z');
INSERT INTO rulings VALUES(2,1,'RUL-2','Product owner','2026-12-14','Said in a call',NULL,'[]','','2026-12-28T07:49:11Z');
INSERT INTO rulings VALUES(3,1,'Q-1','Nora','2026-12-28','The wall',NULL,'[]','answered in the dashboard','2026-12-28T07:49:12Z');
CREATE TABLE questions (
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
INSERT INTO questions VALUES(1,1,'Q-1','Which clock?','Nora','answered','The wall','Nora','2026-12-28','Q-1',NULL,'[]','2026-12-28T07:49:11Z','2026-12-28T07:49:12Z');
INSERT INTO questions VALUES(2,1,'Q-2','Which stop?','Nora','answered','The first','Nora','2026-12-14',NULL,NULL,'[]','2026-12-28T07:49:11Z','2026-12-28T07:49:12Z');
CREATE TABLE refs (
    id         INTEGER PRIMARY KEY,
    from_kind  TEXT NOT NULL CHECK (from_kind IN ('sheet', 'decision')),
    from_id    INTEGER NOT NULL,
    to_kind    TEXT NOT NULL CHECK (to_kind IN ('sheet', 'decision')),
    to_id      INTEGER NOT NULL,
    role       TEXT NOT NULL CHECK (role IN ('depends', 'enforces', 'contributes')),
    created_at TEXT NOT NULL,
    UNIQUE (from_kind, from_id, to_kind, to_id)
);
CREATE TABLE linear_links (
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
CREATE TABLE linear_tickets (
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
CREATE TABLE presses (
    id     TEXT PRIMARY KEY,
    place  TEXT NOT NULL,
    what   TEXT NOT NULL,
    answer TEXT NOT NULL,
    at     INTEGER NOT NULL
);
CREATE TABLE changes (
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
CREATE TABLE earlier (
    id          INTEGER PRIMARY KEY,
    target_kind TEXT NOT NULL,
    target_id   INTEGER NOT NULL,
    revision    INTEGER NOT NULL,
    said        TEXT NOT NULL,
    kept_at     TEXT NOT NULL
);
CREATE TABLE edits (
    change_id INTEGER PRIMARY KEY REFERENCES changes(id),
    says      TEXT NOT NULL
);
CREATE TABLE settled_before (
    id          INTEGER PRIMARY KEY,
    point_id    INTEGER NOT NULL REFERENCES points(id),
    decision_id INTEGER NOT NULL REFERENCES decisions(id),
    until       TEXT NOT NULL
);
CREATE TABLE heard (
    id       INTEGER PRIMARY KEY,
    point_id INTEGER NOT NULL REFERENCES points(id),
    option   TEXT NOT NULL,
    words    TEXT NOT NULL,
    heard_at TEXT NOT NULL
);
CREATE TABLE heard_answers (
    heard_id   INTEGER PRIMARY KEY REFERENCES heard(id),
    agreed     INTEGER NOT NULL CHECK (agreed IN (0, 1)),
    message_id INTEGER NOT NULL REFERENCES messages(id)
);
CREATE TABLE withdrawals (
    id       INTEGER PRIMARY KEY,
    point_id INTEGER NOT NULL REFERENCES points(id),
    reason   TEXT NOT NULL,
    asked_at TEXT NOT NULL
);
CREATE TABLE withdrawal_answers (
    withdrawal_id INTEGER PRIMARY KEY REFERENCES withdrawals(id),
    answer        TEXT NOT NULL CHECK (answer IN ('yes', 'no', 'dropped')),
    message_id    INTEGER REFERENCES messages(id),
    at            TEXT NOT NULL
);
CREATE TRIGGER amendments_no_update BEFORE UPDATE ON amendments
BEGIN SELECT RAISE(ABORT, 'amendments are append-only'); END;
CREATE TRIGGER amendments_no_delete BEFORE DELETE ON amendments
BEGIN SELECT RAISE(ABORT, 'amendments are append-only'); END;
CREATE TRIGGER confirmations_no_update BEFORE UPDATE ON confirmations
BEGIN SELECT RAISE(ABORT, 'confirmations are append-only'); END;
CREATE TRIGGER confirmations_no_delete BEFORE DELETE ON confirmations
BEGIN SELECT RAISE(ABORT, 'confirmations are append-only'); END;
CREATE TRIGGER links_no_delete BEFORE DELETE ON links
BEGIN SELECT RAISE(ABORT, 'links are append-only'); END;
CREATE TRIGGER requirements_no_delete BEFORE DELETE ON requirements
BEGIN SELECT RAISE(ABORT, 'withdraw a requirement instead of deleting it'); END;
CREATE TRIGGER sheets_no_delete BEFORE DELETE ON sheets
BEGIN SELECT RAISE(ABORT, 'withdraw or supersede a sheet instead of deleting it'); END;
CREATE TRIGGER decisions_no_delete BEFORE DELETE ON decisions
BEGIN SELECT RAISE(ABORT, 'withdraw or supersede a decision instead of deleting it'); END;
CREATE TRIGGER messages_no_update BEFORE UPDATE ON messages
BEGIN SELECT RAISE(ABORT, 'messages are append-only'); END;
CREATE TRIGGER messages_no_delete BEFORE DELETE ON messages
BEGIN SELECT RAISE(ABORT, 'messages are append-only'); END;
CREATE TRIGGER points_no_delete BEFORE DELETE ON points
BEGIN SELECT RAISE(ABORT, 'withdraw an open point instead of deleting it'); END;
CREATE TRIGGER point_options_no_update BEFORE UPDATE ON point_options
BEGIN SELECT RAISE(ABORT, 'an open point''s options are fixed; withdraw it and add a new one'); END;
CREATE TRIGGER point_options_no_delete BEFORE DELETE ON point_options
BEGIN SELECT RAISE(ABORT, 'an open point''s options are fixed; withdraw it and add a new one'); END;
CREATE TRIGGER session_events_no_update BEFORE UPDATE ON session_events
BEGIN SELECT RAISE(ABORT, 'session events are append-only'); END;
CREATE TRIGGER session_events_no_delete BEFORE DELETE ON session_events
BEGIN SELECT RAISE(ABORT, 'session events are append-only'); END;
CREATE TRIGGER refs_no_update BEFORE UPDATE ON refs
BEGIN SELECT RAISE(ABORT, 'refs are append-only'); END;
CREATE TRIGGER refs_no_delete BEFORE DELETE ON refs
BEGIN SELECT RAISE(ABORT, 'refs are append-only'); END;
CREATE TRIGGER rulings_no_delete BEFORE DELETE ON rulings
BEGIN SELECT RAISE(ABORT, 'rulings are kept'); END;
CREATE TRIGGER changes_answered_once BEFORE UPDATE ON changes
WHEN OLD.answer IS NOT NULL OR NEW.answer IS NULL
  OR NEW.target_kind <> OLD.target_kind OR NEW.target_id <> OLD.target_id OR NEW.by_id IS NOT OLD.by_id
  OR NEW.reason <> OLD.reason OR NEW.asked_at <> OLD.asked_at
BEGIN SELECT RAISE(ABORT, 'a change is answered once, and what was asked stays'); END;
CREATE TRIGGER changes_no_delete BEFORE DELETE ON changes
BEGIN SELECT RAISE(ABORT, 'changes are append-only'); END;
CREATE TRIGGER earlier_no_update BEFORE UPDATE ON earlier
BEGIN SELECT RAISE(ABORT, 'earlier texts are append-only'); END;
CREATE TRIGGER earlier_no_delete BEFORE DELETE ON earlier
BEGIN SELECT RAISE(ABORT, 'earlier texts are append-only'); END;
CREATE TRIGGER edits_no_update BEFORE UPDATE ON edits
BEGIN SELECT RAISE(ABORT, 'edits are append-only'); END;
CREATE TRIGGER edits_no_delete BEFORE DELETE ON edits
BEGIN SELECT RAISE(ABORT, 'edits are append-only'); END;
CREATE TRIGGER settled_before_no_update BEFORE UPDATE ON settled_before
BEGIN SELECT RAISE(ABORT, 'what settled a question before is append-only'); END;
CREATE TRIGGER settled_before_no_delete BEFORE DELETE ON settled_before
BEGIN SELECT RAISE(ABORT, 'what settled a question before is append-only'); END;
CREATE TRIGGER heard_no_update BEFORE UPDATE ON heard
BEGIN SELECT RAISE(ABORT, 'what was heard is append-only'); END;
CREATE TRIGGER heard_no_delete BEFORE DELETE ON heard
BEGIN SELECT RAISE(ABORT, 'what was heard is append-only'); END;
CREATE TRIGGER heard_answers_no_update BEFORE UPDATE ON heard_answers
BEGIN SELECT RAISE(ABORT, 'answers to what was heard are append-only'); END;
CREATE TRIGGER heard_answers_no_delete BEFORE DELETE ON heard_answers
BEGIN SELECT RAISE(ABORT, 'answers to what was heard are append-only'); END;
CREATE TRIGGER withdrawals_no_update BEFORE UPDATE ON withdrawals
BEGIN SELECT RAISE(ABORT, 'requests to withdraw are append-only'); END;
CREATE TRIGGER withdrawals_no_delete BEFORE DELETE ON withdrawals
BEGIN SELECT RAISE(ABORT, 'requests to withdraw are append-only'); END;
CREATE TRIGGER withdrawal_answers_no_update BEFORE UPDATE ON withdrawal_answers
BEGIN SELECT RAISE(ABORT, 'answers to requests to withdraw are append-only'); END;
CREATE TRIGGER withdrawal_answers_no_delete BEFORE DELETE ON withdrawal_answers
BEGIN SELECT RAISE(ABORT, 'answers to requests to withdraw are append-only'); END;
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
CREATE UNIQUE INDEX one_chosen_option ON options(decision_id) WHERE chosen = 1;
CREATE UNIQUE INDEX changes_one_waits ON changes (target_kind, target_id) WHERE answer IS NULL;
CREATE INDEX amendments_by_requirement ON amendments (requirement_id);
CREATE INDEX options_by_decision ON options (decision_id);
CREATE INDEX confirmations_by_target ON confirmations (target_kind, target_id);
CREATE INDEX messages_by_session ON messages (session_id);
CREATE INDEX links_by_target ON links (target_kind, target_id);
COMMIT;
PRAGMA user_version = 17;
