//! Whether the program that started this one still runs. If it was killed, a command that waits is
//! left over: it would take the user's next message, and nobody would ever read what it says.

use libc::pid_t;

/// The program that started this one, and the one above it: an agent starts its commands through a
/// shell, and the shell lives on when the agent is killed.
pub struct Starter {
    parent: pid_t,
    above: Option<pid_t>,
}

impl Starter {
    pub fn find() -> Starter {
        // SAFETY: it takes nothing and cannot fail.
        let parent = unsafe { libc::getppid() };
        Starter {
            parent,
            above: parent_of(parent),
        }
    }

    /// Whether one of the two has ended since. The system gives what they leave behind to another
    /// program, so no number is compared with one that is in use again.
    pub fn gone(&self) -> bool {
        let now = Starter::find();
        now.parent != self.parent
            || matches!((now.above, self.above), (Some(now), Some(then)) if now != then)
    }
}

#[cfg(target_os = "macos")]
fn parent_of(id: pid_t) -> Option<pid_t> {
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: all zeros is a value of this struct, and the call writes at most `size` into it.
    let (got, info) = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let into = (&raw mut info).cast();
        let got = libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, into, size);
        (got, info)
    };
    (got == size).then_some(info.pbi_ppid as pid_t)
}

#[cfg(not(target_os = "macos"))]
fn parent_of(id: pid_t) -> Option<pid_t> {
    let stat = std::fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    // `id (name) state parent …`, and the name can hold anything.
    let after = stat.rsplit_once(')')?.1;
    after.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parent_of_this_program_is_found_from_outside_too() {
        let me = std::process::id() as pid_t;
        assert_eq!(parent_of(me), Some(unsafe { libc::getppid() }));
        assert!(!Starter::find().gone());
    }
}
