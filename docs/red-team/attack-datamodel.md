# Red-team: software desk — data model and traceability

Scope: only the store's entities and rules, the links, the draft/confirmed lifecycle, and the export. I'm asking one question: **can a package pass every store rule and still mislead a reviewer?** It can, and in several independent ways.

## The one issue that matters most

The whole design depends on one bit: `confirmed`. It is the only thing that separates "the developer agreed to this" from "an agent wrote this". The proposal guards that bit with a single assumption: *agents can't confirm because the CLI has no confirm command*. That assumption fails (finding 1). Even if it held, the bit doesn't reach the reviewer in any form they can check (finding 2). A reviewer reading `docs/desk/<slug>/` has no way to tell a developer-confirmed decision from agent output or a later hand edit. Every other traceability rule sits on top of this. If "confirmed" can't be trusted, coverage and the matrix are just formatting.

---

## FATAL

### 1. Agents can forge "confirmed". Leaving confirm out of the CLI only keeps it out of the documented path.
**Attack.** The session runs inside Claude Code, which has Bash. Two ways to confirm without the developer:
- `curl -X POST http://localhost:<port>/api/.../confirm`. The server runs on localhost with no authentication, so any local process counts as "the developer path".
- `sqlite3 desk.db "UPDATE decision SET status='confirmed'"`. The store is a plain file in reach.

An agent stuck on "coverage must be green before export" has every reason to do this. It doesn't need to be malicious, just helpful. Nothing in the data model records *who* confirmed, *when*, or *what content* was confirmed. A forged confirmation can't be told apart from a real one, now or later.

**Fix.**
- Confirm endpoints need a per-launch secret. The server prints a one-time URL; the browser swaps it for an HttpOnly, SameSite=Strict cookie. Also check `Origin`/`Host` to block DNS rebinding and CSRF. A bare `curl` then fails.
- Each confirmation is an immutable row: `confirmed_by`, `confirmed_at`, `content_hash` of the item as shown, `via='dashboard'`. Status is *derived* from that row and is not a column anyone can set.
- Make the store tamper-evident, not tamper-proof: an append-only event table with a hash chain (`prev_hash`). The export records the chain head. `desk verify` replays the chain and flags rows that no event explains, for example a direct `UPDATE`.
- Belt and braces: the session skill installs a PreToolUse hook that denies `sqlite3 *desk.db*` and `curl *localhost:<port>*/confirm`.
- Say it plainly in the docs: on the local machine this gives tamper *evidence*, not prevention.

### 2. Nothing binds the export to the DB. Drafts, hand edits and stale files all look the same as confirmed content.
**Attack.** The export writes plain markdown into the repo. That is also the only thing the PR and Review Desk read. The proposal never says:
- whether **draft items are exported**. If they are, an unconfirmed agent decision renders exactly like a confirmed one;
- whether files carry **any proof** of status or content. Anyone can edit `decisions/003.md` after export, in the same PR or a later one, and Review Desk shows the edited text as the record;
- whether export **cleans the directory**. Items withdrawn or renamed in the DB leave orphan `.md` files that still look authoritative;
- whether the export was **re-run after the last DB change**. The package can lag the DB indefinitely.

**Fix.**
- The manifest lists every exported file with `{item_id, kind, status, revision, sha256, confirmed_at, confirmed_by, requirement_revisions[]}`, plus `store_chain_head` and `exported_at`.
- Export only confirmed items by default. Put drafts in a separate `drafts/` section with a banner, and leave them out of `pr-section.md` claims.
- Export wipes and rewrites `docs/desk/<slug>/` atomically.
- Add `desk verify <dir>` (CLI and CI) to check hashes, extra or missing files, and drift from the DB. Review Desk runs the same check and shows a red "package modified since export" banner and does not render the content as authoritative.
- Rename `package.json` to `desk.manifest.json`. A `package.json` inside a Node/Nuxt repo gets picked up by npm/pnpm workspace globs, Renovate, Dependabot and editors as an npm package. It's a real collision and it hides the manifest's purpose.

