//! GitHub sync is opt-in, and only for the signed-in user's own private smooth-config.
//! Check the account, repository identity and blob version again at the point of writing.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use smooth_core::config::Config;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub type Result<T> = std::result::Result<T, &'static str>;
const REPO: &str = "smooth-config";
const LOGIN: &str = "Sign in with Git Credential Manager and reconnect.";
const DENIED: &str = "Only your own private smooth-config repository is allowed.";
const STALE: &str = "The cloud copy changed. Reconnect before uploading.";
const OFFLINE: &str = "GitHub is unavailable. Check your connection and retry.";
const ACCESS: &str = "Check GitHub access to your private repository.";
const INVALID: &str = "This is not a complete Smooth configuration.";
const EMPTY: &str = "No configuration on GitHub yet.";
const ACCOUNT: &str = "The GitHub account changed. Reconnect to continue.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub login: String,
    user: u64,
    repository: Option<u64>,
    pub revision: Option<String>,
}
impl Remote {
    pub fn name(&self) -> String {
        format!("{}/{REPO}", self.login)
    }
    pub fn needs_repo(&self) -> bool {
        self.repository.is_none()
    }
}

// Resolve a known Git for Windows installation, never a helper from the current folder.
// A helper is only started when the user explicitly invokes a GitHub operation.
fn manager() -> Result<PathBuf> {
    let mut roots = Vec::new();
    for (key, dirs) in [("ProgramFiles", ["Git", "Git Credential Manager"]), ("LOCALAPPDATA", [r"Programs\Git", r"Programs\MinGit"])] {
        if let Some(root) = std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute()) {
            roots.extend(dirs.map(|s| root.join(s)));
        }
    }
    roots
        .into_iter()
        .flat_map(|dir| [r"mingw64\bin", r"mingw64\libexec\git-core", ""].map(move |sub| dir.join(sub).join("git-credential-manager.exe")))
        .find(|p| p.is_file())
        .ok_or("Install Git for Windows with Git Credential Manager.")
}

fn authorize(interactive: bool, owner: Option<&str>) -> Result<String> {
    let program = manager()?;
    let mut cmd = Command::new(&program);
    cmd.arg("get")
        .current_dir(program.parent().ok_or(LOGIN)?)
        .creation_flags(0x08000000)
        .env_remove("GCM_TRACE")
        .env_remove("GCM_TRACE_SECRETS")
        .env_remove("GIT_TRACE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if !interactive || std::env::var_os("SMOOTH_TEST").is_some() {
        cmd.env("GCM_INTERACTIVE", "never").env("GIT_TERMINAL_PROMPT", "0");
    }
    let mut child = cmd.spawn().map_err(|_| LOGIN)?;
    let mut query = String::from("protocol=https\nhost=github.com\n");
    if let Some(login) = owner {
        query.push_str(&format!("username={login}\n"));
    }
    query.push('\n');
    if !child.stdin.take().is_some_and(|mut p| p.write_all(query.as_bytes()).is_ok()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(LOGIN);
    }
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(LOGIN),
            Ok(None) if start.elapsed() < Duration::from_secs(if interactive { 120 } else { 15 }) => std::thread::sleep(Duration::from_millis(90)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(LOGIN);
            }
        }
    }
    let mut response = String::new();
    child.stdout.take().ok_or(LOGIN)?.take(16384).read_to_string(&mut response).map_err(|_| LOGIN)?;
    response.lines().find_map(|l| l.strip_prefix("password=")).filter(|t| !t.is_empty() && t.len() < 4096).map(str::to_owned).ok_or(LOGIN)
}

