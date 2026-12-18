//! Child processes for the bar (`launcher_cmd`, the `sunset` gamma daemon).
//!
//! `src/main.rs` blocks `SIGTERM`/`SIGINT` with `signalfd` **before** any worker thread starts so
//! the event loop owns shutdown (invariant #3). That mask is inherited by `exec`, which means a
//! child we spawn can never be asked to exit politely: the signal stays pending forever. Every
//! spawn therefore clears the mask in the forked child, before `exec`.

use std::process::Command;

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
