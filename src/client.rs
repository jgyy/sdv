//! The bridge mod's client: a few JSON endpoints on localhost, spoken over a plain socket (an HTTP library would
//! bring megabytes of TLS and proxy code for a connection that never leaves the machine).
//!
//! | Request | Answer |
//! |---|---|
//! | `GET /` | `{"ok": true, "tick": .., "ready": ..}`: the bridge is up (answered on the game thread, so a hung game is silent) |
//! | `GET /state` | what the player sees: time, player, inventory, menu, the current location's objects, crops, NPCs |
//! | `GET /map?location=Farm` | a location's tiles (passable, water, tillable, objects) with its warps, doors and shop counters |
//! | `GET /graph` | every location's warps and doors, to route between locations |
//! | `GET /npcs` | where every villager is and how the player stands with them |
//! | `GET /chests` | the farm's chests and what they hold |
//! | `GET /progress` | the Perfection tracker's inputs: items shipped, fish, recipes, friends, skills, stardrops, bundles |
//! | `GET /data?name=Data/Crops` | one of the game's data assets as JSON |
//! | `POST /act {"action": .., ...}` | one action; `{"status": "ok"}` or `{"status": "error", "error": ..}` |

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use serde_json::{json, Map, Value};

use crate::base::{self, JsonExt};

/// The port the bridge listens on unless its `config.json` says otherwise.
pub const DEFAULT_PORT: u16 = 15540;

/// The time spent waiting on the bridge since it was last read: (microseconds, requests, the slowest request, its
/// microseconds). The bot's `slow:` log lines say where a long look went.
pub static WAITED: std::sync::Mutex<(u64, u64, String, u64)> = std::sync::Mutex::new((0, 0, String::new(), 0));

/// Microseconds the bridge spent acting out actions to be watched, since last read: time passed on purpose, left out of
/// what `slow:` lines count.
pub static SHOWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The game (or the bridge inside it) is not answering.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct GameUnavailable(pub String);

/// One thing for the bridge to do: its name and named parameters (`walk` with `{"path": [[3, 4], [3, 5]]}`).
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    /// The bridge's name for the action (`walk`, `use_tool`, `buy` ...).
    pub name: String,
    /// Its named parameters, as a JSON object.
    pub params: Value,
}

impl Action {
    /// An action with these parameters.
    pub fn new(name: &str, params: Value) -> Self {
        Action { name: name.to_string(), params }
    }

    /// An action without parameters.
    pub fn bare(name: &str) -> Self {
        Action::new(name, json!({}))
    }

    /// The request body: `{"action": name, ...params}`.
    pub fn body(&self) -> Value {
        let mut body = Map::new();
        body.insert("action".to_string(), json!(self.name));
        for (k, v) in self.params.entries() {
            body.insert(k.clone(), v.clone());
        }
        Value::Object(body)
    }
}

impl std::fmt::Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.params.dict().is_none_or(|m| m.is_empty()) {
            f.write_str(&self.name)
        } else {
            write!(f, "{} {}", self.name, self.params)
        }
    }
}

/// What any answer of the bridge may carry besides what was asked for: whether it refused and why, whether the action
/// did anything, the game's clocks, and the fishing minigame's next frame.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Answer {
    /// "error" when the bridge refused
    #[serde(deserialize_with = "base::lenient::string")]
    pub status: String,
    /// why it refused ("" when it did not)
    #[serde(deserialize_with = "base::lenient::text")]
    pub error: String,
    /// whether the action did anything (none: the answer does not say)
    #[serde(deserialize_with = "base::lenient::flag_opt")]
    pub did: Option<bool>,
    /// the game's count of time (120 units to a second of the bot's patience)
    #[serde(deserialize_with = "base::lenient::int_opt")]
    pub pulse: Option<i64>,
    /// the game's frame counter
    #[serde(deserialize_with = "base::lenient::int_opt")]
    pub tick: Option<i64>,
    /// milliseconds the action took to be acted out for whoever watches (none: it was not)
    #[serde(deserialize_with = "base::lenient::int_opt")]
    pub shown_ms: Option<i64>,
    /// the rod and the minigame after the action (a press of the rod answers with the minigame's next frame)
    #[serde(deserialize_with = "base::lenient::opt")]
    pub fishing: Option<crate::world::Fishing>,
}

impl Answer {
    /// The common parts of an answer.
    pub fn of(answer: &Value) -> Answer {
        base::lenient::model(answer)
    }

