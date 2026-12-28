//! Which files the tools read and write, and no others.
//!
//! Read: one PNG for each figure, from the folder that the session works in, a temporary folder
//! (the system's, or the one that `TMPDIR` or `CLAUDE_CODE_TMPDIR` names), or the home folder
//! without what is hidden there. Written: `docs/desk/<session>/` in a git
//! repository. For a call from another Mac both are in the folder of that call, and nowhere else.
//! Millryte brings the files there and back, and looks for the repository on the other Mac.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

use drafting_desk_store::folder::Folder;
use drafting_desk_store::MAX_FIGURE_BYTES;

use super::caller::Caller;

/// The bytes of a figure.
pub(super) fn figure(path: &str, caller: &Caller) -> Result<Vec<u8>, String> {
    figure_while(path, caller, |_| {})
}

/// The steps between which another program can put something else in the file's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The path was found to be allowed.
    Looked,
    /// The file is open, and not read yet.
    Opened,
}

/// The same, and a test can do something in between.
fn figure_while(path: &str, caller: &Caller, mut at: impl FnMut(Step)) -> Result<Vec<u8>, String> {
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
            "`{path}` is a path on the Mac you work on, and the records are on another one. Only a \
             picture that was sent with the call can be read there"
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
    at(Step::Looked);
    let file = open(&real, caller).map_err(cannot)?.ok_or_else(nowhere)?;
    if !file.metadata().map_err(cannot)?.is_file() {
        return Err(format!("`{path}` is not a plain file"));
    }
    at(Step::Opened);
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

/// The folder that the session works in, if it opens no more than itself. In `/`, in the home
/// folder or above it, it would open all of that.
fn own_folder(caller: &Caller) -> Option<&Path> {
    let home = caller.home.as_deref()?;
    let folder = caller.folder.as_path();
    (!home.starts_with(folder)).then_some(folder)
}

fn allowed(file: &Path, caller: &Caller) -> bool {
    // Without it there is no telling what is hidden there.
    let Some(home) = caller.home.as_deref() else {
        return false;
    };
    if own_folder(caller).is_some_and(|folder| file.starts_with(folder)) {
        return true;
    }
    if caller.elsewhere {
        return false;
    }
    let above_home = |folder: &Path| home.starts_with(folder);
    let everything = |folder: &Path| folder.parent().is_none();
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

/// The folder to export into, opened: a repository, or for a call from another Mac the folder of
/// that call. The store follows no link in it.
pub(super) fn repository(path: &str, caller: &Caller) -> Result<Folder, String> {
    repository_while(path, caller, || {})
}

/// The same, and a test can do something between the look at the path and the opening.
fn repository_while(path: &str, caller: &Caller, at: impl FnOnce()) -> Result<Folder, String> {
    let given = Path::new(path);
    if !given.is_absolute() {
        return Err(format!("`{path}` is not a full path"));
    }
    let real = given.canonicalize();
    if !caller.elsewhere {
        let no_repository = || {
            format!(
                "`{path}` is not the root of a git repository, and a package is written nowhere \
                 else"
            )
        };
        let real = real.map_err(|e| format!("cannot find `{path}`: {e}"))?;
        at();
        let repo = Folder::open_itself(&real).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotADirectory => no_repository(),
            _ => format!("cannot open `{path}`: {e}"),
        })?;
        // A folder, or a file in a worktree.
        return match repo.has(".git") {
            true => Ok(repo),
            false => Err(no_repository()),
        };
    }
    let own = own_folder(caller).ok_or(
        "this call from another Mac has no folder of its own on the Mac with the records, so no \
         package can be written for it",
    )?;
    // Not said apart: what there is on this Mac is nothing for a session on another one.
    let outside = || {
        format!(
            "`{path}` is outside the folder of this call. For a session on another Mac, a package \
             is written nowhere else"
        )
    };
    let real = real.ok().filter(|real| real.starts_with(own));
    let real = real.ok_or_else(outside)?;
    at();
    let folder = Folder::open_itself(&real).map_err(|_| outside())?;
    // A folder on the way can have been exchanged, so the opened one is asked where it is.
    let is = place(folder.file()).map_err(|_| outside())?;
    is.starts_with(own).then_some(folder).ok_or_else(outside)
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
    use serde_json::Value;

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

    #[test]
    fn a_folder_exchanged_for_a_link_is_not_exported_into() {
        for exchanged in ["call/a", "call/a/repo"] {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().canonicalize().unwrap();
            std::fs::create_dir_all(home.join("call/a/repo")).unwrap();
            std::fs::create_dir_all(home.join("away/repo")).unwrap();
            let caller = Caller {
                elsewhere: true,
                folder: home.join("call"),
                home: Some(home.clone()),
                temporary: vec![],
            };
            let path = home.join("call/a/repo").display().to_string();
            assert!(repository(&path, &caller).is_ok());
            let got = repository_while(&path, &caller, || {
                std::fs::rename(home.join(exchanged), home.join("was")).unwrap();
                std::os::unix::fs::symlink(home.join("away"), home.join(exchanged)).unwrap();
            });
            let no = got.err().expect(exchanged);
            assert!(no.contains("outside the folder of this call"), "{no}");
        }
    }

    fn png(of: u8, bytes: usize) -> Vec<u8> {
        let mut all = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut part = |name: &[u8], holds: &[u8]| {
            all.extend((holds.len() as u32).to_be_bytes());
            all.extend(name);
            all.extend(holds);
            all.extend([0; 4]);
        };
        part(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]);
        part(b"IDAT", &vec![of; bytes]);
        part(b"IEND", &[]);
        all
    }

    fn holds(what: &str) -> Vec<u8> {
        match what {
            "png" => png(1, 9),
            "other png" => png(2, 9),
            "large png" => png(1, MAX_FIGURE_BYTES),
            "text" => b"a secret".into(),
            "nothing" => vec![],
            "begins like a png" => b"\x89PNG\r\n\x1a\na secret".into(),
            "png and text" => [png(1, 9), b"a secret".into()].concat(),
            other => panic!("no content {other}"),
        }
    }

    /// Put it there. What is in its place already is moved away first.
    fn make(root: &Path, this: &Value) {
        let text = |k: &str| this[k].as_str();
        let at = root.join(text("file").or(text("link")).expect("a file or a link"));
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        if at.symlink_metadata().is_ok() {
            std::fs::rename(&at, root.join("was")).unwrap();
        }
        match text("to") {
            Some(to) => std::os::unix::fs::symlink(root.join(to), at).unwrap(),
            None => std::fs::write(at, holds(text("holds").unwrap_or("png"))).unwrap(),
        }
    }

    /// Millryte has the same rule for the pictures that it sends from a joined Mac, and tests it
    /// with the same list. `tests/figures/cases.json` is its file of that name, unchanged: blob
    /// 4b7a769950526fcbddd0ecb642c61adc1772a766 of its repository.
    #[test]
    fn a_figure_is_read_in_the_cases_that_millryte_has_too() {
        let all = include_str!("../../tests/figures/cases.json");
        let all: Value = serde_json::from_str(all).unwrap();
        let cases = all["cases"].as_array().unwrap();
        assert!(cases.len() >= 40, "{}", cases.len());
        let mut wrong = vec![];
        for (case, elsewhere) in cases.iter().flat_map(|c| [(c, false), (c, true)]) {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let text = |k: &str, or| case[k].as_str().unwrap_or(or).to_string();
            let caller = Caller {
                elsewhere,
                folder: root.join(text("works_in", "home/work")),
                home: Some(root.join("home")),
                temporary: vec![root.join(text("temporary", "tmp"))],
            };
            for folder in [&caller.folder, &root.join("home"), &root.join("tmp")] {
                std::fs::create_dir_all(folder).unwrap();
            }
            for this in case["make"].as_array().unwrap() {
                make(&root, this);
            }
            // Not joined as parts, so that `..` stays in it.
            let mut path = format!("{}/{}", root.display(), text("path", ""));
            // From another Mac, only the folder of the call is left of the allowed ones.
            let sent = || Path::new(&path).canonicalize().unwrap();
            let read = case["is"] == "read" && (!elsewhere || sent().starts_with(&caller.folder));
            if case["relative"] == true {
                path = format!("{}{}", "../".repeat(64), &path[1..]);
            }
            let got = figure_while(&path, &caller, |step| {
                let now = match step {
                    Step::Looked => &case["looked"],
                    Step::Opened => &case["opened"],
                };
                if !now.is_null() {
                    make(&root, now);
                }
            });
            let right = match &got {
                Ok(bytes) => read && case["gives"].as_str().is_none_or(|g| *bytes == holds(g)),
                // The agent hears which one it was, and never what is in it.
                Err(why) => !read && why.contains(&path) && !why.contains("a secret"),
            };
            if !right {
                let got = got.map(|b| b.len());
                wrong.push(format!("{}, elsewhere {elsewhere}: {got:?}", case["name"]));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
