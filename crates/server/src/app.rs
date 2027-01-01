//! `serve --from-app`: the server as the Millryte app runs it.
//!
//! The app holds the port on both loopback addresses and hands the two listeners over. It
//! writes one start line to standard input, and more lines while the server runs. When
//! standard input ends the app is gone, or wants this server gone, and so does SIGTERM.
//! What each line means is in the agreement between the app and its tools (version
//! [`AGREEMENT`]).

use std::io::{BufRead, BufReader, Stdin, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::fd::{AsRawFd, FromRawFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use drafting_desk_store::util::safe_mode;
use drafting_desk_store::{Mac, StoreError};
use serde_json::Value;
use tokio::sync::watch;

use crate::{from, link, routes, AppState, Config, Token, AGREEMENT, LINK_LIFE, TOOL};

/// How long the request being answered may still take once the server is told to stop.
const FINISH: Duration = Duration::from_secs(3);

/// What the app said, with the listeners it handed over.
pub struct Started {
    listeners: [TcpListener; 2],
    /// The name and port in `address`.
    own: String,
    port: u16,
    hostname: Option<String>,
    changes: bool,
    /// An update is trying this version on a copy of the store, at the tool's own name.
    /// Nothing may ever be changed there.
    trial: bool,
    /// This Mac, if it has the records of several.
    mac: Option<Mac>,
    input: BufReader<Stdin>,
}

/// Whether this desk may run at `http://<name>.localhost`. Browsers do not keep cookies
/// apart by port, so signing in to a copy at a real tool's name would undo the sign-in there.
fn may_be_called(name: &str, safe: bool, changes: bool) -> Result<(), String> {
    match (safe, name == TOOL) {
        (false, true) => Ok(()),
        (false, false) => Err(format!(
            "`address` must be http://{TOOL}.localhost:<port>, not at the name {name:?}"
        )),
        (true, true) if !changes => Ok(()),
        (true, true) => Err(format!(
            "safe mode: a copy that takes changes needs a name of its own, not {TOOL}"
        )),
        (true, false) if copy_name(name) => Ok(()),
        (true, false) => Err(format!("safe mode: {name:?} is not a name for a copy")),
    }
}

/// A name a copy may have: one plain label, and not one of the app's tools.
fn copy_name(name: &str) -> bool {
    !["drafting-desk", "review-desk", "floor", "rulebook"].contains(&name)
        && (1..=63).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// What `serve --hostname` may be when run by hand in safe mode. A copy cannot know which
/// other names the real desks have.
pub fn copy_hostname(name: &str) -> Result<(), String> {
    match name.strip_suffix(".localhost") {
        Some(n) if copy_name(n) => Ok(()),
        _ => Err("safe mode: --hostname takes only <name>.localhost, with a name that is not one of the Millryte tools".into()),
    }
}

/// Read the start line and take the listeners. `None` when standard input ended first.
/// An error is a start line or a listener that is wrong.
///
/// Call this before any thread or program is started: until the listeners are marked, a
/// program started here would keep the port.
pub fn start() -> Result<Option<Started>, String> {
    catch_sigterm();
    let mut input = BufReader::new(std::io::stdin());
    let mut line = Vec::new();
    match input.read_until(b'\n', &mut line) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(e) => return Err(format!("standard input cannot be read: {e}")),
    }
    let v: Value =
        serde_json::from_slice(&line).map_err(|_| "the start line is not JSON".to_string())?;
    if v["agreement"] != AGREEMENT {
        return Err(format!(
            "the app speaks version {} of the agreement, and this desk knows {AGREEMENT}",
            v["agreement"]
        ));
    }
    let address = v["address"].as_str().unwrap_or("");
    let (name, port) = address
        .strip_prefix("http://")
        .and_then(|a| a.split_once(".localhost:"))
        .filter(|(_, p)| p.bytes().all(|b| b.is_ascii_digit()) && !p.starts_with('0'))
        .and_then(|(name, p)| Some((name, p.parse::<u16>().ok()?)))
        .ok_or(format!(
            "`address` must be http://<name>.localhost:<port>, not {address:?}"
        ))?;
    let hostname = match &v["hostname"] {
        Value::Null => None,
        Value::String(s) => Some(crate::hostname(s).map_err(|e| format!("`hostname`: {e}"))?),
        _ => return Err("`hostname` must be a name or null".into()),
    };
    let changes = v["changes"]
        .as_bool()
        .ok_or("`changes` must be true or false")?;
    let mac = match &v["mac"] {
        Value::Null => None,
        m => Some(Mac::read(m, "id", "name").map_err(|e| format!("`mac`: {e}"))?),
    };
    let safe = safe_mode();
    may_be_called(name, safe, changes)?;
    if safe && hostname.is_some() {
        return Err(
            "safe mode: `hostname` must be null, so that no real desk's name is used".into(),
        );
    }
    let fds: Vec<i32> = v["ports"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| n.as_i64().and_then(|n| i32::try_from(n).ok()))
        .collect();
    let [a, b] = fds[..] else {
        return Err("`ports` must be the numbers of two listeners".into());
    };
    if a == b || a < 3 || b < 3 {
        return Err("`ports` must be two different numbers above 2".into());
    }
    Ok(Some(Started {
        listeners: [take(a, port)?, take(b, port)?],
        own: format!("{name}.localhost:{port}"),
        port,
        hostname,
        changes,
        trial: safe && name == TOOL,
        mac,
        input,
    }))
}

/// Take a listener that was handed over, or say why it is not one.
fn take(fd: i32, port: u16) -> Result<TcpListener, String> {
    let last = std::io::Error::last_os_error;
    // macOS cannot be asked whether a socket is listening. Listening again changes nothing
    // on one that is, and fails on anything that cannot.
    if unsafe { libc::listen(fd, 128) } != 0 {
        return Err(format!("{fd} is not a listening socket: {}", last()));
    }
    // SAFETY: `fd` is an open socket, and nothing else in this program knows its number.
    let l = unsafe { TcpListener::from_raw_fd(fd) };
    match l.local_addr() {
        Ok(a) if a.ip().is_loopback() && a.port() == port => {}
        Ok(a) => {
            return Err(format!(
                "{fd} listens on {a}, not on this Mac's own address at port {port}"
            ))
        }
        Err(e) => return Err(format!("{fd} has no address: {e}")),
    }
    // Before anything is started, or it would keep the port after this server has gone.
    if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
        return Err(format!("{fd} cannot be marked: {}", last()));
    }
    // The app shares the socket and so its mode, and Tokio needs this one.
    l.set_nonblocking(true)
        .map_err(|e| format!("{fd} cannot be made non-blocking: {e}"))?;
    Ok(l)
}

/// Both addresses, served the same way.
struct Both(tokio::net::TcpListener, tokio::net::TcpListener);

impl axum::serve::Listener for Both {
    type Io = tokio::net::TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        // The trait's own `accept`, which waits and tries again on an error.
        use axum::serve::Listener;
        let (c, from) = tokio::select! {
            c = Listener::accept(&mut self.0) => c,
            c = Listener::accept(&mut self.1) => c,
        };
        // On macOS a connection copies the listener's mode, which the app could have changed,
        // and Tokio trusts it. One that blocks would stop every other request.
        unsafe {
            let mode = libc::fcntl(c.as_raw_fd(), libc::F_GETFL);
            libc::fcntl(c.as_raw_fd(), libc::F_SETFL, mode | libc::O_NONBLOCK);
        }
        (c, from)
    }

    fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.0.local_addr()
    }
}

