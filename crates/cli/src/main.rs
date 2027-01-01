//! `drafting-desk`: the command line agent sessions call to record a design package.
//!
//! Every command prints JSON to stdout, so a session can read what it just did. Errors go
//! to stderr as `error: …` with a non-zero exit.
//!
//! There is deliberately **no confirm command**. Confirming is the developer's, and lives
//! in the dashboard behind `drafting-desk serve`. Nor is there a close or reopen command:
//! closing a session out is the developer's too. The agent can only `session
//! suggest-close`.
//!
//! **A closed session is read-only.** Every command is a write unless it is on [`READS`]
//! (or needs no session, [`SESSIONLESS`]), and a write on a closed session is refused
//! before it runs. So a command added later is refused on a closed session by default.

mod export_to;
mod lock;
mod mcp;
mod place;
mod several_macs;
mod starter;
mod store_path;

use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use export_to::{export_to, By, To};
use several_macs::Millryte;

use clap::{ArgMatches, Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use drafting_desk_store::export::{export_into, export_with, verify, ExportOptions};
use drafting_desk_store::*;
use serde_json::{json, Value};
use std::result::Result;

#[derive(Parser)]
#[command(
    name = "drafting-desk",
    version,
    about = "Draft the design before the code: requirements, sheets, options and decisions, traced and exported to the repo."
)]
struct Cli {
    /// The store. Defaults to $DRAFTING_DESK_DB, then ~/.drafting-desk/desk.db.
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Sessions: one per ticket or idea.
    #[command(subcommand)]
    Session(SessionCmd),
    /// Requirements: user stories, acceptance criteria, functional requirements.
    #[command(subcommand, name = "req")]
    Requirement(ReqCmd),
    /// Sheets: diagrams and write-ups. Each answers at least one requirement.
    #[command(subcommand)]
    Sheet(SheetCmd),
    /// Decisions: the option chosen, the options rejected and why.
    #[command(subcommand)]
    Decision(DecisionCmd),
    /// Desk sections: hide or show one, pick its page template, set its heading.
    #[command(subcommand)]
    Section(SectionCmd),
    /// Open points: a question for the developer with options and no choice yet.
    #[command(subcommand)]
    Point(PointCmd),
    /// Page entries: notes on a section, rows in a states table.
    #[command(subcommand)]
    Entry(EntryCmd),
    /// Figures: PNG frames (e.g. exported from pen) shown on a section page.
    #[command(subcommand)]
    Figure(FigureCmd),
    /// Code refs: where something lives, as path:line. Listed under the page's diagram.
    /// With --to: a ref from a sheet or decision to another item in the project.
    #[command(subcommand, name = "ref")]
    CodeRef(RefCmd),
    /// Projects: sessions that together design one larger thing, one area each.
    #[command(subcommand)]
    Project(ProjectCmd),
    /// Rulings: signed-off decisions recorded in a project. A spec key is varied only by one.
    #[command(subcommand)]
    Ruling(RulingCmd),
    /// Questions: open questions in a project, each with an owner.
    #[command(subcommand)]
    Question(QuestionCmd),
    /// Rules: invariants stated once (a decision of kind rule), with the layer that enforces it.
    #[command(subcommand)]
    Rule(RuleCmd),
    /// The Linear mirror: which tickets each item is linked to, and their last-read state.
    /// Reads and writes the desk only. It never calls Linear.
    #[command(subcommand)]
    Linear(LinearCmd),
    /// Add many items to one session from a JSON file, all of them or none.
    Import {
        #[arg(long)]
        session: String,
        /// The items file. `-` reads stdin. See docs/project-mode.md for the shape.
        #[arg(long)]
        file: String,
    },
    /// Post a message to the developer, tied to a section and optionally an item.
    Say {
        #[arg(long)]
        session: String,
        /// A section key (problem, today, frontend, backend, data, workflows,
        /// requirements, decisions, plan, delivery) or `board` for the whole record.
        #[arg(long, default_value = "board")]
        section: String,
        /// The item it is about, e.g. Q-2, R-5, S-1, F-3.
        #[arg(long = "ref")]
        reference: Option<String>,
        /// Make it a proposed change the developer can accept, with this title.
        #[arg(long)]
        proposal: Option<String>,
        /// For a proposal: the sections it would change, comma separated.
        #[arg(long, value_delimiter = ',')]
        touches: Vec<String>,
        /// A few words on why the message is there, shown above it, e.g. "corrected
        /// question", "write-up", "new since 21 Nov". Leave it out and the dashboard picks one.
        #[arg(long)]
        label: Option<String>,
        /// Read the message from a file. `-` reads stdin.
        #[arg(long)]
        body_file: Option<String>,
        /// The message.
        body: Option<String>,
    },
    /// Say what you are doing now, for the strip in the dashboard's top bar. Your next
    /// `say` clears it, and so does `activity --clear`. It goes stale after 15 minutes.
    /// It confirms nothing.
    Activity {
        #[arg(long)]
        session: String,
        /// The section you are working in (a section key, or `board`).
        #[arg(long)]
        section: Option<String>,
        /// The item you are working on, e.g. Q-3, D-6, R-5.
        #[arg(long = "item")]
        item: Option<String>,
        /// Clear the line instead of setting it.
        #[arg(long, conflicts_with_all = ["section", "item", "text"])]
        clear: bool,
        /// One line, e.g. "Writing up D-6 for Q-3".
        #[arg(required_unless_present = "clear")]
        text: Option<String>,
    },
    /// What the developer wrote in the dashboard since you last looked. Marks it read.
    Inbox {
        #[arg(long)]
        session: String,
        /// Block until something arrives (run it in the background to be woken). While it
        /// waits, the dashboard shows the agent as listening; with nothing listening, it
        /// shows "Not listening".
        #[arg(long)]
        wait: bool,
        /// With --wait: give up after this many seconds (0 waits forever).
        #[arg(long, default_value_t = 0)]
        timeout: u64,
    },
    /// Link one more requirement to a sheet or decision.
    Link {
        #[arg(long)]
        session: String,
        /// The sheet or decision, e.g. S-2 or D-1.
        target: String,
        /// The requirement, optionally with why: `R-3` or `R-3:shows who can snooze`.
        #[arg(long = "req")]
        requirement: String,
        /// Context only; does not count toward coverage.
        #[arg(long)]
        illustrates: bool,
    },
    /// Withdraw a requirement, sheet, decision, open point, entry or figure, with a
    /// reason. Nothing is deleted. A requirement, sheet or decision that the developer
    /// confirmed stays in force until they agree, and so does an open point they answered.
    Withdraw {
        #[arg(long)]
        session: String,
        target: String,
        #[arg(long)]
        reason: String,
    },
    /// Which requirements nothing satisfies yet, and what still needs the developer.
    Coverage {
        #[arg(long)]
        session: String,
        /// Exit 3 when there is a gap.
        #[arg(long)]
        strict: bool,
    },
    /// Write the package into a repository at docs/desk/<slug>/.
    Export {
        #[arg(long)]
        session: String,
        /// The repository root. Defaults to the current directory.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Put the ticket's own text into the README. It is left out by default.
        #[arg(long)]
        with_source: bool,
        /// Export although the check found what looks like a key or a mail address, for when the
        /// developer says that it may stay. The refusal names the code, which covers only what
        /// it lists: anything found later stops the export again.
        #[arg(long, value_name = "CODE")]
        accept_findings: Option<String>,
    },
    /// Check that an exported package or project has not been edited since export. Exit 4 if it
    /// has, or if it is a project export from before 0.18.0, which cannot be checked in full.
    Verify {
        /// The exported directory, e.g. docs/desk/dev-1290-snooze or docs/solution/<slug>.
        dir: PathBuf,
    },
    /// Serve the agent tools over MCP on standard input and output. A session's settings start
    /// it, not a person. No tool confirms, chooses, answers or closes.
    Mcp,
    /// Run the dashboard, where the developer reviews and confirms.
    Serve {
        #[arg(long, default_value_t = 7341)]
        port: u16,
        /// Also answer to this one name, forwarded over https by a proxy on this machine,
        /// e.g. app.drafting-desk.local. The server still binds 127.0.0.1 only.
        /// Reading needs no sign-in, so anyone who can reach the proxy can read every session:
        /// have the proxy listen on 127.0.0.1 only.
        #[arg(long, value_name = "NAME", value_parser = drafting_desk_server::hostname)]
        hostname: Option<String>,
        /// Run as part of the Millryte app, which sends the port, the address and the rest on
        /// standard input. Not for use by hand.
        #[arg(long, conflicts_with_all = ["port", "hostname", "no_open", "developer"])]
        from_app: bool,
        /// Do not open the browser.
        #[arg(long)]
        no_open: bool,
        /// Name recorded on confirmations. Defaults to $USER.
        #[arg(long)]
        developer: Option<String>,
    },
}

#[derive(Subcommand)]
enum SessionCmd {
    /// Start a session from a ticket or a bare idea.
    New {
        #[arg(long)]
        title: String,
        /// The ticket id, e.g. DEV-1290. Without it the session is an idea.
        #[arg(long)]
        ticket: Option<String>,
        /// The problem as written: ticket body or the idea. `-` reads stdin.
        #[arg(long)]
        source_file: Option<String>,
        #[arg(long)]
        source_text: Option<String>,
        /// lite: one or two requirements, one decision, terminal only. full: the whole desk.
        #[arg(long, default_value = "full")]
        tier: String,
        /// The project this session is an area of.
        #[arg(long, requires = "area")]
        project: Option<String>,
        /// The area's short name in the project, e.g. `review-approval`.
        #[arg(long, requires = "project")]
        area: Option<String>,
        /// Mark the area held, with why (e.g. waiting on another project).
        #[arg(long, requires = "area")]
        hold: Option<String>,
    },
    List,
    /// Everything in a session, with statuses and coverage.
    Show {
        slug: String,
    },
    /// The working desk: sections, open points, entries, figures, the conversation, and
    /// each criterion as covered, open or gap.
    Desk {
        slug: String,
    },
    /// Change the session: its pull request.
    Set {
        #[arg(long)]
        session: String,
        /// The pull request that delivers it, an https URL. "" clears it. Shown on the
        /// Delivery page and the Board.
        #[arg(long)]
        pr: String,
    },
    /// Suggest the session is done. It closes nothing: the developer sees the suggestion
    /// and closes it in the dashboard, or not. A closed session is read-only to you.
    SuggestClose {
        #[arg(long)]
        session: String,
        /// shipped | dropped
        #[arg(long)]
        outcome: String,
        /// One line on why, e.g. "PR #18 merged".
        #[arg(long)]
        reason: String,
    },
}

