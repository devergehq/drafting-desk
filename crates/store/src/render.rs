//! The package as markdown. Written to be read on GitHub with nothing installed: GitHub
//! renders the Mermaid fences and the tables natively.

use std::fmt::Write as _;

use crate::model::*;

/// One line of text: newlines and runs of whitespace collapsed, so a field meant for one
/// line (a requirement, a title, a reason) cannot start a new block, forge a callout, or
/// break the checklist it sits in.
pub fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The package with every single-line field flattened. Bodies, context, Mermaid and the
/// problem statement stay multi-line; they are rendered as blocks of their own.
pub fn single_line(p: &Package) -> Package {
    let mut p = p.clone();
    p.session.title = one_line(&p.session.title);
    for r in &mut p.requirements {
        r.text = one_line(&r.text);
        r.source_quote = r.source_quote.as_deref().map(one_line);
        r.withdrawn_reason = r.withdrawn_reason.as_deref().map(one_line);
        r.original_text = r.original_text.as_deref().map(one_line);
        for a in &mut r.amendments {
            a.previous_text = one_line(&a.previous_text);
            a.new_text = one_line(&a.new_text);
            a.reason = one_line(&a.reason);
        }
    }
    let links = |ls: &mut Vec<Link>| {
        for l in ls {
            l.rationale = one_line(&l.rationale);
        }
    };
    for s in &mut p.sheets {
        s.title = one_line(&s.title);
        s.withdrawn_reason = s.withdrawn_reason.as_deref().map(one_line);
        links(&mut s.links);
    }
    for d in &mut p.decisions {
        d.title = one_line(&d.title);
        d.withdrawn_reason = d.withdrawn_reason.as_deref().map(one_line);
        for o in std::iter::once(&mut d.chosen).chain(d.rejected.iter_mut()) {
            o.label = one_line(&o.label);
            o.summary = one_line(&o.summary);
            o.rejected_reason = o.rejected_reason.as_deref().map(one_line);
        }
        links(&mut d.links);
    }
    p
}

fn esc_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// A fence that cannot be closed early by the content inside it.
fn fence(lang: &str, body: &str) -> String {
    let mut ticks = 3;
    while body.contains(&"`".repeat(ticks)) {
        ticks += 1;
    }
    let t = "`".repeat(ticks);
    format!("{t}{lang}\n{}\n{t}\n", body.trim_end())
}

fn source_line(s: &Session) -> String {
    match (&s.source_kind, &s.source_ref) {
        (SourceKind::Ticket, Some(r)) => format!("Ticket {r}"),
        (SourceKind::Ticket, None) => "Ticket".into(),
        (SourceKind::Idea, _) => "Idea".into(),
    }
}

fn status_mark(s: Status) -> &'static str {
    match s {
        Status::Confirmed => "✅ Confirmed",
        Status::Proposed => "🟡 Proposed",
        Status::NeedsReconfirm => "🟠 Needs reconfirm",
        Status::Superseded => "⚪ Superseded",
        Status::Withdrawn => "⚪ Withdrawn",
    }
}

fn unconfirmed_banner(p: &Package) -> Option<String> {
    let c = &p.coverage;
    if !c.unconfirmed() {
        return None;
    }
    let mut parts = Vec::new();
    if c.proposed > 0 {
        parts.push(format!("{} proposed", c.proposed));
    }
    if c.needs_reconfirm > 0 {
        parts.push(format!("{} need reconfirming", c.needs_reconfirm));
    }
    Some(format!(
        "> [!WARNING]\n> **UNCONFIRMED.** {} item(s) in this package have not been agreed by the developer ({}). Read them as proposals.\n",
        c.proposed + c.needs_reconfirm,
        parts.join(", ")
    ))
}

/// The change that waits, on the item in force.
fn waiting_line(w: &crate::Waiting) -> String {
    match &w.by {
        Some(by) => format!(
            "In force. {by} would replace it, and waits for the developer to agree."
        ),
        None if w.edit.is_some() => {
            "In force as written here. The agent wants to change it, and waits for the developer to agree.".into()
        }
        None => format!(
            "In force. The agent asks to withdraw it, and waits for the developer to agree. Reason: {}",
            w.reason
        ),
    }
}

/// On the new item: what it would replace.
fn replaces_line(r: &crate::Replaces) -> String {
    format!(
        "Would replace {0}, which the developer confirmed. {0} stays in force until they agree.",
        r.reference
    )
}

