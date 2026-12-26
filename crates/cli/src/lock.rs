//! The lock the Millryte launcher hands to a command, so that an update and the commands
//! that use the stores keep out of each other's way.
//!
//! The launcher takes the lock, shared, and becomes this program with the lock file open.
//! macOS lets go of it when the program ends, so most commands have nothing to do. One that
//! waits (`inbox --wait`) lets go between two looks. Run without the launcher there is no
//! lock, and nothing here happens.

use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

/// How often a lock that is taken is tried again.
pub const RETRY: Duration = Duration::from_millis(100);

/// The lock file this command was handed, open and locked.
pub struct Lock {
    file: File,
    journal: PathBuf,
    /// How many times the app in place had changed when the launcher chose this version.
    /// Not read here: a change just before that would go unnoticed.
    swaps: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Now {
    /// Another program has the lock, or an update is changing a store.
    Wait,
    /// The app in place is not the one this command began with.
    Updated,
    Go,
}

fn folder() -> Option<PathBuf> {
    if drafting_desk_store::util::safe_mode() {
        if let Some(moved) = std::env::var_os("MILLRYTE_HOME").filter(|v| !v.is_empty()) {
            return Some(moved.into());
        }
    }
    Some(Path::new(&std::env::var_os("HOME")?).join(".millryte"))
}

/// The lock, if this command was handed it. The variable only says where to look: a later
/// program can still carry it without having the file. Call this before opening any file,
/// which could land on a stale number and match.
///
/// Marks the file so that no program this one starts keeps the lock.
pub fn handed() -> Option<Lock> {
    let fd: i32 = std::env::var("MILLRYTE_LOCK_FD").ok()?.parse().ok()?;
    let folder = folder()?;
    let real = std::fs::metadata(folder.join("lock")).ok()?;
    // SAFETY: `fstat` and `fcntl` take any number. The file is taken over only once it is
    // known to be the lock file, which nothing else in this program has open.
    unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        if fd < 3 || libc::fstat(fd, &mut st) != 0 {
            return None;
        }
        #[allow(clippy::unnecessary_cast)] // The types differ between macOS and Linux.
        if (st.st_dev as u64, st.st_ino as u64) != (real.dev(), real.ino()) {
            return None;
        }
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        Some(Lock {
            file: File::from_raw_fd(fd),
            journal: folder.join("journal.json"),
            swaps: std::env::var("MILLRYTE_SWAPS")
                .ok()
                .and_then(|s| s.parse().ok()),
        })
    }
}

impl Lock {
    fn flock(&self, how: i32) -> bool {
        unsafe { libc::flock(self.file.as_raw_fd(), how | libc::LOCK_NB) == 0 }
    }

    pub fn let_go(&self) {
        self.flock(libc::LOCK_UN);
    }

    /// Try to take the lock again and see whether this command may go on. The lock is held
    /// afterwards unless the answer is [`Now::Wait`].
    pub fn again(&self) -> Now {
        if !self.flock(libc::LOCK_SH) {
            return Now::Wait;
        }
        // Read after taking the lock: before it, the answer could be out of date by now.
        let (wait, swaps) = read_journal(std::fs::read_to_string(&self.journal));
        if wait {
            self.let_go();
            return Now::Wait;
        }
        match self.swaps {
            Some(began) if began != swaps => Now::Updated,
            _ => Now::Go,
        }
    }
}

/// Whether commands must wait, and how many times the app in place has changed. A journal
/// that is not understood means wait, never write.
fn read_journal(text: std::io::Result<String>) -> (bool, i64) {
    let text = match text {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (false, 0),
        Err(_) => return (true, 0),
    };
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    let wait = match v["state"].as_str() {
        _ if v["format"] != 1 => true,
        Some("none" | "trying" | "done") => false,
        Some("holding" | "backing_up" | "ready" | "swapped" | "going_back") => {
            v["stores"] != json!([])
        }
        _ => true,
    };
    (wait, v["swaps"].as_i64().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_of_the_journal_says_wait_or_go() {
        let read = |state: &str, stores: Value| {
            let v = json!({"format": 1, "state": state, "swaps": 3, "stores": stores});
            read_journal(Ok(v.to_string()))
        };
        let changed = || json!([{"tool": "floor", "from": 4, "to": 5}]);
        for s in ["none", "trying", "done"] {
            assert_eq!(read(s, changed()), (false, 3), "{s}");
        }
        for s in ["holding", "backing_up", "ready", "swapped", "going_back"] {
            assert_eq!(read(s, changed()), (true, 3), "{s}");
            assert_eq!(read(s, json!([])), (false, 3), "{s}, no store changes");
        }
        assert!(read("something new", json!([])).0);
        assert!(read_journal(Ok(r#"{"format":2,"state":"none","stores":[]}"#.into())).0);
        assert!(read_journal(Ok("{ half".into())).0);
        assert!(read_journal(Err(std::io::ErrorKind::PermissionDenied.into())).0);
        assert_eq!(
            read_journal(Err(std::io::ErrorKind::NotFound.into())),
            (false, 0)
        );
    }
}
