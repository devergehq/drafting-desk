//! Who is calling. Found out once for each call, before the store is opened, and in this one
//! place: no tool looks at its folder or its environment by itself.

use std::path::{Path, PathBuf};

/// The session that calls, as far as it can be told from where this program was started.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)] // The store has no place yet for who called.
pub(super) struct Caller {
    /// Allele's name for the project and for the workspace, for a session in one.
    pub project: Option<String>,
    pub workspace: Option<String>,
    /// Claude Code's number for the session.
    pub session: Option<String>,
    pub agent: Option<String>,
    /// The folder it works in, with no link left in it.
    pub folder: PathBuf,
    pub home: Option<PathBuf>,
    /// Where it may keep temporary files, with no link left in them.
    pub temporary: Vec<PathBuf>,
}

fn named(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

pub(super) fn find() -> Result<Caller, String> {
    // The system's own answer has no link in it. Its path is not followed a second time.
    let folder = std::env::current_dir().map_err(|e| {
        format!(
            "Drafting Desk can't tell which folder this session works in ({e}). Nothing was \
             done. Start the session again in a folder that exists."
        )
    })?;
    let (project, workspace) = match workspace(&folder) {
        Some((p, w)) => (Some(p), Some(w)),
        None => (None, None),
    };
    let real = |p: PathBuf| p.is_absolute().then(|| p.canonicalize().ok()).flatten();
    let temporary = [
        Some(PathBuf::from("/tmp")),
        macos_temporary(),
        named("TMPDIR").map(PathBuf::from),
        // Claude Code's own, when the user has moved it.
        named("CLAUDE_CODE_TMPDIR").map(PathBuf::from),
    ];
    Ok(Caller {
        project,
        workspace,
        session: named("CLAUDE_CODE_SESSION_ID"),
        agent: named("CLAUDECODE").map(|_| "claude".into()),
        folder,
        home: named("HOME").map(PathBuf::from).and_then(real),
        temporary: temporary.into_iter().flatten().filter_map(real).collect(),
    })
}

/// `…/.allele/sessions/<project>/<workspace>`, from any folder in it.
fn workspace(folder: &Path) -> Option<(String, String)> {
    let parts: Vec<_> = folder.iter().map(|c| c.to_string_lossy()).collect();
    let i = parts
        .windows(2)
        .position(|w| w[0] == ".allele" && w[1] == "sessions")?;
    Some((parts.get(i + 2)?.to_string(), parts.get(i + 3)?.to_string()))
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

    #[test]
    fn a_workspace_is_known_from_any_folder_in_it() {
        let is = |p: &str| workspace(Path::new(p));
        let k = Some(("lighthouse".to_string(), "ab12".to_string()));
        assert_eq!(is("/Users/x/.allele/sessions/lighthouse/ab12"), k);
        assert_eq!(is("/Users/x/.allele/sessions/lighthouse/ab12/src/a"), k);
        assert_eq!(is("/Users/x/.allele/sessions/lighthouse"), None);
        assert_eq!(is("/Users/x/Sites/thing"), None);
    }
}
