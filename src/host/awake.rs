//! Keeps the machine awake while the bot plays, however it was started (the service or a terminal).
//!
//! Each lock is a small helper process that holds an inhibition for as long as it runs: `systemd-inhibit` (logind:
//! no idle sleep, no suspend) and, where the desktop has one, its own (`kde-inhibit`: KDE's power management and
//! screen locker, which would otherwise suspend a laptop or turn the screen off; a Wayland compositor stops drawing
//! a window on a dark screen, and the game would freeze with it). The helper runs `cat` on a pipe from the bot, so
//! when the bot exits, whichever way, the pipe closes, `cat` ends and the lock goes with it.

use std::process::{Child, Command, Stdio};

use crate::logging::Logger;
use crate::{log_info, log_warning};

/// The logger of this module.
static LOG: Logger = Logger::new("sdvbot.awake");

/// The reason given for holding the lock.
const WHY: &str = "Playing Stardew Valley";

/// The helpers that can hold a lock: (program, its arguments before the command it runs).
fn helpers() -> Vec<(&'static str, Vec<String>)> {
    vec![
        ("systemd-inhibit", vec!["--what=idle:sleep".into(), "--who=sdvbot".into(), format!("--why={WHY}"), "--mode=block".into()]),
        ("kde-inhibit", vec!["--power".into(), "--screenSaver".into()]),
        ("gnome-session-inhibit", vec!["--inhibit".into(), "idle:suspend".into(), "--reason".into(), WHY.into()]),
    ]
}

/// Whether a program is found on the `PATH`.
fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

/// The locks held; dropped (or the bot gone), they are released.
pub struct KeepAwake {
    /// the helper processes holding the locks
    children: Vec<Child>,
}

impl KeepAwake {
    /// Take every lock this machine offers. None at all is only a warning: the bot plays anyway.
    pub fn start() -> KeepAwake {
        let mut children = Vec::new();
        let mut names = Vec::new();
        for (program, args) in helpers() {
            if !on_path(program) {
                continue;
            }
            match Command::new(program).args(&args).arg("cat").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
                Ok(child) => {
                    children.push(child);
                    names.push(program);
                }
                Err(e) => log_warning!(LOG, "could not start {program}: {e}"),
            }
        }
        if names.is_empty() {
            log_warning!(LOG, "nothing here can keep the machine awake (no systemd-inhibit): it may sleep while the bot plays");
        } else {
            log_info!(LOG, "keeping the machine awake while the bot plays ({})", names.join(", "));
        }
        KeepAwake { children }
    }

    /// How many locks are held now (a helper that exited, say the desktop's after a logout, holds none).
    pub fn held(&mut self) -> usize {
        self.children.iter_mut().map(|c| matches!(c.try_wait(), Ok(None))).filter(|alive| *alive).count()
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        for child in &mut self.children {
            // closing its stdin ends `cat`; kill in case it is stuck
            drop(child.stdin.take());
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
