//! Waiting for the signals that ask us to do something: re-read the input,
//! write the output, or stop (so we can save before we do).

use std::mem::MaybeUninit;
use std::ptr;

/// What a signal asks us to do
#[derive(Clone, Copy, Debug)]
pub enum Request {
    /// Re-read the input
    Reload,
    /// Write the output
    Write,
    /// Save and exit
    Stop,
}

/// The signals we handle. We're asked to stop by Ctrl-C, `kill`, and a closed terminal.
const SIGNALS: [(libc::c_int, Request); 5] = [
    (libc::SIGUSR1, Request::Reload),
    (libc::SIGUSR2, Request::Write),
    (libc::SIGINT, Request::Stop),
    (libc::SIGTERM, Request::Stop),
    (libc::SIGHUP, Request::Stop),
];

/// Blocked signals, which are held for `wait` rather than killing us
pub struct Signals(libc::sigset_t);

impl Signals {
    /// Blocks the signals we handle, in this thread and any it spawns from now
    /// on. Call it before spawning threads: a signal kills us if any
    /// thread hasn't blocked it.
    ///
    /// Leaves out signals that we were started ignoring (e.g., SIGHUP under
    /// `nohup`). Returns `None` if that's all of them.
    pub fn block() -> Option<Self> {
        let signals: Vec<_> = SIGNALS
            .into_iter()
            .map(|(signal, _)| signal)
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
            Some(Signals(set))
        }
    }

    /// Waits for the next signal, returning what it asks for
    pub fn wait(&self) -> Request {
        loop {
            let mut signal = 0;
            // SAFETY: both pointers are to initialized values that outlive the call
            unsafe { libc::sigwait(&self.0, &mut signal) };
            if let Some((_, request)) = SIGNALS.iter().find(|(s, _)| *s == signal) {
                return *request;
            }
        }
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
