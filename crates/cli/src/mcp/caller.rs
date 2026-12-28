//! Where the session that calls works. Found out once for each call, before the store is opened, and in this one
//! place: no tool looks at its folder or its environment by itself.

use std::path::PathBuf;

use crate::export_to::FromAnotherMac;
use crate::several_macs::{call_folder, home};

/// What a tool has to know of the session that calls, beside who it is
/// ([`crate::several_macs::Millryte::who`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Caller {
    /// It works on another Mac. The only files of its own here are in `folder`, where Millryte put
    /// them.
    pub elsewhere: bool,
    /// The folder it works in, with no link left in it.
    pub folder: PathBuf,
    pub home: Option<PathBuf>,
    /// Where it may keep temporary files, with no link left in them.
    pub temporary: Vec<PathBuf>,
}

impl Caller {
    pub fn sent_call(&self) -> Option<FromAnotherMac> {
        self.elsewhere.then(|| FromAnotherMac {
            folder: self.folder.clone(),
            home: self.home.clone(),
        })
    }
}

fn named(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

pub(super) fn find(elsewhere: bool) -> Result<Caller, String> {
    let folder = match elsewhere {
        true => call_folder()
            .map(PathBuf::from)
            .ok_or(std::io::Error::from(std::io::ErrorKind::NotFound)),
        // Not opened: macOS could ask the user whether this program may, only to learn a path.
        // The system's own answer has no link in it. Its path is not followed a second time.
        false => std::env::current_dir(),
    };
    let folder = folder.map_err(|e| {
        format!(
            "Drafting Desk can't tell which folder this session works in ({e}). Nothing was \
                 done. Start the session again in a folder that exists."
        )
    })?;
    let real = |p: PathBuf| p.is_absolute().then(|| p.canonicalize().ok()).flatten();
    let temporary = [
        Some(PathBuf::from("/tmp")),
        macos_temporary(),
        named("TMPDIR").map(PathBuf::from),
        // Claude Code's own, when the user has moved it.
        named("CLAUDE_CODE_TMPDIR").map(PathBuf::from),
    ];
    Ok(Caller {
        elsewhere,
        folder,
        home: home(),
        temporary: temporary.into_iter().flatten().filter_map(real).collect(),
    })
}

/// The user's own temporary folder, which macOS makes. Asked of the system, because the variable
/// for it can name another.
#[cfg(target_os = "macos")]
fn macos_temporary() -> Option<PathBuf> {
    let mut to = [0u8; 1024];
    // SAFETY: `confstr` writes at most the length it is given, with a zero at the end.
    let n = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            to.as_mut_ptr().cast(),
            to.len(),
        )
    };
    let path = to.get(..n.checked_sub(1)?)?;
    Some(PathBuf::from(std::str::from_utf8(path).ok()?))
}

#[cfg(not(target_os = "macos"))]
fn macos_temporary() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folder that this process works in is not taken in its place: that one was never opened and
    /// looked at.
    #[test]
    fn a_call_from_another_mac_has_the_folder_that_was_opened_for_it_or_none() {
        assert_eq!(call_folder(), None, "no test in this process may set it");
        let no = find(true).unwrap_err();
        assert!(no.contains("which folder this session works in"), "{no}");
        assert!(find(false).is_ok());
    }
}
