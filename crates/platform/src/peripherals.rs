//! Wireless device batteries. BatteryHub handles the vendor protocols when available.
use crate::{net, util, Post};
use smooth_core::battery::{self, Peripheral};
use std::env;
use std::fs::File;
use std::io::Read;
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_BROKEN_PIPE, HANDLE};
use windows::Win32::System::{Pipes::PeekNamedPipe, Registry::*, Threading::CREATE_NO_WINDOW};

const MAX_BYTES: usize = 1024 * 1024;
const SNAPSHOT_MAX_AGE: Duration = Duration::from_secs(5 * 60);
const POLL_TIMEOUT: Duration = Duration::from_secs(20);
const EXE: &str = "BatteryHub.exe";
// BatteryHub's Inno Setup AppId, including the suffix used for its uninstall entry.
const INSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{7E0B5C2A-3F4D-4C8E-9B61-2D5A8F1C4E93}_is1";
const INSTALL_32: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{7E0B5C2A-3F4D-4C8E-9B61-2D5A8F1C4E93}_is1";

fn batteryhub_exe() -> Option<PathBuf> {
    let explicit = env::var_os("SMOOTH_BATTERYHUB").map(PathBuf::from);
    let installed = [(HKEY_CURRENT_USER, INSTALL), (HKEY_LOCAL_MACHINE, INSTALL), (HKEY_LOCAL_MACHINE, INSTALL_32)]
        .into_iter()
        .filter_map(|(root, key)| util::reg_text(root, key, "InstallLocation"))
        .map(|dir| PathBuf::from(dir).join(EXE));
    let path = env::var_os("PATH");
    let on_path = path.iter().flat_map(|dirs| env::split_paths(dirs)).map(|dir| dir.join(EXE));
    explicit.into_iter().chain(installed).chain(on_path).find(|exe| exe.is_absolute() && exe.is_file())
}

fn snapshot(path: &Path) -> Option<Vec<Peripheral>> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.modified().ok()?.elapsed().ok()? > SNAPSHOT_MAX_AGE {
        return None;
    }
    let mut json = Vec::new();
    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut json).ok()?;
    (json.len() <= MAX_BYTES).then(|| battery::snapshot(&json)).flatten()
}

fn collect(child: &mut Child) -> Option<Vec<u8>> {
    let mut stdout = child.stdout.take()?;
    let pipe = HANDLE(stdout.as_raw_handle());
    let until = Instant::now() + POLL_TIMEOUT;
    let mut json = Vec::new();
    let mut chunk = [0; 4096];
    // Drain the pipe as the child writes, including output larger than the pipe buffer.
    while Instant::now() < until {
        let exit = child.try_wait().ok()?;
        let mut available = 0;
        if let Err(e) = unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&mut available), None) } {
            if e.code() != ERROR_BROKEN_PIPE.to_hresult() {
                return None;
            }
        }
        if available > 0 {
            let n = (available as usize).min(chunk.len());
            if json.len() + n > MAX_BYTES {
                return None;
            }
            let read = stdout.read(&mut chunk[..n]).ok()?;
            json.extend_from_slice(&chunk[..read]);
        } else if let Some(exit) = exit {
            return exit.success().then_some(json);
        } else {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    None
}

fn poll(exe: &Path) -> Option<Vec<Peripheral>> {
    if !exe.is_file() {
        return None;
    }
    let mut child = Command::new(exe).arg("--json").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    if let Some(json) = collect(&mut child) {
        return battery::poll(&json);
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

pub fn read() -> Vec<Peripheral> {
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(env::temp_dir);
    let snapshot_path = local.join(r"WirelessBattery\status.json");
    if let Some(devices) = snapshot(&snapshot_path) {
        return devices;
    }
    if let Some(devices) = batteryhub_exe().as_deref().and_then(poll) {
        return devices;
    }
    if !net::bluetooth_on() {
        return Vec::new();
    }
    net::paired().into_iter().filter_map(|d| Some(Peripheral { name: d.name, kind: d.kind, percent: Some(d.battery?), live: true, ..Default::default() })).collect()
}

pub fn start(post: Post<Vec<Peripheral>>) -> SyncSender<()> {
    let (tx, rx) = sync_channel(1);
    crate::util::thread("peripheral batteries", move || {
        while rx.recv().is_ok() {
            post(read());
        }
    });
    tx
}