pub enum Failed {
    /// The store was refused or could not be opened.
    Store(StoreError),
    /// No store may be opened here, or not for the Mac that the start line names.
    NotHere(String),
    Io(std::io::Error),
}

/// Serve until standard input ends or SIGTERM comes. Then take no new request, finish the
/// one being answered for up to [`FINISH`], and close the store.
pub fn serve(
    started: Started,
    db: PathBuf,
    developer: String,
    mac_file: Option<PathBuf>,
) -> Result<(), Failed> {
    let cfg = Config {
        db,
        port: started.port,
        hostname: started.hostname,
        // Not used: with the app there is no token until it asks for a link.
        token: String::new(),
        developer,
        mac_file,
    };
    // Only in the build the browser tests use, which have no app to be given a link by.
    let tokens = crate::e2e_token().map(|value| Token { value, until: None });
    let tokens = tokens.into_iter().collect();
    // Before the store is opened, whether changes are on or off: the start line may not name
    // another Mac than `mac.json`.
    from::this_mac(&started.mac, &cfg.mac_file).map_err(Failed::NotHere)?;
    let state = AppState::new(cfg, Some(started.own), tokens, started.mac);
    let state = Arc::new(state.map_err(Failed::Store)?);
    state.changes.store(started.changes, Ordering::SeqCst);
    if started.changes {
        state.note_this_mac().map_err(Failed::Store)?;
    }

    let (stop, stopped) = watch::channel(false);
    let stop = Arc::new(stop);
    on_sigterm(stop.clone()).map_err(Failed::Io)?;
    // Not holding the state: the store closes when the server is done with it.
    let weak = Arc::downgrade(&state);
    let (mut input, trial) = (started.input, started.trial);
    std::thread::spawn(move || {
        let mut line = Vec::new();
        while input.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            if let Ok(v) = serde_json::from_slice(&line) {
                heard(&weak, &v, trial);
            }
            line.clear();
        }
        ask_to_stop(&stop);
    });

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Failed::Io)?;
    let [a, b] = started.listeners;
    rt.block_on(async move {
        use tokio::net::TcpListener as Tokio;
        let both = Both(Tokio::from_std(a)?, Tokio::from_std(b)?);
        let until = |mut s: watch::Receiver<bool>| async move {
            let _ = s.wait_for(|stop| *stop).await;
        };
        let (told, late) = (until(stopped.clone()), until(stopped));
        let server = axum::serve(both, routes(state)).with_graceful_shutdown(told);
        tokio::select! {
            r = async { server.await } => r,
            () = async { late.await; tokio::time::sleep(FINISH).await } => Ok(()),
        }
    })
    .map_err(Failed::Io)
    // Dropping the runtime ends what is left, and with it the last use of the store.
}

