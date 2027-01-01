# Project mode (schema v10)

A **project** groups the sessions that together design one larger thing (say, a
new city tram timetable). Each session is one **area** of the project, with its own
agent and its own Board, Conversation and Workbook. Items still live in exactly one session
(their home area) and are confirmed there, as before. What is new is shared across the
project: spec keys, rulings, open questions with owners, rules and patterns, references
between areas, a project page, a project check and a project export.

This file is the contract between the store/CLI/server work and the dashboard and loader
work. Change it first, then the code.

## Who decided, and how the desk knows (schema v18)

Who gave a ruling or an answer is a text, and an agent writes it. So the desk also notes the way it
came in, which no text can change. It does so in the same write, with or without several Macs.

| It came in | Noted as | Shown as |
|---|---|---|
| on the Blockers page, by the user | `page` | "answered on the page" |
| by a command: `ruling add`, or a `question add` or `question set` that gives or changes an answer, who gave it, when, its ruling, or the state `answered` | `agent` | "brought in by an agent", "the agent says: …", and the source, or "no source given" |
| before this was noted | nothing | "not recorded how". It is never guessed from the texts. |

- The table `came_in` (`kind`, `item`, `by`, `agent`, `at`) is append-only, and the newest row counts. No
  command and no agent tool can write `page`.
- `ruling add` needs `--url`, a link to where it was decided. Without one, the agent asks the user with
  `question add`, and their answer on the page records the ruling. An answer brought in with `question set`
  needs none, but then says so.
- A question that the user answered on the page keeps the words and keys that they read. `question set
  --question` and `--key` are refused for it, also after its state was changed, and say to add a question
  with a new ref. This holds until an agent brings in another answer, which then is marked as the agent's.
- `project show` has it as `came_in`, beside the records. `project check` lists what agents brought in
  as `brought_in`, and does not count it as a problem.
- The export has a column for it only if an agent brought in a ruling (`04-rulings.md`) or an answer
  (`05-open-questions.md`). It names no Mac.

## Schema v10 (0.9.0): the Linear mirror

Two new tables, nothing else changed, so an older binary on the same store is unaffected.
Neither is hashed or exported, and nothing in them can confirm or change an item.

| Table | Holds |
|---|---|
| `linear_links` | One row per line of an area's `linear-links.jsonl`: the sheet or decision, `role`, `linear` (null when nothing covers it), `kind`, `blocks`, `note`, `imported_at`. An import replaces an area's rows whole |
| `linear_tickets` | One row per Linear issue in a project: `title`, `state`, `state_type`, `assignee`, `milestone`, `url`, `fetched_at` |

- **Roles:** `needs-ticket`, `conflicts-with`, `blocked-by`, `implemented-by`,
  `answers-question`, `records-decision`, `supersedes-option`. **Kinds:** `ticket`, `question`,
  `decision`, `pr`, `issue`, `doc`, or null.
- **A gap** is a `needs-ticket` link. It has no `linear` id and is kept, counted and listed
  first. On a withdrawn item it is still listed, but not counted.
- **The desk never calls Linear.** An agent makes the read-only linear-mcp calls that
  `linear refresh` prints, then hands the results back. Nothing writes to Linear.
- **A state is as old as its `fetched_at`**, the result file's modified time. An earlier time
  never replaces a later one, and a time in the future is refused. A copy of a file gets a new
  modified time and so counts as a new read: record the file the call wrote. A ticket Linear
  doesn't return keeps its last state.
- **A link follows its item.** When the item is superseded, the link shows on what replaced it
  and says where it was recorded. Once withdrawn, it says so.
- **On the review card** a sheet or decision shows its own links. A requirement shows those of
  the items in its area that answer it, each ticket once per role with the items it came
  through. With no `implemented-by` and no `needs-ticket`, it says "no ticket linked".
- **Questions and decisions** show the state of the project's own question or ruling with the
  same ref, beside the ticket's state.

```text
linear import --project trams --dir <areas>              # every <areas>/<area>/linear-links.jsonl, all or nothing;
                                                         # closed areas are skipped and named, an empty file is refused
linear import --project trams --area data --file <jsonl> # one area
linear refresh --project trams --workspace <name>        # prints the linear_get_issues calls, and `then`
linear refresh --project trams --file issues-1.json …    # `then`: records what they returned
linear show --project trams [--area data]                # the same JSON as the API
```

