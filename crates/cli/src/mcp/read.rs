//! What the tools read: a list of sessions, a summary, and the parts in full. Marks nothing.

use drafting_desk_store::*;
use serde::Serialize;
use serde_json::{json, Map, Value};

use super::call::{flag, refuse, text, texts, Done};

/// The most sessions in one list.
const SESSIONS: usize = 50;

const OF_A_SESSION: [&str; 7] = [
    "requirements",
    "decisions",
    "sheets",
    "points",
    "pages",
    "messages",
    "coverage",
];

/// What the store gives, without what is empty and without the hashes that only the page needs.
fn lean(of: impl Serialize) -> Value {
    fn without(value: Value) -> Value {
        let empty = |v: &Value| match v {
            Value::Null => true,
            Value::String(s) => s.is_empty(),
            Value::Array(a) => a.is_empty(),
            Value::Object(o) => o.is_empty(),
            _ => false,
        };
        match value {
            Value::Object(fields) => fields
                .into_iter()
                .filter(|(name, _)| {
                    !matches!(name.as_str(), "content_hash" | "noted_hash" | "sha256")
                })
                .map(|(name, value)| (name, without(value)))
                .filter(|(_, value)| !empty(value))
                .collect::<Map<_, _>>()
                .into(),
            Value::Array(items) => items.into_iter().map(without).collect(),
            other => other,
        }
    }
    without(serde_json::to_value(of).unwrap_or_default())
}

pub(super) fn find(store: &Store, given: &Value) -> Done<Value> {
    let words: Vec<String> = text(given, "text")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let has = |of: &[&str]| {
        let of = of.join(" ").to_lowercase();
        words.iter().all(|w| of.contains(w))
    };
    let project = text(given, "project");
    let closed = flag(given, "closed");
    let mut closed_too = 0;
    let mut found = Vec::new();
    for s in store.list_sessions()? {
        let x = &s.session;
        let ticket = x.source_ref.as_deref().unwrap_or("");
        if !has(&[&x.title, ticket, &x.slug]) || (project.is_some() && x.project != project) {
            continue;
        }
        if x.closed.is_some() && !closed {
            closed_too += 1;
            continue;
        }
        found.push(s);
    }
    let more = found.len().saturating_sub(SESSIONS);
    found.truncate(SESSIONS);
    let mut sessions = Vec::new();
    for s in &found {
        let x = &s.session;
        sessions.push(lean(json!({
            "session": x.slug, "title": x.title, "ticket": x.source_ref,
            "project": x.project, "area": x.area, "tier": x.tier, "updated": x.updated_at,
            "closed": x.closed, "pull_request": x.pr_url,
            "waits_for_the_user": s.needs_you, "open_points": s.open_points,
            "gaps": s.coverage.gaps, "unread_messages": store.unread(&x.slug)?,
        })));
    }
    let mut projects: Vec<Value> = store
        .list_projects()?
        .into_iter()
        .filter(|p| match &project {
            Some(only) => p.slug == *only,
            None => has(&[&p.title, &p.slug]),
        })
        .map(lean)
        .collect();
    let more_projects = projects.len().saturating_sub(SESSIONS);
    projects.truncate(SESSIONS);
    let mut answer = json!({ "sessions": sessions, "projects": projects });
    if more_projects > 0 {
        answer["projects_not_shown"] = json!(format!(
            "{more_projects} more projects. Name some words in `text`."
        ));
    }
    if more > 0 {
        answer["not_shown"] = json!(format!("{more} older ones. Name some words in `text`."));
    }
    if closed_too > 0 {
        answer["closed"] = json!(format!(
            "{closed_too} more are closed. `closed` lists them."
        ));
    }
    Ok(answer)
}

pub(super) fn read(store: &Store, given: &Value) -> Done<Value> {
    let parts = texts(given, "parts");
    let items: Vec<String> = texts(given, "items")
        .iter()
        .map(|i| i.trim().to_uppercase())
        .collect();
    match (text(given, "session"), text(given, "project")) {
        (Some(session), None) => of_session(store, &session, parts, &items, flag(given, "waiting")),
        (None, Some(project)) => {
            if !items.is_empty() || flag(given, "waiting") {
                return refuse("`items` and `waiting` need `session`");
            }
            if let Some(part) = parts.iter().find(|p| OF_A_SESSION.contains(&p.as_str())) {
                return refuse(format!(
                    "the part `{part}` is a session's: name the `session`"
                ));
            }
            of_project(store, &project, &parts)
        }
        _ => refuse("name a `session` or a `project`, one of the two"),
    }
}

fn of_project(store: &Store, project: &str, parts: &[String]) -> Done<Value> {
    let view = store.project_view(project)?;
    let mut answer = json!({ "project": lean(&view.project) });
    if parts.is_empty() {
        answer["keys"] = lean(&view.keys);
        answer["areas"] = lean(&view.areas);
        answer["waits_for_the_user"] = json!(view.inbox.len());
        answer["open_questions"] = view
            .questions
            .iter()
            .filter(|q| q.is_open())
            .map(|q| lean(json!({ "ref": q.reference, "question": q.question, "owner": q.owner })))
            .collect();
        answer["rulings"] = json!(view.rulings.len());
        answer["rules"] = json!(view.rules.len());
    }
    for part in parts {
        answer[part] = match part.as_str() {
            "questions" => lean(&view.questions),
            "rulings" => lean(&view.rulings),
            "rules" => lean(&view.rules),
            "links" => lean(store.linear_mirror(project, None)?),
            _ => lean(&view.check),
        };
    }
    Ok(answer)
}

