//! The local server: the JSON API and the dashboard, from one binary.
//!
//! **Reading is open, confirming is the developer's.** Every `GET` answers anyone on this
//! machine, because a package is going into a repository anyway. With `serve --hostname`
//! that becomes anyone who can reach the proxy in front: this server cannot tell them
//! apart, so the proxy should listen on loopback only. Every `POST` needs:
//!
//! 1. a `Host` header naming this server on loopback, or the one exact name given to
//!    `serve --hostname` (stops DNS rebinding),
//! 2. an `Origin` header naming this server, with a JSON content type (stops cross-site
//!    requests from any other page in the developer's browser), and
//! 3. for confirming, closing or reopening a session, and for anything the developer says (a message, an answer to an
//!    open point, a verdict on a proposal), the developer cookie.
//!
//! The browser gets the cookie by trading the **sign-in token**, once. The token is made
//! when the server starts, lives only in memory, and is spent on first use, so a copy
//! left in browser history or a process listing is worthless afterwards. The cookie is a
//! separate random value, not the token. `drafting-desk serve` hands the token only to a
//! person: printed to a terminal and opened in their browser, never from a
//! non-interactive shell.
//!
//! **Confirming binds to what was shown.** Each confirm carries the content hash the
//! dashboard displayed; if the item changed since, the store refuses the whole request.
//!
//! **With the Millryte app** (`serve --from-app`, see [`app`]) the server answers at its own
//! address, `http://drafting-desk.localhost:<port>`. A page opened at a loopback name is sent
//! there, and changes are refused at the loopback name. The app asks for each sign-in link,
//! and only the app gets it (see [`link`]).
//!
//! This is tamper-evident, not tamper-proof: an agent running as the developer can do
//! anything the developer can. What it cannot do is confirm by accident, through the
//! documented interface, or with one `curl`.

pub mod app;
pub mod assets;
mod from;
pub mod link;

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, Response, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::routing::{get, post};
use axum::Router;
use drafting_desk_store::{
    ChangeAnswer, DeveloperMessage, Mac, Place, Store, StoreError, Verdict, WithdrawalAnswer,
    Written,
};
use serde_json::{json, Value};

pub const COOKIE: &str = "dd_developer";

#[derive(Clone)]
pub struct Config {
    pub db: PathBuf,
    pub port: u16,
    /// One more name to answer to, forwarded over https by a proxy on this machine.
    /// See [`hostname`]. The listener still binds 127.0.0.1 only.
    pub hostname: Option<String>,
    /// The one-time sign-in token. See [`new_token`].
    pub token: String,
    /// Recorded on each confirmation as `confirmed_by`.
    pub developer: String,
    /// Millryte's `mac.json`, which says whether this Mac has the records of several. `None` in
    /// safe mode.
    pub mac_file: Option<PathBuf>,
}

/// This tool's name in the agreement with the Millryte app.
pub const TOOL: &str = "drafting-desk";
/// The version of that agreement this server follows.
pub const AGREEMENT: i64 = 1;
/// How long a sign-in link made for the app works.
pub const LINK_LIFE: Duration = Duration::from_secs(60);

/// A sign-in token that has not been used.
struct Token {
    value: String,
    /// `None` for the one link of a run by hand, which works until it is used.
    until: Option<Duration>,
}

struct AppState {
    port: u16,
    /// With the app: this server's own `Host`, `drafting-desk.localhost:<port>`.
    own: Option<String>,
    hostname: Option<String>,
    /// The store file, as the About panel shows it.
    db: PathBuf,
    /// When this server started, RFC 3339 UTC.
    started_at: String,
    developer: String,
    store: Mutex<Store>,
    /// The front page's two lists, on a connection of their own: they read every session, and
    /// nothing else has to wait for that. See [`aside`].
    lists: Mutex<Lists>,
    /// Sign-in tokens nobody has used yet.
    tokens: Mutex<Vec<Token>>,
    /// Cookie values handed out this run.
    sessions: Mutex<HashSet<String>>,
    /// `false` while the app updates: every change made on the page is refused.
    changes: AtomicBool,
    /// When a person last typed or clicked on a page, and whether text was left unsent.
    page_use: Mutex<(Option<String>, bool)>,
    /// This Mac, if the app said in its start line that it has the records of several.
    mac: Option<Mac>,
    mac_file: Option<PathBuf>,
}

/// The front page asks for its lists every few seconds. Each is made again only after a write.
struct Lists {
    /// Only read from. Its own writes would go unnoticed, see [`Store::others_wrote`].
    store: Store,
    sessions: Option<(i64, Value)>,
    projects: Option<(i64, Value)>,
}

/// The list as it was last made, or made anew if the store was written to since.
fn list(
    store: &Store,
    kept: &mut Option<(i64, Value)>,
    make: impl FnOnce(&Store) -> Result<Value, StoreError>,
) -> Result<Value, StoreError> {
    store.at_once(|s| {
        s.unchanged()?;
        let now = s.others_wrote()?;
        match kept {
            Some((then, v)) if *then == now => Ok(v.clone()),
            _ => {
                let v = make(s)?;
                *kept = Some((now, v.clone()));
                Ok(v)
            }
        }
    })
}

