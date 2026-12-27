//! The OpenCode app on this computer: where it keeps what it knows about its limits.
use crate::sqlite::Db;
use std::ffi::CStr;
use std::path::PathBuf;

/// What the desktop app last wrote about its limits, in its own state database.
const STATE: &CStr = c"SELECT key, value, updated_at FROM state WHERE name = 'opencode.global.dat' AND key IN ('free-limit', 'rune.outbox.sidecar_url')";

/// The folders of the OpenCode desktop app that have a state database: `%APPDATA%\rune-opencode.stable` and its like.
fn folders() -> Vec<PathBuf> {
    let Some(base) = std::env::var_os("APPDATA").map(PathBuf::from) else { return vec![] };
    std::fs::read_dir(base)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.contains("opencode")) && p.join("opencode.sqlite").exists())
        .collect()
}

/// Whether the OpenCode desktop app is on this computer.
pub fn present() -> bool {
    !folders().is_empty()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Desktop {
    /// The `free-limit` state value, `{"resetAt": ms}`, and when it was written, in ms.
    pub free: Option<(String, i64)>,
    /// Addresses where the local server of the app may be listening.
    pub servers: Vec<String>,
}

/// Rows of a query on an SQLite database of OpenCode, as text. The apps keep their databases open in a way
/// that may keep others out, so when one cannot be read in place, a copy of it and its write-ahead log is read.
fn read_rows(path: &std::path::Path, sql: &CStr, arg: i64) -> Option<Vec<Vec<String>>> {
    if let Some(rows) = Db::open(path).and_then(|db| db.rows(sql, arg)) {
        return Some(rows);
    }
    let dir = std::env::temp_dir().join(format!("smooth-opencode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let name = path.file_name()?;
    let copy = dir.join(name);
    let mut ok = std::fs::copy(path, &copy).is_ok();
    for ext in ["-wal", "-shm"] {
        let from = PathBuf::from(format!("{}{ext}", path.display()));
        let to = dir.join(format!("{}{ext}", name.to_string_lossy()));
        if from.exists() && std::fs::copy(&from, &to).is_err() && ext == "-wal" {
            ok = false;
        }
    }
    let rows = if ok {
        Db::open(&copy).and_then(|db| db.rows(sql, arg))
    } else {
        None
    };
    let _ = std::fs::remove_dir_all(&dir);
    rows
}

/// What the desktop app last wrote. `None` when it is not on this computer or its database cannot be read right now.
pub fn desktop() -> Option<Desktop> {
    let folder = folders().into_iter().max_by_key(|p| std::fs::metadata(p.join("opencode.sqlite")).and_then(|m| m.modified()).ok())?;
    let rows = read_rows(&folder.join("opencode.sqlite"), STATE, 0)?;
    let mut d = Desktop::default();
    for r in rows {
        let Ok([key, value, at]) = <[String; 3]>::try_from(r) else { continue };
        match key.as_str() {
            "free-limit" => d.free = at.parse().ok().map(|t| (value, t)),
            "rune.outbox.sidecar_url" => d.servers = value.split('"').filter(|s| s.starts_with("http://")).map(str::to_string).collect(),
            _ => {}
        }
    }
    Some(d)
}

/// How the free models of OpenCode were used in the last 24 hours, from the server's own message log.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FreeUse {
    /// Successful requests to the free models in the last 24 hours.
    pub recent: usize,
    /// How many requests there were in the 24 hours before the limit was last reached: how large a day's
    /// allowance was then. `None` when the limit was not reached within the last month.
    pub last_day: Option<usize>,
}

const DAY_MS: i64 = 24 * 3600 * 1000;
const REQUESTS: &CStr = c"SELECT time_created, data FROM session_message WHERE type = 'assistant' AND time_created >= ?1";
const LAST_HIT: &CStr = c"SELECT time_created FROM session_message WHERE type = 'assistant' AND data LIKE '%provider.free-limit%' ORDER BY time_created DESC LIMIT 1";

/// Times of the requests that went through to the free models among rows of `session_message`.
fn free_times(rows: &[Vec<String>]) -> Vec<i64> {
    rows.iter()
        .filter_map(|r| {
            let at = r.first()?.parse::<i64>().ok()?;
            smooth_core::usage::opencode_request(r.get(1)?).then_some(at)
        })
        .collect()
}

/// Counts the requests to the free models of OpenCode in the last day, from the database of its local server.
/// `None` when that database is not there.
pub fn free_use(now: i64) -> Option<FreeUse> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    let path = home.join(r".local\share\opencode\opencode.db");
    let now_ms = now * 1000;
    // A limit reached a month ago says little about the allowance of today.
    let hit = read_rows(&path, LAST_HIT, 0)
        .and_then(|rows| rows.first()?.first()?.parse::<i64>().ok())
        .filter(|at| *at <= now_ms + 60_000 && now_ms - *at <= 30 * DAY_MS);
    let from = hit.map_or(now_ms, |at| at.min(now_ms)) - DAY_MS;
    let rows = read_rows(&path, REQUESTS, from)?;
    let times = free_times(&rows);
    let count = |lo: i64, hi: i64| times.iter().filter(|t| (lo..=hi).contains(t)).count();
    Some(FreeUse { recent: count(now_ms - DAY_MS, now_ms + 60_000), last_day: hit.map(|at| count(at - DAY_MS, at)) })
}

fn password_of(text: &str) -> Option<String> {
    let after = text.split_once("\"password\"").map(|(_, r)| r)?;
    let rest = after.split_once(':')?.1.trim_start().strip_prefix('"')?;
    let (value, _) = rest.split_once('"')?;
    (!value.is_empty()).then(|| value.to_string())
}

/// The password of the local OpenCode server, from the settings of the command line one.
fn password() -> Option<String> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    password_of(&std::fs::read_to_string(home.join(r".config\opencode\service.json")).ok()?)
}

