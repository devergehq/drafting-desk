//! What each tool does: the same functions as the commands, with lists.

use drafting_desk_store::export::{export_into, verify, ExportOptions};
use drafting_desk_store::*;
use serde_json::{json, Value};

use super::caller::{self, Caller};
use super::words::{for_a_tool, is_refusal};
use super::{check, files, read};
use crate::export_to::{export_to, By, To};
use crate::several_macs::Millryte;
use crate::{store_path, Fail};
use std::path::{Path, PathBuf};
use std::result::Result;

/// The most characters in one answer. Claude Code puts one above 50,000 in a file.
const MOST: usize = 48_000;

/// How much of that the messages of one look at the inbox may take.
const MESSAGES: usize = MOST - 1_000;

/// The package is on the Mac that the agent works on, and checking it needs no store.
const NO_VERIFY: &str = "`verify` would look for the package on the Mac that has the records, and \
    you work on another one. Use the command `drafting-desk verify` with the package's folder: it \
    runs on your Mac. Nothing was done.";

/// Why a call was not done.
pub(super) enum Not {
    Store(StoreError),
    /// Words that a session can read as they are.
    Refused(String),
}

pub(super) type Done<T> = Result<T, Not>;

impl From<StoreError> for Not {
    fn from(error: StoreError) -> Not {
        Not::Store(error)
    }
}

pub(super) fn refuse<T>(why: impl Into<String>) -> Done<T> {
    Err(Not::Refused(why.into()))
}

/// Do what a tool was called for. The error is the text the session reads.
pub(super) fn call(name: &str, given: &Value, db: &Option<PathBuf>) -> Result<String, String> {
    let given = check::fitting(name, given)?;
    // Before the store is opened: a call from nowhere leaves nothing behind.
    let millryte = Millryte::find().map_err(Fail::words)?;
    let caller = caller::find(millryte.on_another_mac())?;
    if caller.elsewhere && name == "drafting_export" && text(&given, "verify").is_some() {
        return Err(NO_VERIFY.into());
    }
    done(name, &given, &caller, &millryte, db).map_err(|not| match not {
        Not::Refused(why) => nothing_recorded(why),
        Not::Store(error) if is_refusal(&error) => nothing_recorded(for_a_tool(&error)),
        Not::Store(error) => format!(
            "Drafting Desk could not do this: {}. Nothing was recorded.",
            for_a_tool(&error)
        ),
    })
}

fn nothing_recorded(why: String) -> String {
    let stop = if why.ends_with(['.', '?', '!']) {
        ""
    } else {
        "."
    };
    format!("{why}{stop} Nothing was recorded.")
}

fn done(
    name: &str,
    given: &Value,
    caller: &Caller,
    millryte: &Millryte,
    db: &Option<PathBuf>,
) -> Done<String> {
    // Checking a package needs no store, as with the command.
    if let ("drafting_export", Some(package)) = (name, text(given, "verify")) {
        return checked(given, &package);
    }
    // Before the store: on a Mac that is joined to another one, none may be opened or made.
    let who = millryte.who().map_err(|no| Not::Refused(no.words()))?;
    let db = store_path::choose(db.clone()).map_err(Not::Refused)?;
    let mut store = Store::open(&db)?;
    store.work_for(who.as_ref(), false)?;
    let answer = match name {
        "drafting_find" => read::find(&store, given)?,
        "drafting_start" => start(&mut store, given)?,
        "drafting_read" => read::read(&store, given)?,
        "drafting_add" => add(&mut store, given, caller)?,
        "drafting_change" => change(&mut store, given)?,
        "drafting_say" => say(&mut store, given)?,
        // Never cut: what is in the answer counts as read.
        "drafting_inbox" => return Ok(inbox(&mut store, given)?.to_string()),
        "drafting_export" => export(&mut store, given, caller)?,
        _ => unreachable!("`check::fitting` knows every tool"),
    };
    let start = match given["from"].as_i64() {
        Some(n) if n < 0 => return refuse("`from` must be 0 or more"),
        n => n.unwrap_or(0) as usize,
    };
    Ok(fitting(name, &answer.to_string(), start))
}

