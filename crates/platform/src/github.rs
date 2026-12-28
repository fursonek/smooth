//! One Git Credential Manager session per explicit transfer. No token is stored by Smooth.
use serde_json::Value;
use smooth_core::cloud::{Api, Remote, Result, ACCESS, LOGIN, STALE};
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::WaitForSingleObject;

const OFFLINE: &str = "GitHub does not answer";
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
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return Err(LOGIN);
    }
    if owner.is_some_and(|login| !login.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')) {
        return Err(LOGIN);
    }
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
    if !interactive {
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
    let timeout = if interactive { 120_000 } else { 15_000 };
    // The child owns this handle for the entire wait. Never poll in the background.
    if unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), timeout) } != WAIT_OBJECT_0 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(LOGIN);
    }
    if !child.wait().is_ok_and(|s| s.success()) {
        return Err(LOGIN);
    }
    let mut response = String::new();
    child.stdout.take().ok_or(LOGIN)?.take(16384).read_to_string(&mut response).map_err(|_| LOGIN)?;
    response.lines().find_map(|l| l.strip_prefix("password=")).filter(|t| !t.is_empty() && t.len() < 4096).map(str::to_owned).ok_or(LOGIN)
}

struct GitHub(String);
pub fn session(previous: Option<&Remote>) -> Result<impl Api> {
    authorize(previous.is_none(), previous.map(|r| r.login.as_str())).map(GitHub)
}

impl Api for GitHub {
    fn call(&mut self, method: &str, path: &str, body: Value) -> Result<Option<Value>> {
        let data = if body.is_null() { Vec::new() } else { serde_json::to_vec(&body).map_err(|_| OFFLINE)? };
        let (status, bytes) = crate::web::github_api(method, path, &self.0, &data).map_err(|_| OFFLINE)?;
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