#[derive(Subcommand)]
enum SectionCmd {
    /// Change one section.
    Set {
        #[arg(long)]
        session: String,
        /// problem | today | frontend | backend | data | workflows | requirements | decisions | plan | delivery
        key: String,
        /// notes | frontend | backend | requirements | decisions
        #[arg(long)]
        template: Option<String>,
        #[arg(long)]
        heading: Option<String>,
        #[arg(long)]
        intro: Option<String>,
        /// One line for the section's Board tile, e.g. "1a: full orders, changed lines or day
        /// sheets". "" clears it; the tile then lists the section's items.
        #[arg(long)]
        summary: Option<String>,
        /// Hide it: a bug fix may not need it.
        #[arg(long, conflicts_with = "show")]
        hide: bool,
        #[arg(long)]
        show: bool,
    },
    /// Every section with its template and whether it is hidden.
    List {
        #[arg(long)]
        session: String,
    },
}

#[derive(Subcommand)]
enum PointCmd {
    /// Put a question to the developer. Give two or more options.
    Add {
        #[arg(long)]
        session: String,
        /// The section it belongs to, e.g. backend.
        #[arg(long)]
        section: String,
        /// The short label the conversation uses, e.g. 1a.
        #[arg(long, default_value = "")]
        label: String,
        /// A scope question rather than a design question.
        #[arg(long)]
        scope: bool,
        /// A short title for lists, e.g. "Accept / Decline path".
        #[arg(long)]
        title: String,
        /// The question itself.
        #[arg(long)]
        question: String,
        #[arg(long, default_value = "")]
        context: String,
        /// `Label: title`. Repeat, at least twice. Or use --options-file.
        #[arg(long = "option")]
        options: Vec<String>,
        /// JSON: [{"label","title","summary","cost","undo"}, …]. `cost` may be several
        /// lines, one point per line.
        #[arg(long)]
        options_file: Option<String>,
        /// A requirement this point is about. Repeat.
        #[arg(long = "req")]
        requirements: Vec<String>,
    },
    /// Note what the developer answered in the conversation instead of on the desk. The question
    /// stays open until they confirm it there.
    Heard {
        #[arg(long)]
        session: String,
        /// The question, e.g. Q-1.
        point: String,
        /// The label of the option they chose, e.g. B.
        #[arg(long)]
        option: String,
        /// What they said, in their words.
        #[arg(long)]
        said: String,
    },
    /// Every open point with its state: open, answered, resolved or withdrawn.
    List {
        #[arg(long)]
        session: String,
    },
}

#[derive(Subcommand)]
enum EntryCmd {
    /// Add a note to a section's page, or a row to its states table. Prints the new E-n.
    Add {
        /// The session slug.
        #[arg(long)]
        session: String,
        /// The page it goes on: problem, today, frontend, backend, data, workflows,
        /// requirements, decisions, plan or delivery.
        #[arg(long)]
        section: String,
        /// note (a line on the page and its board tile) | state (a row in the states
        /// table, front-end template).
        #[arg(long, default_value = "note")]
        kind: String,
        /// The line itself, e.g. "No \"Print again\" button on the board view".
        #[arg(long)]
        text: String,
        /// Who agreed it, where it lives, what it waits on.
        #[arg(long, default_value = "")]
        detail: String,
        /// agreed | open | gap | info. Your label, not a confirmation.
        #[arg(long, default_value = "")]
        tag: String,
        /// The open point it waits on.
        #[arg(long)]
        point: Option<String>,
    },
    /// Change an entry's text, detail or tag. Leaves out what you don't pass.
    Set {
        /// The session slug.
        #[arg(long)]
        session: String,
        /// The entry, e.g. E-3.
        target: String,
        /// New text for the line.
        #[arg(long)]
        text: Option<String>,
        /// New detail: who agreed it, where it lives, what it waits on.
        #[arg(long)]
        detail: Option<String>,
        /// agreed | open | gap | info, or "" to clear. Your label, not a confirmation.
        #[arg(long)]
        tag: Option<String>,
    },
}

#[derive(Subcommand)]
enum FigureCmd {
    Add {
        #[arg(long)]
        session: String,
        #[arg(long)]
        section: String,
        /// The PNG file.
        #[arg(long)]
        png: PathBuf,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        caption: String,
        /// agreed | open | gap | info. Your label, not a confirmation.
        #[arg(long, default_value = "")]
        tag: String,
        /// The open point this frame shows, e.g. Q-3. The Conversation view puts it
        /// beside that point.
        #[arg(long)]
        point: Option<String>,
    },
    Set {
        #[arg(long)]
        session: String,
        target: String,
        #[arg(long)]
        caption: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        /// The open point this frame shows, e.g. Q-3.
        #[arg(long)]
        point: Option<String>,
    },
}

#[derive(Subcommand)]
enum RefCmd {
    /// Note where something lives in the code. Prints the new E-n (a ref is a page entry).
    Add {
        #[arg(long)]
        session: String,
        /// The page it goes on; the back-end page lists refs under its diagram.
        #[arg(long, default_value = "backend")]
        section: String,
        /// The place, as path:line or path:start-end, e.g. src/orders.rs:120-150.
        at: String,
        /// What is there, e.g. "local Accept / Decline".
        #[arg(long, default_value = "")]
        note: String,
        /// The open point it bears on.
        #[arg(long)]
        point: Option<String>,
        /// Instead of a code ref: `at` is a sheet or decision (S-n, D-n) and this is what it
        /// relies on, an alias (e.g. INV-03) or `area/D-n`.
        #[arg(long)]
        to: Option<String>,
        /// With --to: depends | enforces | contributes.
        #[arg(long, default_value = "depends", requires = "to")]
        role: String,
    },
}

#[derive(Subcommand)]
enum ReqCmd {
    Add {
        #[arg(long)]
        session: String,
        /// story | criterion | functional
        #[arg(long)]
        kind: String,
        /// ticket | developer | agent. Use agent for anything you inferred.
        #[arg(long)]
        origin: String,
        /// The exact words from the ticket this comes from.
        #[arg(long)]
        quote: Option<String>,
        #[arg(long)]
        text: String,
        /// The spec key, e.g. TRM:FR-T07. Unique across the project.
        #[arg(long)]
        key: Option<String>,
        /// With --key: story | ac | fr | platform | design_rule.
        #[arg(long, requires = "key")]
        spec_kind: Option<String>,
        /// With --key: the spec's own words, if --text is not them.
        #[arg(long, requires = "key")]
        spec_text: Option<String>,
        /// With --key: held on something outside this project.
        #[arg(long, requires = "key")]
        held: bool,
    },
    /// Change what a requirement says. The old text and the reason are kept. A spec key
    /// changes only with --ruling, or --cause spec when the spec itself changed.
    Amend {
        #[arg(long)]
        session: String,
        target: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        reason: String,
        /// The ruling (recorded with `ruling add`) that varies it.
        #[arg(long, conflicts_with = "cause")]
        ruling: Option<String>,
        /// `spec`: the spec text itself changed.
        #[arg(long)]
        cause: Option<String>,
    },
    /// Say how an engineering-flavoured spec sentence is read: by intent, not as a design
    /// instruction. Part of what the developer confirms.
    Intent {
        #[arg(long)]
        session: String,
        target: String,
        text: String,
    },
}

#[derive(Subcommand)]
enum ProjectCmd {
    New {
        /// Short name, lowercase with dashes, e.g. `trams`.
        slug: String,
        #[arg(long)]
        title: String,
        /// What the spec is, e.g. "Tram timetable spec, baseline 3 Nov".
        #[arg(long, default_value = "")]
        spec: String,
        #[arg(long, default_value = "")]
        scope: String,
    },
    List,
    /// Areas, keys, rulings, questions, rules, the inbox and the check.
    Show {
        slug: String,
    },
    /// Problems across the project. Exit 3 when there is one, with --strict.
    Check {
        slug: String,
        #[arg(long)]
        strict: bool,
    },
    /// Write the solution document to docs/solution/<slug>/.
    Export {
        slug: String,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Export although the check found what looks like a key or a mail address, for when the
        /// developer says that it may stay. The refusal names the code, which covers only what
        /// it lists: anything found later stops the export again.
        #[arg(long, value_name = "CODE")]
        accept_findings: Option<String>,
    },
}

#[derive(Subcommand)]
enum RulingCmd {
    Add {
        #[arg(long)]
        project: String,
        /// e.g. RUL-97, or SPEC:TRM:FR-S09@2026-11-02.
        reference: String,
        #[arg(long)]
        who: String,
        #[arg(long, default_value = "")]
        date: String,
        /// The words of the ruling.
        #[arg(long, default_value = "")]
        quote: String,
        #[arg(long)]
        url: Option<String>,
        /// Spec keys it decides. Repeat or comma separate.
        #[arg(long = "key", value_delimiter = ',')]
        keys: Vec<String>,
        /// Where it came from, e.g. linear, kb, chat.
        #[arg(long, default_value = "")]
        source: String,
    },
    List {
        #[arg(long)]
        project: String,
    },
}