/// The answer, or as much of it as fits, with where the rest begins.
fn fitting(name: &str, answer: &str, start: usize) -> String {
    let length = answer.chars().count();
    if start == 0 && length <= MOST {
        return answer.to_string();
    }
    let start = start.min(length);
    let end = (start + MOST).min(length);
    let part: String = answer.chars().skip(start).take(MOST).collect();
    let rest = if end < length {
        match name {
            "drafting_read" => format!("Read on with `from`: {end}."),
            "drafting_find" => "Name words in `text` to find fewer.".to_string(),
            _ => "The rest is cut off. drafting_read has it.".to_string(),
        }
    } else {
        "This is the end.".to_string()
    };
    format!("Characters {start} to {end} of {length}. {rest}\n{part}")
}

// -- the arguments, which `check` has looked at ------------------------------------

pub(super) fn text(given: &Value, name: &str) -> Option<String> {
    given[name].as_str().map(str::to_string)
}

pub(super) fn texts(given: &Value, name: &str) -> Vec<String> {
    list(given, name)
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

pub(super) fn flag(given: &Value, name: &str) -> bool {
    given[name].as_bool().unwrap_or(false)
}

fn or_empty(given: &Value, name: &str) -> String {
    text(given, name).unwrap_or_default()
}

fn list<'a>(given: &'a Value, name: &str) -> &'a [Value] {
    given[name].as_array().map_or(&[], Vec::as_slice)
}

/// `R-2` or `R-2:why`, as with the commands.
fn answers(given: &Value) -> Vec<NewLink> {
    texts(given, "req")
        .iter()
        .map(|spec| {
            let (requirement, rationale) = project::split_req(spec);
            NewLink {
                requirement,
                role: Role::Satisfies,
                rationale,
            }
        })
        .collect()
}

// -- writing -----------------------------------------------------------------------

fn start(store: &mut Store, given: &Value) -> Done<Value> {
    let ticket = text(given, "ticket").filter(|t| !t.trim().is_empty());
    let area = match (text(given, "project"), text(given, "area")) {
        (Some(project), Some(area)) => Some(NewArea {
            project,
            area,
            hold_reason: None,
        }),
        (None, None) => None,
        _ => return refuse("`project` and `area` go together: a session is one area of a project"),
    };
    let new = NewSession {
        title: or_empty(given, "title"),
        source_kind: match ticket {
            Some(_) => SourceKind::Ticket,
            None => SourceKind::Idea,
        },
        source_ref: ticket,
        source_text: or_empty(given, "source"),
        tier: text(given, "tier").as_deref().unwrap_or("full").parse()?,
        area,
    };
    let (title, ticket) = (new.title.trim().to_string(), new.source_ref.clone());
    let (session, was_there) = store.start_once(new)?;
    let mut answer = json!({
        "session": session.slug, "title": session.title, "tier": session.tier,
    });
    if was_there {
        answer["was_there"] = json!(true);
        answer["note"] = json!("It was there already. Read it with drafting_read.");
    } else {
        let closed = store.list_sessions()?.into_iter().find(|s| {
            s.session.closed.is_some() && s.session.title == title && s.session.source_ref == ticket
        });
        if let Some(closed) = closed {
            answer["note"] = json!(format!(
                "The user closed an earlier session with this title: {}. This is a new one.",
                closed.session.slug
            ));
        }
    }
    Ok(answer)
}

