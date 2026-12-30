//! Where an open file or folder is. The answer comes from the system and not from a path, so
//! nothing that is at the path by now can change it.

use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// By the system's own account, with no link left in it.
#[cfg(target_os = "macos")]
pub fn place(file: &File) -> Result<PathBuf> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStringExt;
    let mut to = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: F_GETPATH writes at most PATH_MAX bytes, with a zero at the end.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, to.as_mut_ptr()) } == -1 {
        return Err(Error::last_os_error());
    }
    to.truncate(to.iter().position(|b| *b == 0).unwrap_or(to.len()));
    Ok(std::ffi::OsString::from_vec(to).into())
}

#[cfg(not(target_os = "macos"))]
pub fn place(file: &File) -> Result<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

/// Where a folder is. It is opened first, and its path is not followed a second time.
pub fn of_folder(folder: &Path) -> Result<PathBuf> {
    of_folder_while(folder, || {})
}

/// The same, and a test can do something in between.
fn of_folder_while(folder: &Path, at: impl FnOnce()) -> Result<PathBuf> {
    let open = File::open(folder)?;
    at();
    let is = place(&open)?;
    // Of a folder that is deleted the system still says where it was.
    let (there, own) = (std::fs::symlink_metadata(&is)?, open.metadata()?);
    if (there.dev(), there.ino()) != (own.dev(), own.ino()) {
        return Err(Error::new(ErrorKind::NotFound, "it was moved or deleted"));
    }
    Ok(is)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_where_it_was_opened_and_not_where_its_path_leads_by_now() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (call, away, was) = (root.join("call"), root.join("away"), root.join("was"));
        std::fs::create_dir(&call).unwrap();
        std::fs::create_dir(&away).unwrap();
        assert_eq!(of_folder(&call).unwrap(), call);
        let is = of_folder_while(&call, || {
            std::fs::rename(&call, &was).unwrap();
            std::os::unix::fs::symlink(&away, &call).unwrap();
        });
        assert_eq!(is.unwrap(), was);
        let gone = of_folder_while(&was, || std::fs::remove_dir(&was).unwrap());
        assert!(gone.is_err(), "{gone:?}");
        let another = of_folder_while(&away, || {
            std::fs::remove_dir(&away).unwrap();
            std::fs::create_dir(&away).unwrap();
        });
        assert!(another.is_err(), "{another:?}");
    }
}
