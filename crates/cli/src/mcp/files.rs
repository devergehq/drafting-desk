//! Which files the tools read and write, and no others.
//!
//! Read: one PNG for each figure, from the folder that the session works in, a temporary folder
//! (the system's, or the one that `TMPDIR` or `CLAUDE_CODE_TMPDIR` names), or the home folder
//! without what is hidden there. Written: `docs/desk/<session>/` in a git
//! repository. For a call from another Mac: only what lies in the folder of that call, and no
//! repository.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

use drafting_desk_store::MAX_FIGURE_BYTES;

use super::caller::Caller;

/// The bytes of a figure.
pub(super) fn figure(path: &str, caller: &Caller) -> Result<Vec<u8>, String> {
    let given = Path::new(path);
    if !given.is_absolute() {
        return Err(format!("`{path}` is not a full path"));
    }
    let cannot = |e: std::io::Error| format!("cannot read `{path}`: {e}");
    let nowhere = || {
        format!(
            "`{path}` is in no folder that figures are read from. Put it in your working folder, a \
             temporary folder or the home folder, but not in ~/Library or below a folder whose \
             name begins with a dot"
        )
    };
    let nowhere = || match caller.elsewhere {
        true => format!(
            "`{path}` is a path on the Mac you work on, and the records are on another one. Add it \
             with the command `drafting-desk figure add --png`, which sends the file"
        ),
        false => nowhere(),
    };
    // Links are followed first: what counts is where the file really is.
    let real = given.canonicalize().map_err(|e| match caller.elsewhere {
        true => nowhere(),
        false => cannot(e),
    })?;
    if !allowed(&real, caller) {
        return Err(nowhere());
    }
    let file = open(&real, caller).map_err(cannot)?.ok_or_else(nowhere)?;
    if !file.metadata().map_err(cannot)?.is_file() {
        return Err(format!("`{path}` is not a plain file"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FIGURE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(cannot)?;
    if bytes.len() > MAX_FIGURE_BYTES {
        let most = MAX_FIGURE_BYTES / 1024 / 1024;
        return Err(format!("`{path}` is larger than {most} MiB"));
    }
    if !is_png(&bytes) {
        return Err(format!("`{path}` is not a PNG"));
    }
    Ok(bytes)
}

/// The file, if it is in an allowed folder. A folder on the way to it can have been exchanged
/// for a link since the path was looked at, so the opened file itself is asked where it is.
fn open(real: &Path, caller: &Caller) -> std::io::Result<Option<File>> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        // No link in the last place, and no waiting for a pipe.
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(real)?;
    let is = place(&file)?;
    Ok(allowed(&is, caller).then_some(file))
}

/// Where an open file is, by the system's own account.
#[cfg(target_os = "macos")]
fn place(file: &File) -> std::io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStringExt;
    let mut to = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes, with a zero at the end.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, to.as_mut_ptr()) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    to.truncate(to.iter().position(|b| *b == 0).unwrap_or(to.len()));
    Ok(std::ffi::OsString::from_vec(to).into())
}

#[cfg(not(target_os = "macos"))]
fn place(file: &File) -> std::io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn allowed(file: &Path, caller: &Caller) -> bool {
    // Without it there is no telling what is hidden there.
    let Some(home) = caller.home.as_deref() else {
        return false;
    };
    // A session that works in `/` or above the home folder would open all of it.
    let above_home = |folder: &Path| home.starts_with(folder);
    let everything = |folder: &Path| folder.parent().is_none();
    let folder = &caller.folder;
    if file.starts_with(folder) && !above_home(folder) && !everything(folder) {
        return true;
    }
    if caller.elsewhere {
        return false;
    }
    let in_home = file.strip_prefix(home).ok();
    let temporary = caller.temporary.iter().any(|t| {
        // A home folder inside a temporary one keeps its own rule.
        file.starts_with(t) && !everything(t) && !(in_home.is_some() && above_home(t))
    });
    if temporary {
        return true;
    }
    in_home.is_some_and(|below| {
        let names: Vec<_> = below
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        let folders = &names[..names.len().saturating_sub(1)];
        !folders.iter().any(|f| f.starts_with('.'))
            && folders.first().is_none_or(|f| f != "library")
    })
}

/// Whether these are the parts of a PNG, from its header to its end.
fn is_png(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    let mut first = true;
    // Each part: its length, its name, that many bytes, and four to check them by.
    while let Some((head, after)) = rest.split_at_checked(8) {
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let name = &head[4..];
        if first && (name != b"IHDR" || length != 13) {
            return false;
        }
        first = false;
        let Some(next) = length.checked_add(4).and_then(|n| after.get(n..)) else {
            return false;
        };
        if name == b"IEND" {
            return true;
        }
        rest = next;
    }
    false
}

/// The repository to export into. Refused if `docs/desk/<session>` would land outside it.
pub(super) fn repository(path: &str, session: &str) -> Result<PathBuf, String> {
    let given = Path::new(path);
    if !given.is_absolute() {
        return Err(format!("`{path}` is not a full path"));
    }
    let repo = given
        .canonicalize()
        .map_err(|e| format!("cannot find `{path}`: {e}"))?;
    // A folder, or a file in a worktree.
    if !repo.join(".git").exists() {
        return Err(format!(
            "`{path}` is not the root of a git repository, and a package is written nowhere else"
        ));
    }
    let mut at = repo.clone();
    for name in ["docs", "desk", session] {
        at.push(name);
        match std::fs::symlink_metadata(&at) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(e) => return Err(format!("cannot look at `{}`: {e}", at.display())),
            Ok(m) if m.is_symlink() => {
                return Err(format!(
                    "`{}` is a link. A package is written only into the repository itself",
                    at.display()
                ))
            }
            Ok(m) if !m.is_dir() => return Err(format!("`{}` is not a folder", at.display())),
            Ok(_) => {}
        }
    }
    Ok(repo)
}

/// A package to check: a folder right inside a `docs/desk/`.
pub(super) fn package(path: &str) -> Result<PathBuf, String> {
    let given = Path::new(path);
    if !given.is_absolute() {
        return Err(format!("`{path}` is not a full path"));
    }
    let real = given
        .canonicalize()
        .map_err(|e| format!("cannot find `{path}`: {e}"))?;
    let mut up = real.components().rev();
    let name = up.next();
    let inside = up.next() == Some(Component::Normal("desk".as_ref()))
        && up.next() == Some(Component::Normal("docs".as_ref()));
    if name.is_none() || !inside || !real.is_dir() {
        return Err(format!(
            "`{path}` is not an exported package: a folder in a docs/desk/ folder"
        ));
    }
    Ok(real)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As when a folder is exchanged for a link after its path was found to be allowed.
    #[test]
    fn a_folder_exchanged_for_a_link_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for folder in ["work/d", ".secret"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
            std::fs::write(home.join(folder).join("x.png"), folder).unwrap();
        }
        let caller = Caller {
            elsewhere: false,
            folder: home.join("work"),
            home: Some(home.clone()),
            temporary: vec![],
        };
        let path = home.join("work/d/x.png");
        assert!(allowed(&path, &caller));
        assert!(open(&path, &caller).unwrap().is_some());

        std::fs::rename(home.join("work/d"), home.join("work/was")).unwrap();
        std::os::unix::fs::symlink(home.join(".secret"), home.join("work/d")).unwrap();
        assert!(allowed(&path, &caller), "by its name alone it still is");
        assert!(open(&path, &caller).unwrap().is_none());
    }
}
