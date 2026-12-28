//! Where a package or a project export may be written: one rule for the two commands and the agent
//! tool, and nobody else decides it.
//!
//! On this Mac a command writes where the user says, through any link, and a tool only into the
//! root of a git repository. **For a call from another Mac all three write into the folder of that
//! call and nowhere else, and follow no link in it.** Millryte brings the files from there to the
//! repository on the other Mac.

use std::path::{Path, PathBuf};

use drafting_desk_store::folder::Folder;

use crate::place::place;

/// What asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Command,
    Tool,
}

/// A call from another Mac.
#[derive(Debug, Clone)]
pub struct FromAnotherMac {
    /// The folder that Millryte made for it, with no link left in it.
    pub folder: PathBuf,
    /// Of the user, on this Mac.
    pub home: Option<PathBuf>,
}

/// Where to write.
pub enum To {
    /// Where the user said. The store opens it, and follows links.
    Named(PathBuf),
    /// Opened and looked at. The store follows no link in it.
    Opened(Folder),
}

/// Whether the folder opens no more than itself. In `/`, in the home folder or above it, it would
/// open all of that. Without a home folder that cannot be told.
pub fn is_its_own(folder: &Path, home: Option<&Path>) -> bool {
    home.is_some_and(|home| !home.starts_with(folder))
}

pub fn export_to(path: &Path, by: By, call: Option<&FromAnotherMac>) -> Result<To, String> {
    export_to_while(path, by, call, || {})
}

/// The same, and a test can do something between the look at the path and the opening.
fn export_to_while(
    path: &Path,
    by: By,
    call: Option<&FromAnotherMac>,
    at: impl FnOnce(),
) -> Result<To, String> {
    // A tool has no folder that the agent would know of.
    if by == By::Tool && !path.is_absolute() {
        return Err(format!("`{}` is not a full path", path.display()));
    }
    match (call, by) {
        (Some(call), _) => in_the_call(path, call, at).map(To::Opened),
        (None, By::Command) => Ok(To::Named(path.into())),
        (None, By::Tool) => in_a_repository(path, at).map(To::Opened),
    }
}

fn in_a_repository(path: &Path, at: impl FnOnce()) -> Result<Folder, String> {
    let named = path.display();
    let no_repository = || {
        format!(
            "`{named}` is not the root of a git repository, and a package is written nowhere else"
        )
    };
    let real = path
        .canonicalize()
        .map_err(|e| format!("cannot find `{named}`: {e}"))?;
    at();
    let repo = Folder::open_itself(&real).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotADirectory => no_repository(),
        _ => format!("cannot open `{named}`: {e}"),
    })?;
    // A folder, or a file in a worktree.
    match repo.has(".git") {
        true => Ok(repo),
        false => Err(no_repository()),
    }
}

fn in_the_call(path: &Path, call: &FromAnotherMac, at: impl FnOnce()) -> Result<Folder, String> {
    let own = call.folder.as_path();
    if !is_its_own(own, call.home.as_deref()) {
        return Err(
            "this call from another Mac has no folder of its own on the Mac with the records, so \
             no package can be written for it"
                .into(),
        );
    }
    // Not said apart: what there is on this Mac is nothing for a session on another one.
    let outside = || {
        format!(
            "`{}` is outside the folder of this call. For a session on another Mac, a package is \
             written nowhere else",
            path.display()
        )
    };
    // The look further down decides. This one is here so that no folder outside is even opened: macOS
    // could ask the user of this Mac whether this program may.
    let real = path.canonicalize().ok();
    let real = real.filter(|real| real.starts_with(own));
    let real = real.ok_or_else(outside)?;
    at();
    let folder = Folder::open_itself(&real).map_err(|_| outside())?;
    // A folder on the way can have been exchanged, so the opened one is asked where it is.
    let is = place(folder.file()).map_err(|_| outside())?;
    is.starts_with(own).then_some(folder).ok_or_else(outside)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_outside_the_call_is_not_even_opened() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(home.join("call")).unwrap();
        std::fs::create_dir_all(home.join("away")).unwrap();
        std::os::unix::fs::symlink(home.join("away"), home.join("call/link")).unwrap();
        let call = FromAnotherMac {
            folder: home.join("call"),
            home: Some(home.clone()),
        };
        for by in [By::Command, By::Tool] {
            for path in ["away", "call/link", "call/../away"] {
                let got = export_to_while(&home.join(path), by, Some(&call), || {
                    panic!("{path} would be opened")
                });
                let no = got.err().expect(path);
                assert!(no.contains("outside the folder of this call"), "{no}");
            }
        }
    }

    #[test]
    fn a_folder_exchanged_for_a_link_is_not_exported_into() {
        for (by, exchanged) in [By::Command, By::Tool]
            .into_iter()
            .flat_map(|by| [(by, "call/a"), (by, "call/a/repo")])
        {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().canonicalize().unwrap();
            std::fs::create_dir_all(home.join("call/a/repo")).unwrap();
            std::fs::create_dir_all(home.join("away/repo")).unwrap();
            let call = FromAnotherMac {
                folder: home.join("call"),
                home: Some(home.clone()),
            };
            let path = home.join("call/a/repo");
            assert!(export_to(&path, by, Some(&call)).is_ok());
            let got = export_to_while(&path, by, Some(&call), || {
                std::fs::rename(home.join(exchanged), home.join("was")).unwrap();
                std::os::unix::fs::symlink(home.join("away"), home.join(exchanged)).unwrap();
            });
            let no = got.err().expect(exchanged);
            assert!(no.contains("outside the folder of this call"), "{no}");
        }
    }
}
