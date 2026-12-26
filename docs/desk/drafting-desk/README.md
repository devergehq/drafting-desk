# Drafting Desk

*Drafting Desk package · Idea · full tier · 11/11 requirements covered*

> [!WARNING]
> **UNCONFIRMED.** 23 item(s) in this package have not been agreed by the developer (23 proposed). Read them as proposals.

## Problem

> *As given:*
>
> Review Desk builds context for a human in an AI-driven review, but most of that work is reverse-engineering the problem through the lens of the solution: piecing together Linear tickets and PR descriptions, and finding that the ticket no longer reflects what was built. Move that work to the front. A session, like a Claude Code conversation, starts from a ticket or an idea; agents put together the architecture, ERD, UML and workflow diagrams; every decision ties back to the acceptance criteria and functional requirements; and the result is a persistent package the PR points at, so the reviewer knows what was built, why, what was considered and what was thrown out.

## Deviations from plan

- **R-4** amended (r1→r2): ~~The package contains every architectural, ERD, UML and workflow diagram that touches the work~~ → The package contains the diagrams a requirement needs (architecture, ERD, UML, sequence, state, workflow), drawn on demand. *Reason: Red team (workflow): a sheet for everything produces volume nobody reads; each sheet must name the review question it answers*

## Trace

| Requirement | S-1 | S-2 | S-3 | S-4 | D-1 | D-2 | D-3 | D-4 | D-5 | D-6 | D-7 | D-8 | Status |
|---|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|:-:|---|
| **R-1** As a developer I start a session from a Linear ticket or a bare idea, before writing code | ● |  |  | ● |  |  |  |  |  |  |  |  | 🟡 Proposed |
| **R-2** A session is a conversation with Claude, like an ordinary Claude Code session |  |  |  |  |  |  |  |  |  | ● |  |  | 🟡 Proposed |
| **R-3** Every diagram and decision ties back to a requirement from the ticket |  | ● |  |  | ● |  |  |  |  |  |  |  | 🟡 Proposed |
| **R-4** The package contains the diagrams a requirement needs (architecture, ERD, UML, sequence, state, workflow), drawn on demand |  |  |  |  |  |  |  |  |  |  |  | ● | 🟡 Proposed |
| **R-5** The package records the options considered and why the rejected ones lost |  | ● |  |  |  |  |  |  | ● |  |  |  | 🟡 Proposed |
| **R-6** The package is persistent files on disk, in the repository | ● |  |  |  | ● |  |  |  |  |  |  |  | 🟡 Proposed |
| **R-7** As a reviewer I understand what was built and why without reverse-engineering it |  |  |  | ● |  |  |  | ● |  |  |  |  | 🟡 Proposed |
| **R-8** The session dispatches agents to draft the pieces of the package | ● |  |  | ● |  |  |  |  |  | ● |  |  | 🟡 Proposed |
| **R-9** Where the build departs from the ticket is visible to the reviewer |  |  | ● | ● |  |  | ● | ● |  |  |  |  | 🟡 Proposed |
| **R-10** Only the developer can mark an item as agreed; agents can only propose | ● |  | ● |  |  | ● | ● |  |  |  |  |  | 🟡 Proposed |
| **R-11** A one-line fix can skip the desk or use a two-minute lite session |  |  |  |  |  |  |  |  |  |  | ● |  | 🟡 Proposed |

● satisfies · ○ illustrates · ❌ nothing satisfies this requirement

## Contents

- [Requirements](requirements.md)
- [S-1 · Components and the trust boundary](sheets/S-1.md) · architecture · 🟡 Proposed
- [S-2 · The record](sheets/S-2.md) · erd · 🟡 Proposed
- [S-3 · How an item's status moves](sheets/S-3.md) · state · 🟡 Proposed
- [S-4 · A session, from ticket to PR](sheets/S-4.md) · sequence · 🟡 Proposed
- [D-1 · Where the record lives](decisions/D-1.md) · 🟡 Proposed
- [D-2 · Who can confirm, and how](decisions/D-2.md) · 🟡 Proposed
- [D-3 · Confirmed is derived from content, not stored](decisions/D-3.md) · 🟡 Proposed
- [D-4 · How the build's departures from the ticket are kept](decisions/D-4.md) · 🟡 Proposed
- [D-5 · Decisions keep the options that lost](decisions/D-5.md) · 🟡 Proposed
- [D-6 · Where agent dispatch lives](decisions/D-6.md) · 🟡 Proposed
- [D-7 · Not every change gets a drawing set](decisions/D-7.md) · 🟡 Proposed
- [D-8 · One generic sheet, not a model per diagram type](decisions/D-8.md) · 🟡 Proposed

---
*Check this package has not been edited since export:* `drafting-desk verify docs/desk/drafting-desk`

<!-- drafting-desk manifest-digest: 2b44c85633f5fa956e6f1bfd2a0f850e28660aa63b691beabc380585828c1b6e -->
