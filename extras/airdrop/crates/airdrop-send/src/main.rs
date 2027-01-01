// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! AirDrop CLI, duplex daemon and the isolated Windows radio service.
#![cfg_attr(not(test), windows_subsystem = "windows")]

use airdrop_proto::{default_receive_dir, identity, sender, AirDropSender};
use airdrop_radio::runtime::RuntimeAssets;
use airdrop_radio::session::{recover_if_needed, RadioSession};
use serde_json::{json, Map, Value};
mod broker;
use std::io::{BufRead, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static LOG_FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn init_logger(verbose: bool) {
    let dir = if std::env::args().nth(1).as_deref() == Some("radio-service") {
        PathBuf::from(broker::ROOT)
    } else if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("nekodrop")
    } else {return};
    {
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join("airdrop-send.log");
        if std::fs::metadata(&log_path).is_ok_and(|m| m.len() > 8 * 1024 * 1024) {
            let _ = std::fs::rename(&log_path, dir.join("airdrop-send.previous.log"));
        }
        if let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
        {
            *LOG_FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
        }
    }
    struct Logger;
    static LOGGER: Logger = Logger;
    impl log::Log for Logger {
        fn enabled(&self, meta: &log::Metadata) -> bool {
            meta.level() <= log::max_level()
        }
        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                let line = format!("[{}] {}", record.level(), record.args());
                eprintln!("{line}");
                if let Some(f) = LOG_FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    let _ = writeln!(f, "{line}");
                    let _ = f.flush();
                }
            }
        }
        fn flush(&self) {
            if let Some(f) = LOG_FILE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                let _ = f.flush();
            }
        }
    }
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(if verbose {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    });
}

fn print_help() {
    println!(
        "\
airdrop-send - 精简版 Rust AirDrop 发送端（支持多款 Intel / Realtek / MediaTek / Qualcomm / USB 无线网卡）

用法:
  airdrop-send status [--json] [--runtime-dir DIR]
      查看网卡状态、有线/Wi-Fi 网络影响、Apple ID 身份与运行时文件
  airdrop-send recover
      如上次异常中断导致网卡停留在代理驱动，立即归还 Windows 原厂驱动
  airdrop-send scan [--timeout 20] [--runtime-dir DIR]
      按需接管无线网卡扫描附近的 iPhone / iPad，完成后立即归还网卡
  airdrop-send send <文件1> [文件2 ...] [--to 设备名/ID] [--timeout 45] [--runtime-dir DIR]
      验证文件后按需接管网卡，发送到 iPhone / iPad，完成瞬间自动归还网卡
  airdrop-send daemon [--runtime-dir DIR] [--connect HOST:PORT --token HEX]
      胶囊常驻模式：通过 stdin/stdout 或本地回环套接字与外部界面（如 Smooth）交互
  airdrop-send radio-service
      仅限 Windows 服务控制管理器启动。由普通用户模式 daemon 请求无线链路。

选项:
  -v, --verbose        输出详细调试日志到 stderr"
    );
}

