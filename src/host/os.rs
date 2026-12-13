//! What differs between the systems the bot runs on (Linux and macOS): where Steam keeps itself and the game, how
//! Steam is started and asked to start the game, and how the running programs are listed (`/proc` on Linux, `ps` on
//! macOS, which has no `/proc`).
//!
//! Everything that is only a path or a command line is a method of [`Os`], so both systems' answers are tested on
//! either one.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A system the bot runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    /// Linux (and whatever else is not macOS: the same layout is assumed).
    Linux,
    /// macOS.
    MacOs,
}

impl Os {
    /// The system this program was built for.
    pub const fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }

    /// Steam's own folder (its libraries, logs and caches), under the home folder.
    pub fn steam_root(self, home: &Path) -> PathBuf {
        match self {
            Os::Linux => home.join(".local/share/Steam"),
            Os::MacOs => home.join("Library/Application Support/Steam"),
        }
    }

    /// Where Steam installs the game: the folder that holds `Stardew Valley.dll` (on macOS the game is an
    /// application bundle, and its files are inside it).
    pub fn game_dir(self, home: &Path) -> PathBuf {
        let library = self.steam_root(home).join("steamapps/common/Stardew Valley");
        match self {
            Os::Linux => library,
            Os::MacOs => library.join("Contents/MacOS"),
        }
    }

    /// The file where Steam logs its connection.
    pub fn steam_connection_log(self, home: &Path) -> PathBuf {
        match self {
            Os::Linux => home.join(".steam/steam/logs/connection_log.txt"),
            Os::MacOs => self.steam_root(home).join("logs/connection_log.txt"),
        }
    }

    /// Where Steam keeps the account's stats and achievements.
    pub fn steam_stats(self, home: &Path) -> PathBuf {
        self.steam_root(home).join("appcache/stats")
    }

    /// The Steam client's program name (the client itself, not its helpers).
    pub fn steam_program(self) -> &'static str {
        match self {
            Os::Linux => "steam",
            Os::MacOs => "steam_osx",
        }
    }

    /// The command that starts Steam in the background, without its window.
    pub fn steam_start(self) -> Vec<String> {
        let words: &[&str] = match self {
            Os::Linux => &["steam", "-silent"],
            // (-g: not brought to the front; -j: hidden)
            Os::MacOs => &["open", "-g", "-j", "-a", "Steam", "--args", "-silent"],
        };
        words.iter().map(|w| w.to_string()).collect()
    }

    /// The command that has Steam start the game with this app id.
    pub fn steam_launch(self, app: &str) -> Vec<String> {
        match self {
            Os::Linux => vec!["steam".to_string(), "-applaunch".to_string(), app.to_string()],
            Os::MacOs => vec!["open".to_string(), format!("steam://rungameid/{app}")],
        }
    }

    /// The helpers that keep the machine awake while they run: (program, its arguments before the command it runs).
    pub fn awake_helpers(self, why: &str) -> Vec<(&'static str, Vec<String>)> {
        match self {
            Os::Linux => vec![
                ("systemd-inhibit", vec!["--what=idle:sleep".into(), "--who=sdvbot".into(), format!("--why={why}"), "--mode=block".into()]),
                ("kde-inhibit", vec!["--power".into(), "--screenSaver".into()]),
                ("gnome-session-inhibit", vec!["--inhibit".into(), "idle:suspend".into(), "--reason".into(), why.into()]),
            ],
            // (-d the display, -i idling, -m the disk, -s the system on mains power)
            Os::MacOs => vec![("caffeinate", vec!["-d".into(), "-i".into(), "-m".into(), "-s".into()])],
        }
    }
}

/// The folder that holds the game's files, given the game's folder as a person would name it: on macOS the bundle
/// (`.../Stardew Valley`) is as good as the folder inside it (`.../Stardew Valley/Contents/MacOS`).
pub fn game_files(dir: &Path) -> PathBuf {
    let inside = dir.join("Contents/MacOS");
    if !dir.join(GAME_DLL).exists() && inside.join(GAME_DLL).exists() {
        inside
    } else {
        dir.to_path_buf()
    }
}

/// The game's main file: where it is, the game is.
pub const GAME_DLL: &str = "Stardew Valley.dll";

/// A program's name without its folder.
fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The running programs as `ps -axww -o pid=,stat=,comm=` lists them: each one's process id and its name without
/// the folder (which may have spaces in it). Zombies are not running.
pub fn parse_ps(text: &str) -> Vec<(i32, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start();
        let Some((pid, rest)) = line.split_once(char::is_whitespace) else { continue };
        let Ok(pid) = pid.parse::<i32>() else { continue };
        let Some((state, path)) = rest.trim_start().split_once(char::is_whitespace) else { continue };
        if state.starts_with('Z') {
            continue;
        }
        out.push((pid, leaf(path.trim()).to_string()));
    }
    out
}

