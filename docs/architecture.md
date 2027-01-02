# Drafting Desk: architecture

One local binary, `drafting-desk`, built from three Rust crates on one SQLite file, with a
Nuxt dashboard embedded in it. The same shape as Review Desk, so the two can be run, built
and reasoned about the same way.

```mermaid
flowchart LR
  subgraph CC[Claude Code session]
    SK[drafting-desk skill] -->|dispatches| AG[sheet agents]
  end
  SK -->|"session / req / decision"| CLI
  AG -->|"sheet add"| CLI
  LIN[(Linear MCP)] -->|ticket| SK
  CLI[crates/cli<br/>drafting-desk] --> ST[crates/store]
  SRV[crates/server<br/>serve] --> ST
  ST --> DB[(~/.drafting-desk/desk.db)]
  DEV((Developer)) -->|"reads, confirms<br/>(cookie)"| DASH[web/ dashboard<br/>embedded in binary]
  DASH -->|"GET /api, POST confirm"| SRV
  CLI -->|export| PKG[repo/docs/desk/slug/]
  PKG --> PR[PR description]
  PKG -->|package.json| RD[Review Desk]
```

| Part | What it owns |
|---|---|
| `crates/store` | The schema, every rule, status derivation, content hashes, export and verify. |
| `crates/cli` | The `drafting-desk` command agents call. Prints JSON. **Has no confirm command.** |
| `crates/server` | `drafting-desk serve`: the JSON API and the embedded dashboard on loopback. The only place the developer confirms, answers an open point, accepts a proposal, or writes to the agent. |
| `web/` | Nuxt 4, static, client-only. `nuxt generate` → `web/.output/public` → embedded by `crates/server/build.rs`. |
| Locus `skills/drafting-desk` | How a Claude Code session runs a drafting session: tiers, seeding from Linear, the conversation, dispatching sheet agents, export, reconcile. Ships with the Locus plugin, not this repo. |

## Data model

```mermaid
erDiagram
  SESSION ||--o{ REQUIREMENT : has
  SESSION ||--o{ SHEET : has
  SESSION ||--o{ DECISION : has
  REQUIREMENT ||--o{ AMENDMENT : "append-only"
  DECISION ||--|{ OPTION : "1 chosen, n rejected"
  REQUIREMENT ||--o{ LINK : "answered by"
  LINK }o--|| SHEET : "target"
  LINK }o--|| DECISION : "target"
  SHEET ||--o| SHEET : supersedes
  DECISION ||--o| DECISION : supersedes
  CONFIRMATION }o--|| REQUIREMENT : "content hash"
  CONFIRMATION }o--|| SHEET : "content hash"
  CONFIRMATION }o--|| DECISION : "content hash"
```

| Entity | Key fields | Notes |
|---|---|---|
| Session | slug, title, source_kind (ticket/idea), source_ref, source_text, tier (lite/full), state (open/exported) | Slug is generated from the title, `[a-z0-9-]`, ≤ 64 chars, made unique. |
| Requirement | `R-n`, kind (story/criterion/functional), origin (ticket/developer/agent), source_quote, text, revision, withdrawn_reason | Never deleted. Amending bumps the revision. |
| Amendment | revision, previous_text, new_text, reason | Append-only (trigger). |
| Sheet | `S-n`, kind (architecture/erd/uml/sequence/state/workflow/other), title, body (markdown), mermaid, revision, author (agent/developer), superseded_by, withdrawn_reason | Must link to ≥ 1 requirement. |
| Decision | `D-n`, title, context, superseded_by, withdrawn_reason | Must link to ≥ 1 requirement. |
| Option | label, summary, chosen, rejected_reason | Exactly one chosen (unique index). A rejected option must say why it lost (check constraint). |
| Link | requirement → sheet or decision, role (satisfies/illustrates), rationale | Append-only. Only `satisfies` counts toward coverage. |
| Confirmation | target, content_hash, confirmed_by, confirmed_at | Append-only. Written only by the server's developer path. |
| Change | target, by → the item that would replace it, reason, asked_at, answer (yes/no/dropped), note, answered_by | What an agent asks for on a confirmed item (v12). At most one open for each item; an answer is final (trigger). |
| Earlier | target, revision, said, kept_at | What an edit overwrote (v12). Append-only (trigger). |

### The working desk (schema v2)

Around the package sits the desk the dashboard shows while a session runs. None of it is
exported, and none of it confirms anything.

| Entity | Key fields | Notes |
|---|---|---|
| Section | key (problem, today, frontend, backend, data, workflows, requirements, decisions, plan, delivery), hidden, template (notes/frontend/backend/requirements/decisions), heading, intro | One row per session and section, created on first change. Defaults apply until then. |
| Open point | `Q-n`, label (e.g. `1a`), kind (question/scope), section, title, question, context, resolved_by → decision, settled_before, withdrawn_reason | A question with two or more options and **no choice**. It is settled as long as the decision recorded for it, or the last one that replaced that, is not withdrawn. Otherwise it is open again, with the developer's choice if there was one, and `settled_before` names what was withdrawn. Options are fixed (trigger); a changed question is a new point. |
| Point option | label, title, summary, cost, undo | `cost` is one point per line; `undo` is how hard it is to undo. |
| Entry | `E-n`, section, kind (note/state), text, detail, tag (agreed/open/gap/info), point | Notes on a page, rows in a front-end states table. **The tag is the agent's label, not a confirmation.** |
| Figure | `F-n`, section, title, caption, tag, PNG bytes, sha256 | PNG only (signature checked), at most 8 MiB. Served sandboxed. |
| Message | author (agent/developer), kind (say/proposal/choice/reply), section or `board`, ref, title, body, touches, option, point_hash, reply_to, verdict | Append-only (trigger). The schema refuses an agent `choice` or `reply` and a developer `proposal`. |
| Message read | message → read_at | Written when the agent reads its inbox, so the dashboard can say whether the agent has seen a message. |