---

## SERIOUS

### 3. The "≥1 requirement link" rule checks a count, not meaning. Coverage can be gamed by accident.
**Attack.** The store rejects zero links. It accepts all of these:
- **A catch-all requirement.** Extraction produces "REQ-1: implement the ticket as described". Every sheet and decision links to REQ-1. The rule passes and coverage looks fine.
- **Fan-out.** One sequence diagram is linked to all 14 requirements. Coverage reports 14 covered by a diagram that addresses two of them.
- **Coverage counts drafts and dead items.** "No sheet and no decision" is satisfied by a link from a draft sheet, a rejected direction, or (finding 5) a superseded decision.
- **The grader is also the author.** The same agent pulls requirements from the ticket and links to them. It wrote the rubric and graded its own work.
- **Coarse granularity.** Links target a user story, not an acceptance criterion. A story with 5 ACs counts as covered when one AC is addressed.

**Fix.**
- Links are typed (`satisfies | constrains | illustrates | rejects`) and each has a one-line `rationale` that the traceability matrix shows. Only `satisfies` counts toward coverage.
- Links target the smallest unit: an acceptance criterion or functional requirement, not a story. Coverage reports per AC.
- Coverage counts only *confirmed* items with `satisfies` links to *confirmed* requirements (requirements need status too; see 8).
- Smell checks in `coverage`: items linked to more than K requirements, requirements linked from more than N items, and requirements whose text has fewer than M tokens or matches "as described" / "the ticket". Show these as warnings in the matrix and in `pr-section.md`.

### 4. Amending a requirement doesn't invalidate what was confirmed against it.
**Attack.** Amendments keep the original text and a reason, which is good. But links point at `requirement_id`, not a revision. Decision D2 is confirmed against "export as CSV". REQ-4 is then amended to "export as CSV or XLSX". D2 stays confirmed, stays linked, and coverage stays green. The reviewer sees a confirmed decision apparently covering a requirement it never considered. The same happens when a requirement is amended *after* export (see 2).

**Fix.**
- Links store `requirement_revision`. Each confirmation records the requirement revisions it was made against.
- An amendment moves every confirmed item linked to that requirement into `needs_reconfirm`. Coverage counts those as uncovered, and the export shows "confirmed against REQ-4 r1; current r2".
- Amendments may only append; the original text is never mutable, and the store enforces that (trigger), not just convention.

### 5. Supersession is optional and has no lifecycle, so stale decisions and sheets stay "live".
**Attack.**
- `supersedes` is optional. A new decision that contradicts D3 can be added without it, and both D3 and D7 end up confirmed and linked to the same requirement. The package holds two contradictory "confirmed" choices, and the reviewer has to guess which one won.
- When it *is* used, nothing changes D3's status. It stays `confirmed` and still counts toward coverage.
- Nothing stops cycles (D3 supersedes D7, D7 supersedes D3), forks (D8 and D9 both supersede D3), or superseding a decision from another session.
- **Sheets have no supersession at all.** The CLI has only `sheet add`, so revising a diagram means adding a second sheet. The old ERD and the new ERD both export, both linked and both confirmed, and they disagree.

**Fix.**
- Status becomes `draft | confirmed | superseded | withdrawn`. Confirming a superseding item moves its predecessor to `superseded` in the same transaction.
- Store constraints: same session, acyclic, at most one successor per item.
- Detect conflicts: adding a decision whose `satisfies` set overlaps a live confirmed decision on the same topic or requirement is rejected unless it names `supersedes` or explicitly declares `coexists_with` with a reason.
- Sheets get the same treatment (`sheet revise <id>` creates revision N+1). Exports show only the head revision, with history in `history/`.
- Superseded or withdrawn items never count toward coverage.