#[derive(Subcommand)]
enum QuestionCmd {
    Add {
        #[arg(long)]
        project: String,
        /// e.g. QRY-0153 or TQ-D4.
        reference: String,
        #[arg(long)]
        question: String,
        #[arg(long, default_value = "")]
        owner: String,
        /// draft | raised | answered | withdrawn
        #[arg(long, default_value = "raised")]
        state: String,
        #[arg(long)]
        url: Option<String>,
        #[arg(long = "key", value_delimiter = ',')]
        keys: Vec<String>,
    },
    /// Change a question: its owner, state or answer.
    Set {
        #[arg(long)]
        project: String,
        reference: String,
        #[arg(long)]
        question: Option<String>,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        state: Option<String>,
        #[arg(long)]
        answer: Option<String>,
        #[arg(long)]
        answered_by: Option<String>,
        #[arg(long)]
        answered_on: Option<String>,
        /// The ruling the answer became.
        #[arg(long)]
        ruling: Option<String>,
        #[arg(long)]
        url: Option<String>,
        #[arg(long = "key", value_delimiter = ',')]
        keys: Option<Vec<String>>,
    },
    List {
        #[arg(long)]
        project: String,
    },
}

#[derive(Subcommand)]
enum LinearCmd {
    /// Replace areas' links from linear-links.jsonl files, all of them or none. A file with
    /// no links is refused.
    Import {
        #[arg(long)]
        project: String,
        /// A directory of <area>/linear-links.jsonl. Imports every open area that has one.
        #[arg(long, conflicts_with_all = ["area", "file"], required_unless_present = "file")]
        dir: Option<PathBuf>,
        /// One area, with --file.
        #[arg(long, requires = "file")]
        area: Option<String>,
        /// The area's jsonl. `-` reads stdin.
        #[arg(long, requires = "area")]
        file: Option<String>,
    },
    /// Bring ticket states up to date, in two steps. Without --file: prints the
    /// linear-mcp calls an agent makes (read only). With --file: records what they returned.
    Refresh {
        #[arg(long)]
        project: String,
        /// The linear-mcp workspace to name in the calls.
        #[arg(long)]
        workspace: Option<String>,
        /// Where the calls write their results. Defaults to linear/<project> beside the store.
        #[arg(long)]
        out: Option<PathBuf>,
        /// A linear_get_issues result. Repeat for each. Its modified time is the fetch time,
        /// so give the file the call wrote, not a copy.
        #[arg(long = "file", conflicts_with_all = ["workspace", "out"])]
        files: Vec<PathBuf>,
    },
    /// Counts per area, and with --area that area's links and states.
    Show {
        #[arg(long)]
        project: String,
        #[arg(long)]
        area: Option<String>,
    },
}

#[derive(Subcommand)]
enum RuleCmd {
    Add {
        #[arg(long)]
        session: String,
        /// The rule's id across the project, e.g. INV-03.
        #[arg(long)]
        alias: Option<String>,
        /// The rule, one sentence.
        #[arg(long)]
        statement: String,
        /// database | guard | policy | outbox | job | derived
        #[arg(long)]
        layer: String,
        /// How the layer enforces it.
        #[arg(long, default_value = "")]
        mechanism: String,
        /// What goes wrong without it.
        #[arg(long)]
        prevents: Option<String>,
        #[arg(long, default_value = "")]
        context: String,
        /// A layer considered and not used: `Label: summary :: why not`. Repeat.
        #[arg(long)]
        rejected: Vec<String>,
        /// Another rule or decision this relies on (alias or area/D-n). Repeat.
        #[arg(long)]
        depends: Vec<String>,
        /// The item this replaces. One that the developer confirmed stays in force until
        /// they agree.
        #[arg(long)]
        supersedes: Option<String>,
        /// What changes and why, in one to three sentences: needed with --supersedes. The
        /// developer reads it beside the change. It is no part of the item.
        #[arg(long)]
        reason: Option<String>,
        #[command(flatten)]
        links: LinkArgs,
    },
}

#[derive(Args)]
struct LinkArgs {
    /// A requirement this satisfies: `R-1` or `R-1:why`. Repeat. At least one of --req or --illustrates.
    #[arg(long = "req")]
    satisfies: Vec<String>,
    /// A requirement this only gives context for. Repeat.
    #[arg(long)]
    illustrates: Vec<String>,
}

#[derive(Subcommand)]
enum SheetCmd {
    Add {
        #[arg(long)]
        session: String,
        /// architecture | erd | uml | sequence | state | workflow | other
        #[arg(long)]
        kind: String,
        #[arg(long)]
        title: String,
        /// Markdown body. `-` reads stdin.
        #[arg(long)]
        body_file: Option<String>,
        /// Mermaid source, without fences.
        #[arg(long)]
        mermaid_file: Option<String>,
        /// agent | developer
        #[arg(long, default_value = "agent")]
        author: String,
        /// The item this replaces. One that the developer confirmed stays in force until
        /// they agree.
        #[arg(long)]
        supersedes: Option<String>,
        /// What changes and why, in one to three sentences: needed with --supersedes. The
        /// developer reads it beside the change. It is no part of the item.
        #[arg(long)]
        reason: Option<String>,
        /// Show it on this section's page, e.g. backend.
        #[arg(long)]
        section: Option<String>,
        /// Its id across the project, e.g. P-07.
        #[arg(long)]
        alias: Option<String>,
        /// An item this relies on (alias or area/D-n). Repeat.
        #[arg(long)]
        depends: Vec<String>,
        #[command(flatten)]
        links: LinkArgs,
    },
    /// Show a sheet on a section's page. Does not change what was agreed.
    Place {
        #[arg(long)]
        session: String,
        target: String,
        #[arg(long)]
        section: String,
    },
    /// Redraw a sheet. Its revision goes up.
    Revise {
        #[arg(long)]
        session: String,
        target: String,
        /// What changes and why, in one to three sentences. Needed. The developer reads it beside
        /// the change. It is no part of the sheet.
        #[arg(long, default_value = "")]
        reason: String,
        #[arg(long)]
        body_file: Option<String>,
        #[arg(long)]
        mermaid_file: Option<String>,
    },
}

#[derive(Subcommand)]
enum DecisionCmd {
    Add {
        #[arg(long)]
        session: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        context: String,
        /// `Label: summary`
        #[arg(long)]
        chosen: String,
        /// `Label: summary :: why it lost`. Repeat.
        #[arg(long)]
        rejected: Vec<String>,
        /// The item this replaces. One that the developer confirmed stays in force until
        /// they agree.
        #[arg(long)]
        supersedes: Option<String>,
        /// What changes and why, in one to three sentences: needed with --supersedes. The
        /// developer reads it beside the change. It is no part of the item.
        #[arg(long)]
        reason: Option<String>,
        /// The open point this decision settles, e.g. Q-2.
        #[arg(long)]
        resolves: Option<String>,
        /// design (default) | pattern | rule. A rule is easier with `rule add`.
        #[arg(long)]
        kind: Option<String>,
        /// Its id across the project, e.g. D-14 or P-07.
        #[arg(long)]
        alias: Option<String>,
        /// The repository the change lands in.
        #[arg(long)]
        repo: Option<String>,
        /// An item this relies on (alias or area/D-n). Repeat.
        #[arg(long)]
        depends: Vec<String>,
        #[command(flatten)]
        links: LinkArgs,
    },
}

fn read_input(spec: &str) -> Result<String, String> {
    if spec == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .map_err(|e| e.to_string())?;
        Ok(s)
    } else {
        several_macs::may_touch(Path::new(spec))?;
        std::fs::read_to_string(spec).map_err(|e| format!("cannot read {spec}: {e}"))
    }
}

fn read_opt(spec: &Option<String>) -> Result<Option<String>, String> {
    spec.as_deref().map(read_input).transpose()
}

/// `R-3`, `R-3:why`, `TRM:FR-T07:why` or `area/R-2:why`. A spec key holds colons itself,
/// so the reason is what follows the last colon that does not continue the key.
fn parse_link(spec: &str, role: Role) -> NewLink {
    let (requirement, rationale) = drafting_desk_store::project::split_req(spec);
    NewLink {
        requirement,
        role,
        rationale,
    }
}

fn depends(d: &[String]) -> Vec<NewRef> {
    d.iter()
        .map(|t| NewRef {
            to: t.clone(),
            role: "depends".into(),
        })
        .collect()
}

fn links(a: &LinkArgs) -> Vec<NewLink> {
    a.satisfies
        .iter()
        .map(|s| parse_link(s, Role::Satisfies))
        .chain(
            a.illustrates
                .iter()
                .map(|s| parse_link(s, Role::Illustrates)),
        )
        .collect()
}

fn parse_option(spec: &str, rejected: bool) -> Result<NewOption, String> {
    let (main, reason) = match spec.split_once("::") {
        Some((m, r)) => (m, Some(r.trim().to_string())),
        None => (spec, None),
    };
    if rejected && reason.is_none() {
        return Err(format!(
            "rejected option `{spec}` needs the reason it lost: `Label: summary :: reason`"
        ));
    }
    let (label, summary) = match main.split_once(':') {
        Some((l, s)) => (l.trim(), s.trim()),
        None => (main.trim(), ""),
    };
    Ok(NewOption {
        label: label.into(),
        summary: summary.into(),
        rejected_reason: reason,
    })
}

fn parse_options_file(text: &str) -> Result<Vec<PointOption>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("options file: {e}"))?;
    let arr = v
        .as_array()
        .ok_or("options file: expected a JSON array of options")?;
    arr.iter()
        .map(|o| {
            let f = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            Ok(PointOption {
                label: f("label"),
                title: f("title"),
                summary: f("summary"),
                cost: f("cost"),
                undo: f("undo"),
            })
        })
        .collect()
}