trait Api {
    fn call(&mut self, method: &str, path: &str, body: Value) -> Result<Option<Value>>;
    fn get(&mut self, path: &str) -> Result<Option<Value>> {
        self.call("GET", path, Value::Null)
    }
}
struct GitHub(String);
impl Api for GitHub {
    fn call(&mut self, method: &str, path: &str, body: Value) -> Result<Option<Value>> {
        let data = if body.is_null() { Vec::new() } else { serde_json::to_vec(&body).map_err(|_| INVALID)? };
        let (status, bytes) = smooth_platform::web::github_api(method, path, &self.0, &data).map_err(|_| OFFLINE)?;
        match status {
            200 | 201 => serde_json::from_slice(&bytes).map(Some).map_err(|_| OFFLINE),
            404 if method == "GET" => Ok(None),
            401 => Err(LOGIN),
            409 | 422 if method == "PUT" => Err(STALE),
            403 | 404 | 422 => Err(ACCESS),
            _ => Err(OFFLINE),
        }
    }
}
fn identity(api: &mut impl Api) -> Result<Remote> {
    let info = api.get("/user")?.ok_or(LOGIN)?;
    let login = info["login"].as_str().filter(|s| !s.is_empty() && s.len() <= 39 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')).ok_or(LOGIN)?;
    let user = info["id"].as_u64().filter(|id| *id != 0).ok_or(LOGIN)?;
    Ok(Remote { login: login.into(), user, repository: None, revision: None })
}
fn verify(remote: &Remote, item: &Value) -> Result<u64> {
    if item["private"] != true
        || item["visibility"] != "private"
        || item["fork"] != false
        || item["archived"] != false
        || item["owner"]["id"].as_u64() != Some(remote.user)
        || item["full_name"] != remote.name()
    {
        return Err(DENIED);
    }
    item["id"].as_u64().filter(|i| *i != 0).ok_or(DENIED)
}
fn revision(item: &Value) -> Result<String> {
    if item["type"] != "file" || item["path"] != "config.toml" {
        return Err(INVALID);
    }
    item["sha"].as_str().filter(|s| s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit())).map(str::to_owned).ok_or(INVALID)
}
fn read(api: &mut impl Api, expected: Option<&Remote>) -> Result<(Remote, Option<Value>)> {
    let mut remote = identity(api)?;
    if expected.is_some_and(|e| e.user != remote.user || e.login != remote.login) {
        return Err(ACCOUNT);
    }
    let path = format!("/repos/{}", remote.name());
    let Some(repo) = api.get(&path)? else {
        if expected.is_some_and(|e| e.repository.is_some()) {
            return Err(STALE);
        }
        return Ok((remote, None));
    };
    remote.repository = Some(verify(&remote, &repo)?);
    if expected.is_some_and(|e| e.repository.is_some() && e.repository != remote.repository) {
        return Err(STALE);
    }
    let file = api.get(&format!("{path}/contents/config.toml"))?;
    remote.revision = file.as_ref().map(revision).transpose()?;
    Ok((remote, file))
}
pub fn connect() -> Result<Remote> {
    let mut api = GitHub(authorize(true, None)?);
    read(&mut api, None).map(|(remote, _)| remote)
}
fn decode(item: &Value) -> Result<Config> {
    if item["encoding"] != "base64" {
        return Err(INVALID);
    }
    let content = item["content"].as_str().ok_or(INVALID)?.replace(['\r', '\n'], "");
    let bytes = STANDARD.decode(content).map_err(|_| INVALID)?;
    Config::from_snapshot(&bytes).ok_or(INVALID)
}
pub fn download(previous: &Remote) -> Result<(Remote, Config)> {
    let mut api = GitHub(authorize(false, Some(&previous.login))?);
    let (remote, file) = read(&mut api, Some(previous))?;
    Ok((remote, decode(&file.ok_or(EMPTY)?)?))
}
pub fn upload(previous: &Remote, cfg: &Config) -> Result<Remote> {
    let mut api = GitHub(authorize(false, Some(&previous.login))?);
    push(&mut api, previous, cfg)
}
fn push(api: &mut impl Api, previous: &Remote, cfg: &Config) -> Result<Remote> {
    let text = cfg.portable_text().ok_or(INVALID)?;
    let (mut remote, file) = read(api, Some(previous))?;
    if &remote != previous {
        return Err(STALE);
    }
    let path = format!("/repos/{}", remote.name());
    if remote.needs_repo() {
        let repo = api.call("POST", "/user/repos", json!({"name":REPO,"private":true,"auto_init":false}))?.ok_or(ACCESS)?;
        remote.repository = Some(verify(&remote, &repo)?);
    }
    if let Some(file) = file {
        if decode(&file)? == cfg.portable() {
            return Ok(remote);
        }
    }
    let mut body = json!({"message":"Update Smooth settings","content":STANDARD.encode(text)});
    if let Some(sha) = &remote.revision {
        body["sha"] = json!(sha)
    }
    // Revalidate immediately before the conditional write. A renamed, recreated,
    // transferred, public or inaccessible repository must never receive the file.
    let repo = api.get(&path)?.ok_or(DENIED)?;
    if Some(verify(&remote, &repo)?) != remote.repository {
        return Err(STALE);
    }
    let result = api.call("PUT", &format!("{path}/contents/config.toml"), body)?.ok_or(ACCESS)?;
    remote.revision = Some(revision(&result["content"])?);
    Ok(remote)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    const V1: &str = "1111111111111111111111111111111111111111";
    const V2: &str = "2222222222222222222222222222222222222222";
    struct Mock {
        calls: VecDeque<(&'static str, &'static str, Option<Value>)>,
        put: Option<Value>,
    }
    impl Api for Mock {
        fn call(&mut self, method: &str, path: &str, body: Value) -> Result<Option<Value>> {
            let (m, p, response) = self.calls.pop_front().expect("unexpected extra GitHub request");
            assert_eq!((method, path), (m, p));
            if method == "POST" {
                assert_eq!(body, json!({"name":REPO,"private":true,"auto_init":false}));
            }
            if method == "PUT" {
                self.put = Some(body)
            }
            Ok(response)
        }
    }
    fn repo() -> Value {
        json!({"full_name":"tester/smooth-config","id":7,"owner":{"id":42},"private":true,"visibility":"private","archived":false,"fork":false})
    }
    fn user() -> Value {
        json!({"login":"tester","id":42})
    }
    fn blob(version: &str) -> Value {
        json!({"sha":version,"content":STANDARD.encode(Config::default().portable_text().unwrap()),"encoding":"base64","type":"file","path":"config.toml"})
    }
    fn target() -> Remote {
        Remote { login: "tester".into(), user: 42, repository: Some(7), revision: Some(V1.into()) }
    }
    const ROUTE: &str = "/repos/tester/smooth-config";
    const FILE: &str = "/repos/tester/smooth-config/contents/config.toml";
    fn existing() -> Mock {
        Mock { calls: VecDeque::from([("GET", "/user", Some(user())), ("GET", ROUTE, Some(repo())), ("GET", FILE, Some(blob(V1)))]), put: None }
    }
    #[test]
    fn refuses_public_foreign_fork_and_unverified_destinations() {
        for (field, value) in
            [("private", json!(false)), ("visibility", json!("public")), ("fork", json!(true)), ("owner", json!({"id":1})), ("full_name", json!("tester/smooth")), ("visibility", Value::Null)]
        {
            let mut metadata = repo();
            metadata[field] = value;
            assert_eq!(verify(&target(), &metadata), Err(DENIED));
        }
    }
    #[test]
    fn first_upload_requires_an_explicitly_private_repo_and_verification() {
        let mut api = Mock {
            calls: VecDeque::from([
                ("GET", "/user", Some(user())),
                ("GET", ROUTE, None),
                ("POST", "/user/repos", Some(repo())),
                ("GET", ROUTE, Some(repo())),
                ("PUT", FILE, Some(json!({"content":blob(V1)}))),
            ]),
            put: None,
        };
        let previous = Remote { repository: None, revision: None, ..target() };
        let now = push(&mut api, &previous, &Config::default()).unwrap();
        assert_eq!(now, target());
        assert!(api.put.unwrap().get("sha").is_none());
    }
    #[test]
    fn changed_file_blocks_upload_until_a_copy_is_accepted() {
        let mut m = crate::manage::Manager { remote: Some(target()), changed: true, ..Default::default() };
        assert!(!m.can_upload());
        m.changed = false;
        assert!(m.can_upload());
    }
    #[test]
    fn changed_blob_repo_or_account_never_reaches_put() {
        let cfg = Config::default();
        for (previous, expected) in [(Remote { revision: Some(V2.into()), ..target() }, STALE), (Remote { repository: Some(17), ..target() }, STALE), (Remote { user: 9, ..target() }, ACCOUNT)] {
            let mut api = existing();
            assert_eq!(push(&mut api, &previous, &cfg), Err(expected));
            assert!(api.put.is_none());
        }
    }
    #[test]
    fn visibility_is_checked_again_before_upload() {
        let mut api = existing();
        let mut public = repo();
        public["private"] = json!(false);
        api.calls.push_back(("GET", ROUTE, Some(public)));
        let mut cfg = Config::default();
        cfg.bar.floating_panels = true;
        assert_eq!(push(&mut api, &target(), &cfg), Err(DENIED));
        assert!(api.put.is_none());
    }
    #[test]
    fn versioned_write_and_download_roundtrip() {
        let mut api = existing();
        api.calls.extend([("GET", ROUTE, Some(repo())), ("PUT", FILE, Some(json!({"content":blob(V2)})))]);
        let mut cfg = Config::default();
        cfg.bar.floating_panels = true;
        cfg.feeds.calendars.push("https://example.invalid/secret".into());
        cfg.ai.sources.push("https://example.invalid/source".into());
        let next = push(&mut api, &target(), &cfg).unwrap();
        assert_eq!(next.revision.as_deref(), Some(V2));
        let mut body = api.put.unwrap();
        assert_eq!(body["sha"], V1);
        body["encoding"] = json!("base64");
        assert_eq!(decode(&body).unwrap(), cfg.portable());
    }
    #[test]
    fn skip_duplicate_and_reject_nonfile_and_bad_download() {
        let mut api = existing();
        assert_eq!(push(&mut api, &target(), &Config::default()), Ok(target()));
        assert!(api.put.is_none());
        let mut file = blob(V1);
        file["type"] = json!("symlink");
        assert_eq!(revision(&file), Err(INVALID));
        file["content"] = json!("not base64");
        assert_eq!(decode(&file), Err(INVALID));
    }
}
