//! Child processes for the bar (`launcher_cmd`, the `sunset` gamma daemon).
//!
//! `src/main.rs` blocks `SIGTERM`/`SIGINT` with `signalfd` **before** any worker thread starts so
//! the event loop owns shutdown (invariant #3). That mask is inherited by `exec`, which means a
//! child we spawn can never be asked to exit politely: the signal stays pending forever. Every
//! spawn therefore clears the mask in the forked child, before `exec`.

use std::process::{Command, Stdio};

/// A `Command` whose child starts with an empty signal mask.
pub fn command(prog: &str) -> Command {
    let mut cmd = Command::new(prog);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: `pre_exec` runs between fork and exec; only async-signal-safe calls are allowed
        // there, and `sigemptyset`/`sigprocmask` are exactly that.
        unsafe {
            cmd.pre_exec(|| {
                let mut set: libc::sigset_t = std::mem::zeroed();
                libc::sigemptyset(&mut set);
                libc::sigprocmask(libc::SIG_SETMASK, &set, std::ptr::null_mut());
                Ok(())
            });
        }
    }
    cmd
}

/// Fire-and-forget child: no shell, `LC_ALL=C`, every stdio detached, and a short-lived thread
/// that waits it out so the bar never collects a zombie. Used by the control centre's session
/// buttons and toggles, whose exit status nobody reads.
pub fn detached<S: AsRef<str>>(args: &[S]) {
    let Some(prog) = args.first() else {
        return;
    };
    let prog = prog.as_ref();
    let mut cmd = command(prog);
    cmd.args(args[1..].iter().map(AsRef::as_ref))
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(err) => eprintln!("lintel: failed to launch '{prog}': {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detached_ignores_empty_and_missing_commands() {
        detached::<&str>(&[]);
        // A binary that does not exist logs and returns instead of panicking.
        detached(&["lintel-not-a-real-binary-xyz"]);
    }
}