/// Time that goes on while the Mac sleeps, which `Instant` does not. Setting the clock does
/// not move it.
fn clock() -> Duration {
    // SAFETY: fills in the struct it is given. It cannot fail for this clock.
    unsafe {
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t);
        Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    /// Note the Mac that rows without a Mac belong to. Before anything is answered: a page server
    /// that nobody uses has to do it too. Not while changes are off, which leaves the store as it is.
    fn note_this_mac(&self) -> Result<(), StoreError> {
        match from::this_mac(&self.mac, &self.mac_file).map_err(StoreError::Invalid)? {
            Some(mac) => lock(&self.store).note_mac(&mac, true),
            None => Ok(()),
        }
    }

    fn new(
        cfg: Config,
        own: Option<String>,
        tokens: Vec<Token>,
        mac: Option<Mac>,
    ) -> Result<AppState, StoreError> {
        let store = Store::open(&cfg.db)?;
        let lists = Lists {
            store: Store::open(&cfg.db)?,
            sessions: None,
            projects: None,
        };
        Ok(AppState {
            port: cfg.port,
            own,
            hostname: cfg.hostname,
            db: cfg.db.canonicalize().unwrap_or(cfg.db),
            started_at: drafting_desk_store::util::now(),
            developer: cfg.developer,
            store: Mutex::new(store),
            lists: Mutex::new(lists),
            tokens: Mutex::new(tokens),
            sessions: Mutex::new(HashSet::new()),
            changes: AtomicBool::new(true),
            page_use: Mutex::new((None, false)),
            mac,
            mac_file: cfg.mac_file,
        })
    }

    /// Where the page is opened when it is not opened at a name.
    fn address(&self) -> String {
        match &self.own {
            Some(own) => format!("http://{own}"),
            None => format!("http://127.0.0.1:{}", self.port),
        }
    }

    /// Make a sign-in token that works once, for `life`.
    fn new_token_for(&self, life: Duration) -> std::io::Result<String> {
        let value = new_token()?;
        let mut tokens = lock(&self.tokens);
        let now = clock();
        tokens.retain(|t| t.until.is_none_or(|u| u > now));
        tokens.push(Token {
            value: value.clone(),
            until: Some(now + life),
        });
        Ok(value)
    }

    fn drop_token(&self, value: &str) {
        lock(&self.tokens).retain(|t| t.value != value);
    }

    /// Spend a token: true once, and only while it still works.
    fn spend_token(&self, offered: &str) -> bool {
        let mut tokens = lock(&self.tokens);
        let now = clock();
        let found = tokens.iter().position(|t| {
            t.until.is_none_or(|u| u > now)
                && constant_time_eq(offered.as_bytes(), t.value.as_bytes())
        });
        found.map(|i| tokens.remove(i)).is_some()
    }

    /// How to get a sign-in link, for whoever has none.
    fn how_to_sign_in(&self) -> &'static str {
        match self.own {
            Some(_) => "Click Drafting Desk in the Millryte menu.",
            None => "Open the dashboard from the link `drafting-desk serve` gave you.",
        }
    }

    /// What to do once a newer version has upgraded the store. The Millryte app stops its own
    /// desk before it updates it, so there a program from elsewhere did it, and the app's
    /// refuses the store after a restart as well.
    fn after_an_upgrade(&self) -> &'static str {
        match self.own {
            Some(_) => "A newer version of Drafting Desk changed the data, so this one can no longer use it. Update Millryte, then click Drafting Desk in its menu.",
            None => "Drafting Desk was updated while it was running. Restart Drafting Desk, then sign in with the new link.",
        }
    }
}

