//! A folder that is held open. What is done in it is done in that very folder, also when another
//! program puts something else at its path meanwhile, and no name in it is followed as a link.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{
    fstat, mkdirat, openat, renameat, statat, unlinkat, AtFlags, Dir, FileType, Mode, OFlags, CWD,
};
use rustix::io::Errno;

use crate::error::{Result, StoreError};

pub struct Folder {
    dir: File,
    /// Where it was opened. For messages, and to look whether it is still there.
    path: PathBuf,
}

fn failed(e: Errno) -> StoreError {
    StoreError::Io(e.into())
}

/// How the system says that a name is a link, or no folder.
fn is_no_folder(e: Errno) -> bool {
    [Errno::LOOP, Errno::NOTDIR, Errno::MLINK].contains(&e)
}

const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);

impl Folder {
    /// Open it, through any link on the way.
    pub fn open(path: &Path) -> std::io::Result<Folder> {
        Folder::with(path, FOLDER)
    }

    /// The same, but the last name in the path may not be a link.
    pub fn open_itself(path: &Path) -> std::io::Result<Folder> {
        Folder::with(path, FOLDER.union(OFlags::NOFOLLOW))
    }

    fn with(path: &Path, how: OFlags) -> std::io::Result<Folder> {
        let dir = openat(CWD, path, how, Mode::empty())?;
        Ok(Folder {
            dir: dir.into(),
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file(&self) -> &File {
        &self.dir
    }

    /// Whether there is something of this name, or behind it if it is a link.
    pub fn has(&self, name: &str) -> bool {
        statat(&self.dir, name, AtFlags::empty()).is_ok()
    }

    fn kind(&self, name: &str) -> Result<Option<FileType>> {
        match statat(&self.dir, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => Ok(Some(FileType::from_raw_mode(stat.st_mode))),
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }

    pub(crate) fn holds(&self, name: &str) -> Result<bool> {
        Ok(self.kind(name)?.is_some())
    }

    pub(crate) fn has_link(&self, name: &str) -> Result<bool> {
        Ok(self.kind(name)? == Some(FileType::Symlink))
    }

    /// Whether there is a folder of this name. Anything else of this name is refused.
    pub(crate) fn has_folder(&self, name: &str) -> Result<bool> {
        let at = || self.path.join(name).display().to_string();
        match self.kind(name)? {
            None => Ok(false),
            Some(FileType::Directory) => Ok(true),
            Some(FileType::Symlink) => Err(StoreError::Invalid(format!(
                "`{}` is a link. A package is written only into the repository itself",
                at()
            ))),
            Some(_) => Err(StoreError::Invalid(format!("`{}` is not a folder", at()))),
        }
    }

    fn inner(&self, name: &OsStr) -> rustix::io::Result<Folder> {
        let how = FOLDER.union(OFlags::NOFOLLOW);
        Ok(Folder {
            dir: openat(&self.dir, name, how, Mode::empty())?.into(),
            path: self.path.join(name),
        })
    }

    /// The folder of this name in it, which has to be there.
    pub(crate) fn existing(&self, name: &str) -> Result<Folder> {
        self.inner(name.as_ref()).map_err(failed)
    }

    /// The folder of this name in it, made if there is none.
    pub(crate) fn below(&self, name: &str) -> Result<Folder> {
        if !self.has_folder(name)? {
            match mkdirat(&self.dir, name, Mode::from_raw_mode(0o777)) {
                // Another export can have made it in this moment.
                Ok(()) | Err(Errno::EXIST) => {}
                Err(e) => return Err(failed(e)),
            }
        }
        self.existing(name)
    }

    /// A new folder of this name in it.
    pub(crate) fn make(&self, name: &str) -> Result<Folder> {
        mkdirat(&self.dir, name, Mode::from_raw_mode(0o777)).map_err(failed)?;
        self.existing(name)
    }

    /// Write new files, each with its path below this folder.
    pub(crate) fn write(&self, files: &[(String, String)]) -> Result<()> {
        for (path, text) in files {
            let mut folders: Vec<&str> = path.split('/').collect();
            let name = folders.pop().unwrap_or_default();
            let mut last: Option<Folder> = None;
            for folder in folders {
                last = Some(last.as_ref().unwrap_or(self).below(folder)?);
            }
            let new = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
            let dir = &last.as_ref().unwrap_or(self).dir;
            let file = openat(dir, name, new, Mode::from_raw_mode(0o666)).map_err(failed)?;
            File::from(file).write_all(text.as_bytes())?;
        }
        Ok(())
    }

    pub(crate) fn rename(&self, from: &str, to: &str) -> Result<()> {
        renameat(&self.dir, from, &self.dir, to).map_err(failed)
    }

    /// Delete what has this name, with all that is in it. Of a link, only the link.
    pub(crate) fn remove(&self, name: &OsStr) -> Result<()> {
        let folder = match self.inner(name) {
            Ok(folder) => folder,
            Err(Errno::NOENT) => return Ok(()),
            Err(e) if is_no_folder(e) => {
                return unlinkat(&self.dir, name, AtFlags::empty()).map_err(failed)
            }
            Err(e) => return Err(failed(e)),
        };
        for inside in folder.names()? {
            folder.remove(&inside)?;
        }
        unlinkat(&self.dir, name, AtFlags::REMOVEDIR).map_err(failed)
    }

    fn names(&self) -> Result<Vec<OsString>> {
        let mut names = Vec::new();
        for entry in Dir::read_from(&self.dir).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let name = entry.file_name().to_bytes();
            if name != b"." && name != b".." {
                names.push(OsStr::from_bytes(name).to_os_string());
            }
        }
        Ok(names)
    }

    /// Whether the two are one and the same folder.
    pub(crate) fn is(&self, other: &Folder) -> Result<bool> {
        let (a, b) = (fstat(&self.dir), fstat(&other.dir));
        let (a, b) = (a.map_err(failed)?, b.map_err(failed)?);
        Ok((a.st_dev, a.st_ino) == (b.st_dev, b.st_ino))
    }
}