fn add(store: &mut Store, given: &Value, caller: &Caller) -> Done<Value> {
    let session = or_empty(given, "session");
    let mut items: Vec<(String, NewItem)> = Vec::new();
    let mut put = |list: &str, n: usize, item| items.push((format!("{list}[{n}]"), item));

    for (n, x) in list(given, "requirements").iter().enumerate() {
        let new = NewRequirement {
            kind: or_empty(x, "kind").parse()?,
            origin: or_empty(x, "origin").parse()?,
            source_quote: text(x, "quote"),
            text: or_empty(x, "text"),
            spec: None,
        };
        put("requirements", n, NewItem::Requirement(new));
    }
    for (n, x) in list(given, "questions").iter().enumerate() {
        let new = project::Question {
            reference: or_empty(x, "ref"),
            question: or_empty(x, "question"),
            owner: or_empty(x, "owner"),
            state: "raised".into(),
            answer: None,
            answered_by: None,
            answered_on: None,
            ruling: None,
            url: None,
            keys: vec![],
        };
        put("questions", n, NewItem::Question(new));
    }
    for (n, x) in list(given, "points").iter().enumerate() {
        let options = list(x, "options")
            .iter()
            .map(|o| PointOption {
                label: or_empty(o, "label"),
                title: or_empty(o, "title"),
                summary: or_empty(o, "summary"),
                cost: or_empty(o, "cost"),
                undo: or_empty(o, "undo"),
            })
            .collect();
        let new = NewPoint {
            label: String::new(),
            kind: PointKind::Question,
            section: or_empty(x, "section"),
            title: or_empty(x, "title"),
            question: or_empty(x, "question"),
            context: or_empty(x, "context"),
            options,
            requirements: texts(x, "req"),
        };
        put("points", n, NewItem::Point(new));
    }
    for (n, x) in list(given, "decisions").iter().enumerate() {
        let option = |o: &Value| NewOption {
            label: or_empty(o, "label"),
            summary: or_empty(o, "summary"),
            rejected_reason: text(o, "reason"),
        };
        let new = NewDecision {
            title: or_empty(x, "title"),
            context: or_empty(x, "context"),
            chosen: option(&x["chosen"]),
            rejected: list(x, "rejected").iter().map(option).collect(),
            links: answers(x),
            supersedes: Replacing::given(text(x, "supersedes"), text(x, "reason"))?,
            meta: DecisionMeta {
                kind: text(x, "kind"),
                alias: text(x, "alias"),
                ..Default::default()
            },
            refs: vec![],
        };
        let resolves = text(x, "resolves");
        put("decisions", n, NewItem::Decision { new, resolves });
    }
    for (n, x) in list(given, "sheets").iter().enumerate() {
        let new = NewSheet {
            kind: or_empty(x, "kind").parse()?,
            title: or_empty(x, "title"),
            body: or_empty(x, "body"),
            mermaid: or_empty(x, "mermaid"),
            author: Author::Agent,
            links: answers(x),
            supersedes: Replacing::given(text(x, "supersedes"), text(x, "reason"))?,
            alias: None,
            refs: vec![],
        };
        let section = text(x, "section");
        put("sheets", n, NewItem::Sheet { new, section });
    }
    for (n, x) in list(given, "notes").iter().enumerate() {
        let new = NewEntry {
            section: or_empty(x, "section"),
            kind: if flag(x, "state") { "state" } else { "note" }.into(),
            text: or_empty(x, "text"),
            detail: or_empty(x, "detail"),
            tag: or_empty(x, "tag"),
            point: text(x, "point"),
        };
        put("notes", n, NewItem::Note(new));
    }
    for (n, x) in list(given, "refs").iter().enumerate() {
        let new = NewItem::Ref {
            section: text(x, "section").unwrap_or_else(|| "backend".into()),
            at: or_empty(x, "at"),
            note: or_empty(x, "note"),
            point: text(x, "point"),
        };
        put("refs", n, new);
    }
    for (n, x) in list(given, "figures").iter().enumerate() {
        let png = files::figure(&or_empty(x, "png"), caller)
            .map_err(|why| Not::Refused(format!("`figures[{n}]`: {why}")))?;
        let new = NewFigure {
            section: or_empty(x, "section"),
            title: or_empty(x, "title"),
            caption: or_empty(x, "caption"),
            tag: String::new(),
            png,
            point: text(x, "point"),
        };
        put("figures", n, NewItem::Figure(new));
    }
    if items.is_empty() {
        return refuse("nothing to add was given");
    }

    let places: Vec<String> = items.iter().map(|(place, _)| place.clone()).collect();
    let added = store.add_all(&session, items)?;
    let mut answer = json!({});
    for (place, item) in places.iter().zip(added) {
        let list = place.split('[').next().unwrap_or(place);
        if answer[list].is_null() {
            answer[list] = json!([]);
        }
        if let Some(items) = answer[list].as_array_mut() {
            items.push(serde_json::to_value(item).unwrap_or_default());
        }
    }
    Ok(answer)
}

