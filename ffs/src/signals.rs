//! Waiting for the signals that ask us to stop, so we can save before we do.

use std::mem::MaybeUninit;
use std::ptr;

/// The signals that ask us to stop: Ctrl-C, `kill`, and a closed terminal
const STOP_SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];

/// Blocked signals, which are held for `wait` rather than killing us
pub struct StopSignals(libc::sigset_t);

impl StopSignals {
    /// Blocks the signals that ask us to stop, in this thread and any it spawns
    /// from now on. Call it before spawning threads: a signal kills us if any
    /// thread hasn't blocked it.
    ///
    /// Leaves out signals that we were started ignoring (e.g., SIGHUP under
    /// `nohup`). Returns `None` if that's all of them.
    pub fn block() -> Option<Self> {
        let signals: Vec<_> = STOP_SIGNALS
            .into_iter()
            .filter(|signal| !is_ignored(*signal))
            .collect();
        if signals.is_empty() {
            return None;
        }

        // SAFETY: `sigemptyset` initializes `set`, and the signals are all valid
        unsafe {
            let mut set = MaybeUninit::uninit();
            libc::sigemptyset(set.as_mut_ptr());
            let mut set = set.assume_init();
            for signal in signals {
                libc::sigaddset(&mut set, signal);
            }
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, ptr::null_mut());
            Some(StopSignals(set))
        }
    }

    /// Waits for the next signal
    pub fn wait(&self) {
        let mut signal = 0;
        // SAFETY: both pointers are to initialized values that outlive the call
        while unsafe { libc::sigwait(&self.0, &mut signal) } != 0 {}
    }
}

fn is_ignored(signal: libc::c_int) -> bool {
    let mut action = MaybeUninit::<libc::sigaction>::uninit();
    // SAFETY: with no new action, this only fills in `action`, which we read only on success
    unsafe {
        libc::sigaction(signal, ptr::null(), action.as_mut_ptr()) == 0
            && action.assume_init().sa_sigaction == libc::SIG_IGN
    }
}
