# Requirements · Drafting Desk

| Ref | Kind | Requirement | Origin | Rev | Status |
|---|---|---|---|---|---|
| R-1 | story | As a developer I start a session from a Linear ticket or a bare idea, before writing code | developer | r1 | 🟡 Proposed |
| R-2 | criterion | A session is a conversation with Claude, like an ordinary Claude Code session | developer | r1 | 🟡 Proposed |
| R-3 | criterion | Every diagram and decision ties back to a requirement from the ticket | developer | r1 | 🟡 Proposed |
| R-4 | functional | The package contains the diagrams a requirement needs (architecture, ERD, UML, sequence, state, workflow), drawn on demand | developer | r2 | 🟡 Proposed |
| R-5 | criterion | The package records the options considered and why the rejected ones lost | developer | r1 | 🟡 Proposed |
| R-6 | functional | The package is persistent files on disk, in the repository | developer | r1 | 🟡 Proposed |
| R-7 | story | As a reviewer I understand what was built and why without reverse-engineering it | developer | r1 | 🟡 Proposed |
| R-8 | functional | The session dispatches agents to draft the pieces of the package | developer | r1 | 🟡 Proposed |
| R-9 | criterion | Where the build departs from the ticket is visible to the reviewer | developer | r1 | 🟡 Proposed |
| R-10 | functional | Only the developer can mark an item as agreed; agents can only propose | agent (inferred) | r1 | 🟡 Proposed |
| R-11 | functional | A one-line fix can skip the desk or use a two-minute lite session | agent (inferred) | r1 | 🟡 Proposed |

### R-1

Source: "picking up a ticket, you know, or even just an idea"


### R-2

Source: "it's always going to be a conversation"


### R-3

Source: "tie back to the acceptance criteria or functional requirements"


### R-4

Source: "all of the architectural diagrams, all of the ERD, UML, definitions, workflow diagrams, everything and anything that touches the piece of work"

- r2 (2026-11-03T12:38:26Z): ~~The package contains every architectural, ERD, UML and workflow diagram that touches the work~~ → The package contains the diagrams a requirement needs (architecture, ERD, UML, sequence, state, workflow), drawn on demand. Reason: Red team (workflow): a sheet for everything produces volume nobody reads; each sheet must name the review question it answers

### R-5

Source: "what was considered, what was thrown out"


### R-6

Source: "persistent files and things that exist on the file systems"


### R-7

Source: "without having to reverse engineer anything"


### R-8

Source: "dispatch agents that are required to go and put together those different pieces"


### R-9

Source: "the ticket ... doesn't necessarily reflect the solutions being created"

