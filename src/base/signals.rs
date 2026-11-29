//! Stopping cleanly: Ctrl+C and systemd's SIGTERM set a flag that every wait checks, so the bot finishes the request it
//! is in and returns instead of dying mid-write.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

static STOPPED: AtomicBool = AtomicBool::new(false);
static START: OnceLock<Instant> = OnceLock::new();

/// We were told to stop (Ctrl+C or SIGTERM).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interrupted;

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("interrupted")
    }
}

impl std::error::Error for Interrupted {}

extern "C" fn on_signal(_: libc::c_int) {
    STOPPED.store(true, Ordering::SeqCst);
}

/// Route SIGINT and SIGTERM to the stop flag (once per process).
pub fn install_handlers() {
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }
}

/// Has the process been told to stop?
pub fn stopped() -> bool {
    STOPPED.load(Ordering::SeqCst)
}

/// Ask everything to stop (tests, and the supervisor when it gives up).
pub fn request_stop() {
    STOPPED.store(true, Ordering::SeqCst);
}

/// Clear the stop flag (tests only).
pub fn reset_stop() {
    STOPPED.store(false, Ordering::SeqCst);
}

/// Seconds on a clock that never goes backwards.
pub fn monotonic() -> f64 {
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Sleep, waking early (with `Err`) when the process is told to stop.
pub fn sleep(seconds: f64) -> Result<(), Interrupted> {
    let end = monotonic() + seconds.max(0.0);
    loop {
        if stopped() {
            return Err(Interrupted);
        }
        let left = end - monotonic();
        if left <= 0.0 {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs_f64(left.min(0.25)));
    }
}