/// 32 random bytes from the OS, hex encoded.
pub fn new_token() -> std::io::Result<String> {
    use std::io::Read;
    let mut buf = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// The token the e2e test hands in through the environment. Compiled only with the `e2e`
/// feature; a release binary always makes its own.
#[cfg(feature = "e2e")]
pub fn e2e_token() -> Option<String> {
    std::env::var("DRAFTING_DESK_E2E_TOKEN")
        .ok()
        .filter(|t| t.len() >= 16)
}

#[cfg(not(feature = "e2e"))]
pub fn e2e_token() -> Option<String> {
    None
}

/// One exact name to answer to as well as the address. Not a URL, a port or a wildcard, and
/// not `localhost` or an IP address: those are this server itself, which does not speak https.
pub fn hostname(raw: &str) -> Result<String, String> {
    let label = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let name = raw.to_ascii_lowercase();
    // No real name ends in a number, so this refuses 127.0.0.1 and short forms like 127.1.
    let numeric = |l: &str| l.chars().all(|c| c.is_ascii_digit()) || l.starts_with("0x");
    let is_address = name.rsplit('.').next().is_some_and(numeric);
    if name.len() <= 253 && name != "localhost" && !is_address && name.split('.').all(label) {
        Ok(name)
    } else {
        Err("give one plain name, such as app.example.local".into())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn router(cfg: Config) -> Result<Router, StoreError> {
    let token = Token {
        value: cfg.token.clone(),
        until: None,
    };
    let state = AppState::new(cfg, None, vec![token], None)?;
    state.note_this_mac()?;
    Ok(routes(Arc::new(state)))
}

fn routes(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/use", post(page_used))
        .route("/api/sessions", get(list_sessions))
        .route("/api/projects", get(list_projects))
        .route("/api/projects/{slug}", get(get_project))
        .route("/api/projects/{slug}/preview", get(preview_project))
        .route("/api/projects/{slug}/linear", get(get_linear))
        .route("/api/projects/{slug}/linear/{area}", get(get_area_linear))
        .route("/api/projects/{slug}/questions", post(raise_question))
        .route(
            "/api/projects/{slug}/questions/{reference}/answer",
            post(answer_question),
        )
        .route("/api/sessions/{slug}", get(get_package))
        .route("/api/whoami", get(whoami))
        .route("/api/about", get(about))
        .route("/api/auth", post(auth))
        .route("/api/sessions/{slug}/confirm", post(confirm))
        .route("/api/sessions/{slug}/changes", post(agree_to_edits))
        .route("/api/sessions/{slug}/changes/{id}", post(answer_change))
        .route("/api/sessions/{slug}/close", post(close))
        .route("/api/sessions/{slug}/reopen", post(reopen))
        .route("/api/sessions/{slug}/desk", get(get_desk))
        .route("/api/sessions/{slug}/figures/{reference}", get(get_figure))
        .route("/api/sessions/{slug}/messages", post(post_message))
        .route("/api/sessions/{slug}/messages/{id}/reply", post(reply))
        .route(
            "/api/sessions/{slug}/points/{reference}/choose",
            post(choose),
        )
        .route(
            "/api/sessions/{slug}/points/{reference}/heard/{id}",
            post(answer_heard),
        )
        .route(
            "/api/sessions/{slug}/points/{reference}/withdrawal/{id}",
            post(answer_withdrawal),
        )
        .route(
            "/api/sessions/{slug}/decisions/{reference}/not-why",
            post(not_why),
        )
        .fallback(get(static_file))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// Bind on loopback and serve until the process ends. `ready` is called with the bound
/// address once the listener is up.
pub fn serve(cfg: Config, ready: impl FnOnce(SocketAddr)) -> std::io::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()?;
    rt.block_on(async move {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", cfg.port)).await?;
        let addr = listener.local_addr()?;
        let cfg = Config {
            port: addr.port(),
            ..cfg
        };
        let app = router(cfg).map_err(|e| std::io::Error::other(e.to_string()))?;
        ready(addr);
        axum::serve(listener, app).await
    })
}

// ---------------------------------------------------------------------------- guard

fn allowed_origin(port: u16, name: Option<&str>, value: &str) -> bool {
    value == format!("http://127.0.0.1:{port}")
        || value == format!("http://localhost:{port}")
        || name.is_some_and(|n| value == format!("https://{n}"))
}

fn allowed_host(port: u16, name: Option<&str>, value: &str) -> bool {
    value == format!("127.0.0.1:{port}")
        || value == format!("localhost:{port}")
        || name == Some(value)
}

/// Who a request says it is for, by its whole `Host`.
enum Asked {
    /// This server, at a name where changes may be made.
    Here,
    /// This Mac by a shared name, while the app gives this server a name of its own.
    Loopback,
    Other,
}

impl AppState {
    fn asked(&self, host: &str) -> Asked {
        let name = self.hostname.as_deref();
        let Some(own) = &self.own else {
            return match allowed_host(self.port, name, host) {
                true => Asked::Here,
                false => Asked::Other,
            };
        };
        if host == own || name == Some(host) {
            Asked::Here
        } else if ["127.0.0.1", "localhost", "[::1]"]
            .iter()
            .any(|h| host == format!("{h}:{}", self.port))
        {
            Asked::Loopback
        } else {
            Asked::Other
        }
    }

    /// Whether a change asked for at `host` comes from this server's own page there.
    fn origin_fits(&self, host: &str, origin: &str) -> bool {
        match &self.own {
            None => allowed_origin(self.port, self.hostname.as_deref(), origin),
            Some(own) if host == own => origin == format!("http://{own}"),
            Some(_) => origin == format!("https://{host}"),
        }
    }

    /// The same server at the name a person gave it in the app, for a page opened at the server's
    /// own address. The app signs them in at that name, and a browser keeps a sign-in for one
    /// address only. None for another Mac's page: there, the name may not lead here.
    fn signs_in_at(&self, headers: &HeaderMap) -> Option<String> {
        let host = headers.get(header::HOST)?.to_str().ok()?;
        let own = self.own.as_deref()?;
        let name = self.hostname.as_deref()?;
        (host == own && !headers.contains_key(from::HEADER)).then(|| format!("https://{name}"))
    }

    /// The `Origin` of a page at this server's own address that asks at the name, and of no other.
    fn asked_by_own_page(&self, headers: &HeaderMap) -> Option<HeaderValue> {
        let host = headers.get(header::HOST)?.to_str().ok()?;
        let origin = headers.get(header::ORIGIN)?;
        let own = format!("http://{}", self.own.as_deref()?);
        (self.hostname.as_deref() == Some(host) && origin.as_bytes() == own.as_bytes())
            .then(|| origin.clone())
    }

    fn names(&self) -> String {
        match (&self.own, &self.hostname) {
            (Some(own), Some(name)) => format!("This server only answers to {own} and {name}."),
            (Some(own), None) => format!("This server only answers to {own}."),
            _ => "This server only answers to 127.0.0.1, localhost and the name given to serve --hostname.".into(),
        }
    }
}

/// Answered whatever `changes` says: neither changes a record.
const NOT_CHANGES: [&str; 2] = ["/api/auth", "/use"];

/// The answer to a request that does not get past the door, or `None` for one that does.
fn turned_away(state: &AppState, req: &Request<Body>) -> Option<Response<Body>> {
    let header = |name| {
        req.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
    };
    let host = header(header::HOST);
    // By hand, only a POST can change anything: the routes take nothing else.
    let acts = match state.own {
        None => req.method() == Method::POST,
        Some(_) => req.method() != Method::GET && req.method() != Method::HEAD,
    };
    match state.asked(host) {
        Asked::Here => {}
        Asked::Other => return Some(problem(StatusCode::MISDIRECTED_REQUEST, &state.names())),
        Asked::Loopback if req.method() == Method::GET => return Some(to_own_address(state, req)),
        Asked::Loopback => {
            return Some(problem(
                StatusCode::FORBIDDEN,
                &format!("Nothing can be changed here. Use {}.", state.address()),
            ))
        }
    }
    if acts {
        if !state.origin_fits(host, header(header::ORIGIN)) {
            return Some(problem(
                StatusCode::FORBIDDEN,
                "Only the Drafting Desk dashboard can do that.",
            ));
        }
        if !header(header::CONTENT_TYPE).starts_with("application/json") {
            return Some(problem(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Send JSON."));
        }
        return changes_off(state, req.uri().path());
    }
    None
}

/// The refusal of a change while the app says that changes are off.
fn changes_off(state: &AppState, path: &str) -> Option<Response<Body>> {
    if state.changes.load(Ordering::SeqCst) || NOT_CHANGES.contains(&path) {
        return None;
    }
    let mut res = problem(
        StatusCode::SERVICE_UNAVAILABLE,
        "updating, try again in a moment",
    );
    res.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    Some(res)
}

/// The largest body a request may have. The same as axum's own limit.
const BODY_LIMIT: usize = 2 * 1024 * 1024;

async fn guard(
    State(state): State<Arc<AppState>>,
    mut req: Request<Body>,
    next: Next,
) -> Response<Body> {
    if let Some(no) = turned_away(&state, &req) {
        return no;
    }
    let who = match from::who(&state, req.headers()) {
        Ok(who) => who,
        Err(no) => return *no,
    };
    let acts = req.method() != Method::GET && req.method() != Method::HEAD;
    if req.method() == Method::POST {
        // The body can be slow to come, and changes can be turned off meanwhile. So wait for
        // all of it, then look again: nothing after this waits.
        let (head, body) = req.into_parts();
        let Ok(body) = axum::body::to_bytes(body, BODY_LIMIT).await else {
            return problem(
                StatusCode::PAYLOAD_TOO_LARGE,
                "That is too long, or was cut off.",
            );
        };
        if let Some(no) = changes_off(&state, head.uri.path()) {
            return no;
        }
        if let Some(no) = from::no_right(&state, who.as_ref(), head.uri.path(), &body) {
            return no;
        }
        req = Request::from_parts(head, Body::from(body));
    } else if acts {
        if let Some(no) = from::no_right(&state, who.as_ref(), req.uri().path(), b"") {
            return no;
        }
    }
    let from = from::From { who, acts };
    let mut res = from::FROM.scope(from, next.run(req)).await;
    let h = res.headers_mut();
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    res
}

/// The same page at this server's own address. Not a lasting redirect: a browser would
/// still follow it when the desk is run by hand, where the loopback name is the address.
fn to_own_address(state: &AppState, req: &Request<Body>) -> Response<Body> {
    let path = req.uri().path_and_query().map_or("/", |p| p.as_str());
    let Ok(to) = HeaderValue::from_str(&format!("{}{path}", state.address())) else {
        return problem(StatusCode::BAD_REQUEST, "That address cannot be read.");
    };
    let mut res = problem(StatusCode::TEMPORARY_REDIRECT, "This page has moved.");
    res.headers_mut().insert(header::LOCATION, to);
    res
}

fn is_developer(state: &AppState, headers: &HeaderMap) -> bool {
    let sessions = lock(&state.sessions);
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .any(|(k, v)| {
            k == COOKIE
                && sessions
                    .iter()
                    .any(|s| constant_time_eq(v.as_bytes(), s.as_bytes()))
        })
}

// ------------------------------------------------------------------------- responses

fn json_response(status: StatusCode, v: Value) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(serde_json::to_vec(&v).unwrap_or_default()))
        .unwrap()
}

fn problem(status: StatusCode, message: &str) -> Response<Body> {
    json_response(status, json!({ "error": message }))
}

fn store_error(state: &AppState, e: StoreError) -> Response<Body> {
    if let StoreError::Upgraded = e {
        return problem(StatusCode::SERVICE_UNAVAILABLE, state.after_an_upgrade());
    }
    let status = match &e {
        StoreError::NotFound(_) => StatusCode::NOT_FOUND,
        StoreError::Changed(_) | StoreError::Closed { .. } => StatusCode::CONFLICT,
        StoreError::Sql(_) | StoreError::Io(_) | StoreError::Json(_) => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    problem(status, &e.to_string())
}

fn with_store<T>(
    state: &AppState,
    f: impl FnOnce(&mut Store) -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    let mut store = lock(&state.store);
    // A newer version can upgrade the store while this one runs. It cannot know what it would
    // break or misread, so from then on it refuses. A write asks again under its own lock.
    store.unchanged()?;
    // Only what is changed on a page is noted. Reading one writes nothing.
    store.work_for(from::writes().as_ref(), true)?;
    f(&mut store)
}

// ------------------------------------------------------------------------ the app's own

/// `GET /health`: whether the store can be read, and what is in it. No sign-in, and
/// nothing a person or an agent wrote.
async fn health(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response<Body> {
    let mut res = health_of(&state);
    // This server's own page may read it at the other name, to see whether that leads here.
    if let Some(own) = state.asked_by_own_page(&headers) {
        let h = res.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, own);
        h.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    res
}

fn health_of(state: &AppState) -> Response<Body> {
    // Also of a newer version: the number is what the app asks for.
    let read = (|s: &Store| {
        // The open store can go on answering from memory after its file is damaged or gone,
        // so the file is read afresh as well. Through SQLite: closing a plain open of the
        // file would drop the locks SQLite holds on it.
        if drafting_desk_store::schema::version_at(&state.db)?.is_none() {
            return Err(StoreError::Invalid("the store's file is gone".into()));
        }
        Ok::<_, StoreError>((s.version()?, s.counts()?, s.old_rows_mac()?))
    })(&lock(&state.store));
    let (last_use, unsent) = lock(&state.page_use).clone();
    let mut v = json!({
        "agreement": AGREEMENT,
        "tool": TOOL,
        "version": env!("CARGO_PKG_VERSION"),
        "status": "ok",
        "pid": std::process::id(),
        "store": { "path": state.db.to_string_lossy() },
        "safe_mode": drafting_desk_store::util::safe_mode(),
        "changes": state.changes.load(Ordering::SeqCst),
        "last_use": last_use,
        "unsent": unsent,
    });
    match read {
        Ok((version, counts, old_rows_mac)) => {
            if from::this_mac(&state.mac, &state.mac_file).is_ok_and(|m| m.is_some()) {
                v["old_rows_mac"] = old_rows_mac.into();
            }
            v["store"]["version"] = version.into();
            v["store"]["counts"] = counts
                .into_iter()
                .map(|(name, n)| (name.to_string(), Value::from(n)))
                .collect::<serde_json::Map<_, _>>()
                .into();
            json_response(StatusCode::OK, v)
        }
        Err(e) => {
            v["status"] = "failing".into();
            v["error"] = format!("the store cannot be read: {e}").into();
            json_response(StatusCode::SERVICE_UNAVAILABLE, v)
        }
    }
}

/// `POST /use`: a page says that a person typed or clicked, and whether text is left
/// unsent: `{"unsent": true}`. No sign-in, because it changes no record.
async fn page_used(State(state): State<Arc<AppState>>, body: Bytes) -> Response<Body> {
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let Some(unsent) = v.get("unsent").and_then(Value::as_bool) else {
        return problem(StatusCode::BAD_REQUEST, "Send {\"unsent\": true}.");
    };
    *lock(&state.page_use) = (Some(drafting_desk_store::util::now()), unsent);
    Response::builder()
        .status(StatusCode::NO_CONTENT)
        .body(Body::empty())
        .unwrap()
}

// -------------------------------------------------------------------------- handlers

/// Make a list away from the server's one thread, so that nothing else waits for it.
async fn aside(
    state: Arc<AppState>,
    read: impl FnOnce(&mut Lists) -> Result<Value, StoreError> + Send + 'static,
) -> Response<Body> {
    let at = state.clone();
    match tokio::task::spawn_blocking(move || read(&mut lock(&at.lists))).await {
        Ok(Ok(v)) => json_response(StatusCode::OK, v),
        Ok(Err(e)) => store_error(&state, e),
        Err(_) => problem(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The list could not be read.",
        ),
    }
}

async fn list_sessions(State(state): State<Arc<AppState>>) -> Response<Body> {
    aside(state, |l| {
        list(&l.store, &mut l.sessions, |s| {
            Ok(json!({ "sessions": s.list_sessions()? }))
        })
    })
    .await
}

async fn list_projects(State(state): State<Arc<AppState>>) -> Response<Body> {
    aside(state, |l| {
        list(&l.store, &mut l.projects, |s| {
            Ok(json!({ "projects": s.list_projects()? }))
        })
    })
    .await
}

async fn get_project(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Response<Body> {
    let read = |s: &mut Store| Ok((s.project_view(&slug)?, s.project_writers(&slug)?));
    match with_store(&state, read) {
        Ok((p, writers)) => json_response(StatusCode::OK, with_writers(p, writers)),
        Err(e) => store_error(&state, e),
    }
}

/// The Linear mirror: every area's counts. Reads the desk only; nothing here calls Linear.
async fn get_linear(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Response<Body> {
    linear_mirror(&state, &slug, None)
}

/// The same, with one area's links and each ticket's last-read state.
async fn get_area_linear(
    State(state): State<Arc<AppState>>,
    Path((slug, area)): Path<(String, String)>,
) -> Response<Body> {
    linear_mirror(&state, &slug, Some(&area))
}

fn linear_mirror(state: &AppState, slug: &str, area: Option<&str>) -> Response<Body> {
    match with_store(state, |s| s.linear_mirror(slug, area)) {
        Ok(m) => json_response(
            StatusCode::OK,
            serde_json::to_value(m).unwrap_or(Value::Null),
        ),
        Err(e) => store_error(state, e),
    }
}

/// What `project export` would write now, file by file, with each file's readiness.
/// Writes nothing; the export stays on the CLI.
async fn preview_project(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Response<Body> {
    match with_store(&state, |s| s.preview_project(&slug)) {
        Ok(files) => json_response(StatusCode::OK, json!({ "files": files })),
        Err(e) => store_error(&state, e),
    }
}

/// The developer raises a question for its owner: `{"area": "versions", "question": "…",
/// "owner": "…", "keys": ["TRM:FR-T07"]}`. It is recorded as a draft `AREA-Qn`.
async fn raise_question(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let (Some(area), Some(question)) = (field(&v, "area"), field(&v, "question")) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"area\": \"versions\", \"question\": \"…\", \"owner\": \"…\", \"keys\": [\"KEY\"]}.",
        );
    };
    let owner = field(&v, "owner").unwrap_or_default();
    let keys: Vec<String> = v
        .get("keys")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    once(&state, many(format!("{slug} raise")), &v, |s| {
        let q = s.raise_question(&slug, &area, &question, &owner, keys)?;
        Ok(json!({ "question": q }))
    })
}

/// The developer answers a question: `{"answer": "…", "question": "<as shown>", "keys": [<as
/// shown>]}`. One that changed since is refused with 409. Recorded on the question and as
/// a ruling with the same ref, so the area agents can vary keys by it.
async fn answer_question(
    State(state): State<Arc<AppState>>,
    Path((slug, reference)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let Some(answer) = field(&v, "answer") else {
        return problem(StatusCode::BAD_REQUEST, "Send {\"answer\": \"…\"}.");
    };
    // As the store has them: not trimmed.
    let question = v.get("question").and_then(Value::as_str);
    let keys: Vec<String> = v
        .get("keys")
        .and_then(Value::as_array)
        .map(|k| {
            k.iter()
                .filter_map(|k| k.as_str().map(Into::into))
                .collect()
        })
        .unwrap_or_default();
    let by = state.developer.clone();
    let at = one(format!("{slug} answer {reference}"));
    once(&state, at, &v, |s| {
        let read = question.map(|q| (q, keys.as_slice()));
        let (q, r) = s.answer_question(&slug, &reference, &answer, &by, read)?;
        Ok(json!({ "question": q, "ruling": r }))
    })
}

/// Who wrote what, beside a record and not in it: a record is also what is exported. Left out
/// where no Mac was ever joined.
fn with_writers(
    record: impl serde::Serialize,
    writers: std::collections::BTreeMap<String, Written>,
) -> Value {
    let mut v = serde_json::to_value(record).unwrap_or(Value::Null);
    if !writers.is_empty() {
        v["writers"] = serde_json::to_value(writers).unwrap_or(Value::Null);
    }
    v
}

async fn get_package(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Response<Body> {
    // At once: a page counts an item as read by what it shows of both.
    let read = |s: &mut Store| {
        s.at_once(|s| Ok((s.package(&slug)?, s.writers(&slug)?, s.what_changed(&slug)?)))
    };
    match with_store(&state, read) {
        Ok((p, writers, changed)) => {
            let mut v = with_writers(p, writers);
            v["what_changed"] = serde_json::to_value(changed).unwrap_or(Value::Null);
            json_response(StatusCode::OK, v)
        }
        Err(e) => store_error(&state, e),
    }
}

async fn whoami(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response<Body> {
    let mut v =
        // The name confirms are recorded under; the project page uses it to tell the
        // developer's own questions from the rest. Not a secret: it is on every confirm.
        // `app`: the page says to click it in the menu, and not to look at a terminal.
        json!({ "developer": is_developer(&state, &headers), "name": state.developer, "app": state.own.is_some() });
    if let Some(at) = state.signs_in_at(&headers) {
        v["signs_in_at"] = at.into();
    }
    // On a Mac that may not decide, the page says this in place of its buttons.
    if let Some(why) = from::may_not_decide(&state) {
        v["no_sign_off"] = why.into();
    }
    json_response(StatusCode::OK, v)
}

/// The git commit this binary was built from, if the build could tell.
const COMMIT: &str = env!("DRAFTING_DESK_COMMIT");

/// What is running: the desk's version and commit, the store, its schema, this server's
/// address and start time. With `?session=SLUG`, that session's title, slug and source too.
async fn about(State(state): State<Arc<AppState>>, uri: Uri) -> Response<Body> {
    let wanted = uri.query().unwrap_or("").split('&').find_map(|kv| {
        kv.strip_prefix("session=")
            .filter(|v| drafting_desk_store::util::is_valid_slug(v))
            .map(str::to_string)
    });
    let session = match wanted {
        None => Value::Null,
        Some(slug) => match with_store(&state, |s| s.package(&slug)) {
            Ok(p) => json!({
                "slug": p.session.slug,
                "title": p.session.title,
                "source_kind": p.session.source_kind,
                "source_ref": p.session.source_ref,
            }),
            Err(e) => return store_error(&state, e),
        },
    };
    let schema = match with_store(&state, |s| s.version()) {
        Ok(v) => v,
        Err(e) => return store_error(&state, e),
    };
    json_response(
        StatusCode::OK,
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "commit": if COMMIT.is_empty() { Value::Null } else { Value::from(COMMIT) },
            "store": state.db.to_string_lossy(),
            "schema": schema,
            "address": state.address(),
            "started_at": state.started_at,
            "session": session,
        }),
    )
}

/// Trade the one-time token for a developer cookie. The token is spent once it matches,
/// so a leaked copy of the link is useless after the developer has used it.
async fn auth(State(state): State<Arc<AppState>>, body: Bytes) -> Response<Body> {
    let offered = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("token").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default();
    if !state.spend_token(&offered) {
        let why = match state.own {
            Some(_) => "is too old. Click Drafting Desk in the Millryte menu for a new one.",
            None => {
                "is not from this run of the server. Restart `drafting-desk serve` for a new one."
            }
        };
        return problem(
            StatusCode::UNAUTHORIZED,
            &format!("That sign-in link has been used or {why}"),
        );
    }
    let cookie_value = match new_token() {
        Ok(v) => v,
        Err(_) => {
            return problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "No randomness available.",
            )
        }
    };
    lock(&state.sessions).insert(cookie_value.clone());
    let mut res = json_response(StatusCode::OK, json!({ "developer": true }));
    let cookie = format!("{COOKIE}={cookie_value}; HttpOnly; SameSite=Strict; Path=/");
    res.headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    res
}

/// Confirm exactly what the dashboard showed:
/// `{"items": [{"ref": "R-1", "hash": "<content_hash>"}, …]}`. One item or many, all or
/// nothing; a hash that no longer matches refuses the whole request with 409.
async fn confirm(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return problem(
            StatusCode::UNAUTHORIZED,
            &format!("Only the developer can confirm. {}", state.how_to_sign_in()),
        );
    }
    let items: Option<Vec<(String, Option<String>)>> = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
        .and_then(|arr| {
            arr.iter()
                .map(|i| {
                    let r = i.get("ref")?.as_str()?.to_string();
                    let h = i.get("hash")?.as_str()?.to_string();
                    Some((r, Some(h)))
                })
                .collect()
        });
    let Some(items) = items.filter(|v| !v.is_empty()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"items\": [{\"ref\": \"R-1\", \"hash\": \"<content_hash you were shown>\"}]}.",
        );
    };
    let by = state.developer.clone();
    match with_store(&state, |s| s.confirm_items(&slug, &items, &by)) {
        Ok(done) => json_response(StatusCode::OK, json!({ "confirmed": done })),
        Err(e) => store_error(&state, e),
    }
}

/// Items as the page showed them: `[{"ref": "R-1", "hash": "<content_hash>"}, …]`.
fn as_shown(v: Option<&Value>) -> Option<Vec<(String, String)>> {
    v?.as_array()?
        .iter()
        .map(|i| Some((field(i, "ref")?, field(i, "hash")?)))
        .collect()
}

/// The developer answers a change to something they confirmed, which an agent asked for:
/// `{"agreed": true, "seen": [{"ref": "D-1", "hash": "…"}, {"ref": "D-2", "hash": "…"}],
/// "note": "…"}`. `seen` is the item in force, and the new one if there is one: `409`, for a no
/// as well, if either changed since or the question is no longer asked.
async fn answer_change(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, i64)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let (Some(agreed), Some(seen)) = (
        v.get("agreed").and_then(Value::as_bool),
        as_shown(v.get("seen")),
    ) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"agreed\": true | false, \"seen\": [{\"ref\": \"D-1\", \"hash\": \"<content_hash you were shown>\"}]}.",
        );
    };
    let answer = ChangeAnswer {
        id,
        agreed,
        seen,
        note: field(&v, "note").unwrap_or_default(),
    };
    let by = state.developer.clone();
    once(&state, one(format!("{slug} change {id}")), &v, |s| {
        s.answer_change(&slug, &answer, &by)?;
        Ok(json!({ "agreed": agreed }))
    })
}

/// The developer agrees to several edits of confirmed requirements, all or none:
/// `{"agreed": [{"id": 7, "seen": [{"ref": "R-1", "hash": "…"}]}]}`. `409` if any of them changed
/// since it was shown, or is no longer asked. A no is answered by itself.
async fn agree_to_edits(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let edits: Option<Vec<_>> = v.get("agreed").and_then(Value::as_array).and_then(|a| {
        a.iter()
            .map(|e| Some((e.get("id")?.as_i64()?, as_shown(e.get("seen"))?)))
            .collect()
    });
    let Some(edits) = edits else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"agreed\": [{\"id\": 7, \"seen\": [{\"ref\": \"R-1\", \"hash\": \"<content_hash you were shown>\"}]}]}.",
        );
    };
    let by = state.developer.clone();
    once(&state, many(format!("{slug} changes")), &v, |s| {
        Ok(json!({ "agreed": s.agree_to_edits(&slug, &edits, &by)? }))
    })
}