/// The part that shows an item, by the letter of its ref.
fn part_of(item: &str) -> Option<&'static str> {
    Some(match item.split_once('-')?.0 {
        "R" => "requirements",
        "D" => "decisions",
        "S" => "sheets",
        "Q" => "points",
        "E" | "F" => "pages",
        _ => return None,
    })
}

fn of_session(
    store: &Store,
    session: &str,
    mut parts: Vec<String>,
    items: &[String],
    waiting: bool,
) -> Done<Value> {
    let pkg = store.package(session)?;
    let desk = store.desk_of(&pkg)?;
    let x = &pkg.session;
    for item in items {
        let known = match part_of(item) {
            Some("requirements") => pkg.requirements.iter().any(|r| r.reference == *item),
            Some("decisions") => pkg.decisions.iter().any(|d| d.reference == *item),
            Some("sheets") => pkg.sheets.iter().any(|s| s.reference == *item),
            Some("points") => desk.points.iter().any(|p| p.reference == *item),
            Some(_) => {
                desk.entries.iter().any(|e| e.reference == *item)
                    || desk.figures.iter().any(|f| f.reference == *item)
            }
            None => false,
        };
        if !known {
            return refuse(format!("`{item}` is not an item of this session"));
        }
    }
    if parts.is_empty() {
        for part in items.iter().filter_map(|i| part_of(i)) {
            if !parts.iter().any(|p| p == part) {
                parts.push(part.into());
            }
        }
    }
    let status = |s: Status| matches!(s, Status::Proposed | Status::NeedsReconfirm);
    let wanted = |item: &str| items.is_empty() || items.iter().any(|i| i == item);
    let open = |p: &&Point| matches!(p.state, PointState::Open | PointState::Answered);

    let mut answer = json!({ "session": lean(json!({
        "session": x.slug, "title": x.title, "ticket": x.source_ref, "tier": x.tier,
        "project": x.project, "area": x.area, "closed": x.closed, "pull_request": x.pr_url,
    })) });
    if parts.is_empty() && !waiting {
        let mut unconfirmed: Vec<&str> = Vec::new();
        let mut asked: Vec<&str> = Vec::new();
        for r in &pkg.requirements {
            unconfirmed.extend(status(r.status).then_some(r.reference.as_str()));
            asked.extend(r.waiting.as_ref().map(|_| r.reference.as_str()));
        }
        for s in &pkg.sheets {
            unconfirmed.extend(status(s.status).then_some(s.reference.as_str()));
            asked.extend(s.waiting.as_ref().map(|_| s.reference.as_str()));
        }
        for d in &pkg.decisions {
            unconfirmed.extend(status(d.status).then_some(d.reference.as_str()));
            asked.extend(d.waiting.as_ref().map(|_| d.reference.as_str()));
        }
        let points: Vec<Value> = desk
            .points
            .iter()
            .filter(open)
            .map(|p| {
                lean(json!({
                    "ref": p.reference, "title": p.title, "section": p.section,
                    "state": p.state, "the_user_chose": p.answer.as_ref().map(|a| &a.option),
                }))
            })
            .collect();
        answer["counts"] = lean(&desk.counts);
        answer["not_confirmed"] = json!(unconfirmed);
        answer["changes_that_wait_for_the_user"] = json!(asked);
        answer["open_points"] = json!(points);
        answer["gaps"] = json!(pkg.coverage.gaps);
        answer["unread_messages"] = json!(store.unread(session)?);
        return Ok(answer);
    }
    if parts.is_empty() {
        parts = ["requirements", "decisions", "sheets", "points"]
            .map(String::from)
            .to_vec();
    }
    // `waiting` keeps an item that is not confirmed, or has a change that waits.
    for part in &parts {
        answer[part] = match part.as_str() {
            "requirements" => {
                if !x.source_text.is_empty() && items.is_empty() && !waiting {
                    answer["source"] = json!(x.source_text);
                }
                pkg.requirements
                    .iter()
                    .filter(|r| wanted(&r.reference))
                    .filter(|r| !waiting || status(r.status) || r.waiting.is_some())
                    .map(lean)
                    .collect()
            }
            "decisions" => pkg
                .decisions
                .iter()
                .filter(|d| wanted(&d.reference))
                .filter(|d| !waiting || status(d.status) || d.waiting.is_some())
                .map(lean)
                .collect(),
            "sheets" => pkg
                .sheets
                .iter()
                .filter(|s| wanted(&s.reference))
                .filter(|s| !waiting || status(s.status) || s.waiting.is_some())
                .map(lean)
                .collect(),
            "points" => desk
                .points
                .iter()
                .filter(|p| wanted(&p.reference))
                .filter(|p| !waiting || open(p))
                .map(lean)
                .collect(),
            "pages" => {
                let mut pages = json!({
                    "notes": desk.entries.iter().filter(|e| wanted(&e.reference)).map(lean).collect::<Vec<_>>(),
                    "figures": desk.figures.iter().filter(|f| wanted(&f.reference)).map(lean).collect::<Vec<_>>(),
                });
                if items.is_empty() {
                    pages["sections"] = lean(&desk.sections);
                }
                pages
            }
            "messages" => lean(&desk.messages),
            "coverage" => lean(&pkg.coverage),
            project_part => {
                let Some(project) = &x.project else {
                    return refuse(format!(
                        "the part `{project_part}` is a project's, and this session is in none"
                    ));
                };
                of_project(store, project, std::slice::from_ref(part))?[part].take()
            }
        };
    }
    Ok(answer)
}
