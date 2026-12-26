# Drafting Desk: the concept

## The problem

Review Desk builds context for a person reviewing AI-assisted work. Most of what it does,
and most of what a reviewer asks it, is **reverse-engineering the problem from the
solution**: reading the PR, finding the Linear ticket, reading the comments, and piecing
together what was meant. Often the ticket no longer matches what was built. Details moved
while the code was written, and nobody wrote down where or why.

That work is being done at the wrong end. The reasoning existed. It happened in a
conversation with Claude before and during the build, and then it was thrown away. Drafting
Desk keeps it.

## The picture

An architect at a tilted drafting table, with the plans spread out: sheets, rulers,
pencils, a calculator, tracing paper. Architecture has long-settled conventions for exactly
this problem, and Drafting Desk borrows them deliberately:

| At the drafting table | In Drafting Desk |
|---|---|
| **The brief** | The Linear ticket or the idea. Recorded as given. |
| **The drawing set** | The package: requirements, sheets and decisions. |
| **A sheet with a title block** (number, what it shows, drawn by, checked by, revision) | A **sheet**: a Mermaid diagram plus a short write-up, with the requirements it answers, who drew it, and whether the developer has checked it. |
| **Drawn by / checked by** | Agents draw. Only the developer checks (**confirms**). |
| **Revision clouds, Δ1 Δ2** | **Amendments.** A requirement that changed keeps its original text and the reason. One you confirmed changes only when you agree, and then everything confirmed against it goes back to "needs reconfirm". |
| **Issued for construction** | **Export:** the package written into the repo at `docs/desk/<slug>/`. |
| **As-built drawings** | **Reconcile:** before the PR, every decision is marked as planned, changed or dropped, so the package describes what was built. |
| **The plan chest** | The **sessions** list. |

## What a session is

A session is a conversation, exactly like an ordinary Claude Code session, with one
difference: as things are settled, Claude records them on the desk.

1. **Seed.** Start from a Linear ticket (Claude fetches it) or a bare idea. Claude
   extracts each user story, acceptance criterion and functional requirement as a separate
   requirement. Words quoted from the ticket are marked as from the ticket; anything Claude
   inferred is marked as inferred, everywhere it appears.
2. **Talk.** Claude asks the questions a reviewer would ask at the end, now. When the
   ticket turns out to be wrong, the requirement is amended rather than quietly replaced.
3. **Decide.** Each choice becomes a decision: the option chosen, the options rejected,
   and the reason each one lost. What was thrown out is part of the record.
4. **Draw.** When a diagram would answer a real question (can a snoozed finding ever be
   posted? which tables change?), Claude dispatches an agent to draw that sheet while the
   conversation carries on. Sheets are drawn on demand, never by default.
5. **Check.** The developer opens the dashboard, sees every sheet drawn and every
   requirement against what answers it, and confirms. One screen, one action.
6. **Issue.** Export writes the package into the repo. Its `pr-section.md` goes at the top
   of the PR description.
7. **As-built.** Before the PR opens, Claude walks the diff against the decisions with the
   developer and records what changed. The PR says, first, where it deviates from the plan.

## The rule everything rests on

**Nothing goes on the desk unless it answers a requirement.** The store refuses a sheet or
a decision that links to no requirement. That one rule gives the package its trace: every
diagram and every decision can be followed back to something somebody asked for, and every
requirement can be followed forward to what answers it. A requirement nothing answers is a
visible gap.

The second rule is that **agents propose and only the developer confirms**. Confirmation is
not a flag anyone can set. It is a record of the exact content the developer agreed to,
and an item counts as confirmed only while it still matches.

## Not every change deserves a drawing set

A one-line fix should not cost a full session, or the tool becomes optional, and optional
tools stop being used. Claude proposes a tier in its first message:

- **Skip:** typos, dependency bumps, obvious one-liners. The PR says so.
- **Lite:** one requirement, one decision, in the terminal, in about two minutes.
- **Full:** the whole desk, for new tables, new APIs, changed flows, real options.

## Where it sits

```mermaid
flowchart LR
  T[Linear ticket<br/>or idea] -->|seeds| DD[Drafting Desk<br/>conversation + agents]
  DD -->|guides| I[Implementation]
  I --> PR[Pull request]
  PR --> RD[Review Desk]
  DD -. "docs/desk/slug/ · pr-section.md · package.json" .-> PR
  DD -. package.json .-> RD
  I -. "amend / supersede" .-> DD
```

Drafting Desk is the front of the process and Review Desk is the end. They share a seam:
the package's `package.json` manifest, which tells Review Desk what the requirements are,
what answers each, what the developer confirmed, and a hash of every file, so a package
edited after export can be detected.

## What it is not

- **Not a ticket tracker.** Linear stays the source of tickets. The desk records the design
  conversation that a ticket starts.
- **Not a diagram tool.** Diagrams exist to answer requirements. Without a question to
  answer, a sheet is not drawn.
- **Not something the reviewer has to install.** A package is plain markdown that GitHub
  renders, Mermaid included.
- **Not proof against a hostile agent.** It is built so that an agent cannot confirm by
  accident, through its documented interface, or with one `curl`, and so that a hand edit
  shows up in `verify`. An agent running as the developer can still do anything the
  developer can. See the [architecture](architecture.md#trust-boundary).
