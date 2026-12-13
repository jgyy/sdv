//! Steam, which the Steam copy of the game needs: SMAPI is started directly, so nothing else would start Steam first.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::base::{self, Interrupted};
use crate::host::os::Os;
use crate::logging::Logger;
use crate::supervisor::{own_session, pids_where, STEAM_APP_ID};
use crate::{log_info, log_warning};

/// The logger of this module.
static LOG: Logger = Logger::new("sdvbot.steam");

/// Seconds Steam may take to log in (it may update itself first) before the game is launched anyway.
const LOGIN_TIMEOUT: f64 = 120.0;

/// The game folder belongs to a Steam library (`steamapps/common/<game>`, or on macOS the bundle's
/// `steamapps/common/<game>/Contents/MacOS`), not to a GOG or other copy.
pub fn needed(game_dir: &Path) -> bool {
    let manifest = format!("appmanifest_{STEAM_APP_ID}.acf");
    game_dir.ancestors().skip(1).take(5).any(|above| above.file_name().is_some_and(|n| n == "steamapps") && above.join(&manifest).is_file())
}

/// Whether the Steam client is running.
fn running() -> bool {
    // the client itself, not its helpers (steamwebhelper, ...)
    !pids_where(|exe| exe == Os::current().steam_program()).is_empty()
}

/// The file where Steam logs its connection.
fn connection_log() -> PathBuf {
    Os::current().steam_connection_log(&base::home())
}

/// Steam logged in since its log was `from` bytes long (a shorter log was started afresh).
fn logged_on(log: &Path, from: u64) -> bool {
    let Ok(bytes) = std::fs::read(log) else { return false };
    let from = usize::try_from(from).ok().filter(|n| *n <= bytes.len()).unwrap_or(0);
    String::from_utf8_lossy(&bytes[from..]).contains("[Logged On,")
}

/// Start Steam in the background if it is not running, and wait until it has logged in. A Steam that cannot be
/// started or does not log in (offline mode) is only warned about: the game is launched all the same.
pub fn ensure_running() -> Result<(), Interrupted> {
    if running() {
        return Ok(());
    }
    let log = connection_log();
    let from = std::fs::metadata(&log).map_or(0, |m| m.len());
    log_info!(LOG, "Steam is not running; starting it");
    let mut cmd = own_session(Os::current().steam_start());
    if let Err(e) = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        log_warning!(LOG, "could not start Steam: {e}");
        return Ok(());
    }
    let deadline = base::monotonic() + LOGIN_TIMEOUT;
    while base::monotonic() < deadline {
        if logged_on(&log, from) {
            log_info!(LOG, "Steam is logged in");
            // give the client a moment to finish starting
            return base::sleep(5.0);
        }
        base::sleep(1.0)?;
    }
    log_warning!(LOG, "Steam did not log in within {LOGIN_TIMEOUT:.0}s (is it asking for a password?); launching the game anyway");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_steam_library_needs_steam() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("steamapps/common/Stardew Valley");
        assert!(!needed(&game));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(dir.path().join(format!("steamapps/appmanifest_{STEAM_APP_ID}.acf")), "").unwrap();
        assert!(needed(&game));
        assert!(needed(&game.join("Contents/MacOS")), "on macOS the game's files are inside its bundle");
        assert!(!needed(&dir.path().join("elsewhere/Stardew Valley")));
    }

    #[test]
    fn a_login_from_an_earlier_session_does_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("connection_log.txt");
        assert!(!logged_on(&log, 0), "no log yet");
        let old = "[Logged On, 4, 7] processing complete\n";
        std::fs::write(&log, old).unwrap();
        let from = old.len() as u64;
        assert!(!logged_on(&log, from));
        std::fs::write(&log, format!("{old}[Logged Off, 0, 0]\n[Logged On, 4, 7]\n")).unwrap();
        assert!(logged_on(&log, from));
        std::fs::write(&log, "[Logged On, 4]\n").unwrap();
        assert!(logged_on(&log, from), "the log was started afresh");
    }
}