| Route | Returns |
|---|---|
| `GET /api/projects/{slug}/linear` | `LinearMirror` (`web/app/utils/types.ts`): counts per area, `links` empty |
| `GET /api/projects/{slug}/linear/{area}` | The same, with that area's links |

## Schema v9 (0.7.2)

No new column. The trigger that keeps `links` append-only now lets one thing through: a
cross-area link's `pinned_revision` moving forward to its requirement's current revision.
Confirming the item does that, so the reconfirm is the re-pin; the confirmation records who,
when, and (through the item's hash) the revisions it was confirmed against. While a link is
pinned to an older revision, the item's `content_hash` also covers the newer one, so a key
amended after the page loaded refuses the confirm with 409. An item already confirmed stays
confirmed when another area's key moves; confirming it again through the API re-pins it.

## Schema v8 (additive; nothing is rewritten)

SQLite cannot widen a `CHECK`, so new meaning goes in new columns and old columns keep
their values.

| Table | Change |
|---|---|
| `projects` (new) | `id`, `slug` unique `[a-z0-9-]`, `title`, `spec_ref` (text, e.g. "tram-docs a1b2c3d4e + wiki 3 Nov"), `scope` (text), `created_at` |
| `sessions` | `project_id` (nullable FK), `area` (text key, unique within a project), `hold_reason` (text, non-empty = held: not dispatched, keys stay open) |
| `requirements` | `key` (spec key such as `TRM:FR-T07`; unique within the project), `spec_kind` (`story`, `ac`, `fr`, `platform`, `design_rule`), `spec_text` (the frozen spec wording at load), `held` (0/1: the spec marks it Proposed), `intent` (read-by-intent note; hashed when set) |
| `amendments` | `cause` (`ruling`, `spec`, `developer`; default `developer`), `ruling` (a ruling ref, required when cause is `ruling`) |
| `decisions` | `kind` (`design` default, `rule`, `pattern`), `alias` (project-unique handle such as `I-15`, `D-14`, `P-04`), `layer`, `mechanism`, `prevents`, `repo` |
| `sheets` | `alias` (e.g. `W06`, `SM3`) |
| `links` | `pinned_revision` (set only for a link to a requirement in another session; 0.7.2: confirming the item moves it to the requirement's current revision) |
| `refs` (new) | `from_kind` (`sheet`/`decision`), `from_id`, `to_kind` (`sheet`/`decision`), `to_id`, `role` (`depends`, `enforces`, `contributes`), `created_at`. Append-only |
| `rulings` (new) | `project_id`, `ref` (e.g. `RUL-98`, or `SPEC:TRM:FR-S09@2026-11-02` for a named-stakeholder spec amendment), `who`, `decided_on`, `quote`, `url`, `keys` (space-separated), `source`, `created_at`; unique (`project_id`, `ref`) |
| `questions` (new) | `project_id`, `ref` (`QRY-0112`, `TQ-D3`), `question`, `owner`, `state` (`draft`, `raised`, `answered`, `withdrawn`), `answer`, `answered_by`, `answered_on`, `ruling` (ref, when the answer became a ruling), `url`, `keys`, `created_at`, `updated_at`; unique (`project_id`, `ref`). Updatable (not hashed) |

### Rules that hold

- **A key lives in one area.** `key` is unique across the sessions of a project.
- **Origin "spec".** A requirement with a `key` shows origin `spec`. Its `spec_text` never
  changes; `text` is the effective wording.
- **A variation needs a ruling.** Amending a keyed requirement needs `cause = ruling` with a
  ruling that exists in the project, or `cause = spec` (the spec itself changed, with a
  reason naming the source). A plain developer amendment of a keyed requirement is refused.
- **Spec status, worked out:** `held` if `held = 1`; else `varied` if any amendment has
  `cause = ruling`; else `open` if a question in state `draft` or `raised` lists the key;
  else `as_spec`.
- **Cross-area links are pinned.** `--req TRM:FR-T07` from another area links to the owning
  session's requirement and records its revision then. The item's hash uses the pinned
  revision, so amending the requirement does not send it back for reconfirming; instead the
  link reports `newer_revision: true` (shown as a flag, and in `project check`).
  A cross-area link does not gate confirming.
- **Refs between items.** `--depends I-15` points at a decision (any kind) or sheet by alias
  or by `area/D-n`. Decisions are immutable, so the hash includes `area/D-n`; when the target
  is superseded or withdrawn the ref is **stale** (flag + check).
- **Hashes stay stable.** New fields enter an item's hash only when set, so every hash in a
  v7 store is unchanged after migration.

## CLI

All commands print JSON, as today.

```text
project new --slug trams --title "…" [--spec-ref "…"] [--scope "…"]
project list
project show <slug>                         # the same JSON as GET /api/projects/{slug}
project check <slug>                        # exit 3 when it finds problems
project export <slug> [--repo .]            # writes docs/solution/<slug>/; stops at what looks like a key or a mail address
session new --title … --project trams --area stops [--hold "reason"] [--tier full]

req add --session s --kind functional --origin ticket --text … \
    [--key TRM:FR-T07 --spec-kind fr [--spec-text …] [--held]] [--quote …]
req amend --session s <R-n|KEY> --text … --reason … [--ruling RUL-98 | --cause spec]
req intent --session s <R-n|KEY> --intent "one line"

ruling add RUL-98 --project trams --who "…" --date 2026-11-05 --quote "…" \
    --url https://… [--key K1,K2] [--source "…"]   # without a link it is refused
question add QRY-0112 --project trams --question "…" --owner "…" [--state raised] \
    [--url …] [--key K1,K2]
question set QRY-0112 --project trams [--state answered] [--answer "…"] \
    [--answered-by "…"] [--answered-on 2026-11-05] [--ruling RUL-100] [--owner …]
question list --project trams / ruling list --project trams

rule add --session s --alias I-08 --statement "…" --layer guard --mechanism "…" \
    [--prevents "…"] [--context "…"] [--rejected "database :: why not"]… \
    --req KEY|R-n[:why]… [--depends ALIAS]… [--supersedes D-n --reason "…"]
decision add … [--kind pattern] [--alias D-14] [--repo trams|tram-web] [--depends ALIAS]…
sheet add … [--alias W06] [--depends ALIAS]…
ref add --session s <D-n|S-n> --to <ALIAS|area/D-n> [--role depends|enforces|contributes]

import --session s --file items.json        # bulk: same validation per item, all or nothing
```

`--req` everywhere accepts `R-n` (this session), a spec key (any session in the project),
or `area/R-n`, each with an optional `:why`.

A **rule** is stored as a decision of kind `rule`: title = the statement (its only copy),
chosen option = the layer with the mechanism as its summary, rejected options = layers
considered and why not, `prevents` in its own field.

`import` file:

```json
{
  "requirements": [{"kind": "functional", "origin": "ticket", "text": "…", "key": "…", "spec_kind": "fr", "spec_text": "…", "held": false, "quote": "…", "intent": "read by intent: …"}],
  "amendments":   [{"req": "TRM:FR-T01", "text": "…", "reason": "…", "ruling": "RUL-98"}],   // or "cause": "spec" with no ruling
  "rules":        [{"alias": "I-08", "statement": "…", "layer": "guard", "mechanism": "…", "prevents": "…", "context": "…", "rejected": [{"label": "database", "reason": "…"}], "req": ["TRM:FR-T09:why"], "depends": []}],
  "decisions":    [{"title": "…", "context": "…", "kind": "design", "alias": "D-14", "repo": "trams", "chosen": {"label": "…", "summary": "…"}, "rejected": [{"label": "…", "summary": "…", "reason": "…"}], "req": ["…"], "depends": []}],
  "sheets":       [{"kind": "workflow", "title": "…", "alias": "W06", "body": "…", "mermaid": "…", "section": "workflows", "req": ["…"], "depends": []}]
}
```

Items are added in that order (requirements, amendments, rules, decisions, sheets), and an
item may depend on an alias defined earlier in the same file. The output lists every ref
created, keyed by alias where there is one.

## API

| Route | Returns |
|---|---|
| `GET /api/projects` | `{projects: [{slug, title, areas: n, needs_you, left_open, keys: {total, as_spec, varied, open, held, covered, confirmed}}]}` |
| `GET /api/projects/{slug}` | `ProjectView` below |
| `GET /api/projects/{slug}/preview` | 0.7.1: `{files: [{path, markdown, items_total, items_confirmed, open_questions, left_open, ready}]}`: what `project export` would write now, rendered in memory. Writes nothing; the export stays on the CLI |
| `POST /api/projects/{slug}/questions` | 0.7.1, developer only: `{area, question, owner, keys}` records a draft question `AREA-Qn` (next free n) and returns `{question}` |
| `POST /api/projects/{slug}/questions/{ref}/answer` | 0.7.1, developer only: `{answer}` records the answer on a draft or raised question (`answered_by` the developer, `answered_on` today) and a ruling with the same ref, keys and quote, both or neither. Returns `{question, ruling}`; 422 once answered or withdrawn |
| `GET /api/whoami` | `{developer, name}`: `name` (0.7.1) is the name confirms are recorded under |
| `GET /api/sessions` | as today, plus `project` (slug or null) and `area` per session |
| `GET /api/sessions/{slug}` | as today, plus the fields below |

```ts
interface ProjectView {
  project: { slug: string; title: string; spec_ref: string; scope: string }
  keys: { total: number; as_spec: number; varied: number; open: number; held: number; covered: number; confirmed: number }
  areas: Array<{
    slug: string; title: string; area: string; hold_reason: string | null
    keys: number; covered: number; needs_you: number; open_points: number
    // 0.23.5: set while the session is closed, and then what would need you were it open;
    // `needs_you` and `open_points` are 0 then, and `inbox` has nothing from this area
    left_open: number | null
    rules: number; decisions: number; sheets: number
    coverage: Coverage
    // 0.7.1: every live item and how many are confirmed
    items: { total: number; confirmed: number; requirements: number; sheets: number; decisions: number; rules: number; patterns: number }
    // 0.7.1: refs from live items in other areas to this area's sheets and decisions
    links_in: number
  }>
  requirements: Array<{
    key: string; ref: string; area: string; session: string; spec_kind: string
    spec_status: 'as_spec' | 'varied' | 'open' | 'held'; status: Status
    covered: boolean; text: string; spec_text: string; intent: string | null
    rulings: string[]; questions: string[]
    verbatim: boolean   // 0.7.1: text is spec_text word for word, whitespace aside
  }>
  rulings: Array<{ ref: string; who: string; decided_on: string; quote: string; url: string | null; keys: string[]; source: string }>
  questions: Array<{ ref: string; question: string; owner: string; state: string; answer: string | null; answered_by: string | null; answered_on: string | null; ruling: string | null; url: string | null; keys: string[] }>
  rules: Array<{ alias: string | null; ref: string; area: string; session: string; kind: 'rule' | 'pattern' | 'design'; title: string; layer: string | null; status: Status }>
  inbox: Array<{ session: string; area: string; ref: string; label: string | null; kind: 'point' | 'requirement' | 'sheet' | 'decision'; title: string; why: string; blocks: number }>
  check: ProjectCheck
}

interface ProjectCheck {
  ok: boolean
  unowned_keys: string[]          // keys in a ruling or question that no area holds
  gaps: Array<{ key: string; area: string }>
  stale_refs: Array<{ from: string; to: string; why: 'superseded' | 'withdrawn' }>
  newer_revisions: Array<{ from: string; key: string; pinned: number; now: number }>
  unruled_amendments: Array<{ key: string; revision: number }>
  open_but_settled: Array<{ key: string; question: string; by: string }>   // 0.7.2: a warning; `ok` does not need it empty
  duplicate_aliases: string[]
}
```

Additions to the session package (all optional / null for a session with no project):

- `session.project`, `session.area`, `session.hold_reason`
- requirement: `key`, `spec_kind`, `spec_text`, `spec_status`, `held`, `intent`; each
  amendment gains `cause` and `ruling`
- decision: `kind`, `alias`, `layer`, `mechanism`, `prevents`, `repo`,
  `refs: [{to, to_alias, to_title, role, stale}]`
- sheet: `alias`, `refs` (as above)
- link: `area` (the other session's area when cross-area; `requirement` is then the remote
  key, or `area/R-n` when it has none), `key`, `pinned_revision`, `newer_revision`

`inbox.blocks` is how many items elsewhere in the project link to or depend on the item;
the inbox is ordered by `blocks`, then oldest first. A closed area has nothing in it, because an
answer there would be refused: the area says "1 left open at close" instead, and reopening its
session brings its items back.

### The project view (0.7.1)

The project page is four screens on the way from loaded keys to a confirmed document:

| Screen | Route | For |
|---|---|---|
| Home | `/projects/{slug}` | the six stages (loaded, proposed, confirmed, settled, checked, ready), the next area and why (or, when no area has anything for you, what is open still and who it waits for), every area in review order with its open questions, what is left by kind of reading |
| Area review | `/projects/{slug}/areas/{area}?pass=…&item=…` | one area's waiting items in five passes: same as the spec (batch), varied by a ruling, open/reworded/inferred, decisions/rules/patterns, sheets. Confirm (`C`), send back (`B`), raise a question (`Q`), `J`/`K` |
| Blockers | `/projects/{slug}/blockers` | open questions by who acts: the developer's first (area-agent conflicts `AREA-Qn` on top), answerable in place; then owners to chase; stale refs; held areas |
| Document | `/projects/{slug}/document` | every export file with confirmed / total, a preview, and the gate (every item confirmed, the seven check lists; open questions listed, not blocking). Shows the CLI command |
| Registers | `/projects/{slug}/registers` | the 0.7.0 page: keys, rules, rulings, questions, check, inbox, area tiles |

Area order: areas with work left, by `links_in` (what other areas' design leans on), then by
summed inbox `blocks`; then areas closed with something left open; then confirmed areas; held areas
last.

A question is the developer's when its owner's lead name (before "with", "via", "and", a
bracket or a list) is the name `whoami` returns.

**Send back** posts a developer message pinned to the item (`POST /api/sessions/{slug}/messages`
with `section` = `requirements`, `decisions`, or the sheet's section, and `ref` = the item's ref).
The body starts `Sent back from review: <label> (<ref>).` and then carries the developer's note.
The area agent reads it with `drafting-desk inbox --session <slug>`, rewrites the item (`req
amend`, a superseding decision or sheet) and leaves it to be confirmed again. The item stays
in the review until it is confirmed.

If the developer had confirmed the item, it changes or is replaced only once they agree: see
"A change to something confirmed waits for the developer" in `architecture.md`.

**Batch confirm** is `POST /api/sessions/{slug}/confirm` with the ticked items, each with the
content hash that was on screen, as for any confirm.

## Export: `docs/solution/<slug>/`

Keys and mail addresses stop it as they stop a session's package, with the same
`--accept-findings <code>`: see "What must not leave with an export" in [architecture.md](architecture.md).

```text
README.md                 status banner (N of M confirmed), how to read, areas
01-scope-and-baseline.md  every key: spec status, effective text, rulings, questions; variations; read-by-intent
02-rules.md               every rule, once, with anchor
03-patterns.md
areas/<area>.md           per area: its sheets, decisions, rules (by ref), refs out
04-rulings.md
05-open-questions.md      grouped by owner
06-traceability.md        key → items, generated
07-lands-in.md            decisions grouped by repo
package.json              every file with its sha256, and a digest over all of it
```

`drafting-desk verify docs/solution/<slug>` checks an export as it checks a session's package:
it names every changed, missing and added file, every link, and says whether `package.json` was
changed. The answer's `kind` is `project`. Its limits:

- An export from before 0.18.0 has no digest. Its files are compared with its list, but nothing
  shows whether `package.json` was changed. So `ok` is `false` and the exit code
  is 4, even if nothing was changed. The answer says so, and a new export settles it.
- It says whether the files are as exported, not whether they still match the record.
- The digest isn't a signature: somebody who rewrites everything consistently isn't noticed.