    /// Did the bridge refuse?
    pub fn refused(&self) -> bool {
        self.status == "error" || !self.error.is_empty()
    }
}

/// Did the bridge refuse the action?
pub fn failed(answer: &Value) -> bool {
    Answer::of(answer).refused()
}

/// Why the bridge refused ("" when it did not).
pub fn refusal(answer: &Value) -> String {
    Answer::of(answer).error
}

/// What the bot needs of a game: the bridge's client, or a test's fake game.
pub trait Game {
    /// `GET path` (with its query), the answer as JSON.
    fn get(&mut self, path: &str) -> Result<Value, GameUnavailable>;
    /// `POST /act`.
    fn act(&mut self, action: &Action) -> Result<Value, GameUnavailable>;

    /// `GET /`: is the bridge up, and which build of it.
    fn ping(&mut self) -> Result<Value, GameUnavailable> {
        self.get("/")
    }
    /// `GET /state`: the clock, the player, the menu and the location in view.
    fn state(&mut self) -> Result<Value, GameUnavailable> {
        self.get("/state")
    }
    /// The state once `units` of game time have gone by (120 to a second of the bot's patience), or sooner when
    /// something new has come up: the wait is spent inside the game, which runs as fast as it can meanwhile and never
    /// ahead of the bot. `None`: this game cannot wait (the caller sleeps, then looks).
    fn state_after(&mut self, _units: i64) -> Option<Result<Value, GameUnavailable>> {
        None
    }
    /// `GET /map`: a location's tiles, exits, actions and spots.
    fn map(&mut self, location: &str) -> Result<Value, GameUnavailable> {
        self.get(&format!("/map?location={}", base::url_quote(location)))
    }
    /// `GET /graph`: every location's exits, for routes between them.
    fn graph(&mut self) -> Result<Value, GameUnavailable> {
        self.get("/graph")
    }
    /// `GET /npcs`: where the villagers are and their schedules for today.
    fn npcs(&mut self) -> Result<Value, GameUnavailable> {
        self.get("/npcs")
    }
    /// `GET /chests`: what the farm's chests hold.
    fn chests(&mut self) -> Result<Value, GameUnavailable> {
        self.get("/chests")
    }
    /// `GET /progress`: Perfection's parts, quests and the collections.
    fn progress(&mut self) -> Result<Value, GameUnavailable> {
        self.get("/progress")
    }
    /// `GET /data?name=...`: one of the game's data tables (objects, crops, recipes ...).
    fn data(&mut self, name: &str) -> Result<Value, GameUnavailable> {
        self.get(&format!("/data?name={}", base::url_quote(name)))
    }
}

/// The HTTP client of the bridge mod running inside the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Client {
    /// Where the bridge listens.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// seconds for connecting and for each read
    pub timeout: f64,
}

impl Default for Client {
    fn default() -> Self {
        Client::new("127.0.0.1", DEFAULT_PORT, 15.0)
    }
}

impl Client {
    /// A client of the bridge at `host:port`, giving up on a request after `timeout` seconds (0: never).
    pub fn new(host: &str, port: u16, timeout: f64) -> Self {
        Client { host: host.to_string(), port, timeout }
    }

    /// Open a connection to the bridge, with the read and write timeouts set.
    fn connect(&self) -> std::io::Result<TcpStream> {
        let timeout = Duration::try_from_secs_f64(self.timeout).ok().filter(|t| !t.is_zero());
        let mut last = None;
        for address in (self.host.as_str(), self.port).to_socket_addrs()? {
            let made = match timeout {
                Some(t) => TcpStream::connect_timeout(&address, t),
                None => TcpStream::connect(address),
            };
            match made {
                Ok(sock) => {
                    sock.set_read_timeout(timeout)?;
                    sock.set_write_timeout(timeout)?;
                    sock.set_nodelay(true)?;
                    return Ok(sock);
                }
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::Error::other("no address for the bridge")))
    }