/// The changes that wait, under the title of a package. `before` goes before each ref: a
/// project's page names the area.
pub(crate) fn waiting_changes(p: &Package, before: &str) -> Option<String> {
    let waits = p.waiting_changes();
    if waits.is_empty() {
        return None;
    }
    let mut out = String::from("> [!NOTE]\n> **Changes that wait for the developer.** Until they agree, what they confirmed stays in force.\n");
    for (reference, _, w) in waits {
        let _ = match &w.by {
            Some(by) => writeln!(out, "> - {before}{by} would replace {before}{reference}"),
            None if w.edit.is_some() => {
                writeln!(out, "> - {before}{reference} would be changed")
            }
            None => writeln!(
                out,
                "> - {before}{reference} would be withdrawn: {}",
                w.reason
            ),
        };
    }
    Some(out)
}

/// Everything that changed after it was first written down: where the ticket and the
/// build stopped agreeing. Shown first, because it is what a reviewer most needs.
pub fn deviations(p: &Package) -> Vec<String> {
    let mut out = Vec::new();
    for r in &p.requirements {
        for a in &r.amendments {
            out.push(format!(
                "**{}** amended (r{}→r{}): ~~{}~~ → {}. *Reason: {}*",
                r.reference,
                a.revision - 1,
                a.revision,
                a.previous_text,
                a.new_text,
                a.reason
            ));
        }
        if let Some(w) = &r.withdrawn_reason {
            out.push(format!(
                "**{}** withdrawn: ~~{}~~. *Reason: {w}*",
                r.reference, r.text
            ));
        }
    }
    for d in &p.decisions {
        if let Some(by) = &d.superseded_by {
            out.push(format!(
                "**{}** ({}) superseded by **{by}**",
                d.reference, d.title
            ));
        }
        if let Some(w) = &d.withdrawn_reason {
            out.push(format!(
                "**{}** ({}) withdrawn. *Reason: {w}*",
                d.reference, d.title
            ));
        }
    }
    for s in &p.sheets {
        if let Some(by) = &s.superseded_by {
            out.push(format!(
                "**{}** ({}) superseded by **{by}**",
                s.reference, s.title
            ));
        }
        if let Some(w) = &s.withdrawn_reason {
            out.push(format!(
                "**{}** ({}) withdrawn. *Reason: {w}*",
                s.reference, s.title
            ));
        }
    }
    out
}