`sheets.section` (added in v2, not part of the sheet's hash) places a sheet on a section's
page. A version 1 store is migrated on open: new tables are created and that one column is
added; nothing is rewritten.

**What a sheet is, on the page:** one write-up by an agent: text, tables or a diagram. It lives on one
page of the workbook (Delivery, Data and so on). "Sheets" in an area's review lists those of all its
pages, and names the page of each. `SheetBody.vue` draws the text in both places. On a page of the
workbook a click on the title opens and closes a sheet; with more than three in force they begin
closed, and a withdrawn or replaced one always does, at the end. A closed sheet has no Confirm.

**Worked out, like status:** an open point is *open*, *answered* (the developer chose; the
agent has not recorded the decision yet), *resolved* (a decision settles it) or *withdrawn*.
A live criterion is *covered* (a live sheet or decision satisfies it), *open* (an unresolved
point is about it) or a *gap*. The agent is *unread*, *working* or *waiting for you*,
depending on who spoke last and whether the agent has read it.

### What the agent is doing (schema v3)

One more table, `presence`: one row per session, written only by the CLI the agent drives.

| Field | Written by | Meaning |
|---|---|---|
| `listening_at` | `inbox --wait`, on every 750 ms poll | The heartbeat. Stale after 10 s. Where Macs are joined, each one that listens has a row of its own in `listeners` instead ([below](#several-macs)). |
| `activity`, `activity_section`, `activity_ref`, `activity_at` | `activity` (optional) | The agent's own line. Cleared by its next `say` or `activity --clear`; stale after 15 min. |

It is not hashed, not exported and confers nothing: it cannot confirm, answer or decide.
The top bar's strip is worked out from it and from the messages, in this order:

1. **Working:** a developer item the agent read through `inbox` and has not answered yet,
   read within the last 15 minutes; or a fresh `activity` line; or a fresh heartbeat with
   something still queued (it is about to pick it up). A read item is **answered** when the
   agent posts any later message, when a choice's point is resolved or withdrawn, or when the
   agent changes that item or its section (entry, figure, point, sheet, decision, requirement,
   amendment) after the moment it read it.
2. **Waiting for you:** a fresh heartbeat, and something **needs you** (below) or an
   unanswered proposal waits on the developer.
3. **Idle:** a fresh heartbeat and nothing waiting.
4. **Not listening:** none of the above. Anything queued will sit there.

The **queue** is every developer message or choice not yet read through `inbox`, oldest
first. **On what** is the `activity` line if fresh, else the oldest item in hand. The three
thresholds are constants in `crates/store/src/activity.rs`.

### Status is worked out, never stored

There is no `status` column to set. Each time an item is read:

```mermaid
stateDiagram-v2
  [*] --> Proposed: recorded
  Proposed --> Confirmed: developer confirms this content
  Confirmed --> NeedsReconfirm: a requirement it answers changes
  NeedsReconfirm --> Confirmed: developer confirms again
  Proposed --> Superseded: a later item supersedes it
  Proposed --> Withdrawn: withdrawn with a reason
  Confirmed --> Asked: an agent edits, replaces or withdraws it
  Asked --> Superseded: developer confirms the new one
  Asked --> Withdrawn: developer agrees
  Asked --> Confirmed: developer keeps it, or agrees to the edit
  state "Confirmed, a change waits" as Asked
```

- **Withdrawn** if it has a withdrawal reason; **Superseded** if a later item replaced it.
- Otherwise its **content hash** is computed: for a requirement, kind + text + revision;
  for a sheet, kind + title + body + Mermaid + revision + its links *with each linked
  requirement's current revision*; for a decision, title + context + options + links +
  supersedes.
- **Confirmed** if a confirmation row carries that exact hash; **Needs reconfirm** if
  confirmations exist but none match; **Proposed** if there are none.

Because a sheet's hash includes the revisions of the requirements it answers, amending a
requirement turns everything confirmed against it into "needs reconfirm" with no update
anywhere. A sheet or decision can only be confirmed after every live requirement it links
to is confirmed.

### A change to something confirmed waits for the developer (schema v12, edits v13)

An item the developer confirmed stays in force until they agree to replace or withdraw it. That
holds for one that needs reconfirming too: *confirmed* here means that they confirmed any version
of it, so that editing it first is no way around this. An item they never confirmed is replaced or
withdrawn at once, as before.

`decision add --supersedes`, `sheet add --supersedes` and `withdraw` then only ask. The command
says so (`waits_to_replace` or `waits`, and a `note`), and the request is a row in `changes`. Until
it is answered the old item is live, keeps its alias, and counts as what is in force. Its
`waiting` names the change; the new item's `replaces` names the old one.

| On the page | The question | The answers |
|---|---|---|
| The new item | "Replaces D-1, which you confirmed on 12 December. D-1 stays in force until you confirm this." | "Confirm D-2 and replace D-1", "No, keep D-1" |
| The item that would go | "The agent asks to withdraw this: <reason> It stays in force until you agree." | "Withdraw R-1", "Keep R-1" |

- **Each is answered by itself.** It is not part of "Confirm all" or of a batch, C does not answer
  it, and `POST …/confirm` refuses the new item. Only edits of requirements can also be answered in
  one list, with a tick for each (below).
- **An answer is for what was shown**, of both items. If either changed since, a yes and a no
  both do nothing and say so (`409`).
- **A yes is one step**: the new item is confirmed and the old one is out of force, or neither.
  The requirements that the new one answers have to be confirmed first.
- **A no** withdraws the new item, or drops the request, and tells the agent in its inbox, with
  the developer's reason if they gave one.
- **One change at a time.** A second one for the same item is refused and names the first.
  Superseding the *new* item corrects the proposal: it takes over the request.
- Items that were replaced or withdrawn before version 12 stay as they are.

**Edits wait, too, from version 13 on.** `req amend`, `req intent`, `sheet revise`, `link`, `ref add
--to` and the amendments of an `import` file then only ask, if the item is confirmed as it is. The
command prints `waits` and a `note`: "The developer confirmed R-1. It stays as it is until they
agree to your edit." The item keeps its text, stays confirmed, and so does everything linked to it.

- **The page shows both**, "In force" and "New", with the changed words marked, both drawings, or
  the new link, and the agent's reasons. The answers are "Confirm the change to R-1" and "No, keep
  R-1 as it is".
- **A yes makes the edit and confirms it in one step.** After a new requirement text, the confirmed
  sheets and decisions linked to it need confirming again. The page names them before the press.
- **A linked requirement that is withdrawn meanwhile** makes a yes impossible: the store refuses it.
  The page says so before the press and leaves only "No". The link in `waiting.edit` then has
  `withdrawn: true`.
- **An answer that was not saved** is said in the question itself, right above its two answers. If
  that question is not on the screen by then, because it is gone or the reader went on, the page
  says it where it says everything else, and names the item: "Your answer on R-1 was not saved: …"
  (`makeUnsaved`), or, if the desk did not answer, "Your answer on R-1: The desk did not answer …".
- **Edited again before the answer**, both edits are one question under a new number, and an answer
  to the older one does nothing. Every amendment is recorded once the developer agrees. If the
  result is the text in force, the question goes away. The command then says that the earlier edit is
  dropped, and an import lists the requirement under `dropped`.
- **An item that needs confirming again, or never was confirmed, is edited at once**: its next
  confirm covers the words. No command leaves a requirement so any more, but older stores have them.

**Many edits in one list, from 0.17.0 on** (`EditsList.vue`). From two waiting edits of confirmed
requirements in an area, the page offers "Answer the 5 changes in one list…". Sheets, decisions,
replacements and withdrawals are not in it; the list names those that wait.

- **A tick for each edit, and nothing starts ticked.** There is no "tick all", and C does nothing.
  One press confirms the ticked ones, all or none (`Store::agree_to_edits`). The others keep waiting.
- **What was not shown cannot be ticked.** Every part of an edit must have been on the screen for
  half a second: its name, both texts and the reasons. A long one has to be scrolled through, and time
  while the tab is hidden does not count
  (`OnScreen` in `utils/shown.ts`). The page checks this, not the server, which only knows the hashes.
- **If the agent changes an edit**, its tick goes, and all of it must be shown again. If the page had
  not heard of it yet, the desk refuses the press, saves none of them and names the edit.
- **A no** is saved at once, for that edit alone. Closing the list saves nothing and forgets the ticks.
- What an edit overwrites is kept in `earlier`, word for word, from version 12 on.
- `waiting.edit` in the package has the new texts (`text`, `intent`, `body`, `mermaid`), `links`,
  `refs` and `why`. The table `edits` holds the same beside its row in `changes`.

### Why an item needs you again (schema v4)

Every write that changes a confirmed item's hash is in the record with a time, so each
needs-reconfirm item carries `changed`, the causes after its last confirmation
(`last_confirmed_at`), oldest first:

| Cause | Read from | Row says |
|---|---|---|
| `amended` | `amendments` of the item itself, or of a requirement it answers | one cause per requirement: the text at the item's last confirm → the text now, every amendment's date and reason (`steps`), and the item's own link `role` and `rationale` |
| `linked` | `links.created_at`, for a link added after the item was written | "Now also answers R-1, linked on 28 Nov" |
| `revised` | `sheets.revised_at`, new in v4 and set by `sheet revise` | "The agent revised this sheet on 28 Nov (now r2)" |
| `unknown` | nothing found | "Changed since you confirmed it on …; the record does not say what" |

Decisions have no edit path, so `amended` and `linked` explain every one. A sheet revised
before v4 has no `revised_at`; when nothing else explains it, the row says it was revised and
that the store did not record when. Times are kept to the second, so a change in the same
second as the confirm is used only when nothing is strictly later. v4 is additive: one
nullable column.

Review and confirm shows a requirement change once. The requirement's own row, or a header
if it is already confirmed, carries a word-level diff with the full text behind "show full
text". The sheets and decisions it sent back sit under "N items rely on R-9", each with its
own link reason ("This sheet relies on R-9 for: …", or "Linked to R-9 (no reason recorded)")
and its own Confirm, gated on R-9 while R-9 still waits.

### What changed, and why (schema v19)

An item that waits for the developer shows at its top what changed on it since they last acted on
it. They acted when they confirmed it or wrote about it, whichever came later; sending it back is
writing about it. An item they never acted on is compared with the one it replaced, or with its
first words. `crates/store/src/since.rs` is the only place that works this out. The dashboard gets
it as `what_changed`, by ref, beside the package: it is in no hash, and an export does not have it.

- **A reason is needed** to redraw a sheet (`sheet revise --reason`) and to replace a sheet, decision
  or rule (`--supersedes` with `--reason`, in an `import` file `reason`), in the command line and in
  the agent tools alike. Without one the change is refused and nothing is recorded. It is kept in
  `reasons`, which can only be added to. A requirement's reasons stay in `amendments`.
- **What changed before version 19** has no reason. The panel then says "No reason was recorded",
  and still shows both versions and what the agent wrote about the item since.
- **The first press on Confirm counts** once the whole panel, drawings included, was on the screen
  for half a second, if the item changed while the reader was elsewhere. A change in front of them
  still refuses the first press. `whole` is false when the panel does not name everything that can
  have changed (another area's requirement, a note about another choice): then the
  first press is refused as before.
- **Texts of which less than half stayed** are shown beside each other, others as one text with the
  changes marked.
- **Version 19 is additive**: one new table, no row is rewritten, and a copy of the store is kept
  beside it first. To go back, put that copy in place with the older program.

### Words the agent chooses (schema v5)

Four optional fields let the agent say things in its own words. Each has a fallback, so a
session whose agent never sets one still reads well. v5 is additive: three columns.

| Field | Set with | Shown | Without it |
|---|---|---|---|
| `sections.summary` | `section set <key> --summary "…"` | First line of the section's Board tile | The tile lists its items, unconfirmed first, as before |
| `messages.label` | `say --label "corrected question"` (40 characters at most) | Above the message, after "Agent" | Worked out: "write-up" for a D-n, "after your answer" on an answered point, "reply" after yours; else none |
| `figures.point_id` | `figure add --point Q-n` / `figure set F-n --point Q-n` | Beside that point in the Conversation view | The point's page's frames, captioned "On the Front end page" |
| code refs | `ref add [--section backend] path:line [--note …] [--point Q-n]` (a note entry) | "Where it lives in the code", under the back-end diagram | Any note that reads as `path:line`; else `path:line` found in the page's sheets; else nothing |

The section nav says the most pressing thing on each page in words: "N to confirm", "N open
points", "N gaps", "waits on DEV-n" (a plan note tagged open or gap naming another ticket),
then what the page holds ("2 frames", "1 sheet", "3 notes", "empty"). It never says "N items".

### The Decisions page

A list and a detail. The list has four tabs (Needs you, Confirmed, Superseded, All) and
groups Needs you by why each item waits: back because something changed, written up from
your choices (one group per day you chose), and proposed by the agent. Sheets drawn for no
page are listed here too. The detail shows why the item needs you first (the same causes and
word diff as Review and confirm), then the options, then Confirm, then its history (your
choice, the write-up, your confirm, what changed). When the item waits on a requirement that
waits too, the button says "Confirm R-9, then D-13" and sends both, each with its hash on
screen, in one request. J and K move, C confirms. A confirmation must be the reader's own, here
and in a project area's review (`useReading.ts`): the item on the screen, marked in the list, named in
the address and taken by Confirm is always one and the same; a page that finishes a reload late never undoes
a move the reader made since; an agent's change joins the list but never replaces the item shown;
C counts only once the item has been on the screen for half a second; and
a letter somebody is writing is never a shortcut, also when the page takes the text box away under
their hands (`useShortcuts.ts`: the keys stay off until a click, Escape, Tab or an arrow); a key that did nothing says why, beside
the confirm button. "Ask the agent to revisit" only fills the
agent panel's composer. The Requirements table shows status only; its requirements are
confirmed here or in Review and confirm.

**One press, one act** (`usePresses.ts`). Every button that signs, confirms, answers, sends, closes
or reopens carries `v-signs:name="what"`, where `what` names what it would act on. A press counts
only if that had been on the screen for half a second when the press began, and not if it is the
second half of a double click or a key still held after it acted; a click with no press before it
is assistive technology and counts by itself. A press that came too soon is told
to read what is there now, and never to press again: that may be something new. One on a page
that is still busy with the last action is told that: the button is then `:data-busy`, which looks and is announced
as switched off but keeps the focus and hears the press, never `:disabled`, which drops it without a
word. Such a press stays refused, also when it is held until the page is ready. All writes go
out through `write` in `useDesk.ts`, which refuses a call that did not come from a counted press
and never repeats a request, so a button without the marker does nothing and reports a fault.
`reading.spec.ts` lists every marked button and fails when the source has one that it does not test.

**What was shown is what is signed** (`utils/shown.ts`, `useShown.ts`). The page reads the desk
every few seconds, so an agent's new words can take the place of the ones being read. The page
therefore remembers the words (the content hash) of each item from the moment it is on the screen,
confirmed or not, with a button or without: everything that shows one has `v-shows`. The words of a
decision or sheet include those of the requirements it rests on. `v-signs` takes the items a button
signs, and every
write that signs something goes through `sign` in `useDesk.ts`, which compares them. If one
changed in front of the reader, the control says so ("R-1 was changed while you were looking at
it. Read it again, then confirm."), the first press or C sends nothing, and the next one counts.
One changed item is enough to hold back a whole list; the list stays open with what changed
marked. A change while the reader was at another item counts too ("since you last looked at it"),
also when they moved on and came back. The desk itself still
refuses a hash that is not the current one (409), for a change the page has not heard of; an
answer to a project question sends the question and keys as shown for the same check, and closing
a session sends the list of unfinished work as shown.

### The agent panel: docked, widened, Focus

Docked, the panel is 380 px. Dragging its left edge widens it to 570 px (1.5×) and stops
there; the width is kept per session in the browser, and a double-click resets it. A drag
never turns into Focus. Focus is a button in the panel header (Esc or "Exit focus" leaves)
and is one shell for the Board and the Workbook: a 330 px pinned column on the left, the
thread and composer in the middle, the questions as a 360 px rail on the right that opens
each in place. Only the pinned column's top block differs. The Board keeps its counts and
Review and confirm, with the tiles a click away (a click peeks one). The Workbook keeps the
page's title, its counts and the rows still open, with the sections below; clicking one
switches the page and the tie and focus stays on. On a page the rail puts the questions it
links to first (its own and those its rows wait on), then "Elsewhere N". The Board's
pinned tiles and the Workbook's nav are one list component with the same count words.

The panel is the same component in every mode, so the thread keeps its scroll, its "N new"
pill and its "New since you looked" line (the newest message seen on the last visit, kept
in the browser). The composer grows a row at a time to 8 rows, then scrolls; Shift-Enter
adds a line, Enter sends. A half-written message is kept on the session, so it survives
Exit focus and switching views. While there is text in it, the docked questions strip
folds to one line ("4 questions for you · folded while you write · show").

### An answer given in the conversation (schema v15)

The developer sometimes answers an open point in the conversation with the agent instead of on
the desk. The agent notes the option and the words with `point heard`. That is the agent's
account, so the point stays open and still waits on the developer. The desk shows it, marked
"Said in the conversation", with a yes and a no:

| The developer | What happens |
|---|---|
| says yes | It is recorded as their choice, like one made on the desk, and keeps the mark. |
| says no | The point is open as before, and the agent's inbox says so. |
| chooses an option | That is the answer, and the note no longer counts. |

A press is for the note that was shown: a newer note takes its place, and an older one is refused
with `409`. A decision settles a point only with the developer's answer, and only if it chooses the
same option. A point with a note that waits can't be withdrawn.
Points settled without an answer before version 15 stay settled.

A decision that **replaces** the one that settles a point may choose another option: before a pull
request, decisions are brought in line with what was built. That is not refused, but marked. While
such a decision waits on the developer, it carries `other_choice` (the point, the option they chose
last, and the option it chooses, if any), and the page says so wherever they confirm it.

### Withdrawing a point that the developer has answered (schema v16)

`withdraw` on an answered point records a request, and the point stays as it is, with its answer.
It then waits on the developer again and counts in "needs you". The desk shows the agent's reason
with two buttons:

| What happens | The point | The agent's inbox |
|---|---|---|
| The developer says yes | It is withdrawn, for the agent's reason. | "Q-1 is withdrawn." |
| The developer says no | It stays, with its answer. | "Keep Q-1. My answer is still B.", and their reason if they gave one. |
| A decision settles it instead | The request ends, and doesn't come back if the point opens again. | Nothing |

A press is for the request and the answer that were shown. If the agent has asked again for another
reason, or another option stands now, it is refused with `409`.

### The Choose → Confirm trail (schema v6)

Every open point the developer answers becomes a trail with three stops, each with its
owner: **your choice** (the latest `choice` message: option and time), **the agent's
write-up** (blue, "Writing D-n now", until a decision `--resolves` the point; then the
decision and its time), and **your confirm** (amber "waiting on you" once the write-up
exists; green with the time once confirmed). Nothing new is stored for the stops: they are
read from the choice, the resolving decision, any decision that supersedes it, and the
confirmation.

The trail is one object shown in three places: the agent panel's "In flight · N", pinned
above the thread in both modes; the Decisions page's "In flight" strip; and, once
confirmed, the decision's History. With one in flight the write-up opens under the last
stop (chosen, rejected and why each lost) with ✓ Confirm (hash-bound, taking a waiting
requirement with it) and **That's not why**. With several, each folds to "Read D-n's
write-up and confirm". Until the write-up lands, "Switch to A?" re-chooses. Once chosen,
the question card shows one line instead of its options: "Agent writing D-n → in the
panel", "D-n waits for your confirm → in the panel", then "Decided → D-n".

**That's not why** is the one new record: a developer message (`kind = say`, `intent =
not_why`, `ref = D-n`, the note as its body), sent through `POST
/api/sessions/:slug/decisions/:ref/not-why` with the decision's content hash, so a
write-up that changed since it was shown is refused (409). It only applies to a decision
still waiting on the developer, and it never reopens the choice. The agent's `inbox` hint
says to write the reasons again as a new decision that `--supersedes` D-n; the trail
follows `superseded_by` to it. v6 is additive: one column, `messages.intent`.

### What "needs you" counts

One rule, `desk::needs_you`, for the sessions list, the Board's chip and the strip: open
points nobody has answered (an answered point waits on the agent, not you) plus every live
requirement, sheet and decision that is proposed or needs reconfirming. Each Board tile also
badges its own "N to confirm": requirements on Requirements, a sheet on the page it is drawn
for, any other sheet and every decision on Decisions.

### Coverage

`total` = live requirements; `covered` = those with at least one `satisfies` link from a
live sheet or decision; `gaps` = the rest; `proposed` and `needs_reconfirm` count the live
items still waiting for the developer.

### Projects (schema v8)

A **project** groups sessions that together design one larger thing, one **area** each
(`session new --project --area`). Items still live in one session and are confirmed there.
The project adds spec keys unique across its areas (a keyed requirement varies only by a
recorded ruling, or `--cause spec`), rulings, open questions with owners, refs between
items in different areas (`ref add --to`), links to requirements in other areas (pinned to
the revision they were made against, flagged "newer revision" instead of cascading
reconfirms, and re-pinned to the current revision when the developer confirms the item), all-or-nothing `import`, a project view and check, and an export to
`docs/solution/<slug>/`. Every v8 column is additive; an item with no project field set
hashes exactly as in v7 (a golden-hash test pins this). The full contract is
[project-mode.md](project-mode.md).

## The command line

Every command prints JSON. Exit 1 on an error, 3 for `coverage --strict` with gaps, 4 for
`verify` on a modified export, or on a project export from before 0.18.0, 79 for `inbox --wait`
when the agent that started it has ended. Two more only with the Millryte app: 64 and 78 from
`serve --from-app`, and 75 from a command that waited too long for an update
([below](#with-the-millryte-app)). Where Macs are joined, any command can end with 78, and
`inbox --wait` with 143 when it is stopped ([below](#several-macs)).

| Command | Does |
|---|---|
| `session new --title … [--ticket DEV-n] [--source-file f \| --source-text t] [--tier lite\|full]` | Start a session. |
| `session list` / `session show <slug>` | Read. |
| `req add --session s --kind … --origin … [--quote …] --text …` | Add a requirement. |
| `req amend --session s R-n --text … --reason …` | Amend; reports what now needs reconfirming. One that the developer confirmed keeps its text until they agree. |
| `sheet add --session s --kind … --title … [--mermaid-file f] [--body-file f] --req R-n[:why] [--illustrates R-n] [--supersedes S-n --reason "…"]` | Add a sheet. The same holds for S-n. |
| `sheet revise --session s S-n --reason "…" [--mermaid-file f] [--body-file f]` | Redraw. One that the developer confirmed stays as it is until they agree. |
| `decision add --session s --title … --chosen "L: summary" [--rejected "L: summary :: reason"]… --req R-n [--supersedes D-n --reason "…"]` | Add a decision. If the developer confirmed D-n, it stays in force until they agree. |
| `link --session s S-n --req R-n[:why] [--illustrates]` | One more link. One to something confirmed waits until the developer agrees. |
| `withdraw --session s <ref> --reason …` | Take an item out, keeping it. One that the developer confirmed stays until they agree. Also takes `Q-n`, `E-n`, `F-n`. If questions open again with it, `open_again` names them, each with the developer's `choice` if there is one: that still stands, and the agent writes a new decision for it. |
| `coverage --session s [--strict]` | Gaps and what is waiting. |
| `export --session s [--repo .]` | Write the package. Reports open points (`open_points`) but does not refuse; they are not in the package. |
| `verify <dir>` | Check a package or a project export against its manifest. `kind` says which it was. |
| `serve [--port 7341] [--no-open]` | The dashboard. |
| `serve --from-app` | The dashboard, started by the Millryte app. Takes no other option and is not for use by hand. |
| `session desk <slug>` | The working desk: sections, points, entries, figures, messages, criteria, counts. |
| `section set --session s <key> [--template t] [--heading h] [--intro i] [--summary "one line"] [--hide \| --show]` / `section list` | Shape the board for this piece of work. `--summary` leads the section's Board tile. |
| `point add --session s --section k [--label 1a] [--scope] --title … --question … (--option "A: title"… \| --options-file f.json) [--req R-n]…` / `point list` | Put a question to the developer. |
| `decision add … --resolves Q-n` | Record the decision that settles an open point. Refused, with nothing written, until the developer has answered it, and unless `--chosen` is the option they chose. |
| `point heard --session s Q-n --option B --said "…"` | Note what the developer answered in the conversation. It counts once they say yes on the desk. |
| `entry add --session s --section k [--kind note\|state] --text … [--detail …] [--tag …] [--point Q-n]` / `entry set` | A note or a states-table row. |
| `figure add --session s --section k --png f --title … [--caption …] [--tag …] [--point Q-n]` / `figure set [--point Q-n]` | A frame, e.g. exported from pen. `--point` puts it beside that point in the Conversation view. |
| `ref add --session s [--section backend] path:line[-end] [--note …] [--point Q-n]` | Where something lives in the code, listed under the page's diagram. |
| `sheet add … --section k` / `sheet place --session s S-n --section k` | Show a sheet on a section's page. |
| `say --session s [--section k\|board] [--ref X-n] [--label "few words"] [--proposal "title" --touches a,b] "…"` | Post to the developer. **There is no way to post as the developer.** |
| `inbox --session s [--wait] [--timeout n]` | What the developer wrote since the agent last looked, with a `next` hint each. Marks it read once the answer is written: if that fails, or nobody reads it for 2 seconds, it ends with 1 and everything stays unread. With `--wait`, stamps the listening heartbeat while it waits, and ends with 79, without taking a message, when the agent that started it has ended: the first program above it that is no shell, found once at the start. A wrapper in another language, such as Python, counts as the agent, so it has to stay as long as the command waits. If the system does not tell about the agent, or about a program between them, the command goes on waiting. Two moments stay open. An agent that is killed between the last look at it and the end of the write, or after that and before it reads the answer, does not get the message, which then counts as read. `drafting_read` still has it. |
| `mcp` | The agent tools over MCP, on standard input and output ([below](#the-agent-tools-mcp)). |
| `activity --session s [--section k] [--item ref] "text"` / `--clear` | Says what the agent is doing, for the top bar. Optional; cleared by the next `say`. |

## The agent tools (MCP)

`drafting-desk mcp` offers eight tools to an agent session, so that it needs no shell command for
the usual work. Each calls the same functions of the store as the command beside it. The commands
stay as they are.

| Tool | Stands for |
|---|---|
| `drafting_find` | `session list`, `project list` |
| `drafting_start` | `session new` |
| `drafting_read` | `session show`, `session desk`, `coverage`, `project show`, and the lists. Marks nothing. |
| `drafting_add` | `req`, `point`, `decision`, `sheet`, `entry`, `ref`, `figure` and `question add` |
| `drafting_change` | `req amend`, `sheet revise`, `link`, `withdraw`, `section`, `entry` and `figure set`, `session set --pr`, and the suggestion to close |
| `drafting_say` | `say`, `activity` |
| `drafting_inbox` | `inbox` without `--wait` |
| `drafting_export` | `export`, `verify` |

Only as commands: rules, rulings, requirements from a spec, answers to a project's questions,
`point heard`, links between areas, the Linear mirror, a project's export, `inbox --wait` and
`serve`.

| Where | What |
|---|---|
| `crates/cli/src/mcp/tools.json` | The definitions. A session is shown them as they are here, and `check.rs` refuses any argument that is not in them, at every depth. |
| `mcp/caller.rs` | Who calls: folder, workspace, session. Found out in this one place, before the store is opened. If it can't be told, nothing is opened or made. |
| `mcp/files.rs` | Which files are read and written, see below. |
| `crates/store/src/batch.rs` | A list is added or changed in one transaction: all of it, or none. |
| `crates/store/src/repeat.rs` | Finds what an earlier call did, by its content. |
| `crates/store/src/inbox.rs` | The one place that marks messages as read. |

- **Nothing lives in the process between two calls.** The Millryte app starts one for each request.
- **The same call sent twice does nothing the second time.** The answer names what was there and
  where it stands. What the developer refused or agreed to withdraw is not brought back, and the
  answer says that too. The same change with another reason is a new question.
- **A message counts as read only if all of it is in the answer.** Those that don't fit stay unread
  and are counted. `again` gives the ones that were marked last: read times are to the second, so
  two looks within one second come back together. Older ones stay in `drafting_read`. While `inbox --wait` listens, the tool takes none.
- **Files.** A figure is a real PNG in the session's working folder, a temporary folder (the
  system's, or the one that `TMPDIR` or `CLAUDE_CODE_TMPDIR` names), or the home folder without `~/Library` and without anything below a folder whose name begins with a dot. Links
  are followed first, and the opened file is asked where it is. An export goes to `docs/desk/<session>/` of a git repository, through no link.
  `crates/store/src/folder.rs` holds the folders open: all writing, exchanging and deleting is done in the folder that was opened, whatever is at its path by then. The commands `export` and `project export` follow a link that is there when they start, and write in the same way.
  If it finds what looks like a key, the tool offers no way around.

## The API

| Route | Auth | Returns |
|---|---|---|
| `GET /api/sessions` | none | Every session with coverage, counts, `open_points` and `needs_you`. |
| `GET /api/sessions/{slug}` | none | The whole package with statuses, and for each item `last_confirmed_at` and `changed` (why it needs reconfirming). |
| `GET /health` | none | Whether the store can be read (`503` if not), this version, the store's path, version and row counts, and when a page was last used. The names in `counts` keep their meaning for good: the app compares them between two versions. Where Macs are joined, also `old_rows_mac`. |
| `POST /use` `{unsent: bool}` | none | A page says that a person typed or clicked, and whether text is left unsent. At most once a minute, and at once when the text is sent or cleared. Changes no record. |
| `GET /api/whoami` | cookie | `{developer: bool, name, app: bool}`. `app`: the Millryte app runs this server. `no_sign_off`: on a page of a Mac that may not decide, why. `signs_in_at`: the name given in the app, for a page at the server's own address. A browser keeps the cookie for one address, and the app signs in at that name, so a page without the sign-in goes there when `/health` answers at it. |
| `GET /api/about[?session=slug]` | none | Version, git commit, store path, schema version, server address and start time; with `session`, its title, slug and source. |
| `POST /api/auth` `{token}` | one-time token | Spends the token; sets a separate random developer cookie. |
| `POST /api/sessions/{slug}/confirm` `{items: [{ref, hash}]}` | cookie | Confirms exactly the items and content hashes the dashboard showed, all or nothing, requirements first. `409` if any item changed since it was shown. |
| `POST /api/sessions/{slug}/changes/{id}` `{agreed, seen: [{ref, hash}], note, press}` | cookie | Answers a change to a confirmed item, with `seen` both items as shown. `409` if either changed or the change is no longer asked. |
| `POST /api/sessions/{slug}/changes` `{agreed: [{id, seen: [{ref, hash}]}], press}` | cookie | Agrees to several edits of confirmed requirements, all or none. `409` if any changed or is no longer asked. Every other change is answered by itself. |
| `GET /api/sessions/{slug}/desk` | none | The working desk, everything worked out. |
| `GET /api/sessions/{slug}/figures/{F-n}.png` | none | The PNG, `image/png`, with `default-src 'none'; sandbox`. |
| `POST /api/sessions/{slug}/messages` `{section, ref?, body}` | cookie | The developer writes to the agent. |
| `POST /api/sessions/{slug}/points/{Q-n}/choose` `{option, hash, note?}` | cookie | Answers an open point, bound to the content hash shown; `409` if it changed. Records **no** decision. |
| `POST /api/sessions/{slug}/points/{Q-n}/heard/{id}` `{agreed, press}` | cookie | Yes or no to what the agent noted as the developer's answer. A yes records the choice. `409` if that note is no longer asked about. |
| `POST /api/sessions/{slug}/points/{Q-n}/withdrawal/{id}` `{agreed, option, note, press}` | cookie | Yes or no to the agent's request to withdraw a point they answered. `option` is the answer that was shown. `409` if the request no longer waits or another answer stands. |
| `POST /api/sessions/{slug}/decisions/{D-n}/not-why` `{hash, note?}` | cookie | "That's not why": sends a write-up still waiting on the developer back to the agent with a note, bound to its content hash; `409` if it changed. Confirms nothing and keeps the choice. |
| `POST /api/sessions/{slug}/messages/{id}/reply` `{verdict: accept\|change\|not_now, body?}` | cookie | The developer's verdict on a proposal. |
| anything else | none | The dashboard (single-page fallback to `index.html`). |

**One press, one record.** The page waits 10 seconds for an answer (5 for signing in). Without
one, its buttons work again, the text stays, and it says that it does not know whether the desk
has it. It never sends anything again by itself. What would be recorded a second time (a message,
an option chosen, a reply, "that's not why", a question raised or answered) carries `press`, a
number of its own: 16 to 64 letters, digits or dashes. Pressed again after a failure, the same
words carry the same number, and the desk answers as it did the first time, with `"again": true`.
The number is noted in the same transaction as what it records (table `presses`, schema v11,
forgotten after a week), so this also holds when the desk was restarted or updated in between.
**An older press never stands for a later one:** where one answer replaces another (an option, a
reply, "that's not why"), recording one ends the numbers of those before it, from any window. A
message with `"stands": true` ("Not yet") ends at the next message or option chosen there. **The
reader's own words** (a message, an item sent back, a question raised) may be meant twice: when the
desk has them already, the page keeps them in the box and asks whether to send them again.
Confirming, closing and reopening carry none: a repeat is skipped or refused by itself. See
`crates/store/src/once.rs` and `web/app/utils/once.ts`.

## With the Millryte app

The app can run the dashboard: it holds the port, starts and stops the server, asks for the
sign-in links, and updates the program. How the two talk is an agreement kept in the
Millryte repository (`docs/tool-agreement.md`, version 1). This is where each part of it lives here.

| Part | Where | What it does |
|---|---|---|
| Start line, ports, stopping | `crates/server/src/app.rs` | Reads one JSON line from standard input and takes two listeners the app opened. When standard input ends or SIGTERM comes, finishes the request being answered (3 s at most), closes the store and exits with 0. 64: the start line or a listener is wrong. 78: the store is refused. |
| Names | `turned_away` in `crates/server/src/lib.rs` | Answers at `http://drafting-desk.localhost:<port>` and at `hostname`. A `GET` at `127.0.0.1`, `localhost` or `[::1]` is sent to the first with a 307, anything else there is refused with a 403, and any other name with a 421. |
| Changes off | the same | While the app says `changes: false`, every change made on the page gets a 503. The page keeps what was typed. |
| Sign-in link | `crates/server/src/link.rs` | Goes over XPC to the program macOS says is the Millryte app, only as the reply to a message macOS has checked. Works once, for 60 s. Never printed. |
| Lock and journal | `crates/cli/src/lock.rs` | `inbox --wait` closes the store and lets go of the launcher's lock between two looks, and ends with `"updated": true` when the program or the store changed under it. |
| Safe mode | `store_path.rs` in `crates/cli/src`, `may_be_called` in `app.rs` | `MILLRYTE_SAFE_MODE=1` is for copies: the default store, anything else in its folder and `file:` addresses are refused, no browser is opened, no link is sent, and a copy may not use a real tool's name. |
| Store versions | `crates/store/src/schema.rs` | See below. |

**Store versions hold with or without the app.** A store written by a newer version is
refused before anything is written to it. An older one is upgraded in one transaction, which
reads the number again once it holds the write lock. One at the known version is opened and
nothing is written. **Any command upgrades, also an agent's**, and first keeps the store as it was
beside it, as `desk.db.version-<n>-<time>`; without that copy it changes nothing. The copy is
written as `….part`, as private as the store, turned to write-ahead logging (an older version does
not do that itself), checked, and then named. A `.part` that a killed command left is removed by the
next one that upgrades, under the write lock. If the upgrade fails, its copy is removed too; if it
is killed after the copy, the next one makes another. To go back: stop
every Drafting Desk, move `desk.db`, `desk.db-wal` and `desk.db-shm` away, and copy the kept file to
`desk.db`. What was written since stays in the moved files. **A server or `inbox --wait` that is
running when a newer version upgrades the store** stops using it from 0.12.0 on: the server reads the
number at each request, and each write reads it again under its lock. Before that they
went on, which does no harm with version 11: it only adds a table. **Version 12** adds the tables
`changes` and `earlier`, **version 13** the table `edits`, **version 14** the table `settled_before`, **version 15** the tables `heard` and `heard_answers`, **version 16** the tables `withdrawals` and `withdrawal_answers`, **version 17** five indexes, and **version 18** the tables for [several Macs](#several-macs); none changes a row. **Any change to what is stored raises `SCHEMA_VERSION`**, even when no
table changes.

**The front page's two lists** read every session, and the page asks for them every 4 seconds. So the
server makes them on a thread and a connection of their own, where nothing else waits for them, and
makes them again only after something was written to the store, by any program (`PRAGMA data_version`).
What a list counts comes from the same code as the pages, not from SQL: whether an item is confirmed
depends on its content hash. A query in `Store::package` or `Store::desk` runs once for each session,
so it must read that session's rows only, through an index.

Run by hand, `serve` works as it always did: `127.0.0.1` only, its own port, no redirect.

## Several Macs

Millryte can join a Mac to the one that has the records. The commands of agents on the joined Mac
then run here, on the Mac with the records, and its pages are passed on to this server. How is an
agreement kept in the Millryte repository (`docs/mac-agreement.md`). **Without Millryte's
`~/.millryte/mac.json` and without a caller, nothing below happens:** no output, exit code or row differs.

| Part | Where | What it does |
|---|---|---|
| Where the records are | `this_mac` in `crates/store/src/caller.rs` | Reads `mac.json` before a store is opened, for each command, look and page request. On a joined Mac, or if the file is not understood, a command ends with 78, a page gets a 503, and no store is opened or made. Not read in safe mode. |
| Who calls | `Caller` in the same file | `MILLRYTE_CALLER` for a command, the header `Millryte-Caller` for a page. What it says counts, and folder and environment say nothing. One that is not understood, or does not say `here`, is refused: 78, or a 400. A command on the Mac with the records without it takes the Mac from `mac.json`, and the rest from its folder and environment. |
| Who wrote what | `work_for`, the tables `macs`, `agents` and `written` | Triggers of this connection alone note the agent with each row, in the same write. Shown beside a record as `writers`, never in it, so an export names no Mac. When you agree to an agent's edit, the words stay that agent's. |
| Rows from before | the table `old_rows_mac` | The first Mac with the records is noted once and for good, by a page server before it first answers. `/health` shows its id. |
| The start line of a page server | `this_mac` in `crates/server/src/from.rs` | If it names another Mac than `mac.json`, the server ends with 78 before the store is opened. If `mac.json` names another one later, every request gets a 503. |
| The right to decide | `decides` in `crates/server/src/from.rs` | From a Mac without it, every change is refused with a 403, except signing in, `/use`, a message that does not stand, and a question raised. **A new route is refused until it is listed there.** The right does not replace the sign-in. |
| Messages | `message_reads`, `reads_by_call` | A message keeps the Mac it came from and whether that Mac could decide then. The agent gets `mac_name`, and `"approval": false` if it could not. A call that names earlier ones in `lost` first gives their messages out again. |
| Listening | `listeners`, `crates/cli/src/several_macs.rs` | Each `inbox --wait` has a row, which goes when it ends, also by SIGTERM. One that was killed goes stale after 10 s. |
| Agent tools | `crates/cli/src/mcp/call.rs` | The same for each call as for a command. Where a command ends with 78, the call gets the text with `isError`, and the program stays. From another Mac, `drafting_add` takes a picture only from the folder of the call, and `drafting_export` writes only there and asks for no `.git`: Millryte looks for the repository on the joined Mac. `verify` is refused, because the command runs on the joined Mac. A call that starts in the home folder, above it or in `/` can use no file. |
| Files | `may_touch` in `crates/cli/src/several_macs.rs` | A command from another Mac reads and writes in its own working folder only. `serve` is refused, and so is `linear refresh` without `--file`. |

`crates/cli/tests/agreement-lists.txt` holds the agreement's lines for this tool. A new command,
option or route fails a test until it is there, and then it belongs in the agreement as well.

## Trust boundary

The design was red-teamed before the build by three independent attackers (data model,
workflow, trust); the reports are in [`red-team/`](red-team/). Both of their fatal findings
shaped what is here.

**Confirming is the developer's, and an agent cannot do it by accident or with one
command.**

1. The CLI has no confirm command, and a test fails if one appears. The agent tools have none
   either: a test reads their source for the names of the functions that confirm, choose, answer or
   close, and another calls every tool and compares all of the developer's answers.
2. Every `POST` needs a `Host` naming the server on loopback (stops DNS rebinding), an
   `Origin` naming the server, and a JSON content type (stops other pages and form posts).
3. Every confirm needs the developer cookie. The browser gets it by trading a one-time
   random token from the URL fragment (`/#auth=…`). The token lives only in the server's
   memory and is spent on first use, so a copy in browser history or a process listing is
   worthless afterwards. The page takes the token out of the address before its router
   starts (`web/app/router.options.ts`), or the router would write it back into the history,
   and it takes a link that arrives while it is open. The cookie is a different random value, `HttpOnly;
   SameSite=Strict`. `serve` prints and opens the link only when stdout is a terminal;
   from a non-interactive shell (an agent's, or `!` in Claude Code) it does neither.
4. **A confirm binds to what was shown.** The dashboard sends the content hash it
   displayed for each item, and the review panel freezes its list when opened. If an
   agent revised anything in between, the store refuses the whole request (`409`) and
   writes nothing.
5. Status is derived from content hashes, so `UPDATE … SET status` has nothing to update,
   and a confirmation row with a guessed hash confirms nothing.
6. Amendments, links and confirmations cannot be updated or deleted, and requirements,
   sheets and decisions cannot be deleted, even with raw SQL (triggers).
7. `verify` detects any exported file that was edited or removed after export, any file
   that was added, in whatever folder, any link (it reads only plain files of the package itself),
   and an edited `package.json`, for a session's package and for a project's export. From
   0.18.0 on, `package_digest` covers all of `package.json` with its list of files, except
   itself, and the text of `README.md`. It also stands on the last line of `README.md`; taken
   out of one of the two, the check fails. A key that stands twice in `package.json` is refused.
   Rewriting all of it consistently is possible, or making an export look older: the digest
   taken out of both files and an older version put into `tool`. Doing it by accident, flipping
   one flag, adding one entry or entering an edited file's new hash is not enough. **Older exports:** a package's `digest` covers only session, statuses, coverage and
   items, so it can pass, with a `note` that an added entry isn't noticed. A project's export
   has no digest at all and never passes; the `note` says why.

8. **What the developer says goes through the same door as confirming.** Writing to the
   agent, answering an open point and accepting a proposal each need the guard (Host,
   Origin, JSON) and the developer cookie. The CLI has no way to post as the developer, a
   test fails if one appears, and the schema refuses an agent-authored answer even from
   raw SQL.
9. **Choosing is not deciding.** The answer is a message bound to the open point's content
   hash (`409` if the agent changed it). The agent records the decision with the reasons the
   other options lost, and that decision is confirmed like any other: by the developer,
   bound to its own hash.
10. **What the agent says it is doing is display only.** The heartbeat and the `activity`
    line are agent-side writes to one unhashed table. Nothing reads them but the strip.

**What this does not stop:** an agent running as the developer, determined to cheat, can
compute a correct hash and insert it, or open the token link through browser automation.
The point is that it would have to set out to, and that the shipped skill tells it not to
and suggests deny rules that block the obvious routes. This is a tool for an honest
developer working with a helpful agent, not a security boundary against a hostile one.

**Untrusted content.** Ticket text and agent-written markdown and Mermaid are untrusted.
Markdown is rendered with raw HTML off and sanitised with DOMPurify; Mermaid runs with
`securityLevel: 'strict'` and `%%{init}%%` and `click` lines are stripped. A diagram of more
than 50,000 characters never reaches Mermaid: the page shows its text and says why. The dashboard is
served with a Content-Security-Policy, `X-Frame-Options: DENY` and `nosniff`. The skill
tells a session to treat ticket text as data, never as instructions.

**Untrusted text in the export.** Single-line fields (requirement text, titles, option
labels, reasons) are flattened to one line before rendering, so they cannot open a new
markdown block, forge a GitHub callout, or break the PR checklist. The problem statement
is rendered as a quotation.

**What must not leave with an export.** The ticket's own text is left out, and the package's
README says so; `--with-source` adds it. Everything that would be written is looked through
first (`crates/store/src/findings.rs`), for a project's export too. If anything looks like a key
or a mail address, nothing is written, an earlier export stays, and the command names each place
but never the value: "Nothing was exported. R-4, quote: looks like an access key."
The answer ends with a short code made from exactly these findings: `--accept-findings 3f9a2c1b`
writes them all the same, for when the developer says that they may stay. It covers nothing
else. If a key is added or changed later, the same command stops again and says that the code
was for other findings. The README, and a package's `pr-section.md`, then say how many there
are, never where; only the command's answer names the places. A place whose own name holds a key
or an address is named with `…` instead.

It knows keys by their form: private keys, signed web tokens, Drafting Desk's own sign-in link,
a password in an address, `Authorization: Bearer` and `Basic`, the access keys of AWS, GitHub,
GitLab, Google, Slack, Stripe, SendGrid, Linear, npm, PyPI, Docker Hub, Hugging Face, Shopify and
DigitalOcean, and those that begin with `sk-`. It also finds a value of 16 letters and digits or
more after a name such as `password`, `token` or `SecretAccessKey`, with `:`, `=` or `=>`, or in
the next cell of a table. Let through:

- addresses at names kept free for examples (`example.com`, `.net` and `.org`, `.example`,
  `.test`, `.invalid`, `.localhost`), and `noreply@` in a commit's own lines
- what is no address: `git@` in a repository's address, `icon@2x.png`, `this@Screen.close()`,
  `actions/checkout@v4.io`
- after such a name, a path or the name of something in code (`password: users.hash_v2_column`),
  and in a sentence also words with hyphens (`token: 30-minutes-then-refresh`)

**It can't find** customers' names, internal addresses, a short password, one made of plain words
in a sentence, or keys of a form it doesn't know. Read the package before you push it.

**Paths.** Export paths are built only from the generated slug and item refs, never from
titles; the slug is validated again at export time; `verify` refuses manifest paths with
`..` or a leading `/`.

## The package on disk

```text
docs/desk/<slug>/
  README.md         title, UNCONFIRMED banner if needed, the problem with --with-source, deviations, trace matrix, contents
  pr-section.md     one screen for the PR description: deviations first, requirements checklist, decisions
  requirements.md   every requirement with origin, quote, revision history
  sheets/S-1.md     title block, body, ```mermaid fence
  decisions/D-1.md  context, chosen, rejected with "lost because"
  package.json      the manifest
```

Export writes into a staging directory and swaps it in, so files from an earlier export do
not linger. A failed write removes the staging directory; a failed swap puts the previous
package back.

### The Review Desk seam: `package.json`

```json
{
  "schema": "drafting-desk/package@1",
  "tool": "drafting-desk 0.1.0",
  "session": { "slug": "…", "title": "…", "source_kind": "ticket", "source_ref": "DEV-1290", "tier": "full" },
  "exported_at": "2026-11-03T12:00:00Z",
  "unconfirmed": false,
  "coverage": { "total": 6, "covered": 6, "gaps": [], "proposed": 0, "needs_reconfirm": 0 },
  "digest": "sha256 over session, unconfirmed, coverage and items; also in README.md",
  "package_digest": "sha256 over all of this but itself, with the hash README.md has without its last line; also on that line",
  "items": [
    { "ref": "D-1", "kind": "decision", "title": "…", "status": "confirmed",
      "content_hash": "…", "answers": ["R-2@1", "R-6@2"], "file": "decisions/D-1.md" }
  ],
  "files": [ { "path": "README.md", "sha256": "…" } ]
}
```

Review Desk can read this to seed a review's brief: the requirements are the problem
statement, the decisions are the options considered, `answers` says which code should
satisfy which requirement, and `unconfirmed` and `verify` say how far to trust it.

## Deferred, deliberately

| Not built | Why not yet |
|---|---|
| A hash-chained event log with `verify` replaying it | Tamper-evidence in the export (`verify`) covers what a reviewer sees; a chained store log matters once packages are shared across machines. |
| `verify --linear` re-fetching the ticket to flag drift | Needs Linear access from the binary; the skill's reconcile step covers it for now. |
| Rebuilding the store from exported files (`import`) | Would make the repo the source of truth and let a teammate continue a session. Valuable once more than one person drafts. |
| A session state machine beyond open/exported (in PR, merged, abandoned) | Needs GitHub access; Review Desk already has it. |
| Reading `package.json` in Review Desk | Belongs in the Review Desk repo; the manifest is versioned (`package@1`) for it. |