/// A line sent while the server runs. What it does not know, it ignores.
fn heard(state: &Weak<AppState>, v: &Value, trial: bool) {
    let Some(state) = state.upgrade() else { return };
    if let Some(changes) = v["changes"].as_bool().filter(|_| !trial) {
        if changes {
            // Started without changes, it is still to be noted. If it cannot be done now, the next
            // change does it.
            let _ = state.note_this_mac();
        }
        state.changes.store(changes, Ordering::SeqCst);
    }
    if let Some(ticket) = v["open"].as_str() {
        let (state, ticket) = (Arc::downgrade(&state), ticket.to_string());
        // On its own thread, so an app that does not answer holds up no other line.
        std::thread::spawn(move || {
            if let Err(why) = send_link(&state, &ticket) {
                let _ = writeln!(std::io::stderr(), "no sign-in link was sent: {why}");
            }
        });
    }
}

/// Make a token for this ticket and give the link to the app. The token is dropped if the
/// app does not take it.
fn send_link(state: &Weak<AppState>, ticket: &str) -> Result<(), String> {
    if safe_mode() {
        return Err("safe mode: a copy's link is not the way in".into());
    }
    let Some(s) = state.upgrade() else {
        return Ok(());
    };
    let token = s.new_token_for(LINK_LIFE).map_err(|e| e.to_string())?;
    let base = match &s.hostname {
        Some(name) => format!("https://{name}"),
        None => s.address(),
    };
    drop(s);
    let sent = link::send(ticket, &format!("{base}/#auth={token}"));
    if sent.is_err() {
        if let Some(s) = state.upgrade() {
            s.drop_token(&token);
        }
    }
    sent
}

