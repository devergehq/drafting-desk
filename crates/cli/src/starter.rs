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

enum Seen {
    Runs(Program),
    Ended,
    /// It could not be asked, so nothing is known about it.
    Unknown,
}

struct Program {
    parent: pid_t,
    began: u64,
    /// `None` if its file is not known, as on a Mac when it was removed since.
    passes_on: Option<bool>,
}

impl Starter {
    /// Asked once, at the start. `None`: there is nobody to watch, as when launchd started this
    /// command, or a shell that had ended before this could look.
    pub fn find() -> Option<Starter> {
        // SAFETY: it takes nothing and cannot fail.
        Starter::from(|| unsafe { libc::getppid() })
    }

    fn from(parent: impl Fn() -> pid_t) -> Option<Starter> {
        let mut id = parent();
        // Each step goes up or begins again. More than this many is no real case.
        for _ in 0..100 {
            if id <= 1 {
                break;
            }
            id = match program(id) {
                Seen::Runs(p) => match p.passes_on {
                    Some(true) => p.parent,
                    Some(false) => return Some(Starter { id, began: p.began }),
                    // It could be a shell, which may end while the agent lives.
                    None => return None,
                },
                // Just now. The system has given what it left behind to another one.
                Seen::Ended => parent(),
                Seen::Unknown => return None,
            };
        }
        None
    }

    /// Only if that is certain. Otherwise the command goes on waiting.
    pub fn gone(&self) -> bool {
        match program(self.id) {
            Seen::Runs(p) => p.began != self.began,
            Seen::Ended => true,
            Seen::Unknown => false,
        }
    }
}

fn passes_on(path: &std::path::Path) -> Option<bool> {
    let name = path.file_name()?.to_str()?;
    // Linux says so when the file was removed or replaced since.
    let name = name.strip_suffix(" (deleted)").unwrap_or(name);
    Some(PASS_ON.contains(&name))
}

/// What the system says about a program. It is known by its file and not by its name, which for a
/// script is the script's own.
#[cfg(target_os = "macos")]
fn program(id: pid_t) -> Seen {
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
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ESRCH) => Seen::Ended,
            // Such as EPERM, for a program of another user.
            _ => Seen::Unknown,
        };
    }
    if info.pbi_status == libc::SZOMB {
        return Seen::Ended;
    }
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: it writes at most the given length.
    let length = unsafe { libc::proc_pidpath(id, path.as_mut_ptr().cast(), path.len() as u32) };
    let path = std::ffi::OsStr::from_bytes(&path[..length.max(0) as usize]);
    Seen::Runs(Program {
        parent: info.pbi_ppid as pid_t,
        began: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        passes_on: passes_on(path.as_ref()),
    })
}

#[cfg(not(target_os = "macos"))]
fn program(id: pid_t) -> Seen {
    let stat = match std::fs::read_to_string(format!("/proc/{id}/stat")) {
        Ok(stat) => stat,
        // ESRCH: it ended between the opening and the reading.
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ESRCH)) => {
            return Seen::Ended;
        }
        Err(_) => return Seen::Unknown,
    };
    // `id (name) state parent …`, and the name can hold anything. The start is field 22.
    let fields: Vec<&str> = match stat.rsplit_once(')') {
        Some((_, rest)) => rest.split_whitespace().collect(),
        None => return Seen::Unknown,
    };
    if matches!(fields.first(), Some(&("Z" | "X"))) {
        return Seen::Ended;
    }
    let number = |at: usize| fields.get(at).and_then(|f| f.parse::<u64>().ok());
    let (Some(parent), Some(began)) = (number(1), number(19)) else {
        return Seen::Unknown;
    };
    let file = std::fs::read_link(format!("/proc/{id}/exe"));
    Seen::Runs(Program {
        parent: parent as pid_t,
        began,
        passes_on: file.ok().and_then(|f| passes_on(&f)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_known_by_its_file_and_its_start() {
        let runs = |id| match program(id) {
            Seen::Runs(p) => p,
            _ => panic!("{id} runs"),
        };
        let me = runs(std::process::id() as pid_t);
        assert_eq!(me.parent, unsafe { libc::getppid() });
        assert!(me.passes_on == Some(false) && me.began > 0);
        let mut shell = std::process::Command::new("/bin/sh")
            .args(["-c", "read x; exit"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let id = shell.id() as pid_t;
        let seen = runs(id);
        assert_eq!(seen.passes_on, Some(true));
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

    /// Not a test: what the next one starts.
    #[test]
    fn stand_in() {
        if std::env::var_os("STAND_IN").is_some() {
            let _ = std::io::stdin().read_line(&mut String::new());
        }
    }

    /// An update can take the file away from a shell that runs. It must not be taken for the agent.
    #[test]
    fn a_shell_whose_file_is_gone_is_not_taken_for_the_agent() {
        let dir = tempfile::tempdir().unwrap();
        let shell = dir.path().join("dash");
        std::fs::copy(std::env::current_exe().unwrap(), &shell).unwrap();
        let mut c = std::process::Command::new(&shell)
            .args(["--exact", "starter::tests::stand_in"])
            .env("STAND_IN", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let id = c.id() as pid_t;
        let me = std::process::id() as pid_t;
        assert_eq!(Starter::from(|| id).unwrap().id, me, "past the shell");
        std::fs::remove_file(&shell).unwrap();
        // Linux still knows its name. A Mac does not, and then nobody is watched.
        let now = Starter::from(|| id).map(|s| s.id);
        assert_eq!(now, (!cfg!(target_os = "macos")).then_some(me));
        c.kill().unwrap();
        c.wait().unwrap();
    }

    /// The first program of a Mac belongs to another user, so it tells this one nothing.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_cannot_be_asked_is_not_taken_for_ended() {
        if unsafe { libc::getuid() } == 0 {
            return;
        }
        assert!(matches!(program(1), Seen::Unknown));
        assert!(!Starter { id: 1, began: 5 }.gone());
    }
}
