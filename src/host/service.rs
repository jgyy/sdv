//! `sdvbot service ...`: install the background service and turn it on or off (killing the bot does not stop it: the
//! service restarts it). On Linux it is a systemd user unit (`systemd/sdvbot.service`), on macOS a launchd agent
//! (`launchd/jgyy.sdvbot.plist`); the actions mean the same on both.

use std::path::Path;

use crate::host::os::Os;

/// The systemd user unit's name.
pub const UNIT: &str = "sdvbot";
/// The launchd agent's label (and its file's name, without `.plist`).
pub const LABEL: &str = "jgyy.sdvbot";

/// What each action asks systemctl to do (`stop` lasts until the next login; `disable` also keeps it from starting then).
pub const ACTIONS: [(&str, &[&str]); 5] =
    [("status", &["status", "--no-pager", "--lines=0"]), ("start", &["start"]), ("stop", &["stop"]), ("enable", &["enable", "--now"]), ("disable", &["disable", "--now"])];

/// What `sdvbot service` is asked to do.
#[derive(clap::Subcommand, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceAction {
    /// Write the service's file for this checkout (a systemd user unit on Linux, a launchd agent on macOS)
    Install,
    /// Show whether the bot is running
    Status,
    /// Start the bot now
    Start,
    /// Stop the bot until it is started again or the next login (the game keeps running)
    Stop,
    /// Start the bot now and at every login
    Enable,
    /// Stop the bot and keep it from starting at login
    Disable,
}

impl ServiceAction {
    /// The action's name, as systemctl and the command line have it.
    pub fn name(self) -> &'static str {
        match self {
            ServiceAction::Install => "install",
            ServiceAction::Status => "status",
            ServiceAction::Start => "start",
            ServiceAction::Stop => "stop",
            ServiceAction::Enable => "enable",
            ServiceAction::Disable => "disable",
        }
    }
}

/// The systemctl command line for an action.
pub fn systemctl_args(action: &str) -> Option<Vec<String>> {
    let words = ACTIONS.iter().find(|(a, _)| *a == action)?.1;
    let mut out = vec!["systemctl".to_string(), "--user".to_string()];
    out.extend(words.iter().map(|w| w.to_string()));
    out.push(UNIT.to_string());
    Some(out)
}

/// The unit file for this checkout: the template with the repository's path filled in.
pub fn unit_text(repo: &Path) -> std::io::Result<String> {
    let template = std::fs::read_to_string(repo.join("systemd").join("sdvbot.service"))?;
    Ok(template.replace("@REPO@", &repo.to_string_lossy()))
}

/// A text as it stands inside an XML element.
fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The launchd agent for this checkout: the template with the repository's path, the folder its output goes to and
/// the `PATH` it runs with filled in (launchd's own `PATH` has neither Homebrew nor dotnet in it, and the bot builds
/// the bridge by itself).
pub fn agent_text(repo: &Path, log_dir: &Path, path: &str) -> std::io::Result<String> {
    let template = std::fs::read_to_string(repo.join("launchd").join(format!("{LABEL}.plist")))?;
    Ok(template.replace("@REPO@", &xml(&repo.to_string_lossy())).replace("@LOG@", &xml(&log_dir.to_string_lossy())).replace("@PATH@", &xml(path)))
}

/// The `PATH` the agent runs with: the one `service install` was run with, and where Homebrew and dotnet usually are.
pub fn agent_path(mine: &str, home: &Path) -> String {
    let usual = ["/opt/homebrew/bin".to_string(), "/usr/local/bin".to_string(), "/usr/local/share/dotnet".to_string(), home.join(".dotnet").to_string_lossy().into_owned()];
    let system = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(str::to_string);
    let mut out: Vec<String> = Vec::new();
    for dir in mine.split(':').map(str::to_string).chain(usual).chain(system) {
        if !dir.is_empty() && !out.contains(&dir) {
            out.push(dir);
        }
    }
    out.join(":")
}

/// What launchctl is asked for an action, one command line after another (without the program's name), given
/// launchd's name for the user's session (`gui/<uid>`), the agent's file and whether launchd has the agent loaded
/// now. `stop` unloads it (until the next login loads it again), since an agent kept alive cannot just be stopped.
pub fn launchctl_steps(action: &str, domain: &str, plist: &Path, loaded: bool) -> Option<Vec<Vec<String>>> {
    let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<String>>();
    let target = format!("{domain}/{LABEL}");
    let start = if loaded { words(&["kickstart", &target]) } else { words(&["bootstrap", domain, &plist.to_string_lossy()]) };
    let unload: Vec<Vec<String>> = if loaded { vec![words(&["bootout", &target])] } else { Vec::new() };
    Some(match action {
        "status" => vec![words(&["print", &target])],
        "start" => vec![start],
        "stop" => unload,
        "enable" => vec![words(&["enable", &target]), start],
        "disable" => unload.into_iter().chain([words(&["disable", &target])]).collect(),
        _ => return None,
    })
}

