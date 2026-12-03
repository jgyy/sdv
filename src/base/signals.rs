//! Stopping cleanly: Ctrl+C and systemd's SIGTERM set a flag that every wait checks, so the bot finishes the request it
//! is in and returns instead of dying mid-write.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

/// Set once the process has been told to stop.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// When the monotonic clock started (the first time it was read).
static START: OnceLock<Instant> = OnceLock::new();

/// We were told to stop (Ctrl+C or SIGTERM).
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("interrupted")]
pub struct Interrupted;

/// The signal handler: sets the stop flag and nothing else (all a handler may safely do).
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

/// The game's own count of time (the bridge's pulse: 120 units to a second of the bot's patience, however fast the
/// game is run), as last heard; and what was counted before a game that started its count again.
static PULSE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// The pulse counted before the game last started its count again.
static BEFORE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// The game says how far its count of time has come.
pub fn set_pulse(pulse: i64) {
    let last = PULSE.swap(pulse, Ordering::SeqCst);
    if pulse < last {
        BEFORE.fetch_add(last, Ordering::SeqCst);
    }
}

/// Seconds on the clock the bot's patience is measured by: the game's own time once it has been heard from (a
/// faster game is waited on no longer, in its own terms, than a slow one), the wall clock until then. Never backwards.
pub fn clock() -> f64 {
    match PULSE.load(Ordering::SeqCst) {
        0 => monotonic(),
        pulse => (BEFORE.load(Ordering::SeqCst) + pulse) as f64 / 120.0,
    }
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
