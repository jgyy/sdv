//! Small helpers every module uses: reading the game's JSON, a seeded random number generator, the clocks and
//! stopping cleanly on Ctrl+C or SIGTERM.

pub mod random;
pub mod signals;
pub mod value;

pub use random::Random;
pub use signals::{clock, monotonic, set_pulse, sleep, stopped, Interrupted};
pub use value::JsonExt;

/// Seconds since the Unix epoch.
pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// The local time now as `YYYY-MM-DDTHH:MM:SS+ZZZZ`.
pub fn local_timestamp() -> String {
    let secs = now() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm) };
    let off = tm.tm_gmtoff;
    let (sign, off) = if off < 0 { ('-', -off) } else { ('+', off) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        sign,
        off / 3600,
        off % 3600 / 60
    )
}

/// The user's home directory.
pub fn home() -> std::path::PathBuf {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("/"))
}

/// Where the bot keeps its logs and what it learns, unless `--log-dir` says otherwise.
pub fn default_state_dir() -> std::path::PathBuf {
    match std::env::var_os("XDG_STATE_HOME") {
        Some(dir) if !dir.is_empty() => std::path::PathBuf::from(dir).join("sdvbot"),
        _ => home().join(".local").join("state").join("sdvbot"),
    }
}

/// Percent-encode a query value.
pub fn url_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A 64-bit FNV-1a hash: cheap fingerprints of states and plans.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_keeps_paths_readable() {
        assert_eq!(url_quote("Data/Crops"), "Data/Crops");
        assert_eq!(url_quote("Pierre's Shop"), "Pierre%27s%20Shop");
    }

    #[test]
    fn fingerprints_differ() {
        assert_ne!(fnv1a(b"spring 1"), fnv1a(b"spring 2"));
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
    }
}