/// What `launchctl print` says that is worth showing: whether the agent runs, as what process, and how it last ended.
pub fn status_lines(print: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in ["state = ", "pid = ", "runs = ", "last exit code = "] {
        out.extend(print.lines().map(str::trim).find(|line| line.starts_with(key)).map(str::to_string));
    }
    out
}

/// Whether this process was started by launchd as the bot's agent (its output then goes to a file nobody rotates).
pub fn under_launchd() -> bool {
    std::env::var("XPC_SERVICE_NAME").is_ok_and(|name| name == LABEL)
}

/// Run a command and return its exit code (127 when the program is not found).
fn run(args: &[String]) -> i32 {
    match std::process::Command::new(&args[0]).args(&args[1..]).status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("{} was not found: the service needs systemd (Linux) or launchd (macOS)", args[0]);
            127
        }
        Err(e) => {
            eprintln!("could not run {}: {e}", args.join(" "));
            1
        }
    }
}

/// Run a command and keep what it prints: its exit code and its output.
fn capture(args: &[String]) -> (i32, String) {
    match std::process::Command::new(&args[0]).args(&args[1..]).stdin(std::process::Stdio::null()).output() {
        Ok(o) => (o.status.code().unwrap_or(1), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)),
        Err(e) => (127, format!("could not run {}: {e}", args.join(" "))),
    }
}

/// What is said after an action that went well.
fn done(action: &str) {
    match action {
        "stop" => println!("The bot is stopped until you start it again or log in next time. The game keeps running."),
        "disable" => println!("The bot is stopped and will not start at login. Start it again with: sdvbot service enable"),
        "enable" => println!("The bot is started now and at every login."),
        _ => {}
    }
}

/// `sdvbot service <action>` on Linux: the systemd user unit.
fn systemd(action: &str, repo: &Path) -> i32 {
    if action == "install" {
        let text = match unit_text(repo) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("could not read systemd/sdvbot.service: {e}");
                return 1;
            }
        };
        let dir = crate::base::home().join(".config/systemd/user");
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join(format!("{UNIT}.service")), text)) {
            eprintln!("could not write the unit: {e}");
            return 1;
        }
        println!("Installed {}/{UNIT}.service", dir.display());
        let code = run(&["systemctl".into(), "--user".into(), "daemon-reload".into()]);
        if code == 0 {
            println!("Start it now and at every login with: sdvbot service enable");
        }
        return code;
    }
    let Some(args) = systemctl_args(action) else {
        eprintln!("no systemctl action for {action}");
        return 2;
    };
    let code = run(&args);
    if code == 0 {
        done(action);
    }
    code
}

/// `sdvbot service <action>` on macOS: the launchd agent.
fn launchd(action: &str, repo: &Path) -> i32 {
    let home = crate::base::home();
    let plist = home.join("Library/LaunchAgents").join(format!("{LABEL}.plist"));
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    let launchctl = |words: &[String]| -> Vec<String> { std::iter::once("launchctl".to_string()).chain(words.iter().cloned()).collect() };
    let (seen, print) = capture(&launchctl(&["print".to_string(), format!("{domain}/{LABEL}")]));
    let loaded = seen == 0;
    if action == "install" {
        let log_dir = crate::base::default_state_dir();
        let text = match agent_text(repo, &log_dir, &agent_path(&std::env::var("PATH").unwrap_or_default(), &home)) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("could not read launchd/{LABEL}.plist: {e}");
                return 1;
            }
        };
        let written = std::fs::create_dir_all(&log_dir).and_then(|_| plist.parent().map_or(Ok(()), std::fs::create_dir_all)).and_then(|_| std::fs::write(&plist, text));
        if let Err(e) = written {
            eprintln!("could not write the agent: {e}");
            return 1;
        }
        println!("Installed {}", plist.display());
        if loaded {
            println!("The bot is running as the agent installed before: sdvbot service stop, then start, to run this one.");
        } else {
            println!("Start it now and at every login with: sdvbot service enable");
        }
        return 0;
    }
    if action == "status" {
        if !loaded {
            println!("The bot's service is not running{}.", if plist.is_file() { " (start it with: sdvbot service start)" } else { " and not installed (sdvbot service install)" });
            return 3;
        }
        println!("{LABEL} ({})", plist.display());
        for line in status_lines(&print) {
            println!("  {line}");
        }
        return 0;
    }
    if !plist.is_file() && matches!(action, "start" | "enable") {
        eprintln!("{} is not there: run sdvbot service install first", plist.display());
        return 1;
    }
    let Some(steps) = launchctl_steps(action, &domain, &plist, loaded) else {
        eprintln!("no launchctl action for {action}");
        return 2;
    };
    for step in steps {
        let code = run(&launchctl(&step));
        if code != 0 {
            if step.first().is_some_and(|w| w == "bootstrap") {
                eprintln!("launchd did not take the agent (a service that was disabled is enabled again with: sdvbot service enable)");
            }
            return code;
        }
    }
    done(action);
    0
}