fn links_line(links: &[Link]) -> String {
    links
        .iter()
        .map(|l| match l.role {
            Role::Satisfies => l.requirement.clone(),
            Role::Illustrates => format!("{} (illustrates)", l.requirement),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The traceability matrix: live requirements against live sheets and decisions.
pub fn trace_matrix(p: &Package) -> String {
    let sheets: Vec<&Sheet> = p.sheets.iter().filter(|s| s.status.is_live()).collect();
    let decisions: Vec<&Decision> = p.decisions.iter().filter(|d| d.status.is_live()).collect();
    let mut out = String::new();
    let mut header = String::from("| Requirement |");
    let mut rule = String::from("|---|");
    for s in &sheets {
        let _ = write!(header, " {} |", s.reference);
        rule.push_str(":-:|");
    }
    for d in &decisions {
        let _ = write!(header, " {} |", d.reference);
        rule.push_str(":-:|");
    }
    header.push_str(" Status |");
    rule.push_str("---|");
    let _ = writeln!(out, "{header}\n{rule}");
    for r in p.requirements.iter().filter(|r| r.status.is_live()) {
        let mark = |links: &[Link]| -> &'static str {
            match links.iter().find(|l| l.requirement == r.reference) {
                Some(l) if l.role == Role::Satisfies => "●",
                Some(_) => "○",
                None => "",
            }
        };
        let gap = p.coverage.gaps.contains(&r.reference);
        let _ = write!(out, "| **{}** {} |", r.reference, esc_cell(&r.text));
        for s in &sheets {
            let _ = write!(out, " {} |", mark(&s.links));
        }
        for d in &decisions {
            let _ = write!(out, " {} |", mark(&d.links));
        }
        let status = if gap {
            "❌ Gap".to_string()
        } else {
            status_mark(r.status).to_string()
        };
        let _ = writeln!(out, " {status} |");
    }
    out.push_str("\n● satisfies · ○ illustrates · ❌ nothing satisfies this requirement\n");
    out
}

/// Under the title of an export that was let through: how many, not where.
pub fn accepted_banner(count: &str) -> String {
    format!("> [!WARNING]\n> Exported although the check found {count}.\n")
}

/// `accepted`: how much the check found and the developer let through.
pub fn readme(p: &Package, with_source: bool, accepted: Option<&str>) -> String {
    let s = &p.session;
    let c = &p.coverage;
    let mut out = String::new();
    let _ = writeln!(out, "# {}\n", s.title);
    let _ = writeln!(
        out,
        "*Drafting Desk package · {} · {} tier · {}/{} requirements covered*\n",
        source_line(s),
        s.tier.as_str(),
        c.covered,
        c.total
    );
    if let Some(b) = unconfirmed_banner(p) {
        let _ = writeln!(out, "{b}");
    }
    if let Some(b) = waiting_changes(p, "") {
        let _ = writeln!(out, "{b}");
    }
    if let Some(n) = accepted {
        let _ = writeln!(out, "{}", accepted_banner(n));
    }
    if !s.source_text.trim().is_empty() && !with_source {
        let _ = writeln!(out, "{}\n", source_left_out(s));
    } else if !s.source_text.trim().is_empty() {
        let quoted: Vec<String> = s
            .source_text
            .trim()
            .lines()
            .map(|l| format!("> {l}"))
            .collect();
        let _ = writeln!(
            out,
            "## Problem\n\n> *As given:*\n>\n{}\n",
            quoted.join("\n")
        );
    }
    let _ = writeln!(out, "## Deviations from plan\n");
    let devs = deviations(p);
    if devs.is_empty() {
        let _ = writeln!(out, "None. Everything below is as first recorded.\n");
    } else {
        for d in devs {
            let _ = writeln!(out, "- {d}");
        }
        out.push('\n');
    }
    let _ = writeln!(out, "## Trace\n\n{}", trace_matrix(p));
    if !c.gaps.is_empty() {
        let _ = writeln!(out, "**Gaps:** {}\n", c.gaps.join(", "));
    }
    let _ = writeln!(out, "## Contents\n\n- [Requirements](requirements.md)");
    for sh in &p.sheets {
        let _ = writeln!(
            out,
            "- [{} · {}](sheets/{}.md) · {} · {}",
            sh.reference,
            sh.title,
            sh.reference,
            sh.kind.as_str(),
            status_mark(sh.status)
        );
    }
    for d in &p.decisions {
        let _ = writeln!(
            out,
            "- [{} · {}](decisions/{}.md) · {}",
            d.reference,
            d.title,
            d.reference,
            status_mark(d.status)
        );
    }
    let _ = writeln!(
        out,
        "\n---\n*Check this package has not been edited since export:* `drafting-desk verify docs/desk/{}`",
        s.slug
    );
    out
}

pub fn requirements(p: &Package) -> String {
    let mut out = format!("# Requirements · {}\n\n", p.session.title);
    out.push_str(
        "| Ref | Kind | Requirement | Origin | Rev | Status |\n|---|---|---|---|---|---|\n",
    );
    for r in &p.requirements {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | r{} | {} |",
            r.reference,
            r.kind.as_str(),
            esc_cell(&r.text),
            match r.origin {
                Origin::Agent => "agent (inferred)",
                o => o.as_str(),
            },
            r.revision,
            status_mark(r.status)
        );
    }
    for r in &p.requirements {
        if r.source_quote.is_none()
            && r.amendments.is_empty()
            && r.withdrawn_reason.is_none()
            && r.waiting.is_none()
        {
            continue;
        }
        let _ = writeln!(out, "\n### {}\n", r.reference);
        if let Some(q) = &r.source_quote {
            let _ = writeln!(out, "Source: \"{}\"\n", q);
        }
        for a in &r.amendments {
            let _ = writeln!(
                out,
                "- r{} ({}): ~~{}~~ → {}. Reason: {}",
                a.revision, a.at, a.previous_text, a.new_text, a.reason
            );
        }
        if let Some(w) = &r.withdrawn_reason {
            let _ = writeln!(out, "- Withdrawn: {w}");
        }
        if let Some(w) = &r.waiting {
            let _ = writeln!(out, "- {}", waiting_line(w));
        }
    }
    out
}

pub fn sheet(s: &Sheet) -> String {
    let mut out = format!("# {} · {}\n\n", s.reference, s.title);
    let _ = writeln!(
        out,
        "| Sheet | Kind | Answers | Drawn by | Revision | Status |\n|---|---|---|---|---|---|\n| {} | {} | {} | {} | r{} | {} |\n",
        s.reference,
        s.kind.as_str(),
        links_line(&s.links),
        s.author.as_str(),
        s.revision,
        status_mark(s.status)
    );
    if let Some(r) = &s.replaces {
        let _ = writeln!(out, "> {}\n", replaces_line(r));
    }
    if let Some(w) = &s.waiting {
        let _ = writeln!(out, "> {}\n", waiting_line(w));
    }
    if let Some(by) = &s.superseded_by {
        let _ = writeln!(out, "> Superseded by [{by}]({by}.md).\n");
    }
    if let Some(w) = &s.withdrawn_reason {
        let _ = writeln!(out, "> Withdrawn: {w}\n");
    }
    if !s.body.trim().is_empty() {
        let _ = writeln!(out, "{}\n", s.body.trim());
    }
    if !s.mermaid.trim().is_empty() {
        out.push_str(&fence("mermaid", &s.mermaid));
    }
    let rationale: Vec<&Link> = s.links.iter().filter(|l| !l.rationale.is_empty()).collect();
    if !rationale.is_empty() {
        out.push_str("\n## Why it answers\n\n");
        for l in rationale {
            let _ = writeln!(out, "- **{}**: {}", l.requirement, l.rationale);
        }
    }
    out
}

pub fn decision(d: &Decision) -> String {
    let mut out = format!("# {} · {}\n\n", d.reference, d.title);
    let _ = writeln!(
        out,
        "*{} · answers {}*\n",
        status_mark(d.status),
        links_line(&d.links)
    );
    let not_yet = d.replaces.as_ref().map(|r| &r.reference);
    if let Some(s) = d.supersedes.as_ref().filter(|s| Some(*s) != not_yet) {
        let _ = writeln!(out, "> Supersedes [{s}]({s}.md).\n");
    }
    if let Some(r) = &d.replaces {
        let _ = writeln!(out, "> {}\n", replaces_line(r));
    }
    if let Some(w) = &d.waiting {
        let _ = writeln!(out, "> {}\n", waiting_line(w));
    }
    if let Some(by) = &d.superseded_by {
        let _ = writeln!(out, "> Superseded by [{by}]({by}.md).\n");
    }
    if let Some(w) = &d.withdrawn_reason {
        let _ = writeln!(out, "> Withdrawn: {w}\n");
    }
    if !d.context.trim().is_empty() {
        let _ = writeln!(out, "## Context\n\n{}\n", d.context.trim());
    }
    let _ = writeln!(
        out,
        "## Chosen: {}\n\n{}\n",
        d.chosen.label,
        d.chosen.summary.trim()
    );
    if d.rejected.is_empty() {
        let _ = writeln!(out, "## Rejected\n\nNo alternatives were recorded.\n");
    } else {
        let _ = writeln!(out, "## Rejected\n");
        for o in &d.rejected {
            let _ = writeln!(
                out,
                "- **{}**: {}\n  *Lost because:* {}",
                o.label,
                o.summary.trim(),
                o.rejected_reason.as_deref().unwrap_or("")
            );
        }
        out.push('\n');
    }
    out
}

/// The part of the PR description that matters most, and the only part most reviewers
/// read: fits on one screen, deviations first.
/// Why the package does not begin with the ticket.
pub fn source_left_out(s: &Session) -> String {
    let whose = match s.source_kind {
        SourceKind::Ticket => "ticket",
        SourceKind::Idea => "idea",
    };
    format!("The {whose}'s own text is not in this package. To add it, export with --with-source.")
}

pub fn pr_section(p: &Package, accepted: Option<&str>) -> String {
    let s = &p.session;
    let c = &p.coverage;
    let base = format!("docs/desk/{}", s.slug);
    let mut out = String::from("## Design package\n\n");
    if let Some(b) = unconfirmed_banner(p) {
        let _ = writeln!(out, "{b}");
    }
    if let Some(b) = waiting_changes(p, "") {
        let _ = writeln!(out, "{b}");
    }
    if let Some(n) = accepted {
        let _ = writeln!(out, "{}", accepted_banner(n));
    }
    let _ = writeln!(
        out,
        "{} · {}/{} requirements covered · [full package]({base}/README.md)\n",
        source_line(s),
        c.covered,
        c.total
    );
    let devs = deviations(p);
    if !devs.is_empty() {
        out.push_str("**Deviations from plan**\n\n");
        for d in devs {
            let _ = writeln!(out, "- {d}");
        }
        out.push('\n');
    }
    out.push_str("**Requirements**\n\n");
    for r in p.requirements.iter().filter(|r| r.status.is_live()) {
        let tick = if c.gaps.contains(&r.reference) {
            " "
        } else {
            "x"
        };
        let gap = if c.gaps.contains(&r.reference) {
            " — **gap: nothing satisfies this**"
        } else {
            ""
        };
        let _ = writeln!(out, "- [{tick}] **{}** {}{gap}", r.reference, r.text);
    }
    let live: Vec<&Decision> = p.decisions.iter().filter(|d| d.status.is_live()).collect();
    if !live.is_empty() {
        out.push_str("\n**Decisions**\n\n");
        for d in live {
            let rejected = if d.rejected.is_empty() {
                String::new()
            } else {
                format!(
                    " over {}",
                    d.rejected
                        .iter()
                        .map(|o| o.label.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let _ = writeln!(
                out,
                "- **{}** {}: *{}*{rejected} ({}) — [why]({base}/decisions/{}.md)",
                d.reference,
                d.title,
                d.chosen.label,
                links_line(&d.links),
                d.reference
            );
        }
    }
    out
}
