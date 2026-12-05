//! Keeps the game and the bot alive around the clock: launches Stardew Valley through SMAPI (starting Steam first
//! if needed, see [`crate::steam`]), waits for the bridge, plays, and restarts the game when it crashes, freezes or the bot is stuck. After a game update (its files change)
//! the bridge is rebuilt before the next launch; when SMAPI says the bridge failed to load, it is rebuilt and retried
//! with growing pauses. Before every launch, mods that would fight the bridge (another auto-player, an old copy of
//! the bridge) are disabled, and a game found running with one of them, or with an older bridge than the one
//! installed, is restarted once (see [`crate::mods`]).
//!
//! What touches the machine (processes, files, the clock) goes through [`Host`], so the restart logic is tested
//! against a stand-in.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::base::{self, Interrupted};
use crate::bot::{Bot, BotError};
use crate::logging::Logger;
use crate::mods;
use crate::steam;
use crate::{log_error, log_info, log_warning};

/// The logger of this module.
static LOG: Logger = Logger::new("sdvbot.supervisor");

/// Stardew Valley's app id on Steam.
pub const STEAM_APP_ID: &str = "413150";
/// SMAPI's executable (its process name is cut to 15 characters by the kernel).
pub const SMAPI: &str = "StardewModdingAPI";
/// The bridge mod's folder name under `Mods`.
pub const BRIDGE: &str = mods::BRIDGE_DIR;

/// Where Steam installs the game.
pub fn default_game_dir() -> PathBuf {
    match std::env::var_os("SDV_GAME_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => base::home().join(".local/share/Steam/steamapps/common/Stardew Valley"),
    }
}

/// SMAPI's log of the current session.
pub fn smapi_log() -> PathBuf {
    base::home().join(".config/StardewValley/ErrorLogs/SMAPI-latest.txt")
}

/// What the supervisor needs from the machine.
pub trait Host {
    /// Is the game running?
    fn running(&self) -> bool;
    /// Start the game (through SMAPI, else Steam).
    fn launch(&self) -> std::io::Result<()>;
    /// Stop the game.
    fn kill(&self);
    /// The game's files changed since the bridge was built.
    fn mod_stale(&self) -> bool;
    /// Build and install the bridge; true on success.
    fn rebuild_mod(&self) -> bool;
    /// Why SMAPI did not load the bridge in the session that started after `since` (seconds since the epoch).
    fn mod_error(&self, since: f64) -> Option<String>;
    /// Disable the mods that must not run beside the bridge (other auto-players, old copies of the bridge): the ones
    /// disabled, and the ones that could not be.
    fn clean_mods(&self) -> Cleanup {
        Cleanup::default()
    }
    /// The build id of the bridge installed now: what a game launched now would report (`build` in its ping).
    fn installed_build(&self) -> Option<String> {
        None
    }
}

/// What [`Host::clean_mods`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cleanup {
    /// The mods' folders renamed out of SMAPI's way.
    pub disabled: Vec<String>,
    /// Those that could not be renamed.
    pub failed: Vec<String>,
}

/// The real machine.
pub struct RealHost {
    /// Where the game is installed.
    pub game_dir: PathBuf,
    /// How to start the game, when not SMAPI's own executable or Steam.
    pub launch_cmd: Option<String>,
    /// This checkout (the bridge's sources are built from here).
    pub repo: PathBuf,
    /// Where the game's output is logged (`None`: not at all).
    pub log_dir: Option<PathBuf>,
}

/// Process ids whose program's name starts with `name`.
pub fn pids(name: &str) -> Vec<i32> {
    pids_where(|exe| exe.starts_with(name))
}

/// Process ids whose program's name (its first word, without the folder) is `wanted`.
pub fn pids_where(wanted: impl Fn(&str) -> bool) -> Vec<i32> {
    let mut out = Vec::new();
    let me = std::process::id() as i32;
    let Ok(entries) = std::fs::read_dir("/proc") else { return out };
    for e in entries.flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
        if pid == me {
            continue;
        }
        let cmdline = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
        let first = cmdline.split(|b| *b == 0).next().unwrap_or(&[]);
        let exe = String::from_utf8_lossy(first);
        if exe.rsplit('/').next().is_some_and(&wanted) {
            // a zombie is not running
            let stat = std::fs::read_to_string(e.path().join("stat")).unwrap_or_default();
            if !stat.split(") ").nth(1).is_some_and(|rest| rest.starts_with('Z')) {
                out.push(pid);
            }
        }
    }
    out
}

