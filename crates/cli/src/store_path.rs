//! Which store a command works on, and the one it may not open in safe mode.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use drafting_desk_store::util::safe_mode;

fn default_store() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    Path::new(&home).join(".drafting-desk").join("desk.db")
}

/// The store: `--db`, then `$DRAFTING_DESK_DB`, then the default. In safe mode it must be
/// named, and must not be the default store by any name, nor anything in its folder.
pub fn choose(db: Option<PathBuf>) -> Result<PathBuf, String> {
    let named = db.or_else(|| std::env::var_os("DRAFTING_DESK_DB").map(PathBuf::from));
    let default = default_store();
    if !safe_mode() {
        return Ok(named.unwrap_or(default));
    }
    // By hand, a missing HOME means the folder the command runs in. Here that would leave the
    // real store unguarded.
    if !std::env::var("HOME").is_ok_and(|h| Path::new(&h).is_absolute()) {
        return Err("safe mode: HOME is not a full path, so there is no telling which store is the real one".into());
    }
    match named.filter(|p| !p.as_os_str().is_empty()) {
        // SQLite reads one as an address with settings of its own, so no check of it as a
        // path would hold.
        Some(p) if p.as_os_str().as_encoded_bytes().starts_with(b"file:") => {
            Err("safe mode: name the store as a plain path, not as a file: address".into())
        }
        None => Err("safe mode: name the store to use, with --db or DRAFTING_DESK_DB".into()),
        Some(p) => match touches(&p, &default) {
            Some(false) => Ok(p),
            Some(true) => Err(
                "safe mode: this is the real store, or in its folder. Name a copy elsewhere, with --db or DRAFTING_DESK_DB"
                    .into(),
            ),
            None => Err(format!(
                "safe mode: cannot tell whether {} is the real store. Name a copy by a plain path",
                p.display()
            )),
        },
    }
}

/// Whether a name leads to the real store or into its folder, whatever it is called, or
/// `None` if that cannot be told. The folder is closed as a whole: a store in it could take
/// the place of the real one, or of a file that SQLite keeps beside it. The rule is the same
/// in the other Millryte tools. Never by opening the store: closing that file would drop the
/// locks SQLite holds on it.
fn touches(name: &Path, real: &Path) -> Option<bool> {
    let (at, rest) = landing(name)?;
    // Another name for the file itself, such as a hard link, can be in any folder.
    let (file, file_rest) = landing(real)?;
    if id(&at)? == id(&file)? && rest == file_rest {
        return Some(true);
    }
    let (folder, folder_rest) = landing(real.parent()?)?;
    let folder = id(&folder)?;
    if !folder_rest.is_empty() {
        // Not there yet: whole names are compared, so `.drafting-desk-copy` is another folder.
        return Some(id(&at)? == folder && rest.starts_with(&folder_rest));
    }
    for above in at.ancestors() {
        if id(above)? == folder {
            return Some(true);
        }
    }
    Some(false)
}

/// What a file or folder is, whatever it is called: its device and inode.
fn id(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.dev(), m.ino()))
}

/// The deepest part of a path that exists, with no link left in it, and the names still to be
/// made in it from the top down, in one spelling for all that a Mac's disk takes for the same. Upper case and
/// then lower: a long s (U+017F) meets the plain one only that way. From the rulebook
/// (`src/millryte.rs`), as in the other Millryte tools.
fn landing(p: &Path) -> Option<(PathBuf, Vec<String>)> {
    let mut at = plain(&std::path::absolute(p).ok()?);
    let mut rest = Vec::new();
    // A link to a file that does not exist yet has to be followed by hand.
    let mut links = 0;
    loop {
        match std::fs::metadata(&at) {
            Ok(_) => {
                rest.reverse();
                return Some((at.canonicalize().ok()?, rest));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        match std::fs::read_link(&at) {
            Ok(to) => {
                links += 1;
                if links > 32 {
                    return None;
                }
                at = plain(&at.parent()?.join(to));
            }
            Err(_) => {
                // No name here means `..` after a folder that is not there: once it is made,
                // that leads elsewhere.
                rest.push(at.file_name()?.to_str()?.to_uppercase().to_lowercase());
                at.pop();
            }
        }
    }
}

/// A path without a slash or a dot at its end. With one, a link to a file that is not there
/// yet cannot be read as a link, while SQLite drops the slash and follows it.
fn plain(p: &Path) -> PathBuf {
    p.components().collect()
}
