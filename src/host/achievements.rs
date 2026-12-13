//! The account's Steam achievements, read from the Steam client's own files (`appcache/stats`): what this account
//! has already unlocked need not be chased again on a new farm (the arcade cabinet took over half the real time of a
//! farm's first years, and the movie theater's gold was put by for months, for achievements already on the account).
//!
//! The files are Valve's binary key-values: the schema names each achievement by a (stat, bit) pair, and the
//! user's file holds each stat's bits.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::supervisor::STEAM_APP_ID;

/// One node of a binary key-value tree.
#[derive(Debug, Clone, PartialEq)]
enum Kv {
    /// a node holding more nodes, by key
    Map(Vec<(String, Kv)>),
    /// a string
    Text(String),
    /// a number
    Int(i64),
}

impl Kv {
    /// The node under this key of a map.
    fn get(&self, key: &str) -> Option<&Kv> {
        match self {
            Kv::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

/// A zero-terminated string read from `b` at `i`, moving `i` past it.
fn cstring(b: &[u8], i: &mut usize) -> Option<String> {
    let end = b[*i..].iter().position(|c| *c == 0)? + *i;
    let s = String::from_utf8_lossy(&b[*i..end]).into_owned();
    *i = end + 1;
    Some(s)
}

/// A map's entries up to its end mark (type 8) or the end of the bytes.
fn parse(b: &[u8], i: &mut usize) -> Option<Kv> {
    let mut out = Vec::new();
    while *i < b.len() {
        let t = b[*i];
        *i += 1;
        if t == 8 {
            break;
        }
        let key = cstring(b, i)?;
        let value = match t {
            0 => parse(b, i)?,
            1 => Kv::Text(cstring(b, i)?),
            2 | 4 | 6 => {
                let v = i32::from_le_bytes(b.get(*i..*i + 4)?.try_into().ok()?);
                *i += 4;
                Kv::Int(i64::from(v))
            }
            3 => {
                *i += 4;
                Kv::Int(0)
            }
            7 | 10 => {
                let v = i64::from_le_bytes(b.get(*i..*i + 8)?.try_into().ok()?);
                *i += 8;
                Kv::Int(v)
            }
            _ => return None,
        };
        out.push((key, value));
    }
    Some(Kv::Map(out))
}

/// (stat, bit) -> the achievement's English name, from the schema.
fn names(schema: &Kv) -> HashMap<(i64, i64), String> {
    let mut out = HashMap::new();
    let Kv::Map(top) = schema else { return out };
    let Some((_, root)) = top.first() else { return out };
    let Some(Kv::Map(stats)) = root.get("stats") else { return out };
    for (sid, stat) in stats {
        let Ok(sid) = sid.parse::<i64>() else { continue };
        let Some(Kv::Map(bits)) = stat.get("bits") else { continue };
        for (bid, bit) in bits {
            let Ok(bid) = bid.parse::<i64>() else { continue };
            let name = bit.get("display").and_then(|d| d.get("name"));
            let english = match name {
                Some(Kv::Text(s)) => Some(s.clone()),
                Some(m @ Kv::Map(_)) => match m.get("english") {
                    Some(Kv::Text(s)) => Some(s.clone()),
                    _ => None,
                },
                _ => None,
            };
            if let Some(n) = english {
                out.insert((sid, bid), n);
            }
        }
    }
    out
}

/// Every (stat, bit) set in the user's file: a `data` value under a numbered stat.
fn set_bits(user: &Kv, path: Option<i64>, out: &mut HashSet<(i64, i64)>) {
    if let Kv::Map(entries) = user {
        for (k, v) in entries {
            match v {
                Kv::Map(_) => set_bits(v, k.parse::<i64>().ok(), out),
                Kv::Int(n) if k == "data" => {
                    if let Some(sid) = path {
                        for bit in 0..32 {
                            if n & (1 << bit) != 0 {
                                out.insert((sid, bit));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// The achievements unlocked, by lower-cased name, from a schema and a user file's bytes.
fn unlocked_from(schema: &[u8], user: &[u8]) -> HashSet<String> {
    let (Some(schema), Some(user)) = (parse(schema, &mut 0), parse(user, &mut 0)) else { return HashSet::new() };
    let names = names(&schema);
    let mut bits = HashSet::new();
    set_bits(&user, None, &mut bits);
    bits.iter().filter_map(|k| names.get(k)).map(|n| key(n)).collect()
}

/// Where Steam keeps its stats files.
fn stats_dir() -> PathBuf {
    crate::host::os::Os::current().steam_stats(&crate::base::home())
}

/// The user's stats file for the game (the most recently written, if more than one account played it).
fn user_file(dir: &Path) -> Option<PathBuf> {
    let suffix = format!("_{STEAM_APP_ID}.bin");
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("UserGameStats_") && n.ends_with(&suffix)))
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH))
}

/// The unlocked achievements as last read, with the time the user's file was changed.
static CACHE: Mutex<Option<(Option<SystemTime>, HashSet<String>)>> = Mutex::new(None);
/// Whether the account's achievements are read at all (see `use_account`).
static IN_USE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Read the account's achievements from now on (the program does at its start; tests never do, so they play alike
/// on every machine).
pub fn use_account() {
    IN_USE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The achievements this Steam account has unlocked (`key`s of their names; empty without Steam's files, or before
/// [`use_account`]). Read again whenever the user's file changes.
pub fn unlocked() -> HashSet<String> {
    if !IN_USE.load(std::sync::atomic::Ordering::Relaxed) {
        return HashSet::new();
    }
    let dir = stats_dir();
    let Some(user) = user_file(&dir) else { return HashSet::new() };
    let stamp = std::fs::metadata(&user).and_then(|m| m.modified()).ok();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, set)) = cache.as_ref() {
        if *at == stamp {
            return set.clone();
        }
    }
    let schema = std::fs::read(dir.join(format!("UserGameStatsSchema_{STEAM_APP_ID}.bin"))).unwrap_or_default();
    let set = unlocked_from(&schema, &std::fs::read(&user).unwrap_or_default());
    *cache = Some((stamp, set.clone()));
    set
}

/// An achievement's name as both lists can be matched by: lower case, without the game's own "(15k)" kind of
/// suffix ("Greenhorn (15k)" in the game is "Greenhorn" on Steam, "Well-read" is "Well-Read").
pub fn key(name: &str) -> String {
    let n = name.trim();
    let n = match n.rfind(" (") {
        Some(i) if n.ends_with(')') => &n[..i],
        _ => n,
    };
    n.to_lowercase()
}

/// Has this account unlocked the achievement (by name, any case)?
pub fn on_account(name: &str) -> bool {
    unlocked().contains(&key(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(b: &mut Vec<u8>, key: &str, f: impl FnOnce(&mut Vec<u8>)) {
        b.push(0);
        b.extend(key.as_bytes());
        b.push(0);
        f(b);
        b.push(8);
    }

    fn text(b: &mut Vec<u8>, key: &str, v: &str) {
        b.push(1);
        b.extend(key.as_bytes());
        b.push(0);
        b.extend(v.as_bytes());
        b.push(0);
    }

    fn int(b: &mut Vec<u8>, key: &str, v: i32) {
        b.push(2);
        b.extend(key.as_bytes());
        b.push(0);
        b.extend(v.to_le_bytes());
    }

    #[test]
    fn unlocked_bits_are_named_by_the_schema() {
        let mut schema = Vec::new();
        map(&mut schema, "413150", |b| {
            map(b, "stats", |b| {
                map(b, "1", |b| {
                    map(b, "bits", |b| {
                        for (bit, name) in [("0", "Prairie King"), ("1", "Well-Read"), ("2", "Good Neighbors")] {
                            map(b, bit, |b| map(b, "display", |b| map(b, "name", |b| text(b, "english", name))));
                        }
                    })
                })
            })
        });
        let mut user = Vec::new();
        map(&mut user, "413150", |b| map(b, "1", |b| int(b, "data", 0b001)));
        let got = unlocked_from(&schema, &user);
        assert!(got.contains("prairie king"));
        assert!(!got.contains("well-read") && !got.contains("good neighbors"));
        assert!(unlocked_from(&[], &[]).is_empty(), "no files: nothing unlocked");
        assert_eq!(key("Greenhorn (15k)"), "greenhorn");
        assert_eq!(key("Well-read"), key("Well-Read"));
    }
}