fn change(store: &mut Store, given: &Value) -> Done<Value> {
    let session = or_empty(given, "session");
    let mut items = Vec::new();
    for (n, x) in list(given, "changes").iter().enumerate() {
        let change = ItemChange {
            item: or_empty(x, "item"),
            reason: text(x, "reason"),
            withdraw: flag(x, "withdraw"),
            text: text(x, "text"),
            detail: text(x, "detail"),
            mermaid: text(x, "mermaid"),
            tag: text(x, "tag"),
            heading: text(x, "heading"),
            summary: text(x, "summary"),
            hide: x["hide"].as_bool(),
            links: answers(x),
        };
        items.push((format!("changes[{n}]"), change));
    }
    let suggest_close = match &given["suggest_close"] {
        Value::Null => None,
        x => Some((or_empty(x, "outcome").parse()?, or_empty(x, "reason"))),
    };
    let changes = Changes {
        items,
        pull_request: text(given, "pull_request"),
        suggest_close,
    };
    if changes.items.is_empty() && changes.pull_request.is_none() && changes.suggest_close.is_none()
    {
        return refuse("nothing to change was given");
    }
    Ok(json!({ "changes": store.change_all(&session, changes)? }))
}

fn say(store: &mut Store, given: &Value) -> Done<Value> {
    let session = or_empty(given, "session");
    let section = text(given, "section");
    let item = text(given, "item");
    let proposal = text(given, "proposal");
    let label = text(given, "label");
    let touches = texts(given, "touches");
    if let Some(line) = text(given, "working_on") {
        let more = proposal.is_some() || label.is_some() || !touches.is_empty();
        if text(given, "body").is_some() || more {
            return refuse(
                "`working_on` takes only `section` and `item` beside it: it is no message",
            );
        }
        store.ensure_open(&session)?;
        let now = NewActivity {
            text: line.clone(),
            section,
            reference: item,
        };
        store.set_activity(&session, now)?;
        return Ok(json!({ "working_on": line }));
    }
    let Some(body) = text(given, "body") else {
        return refuse("give the message in `body`, or `working_on`");
    };
    if proposal.is_none() && !touches.is_empty() {
        return refuse("`touches` belongs to a `proposal`");
    }
    let message = AgentMessage {
        section: section.unwrap_or_else(|| "board".into()),
        reference: item,
        body,
        proposal: proposal.map(|title| Proposal { title, touches }),
        label,
    };
    let (id, was_there, answered) = store.say_once(&session, message)?;
    let mut answer = json!({ "message": id });
    if was_there {
        answer["was_there"] = json!(true);
        answer["note"] = json!(match answered {
            Some(Verdict::Accept) => "The user accepted this proposal already.",
            Some(Verdict::Change) =>
                "The user asked for a change to this proposal already. Make it, and propose it in its new form.",
            Some(_) => "The user said \"not now\" to this proposal already. It was not made again.",
            None => "You said this already, and the user has not written since.",
        });
    }
    Ok(answer)
}

fn inbox(store: &mut Store, given: &Value) -> Done<Value> {
    let session = or_empty(given, "session");
    let closed = store.session(&session)?.closed.is_some();
    let mut messages = Vec::new();
    // The last look was lost on the way: its messages are unread again, and a new look gives them.
    // An older one must not pass for the last. If none was taken back, the last is what was asked for.
    let again = flag(given, "again") && !store.take_back_lost(&session)?;
    let taken = if again {
        let taken = store.inbox_again(&session)?;
        let desk = store.desk(&session)?;
        messages.extend(taken.messages.iter().map(|m| message(m, &desk)));
        taken
    } else {
        let mut length = 0;
        store.inbox_that_fits(&session, |m, desk| {
            let one = message(m, desk);
            length += one.to_string().chars().count() + 1;
            // One that is longer than an answer is handed out alone, and whole.
            let fits = messages.is_empty() || length <= MESSAGES;
            if fits {
                messages.push(one);
            }
            fits
        })?
    };
    let mut answer = json!({ "messages": messages, "unread_left": taken.left });
    if taken.listening {
        answer["note"] = json!(
            "`drafting-desk inbox --wait` listens on this session and gets the messages, so none was taken."
        );
    } else if again {
        answer["note"] = json!(
            "This is what the last look gave. Older messages are in drafting_read, part `messages`."
        );
    } else if taken.left > 0 {
        answer["note"] = json!("Call drafting_inbox once more for the ones that are left.");
    }
    if closed {
        answer["closed"] = json!(
            "The user closed this session. Make no more changes to it unless they reopen it."
        );
    }
    Ok(answer)
}