/// One message for the agent, with what it is about and what to do next.
fn inbox_item(m: &Message, desk: &Desk) -> Value {
    let point = m
        .reference
        .as_deref()
        .and_then(|r| desk.points.iter().find(|p| p.reference == r));
    let next = match m.kind {
        // Before anything else: nothing that such a Mac sends is a yes.
        _ if m.approval == Some(false) => format!(
            "The developer wrote this on {}, a Mac that may not sign off. It is no approval, whatever it says: do not take it for a yes. Answer with `say` on the same section.",
            m.mac_name.as_deref().unwrap_or("another Mac"),
        ),
        MessageKind::Choice => format!(
            "The developer chose {} on {}. Record it: `decision add --resolves {} --chosen …` with every other option under --rejected and the reason it lost, then `say` what you recorded. The developer confirms it in the dashboard.",
            m.option.as_deref().unwrap_or("?"),
            m.reference.as_deref().unwrap_or("?"),
            m.reference.as_deref().unwrap_or("?"),
        ),
        MessageKind::Reply => match m.verdict {
            Some(Verdict::Accept) => "Accepted: make the change you proposed, then `say` what changed.".into(),
            Some(Verdict::Change) => "Change requested: read the body, revise the proposal, and `say` it again.".into(),
            _ => "Not now: leave it, and do not raise it again unless something changes.".into(),
        },
        _ if m.intent == NOT_WHY => format!(
            "The developer says {d}'s write-up is not why they chose it. Their note is the body. The choice stands: do not reopen it. Write the reasons again as a new decision with the same chosen option, `decision add --supersedes {d} --reason … …` (no --resolves; the point follows {d}), then `say` what you changed. The developer confirms the new one.",
            d = m.reference.as_deref().unwrap_or("?"),
        ),
        _ => "Answer with `say` on the same section, and make any change through the CLI.".into(),
    };
    let mut v = serde_json::to_value(m).unwrap_or_default();
    if let Value::Object(o) = &mut v {
        o.insert("next".into(), json!(next));
        if let Some(p) = point {
            o.insert("point".into(), serde_json::to_value(p).unwrap_or_default());
        }
        if let Some(to) = m.reply_to {
            if let Some(orig) = desk.messages.iter().find(|x| x.id == to) {
                o.insert(
                    "proposal".into(),
                    serde_json::to_value(orig).unwrap_or_default(),
                );
            }
        }
    }
    v
}

/// Every `<dir>/<area>/linear-links.jsonl`, by area name.
fn area_files(dir: &Path) -> Result<Vec<(String, String)>, String> {
    several_macs::may_touch(dir)?;
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut found = Vec::new();
    for e in entries {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        let file = e.path().join("linear-links.jsonl");
        if file.is_file() {
            found.push((
                e.file_name().to_string_lossy().into_owned(),
                file.display().to_string(),
            ));
        }
    }
    if found.is_empty() {
        return Err(format!(
            "{}: no <area>/linear-links.jsonl in it",
            dir.display()
        ));
    }
    found.sort();
    Ok(found)
}

/// The most ids `linear_get_issues` takes in one call.
const ISSUES_PER_CALL: usize = 100;

/// The read-only linear-mcp calls that fetch these tickets, and the command that records them.
fn refresh_plan(
    db: &Path,
    project: &str,
    workspace: Option<&str>,
    out: &Path,
    ids: &[String],
) -> Value {
    let mut calls = Vec::new();
    let mut then = vec![
        "drafting-desk".to_string(),
        "--db".into(),
        db.display().to_string(),
        "linear".into(),
        "refresh".into(),
        "--project".into(),
        project.into(),
    ];
    for (i, batch) in ids.chunks(ISSUES_PER_CALL).enumerate() {
        let path = out
            .join(format!("issues-{}.json", i + 1))
            .display()
            .to_string();
        let mut args = json!({
            "ids": batch, "compact": true, "omitEmails": true,
            "outputPath": path, "overwrite": true,
        });
        if let Some(w) = workspace {
            args["workspace"] = json!(w);
        }
        calls.push(json!({ "tool": "linear_get_issues", "args": args }));
        then.extend(["--file".into(), path]);
    }
    json!({ "tickets": ids.len(), "calls": calls, "then": then })
}

/// A saved `linear_get_issues` result, and when it was fetched: the file's modified time.
fn issues_file(path: &Path) -> Result<(linear::IssuesFile, String), String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    several_macs::may_touch(path)?;
    let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
    let issues = serde_json::from_str(&text).map_err(|e| fail(e.to_string()))?;
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map_err(|e| fail(e.to_string()))?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| fail(e.to_string()))?
        .as_secs();
    Ok((issues, util::format_utc(secs as i64)))
}

/// What an agent hears about a new sheet or decision, also when it waits to replace one.
fn added(p: &Package, r: &str, more: Value) -> Value {
    let mut v = json!({ "ref": r, "status": "proposed" });
    if let (Value::Object(v), Value::Object(more)) = (&mut v, more) {
        v.extend(more);
    }
    let sheets = p.sheets.iter().map(|s| (&s.reference, &s.replaces));
    let decisions = p.decisions.iter().map(|d| (&d.reference, &d.replaces));
    let replaces = sheets.chain(decisions).find(|(x, _)| *x == r);
    if let Some((_, Some(old))) = replaces {
        let old = &old.reference;
        v["waits_to_replace"] = json!(old);
        v["note"] = json!(format!(
            "The developer confirmed {old}. It stays in force until they confirm {r}."
        ));
    }
    v
}

/// What a command says when its edit was asked for instead of made.
fn edit_waits(target: &str) -> Value {
    json!({
        "waits": target,
        "note": format!("The developer confirmed {target}. It stays as it is until they agree to your edit."),
    })
}

/// Run an edit. `None`: it did not count at once, and the answer that says so is printed.
fn edit<T>(
    store: &mut Store,
    session: &str,
    target: &str,
    write: impl FnOnce(&mut Store) -> drafting_desk_store::Result<T>,
) -> Result<Option<T>, Fail> {
    match store.edit(session, target, write)? {
        Edited::Made(done) => return Ok(Some(done)),
        Edited::Waits => print(edit_waits(target)),
        Edited::Dropped => print(json!({
            "ref": target,
            "waits": null,
            "note": format!("{target} says this already, as the developer confirmed it. Your earlier edit is dropped, and they are not asked about it any more."),
        })),
    }
    Ok(None)
}

/// Who wrote what, beside a record. Left out where no Mac was ever joined.
fn with_writers<T: serde::Serialize>(mut v: Value, writers: T) -> Value {
    let writers = serde_json::to_value(writers).unwrap_or_default();
    if writers.as_object().is_some_and(|w| !w.is_empty()) {
        v["writers"] = writers;
    }
    v
}

fn print(v: Value) {
    println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
}

enum Fail {
    Message(String),
    Exit(u8),
    /// A message, and an exit code that says what kind of failure it is.
    Coded(u8, String),
}

/// `serve --from-app`: the start line or a listener is wrong. The app does not try again.
const EX_USAGE: u8 = 64;
/// An update is running, and this command could not wait any longer.
const EX_TEMPFAIL: u8 = 75;
/// `serve --from-app`: the store is refused. The app does not try again.
const EX_CONFIG: u8 = 78;
/// `inbox --wait`: the agent that started it has ended. No message was taken.
const EX_NOBODY_WAITS: u8 = 79;

/// How long the output of `inbox` may wait for its reader. The store is held meanwhile.
const READ_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

/// Write an answer whole, or fail. Never waits longer than [`READ_WITHIN`] for a reader.
fn hand_out(v: &Value) -> std::io::Result<()> {
    use std::io::Write as _;
    let until = std::time::Instant::now() + READ_WITHIN;
    let text = serde_json::to_string_pretty(v)? + "\n";
    let mut out = std::io::stdout().lock();
    // A pipe that is ready takes this much at once. More could wait for ever.
    for part in text.as_bytes().chunks(512) {
        loop {
            let left = until.saturating_duration_since(std::time::Instant::now());
            let mut ready = libc::pollfd {
                fd: 1,
                events: libc::POLLOUT,
                revents: 0,
            };
            // SAFETY: one entry, as the count says.
            match unsafe { libc::poll(&mut ready, 1, left.as_millis() as i32) } {
                0 => return Err(std::io::Error::other("nobody reads it")),
                // SIGTERM is caught where Macs are joined, and says nothing about the reader.
                -1 if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted => {
                }
                _ => break,
            }
        }
        out.write_all(part)?;
        out.flush()?;
    }
    Ok(())
}

/// One look of `inbox`. Whether it said something and is done, or still waits. What it says is
/// written before the messages count as read. `starter` is the agent that waits for it, if one is known.
fn look(
    store: &mut Store,
    session: &str,
    wait: bool,
    starter: Option<&starter::Starter>,
    timed_out: bool,
) -> Result<bool, StoreError> {
    let still_wanted = || match starter.is_some_and(|s| s.gone()) {
        true => Err(StoreError::NobodyWaits),
        false => Ok(()),
    };
    still_wanted()?;
    store.unchanged()?;
    // Closed: say so at once, with whatever was still unread, and stop waiting.
    let closed = store.session(session)?.closed;
    if wait && closed.is_none() {
        store.heard_listening(session)?;
    }
    store.hand_out(session, |store, new| {
        if closed.is_none() && new.is_empty() && wait && !timed_out {
            return Ok(false);
        }
        // Again, because getting hold of the store can take a while.
        still_wanted()?;
        let desk = store.desk(session)?;
        let items: Vec<Value> = new.iter().map(|m| inbox_item(m, &desk)).collect();
        let said = match closed {
            Some(c) => json!({
                "session": session,
                "closed": c,
                "messages": items,
                "timed_out": false,
                "next": "The developer closed this session. It is read-only: stop listening, and make no more changes unless they reopen it.",
            }),
            None => json!({
                "session": session,
                "messages": items,
                "timed_out": wait && new.is_empty(),
            }),
        };
        hand_out(&said).map_err(|e| {
            StoreError::Invalid(format!(
                "The answer could not be written ({e}). What was unread stays unread."
            ))
        })?;
        // Whoever asked may have been killed while this was written, and a file takes everything.
        still_wanted()?;
        Ok(true)
    })
}

impl From<StoreError> for Fail {
    fn from(e: StoreError) -> Self {
        Fail::Message(e.to_string())
    }
}

impl From<String> for Fail {
    fn from(e: String) -> Self {
        Fail::Message(e)
    }
}

/// How long `inbox --wait` sleeps between two looks.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(750);

/// The commands that only read a session, and so still run when it is closed. Anything
/// not here (or in [`SESSIONLESS`]) is a write, and is refused on a closed session: fail
/// closed, so a command added later is refused by default until someone lists it here.
/// `inbox` marks messages read, but an agent must still hear that the session closed.
const READS: &[&str] = &[
    "session show",
    "session desk",
    "section list",
    "point list",
    "inbox",
    "coverage",
];