/// The developer closes the session out: `{"outcome": "shipped" | "dropped", "note": "…",
/// "left": [{"ref", "hash"}]}`, where `left` is the unfinished work as shown: `409` if an item was
/// added to it or changed since.
/// Like confirming, it is the developer's alone; the CLI has no close.
async fn close(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let outcome = v.get("outcome").and_then(Value::as_str).map(str::parse);
    let Some(Ok(outcome)) = outcome else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"outcome\": \"shipped\" | \"dropped\", \"note\": \"optional, one line\"}.",
        );
    };
    let note = v
        .get("note")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let by = state.developer.clone();
    let read: Option<Vec<(String, String)>> = v.get("left").and_then(Value::as_array).map(|l| {
        let text = |i: &Value, k| i.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        l.iter()
            .map(|i| (text(i, "ref"), text(i, "hash")))
            .collect()
    });
    match with_store(&state, |s| {
        s.close_session_as_read(&slug, outcome, &note, &by, read.as_deref())
    }) {
        Ok(s) => json_response(StatusCode::OK, json!({ "session": s })),
        Err(e) => store_error(&state, e),
    }
}

/// The developer reopens a closed session. Its history keeps the close.
async fn reopen(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let by = state.developer.clone();
    match with_store(&state, |s| s.reopen_session(&slug, &by)) {
        Ok(s) => json_response(StatusCode::OK, json!({ "session": s })),
        Err(e) => store_error(&state, e),
    }
}