    /// Send one request and read the whole answer: (status code, body).
    pub fn exchange(&self, path: &str, body: Option<&[u8]>) -> Result<(u16, Vec<u8>), GameUnavailable> {
        let method = if body.is_some() { "POST" } else { "GET" };
        let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nAccept: application/json\r\n", self.host, self.port);
        if let Some(body) = body {
            head += &format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len());
        }
        head += "\r\n";
        let io = |e: std::io::Error| GameUnavailable(io_text(&e));
        let mut sock = self.connect().map_err(io)?;
        let mut message = head.into_bytes();
        message.extend_from_slice(body.unwrap_or(b""));
        sock.write_all(&message).map_err(io)?;
        let mut raw = Vec::new();
        let mut chunk = [0u8; 65536];
        loop {
            match sock.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    raw.extend_from_slice(&chunk[..n]);
                    if complete(&raw) {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(io(e)),
            }
        }
        parse_response(&raw)
    }

    /// Send a request and read the answer as JSON, tallying the time spent waiting for the game.
    fn request(&self, path: &str, body: Option<&Value>) -> Result<Value, GameUnavailable> {
        let data = body.map(|b| b.to_string().into_bytes());
        let began = std::time::Instant::now();
        let answer = self.exchange(path, data.as_deref());
        let elapsed = began.elapsed().as_micros() as u64;
        let parsed = answer.as_ref().ok().map(|(_, raw)| serde_json::from_slice::<Value>(raw));
        // (the show before an action is not the game being slow to answer)
        let shown = parsed.as_ref().and_then(|p| p.as_ref().ok()).and_then(|v| Answer::of(v).shown_ms).map_or(0, |ms| (ms.max(0) as u64 * 1000).min(elapsed));
        SHOWN.fetch_add(shown, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut waited) = WAITED.lock() {
            let micros = elapsed - shown;
            waited.0 += micros;
            waited.1 += 1;
            if micros > waited.3 {
                waited.2 = body.map_or_else(|| path.to_string(), |b| format!("{path} {}", b["action"].s()));
                waited.3 = micros;
            }
        }
        let (code, raw) = answer?;
        let parsed = parsed.unwrap_or_else(|| serde_json::from_slice::<Value>(&raw));
        if code >= 400 {
            // the bridge reports refused actions as 4xx/5xx with a JSON body
            let mut out = match parsed {
                Ok(Value::Object(m)) => m,
                _ => Map::new(),
            };
            out.entry("status").or_insert_with(|| json!("error"));
            out.entry("error").or_insert_with(|| json!(format!("HTTP {code}")));
            return Ok(Value::Object(out));
        }
        if let Some(pulse) = parsed.as_ref().ok().and_then(|v| Answer::of(v).pulse) {
            base::set_pulse(pulse);
        }
        match parsed {
            Ok(v @ Value::Object(_)) => Ok(v),
            Ok(v) => Ok(json!({ "value": v })),
            Err(e) => Err(GameUnavailable(format!("bad JSON from the bridge: {e}"))),
        }
    }
}

impl Game for Client {
    fn get(&mut self, path: &str) -> Result<Value, GameUnavailable> {
        self.request(path, None)
    }

    fn act(&mut self, action: &Action) -> Result<Value, GameUnavailable> {
        self.request("/act", Some(&action.body()))
    }

    fn state_after(&mut self, units: i64) -> Option<Result<Value, GameUnavailable>> {
        // (with the stamps of the place's long lists as last read: the bridge leaves out a list the bot holds already)
        let (things, ground) = crate::world::held();
        let answer = self.request(&format!("/state?after={}&o={things}&d={ground}", units.max(0)), None);
        // (the wait is not the game being slow to answer)
        if let Ok(mut waited) = WAITED.lock() {
            *waited = Default::default();
        }
        Some(answer)
    }
}

/// An OS error as the log shows it: "connection refused", "timed out".
pub fn io_text(e: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "timed out".to_string(),
        ErrorKind::ConnectionRefused => "connection refused".to_string(),
        _ => e.to_string(),
    }
}

/// Has the whole answer arrived? (A body with a Content-Length is complete at that length; otherwise at the close.)
fn complete(raw: &[u8]) -> bool {
    let Some(end) = find(raw, b"\r\n\r\n") else { return false };
    let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
    if head.contains("transfer-encoding: chunked") {
        return raw[end + 4..].ends_with(b"0\r\n\r\n");
    }
    match head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()) {
        Some(n) => raw.len() >= end + 4 + n,
        None => false,
    }
}

