//! Send & receive AirDrop capsule integration backed by `airdrop-send.exe`.
use crate::jobs::{Link, Msg};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use smooth_core::i18n::tr;
use smooth_platform::util;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HISTORY_LIMIT: usize = 50;

pub fn zh() -> bool {
    tr("Home") == "主页"
}

pub fn t(zh_text: &'static str, en_text: &'static str) -> &'static str {
    if zh() {
        zh_text
    } else {
        en_text
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AirDropPhase {
    #[default]
    Idle,
    Scanning,
    Asking,
    Sending,
    Finishing,
    HandingBack,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirDropPeer {
    pub id: String,
    pub target_id: String,
    pub name: String,
    pub model: String,
    pub address: String,
    pub last_seen: i64,
}

impl AirDropPeer {
    pub fn matches(&self, key: &str) -> bool {
        !key.is_empty() && (self.target_id == key || self.id == key || self.name.eq_ignore_ascii_case(key))
    }

    pub fn display_model(&self) -> &str {
        if self.model.is_empty() {
            "Apple"
        } else {
            &self.model
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AirDropTransfer {
    pub id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub peer_model: String,
    pub files: Vec<String>,
    pub done: u64,
    pub total: u64,
    pub phase: AirDropPhase,
    pub reason: String,
    pub started_at: i64,
}

impl AirDropTransfer {
    pub fn ratio(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AirDropDir {
    #[default]
    Send,
    Receive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirDropOffer {
    pub id: String,
    pub sender: String,
    pub model: String,
    pub files: Vec<(String, Option<u64>)>,
    pub total: Option<u64>,
    pub links: usize,
    pub urls: Vec<String>,
    pub waits: bool,
    pub address: String,
}

impl AirDropOffer {
    pub fn headline(&self) -> String {
        if self.files.is_empty() && self.links > 0 {
            if zh() {
                format!("{} 个链接 / 内容", self.links)
            } else {
                format!("{} shared item(s)", self.links)
            }
        } else if let Some((first, _)) = self.files.first() {
            if self.files.len() == 1 {
                first.clone()
            } else if zh() {
                format!("{first} 等 {} 个文件", self.files.len())
            } else {
                format!("{first} +{}", self.files.len() - 1)
            }
        } else {
            t("隔空投送文件", "AirDrop items").to_string()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AirDropReceiveProgress {
    pub id: String,
    pub peer_name: String,
    pub peer_model: String,
    pub done: u64,
    pub total: Option<u64>,
    pub folder: String,
    pub started_at: i64,
}

impl AirDropReceiveProgress {
    pub fn ratio(&self) -> f32 {
        match self.total {
            Some(t) if t > 0 => (self.done as f32 / t as f32).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirDropHistoryItem {
    pub id: String,
    pub timestamp: i64,
    #[serde(default)]
    pub direction: AirDropDir,
    pub peer_name: String,
    pub peer_model: String,
    pub files: Vec<String>,
    pub total_bytes: u64,
    pub ok: bool,
    pub detail: String,
}

impl AirDropHistoryItem {
    pub fn headline(&self) -> String {
        match self.files.as_slice() {
            [] => t("空传输", "Empty transfer").to_string(),
            [one] => file_name(one),
            [first, rest @ ..] => {
                let first = file_name(first);
                if zh() {
                    format!("{first} 等 {} 个文件", rest.len() + 1)
                } else {
                    format!("{first} +{}", rest.len())
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AirDropHistoryStore {
    pub items: Vec<AirDropHistoryItem>,
}

pub struct AirDropState {
    pub history_page: bool,
    pub phase: AirDropPhase,
    pub card_taken: bool,
    pub card_name: String,
    pub wired_online: bool,
    pub runtime_ready: bool,
    pub elevated: bool,
    pub apple_id_active: bool,
    pub daemon_connected: bool,
    pub resident: bool,
    pub resident_attempted: bool,
    pub receiving: bool,
    pub receive_dir: String,
    pub status_text: String,
    pub pending_files: Vec<String>,
    pub selected_peer: Option<String>,
    pub peers: Vec<AirDropPeer>,
    pub active: Option<AirDropTransfer>,
    pub offer: Option<AirDropOffer>,
    pub incoming: Option<AirDropReceiveProgress>,
    pub history: AirDropHistoryStore,
    pub flash_done: Option<(bool, AirDropDir, Instant)>,
    /// OLE starts reporting only after the pointer enters our input window.
    pub drag_image: Option<isize>,
    /// Monitor with a confirmed, supported OLE payload over AirDrop.
    pub drop_hover: Option<isize>,
    /// Monitor locked into Shift multi-drop batch collection on the glass orb.
    pub shift_batch: Option<isize>,
    /// First point on this screen, in DIPs. Do not chase each DragOver.
    pub drop_entry: (f32, f32),
    /// Incremented whenever the orb swallows a dropped batch (drives bounce & inward wave).
    pub absorb_seq: u64,
    /// Last drop point in screen-local DIPs for directional inward absorption.
    pub absorb_at: Option<(f32, f32)>,
    /// Brief visual swallow hold on normal single drop before handing off to the panel.
    pub absorb_until: Option<Instant>,
    next_seq: u64,
}

impl Default for AirDropState {
    fn default() -> Self {
        Self {
            phase: AirDropPhase::Idle,
            history_page: false,
            card_taken: false,
            card_name: "RTL8852CE".into(),
            wired_online: true,
            runtime_ready: installed(),
            elevated: false,
            apple_id_active: false,
            daemon_connected: false,
            resident: false,
            resident_attempted: false,
            receiving: false,
            receive_dir: default_receive_dir_str(),
            status_text: String::new(),
            pending_files: Vec::new(),
            selected_peer: None,
            peers: Vec::new(),
            active: None,
            offer: None,
            incoming: None,
            history: AirDropHistoryStore::default(),
            flash_done: None,
            drag_image: None,
            drop_hover: None,
            shift_batch: None,
            drop_entry: (0.0, 0.0),
            absorb_seq: 0,
            absorb_at: None,
            absorb_until: None,
            next_seq: 1,
        }
    }
}

impl AirDropState {
    /// One selection may arrive in several drops. Keep the user's order.
    pub fn queue_drop(&mut self, files: Vec<String>) -> bool {
        let mut known: std::collections::HashSet<_> = self.pending_files.iter().cloned().collect();
        self.pending_files.extend(files.into_iter().filter(|p| !p.is_empty() && known.insert(p.clone())));
        !self.pending_files.is_empty()
    }

    pub fn record_absorb(&mut self, at: Option<(f32, f32)>, hold_until: Option<Instant>) {
        self.absorb_seq += 1;
        self.absorb_at = at;
        self.absorb_until = hold_until;
    }

    pub fn next_tx_id(&mut self) -> String {
        let id = format!("tx-{}-{}", util::now(), self.next_seq);
        self.next_seq += 1;
        id
    }

    pub fn active_peer<'a>(&'a self, last_saved: &str) -> Option<&'a AirDropPeer> {
        // A new batch always asks, even when the previous peer is still here.
        if !self.pending_files.is_empty() {
            return None;
        }
        if let Some(sel) = &self.selected_peer {
            if let Some(p) = self.peers.iter().find(|p| p.matches(sel)) {
                return Some(p);
            }
        }
        if !last_saved.is_empty() {
            if let Some(p) = self.peers.iter().find(|p| p.matches(last_saved)) {
                return Some(p);
            }
        }
        None
    }

    pub fn push_history(&mut self, item: AirDropHistoryItem) {
        self.history.items.retain(|x| x.id != item.id);
        self.history.items.insert(0, item);
        if self.history.items.len() > HISTORY_LIMIT {
            self.history.items.truncate(HISTORY_LIMIT);
        }
    }

    pub fn clear_expired_flash(&mut self) -> bool {
        if let Some((_, _, at)) = self.flash_done {
            if Instant::now() >= at {
                self.flash_done = None;
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Debug)]
pub enum AirDropMsg {
    Hardware {
        card_name: String,
        wired_online: bool,
        runtime_ready: bool,
        elevated: bool,
        apple_id_active: bool,
    },
    DaemonOnline(bool),
    ReceiveDir(String),
    FolderChosen(String),
    FolderError,
    Resident {
        on: bool,
        active: bool,
        receive_dir: String,
        error: String,
    },
    Receiving {
        on: bool,
        reason: String,
    },
    PeerFound(AirDropPeer),
    PeerGone(String),
    SendProgress {
        id: String,
        state: String,
        done: u64,
        total: u64,
        reason: String,
        detail: String,
    },
    Asked(AirDropOffer),
    Answered {
        id: String,
        how: String,
    },
    IncomingProgress {
        id: String,
        done: u64,
        total: Option<u64>,
    },
    Stored {
        id: String,
        folder: String,
        names: Vec<String>,
    },
    Lost {
        id: String,
        reason: String,
    },
    Handback,
    Looking {
        on: bool,
        beacon: bool,
        why: String,
    },
    LinkUp(bool),
    StatusNote(String),
    Error(String),
}

enum Cmd {
    Probe,
    SetDest(String),
    SetResident {
        on: bool,
        scan: bool,
        receive: bool,
        release: bool,
    },
    Scan {
        resident: bool,
    },
    Send {
        id: String,
        peer: String,
        files: Vec<String>,
        auto_handback: bool,
        resident: bool,
    },
    Answer {
        id: String,
        accept: bool,
    },
    CancelReceive {
        id: String,
    },
    Cancel {
        id: String,
    },
    Handback,
    Quit,
}

#[derive(Clone)]
pub struct Client {
    tx: Sender<Cmd>,
}

impl Client {
    pub fn set_dest(&self, dir: String) {
        let _ = self.tx.send(Cmd::SetDest(dir));
    }
    pub fn probe(&self) {
        let _ = self.tx.send(Cmd::Probe);
    }
    pub fn set_resident(&self, on: bool, scan: bool, receive: bool, release: bool) {
        let _ = self.tx.send(Cmd::SetResident { on, scan, receive, release });
    }
    pub fn scan(&self, resident: bool) {
        let _ = self.tx.send(Cmd::Scan { resident });
    }
    pub fn send(&self, id: String, peer: String, files: Vec<String>, auto_handback: bool, resident: bool) {
        let _ = self.tx.send(Cmd::Send { id, peer, files, auto_handback, resident });
    }
    pub fn answer(&self, id: String, accept: bool) {
        let _ = self.tx.send(Cmd::Answer { id, accept });
    }
    pub fn cancel_receive(&self, id: String) {
        let _ = self.tx.send(Cmd::CancelReceive { id });
    }
    pub fn cancel(&self, id: String) {
        let _ = self.tx.send(Cmd::Cancel { id });
    }
    pub fn handback(&self) {
        let _ = self.tx.send(Cmd::Handback);
    }
    pub fn quit(&self) {
        let _ = self.tx.send(Cmd::Quit);
    }
}

const INSTALLED: &str = r"C:\Program Files\SmoothAirDrop\airdrop-send.exe";

pub fn installed() -> bool {
    Path::new(INSTALLED).is_file()
}

struct Daemon {
    child: Child,
    stdin: ChildStdin,
}

impl Daemon {
    fn write_json(&mut self, line: &Value) -> std::io::Result<()> {
        writeln!(self.stdin, "{line}")?;
        self.stdin.flush()
    }
}

pub fn start(link: Link) -> Client {
    let (tx, rx) = channel::<Cmd>();
    util::thread("airdrop", move || worker(rx, link));
    Client { tx }
}

fn worker(rx: Receiver<Cmd>, link: Link) {
    let mut daemon: Option<Daemon> = None;
    let mut destination = String::new();
    while let Ok(cmd) = rx.recv() {
        if daemon.as_mut().is_some_and(|d| d.child.try_wait().ok().flatten().is_some()) {
            daemon = None;
        }
        let starts = matches!(cmd, Cmd::SetResident { on: true, .. } | Cmd::Scan { .. } | Cmd::Send { .. });
        if starts && daemon.is_none() {
            match spawn_daemon(&link, &destination) {
                Ok(d) => {
                    daemon = Some(d);
                    link.send(Msg::AirDrop(AirDropMsg::DaemonOnline(true)));
                }
                Err(e) => {
                    link.send(Msg::AirDrop(AirDropMsg::Error(e)));
                    continue;
                }
            }
        }
        let payload = match cmd {
            Cmd::Quit => {
                if let Some(mut d) = daemon.take() {
                    let _ = d.write_json(&serde_json::json!({"do":"quit"}));
                    // EOF also ends the lease if Smooth exits during cleanup.
                }
                break;
            }
            Cmd::Probe => {
                if let Some((hw, _)) = run_status_probe() {
                    link.send(Msg::AirDrop(hw));
                }
                continue;
            }
            Cmd::SetDest(dir) => {
                destination = dir;
                serde_json::json!({"do":"set_dest","dir":destination})
            }
            Cmd::SetResident { on, scan, receive, release } =>
                serde_json::json!({"do":"resident","on":on,"scan":scan,"receive":receive,"release":release}),
            Cmd::Scan { resident } => serde_json::json!({"do":"scan","resident":resident}),
            Cmd::Send { id, peer, files, auto_handback, resident } =>
                serde_json::json!({"do":"send","id":id,"peer":peer,"files":files,"autoHandback":auto_handback,"resident":resident}),
            Cmd::Answer { id, accept } => serde_json::json!({"do":"answer","id":id,"accept":accept}),
            Cmd::CancelReceive { id } => serde_json::json!({"do":"cancel_receive","id":id}),
            Cmd::Cancel { id } => serde_json::json!({"do":"cancel","id":id}),
            Cmd::Handback => serde_json::json!({"do":"handback"}),
        };
        if let Some(d) = daemon.as_mut() {
            if let Err(e) = d.write_json(&payload) {
                daemon = None;
                link.send(Msg::AirDrop(AirDropMsg::DaemonOnline(false)));
                link.send(Msg::AirDrop(AirDropMsg::Error(e.to_string())));
            }
        } else if matches!(payload["do"].as_str(), Some("handback" | "resident")) {
            link.send(Msg::AirDrop(AirDropMsg::Handback));
        }
    }
}

fn spawn_daemon(link: &Link, destination: &str) -> Result<Daemon, String> {
    if !installed() {
        return Err(t("请先安装隔空投送服务", "Install the AirDrop service first").into());
    }
    let mut child = Command::new(INSTALLED)
        .arg("daemon")
        .current_dir(Path::new(INSTALLED).parent().unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn().map_err(|e| e.to_string())?;
    let stdin = child.stdin.take().ok_or("daemon stdin")?;
    let stdout = child.stdout.take().ok_or("daemon stdout")?;
    let link = link.clone();
    util::thread("airdrop-read", move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                dispatch_event(v["event"].as_str().unwrap_or(""), &v, &link);
            }
        }
        link.send(Msg::AirDrop(AirDropMsg::DaemonOnline(false)));
    });
    let mut d = Daemon { child, stdin };
    if !destination.is_empty() {
        d.write_json(&serde_json::json!({"do":"set_dest","dir":destination})).map_err(|e| e.to_string())?;
    }
    Ok(d)
}

// The shell worker pool uses MTA. The native folder picker needs its own STA.
pub fn choose_folder(link: Link, current: String) {
    use windows::core::{HSTRING, HRESULT};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    let _ = std::thread::Builder::new().name("airdrop-folder".into()).spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            link.send(Msg::AirDrop(AirDropMsg::FolderError));
            return;
        }
        let pick = || -> windows::core::Result<String> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)?;
            dialog.SetTitle(&HSTRING::from(t("接收文件夹", "Receive folder")))?;
            if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(current), None) {
                let _ = dialog.SetFolder(&folder);
            }
            dialog.Show(None)?;
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(path?)
        };
        let result = pick();
        CoUninitialize();
        match result {
            Ok(dir) if writable_folder(Path::new(&dir)) => link.send(Msg::AirDrop(AirDropMsg::FolderChosen(dir))),
            Err(err) if err.code() == HRESULT::from_win32(1223) => {}
            _ => link.send(Msg::AirDrop(AirDropMsg::FolderError)),
        }
    });
}

fn writable_folder(dir: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    if !dir.is_absolute() || !dir.is_dir() { return false; }
    let probe = dir.join(format!(".smooth-{}-{}.tmp", std::process::id(), util::now()));
    std::fs::OpenOptions::new().write(true).create_new(true)
        .custom_flags(0x0400_0000) // FILE_FLAG_DELETE_ON_CLOSE
        .open(probe).is_ok()
}

fn run_status_probe() -> Option<(AirDropMsg, bool)> {
    if !installed() { return None; }
    let mut cmd = Command::new(INSTALLED);
    cmd.arg("status").arg("--json").creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    let (msg, elev) = parse_hardware_json(&v);
    Some((msg, elev))
}

fn parse_hardware_json(v: &Value) -> (AirDropMsg, bool) {
    let hw = &v["hardware"];
    let apple = &v["appleId"];
    let elevated = hw["elevated"].as_bool().unwrap_or(false);
    let wired_online = hw["wired_ethernet_up"].as_bool().unwrap_or(false);
    let runtime_ready = hw["runtime_ready"].as_bool().unwrap_or(false);
    let card_name = hw["card_family"].as_str().unwrap_or("RTL8852CE").to_string();
    let apple_id_active = apple["signedIn"].as_bool().unwrap_or(false)
        || apple["configured"].as_bool().unwrap_or(false);
    (
        AirDropMsg::Hardware {
            card_name,
            wired_online,
            runtime_ready,
            elevated,
            apple_id_active,
        },
        elevated,
    )
}

fn dispatch_event(ev: &str, v: &Value, link: &Link) {
    if let Some(msg) = parse_event(ev, v) {
        link.send(Msg::AirDrop(msg));
    }
    if matches!(ev, "ready" | "status") {
        if let Some(dir) = v["receiveDir"].as_str().filter(|s| !s.is_empty()) {
            link.send(Msg::AirDrop(AirDropMsg::ReceiveDir(dir.to_string())));
        }
    }
}

fn parse_event(ev: &str, v: &Value) -> Option<AirDropMsg> {
    let msg = match ev {
        "ready" | "status" => parse_hardware_json(v).0,
        "resident" => AirDropMsg::Resident {
            on: v["on"].as_bool().unwrap_or(false),
            active: v["active"].as_bool().unwrap_or(false),
            receive_dir: v["receiveDir"].as_str().unwrap_or("").to_string(),
            error: v["error"].as_str().unwrap_or("").to_string(),
        },
        "receiving" => AirDropMsg::Receiving {
            on: v["on"].as_bool().unwrap_or(false),
            reason: v["reason"].as_str().unwrap_or("").to_string(),
        },
        "peer" => AirDropMsg::PeerFound(AirDropPeer {
            id: v["id"].as_str().unwrap_or("").to_string(),
            target_id: v["targetId"].as_str().unwrap_or("").to_string(),
            name: v["name"].as_str().unwrap_or("Apple Device").to_string(),
            model: v["model"].as_str().unwrap_or("Apple").to_string(),
            address: v["address"].as_str().unwrap_or("").to_string(),
            last_seen: util::now(),
        }),
        "peer_gone" => AirDropMsg::PeerGone(v["id"].as_str().unwrap_or("").to_string()),
        "send" => AirDropMsg::SendProgress {
            id: v["id"].as_str().unwrap_or("tx-1").to_string(),
            state: v["state"].as_str().unwrap_or("").to_string(),
            done: v["done"].as_u64().unwrap_or(0),
            total: v["total"].as_u64().unwrap_or(0),
            reason: v["reason"].as_str().unwrap_or("").to_string(),
            detail: v["detail"].as_str().unwrap_or("").to_string(),
        },
        "asked" => {
            let files = v["files"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|f| {
                            (
                                f["name"].as_str().unwrap_or("file").to_string(),
                                f["size"].as_u64(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let urls = v["urls"]
                .as_array()
                .map(|a| a.iter().filter_map(|u| u.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            AirDropMsg::Asked(AirDropOffer {
                id: v["id"].as_str().unwrap_or("r1").to_string(),
                sender: v["sender"].as_str().unwrap_or("Apple Device").to_string(),
                model: v["model"].as_str().unwrap_or("Apple").to_string(),
                files,
                total: v["total"].as_u64(),
                links: v["links"].as_u64().unwrap_or(0) as usize,
                urls,
                waits: v["waits"].as_bool().unwrap_or(true),
                address: v["address"].as_str().unwrap_or("").to_string(),
            })
        }
        "answered" => AirDropMsg::Answered {
            id: v["id"].as_str().unwrap_or("").to_string(),
            how: v["how"].as_str().unwrap_or("").to_string(),
        },
        "incoming" => AirDropMsg::IncomingProgress {
            id: v["id"].as_str().unwrap_or("").to_string(),
            done: v["done"].as_u64().unwrap_or(0),
            total: v["total"].as_u64(),
        },
        "stored" => AirDropMsg::Stored {
            id: v["id"].as_str().unwrap_or("").to_string(),
            folder: v["folder"].as_str().unwrap_or("").to_string(),
            names: v["names"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
        },
        "lost" => AirDropMsg::Lost {
            id: v["id"].as_str().unwrap_or("").to_string(),
            reason: v["reason"].as_str().unwrap_or("").to_string(),
        },
        "dest_error" => AirDropMsg::FolderError,
        "dest" => AirDropMsg::ReceiveDir(v["dir"].as_str()?.to_string()),
        "handback" if v["ok"] == false => AirDropMsg::Error(t("Wi-Fi 恢复失败，请检查服务日志", "Wi-Fi restore failed. Check service log").into()),
        "handback" => AirDropMsg::Handback,
        "looking" => AirDropMsg::Looking {
            on: v["on"].as_bool().unwrap_or(false),
            beacon: v["beacon"].as_bool().unwrap_or(false),
            why: v["why"].as_str().unwrap_or("").to_string(),
        },
        "link" => AirDropMsg::LinkUp(v["up"].as_bool().unwrap_or(false)),
        "warn" => AirDropMsg::StatusNote(v["detail"].as_str().unwrap_or("").to_string()),
        "error" | "fatal" => AirDropMsg::Error(v["detail"].as_str().unwrap_or("AirDrop error").to_string()),
        _ => return None,
    };
    Some(msg)
}

pub fn default_receive_dir_str() -> String {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Downloads").join("AirDrop").to_string_lossy().into_owned()
}

pub fn total_bytes(files: &[String]) -> u64 {
    files.iter().filter_map(|p| std::fs::metadata(p).ok().map(|m| m.len())).sum()
}

pub fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// Write raw dropped image blobs to temp files so they can be transferred over AirDrop.
pub fn stage_pictures_to_temp(blobs: &[Vec<u8>]) -> Vec<String> {
    if blobs.is_empty() {
        return Vec::new();
    }
    let dir = std::env::temp_dir().join("smooth-airdrop");
    let _ = std::fs::create_dir_all(&dir);
    let stamp = util::local_now();
    blobs
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let ext = if b.starts_with(b"\x89PNG") {
                "png"
            } else if b.starts_with(b"\xFF\xD8\xFF") {
                "jpg"
            } else if b.starts_with(b"GIF8") {
                "gif"
            } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
                "webp"
            } else {
                "png"
            };
            let p = dir.join(format!("drop-{stamp}-{i}.{ext}"));
            std::fs::write(&p, b).ok()?;
            Some(p.to_string_lossy().into_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn airdrop_drops_accumulate_in_order_without_choosing_or_sending() {
        let mut st = AirDropState::default();
        assert!(!st.queue_drop(vec![String::new()]));
        assert!(st.queue_drop(vec!["one.jpg".into()]));
        assert!(st.queue_drop(vec!["one.jpg".into(), "two.mp4".into(), "two.mp4".into()]));
        assert_eq!(st.pending_files, ["one.jpg", "two.mp4"]);
        assert!(st.selected_peer.is_none() && st.active.is_none());

        st.shift_batch = Some(1);
        st.drop_hover = Some(1);
        st.record_absorb(Some((120.0, 240.0)), Some(Instant::now() + Duration::from_millis(240)));
        assert_eq!(st.absorb_seq, 1);
        assert_eq!(st.absorb_at, Some((120.0, 240.0)));
        assert!(st.absorb_until.is_some());
    }

    #[test]
    fn peer_matching_and_history_cap_work() {
        let mut st = AirDropState::default();
        for i in 0..55 {
            st.push_history(AirDropHistoryItem {
                id: format!("tx-{i}"),
                timestamp: i as i64,
                direction: AirDropDir::Send,
                peer_name: "iPhone".into(),
                peer_model: "iPhone16,1".into(),
                files: vec![format!(r"C:\tmp\f{i}.png")],
                total_bytes: 1024,
                ok: true,
                detail: String::new(),
            });
        }
        assert_eq!(st.history.items.len(), HISTORY_LIMIT);
        assert_eq!(st.history.items[0].id, "tx-54");

        let peer = AirDropPeer {
            id: "abc123".into(),
            target_id: "airdrop:abc123".into(),
            name: "My iPhone".into(),
            model: "iPhone".into(),
            address: "fe80::1".into(),
            last_seen: 1,
        };
        assert!(peer.matches("airdrop:abc123"));
        assert!(peer.matches("abc123"));
        assert!(peer.matches("my iphone"));
        assert!(!peer.matches("ipad"));
    }

    #[test]
    fn receive_folder_roundtrips_and_needs_a_writable_directory() {
        use smooth_core::config::AirDropCfg;
        let old: AirDropCfg = serde_json::from_str(r#"{"resident":false}"#).unwrap();
        assert!(old.receive_dir.is_empty() && !old.resident);
        let cfg = AirDropCfg { receive_dir: r"C:\Example\文件\Air Drop".into(), ..old };
        let stored = serde_json::to_string(&cfg).unwrap();
        assert_eq!(serde_json::from_str::<AirDropCfg>(&stored).unwrap().receive_dir, cfg.receive_dir);
        assert!(writable_folder(&std::env::temp_dir()));
        assert!(!writable_folder(Path::new("relative")));
        assert!(matches!(parse_event("dest_error", &Value::Null), Some(AirDropMsg::FolderError)));
        assert!(matches!(parse_event("handback", &serde_json::json!({"ok":false})), Some(AirDropMsg::Error(_))));
    }

    #[test]
    fn parses_resident_and_receive_daemon_events() {
        let asked = serde_json::json!({
            "event": "asked",
            "id": "r1",
            "sender": "Alice iPhone",
            "model": "iPhone16,1",
            "files": [{"name": "IMG_1.JPG", "size": 4096}],
            "total": 4096,
            "links": 0,
            "urls": [],
            "waits": true,
            "address": "fe80::1"
        });
        match parse_event("asked", &asked) {
            Some(AirDropMsg::Asked(o)) => {
                assert_eq!(o.id, "r1");
                assert_eq!(o.sender, "Alice iPhone");
                assert_eq!(o.headline(), "IMG_1.JPG");
            }
            other => panic!("unexpected: {other:?}"),
        }

        let stored = serde_json::json!({
            "event": "stored",
            "id": "r1",
            "folder": r"C:\Example\Downloads\AirDrop",
            "names": ["IMG_1.JPG"]
        });
        match parse_event("stored", &stored) {
            Some(AirDropMsg::Stored { id, folder, names }) => {
                assert_eq!(id, "r1");
                assert_eq!(names, vec!["IMG_1.JPG"]);
                assert!(folder.ends_with("AirDrop"));
            }
            other => panic!("unexpected: {other:?}"),
        }

        let res = serde_json::json!({
            "event": "resident",
            "on": true,
            "active": true,
            "receiveDir": r"C:\Example\Downloads\AirDrop"
        });
        match parse_event("resident", &res) {
            Some(AirDropMsg::Resident { on, active, .. }) => assert!(on && active),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