/// The commands that name no session, so there is nothing closed to refuse.
/// Project commands name a project, not a session; a project is never closed.
const SESSIONLESS: &[&str] = &[
    "session new",
    "session list",
    "verify",
    "mcp",
    "serve",
    "project new",
    "project list",
    "project show",
    "project check",
    "project export",
    "ruling add",
    "ruling list",
    "question add",
    "question set",
    "question list",
    "linear import",
    "linear refresh",
    "linear show",
];

/// What a command may do, worked out from the command line before it runs.
#[derive(Debug, PartialEq, Eq)]
enum Access {
    /// Needs no session, or only reads one.
    Free,
    /// Writes to this session: refused if it is closed.
    Write(String),
}

/// The subcommand path, e.g. "section set", and the deepest matches.
fn command_path(m: &ArgMatches) -> (String, &ArgMatches) {
    let mut path = Vec::new();
    let mut leaf = m;
    while let Some((name, sub)) = leaf.subcommand() {
        path.push(name.to_string());
        leaf = sub;
    }
    (path.join(" "), leaf)
}

fn access(m: &ArgMatches) -> Result<Access, String> {
    let (path, leaf) = command_path(m);
    if READS.contains(&path.as_str()) || SESSIONLESS.contains(&path.as_str()) {
        return Ok(Access::Free);
    }
    // Every write names its session as --session (or a bare slug). One that names none
    // cannot be checked, so it does not run.
    for id in ["session", "slug"] {
        if let Ok(Some(slug)) = leaf.try_get_one::<String>(id) {
            return Ok(Access::Write(slug.clone()));
        }
    }
    Err(format!(
        "`{path}` names no session, so it cannot be checked against a closed one"
    ))
}