// ------------------------------------------------------------------------- stopping

/// The write end of the pipe SIGTERM is passed on through, once the server is up.
static WAKE: AtomicI32 = AtomicI32::new(-1);

/// Until the server is up there is no request to finish, so SIGTERM ends the program at
/// once, with 0. Afterwards it is passed on. Only calls that are safe in a handler.
extern "C" fn sigterm(_: libc::c_int) {
    let fd = WAKE.load(Ordering::SeqCst);
    unsafe {
        if fd < 0 {
            libc::_exit(0);
        }
        libc::write(fd, [1u8].as_ptr().cast(), 1);
    }
}

fn catch_sigterm() {
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_sigaction = sigterm as extern "C" fn(libc::c_int) as usize;
        a.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGTERM, &a, std::ptr::null_mut());
    }
}

fn on_sigterm(stop: Arc<watch::Sender<bool>>) -> std::io::Result<()> {
    use std::io::Read;
    use std::os::fd::IntoRawFd;
    // Both ends are close-on-exec.
    let (mut read, write) = std::io::pipe()?;
    std::thread::spawn(move || {
        if read.read_exact(&mut [0u8]).is_ok() {
            ask_to_stop(&stop);
        }
        // Kept open, so that a second signal has somewhere to go and changes nothing.
        std::mem::forget(read);
    });
    WAKE.store(write.into_raw_fd(), Ordering::SeqCst);
    Ok(())
}