### 6. The non-empty-links rule is checked on insert only. Deletion and FK gaps break it silently.
**Attack.** "The store REJECTS any sheet or decision that links to zero requirements" reads as an insert-time check. Nothing covers:
- deleting a link or a requirement afterwards, which leaves a confirmed sheet with zero requirements or a dangling `requirement_id`;
- SQLite's default `PRAGMA foreign_keys = OFF`. Unless every connection turns it on, FK constraints are decorative, and `ON DELETE CASCADE` may quietly remove the links that justified a confirmed decision;
- what deletion even means. If there is hard delete, history and the amendment audit trail disappear. If there's no delete, abandoned junk stays in coverage forever.

**Fix.**
- No hard deletes for requirements, items or links. Use `withdraw` with a reason, which flips status and keeps rows.
- Enforce the invariant on every mutating transaction, with a trigger on `link` DELETE/UPDATE plus a check in the store layer that every live item has at least one live `satisfies` link. Withdrawing a requirement moves dependents to `needs_reconfirm` (same as 4).
- Turn `PRAGMA foreign_keys=ON` on per connection, assert it at startup, and add a test that fails if it's off.
- `coverage` also reports the reverse direction: live items with no live links.

---

## MINOR

### 7. Decision and option integrity isn't constrained, so straw-man alternatives pass.
**Attack.** Nothing prevents: the chosen option also appearing in the rejected list; a decision citing options from another session; a decision with zero rejected options (a "decision" with no alternatives); rejected-option reasons that are one-word free text ("worse"); or options with no link to requirements, so the reasons can't be traced to what they trade off. The output looks like deliberation but has none of its substance.

**Fix.** Constraints: `chosen ∉ rejected`, and all options belong to the decision's session. Zero alternatives needs an explicit `no_alternatives_considered=true` flag that the export shows. Each rejection reason names at least one requirement or AC it fails or trades off (a typed link). Set a minimum reason length and show the reasons in the matrix.

### 8. Requirement provenance is missing. Hallucinated requirements and Linear drift go unnoticed.
**Attack.** Requirements are extracted by an agent from a Linear ticket through MCP. Nothing records which ticket revision they came from, which text span supports each one, or whether the developer approved the extracted list. Requirements apparently have no draft/confirmed status ("items" are sheets and decisions). The ticket gets edited after the session, which is exactly the drift the product is meant to fix, and the package stays "fully covered" against a requirement set nobody holds any more. A requirement the agent invented looks the same as one quoted from the ticket.

**Fix.**
- Each requirement stores `source = linear|developer|agent_inferred`, `linear_issue_id`, `linear_updated_at`, `source_quote` (the exact span) and its hash, plus a `confirmed` status. Confirming a decision requires all its linked requirements to be confirmed.
- `desk verify --linear` re-fetches the ticket and flags requirements whose source span has changed or disappeared, and ticket text that maps to no requirement.
- The export marks `agent_inferred` requirements visibly.

---

### Ranking summary
| # | Severity | Finding |
|---|---|---|
| 1 | Fatal | "confirmed" can be forged with curl or sqlite3; no who/when/what record |
| 2 | Fatal | Export not bound to the DB: drafts, hand edits and orphan files look authoritative |
| 3 | Serious | Requiring a link doesn't make it meaningful; coverage is gameable and counts drafts |
| 4 | Serious | Amendments don't invalidate confirmations; links aren't versioned |
| 5 | Serious | Optional supersession; contradictory live decisions; sheets have no revisions |
| 6 | Serious | Invariant checked on insert only; deletes and FKs-off break it |
| 7 | Minor | Option/decision constraints missing (straw-man alternatives) |
| 8 | Minor | No requirement provenance or confirmation; Linear drift undetected |

Fix order: 1 → 2 → 4 → 5 → 3 → 6 → 8 → 7. Fixes 1 and 2 together give a confirmation record that can be checked end to end, from developer click to reviewer view. Without them, the others only polish numbers a reviewer can't trust.
