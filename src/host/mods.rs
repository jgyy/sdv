//! The game's Mods folder: the bridge installed and current, and nothing beside it that fights it.
//!
//! A mod that plays the game by itself (an older bot of ours, `jgyy.StardewBot`) moves the player at the same time as
//! the bridge: the two fight over every step, and the farmer ends up frozen mid-swing with a tool in hand. An old copy
//! of the bridge in another folder makes SMAPI load two bridges, or skip both. Before every launch both are disabled
//! the way SMAPI expects: the folder is renamed to start with a dot (SMAPI skips those), so renaming it back undoes it.
//!
//! The installed bridge counts as out of date when the game, or the bridge's own source (`bridge/`), changed since it
//! was built: [`source_fingerprint`] is part of the build stamp. The running bridge reports a hash of the DLL it was
//! loaded from ([`build_of`]), so a game still running an older copy is noticed too.

use std::path::{Path, PathBuf};

use crate::base;

/// The bridge's SMAPI id (`bridge/manifest.json`).
pub const BRIDGE_ID: &str = "jgyy.SdvBotBridge";
/// The folder the bridge is installed in, inside Mods.
pub const BRIDGE_DIR: &str = "SdvBotBridge";
/// The bridge's DLL, inside its folder.
pub const BRIDGE_DLL: &str = "SdvBotBridge.dll";
/// Mods that play the game by themselves, by SMAPI id: two players at once fight over every move.
pub const CONFLICTS: &[&str] = &["jgyy.StardewBot"];
/// The same, by folder name, for a copy whose manifest cannot be read.
pub const CONFLICT_DIRS: &[&str] = &["StardewBot"];

/// A mod SMAPI would load: its folder and its manifest's id.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    /// The mod's folder.
    pub dir: PathBuf,
    /// The `UniqueID` its manifest gives.
    pub id: String,
}

/// A field of a manifest (`"UniqueID": "..."`), any case. SMAPI accepts comments and trailing commas in manifests,
/// which a strict JSON reader refuses, so this only looks for the key and the string after it.
pub fn manifest_field(text: &str, key: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let needle = format!("\"{}\"", key.to_ascii_lowercase());
    let mut from = 0;
    while let Some(i) = lower[from..].find(&needle) {
        let after = from + i + needle.len();
        let rest = text[after..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('"') {
                return rest.find('"').map(|end| rest[..end].to_string());
            }
        }
        from = after;
    }
    None
}

/// Every mod SMAPI would load from `mods`, searched its way: a folder with a `manifest.json` is a mod, a folder
/// without one is searched in turn, and folders whose name starts with a dot are skipped.
pub fn installed(mods: &Path) -> Vec<Installed> {
    let mut out = Vec::new();
    search(mods, 0, &mut out);
    out.sort_by(|a, b| a.dir.cmp(&b.dir));
    out
}

/// Search `dir` for mod folders, down to a few levels, adding each to `out`.
fn search(dir: &Path, depth: usize, out: &mut Vec<Installed>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_dir() || e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let manifest = path.join("manifest.json");
        if manifest.is_file() {
            let text = std::fs::read_to_string(&manifest).unwrap_or_default();
            out.push(Installed { dir: path, id: manifest_field(&text, "UniqueID").unwrap_or_default() });
        } else if depth < 4 {
            search(&path, depth + 1, out);
        }
    }
}

/// Is this mod id (as the running bridge reports what SMAPI loaded) one that must not run beside the bridge?
pub fn conflicting_id(id: &str) -> bool {
    CONFLICTS.iter().any(|c| c.eq_ignore_ascii_case(id))
}

/// Why SMAPI must not load this mod beside the bridge, if it must not.
pub fn unwanted(m: &Installed, mods: &Path) -> Option<&'static str> {
    let folder = m.dir.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    if conflicting_id(&m.id) || (m.id.is_empty() && CONFLICT_DIRS.iter().any(|d| d.eq_ignore_ascii_case(&folder))) {
        return Some("it plays the game by itself and fights the bot");
    }
    if m.id.eq_ignore_ascii_case(BRIDGE_ID) && m.dir != mods.join(BRIDGE_DIR) {
        return Some("an old copy of the bridge");
    }
    None
}

/// The mods in `mods` that must not run beside the bridge, with why.
pub fn strays(mods: &Path) -> Vec<(PathBuf, &'static str)> {
    installed(mods).into_iter().filter_map(|m| unwanted(&m, mods).map(|why| (m.dir, why))).collect()
}