/// Run `sdvbot service <action>` for the checkout at `repo`; the process exit code.
pub fn main(action: ServiceAction, repo: &Path) -> i32 {
    match Os::current() {
        Os::Linux => systemd(action.name(), repo),
        Os::MacOs => launchd(action.name(), repo),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemctl_lines() {
        assert_eq!(systemctl_args("enable").unwrap(), vec!["systemctl", "--user", "enable", "--now", "sdvbot"]);
        assert_eq!(systemctl_args("status").unwrap()[2], "status");
        assert!(systemctl_args("explode").is_none());
    }

    #[test]
    fn the_unit_names_the_checkout() {
        let text = unit_text(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(text.contains(&format!("{}/target/release/sdvbot", env!("CARGO_MANIFEST_DIR"))));
        assert!(!text.contains("@REPO@"));
    }

    #[test]
    fn the_agent_names_the_checkout() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let text = agent_text(repo, Path::new("/Users/me/logs & more"), "/opt/homebrew/bin:/usr/bin").unwrap();
        assert!(text.contains(&format!("<string>{}/target/release/sdvbot</string>", xml(env!("CARGO_MANIFEST_DIR")))));
        assert!(text.contains(&format!("<string>{LABEL}</string>")));
        assert!(text.contains("<string>/Users/me/logs &amp; more/service.log</string>"), "paths are written as XML");
        assert!(text.contains("<string>/opt/homebrew/bin:/usr/bin</string>"));
        assert!(!text.contains("@REPO@") && !text.contains("@LOG@") && !text.contains("@PATH@"));
    }

    #[test]
    fn the_agents_path_finds_dotnet() {
        let path = agent_path("/Users/me/bin:/usr/bin::/opt/homebrew/bin", Path::new("/Users/me"));
        assert_eq!(path, "/Users/me/bin:/usr/bin:/opt/homebrew/bin:/usr/local/bin:/usr/local/share/dotnet:/Users/me/.dotnet:/bin:/usr/sbin:/sbin");
        assert!(agent_path("", Path::new("/Users/me")).starts_with("/opt/homebrew/bin:"));
    }

    #[test]
    fn launchctl_lines() {
        let plist = Path::new("/Users/me/Library/LaunchAgents/jgyy.sdvbot.plist");
        let steps = |action: &str, loaded: bool| launchctl_steps(action, "gui/501", plist, loaded).map(|s| s.iter().map(|words| words.join(" ")).collect::<Vec<String>>());
        assert_eq!(steps("enable", false).unwrap(), vec!["enable gui/501/jgyy.sdvbot", "bootstrap gui/501 /Users/me/Library/LaunchAgents/jgyy.sdvbot.plist"]);
        assert_eq!(steps("enable", true).unwrap(), vec!["enable gui/501/jgyy.sdvbot", "kickstart gui/501/jgyy.sdvbot"]);
        assert_eq!(steps("start", false).unwrap(), vec!["bootstrap gui/501 /Users/me/Library/LaunchAgents/jgyy.sdvbot.plist"]);
        assert_eq!(steps("stop", true).unwrap(), vec!["bootout gui/501/jgyy.sdvbot"]);
        assert!(steps("stop", false).unwrap().is_empty(), "not loaded: nothing to stop");
        assert_eq!(steps("disable", true).unwrap(), vec!["bootout gui/501/jgyy.sdvbot", "disable gui/501/jgyy.sdvbot"]);
        assert_eq!(steps("disable", false).unwrap(), vec!["disable gui/501/jgyy.sdvbot"]);
        assert!(steps("explode", true).is_none());
    }

    #[test]
    fn what_launchd_says_of_the_agent() {
        let print = "gui/501/jgyy.sdvbot = {\n\tactive count = 1\n\tpath = /Users/me/Library/LaunchAgents/jgyy.sdvbot.plist\n\tstate = running\n\n\tprogram = /x/sdvbot\n\tpid = 4242\n\truns = 2\n\tlast exit code = 130\n\tendpoints = {\n\t\tstate = other\n\t}\n}\n";
        assert_eq!(status_lines(print), vec!["state = running", "pid = 4242", "runs = 2", "last exit code = 130"]);
        assert!(status_lines("").is_empty());
    }
}