async fn get_desk(State(state): State<Arc<AppState>>, Path(slug): Path<String>) -> Response<Body> {
    match with_store(&state, |s| s.desk(&slug)) {
        Ok(d) => json_response(
            StatusCode::OK,
            serde_json::to_value(d).unwrap_or(Value::Null),
        ),
        Err(e) => store_error(&state, e),
    }
}

/// A figure's PNG. Checked to be a PNG when it was added; served with a policy that
/// lets it be nothing but an image.
async fn get_figure(
    State(state): State<Arc<AppState>>,
    Path((slug, reference)): Path<(String, String)>,
) -> Response<Body> {
    let reference = reference.trim_end_matches(".png").to_string();
    match with_store(&state, |s| s.figure_png(&slug, &reference)) {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, "image/png")
            .header(header::CACHE_CONTROL, "private, max-age=60")
            .header("content-security-policy", "default-src 'none'; sandbox")
            .body(Body::from(bytes))
            .unwrap(),
        Err(e) => store_error(&state, e),
    }
}

fn not_developer(state: &AppState) -> Response<Body> {
    problem(
        StatusCode::UNAUTHORIZED,
        &format!("Only the developer can do that. {}", state.how_to_sign_in()),
    )
}

fn field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

/// Record what the developer sent, once for each press. The page numbers a press (`"press"` in
/// what it sends), and sends the same number when nobody knows whether the first try arrived.
/// The place's name stays the same between versions: the desk may be updated between the two.
/// Then the answer is the first one again, with `"again": true`, and nothing is recorded.
fn once(
    state: &AppState,
    at: Place,
    sent: &Value,
    act: impl FnOnce(&mut Store) -> Result<Value, StoreError>,
) -> Response<Body> {
    // One that is no text is refused, like any other that is no number.
    let press = sent.get("press").map(|p| p.as_str().unwrap_or_default());
    match with_store(state, |s| s.once(press, &at, &sent.to_string(), act)) {
        Ok((mut answer, again)) => {
            if again {
                answer["again"] = json!(true);
            }
            json_response(StatusCode::OK, answer)
        }
        Err(e) => store_error(state, e),
    }
}