#[tokio::main]
async fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.as_slice() == ["radio-service"] {
        return broker::dispatch();
    }
    // Only interactive CLI modes may attach to an existing terminal. Never
    // allocate a console in the daemon, service or redirected JSON probe.
    if raw.first().is_none_or(|arg| arg != "daemon") && !raw.iter().any(|arg| arg == "--json") {
        unsafe {
            use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let mut verbose = false;
    let mut runtime_dir: Option<PathBuf> = None;
    let mut pos: Vec<String> = Vec::new();
    let mut to: Option<String> = None;
    let mut timeout_secs: u64 = 30;
    let mut json_out = false;
    let mut connect: Option<String> = None;
    let mut token: Option<String> = None;

    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "-h" | "--help" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "-v" | "--verbose" => verbose = true,
            "--json" => json_out = true,
            "--runtime-dir" => {
                i += 1;
                let Some(v) = raw.get(i) else {
                    eprintln!("--runtime-dir requires a path");
                    return ExitCode::from(2);
                };
                runtime_dir = Some(PathBuf::from(v));
            }
            "--to" => {
                i += 1;
                let Some(v) = raw.get(i) else {
                    eprintln!("--to requires a receiver name or id");
                    return ExitCode::from(2);
                };
                to = Some(v.clone());
            }
            "--timeout" => {
                i += 1;
                let Some(v) = raw.get(i) else {
                    eprintln!("--timeout requires seconds");
                    return ExitCode::from(2);
                };
                match v.parse::<u64>() {
                    Ok(n) if n > 0 => timeout_secs = n,
                    _ => {
                        eprintln!("invalid --timeout: {v}");
                        return ExitCode::from(2);
                    }
                }
            }
            "--token" => {
                i += 1;
                let Some(v) = raw.get(i) else {
                    eprintln!("--token requires a value");
                    return ExitCode::from(2);
                };
                token = Some(v.clone());
            }
            "--connect" => {
                i += 1;
                let Some(v) = raw.get(i) else {
                    eprintln!("--connect requires host:port");
                    return ExitCode::from(2);
                };
                connect = Some(v.clone());
            }
            other => pos.push(other.to_string()),
        }
        i += 1;
    }

    if pos.first().is_some_and(|p| p != "status") { init_logger(verbose); }

    let Some(cmd) = pos.first().map(String::as_str) else {
        print_help();
        return ExitCode::SUCCESS;
    };

    match cmd {
        "status" => cmd_status(runtime_dir.as_deref(), json_out),
        "recover" => cmd_recover(),
        "scan" => cmd_scan(runtime_dir.as_deref(), Duration::from_secs(timeout_secs)).await,
        "send" => {
            let files = pos[1..].to_vec();
            if files.is_empty() {
                eprintln!("请指定要发送的文件路径，例如: airdrop-send send C:\\test.jpg --to iPhone");
                return ExitCode::from(2);
            }
            cmd_send(
                runtime_dir.as_deref(),
                files,
                to,
                Duration::from_secs(timeout_secs),
            )
            .await
        }
        "daemon" => cmd_daemon(runtime_dir.as_deref(), connect.as_deref(), token.as_deref()).await,
        other => {
            eprintln!("未知子命令: {other}");
            print_help();
            ExitCode::from(2)
        }
    }
}

fn cmd_status(runtime_dir: Option<&std::path::Path>, json_out: bool) -> ExitCode {
    let hw = airdrop_radio::inspect_status(runtime_dir);
    let apple_id = identity::apple_status();
    if json_out {
        println!(
            "{}",
            json!({
                "hardware": hw,
                "appleId": apple_id,
            })
        );
        return ExitCode::SUCCESS;
    }
    println!("=== NekoDrop Send-Only 状态 ===");
    println!("管理员权限       : {}", if hw.elevated { "是" } else { "否 (接管驱动需要管理员权限)" });
    println!(
        "无线网卡         : {}",
        hw.card_family
            .as_deref()
            .unwrap_or("未检测到支持的 Realtek PCIe 网卡")
    );
    if let Some(id) = &hw.card_instance_id {
        println!("设备实例         : {id}");
    }
    println!(
        "当前驱动         : {} ({})",
        hw.card_service.as_deref().unwrap_or("-"),
        if hw.card_bound_to_proxy {
            "代理驱动 (AirDrop 占用中)"
        } else {
            "Windows 原厂驱动"
        }
    );
    println!("有线以太网       : {}", if hw.wired_ethernet_up { "在线 (发送不影响上网)" } else { "未连接" });
    println!(
        "当前 Wi-Fi       : {}",
        hw.current_wifi_profile.as_deref().unwrap_or("未连接")
    );
    println!("地区 / AWDL 信道 : {} / ch {} (80 MHz)", hw.country, hw.preferred_channel);
    println!("Apple ID 身份    : {}", apple_id.as_deref().unwrap_or("未配置 (将使用“所有人”匿名发送)"));
    println!(
        "底层运行时       : {}",
        if hw.runtime_ready {
            "就绪"
        } else {
            hw.runtime_error.as_deref().unwrap_or("缺失")
        }
    );
    println!("网络影响说明     : {}", hw.network_impact_note);
    ExitCode::SUCCESS
}