/// Split a command line into words (single and double quotes, backslashes).
pub fn split_words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => word.extend(chars.next()),
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_word = true;
            }
            (None, '\\') => {
                word.extend(chars.next());
                in_word = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    out.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            (None, c) => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        out.push(word);
    }
    out
}

/// A command that outlives the bot: a session of its own (Ctrl+C in the bot's terminal does not reach it) and,
/// under systemd, a scope of its own (restarting the bot's service leaves it running).
pub fn own_session(mut argv: Vec<String>) -> Command {
    if std::env::var_os("INVOCATION_ID").is_some() && Path::new("/usr/bin/systemd-run").exists() {
        let mut wrapped: Vec<String> = ["systemd-run", "--user", "--scope", "--quiet", "--collect", "--"].iter().map(|s| s.to_string()).collect();
        wrapped.append(&mut argv);
        argv = wrapped;
    }
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(Stdio::null());
    use std::os::unix::process::CommandExt;
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd
}

impl RealHost {
    /// The file that records which bridge source was last built.
    fn stamp(&self) -> PathBuf {
        self.repo.join(".build").join("bridge.stamp")
    }

    /// The game's `Mods` folder.
    fn mods_dir(&self) -> PathBuf {
        self.game_dir.join("Mods")
    }

    /// The bridge's DLL as installed in the `Mods` folder.
    fn installed_dll(&self) -> PathBuf {
        self.mods_dir().join(BRIDGE).join(mods::BRIDGE_DLL)
    }

    /// What the bridge is built from: the game's main files (size and modification time: they change when the game
    /// updates) and the bridge's own source (it changes when the bridge's code does).
    pub fn fingerprint(&self) -> String {
        let mut parts: Vec<String> = ["Stardew Valley.dll", "StardewModdingAPI.dll"]
            .iter()
            .map(|f| {
                let m = std::fs::metadata(self.game_dir.join(f));
                m.map(|m| format!("{}:{}", m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()))).unwrap_or_default()
            })
            .collect();
        parts.push(format!("src:{}", mods::source_fingerprint(&self.repo.join("bridge"))));
        parts.join("|")
    }

    /// The command that starts the game: `--launch-cmd`, else SMAPI directly, else through Steam.
    pub fn command(&self) -> Vec<String> {
        if let Some(cmd) = &self.launch_cmd {
            return split_words(cmd);
        }
        let smapi = self.game_dir.join(SMAPI);
        if smapi.exists() {
            vec![smapi.to_string_lossy().into_owned()]
        } else {
            vec!["steam".to_string(), "-applaunch".to_string(), STEAM_APP_ID.to_string()]
        }
    }
}

impl Host for RealHost {
    fn running(&self) -> bool {
        !pids(SMAPI).is_empty()
    }

    fn launch(&self) -> std::io::Result<()> {
        // `--launch-cmd` is the player's own business; `steam -applaunch` starts Steam by itself
        if self.launch_cmd.is_none() && steam::needed(&self.game_dir) {
            steam::ensure_running().map_err(|_| std::io::Error::from(std::io::ErrorKind::Interrupted))?;
        }
        let argv = self.command();
        log_info!(LOG, "launching the game: {}", argv.join(" "));
        let log = self.log_dir.as_ref().map(|d| d.join("game.log"));
        let out = match &log {
            Some(p) => Stdio::from(std::fs::OpenOptions::new().create(true).append(true).open(p)?),
            None => Stdio::null(),
        };
        let err = match &log {
            Some(p) => Stdio::from(std::fs::OpenOptions::new().create(true).append(true).open(p)?),
            None => Stdio::null(),
        };
        let mut cmd = own_session(argv);
        cmd.stdout(out).stderr(err).env("SteamAppId", STEAM_APP_ID).env("SteamGameId", STEAM_APP_ID);
        if self.game_dir.is_dir() {
            cmd.current_dir(&self.game_dir);
        }
        cmd.spawn().map(|_| ())
    }