/// A place that takes many: each press there counts by itself.
fn many(name: String) -> Place {
    Place { name, ends: vec![] }
}

/// A place where the last press replaces the ones before it.
fn one(name: String) -> Place {
    Place {
        ends: vec![name.clone()],
        name,
    }
}

fn say(
    state: &AppState,
    slug: &str,
    at: Place,
    sent: &Value,
    m: DeveloperMessage,
) -> Response<Body> {
    once(state, at, sent, |s| {
        Ok(json!({ "id": s.developer_says(slug, m)? }))
    })
}

/// The developer writes to the agent: `{"section": "backend", "ref": "Q-2", "body": "…"}`.
/// The agent reads it with `drafting-desk inbox`. With `"stands": true` it is an answer that
/// stands until another message or an option chosen there, such as "Not yet".
async fn post_message(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let Ok(v) = serde_json::from_slice::<Value>(&body) else {
        return problem(StatusCode::BAD_REQUEST, "Send JSON.");
    };
    let Some(text) = field(&v, "body") else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"section\": \"board\", \"body\": \"…\"}.",
        );
    };
    let section = field(&v, "section").unwrap_or_else(|| "board".into());
    let reference = field(&v, "ref").filter(|r| !r.is_empty());
    let on = reference.as_ref().unwrap_or(&section);
    let not_yet = format!("{slug} not-yet {on}");
    let at = match v.get("stands") == Some(&json!(true)) {
        true => Place {
            ends: vec![not_yet.clone(), format!("{slug} choose {on}")],
            name: not_yet,
        },
        false => Place {
            name: format!("{slug} say"),
            ends: vec![not_yet],
        },
    };
    let m = DeveloperMessage::Say {
        section,
        reference,
        body: text,
    };
    say(&state, &slug, at, &v, m)
}