fn run(
    cli: Cli,
    access: Access,
    lock: Option<lock::Lock>,
    millryte: &Millryte,
) -> Result<(), Fail> {
    match cli.cmd {
        Cmd::Serve { from_app: true, .. } => return serve_from_app(cli.db, millryte),
        Cmd::Serve {
            port,
            hostname,
            no_open,
            developer,
            ..
        } => {
            if millryte.on_another_mac() {
                return Err(Fail::Message(
                    "`serve` cannot be run from another Mac. Your own Mac has the page.".into(),
                ));
            }
            return serve(
                millryte,
                store_path::choose(cli.db)?,
                port,
                hostname,
                no_open,
                developer,
            );
        }
        Cmd::Mcp => return Ok(mcp::run(cli.db)?),
        Cmd::Verify { dir } => {
            let report = verify(&dir)?;
            let ok = report.ok;
            print(serde_json::to_value(&report).unwrap_or_default());
            return if ok { Ok(()) } else { Err(Fail::Exit(4)) };
        }
        _ => {}
    }
    if let Cmd::Linear(LinearCmd::Refresh { files, out, .. }) = &cli.cmd {
        // It would make a folder here and print this Mac's paths, for an agent on another one.
        if millryte.on_another_mac() && (files.is_empty() || out.is_some()) {
            return Err(Fail::Message("From another Mac, `linear refresh` needs --file, and takes no --out. `linear show --area` names the tickets: get them there, then record them with `linear refresh --file`.".into()));
        }
    }
    // Before the store: on a Mac that is joined to another one, none may be opened or made.
    let mut who = millryte.who()?;
    let db = store_path::choose(cli.db)?;
    let mut store = Store::open(&db)?;
    store.work_for(who.as_ref(), false)?;
    if let Access::Write(slug) = &access {
        store.ensure_open(slug)?;
    }
    match cli.cmd {
        Cmd::Session(SessionCmd::New {
            title,
            ticket,
            source_file,
            source_text,
            tier,
            project,
            area,
            hold,
        }) => {
            let text = match (read_opt(&source_file)?, source_text) {
                (Some(t), _) | (None, Some(t)) => t,
                (None, None) => String::new(),
            };
            let s = store.create_session(NewSession {
                title,
                source_kind: if ticket.is_some() {
                    SourceKind::Ticket
                } else {
                    SourceKind::Idea
                },
                source_ref: ticket,
                source_text: text,
                tier: tier.parse()?,
                area: match (project, area) {
                    (Some(project), Some(area)) => Some(NewArea {
                        project,
                        area,
                        hold_reason: hold,
                    }),
                    _ => None,
                },
            })?;
            print(serde_json::to_value(s).unwrap_or_default());
        }
        Cmd::Session(SessionCmd::List) => {
            print(json!({ "sessions": store.list_sessions()? }));
        }
        Cmd::Session(SessionCmd::Show { slug }) => {
            let v = serde_json::to_value(store.package(&slug)?).unwrap_or_default();
            print(with_writers(v, store.writers(&slug)?));
        }
        Cmd::Session(SessionCmd::Desk { slug }) => {
            let v = serde_json::to_value(store.desk(&slug)?).unwrap_or_default();
            print(with_writers(v, store.writers(&slug)?));
        }
        Cmd::Session(SessionCmd::Set { session, pr }) => {
            let s = store.set_pr(&session, &pr)?;
            print(json!({ "session": s.slug, "pr_url": s.pr_url }));
        }
        Cmd::Session(SessionCmd::SuggestClose {
            session,
            outcome,
            reason,
        }) => {
            let id = store.suggest_close(&session, outcome.parse()?, &reason)?;
            print(json!({
                "id": id,
                "suggested": outcome,
                "next": "The developer closes it in the dashboard, or not. Until then, carry on as usual.",
            }));
        }
        Cmd::Section(SectionCmd::Set {
            session,
            key,
            template,
            heading,
            intro,
            summary,
            hide,
            show,
        }) => {
            let v = store.set_section(
                &session,
                &key,
                SectionUpdate {
                    hidden: if hide {
                        Some(true)
                    } else if show {
                        Some(false)
                    } else {
                        None
                    },
                    template,
                    heading,
                    intro,
                    summary,
                },
            )?;
            print(serde_json::to_value(v).unwrap_or_default());
        }
        Cmd::Section(SectionCmd::List { session }) => {
            print(json!({ "sections": store.desk(&session)?.sections }));
        }
        Cmd::Point(PointCmd::Add {
            session,
            section,
            label,
            scope,
            title,
            question,
            context,
            options,
            options_file,
            requirements,
        }) => {
            let mut opts: Vec<PointOption> = match &options_file {
                Some(f) => parse_options_file(&read_input(f)?)?,
                None => Vec::new(),
            };
            for o in &options {
                let (label, title) = o
                    .split_once(':')
                    .ok_or_else(|| format!("option `{o}` needs a label: `A: title`"))?;
                opts.push(PointOption {
                    label: label.trim().into(),
                    title: title.trim().into(),
                    summary: String::new(),
                    cost: String::new(),
                    undo: String::new(),
                });
            }
            let r = store.add_point(
                &session,
                NewPoint {
                    label,
                    kind: if scope {
                        PointKind::Scope
                    } else {
                        PointKind::Question
                    },
                    section,
                    title,
                    question,
                    context,
                    options: opts,
                    requirements,
                },
            )?;
            print(json!({ "ref": r, "state": "open" }));
        }
        Cmd::Point(PointCmd::Heard {
            session,
            point,
            option,
            said,
        }) => {
            let heard = store.hear(&session, &point, &option, &said)?;
            print(
                json!({ "point": point, "heard": heard, "waits_for": "the developer's yes or no on the desk" }),
            );
        }
        Cmd::Point(PointCmd::List { session }) => {
            print(json!({ "points": store.desk(&session)?.points }));
        }
        Cmd::Entry(EntryCmd::Add {
            session,
            section,
            kind,
            text,
            detail,
            tag,
            point,
        }) => {
            let r = store.add_entry(
                &session,
                NewEntry {
                    section,
                    kind,
                    text,
                    detail,
                    tag,
                    point,
                },
            )?;
            print(json!({ "ref": r }));
        }
        Cmd::Entry(EntryCmd::Set {
            session,
            target,
            text,
            detail,
            tag,
        }) => {
            store.set_entry(&session, &target, EntryUpdate { text, detail, tag })?;
            print(json!({ "ref": target }));
        }
        Cmd::Figure(FigureCmd::Add {
            session,
            section,
            png,
            title,
            caption,
            tag,
            point,
        }) => {
            several_macs::may_touch(&png)?;
            let bytes =
                std::fs::read(&png).map_err(|e| format!("cannot read {}: {e}", png.display()))?;
            let r = store.add_figure(
                &session,
                NewFigure {
                    section,
                    title,
                    caption,
                    tag,
                    png: bytes,
                    point,
                },
            )?;
            print(json!({ "ref": r }));
        }
        Cmd::Figure(FigureCmd::Set {
            session,
            target,
            caption,
            tag,
            point,
        }) => {
            if caption.is_some() || tag.is_some() {
                store.set_figure(&session, &target, caption, tag)?;
            }
            if let Some(p) = point {
                store.set_figure_point(&session, &target, &p)?;
            }
            print(json!({ "ref": target }));
        }
        Cmd::Say {
            session,
            section,
            reference,
            proposal,
            touches,
            label,
            body_file,
            body,
        } => {
            let body = match (read_opt(&body_file)?, body) {
                (Some(b), _) | (None, Some(b)) => b,
                (None, None) => String::new(),
            };
            let id = store.agent_says(
                &session,
                AgentMessage {
                    section,
                    reference,
                    body,
                    proposal: proposal.map(|title| Proposal { title, touches }),
                    label,
                },
            )?;
            print(json!({ "id": id }));
        }
        Cmd::CodeRef(RefCmd::Add {
            session,
            section,
            at,
            note,
            point,
            to,
            role,
        }) => match to {
            Some(to) => {
                let add = |s: &mut Store| s.add_ref(&session, &at, &to, &role);
                if edit(&mut store, &session, &at, add)?.is_some() {
                    print(json!({ "from": at, "to": to, "role": role }));
                }
            }
            None => {
                let r = store.add_code_ref(&session, &section, &at, &note, point)?;
                print(json!({ "ref": r }));
            }
        },
        Cmd::Activity {
            session,
            section,
            item,
            clear,
            text,
        } => {
            if clear {
                store.clear_activity(&session)?;
            } else {
                store.set_activity(
                    &session,
                    drafting_desk_store::NewActivity {
                        text: text.unwrap_or_default(),
                        section,
                        reference: item,
                    },
                )?;
            }
            let a = store.desk(&session)?.activity;
            print(json!({ "state": a.state, "on": a.on }));
        }
        Cmd::Inbox {
            session,
            wait,
            timeout,
        } => {
            let started = std::time::Instant::now();
            // Only where Millryte joins Macs: then the page says who listens, and stops saying so
            // when this ends. Otherwise the signal ends this program at once, as it always did.
            let ends = wait && who.is_some();
            if ends {
                several_macs::catch_sigterm();
            }
            let starter = wait.then(starter::Starter::find).flatten();
            let updated = || {
                print(json!({
                    "session": session,
                    "messages": [],
                    "timed_out": false,
                    "updated": true,
                    "next": "updated, start me again",
                }))
            };
            loop {
                let timed_out = timeout > 0 && started.elapsed().as_secs() >= timeout;
                let looked = look(&mut store, &session, wait, starter.as_ref(), timed_out);
                // It listens no more. Should this fail, the page stops saying so by itself.
                if ends && !matches!(looked, Ok(false) | Err(StoreError::Upgraded)) {
                    let _ = store.stop_listening();
                }
                match looked {
                    // Nothing was given out again yet. An end with 0 would tell Millryte that it was.
                    Err(StoreError::Upgraded)
                        if who.as_ref().is_some_and(|w| !w.lost.is_empty()) =>
                    {
                        return Err(Fail::Coded(EX_TEMPFAIL, StoreError::Upgraded.to_string()));
                    }
                    // A newer version upgraded the store while this one waited. A slow upgrade can
                    // land between any two steps of a look.
                    Err(StoreError::Upgraded) => {
                        updated();
                        break;
                    }
                    Err(e @ StoreError::NobodyWaits) => {
                        return Err(Fail::Coded(EX_NOBODY_WAITS, e.to_string()))
                    }
                    Err(e) => return Err(e.into()),
                    Ok(true) => break,
                    Ok(false) => {}
                }
                if let Some(w) = &mut who {
                    w.lost.clear();
                }
                let Some(lock) = &lock else {
                    if several_macs::told_to_stop(LOOK_AGAIN) {
                        let _ = store.stop_listening();
                        return Err(Fail::Exit(several_macs::ENDED));
                    }
                    // The records may have moved to another Mac meanwhile.
                    millryte.who()?;
                    continue;
                };
                // Between two looks an update may have the store: close it, then let go.
                drop(store);
                lock.let_go();
                let mut stop = several_macs::told_to_stop(LOOK_AGAIN);
                let changed = loop {
                    match lock.again() {
                        lock::Now::Wait => {}
                        lock::Now::Updated => break true,
                        // Asked before the store is opened, which would upgrade an older one.
                        lock::Now::Go => {
                            let found = schema::version_at(&db);
                            break matches!(found, Ok(v) if v != Some(schema::SCHEMA_VERSION));
                        }
                    }
                    if timeout > 0 && started.elapsed().as_secs() >= timeout {
                        return Err(Fail::Coded(
                            EX_TEMPFAIL,
                            "an update is running, try again in a minute".into(),
                        ));
                    }
                    // An update has the store: then the page stops saying "listening" by itself.
                    if stop || several_macs::told_to_stop(lock::RETRY) {
                        return Err(Fail::Exit(several_macs::ENDED));
                    }
                };
                if changed {
                    updated();
                    break;
                }
                millryte.who()?;
                store = Store::open(&db)?;
                store.work_for(who.as_ref(), false)?;
                stop = stop || several_macs::told_to_stop(std::time::Duration::ZERO);
                if stop {
                    let _ = store.stop_listening();
                    return Err(Fail::Exit(several_macs::ENDED));
                }
            }
        }
        Cmd::Requirement(ReqCmd::Add {
            session,
            kind,
            origin,
            quote,
            text,
            key,
            spec_kind,
            spec_text,
            held,
        }) => {
            let spec = key.clone().map(|key| NewSpec {
                key,
                spec_kind: spec_kind.unwrap_or_default(),
                spec_text,
                held,
            });
            let r = store.add_requirement(
                &session,
                NewRequirement {
                    kind: kind.parse()?,
                    origin: origin.parse()?,
                    source_quote: quote,
                    text,
                    spec,
                },
            )?;
            print(json!({ "ref": r, "key": key, "status": "proposed" }));
        }
        Cmd::Requirement(ReqCmd::Intent {
            session,
            target,
            text,
        }) => {
            let set = |s: &mut Store| s.set_intent(&session, &target, &text);
            if edit(&mut store, &session, &target, set)?.is_none() {
                return Ok(());
            }
            print(json!({ "ref": target, "intent": text }));
        }
        Cmd::Requirement(ReqCmd::Amend {
            session,
            target,
            text,
            reason,
            ruling,
            cause,
        }) => {
            let cause = match (ruling, cause.as_deref()) {
                (Some(r), _) => AmendCause::Ruling(r),
                (None, Some("spec")) => AmendCause::Spec,
                (None, None | Some("developer")) => AmendCause::Developer,
                (None, Some(other)) => {
                    return Err(Fail::Message(format!(
                        "--cause `{other}`: use spec, or give --ruling"
                    )))
                }
            };
            let amend =
                |s: &mut Store| s.amend_requirement_as(&session, &target, &text, &reason, cause);
            let Some(rev) = edit(&mut store, &session, &target, amend)? else {
                return Ok(());
            };
            let pkg = store.package(&session)?;
            // The target may be a key; links show local requirements by R-n.
            let target_ref = pkg
                .requirements
                .iter()
                .find(|r| r.key.as_deref() == Some(target.as_str()))
                .map(|r| r.reference.clone())
                .unwrap_or_else(|| target.clone());
            let affected: Vec<&str> = pkg
                .sheets
                .iter()
                .filter(|s| {
                    s.status == Status::NeedsReconfirm
                        && s.links.iter().any(|l| l.requirement == target_ref)
                })
                .map(|s| s.reference.as_str())
                .chain(
                    pkg.decisions
                        .iter()
                        .filter(|d| {
                            d.status == Status::NeedsReconfirm
                                && d.links.iter().any(|l| l.requirement == target_ref)
                        })
                        .map(|d| d.reference.as_str()),
                )
                .collect();
            print(json!({ "ref": target, "revision": rev, "needs_reconfirm": affected }));
        }
        Cmd::Sheet(SheetCmd::Add {
            session,
            kind,
            title,
            body_file,
            mermaid_file,
            author,
            supersedes,
            reason,
            section,
            alias,
            depends: deps,
            links: l,
        }) => {
            if let Some(sec) = &section {
                if !is_section(sec) {
                    return Err(Fail::Message(format!("`{sec}` is not a section")));
                }
            }
            let r = store.add_sheet(
                &session,
                NewSheet {
                    kind: kind.parse()?,
                    title,
                    body: read_opt(&body_file)?.unwrap_or_default(),
                    mermaid: read_opt(&mermaid_file)?.unwrap_or_default(),
                    author: author.parse()?,
                    links: links(&l),
                    supersedes: Replacing::given(supersedes, reason)?,
                    alias,
                    refs: depends(&deps),
                },
            )?;
            if let Some(sec) = &section {
                store.set_sheet_section(&session, &r, sec)?;
            }
            print(added(&store.package(&session)?, &r, json!({})));
        }
        Cmd::Sheet(SheetCmd::Place {
            session,
            target,
            section,
        }) => {
            store.set_sheet_section(&session, &target, &section)?;
            print(json!({ "ref": target, "section": section }));
        }
        Cmd::Sheet(SheetCmd::Revise {
            session,
            target,
            reason,
            body_file,
            mermaid_file,
        }) => {
            let (body, mermaid) = (read_opt(&body_file)?, read_opt(&mermaid_file)?);
            let revise = |s: &mut Store| s.revise_sheet(&session, &target, body, mermaid, &reason);
            let Some(rev) = edit(&mut store, &session, &target, revise)? else {
                return Ok(());
            };
            print(json!({ "ref": target, "revision": rev }));
        }
        Cmd::Decision(DecisionCmd::Add {
            session,
            title,
            context,
            chosen,
            rejected,
            supersedes,
            reason,
            resolves,
            kind,
            alias,
            repo,
            depends: deps,
            links: l,
        }) => {
            let rejected = rejected
                .iter()
                .map(|r| parse_option(r, true))
                .collect::<Result<Vec<_>, _>>()?;
            let r = store.decide(
                &session,
                NewDecision {
                    title,
                    context,
                    chosen: parse_option(&chosen, false)?,
                    rejected,
                    links: links(&l),
                    supersedes: Replacing::given(supersedes, reason)?,
                    meta: DecisionMeta {
                        kind,
                        alias,
                        repo,
                        ..Default::default()
                    },
                    refs: depends(&deps),
                },
                resolves.as_deref(),
            )?;
            print(added(
                &store.package(&session)?,
                &r,
                json!({ "resolves": resolves }),
            ));
        }
        Cmd::Link {
            session,
            target,
            requirement,
            illustrates,
        } => {
            let role = if illustrates {
                Role::Illustrates
            } else {
                Role::Satisfies
            };
            let link = parse_link(&requirement, role);
            let add = |s: &mut Store| s.add_link(&session, &target, link);
            if edit(&mut store, &session, &target, add)?.is_none() {
                return Ok(());
            }
            print(json!({ "linked": target, "requirement": requirement, "role": role }));
        }
        Cmd::Withdraw {
            session,
            target,
            reason,
        } => {
            if target.trim().starts_with(['Q', 'q', 'E', 'e', 'F', 'f']) {
                if !store.withdraw_desk_item(&session, &target, &reason)? {
                    print(json!({
                        "waits": target,
                        "note": format!("The developer has answered {target}, so it stays until they agree. They are asked on the desk."),
                    }));
                    return Ok(());
                }
            } else if !store.withdraw(&session, &target, &reason)? {
                print(json!({
                    "waits": target,
                    "note": format!("The developer confirmed {target}. It stays in force until they agree to withdraw it."),
                }));
                return Ok(());
            }
            let mut done = json!({ "withdrawn": target });
            if target.trim().starts_with(['D', 'd']) {
                let open = store.questions_opened_by(&session, &target)?;
                if !open.is_empty() {
                    done["open_again"] = json!(open);
                }
            }
            print(done);
        }
        Cmd::Coverage { session, strict } => {
            let c = store.coverage(&session)?;
            let gaps = !c.gaps.is_empty();
            print(serde_json::to_value(&c).unwrap_or_default());
            if strict && gaps {
                return Err(Fail::Exit(3));
            }
        }
        Cmd::Export {
            session,
            repo,
            with_source,
            accept_findings,
        } => {
            let pkg = store.package(&session)?;
            let call = several_macs::from_another_mac();
            let to = export_to(&repo, By::Command, call.as_ref())?;
            let options = ExportOptions {
                with_source,
                accept_findings,
                follow_links: matches!(to, To::Named(_)),
            };
            let report = match to {
                To::Named(repo) => export_with(&pkg, &repo, options)?,
                To::Opened(repo) => export_into(&pkg, &repo, options)?,
            };
            store.mark_exported(&session)?;
            // Open points are not part of the package. Export reports them rather than
            // refusing, so the developer sees what was still undecided when it shipped.
            let open: Vec<String> = store
                .desk(&session)?
                .points
                .iter()
                .filter(|p| matches!(p.state, PointState::Open | PointState::Answered))
                .map(|p| p.reference.clone())
                .collect();
            let mut v = serde_json::to_value(&report).unwrap_or_default();
            if let Value::Object(o) = &mut v {
                o.insert("open_points".into(), json!(open));
            }
            print(v);
        }
        Cmd::Rule(RuleCmd::Add {
            session,
            alias,
            statement,
            layer,
            mechanism,
            prevents,
            context,
            rejected,
            depends: deps,
            supersedes,
            reason,
            links: l,
        }) => {
            let rejected = rejected
                .iter()
                .map(|r| parse_option(r, true))
                .collect::<Result<Vec<_>, _>>()?;
            let r = store.add_decision(
                &session,
                NewDecision {
                    title: statement,
                    context,
                    chosen: NewOption {
                        label: layer.clone(),
                        summary: mechanism.clone(),
                        rejected_reason: None,
                    },
                    rejected,
                    links: links(&l),
                    supersedes: Replacing::given(supersedes, reason)?,
                    meta: DecisionMeta {
                        kind: Some("rule".into()),
                        alias: alias.clone(),
                        layer: Some(layer),
                        mechanism: Some(mechanism),
                        prevents,
                        repo: None,
                    },
                    refs: depends(&deps),
                },
            )?;
            print(added(
                &store.package(&session)?,
                &r,
                json!({ "alias": alias, "kind": "rule" }),
            ));
        }
        Cmd::Import { session, file } => {
            let text = read_input(&file)?;
            let items: project::ImportFile =
                serde_json::from_str(&text).map_err(|e| format!("{file}: {e}"))?;
            let report = store.import(&session, items)?;
            print(serde_json::to_value(&report).unwrap_or_default());
        }
        Cmd::Project(ProjectCmd::New {
            slug,
            title,
            spec,
            scope,
        }) => {
            let p = store.create_project(&slug, &title, &spec, &scope)?;
            print(serde_json::to_value(p).unwrap_or_default());
        }
        Cmd::Project(ProjectCmd::List) => {
            print(json!({ "projects": store.list_projects()? }));
        }
        Cmd::Project(ProjectCmd::Show { slug }) => {
            let v = serde_json::to_value(store.project_view(&slug)?).unwrap_or_default();
            print(with_writers(v, store.project_writers(&slug)?));
        }
        Cmd::Project(ProjectCmd::Check { slug, strict }) => {
            let c = store.project_check(&slug)?;
            let ok = c.ok;
            print(serde_json::to_value(&c).unwrap_or_default());
            if strict && !ok {
                return Err(Fail::Exit(3));
            }
        }
        Cmd::Project(ProjectCmd::Export {
            slug,
            repo,
            accept_findings,
        }) => {
            let call = several_macs::from_another_mac();
            let findings = accept_findings.as_deref();
            let r = match export_to(&repo, By::Command, call.as_ref())? {
                To::Named(repo) => store.export_project(&slug, &repo, findings)?,
                To::Opened(repo) => store.export_project_into(&slug, &repo, findings)?,
            };
            print(serde_json::to_value(&r).unwrap_or_default());
        }
        Cmd::Ruling(RulingCmd::Add {
            project,
            reference,
            who,
            date,
            quote,
            url,
            keys,
            source,
        }) => {
            let r = store.add_ruling(
                &project,
                project::Ruling {
                    reference,
                    who,
                    decided_on: date,
                    quote,
                    url,
                    keys,
                    source,
                },
            )?;
            print(serde_json::to_value(r).unwrap_or_default());
        }
        Cmd::Ruling(RulingCmd::List { project }) => {
            print(json!({ "rulings": store.rulings(&project)? }));
        }
        Cmd::Question(QuestionCmd::Add {
            project,
            reference,
            question,
            owner,
            state,
            url,
            keys,
        }) => {
            let q = store.add_question(
                &project,
                project::Question {
                    reference,
                    question,
                    owner,
                    state,
                    answer: None,
                    answered_by: None,
                    answered_on: None,
                    ruling: None,
                    url,
                    keys,
                },
            )?;
            print(serde_json::to_value(q).unwrap_or_default());
        }
        Cmd::Question(QuestionCmd::Set {
            project,
            reference,
            question,
            owner,
            state,
            answer,
            answered_by,
            answered_on,
            ruling,
            url,
            keys,
        }) => {
            let q = store.set_question(
                &project,
                &reference,
                project::QuestionUpdate {
                    question,
                    owner,
                    state,
                    answer,
                    answered_by,
                    answered_on,
                    ruling,
                    url,
                    keys,
                },
            )?;
            print(serde_json::to_value(q).unwrap_or_default());
        }
        Cmd::Question(QuestionCmd::List { project }) => {
            print(json!({ "questions": store.questions(&project)? }));
        }
        Cmd::Linear(LinearCmd::Import {
            project,
            dir,
            area,
            file,
        }) => {
            let mut skipped = Vec::new();
            let sources = match (dir, area, file) {
                (Some(dir), _, _) => {
                    // A finished area must not stop the rest; naming one with --area refuses.
                    let closed = store.closed_areas(&project)?;
                    let (done, open): (Vec<_>, Vec<_>) = area_files(&dir)?
                        .into_iter()
                        .partition(|(area, _)| closed.contains(area));
                    skipped.extend(done.into_iter().map(|(area, _)| area));
                    open
                }
                (None, Some(area), Some(file)) => vec![(area, file)],
                _ => return Err(Fail::Message("pass --dir, or --area with --file".into())),
            };
            let mut areas = Vec::new();
            for (area, file) in sources {
                let lines =
                    linear::parse_links(&read_input(&file)?).map_err(|e| format!("{file}: {e}"))?;
                areas.push((area, lines));
            }
            let done = store.import_linear_links(&project, &areas)?;
            print(json!({
                "links": done.iter().map(|a| a.links).sum::<usize>(),
                "gaps": done.iter().map(|a| a.gaps).sum::<usize>(),
                "tickets": store.linear_issue_ids(&project)?.len(),
                "areas": done,
                "skipped_closed": skipped,
            }));
        }
        Cmd::Linear(LinearCmd::Refresh {
            project,
            workspace,
            out,
            files,
        }) => {
            if files.is_empty() {
                let ids = store.linear_issue_ids(&project)?;
                let out = out.unwrap_or_else(|| {
                    db.parent()
                        .unwrap_or(Path::new("."))
                        .join("linear")
                        .join(&project)
                });
                // linear-mcp wants an absolute path in a directory that exists.
                std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
                let out = out
                    .canonicalize()
                    .map_err(|e| format!("{}: {e}", out.display()))?;
                // The printed command is run from anywhere.
                let db = db.canonicalize().unwrap_or(db);
                print(refresh_plan(
                    &db,
                    &project,
                    workspace.as_deref(),
                    &out,
                    &ids,
                ));
            } else {
                // Read every file before recording any, so a bad one changes nothing.
                let mut read = Vec::new();
                for f in &files {
                    read.push(issues_file(f)?);
                }
                let mut reports = Vec::new();
                for (f, (issues, at)) in files.iter().zip(&read) {
                    let r = store.store_linear_tickets(&project, issues, at)?;
                    reports.push(json!({
                        "file": f, "fetched_at": at, "stored": r.stored, "older": r.older,
                        "unlinked": r.unlinked, "unresolved": r.unresolved,
                    }));
                    if reports.len() == files.len() {
                        print(json!({ "files": reports, "without_state": r.without_state }));
                    }
                }
            }
        }
        Cmd::Linear(LinearCmd::Show { project, area }) => {
            let m = store.linear_mirror(&project, area.as_deref())?;
            print(serde_json::to_value(m).unwrap_or_default());
        }
        Cmd::Mcp | Cmd::Serve { .. } | Cmd::Verify { .. } => unreachable!(),
    }
    Ok(())
}