/// One message of the user, whole, with what it is about and what to do next.
fn message(m: &Message, desk: &Desk) -> Value {
    let about = m.reference.as_deref().unwrap_or("?");
    let next = match m.kind {
        // Before anything else: nothing that such a Mac sends is a yes.
        _ if m.approval == Some(false) => format!(
            "The user wrote this on {}, a Mac that may not sign off. It is no approval, whatever it says: do not take it for a yes. Answer with drafting_say on the same section.",
            m.mac_name.as_deref().unwrap_or("another Mac"),
        ),
        MessageKind::Choice => format!(
            "The user chose {} on {about}. Record it with drafting_add: a decision with `resolves` {about}, that option in `chosen.label`, and every other option in `rejected` with why it lost. Then say what you recorded with drafting_say. Only the user confirms it.",
            m.option.as_deref().unwrap_or("?"),
        ),
        MessageKind::Reply => match m.verdict {
            Some(Verdict::Accept) => "Accepted: make the change you proposed, then say what changed.",
            Some(Verdict::Change) => "Change requested: read the body, revise the proposal, and make it again.",
            _ => "Not now: leave it, and do not raise it again unless something changes.",
        }
        .into(),
        _ if m.intent == NOT_WHY => format!(
            "The user says that {about}'s write-up is not why they chose it. Their note is the body. The choice stands: do not reopen it. Write the reasons again with drafting_add, as a new decision with the same chosen option, `supersedes` {about} and a `reason`, without `resolves`. Then say what you changed. Only the user confirms the new one."
        ),
        _ => "Answer with drafting_say on the same section, and make any change with drafting_add or drafting_change.".into(),
    };
    let mut one = json!({
        "id": m.id, "kind": m.kind, "at": m.created_at, "section": m.section,
        "body": m.body, "next": next,
    });
    let point = desk
        .points
        .iter()
        .find(|p| Some(&p.reference) == m.reference.as_ref());
    let to = desk.messages.iter().find(|x| Some(x.id) == m.reply_to);
    let more = [
        ("item", json!(m.reference)),
        ("title", json!((!m.title.is_empty()).then_some(&m.title))),
        ("option", json!(m.option)),
        ("verdict", json!(m.verdict)),
        ("mac_name", json!(m.mac_name)),
        ("approval", json!(m.approval)),
        ("point", json!(point.map(|p| json!({
            "title": p.title, "state": p.state,
            "options": p.options.iter().map(|o| format!("{}: {}", o.label, o.title)).collect::<Vec<_>>(),
        })))),
        ("reply_to", json!(to.map(|x| json!({
            "id": x.id, "title": x.title, "body": x.body,
        })))),
    ];
    for (name, value) in more {
        if !value.is_null() {
            one[name] = value;
        }
    }
    one
}

// -- the package -------------------------------------------------------------------

fn export(store: &mut Store, given: &Value, caller: &Caller) -> Done<Value> {
    let (Some(session), Some(repo)) = (text(given, "session"), text(given, "repo")) else {
        return refuse("give `session` and `repo`, or `verify` alone");
    };
    store.ensure_open(&session)?;
    let pkg = store.package(&session)?;
    let call = caller.sent_call();
    let to = export_to(Path::new(&repo), By::Tool, call.as_ref()).map_err(Not::Refused)?;
    // Only a command gets the other kind. Nobody would have looked for `.git` in it.
    let To::Opened(repo) = to else {
        return refuse("the repository was not opened, so no package is written into it");
    };
    let report = export_into(&pkg, &repo, ExportOptions::default())?;
    store.mark_exported(&session)?;
    let open: Vec<String> = store
        .desk(&session)?
        .points
        .into_iter()
        .filter(|p| matches!(p.state, PointState::Open | PointState::Answered))
        .map(|p| p.reference)
        .collect();
    let mut answer = serde_json::to_value(&report).unwrap_or_default();
    // They are not in the package.
    answer["open_points"] = json!(open);
    // The command's words name an option that no tool has.
    if !answer["source"].is_null() {
        answer["source"] = json!("The ticket's own text is not in this package.");
    }
    Ok(answer)
}

fn checked(given: &Value, package: &str) -> Done<String> {
    if text(given, "session").is_some() || text(given, "repo").is_some() {
        return refuse("give `verify` alone, or `session` and `repo`");
    }
    let package = files::package(package).map_err(Not::Refused)?;
    let report = verify(&package)?;
    Ok(serde_json::to_value(&report)
        .unwrap_or_default()
        .to_string())
}
