//! Which Mac a page request comes from, and what may be changed from there.
//!
//! The Millryte app passes on the pages of a joined Mac, with the header `Millryte-Caller`. The
//! header can only take rights away: every change still needs the sign-in. A request without it was
//! made on this Mac.

use std::path::PathBuf;

use axum::body::Body;
use axum::http::{HeaderMap, Response, StatusCode};
use drafting_desk_store::caller;
use drafting_desk_store::util::json_said_once;
use drafting_desk_store::{Caller, Mac};
use serde_json::Value;

use crate::{problem, AppState};

pub const HEADER: &str = "millryte-caller";

#[derive(Clone)]
pub struct From {
    pub who: Option<Caller>,
    /// Whether the request may change something.
    pub acts: bool,
}

tokio::task_local! {
    /// The request that is being answered. Set in one place, for every route.
    pub static FROM: From;
}

/// This Mac by `mac.json`, if it has the records of several. An error says why no store may be
/// used here.
fn by_file(file: &Option<PathBuf>) -> Result<Option<Mac>, String> {
    file.as_ref().map_or(Ok(None), |f| caller::this_mac(f))
}

/// The same, or by the start line where `mac.json` is not read. That file is read again each time,
/// so its name is the newer one.
pub fn this_mac(started: &Option<Mac>, file: &Option<PathBuf>) -> Result<Option<Mac>, String> {
    match (by_file(file)?, started) {
        (Some(f), Some(s)) if f.id != s.id => Err(
            "The start line and Millryte's mac.json name two different Macs. Nothing was done."
                .into(),
        ),
        (found, started) => Ok(found.or(started.clone())),
    }
}

/// Who asks, or the refusal of a request that does not say it clearly.
pub fn who(state: &AppState, headers: &HeaderMap) -> Result<Option<Caller>, Box<Response<Body>>> {
    let mac = this_mac(&state.mac, &state.mac_file)
        .map_err(|e| Box::new(problem(StatusCode::SERVICE_UNAVAILABLE, &e)))?;
    let mut said = headers.get_all(HEADER).iter();
    let caller = match (said.next(), said.next()) {
        (None, _) => return Ok(mac.map(Caller::on)),
        (Some(one), None) => one
            .to_str()
            .map_err(|e| e.to_string())
            .and_then(Caller::read)
            .and_then(|c| c.held_against(by_file(&state.mac_file)?.as_ref())),
        _ => Err("it stands there twice".into()),
    };
    caller.map(Some).map_err(|why| {
        Box::new(problem(
            StatusCode::BAD_REQUEST,
            &format!("Millryte-Caller cannot be used ({why}). Nothing was done."),
        ))
    })
}

/// The caller to note with what this request changes.
pub fn writes() -> Option<Caller> {
    FROM.try_with(|f| f.who.clone().filter(|_| f.acts))
        .ok()
        .flatten()
}

/// Whether a change is a decision of the user. **Everything is, except what is listed here**, so a
/// route that is added later is refused until somebody puts it here.
fn decides(path: &str, body: &[u8]) -> Result<bool, &'static str> {
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    Ok(match parts[..] {
        ["use"] | ["api", "auth"] => false,
        ["api", "projects", _, "questions"] => false,
        // One that stands is an answer, such as "Not yet".
        ["api", "sessions", _, "messages"] => {
            let v = std::str::from_utf8(body)
                .ok()
                .and_then(|b| json_said_once(b).ok())
                .filter(Value::is_object)
                .ok_or("Send one JSON object, with nothing in it twice.")?;
            v.get("stands").is_some_and(|s| *s != Value::Bool(false))
        }
        _ => true,
    })
}

/// The refusal of a decision from a Mac that has not the right to sign off.
pub fn no_right(
    state: &AppState,
    who: Option<&Caller>,
    path: &str,
    body: &[u8],
) -> Option<Response<Body>> {
    let who = who.filter(|w| !w.may_sign_off())?;
    match decides(path, body) {
        Ok(false) => None,
        Ok(true) => Some(problem(StatusCode::FORBIDDEN, &why(state, who))),
        Err(e) => Some(problem(StatusCode::BAD_REQUEST, e)),
    }
}

fn why(state: &AppState, who: &Caller) -> String {
    let records = this_mac(&state.mac, &state.mac_file).ok().flatten();
    let there = match records.as_ref().and_then(|m| m.name.as_deref()) {
        Some(name) => format!("{name}, the Mac with the records"),
        None => "the Mac with the records".into(),
    };
    format!(
        "{} may not confirm, choose or answer. That right is switched on in Millryte on {there}.",
        who.mac.called()
    )
}

/// Why the page being answered may show no button that decides, or `None` if it may.
pub fn may_not_decide(state: &AppState) -> Option<String> {
    let from = FROM.try_with(Clone::clone).ok()?;
    let who = from.who.filter(|w| !w.may_sign_off())?;
    Some(why(state, &who))
}

#[cfg(test)]
mod tests {
    use super::decides;

    #[test]
    fn a_change_is_a_decision_unless_it_is_listed() {
        for path in ["/use", "/api/auth", "/api/projects/p/questions"] {
            assert_eq!(decides(path, b""), Ok(false), "{path}");
        }
        for path in [
            "/api/sessions/s/something-new",
            "/api/sessions/s/messages/",
            "/api/sessions/s/messages/1/reply",
            "/api//auth",
            "/API/auth",
            "/",
            "",
        ] {
            assert_eq!(decides(path, b"{}"), Ok(true), "{path}");
        }
        let message = |body: &str| decides("/api/sessions/s/messages", body.as_bytes());
        for body in [r#"{"body":"x"}"#, r#"{"stands":false}"#] {
            assert_eq!(message(body), Ok(false), "{body}");
        }
        for body in [
            r#"{"stands":true}"#,
            r#"{"stands":null}"#,
            r#"{"stands":0}"#,
            r#"{"st\u0061nds":"x"}"#,
        ] {
            assert_eq!(message(body), Ok(true), "{body}");
        }
        for body in ["", "[]", "true", r#"{"stands":false,"stands":true}"#] {
            assert!(message(body).is_err(), "{body}");
        }
    }
}
