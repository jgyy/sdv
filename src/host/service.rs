//! `sdvbot service ...`: install the systemd user service and turn it on or off (killing the bot does not stop it: the
//! unit restarts it).

use std::path::Path;

/// The systemd user unit's name.
pub const UNIT: &str = "sdvbot";

/// What each action asks systemctl to do (`stop` lasts until the next login; `disable` also keeps it from starting then).
pub const ACTIONS: [(&str, &[&str]); 5] =
    [("status", &["status", "--no-pager", "--lines=0"]), ("start", &["start"]), ("stop", &["stop"]), ("enable", &["enable", "--now"]), ("disable", &["disable", "--now"])];

/// What `sdvbot service` is asked to do.
#[derive(clap::Subcommand, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceAction {
    /// Write the unit file for this checkout and reload systemd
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

/// Run a command and return its exit code (127 when the program is not found).
fn run(args: &[String]) -> i32 {
    match std::process::Command::new(&args[0]).args(&args[1..]).status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("systemctl was not found: this only works on a systemd Linux desktop");
            127
        }
        Err(e) => {
            eprintln!("could not run {}: {e}", args.join(" "));
            1
        }
    }
}

/// Run `sdvbot service <action>` for the checkout at `repo`; the process exit code.
pub fn main(action: ServiceAction, repo: &Path) -> i32 {
    let action = action.name();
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
        match action {
            "stop" => println!("The bot is stopped until you start it again or log in next time. The game keeps running."),
            "disable" => println!("The bot is stopped and will not start at login. Start it again with: sdvbot service enable"),
            "enable" => println!("The bot is started now and at every login."),
            _ => {}
        }
    }
    code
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
}