fn base64(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in input.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18 & 63) as usize] as char);
        out.push(T[(n >> 12 & 63) as usize] as char);
        out.push(if c.len() > 1 { T[(n >> 6 & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// What the local OpenCode server answers about the usage limits of the account it is signed in to.
/// `None` when OpenCode is not running, or says nothing about limits.
pub fn usage_limits(d: &Desktop) -> Option<String> {
    let token = base64(format!("opencode:{}", password()?).as_bytes());
    let headers = format!("Authorization: Basic {token}\r\n");
    d.servers.iter().find_map(|base| {
        let url = format!("{}/api/experimental/usage/limits", base.trim_end_matches('/'));
        crate::web::local(&url, &headers).ok().filter(|t| t.contains("\"data\""))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_basic_auth() {
        assert_eq!(base64(b"opencode:abc"), "b3BlbmNvZGU6YWJj");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
    }
    #[test]
    fn reads_the_password() {
        assert_eq!(password_of("{\n  \"password\": \"abc_123-XYZ\"\n}").as_deref(), Some("abc_123-XYZ"));
        assert_eq!(password_of(r#"{"password": ""}"#), None);
        assert_eq!(password_of("{}"), None);
    }
    #[test]
    fn counts_only_the_free_requests_that_went_through() {
        let row = |t: &str, d: &str| vec![t.to_string(), d.to_string()];
        let times = free_times(&[
            row("1000", r#"{"model":{"id":"deepseek-v4.1-flash-free","providerID":"opencode"}}"#),
            row("2000", r#"{"model":{"providerID":"opencode"},"error":{"status":429}}"#),
            row("3000", r#"{"model":{"providerID":"opencode-go"}}"#),
            row("4000", r#"{"model":{"providerID":"opencode"},"finish":"stop"}"#),
            row("oops", r#"{"model":{"providerID":"opencode"}}"#),
            vec!["5000".into()],
        ]);
        assert_eq!(times, [1000, 4000]);
    }
}
