# Red-team: workflow and adoption attack on "software desk"

Lens: a busy senior dev on a small team who has watched ADR folders, RFC templates and "design doc required" policies die. Scope is workflow/UX only, not storage or architecture correctness.

**Why it dies in week two:** the package is written before coding and nothing pulls it forward once coding starts. By the first PR it describes a plan that changed on day two. A reviewer catches one wrong diagram, stops trusting the package, and stops reading it. After that the developer has no reason to write the next one. Every other finding below either feeds that loop or makes it happen sooner.

---

## FATAL

### F1. The package goes stale the moment coding starts, and stale is worse than missing
- **Attack:** `export` is a one-shot snapshot taken before implementation. Real work changes the plan: an option turns out not to work, a table gets split, an acceptance criterion gets dropped. The proposal has Amendment and `supersedes`, but nothing triggers them during implementation. Nobody goes back to a localhost dashboard mid-debug to record "we changed our minds on the queue". The PR then links to a confident, traced, confirmed package that is wrong. That is worse than no package: it misleads the reviewer, and the first time it happens the whole artifact loses trust.
- **Fix (keeps the core idea):** add a **reconcile step at PR time**, owned by the session skill. Before the PR opens, the skill reads the diff against the confirmed decisions and sheets. For each one it asks the developer "as planned / changed / dropped". "Changed" writes an Amendment or a superseding Decision through the CLI. `pr-section.md` is generated at that point, not at the first export, and gets a short **"Deviations from plan"** block at the top. Add a cheap CI check: the manifest records the store revision it was exported from, and the PR fails if decisions were edited after the last export. Drift becomes a 3-minute ritual at the one moment the developer is already writing a PR description, not a discipline they have to remember.

### F2. A one-line bug fix costs a full session, so the tool becomes optional, and optional means dead
- **Attack:** the store rejects any sheet or decision with zero requirements, confirm only happens in a browser, and the flow assumes Linear → conversation → agents per sheet → export. For a null-check fix that is 10–20 minutes of ceremony for 30 seconds of code. Developers will skip it for small changes (correctly). Once skipping is normal, the line between small and big blurs, and within a sprint nobody runs it for medium work either. A process with no cheap path gets routed around entirely.
- **Fix:** define **three tiers with explicit entry rules**, and make the cheap ones first-class rather than escape hatches:
  - **Skip:** PR carries `desk: skip — <reason>`. Review Desk shows it. No session.
  - **Lite (target ≤ 2 min, terminal only):** one requirement (usually the ticket title plus one acceptance criterion), one decision, no sheets, no dashboard, no agent dispatch. It produces only `pr-section.md`. The zero-requirement rule still holds, so the core guarantee survives.
  - **Full:** the proposal as written. Triggered by ticket labels/estimate, new tables or APIs, or an explicit developer choice.

  The skill proposes a tier from the ticket in its first message, and the developer accepts it with one word.

---

## SERIOUS

### S1. Sessions never finish: there is no "done", and confirming is a pile of clicks in a second app
- **Attack:** status exists per item (draft|confirmed) but there is no session lifecycle. Confirm is per item and only in the dashboard. Picture a session with 6 requirements, 4 sheets and 5 decisions: 15 clicks in a browser tab the developer isn't looking at. The predictable outcomes: (a) sessions sit in draft forever because the dev went straight to coding once they had the idea, or (b) someone mass-clicks confirm without reading, so "confirmed" means nothing. The session list fills with half-open sessions, and the dashboard soon looks like an abandoned backlog.
- **Fix:** give the session itself a state machine driven by real events: `open → ready → exported → in-PR → merged/abandoned`. "Ready" is **one** human action that confirms everything still in draft after showing a one-screen summary (requirements + chosen options), not N buttons. Linking the PR moves it to in-PR, and the merge webhook (or the next `desk` run seeing the PR merged) closes it. Sessions with no activity for 7 days auto-mark `abandoned` and drop out of the default list view. Exporting while items are still draft is allowed, but the package is stamped **UNCONFIRMED** at the top of `pr-section.md`, so skipping confirmation is visible rather than blocking.