/// Where `needle` first occurs in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// (status code, body) of a whole HTTP answer.
pub fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>), GameUnavailable> {
    let not_http = || GameUnavailable("not an HTTP answer from the bridge".to_string());
    let end = find(raw, b"\r\n\r\n").ok_or_else(not_http)?;
    let head = String::from_utf8_lossy(&raw[..end]).to_string();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or("");
    let mut words = status.split(' ');
    if !words.next().unwrap_or("").starts_with("HTTP/") {
        return Err(not_http());
    }
    let code: u16 = words.next().and_then(|c| c.parse().ok()).ok_or_else(not_http)?;
    let mut length = None;
    let mut chunked = false;
    for line in lines {
        let Some((k, v)) = line.split_once(':') else { continue };
        match k.trim().to_ascii_lowercase().as_str() {
            "content-length" => length = v.trim().parse::<usize>().ok(),
            "transfer-encoding" => chunked = v.to_ascii_lowercase().contains("chunked"),
            _ => {}
        }
    }
    let body = &raw[end + 4..];
    let body = if chunked {
        dechunk(body).ok_or_else(|| GameUnavailable("broken chunked answer from the bridge".to_string()))?
    } else if let Some(n) = length {
        body[..n.min(body.len())].to_vec()
    } else {
        body.to_vec()
    };
    Ok((code, body))
}

/// The body of an answer sent with "Transfer-Encoding: chunked".
pub fn dechunk(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = find(body, b"\r\n")?;
        let size_text = String::from_utf8_lossy(&body[..eol]);
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        if size == 0 {
            return Some(out);
        }
        let start = eol + 2;
        out.extend_from_slice(body.get(start..start + size)?);
        body = body.get(start + size + 2..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// A bridge that answers each request with the next canned answer and keeps what it was sent.
    fn canned(answers: Vec<&'static [u8]>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in answers {
                let (mut sock, _) = listener.accept().unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    if let Some(i) = find(&got, b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&got[..i]).to_string();
                        let n: usize = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).map(|v| v.parse().unwrap()).unwrap_or(0);
                        if got.len() >= i + 4 + n {
                            break;
                        }
                    }
                    let n = sock.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    got.extend_from_slice(&buf[..n]);
                }
                seen.push(String::from_utf8_lossy(&got).to_string());
                sock.write_all(answer).unwrap();
            }
            seen
        });
        (port, handle)
    }

    #[test]
    fn chunked_answers_are_read_whole() {
        assert_eq!(dechunk(b"4\r\n{\"a\"\r\n5;x=1\r\n: 12}\r\n0\r\n\r\n").unwrap(), b"{\"a\": 12}");
        assert_eq!(dechunk(b"zz\r\n"), None);
    }

    #[test]
    fn requests_and_answers() {
        let (port, handle) = canned(vec![
            b"HTTP/1.1 200 OK\r\nContent-Length: 24\r\n\r\n{\"ok\": true, \"tick\": 42}",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nc\r\n{\"status\":\"o\r\n4\r\nk\"}\n\r\n0\r\n\r\n",
            b"HTTP/1.1 409 Conflict\r\nContent-Length: 19\r\n\r\n{\"error\": \"no rod\"}",
            b"HTTP/1.1 500 Oops\r\n\r\n",
        ]);
        let mut client = Client::new("127.0.0.1", port, 5.0);
        assert_eq!(client.ping().unwrap()["tick"], 42);
        assert_eq!(client.act(&Action::new("walk", json!({"path": [[1, 2]]}))).unwrap(), json!({"status": "ok"}));
        let refused = client.act(&Action::bare("cast")).unwrap();
        assert!(failed(&refused));
        assert_eq!(refused["error"], "no rod");
        assert_eq!(client.map("Farm").unwrap()["error"], "HTTP 500");
        let seen = handle.join().unwrap();
        assert!(seen[0].starts_with("GET / HTTP/1.1\r\n"));
        assert!(seen[1].starts_with("POST /act HTTP/1.1\r\n"));
        assert!(seen[1].ends_with("{\"action\":\"walk\",\"path\":[[1,2]]}"));
        assert!(seen[3].starts_with("GET /map?location=Farm HTTP/1.1"));
    }

    #[test]
    fn a_bridge_that_is_not_there_is_unavailable() {
        let port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let mut client = Client::new("127.0.0.1", port, 2.0);
        assert_eq!(client.state(), Err(GameUnavailable("connection refused".to_string())));
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut slow = Client::new("127.0.0.1", listener.local_addr().unwrap().port(), 0.2);
        assert_eq!(slow.state(), Err(GameUnavailable("timed out".to_string())));
    }

    #[test]
    fn actions_print_readably() {
        assert_eq!(Action::bare("sleep").to_string(), "sleep");
        assert_eq!(Action::new("select", json!({"slot": 3})).to_string(), "select {\"slot\":3}");
    }
}
