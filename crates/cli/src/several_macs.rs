//! What a command does when Millryte joins several Macs: who it works for, whether a store may be
//! opened on this Mac at all, and which files it may touch.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use drafting_desk_store::caller::{mac_file, this_mac, Caller};
use drafting_desk_store::util::safe_mode;

use crate::export_to::FromAnotherMac;
use crate::{place, Fail, EX_CONFIG};

/// How a program ends that was stopped with SIGTERM, as a shell would say it.
pub const ENDED: u8 = 128 + 15;

/// What Millryte says. The default knows of no Macs.
#[derive(Default)]
pub struct Millryte {
    /// `mac.json`. `None` in safe mode, which works on a copy and is of no Mac.
    pub file: Option<PathBuf>,
    /// `MILLRYTE_CALLER`.
    said: Option<Caller>,
}

/// The folder of a call from another Mac, which holds every file it brought.
static CALL_FOLDER: OnceLock<PathBuf> = OnceLock::new();

fn unclear(why: String) -> Fail {
    Fail::Coded(
        EX_CONFIG,
        format!("MILLRYTE_CALLER cannot be used ({why}), so there is no telling who calls. Nothing was done."),
    )
}

impl Fail {
    /// The words alone, for an agent's tool, which has no exit code.
    pub fn words(self) -> String {
        match self {
            Fail::Message(why) | Fail::Coded(_, why) => why,
            Fail::Exit(code) => format!("It ended with {code}."),
        }
    }
}

impl Millryte {
    /// Read `MILLRYTE_CALLER`. One that is there and is not understood is refused.
    pub fn find() -> Result<Millryte, Fail> {
        let said = match std::env::var("MILLRYTE_CALLER") {
            Ok(raw) => Some(Caller::read(&raw).map_err(unclear)?),
            Err(std::env::VarError::NotPresent) => None,
            Err(e) => return Err(unclear(e.to_string())),
        };
        if said.as_ref().is_some_and(|c| !c.here) {
            let folder = place::of_folder(Path::new("."))
                .map_err(|e| unclear(format!("its folder: {e}")))?;
            CALL_FOLDER.get_or_init(|| folder);
        }
        let file = if safe_mode() { None } else { mac_file() };
        Ok(Millryte { file, said })
    }

    pub fn on_another_mac(&self) -> bool {
        self.said.as_ref().is_some_and(|c| !c.here)
    }

    /// Who this command works for, or `None` if this Mac was never joined to another. Refused on
    /// a Mac that has not the records. Asked each time before a store is opened.
    pub fn who(&self) -> Result<Option<Caller>, Fail> {
        let mac = match &self.file {
            Some(f) => this_mac(f).map_err(|e| Fail::Coded(EX_CONFIG, e))?,
            None => None,
        };
        if let Some(said) = self.said.clone() {
            return said.held_against(mac.as_ref()).map(Some).map_err(unclear);
        }
        Ok(mac.map(|mac| {
            let session = ["ALLELE_SESSION_ID", "CLAUDE_CODE_SESSION_ID"]
                .into_iter()
                .find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty()));
            let folder = std::env::current_dir().unwrap_or_default();
            Caller::from_folder(mac, &folder, session)
        }))
    }
}

/// The folder of this call, if it comes from another Mac. [`Millryte::find`] has found it out.
pub fn call_folder() -> Option<&'static Path> {
    CALL_FOLDER.get().map(PathBuf::as_path)
}

/// The user's home folder, with no link left in it.
pub fn home() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").ok()?);
    home.is_absolute().then(|| home.canonicalize().ok())?
}

/// The call that this command does, if it comes from another Mac.
pub fn from_another_mac() -> Option<FromAnotherMac> {
    call_folder().map(|folder| FromAnotherMac {
        folder: folder.into(),
        home: home(),
    })
}

/// Refuse a path to read that a call from another Mac names outside its own folder. Millryte sends
/// contents and names paths in that folder only, so this is a second look at the same rule.
pub fn may_touch(path: &Path) -> Result<(), String> {
    let Some(folder) = call_folder() else {
        return Ok(());
    };
    let at = path
        .canonicalize()
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    match at.starts_with(folder) {
        true => Ok(()),
        false => Err(format!(
            "{} is outside the folder of this call. From another Mac, files are sent and never read by their path.",
            path.display()
        )),
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
    // Should the store be busy, it ends without it: Millryte counts on five seconds.
    // SAFETY: may be called in a signal handler. SIGALRM ends a program that does not catch it.
    unsafe { libc::alarm(3) };
}

/// From now on SIGTERM is something to look for with [`told_to_stop`].
pub fn catch_sigterm() {
    let stop: extern "C" fn(libc::c_int) = stop;
    // SAFETY: the handler does nothing but what a handler may.
    unsafe { libc::signal(libc::SIGTERM, stop as libc::sighandler_t) };
}

/// Sleep, and say whether this program was told to end. Then it does not sleep to the end.
pub fn told_to_stop(sleep: Duration) -> bool {
    let start = Instant::now();
    while !STOP.load(Ordering::SeqCst) {
        let left = sleep.saturating_sub(start.elapsed());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
    true
}