/// Disable a mod: its folder renamed to `.NAME.disabled` (`.NAME.disabled.2`, ... when taken) beside it.
pub fn disable(dir: &Path) -> std::io::Result<PathBuf> {
    let name = dir.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let parent = dir.parent().unwrap_or(Path::new("."));
    let mut target = parent.join(format!(".{name}.disabled"));
    let mut n = 2;
    while target.exists() {
        target = parent.join(format!(".{name}.disabled.{n}"));
        n += 1;
    }
    std::fs::rename(dir, &target)?;
    Ok(target)
}

/// The bridge's source as one number: it changes whenever a source file of `bridge/` does (its build output aside).
pub fn source_fingerprint(bridge: &Path) -> String {
    let mut files = Vec::new();
    collect_sources(bridge, bridge, &mut files);
    files.sort();
    let mut all = Vec::new();
    for rel in &files {
        all.extend_from_slice(rel.as_bytes());
        all.push(0);
        all.extend(std::fs::read(bridge.join(rel)).unwrap_or_default());
        all.push(0);
    }
    format!("{:016x}", base::fnv1a(&all))
}

/// Add the relative paths of the bridge's source files below `dir` to `out`.
fn collect_sources(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !matches!(name.as_str(), "bin" | "obj") && !name.starts_with('.') {
                collect_sources(root, &path, out);
            }
        } else if name.ends_with(".cs") || name.ends_with(".csproj") || name.ends_with(".txt") || name == "manifest.json" {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().into_owned());
            }
        }
    }
}

/// The build id the bridge reports for the DLL it was loaded from: the DLL's FNV-1a hash, in hex.
pub fn build_of(dll: &Path) -> Option<String> {
    std::fs::read(dll).ok().map(|bytes| format!("{:016x}", base::fnv1a(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn reads_a_loose_manifest() {
        let text = "{\n  // a comment\n  \"Name\": \"X\",\n  \"uniqueId\" : \"jgyy.StardewBot\",\n}";
        assert_eq!(manifest_field(text, "UniqueID").as_deref(), Some("jgyy.StardewBot"));
        assert_eq!(manifest_field(text, "Version"), None);
    }

    #[test]
    fn finds_and_disables_what_fights_the_bridge() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path();
        write(&mods.join("SdvBotBridge/manifest.json"), r#"{"UniqueID": "jgyy.SdvBotBridge"}"#);
        write(&mods.join("StardewBot/manifest.json"), r#"{"UniqueID": "jgyy.StardewBot"}"#);
        write(&mods.join("Old/SdvBotBridge-0.0.9/manifest.json"), r#"{"UniqueID": "jgyy.SdvBotBridge"}"#);
        write(&mods.join("ConsoleCommands/manifest.json"), r#"{"UniqueID": "SMAPI.ConsoleCommands"}"#);
        write(&mods.join(".Gone.disabled/manifest.json"), r#"{"UniqueID": "jgyy.StardewBot"}"#);
        let found: Vec<PathBuf> = strays(mods).into_iter().map(|(d, _)| d).collect();
        assert_eq!(found, vec![mods.join("Old/SdvBotBridge-0.0.9"), mods.join("StardewBot")]);
        for d in &found {
            disable(d).unwrap();
        }
        assert!(strays(mods).is_empty());
        assert!(mods.join(".StardewBot.disabled").is_dir());
        assert!(mods.join("Old/.SdvBotBridge-0.0.9.disabled").is_dir());
        // the bridge itself and other mods stay
        assert!(mods.join("SdvBotBridge").is_dir() && mods.join("ConsoleCommands").is_dir());
        // disabling a second copy of the same name keeps the first one disabled too
        write(&mods.join("StardewBot/manifest.json"), "{}");
        assert_eq!(strays(mods).len(), 1, "matched by its folder name");
        assert_eq!(disable(&mods.join("StardewBot")).unwrap(), mods.join(".StardewBot.disabled.2"));
    }

    #[test]
    fn the_source_fingerprint_follows_the_sources_only() {
        let dir = tempfile::tempdir().unwrap();
        let b = dir.path();
        write(&b.join("src/A.cs"), "class A {}");
        write(&b.join("manifest.json"), "{}");
        let first = source_fingerprint(b);
        write(&b.join("obj/Generated.cs"), "class G {}");
        write(&b.join("README.md"), "docs");
        assert_eq!(source_fingerprint(b), first, "build output and docs do not count");
        write(&b.join("src/A.cs"), "class A { int x; }");
        assert_ne!(source_fingerprint(b), first);
    }
}