fn ask_to_stop(stop: &watch::Sender<bool>) {
    static ASKED: AtomicBool = AtomicBool::new(false);
    if ASKED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = stop.send(true);
    // A request that waits for another program's write holds the server's only thread, and
    // then the limit above is never looked at. An unfinished write is undone by SQLite.
    std::thread::spawn(|| {
        std::thread::sleep(FINISH + Duration::from_millis(500));
        std::process::exit(0);
    });
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::net::TcpStream;
    use std::os::fd::IntoRawFd;

    use super::*;

    fn state(dir: &tempfile::TempDir, port: u16) -> Arc<AppState> {
        let cfg = Config {
            db: dir.path().join("desk.db"),
            port,
            hostname: None,
            token: String::new(),
            developer: "developer".into(),
            mac_file: None,
        };
        let own = format!("{TOOL}.localhost:{port}");
        Arc::new(AppState::new(cfg, Some(own), Vec::new(), None).unwrap())
    }

    #[test]
    fn a_listener_that_is_taken_is_marked_and_one_of_another_kind_is_refused() {
        let flags = |fd| unsafe {
            (
                libc::fcntl(fd, libc::F_GETFD),
                libc::fcntl(fd, libc::F_GETFL),
            )
        };
        for at in ["127.0.0.1:0", "[::1]:0"] {
            let l = TcpListener::bind(at).unwrap();
            let port = l.local_addr().unwrap().port();
            let fd = l.into_raw_fd();
            unsafe { libc::fcntl(fd, libc::F_SETFD, 0) };
            let taken = take(fd, port).unwrap();
            assert_eq!(taken.as_raw_fd(), fd);
            let (fd_flags, mode) = flags(fd);
            assert!(fd_flags & libc::FD_CLOEXEC != 0, "a program could keep it");
            assert!(mode & libc::O_NONBLOCK != 0, "Tokio needs this mode");
        }
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(take(l.into_raw_fd(), port ^ 1).is_err(), "another port");
        let l = TcpListener::bind("0.0.0.0:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert!(take(l.into_raw_fd(), port).is_err(), "every address");
    }

    /// The app shares the listener, so it can change its mode at any time.
    #[test]
    fn a_connection_never_blocks_whatever_the_app_does_to_the_listener() {
        use axum::serve::Listener;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let bind = |at| tokio::net::TcpListener::bind(at);
            let mut both = Both(
                bind("127.0.0.1:0").await.unwrap(),
                bind("[::1]:0").await.unwrap(),
            );
            let fd = both.0.as_raw_fd();
            unsafe { libc::fcntl(fd, libc::F_SETFL, 0) };
            let _c = std::net::TcpStream::connect(both.local_addr().unwrap()).unwrap();
            let (c, _) = both.accept().await;
            let mode = unsafe { libc::fcntl(c.as_raw_fd(), libc::F_GETFL) };
            assert!(mode & libc::O_NONBLOCK != 0);
        });
    }

    #[test]
    fn each_name_is_accepted_where_the_agreement_says() {
        let long = "a".repeat(63);
        for (name, by_the_app, as_a_copy, as_a_trial) in [
            ("drafting-desk", true, false, true),
            ("review-desk", false, false, false),
            ("floor", false, false, false),
            ("rulebook", false, false, false),
            ("dd-1642", false, true, true),
            ("7", false, true, true),
            (&long, false, true, true),
            (&format!("{long}a"), false, false, false),
            ("", false, false, false),
            ("-a", false, false, false),
            ("a-", false, false, false),
            ("Copy", false, false, false),
            ("Drafting-Desk", false, false, false),
            ("a.b", false, false, false),
            ("x@floor", false, false, false),
            ("a_b", false, false, false),
        ] {
            for changes in [true, false] {
                assert_eq!(
                    may_be_called(name, false, changes).is_ok(),
                    by_the_app,
                    "{name}"
                );
            }
            assert_eq!(may_be_called(name, true, true).is_ok(), as_a_copy, "{name}");
            assert_eq!(
                may_be_called(name, true, false).is_ok(),
                as_a_trial,
                "{name}"
            );
            let host = copy_hostname(&format!("{name}.localhost"));
            assert_eq!(host.is_ok(), as_a_copy, "{name}");
        }
        for other in ["localhost", "dd-1642", "dd.example.local", "a.b.localhost"] {
            assert!(copy_hostname(other).is_err(), "{other}");
        }
    }

    #[test]
    fn a_token_works_once_and_only_in_its_time() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(&dir, 7000);
        let (a, b) = (
            s.new_token_for(LINK_LIFE).unwrap(),
            s.new_token_for(LINK_LIFE).unwrap(),
        );
        assert_ne!(a, b, "each link has its own");
        assert!(!s.spend_token("") && !s.spend_token("nope"));
        assert!(s.spend_token(&a));
        assert!(!s.spend_token(&a), "a second time");
        assert!(s.spend_token(&b), "the other link still works");

        let late = s.new_token_for(Duration::from_millis(30)).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert!(!s.spend_token(&late), "after its time");
        s.new_token_for(LINK_LIFE).unwrap();
        assert_eq!(crate::lock(&s.tokens).len(), 1, "old tokens are kept");
        assert_eq!(LINK_LIFE, Duration::from_secs(60));
    }

    #[test]
    fn a_link_nobody_took_leaves_no_token() {
        let dir = tempfile::tempdir().unwrap();
        let s = state(&dir, 7000);
        // A zero byte cannot be sent, so this fails before any program is asked.
        let why = send_link(&Arc::downgrade(&s), "a\0b").unwrap_err();
        assert!(!why.contains("auth="), "{why}");
        assert!(crate::lock(&s.tokens).is_empty());
    }

    #[test]
    fn the_link_signs_in_at_the_desks_own_address() {
        let dir = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let at = l.local_addr().unwrap();
        let s = state(&dir, at.port());
        let token = s.new_token_for(LINK_LIFE).unwrap();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                axum::serve(l, routes(s)).await
            })
        });
        let ask = |method: &str, path: &str, more: &str, body: &str| {
            let mut c = std::net::TcpStream::connect(at).unwrap();
            let own = format!("{TOOL}.localhost:{}", at.port());
            write!(
                c,
                "{method} {path} HTTP/1.1\r\nHost: {own}\r\nOrigin: http://{own}\r\n\
                 Content-Type: application/json\r\nConnection: close\r\n{more}\
                 Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let body = format!(r#"{{"token":"{token}"}}"#);
        let r = ask("POST", "/api/auth", "", &body);
        assert!(r.starts_with("HTTP/1.1 200"), "{r}");
        let cookie = r
            .lines()
            .find_map(|l| l.strip_prefix("set-cookie: "))
            .and_then(|l| l.split(';').next())
            .unwrap();
        let who = ask("GET", "/api/whoami", &format!("Cookie: {cookie}\r\n"), "");
        assert!(who.contains(r#""developer":true"#), "{who}");
        assert!(who.contains(r#""app":true"#), "{who}");
        let again = ask("POST", "/api/auth", "", &body);
        assert!(again.starts_with("HTTP/1.1 401"), "{again}");
        let words = "That sign-in link has been used or is too old. \
                     Click Drafting Desk in the Millryte menu for a new one.";
        assert!(again.contains(words), "{again}");
    }

    /// A browser keeps the sign-in for one address, and the app signs in at the name. So the page
    /// at the desk's own address is told that name, and may look whether the desk is there.
    #[test]
    fn a_page_at_the_own_address_is_told_the_name_it_is_signed_in_at() {
        let dir = tempfile::tempdir().unwrap();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let at = l.local_addr().unwrap();
        let own = format!("{TOOL}.localhost:{}", at.port());
        let cfg = Config {
            db: dir.path().join("desk.db"),
            port: at.port(),
            hostname: Some("app.example.local".into()),
            token: String::new(),
            developer: "developer".into(),
            mac_file: None,
        };
        let s = Arc::new(AppState::new(cfg, Some(own.clone()), Vec::new(), None).unwrap());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                axum::serve(l, routes(s)).await
            })
        });
        let get = |path: &str, host: &str, more: &str| {
            let mut c = TcpStream::connect(at).unwrap();
            write!(
                c,
                "GET {path} HTTP/1.1\r\nHost: {host}\r\n{more}Connection: close\r\n\r\n"
            )
            .unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        let name = "app.example.local";
        let there = r#""signs_in_at":"https://app.example.local""#;
        assert!(get("/api/whoami", &own, "").contains(there));
        assert!(!get("/api/whoami", name, "").contains("signs_in_at"));
        // A page of another Mac: the name may lead to something else there.
        let far = format!(
            "Millryte-Caller: {{\"format\":1,\"mac\":\"{}\",\"mac_name\":\"Other\",\"here\":false,\"project\":null,\"workspace\":null,\"session\":null,\"sign_off\":false}}\r\n",
            "b".repeat(64)
        );
        let r = get("/api/whoami", &own, &far);
        assert!(
            r.starts_with("HTTP/1.1 200") && !r.contains("signs_in_at"),
            "{r}"
        );

        let allowed = "access-control-allow-origin";
        let from = |origin: &str| format!("Origin: {origin}\r\n");
        let mine = from(&format!("http://{own}"));
        let r = get("/health", name, &mine);
        assert!(r.contains(&format!("{allowed}: http://{own}\r\n")), "{r}");
        for other in ["http://evil.localhost:1", "https://example.com", "null"] {
            assert!(!get("/health", name, &from(other)).contains(allowed));
        }
        // Nothing else may be read from there, and the sign-in does not go along.
        let r = get("/api/whoami", name, &mine);
        assert!(!r.contains(allowed), "{r}");
        assert!(!get("/health", name, &mine).contains("allow-credentials"));
    }
}