    fn kill(&self) {
        let list = pids(SMAPI);
        if list.is_empty() {
            return;
        }
        log_info!(LOG, "stopping the game (pids {list:?})");
        for pid in &list {
            unsafe { libc::kill(*pid, libc::SIGTERM) };
        }
        let deadline = base::monotonic() + 10.0;
        while base::monotonic() < deadline && self.running() {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        for pid in pids(SMAPI) {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }

    fn mod_stale(&self) -> bool {
        let Some(installed) = mods::build_of(&self.installed_dll()) else { return true };
        let built_for = std::fs::read_to_string(self.stamp()).unwrap_or_default();
        // the stamp says what the last build was made from; the installed DLL must also be that build
        let built = mods::build_of(&self.repo.join(".build").join("bridge").join(mods::BRIDGE_DLL));
        built_for.trim() != self.fingerprint() || built.is_some_and(|b| b != installed)
    }

    fn rebuild_mod(&self) -> bool {
        let script = self.repo.join("scripts").join("install_mod.sh");
        log_info!(LOG, "building the bridge: {}", script.display());
        let out = Command::new("bash").arg(&script).env("SDV_GAME_DIR", &self.game_dir).output();
        match out {
            Ok(o) if o.status.success() => {
                if let Some(dir) = self.stamp().parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(self.stamp(), self.fingerprint());
                log_info!(LOG, "bridge built and installed");
                true
            }
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
                let tail: Vec<&str> = text.lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect();
                log_error!(LOG, "building the bridge failed:\n{}", tail.join("\n"));
                false
            }
            Err(e) => {
                log_error!(LOG, "could not run {}: {e}", script.display());
                false
            }
        }
    }

    fn mod_error(&self, since: f64) -> Option<String> {
        let path = smapi_log();
        let modified = std::fs::metadata(&path).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64();
        if modified < since {
            return None;
        }
        let text = std::fs::read_to_string(&path).ok()?;
        let mut skipped = false;
        for line in text.lines() {
            if line.contains("Skipped mods") || line.contains("Failed mods") {
                skipped = true;
            }
            if skipped && line.contains(BRIDGE) {
                return Some(line.trim().to_string());
            }
            if line.contains(BRIDGE) && (line.contains("ERROR") || line.contains("failed")) && !line.contains("TRACE") {
                return Some(line.trim().to_string());
            }
        }
        None
    }

    fn clean_mods(&self) -> Cleanup {
        let dir = self.mods_dir();
        let mut out = Cleanup::default();
        for (path, why) in mods::strays(&dir) {
            let shown = path.strip_prefix(&dir).unwrap_or(&path).display().to_string();
            match mods::disable(&path) {
                Ok(to) => {
                    log_warning!(LOG, "disabled the mod {shown} ({why}): renamed to {} (rename it back to undo)", to.display());
                    out.disabled.push(shown);
                }
                Err(e) => {
                    log_error!(LOG, "could not disable the mod {shown} ({why}): {e}; remove it from {} by hand", dir.display());
                    out.failed.push(shown);
                }
            }
        }
        out
    }

    fn installed_build(&self) -> Option<String> {
        mods::build_of(&self.installed_dll())
    }
}

/// How the supervisor looks after the game.
#[derive(Clone, Debug)]
pub struct SupervisorArgs {
    /// start, stop and restart the game (off: the player starts it)
    pub manage_game: bool,
    /// rebuild the bridge after a game update or a failed load
    pub heal_mod: bool,
    /// seconds the bridge may take to answer after a launch
    pub boot_timeout: f64,
    /// seconds a lost bridge may take to come back before the game is restarted
    pub outage_grace: f64,
}

impl Default for SupervisorArgs {
    fn default() -> Self {
        SupervisorArgs { manage_game: true, heal_mod: true, boot_timeout: 180.0, outage_grace: 30.0 }
    }
}

/// Keeps the game and the bot running: launches the game, restarts it when it crashes or freezes, rebuilds the
/// bridge when the game or its code changes, and plays the bot meanwhile.
pub struct Supervisor {
    /// the bot it plays
    pub bot: Bot,
    /// the machine the game runs on
    pub host: Box<dyn Host>,
    /// how it looks after the game
    pub args: SupervisorArgs,
    /// restarts so far
    pub restarts: i64,
    /// real seconds to wait before the next restart of the game
    backoff: f64,
    /// when to try rebuilding the bridge again (the monotonic clock)
    mod_retry_at: f64,
    /// real seconds to wait after the next failed rebuild
    mod_backoff: f64,
    /// why the game was last restarted to bring its mods up to date: never twice in a row for the same reason, so a
    /// fix that did not take (a failed build, a mod that cannot be renamed) cannot restart the game over and over
    refreshed: Option<String>,
    /// sleeps go through this (tests make them instant)
    pub sleep: fn(f64) -> Result<(), Interrupted>,
}

impl Supervisor {
    /// A supervisor for this bot on this machine.
    pub fn new(bot: Bot, host: Box<dyn Host>, args: SupervisorArgs) -> Supervisor {
        Supervisor { bot, host, args, restarts: 0, backoff: 10.0, mod_retry_at: 0.0, mod_backoff: 300.0, refreshed: None, sleep: base::sleep }
    }