fn developer_name() -> String {
    std::env::var("USER").unwrap_or_else(|_| "developer".into())
}

/// The dashboard as the Millryte app runs it. Never prints a link or opens a browser.
fn serve_from_app(db: Option<PathBuf>, millryte: &Millryte) -> Result<(), Fail> {
    use drafting_desk_server::app;
    // First, before any thread is started or file opened.
    let Some(started) = app::start().map_err(|e| Fail::Coded(EX_USAGE, e))? else {
        return Ok(());
    };
    millryte.who()?;
    let db = store_path::choose(db).map_err(|e| Fail::Coded(EX_CONFIG, e))?;
    app::serve(started, db, developer_name(), millryte.file.clone()).map_err(|e| match e {
        app::Failed::NotHere(why) => Fail::Coded(EX_CONFIG, why),
        app::Failed::Store(e @ StoreError::Newer { .. }) => Fail::Coded(EX_CONFIG, e.to_string()),
        app::Failed::Store(e) => e.into(),
        app::Failed::Io(e) => Fail::Message(format!("cannot serve: {e}")),
    })
}

fn serve(
    millryte: &Millryte,
    db: PathBuf,
    port: u16,
    hostname: Option<String>,
    no_open: bool,
    developer: Option<String>,
) -> Result<(), Fail> {
    if let (true, Some(name)) = (util::safe_mode(), &hostname) {
        drafting_desk_server::app::copy_hostname(name)?;
    }
    millryte.who()?;
    // Make sure the store opens before claiming to be up.
    Store::open(&db)?;
    let token = match drafting_desk_server::e2e_token() {
        Some(t) => t,
        None => drafting_desk_server::new_token().map_err(|e| e.to_string())?,
    };
    let developer = developer.unwrap_or_else(developer_name);
    let interactive = std::io::stdout().is_terminal();
    let token_for_link = token.clone();
    let cfg = drafting_desk_server::Config {
        db,
        port,
        hostname: hostname.clone(),
        token,
        developer,
        mac_file: millryte.file.clone(),
    };
    drafting_desk_server::serve(cfg, move |addr| {
        // The cookie belongs to the host the link is opened at, so with a name the link uses it.
        let base = match &hostname {
            Some(name) => format!("https://{name}"),
            None => format!("http://{addr}"),
        };
        let link = format!("{base}/#auth={token_for_link}");
        if interactive {
            // A person is at this terminal: the sign-in link is theirs. It works once.
            println!("Drafting Desk at {base}\nSign in to confirm (works once): {link}");
            if hostname.is_some() {
                println!("If that name does not open, the same link works at http://{addr}/#auth={token_for_link}");
            }
            // A copy's page is not one to put in front of a person.
            if !no_open && !util::safe_mode() {
                let opener = if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                let _ = std::process::Command::new(opener).arg(&link).spawn();
            }
        } else {
            // Probably an agent's shell, or `!` in Claude Code. The link is neither printed
            // nor handed to a browser opener, whose arguments any process can list.
            println!("Drafting Desk at {base} (read-only)");
            if hostname.is_some() {
                println!("If that name does not open, use http://{addr}");
            }
            let option = hostname
                .as_ref()
                .map(|name| format!(" --hostname {name}"))
                .unwrap_or_default();
            println!(
                "To confirm, run `drafting-desk serve{option}` in your own terminal for a sign-in link."
            );
        }
    })
    .map_err(|e| Fail::Message(format!("cannot serve: {e}")))
}

