//! GitHub sync is opt-in, and only for the signed-in user's own private smooth-config.
//! Check the account, repository identity and blob version again at the point of writing.
pub use crate::transfer::Result;
use crate::transfer::{Snapshot, INVALID};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
const REPO: &str = "smooth-config";
pub const LOGIN: &str = "Sign in with Git Credential Manager and reconnect.";
const DENIED: &str = "Only your own private smooth-config repository is allowed.";
pub const STALE: &str = "GitHub changed. Reconnect and download first.";
pub const ACCESS: &str = "Check GitHub access to your private repository.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub login: String,
    user: u64,
    repository: Option<u64>,
    pub revision: Option<String>,
}
impl Remote {
    /// For the offline renderer. Neither ID can be a GitHub identity.
    pub fn example() -> Self {
        Self { login: "ada".into(), user: 0, repository: Some(0), revision: Some("example".into()) }
    }
    pub fn name(&self) -> String {
        format!("{}/{REPO}", self.login)
    }
    pub fn needs_repo(&self) -> bool {
        self.repository.is_none()
    }
}

pub trait Api {
    fn call(&mut self, method: &str, path: &str, body: Value) -> Result<Option<Value>>;
    fn get(&mut self, path: &str) -> Result<Option<Value>> {
        self.call("GET", path, Value::Null)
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
    if item["type"] != "file" || item["path"] != "settings.toml" {
        return Err(INVALID);
    }
    item["sha"].as_str().filter(|s| s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit())).map(str::to_owned).ok_or(INVALID)
}
fn read(api: &mut impl Api, expected: Option<&Remote>) -> Result<(Remote, Option<Value>)> {
    let mut remote = identity(api)?;
    if expected.is_some_and(|e| e.user != remote.user || e.login != remote.login) {
        return Err(STALE);
    }
    let path = format!("/repos/{}", remote.name());
    let Some(repo) = api.get(&path)? else {
        if expected.is_some_and(|e| e.repository.is_some()) {
            return Err(STALE);
        }
        return Ok((remote, None));
    };
    remote.repository = Some(verify(&remote, &repo)?);
    if expected.is_some_and(|e| e.repository != remote.repository) {
        return Err(STALE);
    }
    let file = api.get(&format!("{path}/contents/settings.toml"))?;
    remote.revision = file.as_ref().map(revision).transpose()?;
    Ok((remote, file))
}
pub fn connect(api: &mut impl Api) -> Result<Remote> {
    read(api, None).map(|(remote, _)| remote)
}
fn decode(item: &Value) -> Result<Snapshot> {
    if item["encoding"] != "base64" {
        return Err(INVALID);
    }
    let content = item["content"].as_str().ok_or(INVALID)?.replace(['\r', '\n'], "");
    let bytes = STANDARD.decode(content).map_err(|_| INVALID)?;
    Snapshot::parse(&bytes)
}
pub fn download(api: &mut impl Api, previous: &Remote) -> Result<(Remote, Snapshot)> {
    let (remote, file) = read(api, Some(previous))?;
    Ok((remote, decode(&file.ok_or(STALE)?)?))
}
pub fn push(api: &mut impl Api, previous: &Remote, cfg: &Snapshot) -> Result<Remote> {
    let text = cfg.text()?;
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
        if decode(&file)? == *cfg {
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
    let result = api.call("PUT", &format!("{path}/contents/settings.toml"), body)?.ok_or(ACCESS)?;
    remote.revision = Some(revision(&result["content"])?);
    Ok(remote)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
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
        json!({"sha":version,"content":STANDARD.encode(Snapshot::of(&Config::default()).unwrap().text().unwrap()),"encoding":"base64","type":"file","path":"settings.toml"})
    }
    fn target() -> Remote {
        Remote { login: "tester".into(), user: 42, repository: Some(7), revision: Some(V1.into()) }
    }
    const ROUTE: &str = "/repos/tester/smooth-config";
    const FILE: &str = "/repos/tester/smooth-config/contents/settings.toml";
    fn existing() -> Mock {
        Mock { calls: VecDeque::from([("GET", "/user", Some(user())), ("GET", ROUTE, Some(repo())), ("GET", FILE, Some(blob(V1)))]), put: None }
    }
    #[test]
    fn connecting_only_reads_the_account_repo_and_settings() {
        let mut api = existing();
        assert_eq!(connect(&mut api), Ok(target()));
        assert!(api.calls.is_empty() && api.put.is_none());
    }
    #[test]
    fn rejects_untrusted_account_names_before_building_a_path() {
        for login in ["", "alice/bob", "bob\n", "foo?bar"] {
            let mut api = existing();
            api.calls.front_mut().unwrap().2 = Some(json!({"login":login,"id":42}));
            assert_eq!(connect(&mut api), Err(LOGIN));
            assert_eq!(api.calls.len(), 2);
        }
    }
    #[test]
    fn refuses_public_foreign_fork_and_unverified_destinations() {
        for (field, value) in [
            ("archived", json!(true)),
            ("private", json!(false)),
            ("visibility", json!("public")),
            ("fork", json!(true)),
            ("owner", json!({"id":1})),
            ("full_name", json!("tester/smooth")),
            ("visibility", Value::Null),
        ] {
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
        let now = push(&mut api, &previous, &Snapshot::of(&Config::default()).unwrap()).unwrap();
        assert_eq!(now, target());
        assert!(api.put.unwrap().get("sha").is_none());
    }
    #[test]
    fn changed_blob_repo_or_account_never_reaches_put() {
        let cfg = Config::default();
        for (previous, expected) in [(Remote { revision: Some(V2.into()), ..target() }, STALE), (Remote { repository: Some(17), ..target() }, STALE), (Remote { user: 9, ..target() }, STALE)] {
            let mut api = existing();
            assert_eq!(push(&mut api, &previous, &Snapshot::of(&cfg).unwrap()), Err(expected));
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
        assert_eq!(push(&mut api, &target(), &Snapshot::of(&cfg).unwrap()), Err(DENIED));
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
        let next = push(&mut api, &target(), &Snapshot::of(&cfg).unwrap()).unwrap();
        assert_eq!(next.revision.as_deref(), Some(V2));
        let mut body = api.put.unwrap();
        assert_eq!(body["sha"], V1);
        body["encoding"] = json!("base64");
        assert_eq!(decode(&body).unwrap(), Snapshot::of(&cfg).unwrap());
        assert!(!String::from_utf8(STANDARD.decode(body["content"].as_str().unwrap()).unwrap()).unwrap().contains("example.invalid"));
    }
    #[test]
    fn skip_duplicate_and_reject_nonfile_and_bad_download() {
        let (remote, snapshot) = download(&mut existing(), &target()).unwrap();
        assert_eq!(remote, target());
        assert_eq!(snapshot, Snapshot::of(&Config::default()).unwrap());
        let mut api = existing();
        assert_eq!(push(&mut api, &target(), &Snapshot::of(&Config::default()).unwrap()), Ok(target()));
        assert!(api.put.is_none());
        let mut file = blob(V1);
        file["path"] = json!("config.toml");
        assert_eq!(revision(&file), Err(INVALID));
        file["path"] = json!("settings.toml");
        file["type"] = json!("symlink");
        assert_eq!(revision(&file), Err(INVALID));
        file["content"] = json!("not base64");
        assert_eq!(decode(&file), Err(INVALID));
    }
}