fn cmd_recover() -> ExitCode {
    match recover_if_needed() {
        Ok(true) => {
            println!("已将无线网卡归还给 Windows 原厂驱动并恢复连接。");
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("无线网卡当前已在 Windows 原厂驱动上，无需恢复。");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("恢复失败: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn cmd_scan(runtime_dir: Option<&std::path::Path>, timeout: Duration) -> ExitCode {
    let assets = match RuntimeAssets::discover(runtime_dir) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = recover_if_needed() {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    let mut radio = match RadioSession::acquire(&assets).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("启动无线会话失败: {e}");
            return ExitCode::FAILURE;
        }
    };
    let sender = match AirDropSender::start(None, None, false) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("初始化 AirDrop 协议失败: {e}");
            radio.release().await;
            return ExitCode::FAILURE;
        }
    };

    let mut rx = sender.subscribe();
    sender.set_looking(true).await;
    println!("正在搜索附近的 iPhone / iPad（最多等待 {}s，按 Ctrl+C 取消并自动恢复网络）...", timeout.as_secs());

    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);

    loop {
        tokio::select! {
            _ = &mut deadline => break,
            _ = &mut ctrl_c => {
                println!("\n收到中断信号，正在归还网卡...");
                break;
            }
            ev = rx.recv() => {
                if let Ok(v) = ev {
                    if v.get("event").and_then(Value::as_str) == Some("peer") {
                        println!(
                            "发现设备: {} ({})  id={}  targetId={}",
                            v["name"].as_str().unwrap_or("?"),
                            v["model"].as_str().unwrap_or("Apple"),
                            v["id"].as_str().unwrap_or("?"),
                            v["targetId"].as_str().unwrap_or("?")
                        );
                    }
                }
            }
        }
    }

    let peers = sender.peers().await;
    println!("扫描结束，共发现 {} 台可用设备。", peers.len());
    sender.shutdown().await;
    radio.release().await;
    ExitCode::SUCCESS
}