### S2. Conversation and dashboard duplicate each other; the dashboard turns into a rubber-stamp page
- **Attack:** the developer lives in the Claude Code terminal, where the reasoning, the options and the argument all happen. The dashboard re-renders the same content and exists mainly to hold the confirm buttons, which is a security choice (the agent can't self-confirm) pushed onto the user as a context switch. Two surfaces showing the same thing means one gets ignored. Here that is the dashboard, which is exactly where the human check lives. So the human check gets done lazily, in the worst place.
- **Fix:** keep the guarantee ("an agent cannot confirm") and change how a human proves it. Option A (preferred): **confirmation = the developer committing the exported package**. The CLI writes the package as draft, and the commit by the human author (signed commits if the team uses them) is the confirmation record, which `export` reads back from git. That is zero new UI, and it lives in a workflow people already have. Option B: a `desk confirm` that requires an interactive TTY plus a short typed nonce shown on screen, so it is run by the user via `! desk confirm` and cannot be satisfied by a non-interactive agent Bash call. Under either option the dashboard becomes an **optional viewer** (rendered Mermaid, traceability matrix) for people who want it, mostly reviewers. It stops being a mandatory step.

### S3. The reviewer won't read a folder of files
- **Attack:** the package is README + requirements + sheets/*.md + decisions/*.md + manifest. Reviewers read the PR description, and maybe one linked file if it is short. A five-sheet package with ERD, sequence, UML and workflow diagrams goes unopened. The core value claim ("reviewers stop reverse-engineering the problem") fails if the reviewer never gets past the link. Agents dispatched "per sheet" make it worse: they produce volume because volume is cheap for them.
- **Fix:** treat **`pr-section.md` as the product** and everything else as appendix. Hard budget: fits on one screen. It holds the problem in 2 lines, requirements with acceptance criteria as a checklist, each decision as one line (chosen option, rejected options, reason), at most one inline Mermaid diagram (GitHub renders it natively), and the "Deviations from plan" block from F1. Sheets are made **on demand only**: the default is zero, and the skill must name the review question a sheet answers before dispatching an agent for it. Track one number to learn whether it works: how often Review Desk / reviewers open anything beyond `pr-section.md`. If that is near zero, cut sheet generation further.

### S4. Team rollout: single-player tool, heavy install, state trapped on one laptop
- **Attack:** each developer needs a Rust binary, a local server, the embedded Nuxt dashboard, the skill, and Linear MCP auth. The SQLite store and the localhost dashboard live on one machine. So the PM, the tech lead and the eventual reviewer can't see a session before the PR exists. If the dev is out sick mid-session, nobody can pick it up. The "small team" is really one person with a tool and four people who only ever see an export. Every install snag ("my dashboard port clashes", "MCP token expired") is a reason to skip.
- **Fix:** make the **repo files the source of truth and SQLite a rebuildable cache**: `desk import docs/desk/<slug>` reconstructs the store. Then anyone can pull the branch and continue a session, and early pushes of a WIP package (marked draft) give the lead visibility before the PR. Ship as one binary via `brew`/`cargo install`, with the server started lazily by the CLI and not as a separate step. Reviewers need **nothing installed**: everything they need is in the markdown on GitHub. Roll out to one team, on Full-tier work only, for one month, with an explicit kill criterion agreed up front (e.g. "reviewers say it saved them time on ≥ half of desk-backed PRs").

---

## MINOR

### M1. The zero-requirement rule invites padding and catch-all requirements
- **Attack:** Linear tickets are usually thin. To satisfy "every sheet/decision links to ≥ 1 requirement", the agent will either invent requirements or create a generic "system should be maintainable" requirement that everything links to. The traceability matrix then looks complete and means nothing.
- **Fix:** record **provenance** on each requirement (`ticket | developer | agent-inferred`). Agent-inferred requirements show up flagged in `pr-section.md` and are the ones the human must explicitly accept at "ready". Have `coverage` warn when one requirement carries a large share of all links (catch-all smell).

### M2. Linear drift isn't actually fixed; it just moves
- **Attack:** the stated problem includes "Linear tickets drift from what was built", but the package lives only in the repo. The ticket still says what it said on day one, and PMs/QA read the ticket, not `docs/desk/`.
- **Fix:** on export and on reconcile (F1), the skill posts **one** comment to the Linear ticket via MCP. The comment has the confirmed requirements/acceptance criteria, the deviations, and a link to the package on the branch. It is a single comment edited in place each time, not a new one per export, to avoid notification spam.

---

## Summary ranking

| # | Severity | Finding | Core fix |
|---|---|---|---|
| F1 | Fatal | Package stale once coding starts | Reconcile step at PR time + "Deviations from plan" + CI freshness check |
| F2 | Fatal | One-liner costs a full session | Skip / Lite / Full tiers; Lite is ≤ 2 min, terminal only |
| S1 | Serious | Sessions never close; N-click confirm | Session state machine; one "ready" action; auto-abandon |
| S2 | Serious | Dashboard duplicates the conversation | Confirmation = developer's commit (or TTY nonce); dashboard is an optional viewer |
| S3 | Serious | Reviewer won't open the package | `pr-section.md` on one screen is the product; sheets on demand |
| S4 | Serious | Single-player, heavy install | Repo files are the truth, SQLite is a cache; one binary; scoped pilot with a kill criterion |
| M1 | Minor | Requirement padding | Provenance tags; catch-all warning |
| M2 | Minor | Linear still drifts | One edited-in-place Linear comment on export/reconcile |