/// The developer answers an open point: `{"option": "B", "hash": "<content_hash shown>",
/// "note": "…"}`. This records the answer for the agent; it does not record a decision.
/// A hash that no longer matches is refused with 409.
async fn choose(
    State(state): State<Arc<AppState>>,
    Path((slug, reference)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let (Some(option), Some(hash)) = (field(&v, "option"), field(&v, "hash")) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"option\": \"A\", \"hash\": \"<content_hash you were shown>\"}.",
        );
    };
    // An option chosen and "Not yet" are answers to the same point.
    let mut at = one(format!("{slug} choose {reference}"));
    at.ends.push(format!("{slug} not-yet {reference}"));
    let m = DeveloperMessage::Choice {
        point: reference,
        option,
        hash,
        note: field(&v, "note").unwrap_or_default(),
    };
    say(&state, &slug, at, &v, m)
}

/// The developer's yes or no to what the agent noted as their answer: `{"agreed": true | false}`.
/// `409` if that note is no longer asked about.
async fn answer_heard(
    State(state): State<Arc<AppState>>,
    Path((slug, reference, id)): Path<(String, String, i64)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let Some(agreed) = v.get("agreed").and_then(Value::as_bool) else {
        return problem(StatusCode::BAD_REQUEST, "Send {\"agreed\": true | false}.");
    };
    // An option chosen on the same point answers it, too.
    let mut at = one(format!("{slug} heard {reference} {id}"));
    at.ends.push(format!("{slug} choose {reference}"));
    at.ends.push(format!("{slug} not-yet {reference}"));
    once(&state, at, &v, |s| {
        Ok(json!({ "id": s.answer_heard(&slug, &reference, id, agreed)? }))
    })
}