/// The running programs, from `ps`.
fn from_ps() -> Vec<(i32, String)> {
    let out = Command::new("ps").args(["-axww", "-o", "pid=,stat=,comm="]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    out.map(|o| parse_ps(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

/// The running programs, from `/proc`.
fn from_proc() -> Vec<(i32, String)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else { return out };
    for e in entries.flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<i32>() else { continue };
        let cmdline = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
        let first = cmdline.split(|b| *b == 0).next().unwrap_or(&[]);
        let exe = String::from_utf8_lossy(first);
        // a zombie is not running
        let stat = std::fs::read_to_string(e.path().join("stat")).unwrap_or_default();
        if !stat.split(") ").nth(1).is_some_and(|rest| rest.starts_with('Z')) {
            out.push((pid, leaf(&exe).to_string()));
        }
    }
    out
}

/// The running programs: each one's process id and its program's name (its first word, without the folder).
pub fn processes() -> Vec<(i32, String)> {
    match Os::current() {
        Os::Linux => from_proc(),
        Os::MacOs => from_ps(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_steam_keeps_the_game() {
        let home = Path::new("/home/me");
        assert_eq!(Os::Linux.game_dir(home), Path::new("/home/me/.local/share/Steam/steamapps/common/Stardew Valley"));
        assert_eq!(Os::MacOs.game_dir(home), Path::new("/home/me/Library/Application Support/Steam/steamapps/common/Stardew Valley/Contents/MacOS"));
        assert_eq!(Os::Linux.steam_connection_log(home), Path::new("/home/me/.steam/steam/logs/connection_log.txt"));
        assert_eq!(Os::MacOs.steam_connection_log(home), Path::new("/home/me/Library/Application Support/Steam/logs/connection_log.txt"));
        assert_eq!(Os::MacOs.steam_stats(home), Path::new("/home/me/Library/Application Support/Steam/appcache/stats"));
        assert_eq!(Os::Linux.steam_stats(home), Path::new("/home/me/.local/share/Steam/appcache/stats"));
    }

    #[test]
    fn how_steam_is_asked() {
        assert_eq!(Os::Linux.steam_launch("413150"), vec!["steam", "-applaunch", "413150"]);
        assert_eq!(Os::MacOs.steam_launch("413150"), vec!["open", "steam://rungameid/413150"]);
        assert_eq!(Os::Linux.steam_start(), vec!["steam", "-silent"]);
        assert_eq!(Os::MacOs.steam_start()[0], "open");
        assert_eq!((Os::Linux.steam_program(), Os::MacOs.steam_program()), ("steam", "steam_osx"));
        assert_eq!(Os::MacOs.awake_helpers("playing")[0].0, "caffeinate");
        assert!(Os::Linux.awake_helpers("playing").iter().any(|(program, args)| *program == "systemd-inhibit" && args.contains(&"--why=playing".to_string())));
    }

    #[test]
    fn the_bundle_is_as_good_as_the_folder_inside_it() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Stardew Valley");
        let inside = bundle.join("Contents/MacOS");
        std::fs::create_dir_all(&inside).unwrap();
        assert_eq!(game_files(&bundle), bundle, "no game there: left as given");
        std::fs::write(inside.join(GAME_DLL), "").unwrap();
        assert_eq!(game_files(&bundle), inside);
        assert_eq!(game_files(&inside), inside);
    }

    #[test]
    fn programs_listed_by_ps() {
        let text = "    1 Ss   /sbin/launchd\n10464 S    /Users/me/Library/Application Support/Steam/Steam.AppBundle/Steam/Contents/MacOS/steam_osx\n  77 Z    (StardewModdingAP)\n 9001 R+   /Users/me/Library/Application Support/Steam/steamapps/common/Stardew Valley/Contents/MacOS/StardewModdingAPI\n 9002 S    ./StardewModdingAPI\nnot a line\n";
        assert_eq!(parse_ps(text), vec![(1, "launchd".to_string()), (10464, "steam_osx".to_string()), (9001, "StardewModdingAPI".to_string()), (9002, "StardewModdingAPI".to_string())]);
        assert!(parse_ps("").is_empty());
    }

    #[test]
    fn this_program_is_running() {
        let me = std::process::id() as i32;
        assert!(processes().iter().any(|(pid, _)| *pid == me), "the list of running programs has this one in it");
    }
}
