# Drafting Desk

**Draft the design before the code.** Drafting Desk is where a developer and Claude turn a
Linear ticket or a bare idea into a design package before anything is implemented:
requirements, diagrams, the options considered, and the decisions taken, every one of them
traced to a requirement. The package lands in the repository as plain files, so the PR
points at the reasoning instead of the reviewer reconstructing it.

It is the front-end sibling of [Review Desk](https://github.com/devergehq/review-desk).
Review Desk keeps the record of a review; Drafting Desk keeps the record of the design the
review is about.

- [The concept](docs/concept.md): the problem, the drafting-table picture, a session step by step.
- [The architecture](docs/architecture.md): crates, data model, status derivation, trust boundary, package format, the Review Desk seam.
- [The skill](https://github.com/devergehq/locus/blob/master/skills/drafting-desk/SKILL.md): how a Claude Code session runs a drafting session. It ships with the Locus plugin.
- [Red team](docs/red-team/): the three attacks the design was put through before the build.
- [A real package](docs/desk/drafting-desk/README.md): Drafting Desk's own design, drafted with Drafting Desk.

## How a session goes

1. In Claude Code: *"Let's draft DEV-1290"*. The skill fetches the ticket, proposes a tier
   (skip / lite / full), and records each story, acceptance criterion and functional
   requirement, marking what it quoted and what it inferred.
2. You talk it through. Settled points become decisions (chosen option, rejected options,
   why each lost). When the ticket turns out wrong, the requirement is **amended**, and the
   original stays visible. If you had confirmed it, your text stays in force until you agree.
3. When a diagram would answer a real question, Claude dispatches an agent to draw that
   **sheet** (Mermaid + a short write-up) while you keep talking.
4. `drafting-desk serve`. You read the package with every diagram drawn, the trace matrix,
   and **confirm**. Only you can; agents only propose.
5. `drafting-desk export`. The package is written to `docs/desk/<slug>/`, and
   `pr-section.md` goes at the top of the PR description. The ticket's own text stays out
   unless you add `--with-source`, and anything that looks like a key or a mail address
   stops the export.
6. Before the PR: reconcile. Each decision is marked as planned, changed or dropped, so the
   package describes what was built, and the PR opens with where it deviates from the plan.

## Two rules

- **Nothing goes on the desk unless it answers a requirement.** The store refuses a sheet
  or decision with no requirement link.
- **Agents propose, only the developer confirms.** Confirmed is worked out from a hash of
  the exact content agreed to. Change the item, or a requirement it answers, and it needs
  confirming again.

## Build and test

```sh
cargo build                                   # the binary, without the dashboard
cargo test                                    # store, CLI and server tests
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings

cd web
pnpm install
pnpm run typecheck                            # types, in the dashboard and its tests
pnpm test                                     # dashboard unit tests
pnpm run generate && cargo build              # embed the dashboard in the binary
pnpm run e2e                                  # real browser, real binary, CLI-seeded store
pnpm run e2e:side -g "send-back"              # some of them, after `pnpm run e2e:build`
```

The browser tests run side by side. Each worker serves its own copy of the seeded store on a
port of its own (`web/e2e/desk.ts`), so a test sees only what its own file changed. A test that
has to be quick measures itself by the page's clock and tries again when the machine was slow. One
that no retry can save carries the tag `@alone` and runs after the others: one at a time on a
small machine, two on one with 20 cores or more.

`cargo build` without `web/.output/public` still works; the binary then says at `/` that
the dashboard was not built.

## Set up on a new machine

`scripts/install.sh` installs Drafting Desk, or updates it. It checks the prerequisites first
and prints the command for anything missing, says what is installed and what it would install,
backs up the store before replacing the binary, and builds in a temporary worktree so your own
branch is never touched. `--check` only reports.

On a Mac that doesn't have it yet:

```sh
gh repo clone devergehq/drafting-desk ~/.drafting-desk/src && ~/.drafting-desk/src/scripts/install.sh
```

To update (from anywhere, or run it from any checkout):

```sh
~/.drafting-desk/src/scripts/install.sh            # add --check to only look, --ref <branch|tag> for another build
```

It needs Rust (stable), Node 24+ (with nvm it uses 24 for the run without changing your
default) and pnpm 10 (corepack is enough), plus the Locus plugin at 0.5.22 or later for the
session skill (`/plugin update locus`). If `drafting-desk serve` is running, restart it after an
update. Backups go to `~/.drafting-desk/backup-pre-<version>-<time>/`.

**Copies of the store.** When a new version has to upgrade the store, the first command that opens
it keeps the store as it was beside it: `desk.db.version-<n>-<time>`. If that command is stopped
before it is done, the next one keeps another copy. You need the copy only to go
back to the version before. Once the new version has worked for you for a week or so, you can delete
it. Drafting Desk never deletes it, and never reads it. To go back, stop every Drafting Desk
(`serve`, and agents that wait with `inbox --wait`), move `desk.db`, `desk.db-wal` and `desk.db-shm`
to another folder, copy the kept file to `desk.db`, and install the version before
(`install.sh --ref <tag or commit>`). What was written since the upgrade is only in the files you
moved.

By hand, the script does this:

```sh
(cd web && pnpm install --frozen-lockfile && pnpm run generate)   # build the dashboard first
cargo install --path crates/cli --locked                          # embeds it; puts `drafting-desk` on PATH
drafting-desk session list                                        # creates or migrates the store
```

Then, in Claude Code in any repo: *"draft DEV-123"* or *"desk this idea: …"*.

- The skill comes from Locus, not this repo ([DEV-1204](https://linear.app/deverge/issue/DEV-1204)).
  If you copied it into `~/.claude/skills/drafting-desk/` before, delete that copy so the two
  don't drift.
- The store lives at `~/.drafting-desk/desk.db` (override with `--db` or `DRAFTING_DESK_DB`).
  It is one per machine, not per repo, so every Allele workspace sees the same sessions.
- The dashboard runs on `http://127.0.0.1:7341`. Run `drafting-desk serve` in your own
  terminal; it prints a one-time sign-in link. Without that link the dashboard is read-only.
  A new link also works in a tab that already shows the dashboard, and what you typed stays.
  To reach it at a name through a local https proxy, add `--hostname app.drafting-desk.local`.
  It still listens on 127.0.0.1 only, and answers to that one exact name. Reading needs no
  sign-in, so **anyone who can reach the proxy can read every session**: have the proxy listen
  on 127.0.0.1 only. Confirming still needs your sign-in.
- Words you typed and did not send are kept in your browser, for up to 90 days: over a reload, a
  restart and an update. A browser keeps them apart for each address. What you typed at
  `http://127.0.0.1:7341` does not show at `app.drafting-desk.local`, and the other way round.
  They are not lost: open the address you typed them at.
- With the Millryte app, the app starts the dashboard and signs you in: click
  Drafting Desk in its menu. Nothing else here changes, and everything works without it.
  A browser keeps the sign-in for one address. So if you gave the desk a name in the app, a page
  opened at `drafting-desk.localhost:<port>` goes to the same page at that name, where you are signed
  in. If the name doesn't answer, it stays where it is, read-only.
- When Millryte joins several Macs, agents on each of them work on the same sessions. The page shows
  which agent on which Mac wrote what. You confirm on the Mac with the records, and on another one
  only if you switched that on in Millryte.
- A store written by a newer version is refused, and nothing in it is changed. Update
  Drafting Desk to open it.
- To try something on a copy of the store, set `MILLRYTE_SAFE_MODE=1` and name the copy with
  `--db`. The real store is then refused, and no browser is opened.
- Linear seeding uses the Linear MCP in Claude Code. Without it, start from an idea.

## With Allele

Drafting Desk does not start agents itself. The Claude Code session you are talking to does,
following the skill:

```text
you ⇄ Claude Code session (the agent)             ── drafting-desk CLI ──▶  ~/.drafting-desk/desk.db
          │ allele_sessions_create (one per sheet)                                  ▲     │
          ▼                                                                         │     │ inbox --wait
     sheet agent (own Allele session) ── drafting-desk sheet add ───────────────────┘     ▼
                                                                                    the agent wakes
you ── drafting-desk serve ── dashboard: Board, Conversation, Workbook ──────────────▶ (composer, Choose,
                                                                                      Accept, Confirm)
```

- **The agent makes every change; the dashboard displays and lets you decide.** You can
  write to the agent from the composer on any page, answer an open point with Choose, or
  accept a proposed change. Each of those is a message the agent reads with
  `drafting-desk inbox`. It then changes the desk through the CLI and answers with
  `drafting-desk say`.
- **Keep `drafting-desk inbox --session <slug> --wait` running in the background** (Claude
  Code's `run_in_background`). It exits when you write something, which wakes the agent. It
  also exits, and leaves your messages unread, when the agent that started it has ended.
  While it waits, the top bar shows the agent as listening; without it, the strip says
  **Not listening** and what you send waits in its queue.
- **Optionally, use your own words** (all have fallbacks): `section set <key> --summary "…"`
  for a Board tile's first line, `say --label "corrected question"` for why a message is
  there, `figure add --point Q-3` to put a frame beside its point, and `ref add
  src/main.rs:466-496 --note "…"` for the code refs under the back-end diagram.
- **Or use the agent tools.** `drafting-desk mcp` offers the usual work as eight MCP tools
  (`drafting_find` to `drafting_export`), with lists instead of one command for each item. None of
  them confirms, chooses or answers. See
  [the agent tools](docs/architecture.md#the-agent-tools-mcp).
- **Optionally say what you are doing:** `drafting-desk activity --session <slug>
  --section backend --item Q-3 "Writing up D-6 for Q-3"`. The strip shows it until your
  next `say`. The **About** button in the top bar shows the version, store and session.
- **Choose does not decide.** It sends your answer, bound to the open point as you saw it. The
  agent records the decision with the reasons the other options lost
  (`decision add --resolves Q-n`), and you confirm that decision. Only you can confirm.
- **An answer you give in the conversation** is noted by the agent (`point heard`) and shown on
  the open point. It counts once you say yes to it there.
- **A question you have answered stays** until you agree to withdraw it. The agent can ask, with a
  reason, and you say yes or no on the open point.
- **"Need you" counts everything waiting on you:** open points to answer plus every item to
  confirm, the same number on the sessions list, the Board and the strip. **Review and
  confirm** lists each item with its page, why it came back if you confirmed it before (which
  requirement was amended, what was linked, when a sheet was redrawn), a Confirm per row and
  Confirm all. Click a diagram to open it full screen; drag to move, wheel or pinch to zoom.
- A sheet agent reports through the store: its sheet appears on the desk when it is done.
  Its Allele session can be discarded once the sheet is in.
- Agents need `drafting-desk` on PATH. `cargo install` covers that for every workspace.
- Without Allele the skill falls back to the `Agent` tool; nothing else changes.

## Layout

```text
crates/store    schema, rules, status derivation, export, verify
crates/cli      the `drafting-desk` command (no confirm command, on purpose)
crates/server   JSON API + embedded dashboard; the only place the developer confirms, answers or accepts
web/            Nuxt 4 dashboard: sessions; Board, Conversation and Workbook per session
docs/           concept, architecture, red team, and Drafting Desk's own package
```