    /// Whether the bridge answers a ping.
    fn ping(&self) -> bool {
        self.ping_answer().is_some()
    }

    /// The bridge's answer to a ping, if it gives one.
    fn ping_answer(&self) -> Option<Value> {
        self.bot.game.borrow_mut().ping().ok()
    }

    /// Disable the mods that must not run beside the bridge (when the bot looks after the mods).
    fn clean_mods(&self) -> Cleanup {
        if self.args.manage_game && self.args.heal_mod {
            self.host.clean_mods()
        } else {
            Cleanup::default()
        }
    }

    /// Why the running game should be restarted to bring its mods up to date (`answer`: its bridge's ping), if so.
    fn outdated(&mut self, answer: &Value) -> Option<String> {
        if !(self.args.manage_game && self.args.heal_mod) {
            return None;
        }
        let cleanup = self.clean_mods();
        if !cleanup.disabled.is_empty() {
            return Some(format!("disabled {} (it was enabled when the game started)", cleanup.disabled.join(", ")));
        }
        let ping: Ping = base::lenient::model(answer);
        let loaded: Vec<String> = ping.mods.into_iter().filter(|id| mods::conflicting_id(id)).collect();
        if !loaded.is_empty() && cleanup.failed.is_empty() {
            return Some(format!("{} is loaded beside the bridge", loaded.join(", ")));
        }
        if self.host.mod_stale() && base::monotonic() >= self.mod_retry_at {
            return Some("the bridge's code or the game changed since the bridge was built".to_string());
        }
        if let Some(installed) = self.host.installed_build() {
            if ping.build != installed {
                return Some("the game is running an older build of the bridge than the one installed".to_string());
            }
        }
        None
    }

    /// Wait for the bridge; with `launched_at`, stop waiting as soon as SMAPI says it refused the bridge.
    fn wait_for_bridge(&mut self, timeout: f64, launched_at: Option<f64>) -> Result<bool, Interrupted> {
        let start = base::monotonic();
        while base::monotonic() - start < timeout {
            if self.ping() {
                return Ok(true);
            }
            if let Some(at) = launched_at {
                if self.host.mod_error(at).is_some() {
                    return Ok(false);
                }
                if base::monotonic() - start > 15.0 && !self.host.running() {
                    return Ok(false);
                }
            }
            (self.sleep)(2.0)?;
        }
        Ok(false)
    }

    /// Rebuild the bridge, at most once per back-off period while it keeps failing.
    fn rebuild(&mut self) -> bool {
        if base::monotonic() < self.mod_retry_at {
            return false;
        }
        if self.host.rebuild_mod() {
            self.mod_retry_at = 0.0;
            self.mod_backoff = 300.0;
            return true;
        }
        self.mod_retry_at = base::monotonic() + self.mod_backoff;
        log_error!(LOG, "will try building the bridge again in {:.0} minutes", self.mod_backoff / 60.0);
        self.mod_backoff = (self.mod_backoff * 2.0).min(3600.0);
        false
    }

    /// Block until the bridge answers, (re)launching the game as needed.
    pub fn ensure_game(&mut self) -> Result<(), Interrupted> {
        loop {
            if let Some(answer) = self.ping_answer() {
                match self.outdated(&answer) {
                    Some(why) if self.refreshed.as_deref() != Some(why.as_str()) => {
                        log_warning!(LOG, "restarting the game to bring its mods up to date: {why}");
                        self.refreshed = Some(why);
                        self.host.kill();
                        (self.sleep)(3.0)?;
                        continue;
                    }
                    Some(why) => log_warning!(LOG, "the game's mods are still not up to date ({why}); playing on"),
                    None => self.refreshed = None,
                }
                self.backoff = 10.0;
                return Ok(());
            }
            if !self.args.manage_game {
                log_info!(LOG, "waiting for the game (start Stardew Valley with SMAPI yourself; --no-launch is set)");
                self.wait_for_bridge(60.0, None)?;
                continue;
            }
            let mut launched_at = None;
            if !self.host.running() {
                self.clean_mods();
                if self.args.heal_mod && self.host.mod_stale() {
                    log_warning!(LOG, "the bridge is missing or older than the game; building it");
                    self.rebuild();
                }
                launched_at = Some(base::now() - 1.0);
                if let Err(e) = self.host.launch() {
                    log_error!(LOG, "could not launch the game: {e}");
                    (self.sleep)(self.backoff)?;
                    self.backoff = (self.backoff * 2.0).min(300.0);
                    continue;
                }
            }
            if self.wait_for_bridge(self.args.boot_timeout, launched_at)? {
                log_info!(LOG, "the game is up");
                self.backoff = 10.0;
                return Ok(());
            }
            if let Some(why) = launched_at.and_then(|at| self.host.mod_error(at)) {
                log_error!(LOG, "SMAPI did not load the bridge: {why}");
                self.host.kill();
                if self.args.heal_mod && self.rebuild() {
                    continue;
                }
            } else if !self.host.running() {
                log_error!(LOG, "the game exited before the bridge answered");
            } else {
                log_error!(LOG, "the bridge did not answer within {:.0}s; restarting the game", self.args.boot_timeout);
                self.host.kill();
            }
            (self.sleep)(self.backoff)?;
            self.backoff = (self.backoff * 2.0).min(300.0);
        }
    }