async fn cmd_send(
    runtime_dir: Option<&std::path::Path>,
    files: Vec<String>,
    to: Option<String>,
    discover_timeout: Duration,
) -> ExitCode {
    if let Err((code, msg)) = sender::outgoing(&files) {
        eprintln!("文件校验失败 ({code}): {msg}");
        return ExitCode::from(2);
    }
    let assets = match RuntimeAssets::discover(runtime_dir) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = recover_if_needed() {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }

    let mut radio = match RadioSession::acquire(&assets).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("接管无线网卡失败: {e}");
            return ExitCode::FAILURE;
        }
    };
    let sender = match AirDropSender::start(None, None, false) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("初始化 AirDrop 发送端失败: {e}");
            radio.release().await;
            return ExitCode::FAILURE;
        }
    };

    let mut rx = sender.subscribe();
    sender.set_looking(true).await;

    println!(
        "正在查找目标设备{}（请确保 iPhone/iPad 隔空投送开启“对所有人开放 10 分钟”）...",
        to.as_deref()
            .map(|s| format!(" \"{s}\""))
            .unwrap_or_default()
    );

    let find_deadline = Instant::now() + discover_timeout;
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);

    let chosen_peer = loop {
        let peers = sender.peers().await;
        if let Some(ref wanted) = to {
            let needle = wanted.to_ascii_lowercase();
            if let Some(p) = peers.iter().find(|p| {
                p.target_id == *wanted
                    || p.id == *wanted
                    || p.name.to_ascii_lowercase().contains(&needle)
            }) {
                break Some(p.clone());
            }
        } else if peers.len() == 1 {
            break Some(peers[0].clone());
        } else if peers.len() > 1 {
            println!("发现多台设备，请使用 --to 指定目标:");
            for p in &peers {
                println!("  - {} ({}) id={}", p.name, p.model.as_deref().unwrap_or("Apple"), p.id);
            }
            break None;
        }

        let left = find_deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            eprintln!("超时未发现匹配的 iPhone / iPad。");
            break None;
        }
        tokio::select! {
            _ = &mut ctrl_c => {
                println!("\n已取消，正在归还无线网卡...");
                break None;
            }
            _ = tokio::time::sleep(left.min(Duration::from_millis(300))) => {}
            _ = rx.recv() => {}
        }
    };

    let mut exit_code = ExitCode::FAILURE;
    if let Some(peer) = chosen_peer {
        println!(
            "已锁定目标: {} ({})，正在发起隔空投送请求...",
            peer.name,
            peer.model.as_deref().unwrap_or("Apple")
        );
        let tx_id = "send-1".to_string();
        sender.send_files(tx_id.clone(), peer.target_id, files).await;

        loop {
            tokio::select! {
                _ = &mut ctrl_c => {
                    println!("\n正在取消传输并归还网卡...");
                    sender.cancel(&tx_id);
                    break;
                }
                ev = rx.recv() => {
                    let Ok(v) = ev else { break };
                    if v.get("event").and_then(Value::as_str) != Some("send") { continue; }
                    if v.get("id").and_then(Value::as_str) != Some(tx_id.as_str()) { continue; }
                    let state = v.get("state").and_then(Value::as_str).unwrap_or("");
                    match state {
                        "asking" => println!("等待对方在 iPhone / iPad 上点击“接受”..."),
                        "sending" => {
                            let done = v["done"].as_u64().unwrap_or(0);
                            let total = v["total"].as_u64().unwrap_or(1).max(1);
                            let pct = (done as f64 / total as f64) * 100.0;
                            print!("\r传输进度: {pct:5.1}% ({done}/{total} bytes)");
                            let _ = std::io::Write::flush(&mut std::io::stdout());
                        }
                        "finishing" => println!("\n数据已发送完毕，等待对方确认落盘..."),
                        "sent" => {
                            println!("发送成功!");
                            exit_code = ExitCode::SUCCESS;
                            break;
                        }
                        "declined" => {
                            eprintln!("\n对方拒绝了接收请求。");
                            break;
                        }
                        "refused" => {
                            eprintln!("\n对方拒绝了文件上传。");
                            break;
                        }
                        "cancelled" => {
                            eprintln!("\n传输已取消。");
                            break;
                        }
                        "failed" => {
                            let reason = v["reason"].as_str().unwrap_or("unknown");
                            let detail = v["detail"].as_str().unwrap_or("");
                            eprintln!("\n发送失败 ({reason}): {detail}");
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    sender.shutdown().await;
    radio.release().await;
    println!("无线网卡已归还 Windows，网络已恢复。");
    exit_code
}

struct ActiveSession {
    radio: broker::Lease,
    sender: AirDropSender,
}

#[derive(Clone)]
struct EventSink(Option<Arc<Mutex<TcpStream>>>);

impl EventSink {
    fn emit(&self, v: &Value) {
        let line = v.to_string();
        if let Some(stream) = &self.0 {
            if let Ok(mut w) = stream.lock() {
                let _ = writeln!(w, "{line}");
                let _ = w.flush();
            }
        } else {
            let _ = writeln!(std::io::stdout().lock(), "{line}");
        }
    }
}

async fn cmd_daemon(
    runtime_dir: Option<&std::path::Path>,
    connect: Option<&str>,
    token: Option<&str>,
) -> ExitCode {
    let (sink, reader_stream): (EventSink, Option<TcpStream>) = if let Some(addr) = connect {
        match TcpStream::connect(addr) {
            Ok(mut s) => {
                let _ = s.set_nodelay(true);
                if let Some(tok) = token {
                    let _ = writeln!(s, "{}", json!({"event": "auth", "token": tok}));
                    let _ = s.flush();
                }
                let rx_stream = match s.try_clone() {
                    Ok(c) => Some(c),
                    Err(e) => {
                        eprintln!("clone socket failed: {e}");
                        return ExitCode::FAILURE;
                    }
                };
                (EventSink(Some(Arc::new(Mutex::new(s)))), rx_stream)
            }
            Err(e) => {
                eprintln!("connect {addr} failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        (EventSink(None), None)
    };

    let assets = match RuntimeAssets::discover(runtime_dir) {
        Ok(a) => a,
        Err(e) => {
            sink.emit(&json!({"event": "fatal", "detail": e}));
            return ExitCode::FAILURE;
        }
    };
    if airdrop_radio::card::is_elevated() {
        if let Err(e) = recover_if_needed() {
            sink.emit(&json!({"event": "warn", "detail": e}));
        }
    }

    run_daemon_session(runtime_dir, &assets, &sink, reader_stream).await;
    ExitCode::SUCCESS
}

async fn run_daemon_session(
    runtime_dir: Option<&Path>,
    assets: &RuntimeAssets,
    sink: &EventSink,
    reader_stream: Option<TcpStream>,
) {
    let mut receive_dir = default_receive_dir();
    let receive_ask = true;
    let mut destination_ready = true;
    sink.emit(&json!({
        "event": "ready",
        "protocol": 1,
        "mode": "duplex-capsule",
        "receiveDir": receive_dir.to_string_lossy(),
        "hardware": airdrop_radio::inspect_status(runtime_dir),
        "appleId": identity::apple_status(),
    }));

    let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<String>(64);
    std::thread::Builder::new()
        .name("daemon-input".into())
        .spawn(move || {
            if let Some(stream) = reader_stream {
                let reader = std::io::BufReader::new(stream);
                for line in reader.lines() {
                    match line {
                        Ok(l) => {
                            if line_tx.blocking_send(l).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            } else {
                let stdin = std::io::stdin();
                for line in stdin.lock().lines() {
                    match line {
                        Ok(l) => {
                            if line_tx.blocking_send(l).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
        })
        .expect("spawn daemon input");

    let mut active: Option<ActiveSession> = None;
    let mut forward_task: Option<tokio::task::JoinHandle<()>> = None;
    let (handback_tx, mut handback_rx) = tokio::sync::mpsc::channel::<()>(8);
    let mut auto_handback_on_terminal = false;
    let resident = Arc::new(AtomicBool::new(false));

    loop {
        tokio::select! {
            Some(()) = handback_rx.recv() => {
                if auto_handback_on_terminal && !resident.load(Ordering::Acquire) {
                    if let Some(t) = forward_task.take() { t.abort(); }
                    if let Some(mut act) = active.take() {
                        act.sender.shutdown().await;
                        let restored = act.radio.release().await;
                        sink.emit(&json!({"event": "handback", "ok": restored}));
                    }
                    auto_handback_on_terminal = false;
                }
            }
            maybe_line = line_rx.recv() => {
                let Some(line) = maybe_line else { break };
                let trimmed = line.trim();
                if trimmed.is_empty() { continue; }
                let cmd: Map<String, Value> = match serde_json::from_str::<Value>(trimmed) {
                    Ok(Value::Object(m)) => m,
                    _ => {
                        sink.emit(&json!({"event": "error", "detail": "command must be a JSON object"}));
                        continue;
                    }
                };
                let action = cmd.get("do").and_then(Value::as_str).unwrap_or("");
                match action {
                    "quit" => break,
                    "status" => {
                        sink.emit(&json!({
                            "event": "status",
                            "active": active.is_some(),
                            "resident": resident.load(Ordering::Acquire),
                            "receiveDir": receive_dir.to_string_lossy(),
                            "hardware": airdrop_radio::inspect_status(runtime_dir),
                            "appleId": identity::apple_status(),
                        }));
                    }
                    "resident" => {
                        let on = cmd.get("on").and_then(Value::as_bool).unwrap_or(true);
                        let scan = cmd.get("scan").and_then(Value::as_bool).unwrap_or(false);
                        let receive_on = cmd.get("receive").and_then(Value::as_bool).unwrap_or(true);
                        let release_on_off = cmd.get("release").and_then(Value::as_bool).unwrap_or(false);
                        resident.store(on, Ordering::Release);
                        if on {
                            auto_handback_on_terminal = false;
                            if active.is_none() {
                                sink.emit(&json!({"event": "warn", "detail": "正在开启常驻接管，绑定无线隔空投送链路…"}));
                                match ensure_active(
                                    &assets,
                                    &handback_tx,
                                    &sink,
                                    &resident,
                                    destination_ready.then(|| receive_dir.clone()),
                                    receive_ask,
                                    scan,
                                ).await {
                                    Ok((act, task)) => {
                                        active = Some(act);
                                        forward_task = Some(task);
                                    }
                                    Err(e) => {
                                        resident.store(false, Ordering::Release);
                                        log::error!("ensure_active failed on resident: {e}");
                                        sink.emit(&json!({"event": "resident", "on": false, "error": e.clone()}));
                                        sink.emit(&json!({"event": "error", "detail": e}));
                                        continue;
                                    }
                                }
                            }
                            if let Some(act) = &active {
                                act.sender.set_receiving(receive_on && destination_ready).await;
                                if scan {
                                    act.sender.set_looking(true).await;
                                }
                            }
                        } else if release_on_off {
                            auto_handback_on_terminal = false;
                            if let Some(t) = forward_task.take() { t.abort(); }
                            if let Some(mut act) = active.take() {
                                act.sender.shutdown().await;
                                let restored = act.radio.release().await;
                                sink.emit(&json!({"event": "handback", "ok": restored}));
                            }
                        }
                        sink.emit(&json!({
                            "event": "resident",
                            "on": resident.load(Ordering::Acquire),
                            "active": active.is_some(),
                            "receiveDir": receive_dir.to_string_lossy(),
                        }));
                    }
                    "scan" => {
                        if let Some(res) = cmd.get("resident").and_then(Value::as_bool) {
                            resident.store(res, Ordering::Release);
                        }
                        log::info!("daemon command: scan");
                        if active.is_none() {
                            sink.emit(&json!({"event": "warn", "detail": "正在按需接管无线网卡并启动 AWDL…"}));
                            match ensure_active(
                                &assets,
                                &handback_tx,
                                &sink,
                                &resident,
                                destination_ready.then(|| receive_dir.clone()),
                                receive_ask,
                                true,
                            ).await {
                                Ok((act, task)) => {
                                    active = Some(act);
                                    forward_task = Some(task);
                                    sink.emit(&json!({"event": "warn", "detail": "AWDL 与蓝牙信标已就绪，正在搜寻附近 iPhone / iPad…"}));
                                }
                                Err(e) => {
                                    log::error!("ensure_active failed on scan: {e}");
                                    sink.emit(&json!({"event": "error", "detail": e}));
                                    continue;
                                }
                            }
                        }
                        if let Some(act) = &active {
                            act.sender.set_looking(true).await;
                            if resident.load(Ordering::Acquire) && destination_ready {
                                act.sender.set_receiving(true).await;
                            }
                        }
                    }
                    "send" => {
                        let id = cmd.get("id").and_then(Value::as_str).unwrap_or("tx-1").to_string();
                        let peer = cmd.get("peer").and_then(Value::as_str).unwrap_or("").to_string();
                        let files: Vec<String> = cmd.get("files").and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                            .unwrap_or_default();
                        if let Some(res) = cmd.get("resident").and_then(Value::as_bool) {
                            resident.store(res, Ordering::Release);
                        }
                        auto_handback_on_terminal = if resident.load(Ordering::Acquire) {
                            false
                        } else {
                            cmd.get("autoHandback").and_then(Value::as_bool).unwrap_or(true)
                        };
                        log::info!("daemon send id={id} count={}", files.len());
                        if active.is_none() {
                            sink.emit(&json!({"event": "warn", "detail": "正在按需接管无线网卡准备发送…"}));
                            match ensure_active(
                                &assets,
                                &handback_tx,
                                &sink,
                                &resident,
                                destination_ready.then(|| receive_dir.clone()),
                                receive_ask,
                                true,
                            ).await {
                                Ok((act, task)) => {
                                    active = Some(act);
                                    forward_task = Some(task);
                                }
                                Err(e) => {
                                    log::error!("ensure_active failed on send: {e}");
                                    sink.emit(&json!({"event": "send", "id": id, "state": "failed", "detail": e}));
                                    continue;
                                }
                            }
                        }
                        if let Some(act) = &active {
                            act.sender.send_files(id, peer, files).await;
                        }
                    }
                    "receive" => {
                        let on = cmd.get("on").and_then(Value::as_bool).unwrap_or(true);
                        if on && active.is_none() {
                            match ensure_active(
                                &assets,
                                &handback_tx,
                                &sink,
                                &resident,
                                destination_ready.then(|| receive_dir.clone()),
                                receive_ask,
                                false,
                            ).await {
                                Ok((act, task)) => {
                                    active = Some(act);
                                    forward_task = Some(task);
                                }
                                Err(e) => {
                                    sink.emit(&json!({"event": "error", "detail": e}));
                                    continue;
                                }
                            }
                        }
                        if let Some(act) = &active {
                            act.sender.set_receiving(on && destination_ready).await;
                        }
                    }
                    "answer" => {
                        if let Some(act) = &active {
                            let id = cmd.get("id").and_then(Value::as_str).unwrap_or("");
                            let accept = cmd.get("accept").and_then(Value::as_bool).unwrap_or(false);
                            act.sender.answer_incoming(id, accept);
                        }
                    }
                    "cancel_receive" => {
                        if let Some(act) = &active {
                            let id = cmd.get("id").and_then(Value::as_str).unwrap_or("");
                            act.sender.cancel_incoming(id);
                        }
                    }
                    "set_dest" => {
                        if let Some(dir) = cmd.get("dir").and_then(Value::as_str) {
                            let pb = PathBuf::from(dir);
                            destination_ready = pb.is_absolute() && pb.is_dir();
                            if !destination_ready {
                                if let Some(act) = &active { act.sender.set_receiving(false).await; }
                                sink.emit(&json!({"event":"dest_error","dir":dir}));
                                continue;
                            }
                            if let Some(act) = &active {
                                act.sender.set_receive_dir(pb.clone());
                                if resident.load(Ordering::Acquire) { act.sender.set_receiving(true).await; }
                            }
                            receive_dir = pb;
                            sink.emit(&json!({"event":"dest","dir":dir}));
                        }
                    }
                    "cancel" => {
                        if let Some(act) = &active {
                            let id = cmd.get("id").and_then(Value::as_str).unwrap_or("");
                            act.sender.cancel(id);
                        }
                    }
                    "handback" => {
                        resident.store(false, Ordering::Release);
                        auto_handback_on_terminal = false;
                        if let Some(t) = forward_task.take() { t.abort(); }
                        if let Some(mut act) = active.take() {
                            act.sender.shutdown().await;
                            let restored = act.radio.release().await;
                            sink.emit(&json!({"event": "handback", "ok": restored}));
                        }
                    }
                    other => {
                        sink.emit(&json!({"event": "error", "detail": format!("unknown action {other:?}")}));
                    }
                }
            }
        }
    }

    if let Some(t) = forward_task.take() {
        t.abort();
    }
    if let Some(mut act) = active.take() {
        act.sender.shutdown().await;
        act.radio.release().await;
    }
}

async fn ensure_active(
    assets: &RuntimeAssets,
    handback_tx: &tokio::sync::mpsc::Sender<()>,
    sink: &EventSink,
    resident: &Arc<AtomicBool>,
    receive_dir: Option<PathBuf>,
    receive_ask: bool,
    start_looking: bool,
) -> Result<(ActiveSession, tokio::task::JoinHandle<()>), String> {
    let mut radio = broker::Lease::acquire(assets).await?;
    let sender = match AirDropSender::start_full(None, None, receive_dir, receive_ask, false) {
        Ok(s) => s,
        Err(e) => {
            radio.release().await;
            return Err(e.to_string());
        }
    };
    let mut rx = sender.subscribe();
    let tx = handback_tx.clone();
    let sink = sink.clone();
    let resident_flag = resident.clone();
    let task = tokio::spawn(async move {
        while let Ok(v) = rx.recv().await {
            sink.emit(&v);
            if !resident_flag.load(Ordering::Acquire)
                && v.get("event").and_then(Value::as_str) == Some("send")
                && matches!(
                    v.get("state").and_then(Value::as_str),
                    Some("sent" | "failed" | "cancelled" | "declined" | "refused")
                )
            {
                let _ = tx.try_send(());
            }
        }
    });
    if start_looking {
        sender.set_looking(true).await;
    }
    Ok((ActiveSession { radio, sender }, task))
}
