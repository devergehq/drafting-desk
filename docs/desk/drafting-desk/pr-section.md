## Design package

> [!WARNING]
> **UNCONFIRMED.** 23 item(s) in this package have not been agreed by the developer (23 proposed). Read them as proposals.

Idea · 11/11 requirements covered · [full package](docs/desk/drafting-desk/README.md)

**Deviations from plan**

- **R-4** amended (r1→r2): ~~The package contains every architectural, ERD, UML and workflow diagram that touches the work~~ → The package contains the diagrams a requirement needs (architecture, ERD, UML, sequence, state, workflow), drawn on demand. *Reason: Red team (workflow): a sheet for everything produces volume nobody reads; each sheet must name the review question it answers*

**Requirements**

- [x] **R-1** As a developer I start a session from a Linear ticket or a bare idea, before writing code
- [x] **R-2** A session is a conversation with Claude, like an ordinary Claude Code session
- [x] **R-3** Every diagram and decision ties back to a requirement from the ticket
- [x] **R-4** The package contains the diagrams a requirement needs (architecture, ERD, UML, sequence, state, workflow), drawn on demand
- [x] **R-5** The package records the options considered and why the rejected ones lost
- [x] **R-6** The package is persistent files on disk, in the repository
- [x] **R-7** As a reviewer I understand what was built and why without reverse-engineering it
- [x] **R-8** The session dispatches agents to draft the pieces of the package
- [x] **R-9** Where the build departs from the ticket is visible to the reviewer
- [x] **R-10** Only the developer can mark an item as agreed; agents can only propose
- [x] **R-11** A one-line fix can skip the desk or use a two-minute lite session

**Decisions**

- **D-1** Where the record lives: *SQLite store, exported to plain files in the repo* over Files only, Linear documents (R-3, R-6) — [why](docs/desk/drafting-desk/decisions/D-1.md)
- **D-2** Who can confirm, and how: *Dashboard only, behind a per-launch token traded for an HttpOnly cookie, with Host and Origin checks* over A confirm command in the CLI, Committing the export counts as confirming, A TTY-only confirm command with a typed nonce (R-10) — [why](docs/desk/drafting-desk/decisions/D-2.md)
- **D-3** Confirmed is derived from content, not stored: *Append-only confirmation rows holding a content hash; an item is confirmed only while it still hashes to a confirmed value* over A status column (R-9, R-10) — [why](docs/desk/drafting-desk/decisions/D-3.md)
- **D-4** How the build's departures from the ticket are kept: *Amend in place, keeping the original text and a reason; deviations are listed first in README and pr-section.md* over Overwrite the requirement, Write changes back to the Linear ticket (R-7, R-9) — [why](docs/desk/drafting-desk/decisions/D-4.md)
- **D-5** Decisions keep the options that lost: *Each decision has one chosen option and any number of rejected ones, each rejected one with the reason it lost (the store refuses one without)* over Chosen option plus free-text notes (R-5) — [why](docs/desk/drafting-desk/decisions/D-5.md)
- **D-6** Where agent dispatch lives: *In the session skill* over The binary spawns agents itself (R-2, R-8) — [why](docs/desk/drafting-desk/decisions/D-6.md)
- **D-7** Not every change gets a drawing set: *Three tiers proposed in the first message* over One process for everything (R-11) — [why](docs/desk/drafting-desk/decisions/D-7.md)
- **D-8** One generic sheet, not a model per diagram type: *A sheet is markdown + Mermaid with a kind label; ERD, UML, sequence, state, workflow and architecture are all sheets* over A schema per diagram type (R-4) — [why](docs/desk/drafting-desk/decisions/D-8.md)