fn main() -> ExitCode {
    // First: nothing this command starts may keep the lock it was handed.
    let lock = lock::handed();
    let matches = Cli::command().get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    let access = match access(&matches) {
        Ok(a) => a,
        Err(m) => {
            eprintln!("error: {m}");
            return ExitCode::FAILURE;
        }
    };
    // Before a store is opened: who calls, if Millryte says it.
    // The agent tools ask for each call by themselves, because they answer and do not end.
    let millryte = match cli.cmd {
        Cmd::Mcp => Ok(Millryte::default()),
        _ => Millryte::find(),
    };
    let done = millryte.and_then(|millryte| run(cli, access, lock, &millryte));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail::Exit(code)) => ExitCode::from(code),
        Err(Fail::Coded(code, m)) => {
            eprintln!("error: {m}");
            ExitCode::from(code)
        }
        Err(Fail::Message(m)) => {
            eprintln!("error: {m}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Every leaf subcommand, as its path ("section set") and its clap definition.
    fn leaves(cmd: &clap::Command, prefix: &str, out: &mut Vec<(String, clap::Command)>) {
        for sub in cmd.get_subcommands() {
            if sub.get_name() == "help" {
                continue;
            }
            let path = if prefix.is_empty() {
                sub.get_name().to_string()
            } else {
                format!("{prefix} {}", sub.get_name())
            };
            if sub.has_subcommands() {
                leaves(sub, &path, out);
            } else {
                out.push((path, sub.clone()));
            }
        }
    }

    /// A command line for `path` that clap accepts: the slug for the session, and a
    /// placeholder for every other required option and every positional.
    fn argv(db: &Path, path: &str, sub: &clap::Command, slug: &str) -> Vec<String> {
        let mut v = vec![
            "drafting-desk".to_string(),
            "--db".into(),
            db.display().to_string(),
        ];
        v.extend(path.split(' ').map(String::from));
        for a in sub.get_arguments() {
            let id = a.get_id().as_str();
            if a.is_positional() {
                v.push(if id == "slug" {
                    slug.into()
                } else {
                    "1".into()
                });
            } else if id == "session" {
                v.extend(["--session".into(), slug.into()]);
            } else if a.is_required_set() {
                let long = format!("--{}", a.get_long().unwrap_or(id));
                let val = a
                    .get_possible_values()
                    .first()
                    .map(|p| p.get_name().to_string())
                    .unwrap_or_else(|| "1".into());
                v.extend([long, val]);
            }
        }
        v
    }

    fn closed_store() -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!(
            "drafting-desk-walk-{}-{}",
            std::process::id(),
            util::now_secs()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("desk.db");
        let mut store = Store::open(&db).unwrap();
        let s = store
            .create_session(NewSession {
                title: "Walk every command".into(),
                source_kind: SourceKind::Idea,
                source_ref: None,
                source_text: String::new(),
                tier: Tier::Full,
                area: None,
            })
            .unwrap();
        store
            .close_session(&s.slug, Outcome::Shipped, "", "test")
            .unwrap();
        (db, s.slug)
    }

    #[test]
    fn every_subcommand_is_a_listed_read_or_refused_on_a_closed_session() {
        let (db, slug) = closed_store();
        let mut all = Vec::new();
        leaves(&Cli::command(), "", &mut all);
        assert!(all.len() > 20, "found only {} subcommands", all.len());
        let mut refused = 0;
        for (path, sub) in &all {
            if READS.contains(&path.as_str()) || SESSIONLESS.contains(&path.as_str()) {
                continue;
            }
            let args = argv(&db, path, sub, &slug);
            let m = Cli::command()
                .try_get_matches_from(&args)
                .unwrap_or_else(|e| panic!("`{path}` did not parse from {args:?}: {e}"));
            let a = access(&m).unwrap_or_else(|e| panic!("`{path}`: {e}"));
            assert_eq!(
                a,
                Access::Write(slug.clone()),
                "`{path}` is not treated as a write"
            );
            let cli = Cli::from_arg_matches(&m).unwrap();
            match run(cli, a, None, &Millryte::default()) {
                Err(Fail::Message(e)) => assert!(
                    e.contains(&format!("session {slug} is closed (shipped")),
                    "`{path}` failed for another reason: {e}"
                ),
                _ => panic!("`{path}` ran on a closed session"),
            }
            refused += 1;
        }
        assert!(refused > 15, "only {refused} writes were checked");
        let _ = std::fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn the_read_lists_name_real_commands() {
        let mut all = Vec::new();
        leaves(&Cli::command(), "", &mut all);
        for p in READS.iter().chain(SESSIONLESS) {
            assert!(
                all.iter().any(|(path, _)| path == p),
                "`{p}` is not a command"
            );
        }
    }

    #[test]
    fn there_is_no_close_or_reopen_command() {
        let mut all = Vec::new();
        leaves(&Cli::command(), "", &mut all);
        for (path, _) in &all {
            let last = path.rsplit(' ').next().unwrap();
            assert!(
                !["close", "reopen", "confirm"].contains(&last),
                "`{path}` must not exist"
            );
        }
    }

    /// What an agent on another Mac may call is written down in the agreement between two Macs. A
    /// new command or option needs its line there, or its name in one of the two lists here.
    #[test]
    fn every_command_and_option_is_on_the_list_of_the_agreement() {
        const LEFT_OFF: &[&str] = &["serve", "mcp"];
        const OPTIONS_LEFT_OFF: &[&str] = &["linear refresh --workspace=", "linear refresh --out="];
        let mut theirs: Vec<String> = include_str!("../tests/agreement-lists.txt")
            .lines()
            .filter(|l| !l.contains(" POST "))
            .flat_map(|l| {
                let words: Vec<&str> = l.split_whitespace().skip(2).collect();
                let is_arg = |w: &&&str| w.starts_with(['-', '<', '[']);
                let path = words.iter().take_while(|w| !is_arg(w)).copied();
                let path = path.collect::<Vec<_>>().join(" ");
                let args = words.iter().filter(is_arg).map(|a| {
                    // What may be sent for it stands behind the `=`.
                    let name = a
                        .split_once('=')
                        .map_or(a.to_string(), |(n, _)| format!("{n}="));
                    format!("{path} {name}")
                });
                let all: Vec<String> = args.chain([path.clone()]).collect();
                all
            })
            .collect();
        let mut all = Vec::new();
        leaves(&Cli::command(), "", &mut all);
        let mut mine = Vec::new();
        for (path, sub) in all {
            if LEFT_OFF.contains(&path.as_str()) {
                continue;
            }
            for a in sub.get_arguments().filter(|a| a.get_id() != "help") {
                let value = a.get_action().takes_values();
                let name = match a.get_long() {
                    Some(long) => format!("--{long}{}", if value { "=" } else { "" }),
                    None => {
                        let id = a.get_id().as_str().to_uppercase();
                        match a.is_required_set() {
                            true => format!("<{id}>"),
                            false => format!("[{id}]"),
                        }
                    }
                };
                mine.push(format!("{path} {name}"));
            }
            mine.push(path);
        }
        mine.retain(|m| !OPTIONS_LEFT_OFF.contains(&m.as_str()));
        mine.sort();
        theirs.sort();
        assert_eq!(mine, theirs);
    }
}