    /// Stop the game and start it again (`why` goes to the log), then wait for the bridge.
    pub fn restart(&mut self, why: &str) -> Result<(), Interrupted> {
        self.restarts += 1;
        log_warning!(LOG, "restart #{}: {}", self.restarts, why);
        if self.args.manage_game {
            self.host.kill();
            (self.sleep)(3.0)?;
        } else {
            (self.sleep)(30.0)?;
        }
        Ok(())
    }

    /// Play until `days` more days have started (forever if None). `Err`: told to stop.
    pub fn run(&mut self, days: Option<i64>) -> Result<(), Interrupted> {
        let start = self.bot.days_started;
        loop {
            let left = days.map(|d| d - (self.bot.days_started - start).max(0));
            if left.is_some_and(|l| l < 0) {
                return Ok(());
            }
            self.ensure_game()?;
            let settings = serde_json::json!({"pause_when_unfocused": false, "volume": 1.0, "speed": self.bot.args.speed, "farm_speed": self.bot.args.farm_speed, "fps": self.bot.args.fps, "human": self.bot.args.human});
            let _ = self.bot.game.borrow_mut().act(&crate::client::Action::new("configure", settings));
            match self.bot.run(left) {
                Ok(()) => return Ok(()),
                Err(BotError::Interrupted) => return Err(Interrupted),
                Err(BotError::Unavailable(e)) => {
                    log_warning!(LOG, "lost the bridge: {e}");
                    if self.args.manage_game && !self.host.running() {
                        self.restart("the game crashed")?;
                    } else if !self.wait_for_bridge(self.args.outage_grace, None)? {
                        self.restart("the game stopped answering")?;
                    }
                }
                Err(BotError::Frozen(why)) => self.restart(&format!("the game froze ({why})"))?,
                Err(BotError::Stuck(why)) => self.restart(&format!("the bot is stuck ({why})"))?,
            }
        }
    }
}

/// The bridge's ping, as far as the supervisor reads it.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Ping {
    /// the mods the game has loaded, by id
    #[serde(deserialize_with = "base::lenient::strings")]
    mods: Vec<String>,
    /// the build of the bridge the game runs
    #[serde(deserialize_with = "base::lenient::text")]
    build: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_command_line() {
        assert_eq!(split_words("steam -applaunch 413150"), vec!["steam", "-applaunch", "413150"]);
        assert_eq!(split_words(r#"'/opt/Stardew Valley/StardewModdingAPI' --x "a b" c\ d"#), vec!["/opt/Stardew Valley/StardewModdingAPI", "--x", "a b", "c d"]);
        assert!(split_words("   ").is_empty());
    }

    #[test]
    fn the_launch_command() {
        let dir = tempfile::tempdir().unwrap();
        let host = RealHost { game_dir: dir.path().to_path_buf(), launch_cmd: None, repo: dir.path().to_path_buf(), log_dir: None };
        assert_eq!(host.command(), vec!["steam", "-applaunch", "413150"]);
        std::fs::write(dir.path().join(SMAPI), "").unwrap();
        assert_eq!(host.command(), vec![dir.path().join(SMAPI).to_string_lossy().into_owned()]);
        let custom = RealHost { launch_cmd: Some("echo hi".to_string()), ..host };
        assert_eq!(custom.command(), vec!["echo", "hi"]);
        assert!(custom.mod_stale(), "no bridge installed");
    }

    #[test]
    fn no_such_process() {
        assert!(pids("no-such-program-sdvbot").is_empty());
    }
}
