//! Whether the agent that started this command still runs. If it was killed, a command that waits is
//! left over: it would take the user's next message, and nobody would ever read what it says.

use libc::pid_t;

/// The program that waits for this one: the first above it that is no shell. An agent starts its
/// commands through a shell or a script. That one can live on when the agent is killed, and it can
/// end while the agent goes on, so it says nothing about the agent.
pub struct Starter {
    id: pid_t,
    /// When it began: another program can get the same id later.
    began: u64,
}

/// What stands between an agent and its command, and only passes it on.
const PASS_ON: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "fish", "busybox", "timeout", "gtimeout",
];

struct Program {
    parent: pid_t,
    began: u64,
    passes_on: bool,
}

impl Starter {
    /// Asked once, at the start. `None`: there is nobody to watch, as when launchd started this
    /// command, or a shell that had ended before this could look.
    pub fn find() -> Option<Starter> {
        // SAFETY: it takes nothing and cannot fail.
        let parent = || unsafe { libc::getppid() };
        let mut id = parent();
        // Each step goes up or begins again. More than this many is no real case.
        for _ in 0..100 {
            if id <= 1 {
                break;
            }
            id = match program(id) {
                Some(p) if p.passes_on => p.parent,
                Some(p) => return Some(Starter { id, began: p.began }),
                // It ended just now. The system has given what it left behind to another one.
                None => parent(),
            };
        }
        None
    }

    pub fn gone(&self) -> bool {
        program(self.id).is_none_or(|p| p.began != self.began)
    }
}

fn passes_on(path: &std::path::Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str());
    name.is_some_and(|n| PASS_ON.contains(&n))
}

/// A program that runs, or `None`. By its file and not by its name, which for a script is the
/// script's own.
#[cfg(target_os = "macos")]
fn program(id: pid_t) -> Option<Program> {
    use std::os::unix::ffi::OsStrExt;
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: all zeros is a value of this struct, and the call writes at most `size` into it.
    let (got, info) = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let into = (&raw mut info).cast();
        let got = libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, into, size);
        (got, info)
    };
    if got != size {
        // One of another user, such as `login`, tells nothing about itself but that it runs.
        let other = std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        return other.then_some(Program {
            parent: 0,
            began: 0,
            passes_on: false,
        });
    }
    if info.pbi_status == libc::SZOMB {
        return None;
    }
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: it writes at most the given length.
    let length = unsafe { libc::proc_pidpath(id, path.as_mut_ptr().cast(), path.len() as u32) };
    let path = std::ffi::OsStr::from_bytes(&path[..length.max(0) as usize]);
    Some(Program {
        parent: info.pbi_ppid as pid_t,
        began: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        passes_on: passes_on(path.as_ref()),
    })
}

#[cfg(not(target_os = "macos"))]
fn program(id: pid_t) -> Option<Program> {
    let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    // `id (name) state parent …`, and the name can hold anything. The start is field 22.
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    if matches!(*fields.first()?, "Z" | "X") {
        return None;
    }
    let file = std::fs::read_link(format!("/proc/{id}/exe"));
    Some(Program {
        parent: fields.get(1)?.parse().ok()?,
        began: fields.get(19)?.parse().ok()?,
        passes_on: file.is_ok_and(|f| passes_on(&f)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_known_by_its_file_and_its_start() {
        let me = program(std::process::id() as pid_t).unwrap();
        assert_eq!(me.parent, unsafe { libc::getppid() });
        assert!(!me.passes_on && me.began > 0);
        let mut shell = std::process::Command::new("/bin/sh")
            .args(["-c", "read x; exit"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let id = shell.id() as pid_t;
        let seen = program(id).unwrap();
        assert!(seen.passes_on);
        let it = |began| Starter { id, began };
        assert!(!it(seen.began).gone());
        assert!(it(seen.began + 1).gone(), "another one with the same id");
        shell.kill().unwrap();
        // Ended, and nobody has asked how: then it still has its number.
        while !it(seen.began).gone() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        shell.wait().unwrap();
        assert!(it(seen.began).gone());
    }
}