/// The developer's yes or no to the agent's request to withdraw a question they answered:
/// `{"agreed": true | false, "option": "B", "note": "…"}`, with the answer that stood beside it.
/// `409` if the request no longer waits, or another answer stands now.
async fn answer_withdrawal(
    State(state): State<Arc<AppState>>,
    Path((slug, reference, id)): Path<(String, String, i64)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let agreed = v.get("agreed").and_then(Value::as_bool);
    let (Some(agreed), Some(option)) = (agreed, field(&v, "option")) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"agreed\": true | false, \"option\": the answer that was shown}.",
        );
    };
    let a = WithdrawalAnswer {
        id,
        option,
        agreed,
        note: field(&v, "note").unwrap_or_default(),
    };
    let at = one(format!("{slug} withdrawal {reference} {id}"));
    once(&state, at, &v, |s| {
        Ok(json!({ "id": s.answer_withdrawal(&slug, &reference, &a)? }))
    })
}

/// "That's not why": send a decision's write-up back to the agent with a note, bound to the
/// write-up as shown: `{"hash": "<content_hash>", "note": "…"}`. The choice stands.
async fn not_why(
    State(state): State<Arc<AppState>>,
    Path((slug, reference)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let Some(hash) = field(&v, "hash") else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"hash\": \"<content_hash you were shown>\", \"note\": \"…\"}.",
        );
    };
    let at = one(format!("{slug} not-why {reference}"));
    let m = DeveloperMessage::NotWhy {
        decision: reference,
        hash,
        note: field(&v, "note").unwrap_or_default(),
    };
    say(&state, &slug, at, &v, m)
}

/// The developer's verdict on an agent's proposal: `{"verdict": "accept" | "change" |
/// "not_now", "body": "…"}`.
async fn reply(
    State(state): State<Arc<AppState>>,
    Path((slug, id)): Path<(String, i64)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    if !is_developer(&state, &headers) {
        return not_developer(&state);
    }
    let v = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
    let Some(verdict) = field(&v, "verdict").and_then(|x| x.parse::<Verdict>().ok()) else {
        return problem(
            StatusCode::BAD_REQUEST,
            "Send {\"verdict\": \"accept\" | \"change\" | \"not_now\"}.",
        );
    };
    let m = DeveloperMessage::Reply {
        to: id,
        verdict,
        body: field(&v, "body").unwrap_or_default(),
    };
    say(&state, &slug, one(format!("{slug} reply {id}")), &v, m)
}

async fn static_file(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response<Body> {
    // The one other address a page may ask: itself, where the person is signed in.
    let there = state.signs_in_at(req.headers());
    let connect = there.map_or(String::new(), |at| format!("connect-src 'self' {at}; "));
    match assets::resolve(req.uri().path()) {
        assets::Served::File { bytes, mime } => Response::builder()
            .header(header::CONTENT_TYPE, mime)
            .header(
                "content-security-policy",
                format!("default-src 'self'; {connect}img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'"),
            )
            .body(Body::from(bytes))
            .unwrap(),
        assets::Served::Missing => problem(StatusCode::NOT_FOUND, "Not found."),
        assets::Served::NotBuilt => Response::builder()
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Body::from(
                "Drafting Desk is running, but this binary was built without the dashboard.\n\
                 Build it with `pnpm --dir web generate` and then `cargo build`.\n\
                 The API is at /api/sessions.\n",
            ))
            .unwrap(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn state(dir: &tempfile::TempDir) -> Arc<AppState> {
        let cfg = Config {
            db: dir.path().join("desk.db"),
            port: 0,
            hostname: None,
            token: String::new(),
            developer: "Nora Fields".into(),
            mac_file: None,
        };
        Arc::new(AppState::new(cfg, None, Vec::new(), None).unwrap())
    }

    fn session(s: &mut Store, title: &str) {
        let new = drafting_desk_store::NewSession {
            title: title.into(),
            source_kind: drafting_desk_store::SourceKind::Idea,
            source_ref: None,
            source_text: String::new(),
            tier: drafting_desk_store::Tier::Full,
            area: None,
        };
        s.create_session(new).unwrap();
    }

    #[test]
    fn a_list_is_made_again_after_a_write_and_only_then() {
        let dir = tempfile::tempdir().unwrap();
        let state = state(&dir);
        let (made, l) = (Cell::new(0), &mut *lock(&state.lists));
        let mut ask = || {
            let v = list(&l.store, &mut l.sessions, |s| {
                made.set(made.get() + 1);
                Ok(json!(s.list_sessions()?.len()))
            });
            (v.unwrap(), made.get())
        };
        assert_eq!(ask(), (json!(0), 1));
        assert_eq!(ask(), (json!(0), 1));
        // By this server, as from the page.
        session(&mut lock(&state.store), "Stops");
        assert_eq!(ask(), (json!(1), 2));
        // By another program, as an agent does it.
        session(&mut Store::open(&state.db).unwrap(), "Depots");
        assert_eq!(ask(), (json!(2), 3));
        assert_eq!(ask(), (json!(2), 3));
    }

    /// Take `m` for two seconds on another thread. Returns once it is taken.
    fn hold<T: Send>(m: &'static Mutex<T>) {
        let (taken, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _held = lock(m);
            taken.send(()).unwrap();
            std::thread::sleep(Duration::from_secs(2));
        });
        wait.recv().unwrap();
    }

    #[test]
    fn a_slow_list_and_the_rest_do_not_wait_for_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let state: &'static Arc<AppState> = Box::leak(Box::new(state(&dir)));
        hold(&state.lists);
        rt.block_on(async {
            let slow = tokio::spawn(list_sessions(State(state.clone())));
            tokio::task::yield_now().await;
            let other = health(State(state.clone()), HeaderMap::new()).await;
            assert_eq!(other.status(), StatusCode::OK);
            assert!(!slow.is_finished(), "the other request waited for it");
            assert_eq!(slow.await.unwrap().status(), StatusCode::OK);
        });
        hold(&state.store);
        rt.block_on(async {
            let start = std::time::Instant::now();
            let r = list_projects(State(state.clone())).await;
            assert_eq!(r.status(), StatusCode::OK);
            assert!(start.elapsed() < Duration::from_secs(1), "it waited");
        });
    }
}
