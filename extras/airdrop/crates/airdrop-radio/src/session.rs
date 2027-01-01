// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! On-demand radio + AWDL daemon session with Job-Object isolation and instant vendor handback.

use crate::card::{self, CardInfo};
use crate::catalog::StopMode;
use crate::network;
use crate::recovery::{self, RecoverySnapshot};
use crate::runtime::RuntimeAssets;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::Notify;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DOTNET_UNIX_EPOCH_OFFSET_SECS: i128 = 62_135_596_800;

fn create_kill_job() -> io::Result<OwnedHandle> {
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(raw);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            std::ptr::addr_of!(limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}

fn stable_awdl_mac() -> String {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        KEY_WOW64_64KEY, REG_SZ,
    };
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;

    let guid = unsafe {
        let subkey: Vec<u16> = std::ffi::OsStr::new(r"SOFTWARE\Microsoft\Cryptography")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let val: Vec<u16> = std::ffi::OsStr::new("MachineGuid")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut hkey: HKEY = std::ptr::null_mut();
        let mut out = String::new();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut hkey,
        ) == ERROR_SUCCESS
        {
            let mut typ = 0u32;
            let mut len = 0u32;
            if RegQueryValueExW(hkey, val.as_ptr(), std::ptr::null(), &mut typ, std::ptr::null_mut(), &mut len)
                == ERROR_SUCCESS
                && typ == REG_SZ
                && len >= 2
            {
                let mut buf = vec![0u16; (len as usize).div_ceil(2)];
                let mut actual = len;
                if RegQueryValueExW(
                    hkey,
                    val.as_ptr(),
                    std::ptr::null(),
                    &mut typ,
                    buf.as_mut_ptr().cast(),
                    &mut actual,
                ) == ERROR_SUCCESS
                {
                    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                    out = String::from_utf16_lossy(&buf[..end]);
                }
            }
            RegCloseKey(hkey);
        }
        out
    };

    let mut serial = 0u32;
    unsafe {
        let root: Vec<u16> = std::ffi::OsStr::new(r"C:\")
            .encode_wide()
            .chain(Some(0))
            .collect();
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        );
    }

    let tick_ms = unsafe { GetTickCount64() };
    let now_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i128;
    let dotnet_now_ms = DOTNET_UNIX_EPOCH_OFFSET_SECS * 1000 + now_unix_ms;
    let boot_seconds = (((dotnet_now_ms - i128::from(tick_ms)) / 1000) as i64 + 30).div_euclid(60) * 60;

    let input = format!("{guid}{serial:08x}{boot_seconds:016x}");
    let mut hash: u64 = 14_695_981_039_346_656_037;
    for unit in input.encode_utf16() {
        hash = (hash ^ u64::from(unit as u8)).wrapping_mul(1_099_511_628_211);
    }
    format!(
        "02:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        (hash >> 32) & 0xff,
        (hash >> 24) & 0xff,
        (hash >> 16) & 0xff,
        (hash >> 8) & 0xff,
        hash & 0xff,
    )
}

fn probe_awdld_caps(exe: &Path) -> (bool, bool, bool, bool) {
    static CAPS: OnceLock<(bool, bool, bool, bool)> = OnceLock::new();
    *CAPS.get_or_init(|| {
        let he_probe = probe_awdld_flag(exe, &["-H", "-M", "1500", "-Z"]);
        let mac_probe = probe_awdld_flag(exe, &["-a", "02:00:00:00:00:00", "-Z"]);
        let s_probe = probe_awdld_flag(exe, &["-s", "1", "-Z"]);
        let ldpc_probe = probe_awdld_flag(exe, &["-L", "-Z"]);
        (
            !he_probe.contains("option -- H") && !he_probe.contains("option -- M"),
            !mac_probe.contains("option -- a"),
            !s_probe.contains("option -- s"),
            !ldpc_probe.contains("option -- L"),
        )
    })
}

fn probe_awdld_flag(exe: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match out {
        Ok(o) => {
            let mut s = String::from_utf8_lossy(&o.stderr).into_owned();
            s.push_str(&String::from_utf8_lossy(&o.stdout));
            s
        }
        Err(_) => String::new(),
    }
}

struct ManagedChild {
    _job: OwnedHandle,
    child: Child,
    stdin: Option<ChildStdin>,
}

impl ManagedChild {
    fn spawn(exe: &Path, args: &[String], on_line: impl Fn(String) + Send + Sync + 'static) -> io::Result<Self> {
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(dir) = exe.parent() {
            if dir.exists() {
                cmd.current_dir(dir);
            }
        }
        let job = create_kill_job()?;
        let mut child = cmd.spawn()?;
        if let Some(handle) = child.raw_handle() {
            if unsafe { AssignProcessToJobObject(job.as_raw_handle(), handle) } == 0 {
                let err = io::Error::last_os_error();
                let _ = child.start_kill();
                return Err(err);
            }
        }
        let stdin = child.stdin.take();
        let cb = Arc::new(on_line);
        if let Some(out) = child.stdout.take() {
            let cb = cb.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    cb(line);
                }
            });
        }
        if let Some(err) = child.stderr.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    cb(line);
                }
            });
        }
        Ok(Self {
            _job: job,
            child,
            stdin,
        })
    }

    async fn stop(mut self, graceful_quit: bool, wait: Duration) {
        if graceful_quit {
            if let Some(mut stdin) = self.stdin.take() {
                let _ = stdin.write_all(b"quit\n").await;
                let _ = stdin.flush().await;
            }
        } else {
            drop(self.stdin.take());
        }
        if tokio::time::timeout(wait, self.child.wait()).await.is_err() {
            let _ = self.child.start_kill();
            let _ = tokio::time::timeout(Duration::from_secs(3), self.child.wait()).await;
        }
    }
}

pub struct RadioSession {
    card: CardInfo,
    vendor_inf: String,
    previous_wifi: Option<String>,
    pub wired_active: bool,
    pub channel: i32,
    radio: Option<ManagedChild>,
    awdl: Option<ManagedChild>,
    released: AtomicBool,
    _assets_root: PathBuf,
}

impl RadioSession {
    /// Takes over the matched Wi-Fi adapter on-demand, starts the card's radio backend + `awdld.exe`,
    /// and configures `awdl0` metric. Restores the vendor driver automatically on `release()` or `Drop`.
    pub async fn acquire(assets: &RuntimeAssets) -> Result<Self, String> {
        if !card::is_elevated() {
            return Err(
                "administrator privileges are required to switch the Wi-Fi driver for AirDrop"
                    .into(),
            );
        }
        let card = card::find_card(None).ok_or_else(|| {
            "no supported Wi-Fi adapter (Realtek / Intel / MediaTek / Qualcomm / USB) found"
                .to_string()
        })?;
        let radio_exe_path = assets
            .radio_exe(card.spec.radio_exe)
            .ok_or_else(|| {
                format!(
                    "missing radio backend binary radio/{} for {}",
                    card.spec.radio_exe, card.family_name
                )
            })?;
        let wired_active = network::wired_ethernet_up();
        tokio::task::spawn_blocking(network::ensure_firewall_rule);
        // Probe awdld flags in parallel with driver bind (memoized once per process).
        let awdld_caps_task = {
            let exe = assets.awdld.clone();
            tokio::task::spawn_blocking(move || probe_awdld_caps(&exe))
        };
        let mut previous_wifi = None;
        let vendor_inf = if card.bound_to_proxy() {
            recovery::load()
                .filter(|r| r.instance_id.eq_ignore_ascii_case(&card.instance_id))
                .map(|r| {
                    previous_wifi = r.previous_wifi_profile;
                    r.vendor_inf
                })
                .or_else(|| {
                    card::find_vendor_inf_in_store(&card.hardware_id, card.spec.vendor_patterns)
                })
                .ok_or_else(|| {
                    "card is on proxy driver and vendor INF could not be located".to_string()
                })?
        } else {
            previous_wifi = network::current_wifi_profile();
            if card.inf_path.is_empty() {
                card::find_vendor_inf_in_store(&card.hardware_id, card.spec.vendor_patterns)
                    .ok_or_else(|| "cannot locate Windows vendor INF for Wi-Fi card".to_string())?
            } else {
                card.inf_path.clone()
            }
        };

        recovery::save(&RecoverySnapshot {
            instance_id: card.instance_id.clone(),
            hardware_id: card.hardware_id.clone(),
            vendor_inf: vendor_inf.clone(),
            previous_wifi_profile: previous_wifi.clone(),
        });

        if !card.bound_to_proxy() {
            log::info!(
                "taking over {} ({}) from {}",
                card.family_name,
                card.instance_id,
                card::file_name_str(&vendor_inf)
            );
            let inst = card.instance_id.clone();
            // Distribution builds never stage a driver from a user-supplied file.
            let store_inf = card::find_proxy_inf_in_store(&card.hardware_id, card.proxy_kind)
                .ok_or_else(|| {
                    format!(
                        "Missing trusted DriverStore proxy for {} ({})",
                        card.family_name, card.hardware_id
                    )
                })?;
            tokio::task::spawn_blocking(move || {
                log::info!("binding staged proxy INF {store_inf} to {inst}");
                card::bind_driver_instance(&inst, &store_inf)?;
                card::wait_for_driver(&inst, true, "")
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        }

        let country = network::system_country_code();
        let preferred_channel = network::preferred_awdl_channel(&country);
        let launch = card.spec.plan_launch(
            &card.vendor_id,
            &card.device_id,
            &card.instance_id,
            preferred_channel,
            &country,
        );
        let channel = launch.channel;
        let ready = Arc::new(AtomicBool::new(false));
        let ready_notify = Arc::new(Notify::new());
        let radio_err = Arc::new(Mutex::new(Option::<String>::None));

        let ready_flag = ready.clone();
        let ready_sig = ready_notify.clone();
        let err_slot = radio_err.clone();
        log::info!(
            "starting {} on channel {} ({} MHz, args={:?})",
            radio_exe_path.display(),
            channel,
            launch.width,
            launch.args
        );
        let radio = ManagedChild::spawn(&radio_exe_path, &launch.args, move |line| {
            log::info!("[radio] {line}");
            let lower = line.to_ascii_lowercase();
            if lower.contains("ready on channel")
                || lower.contains("\"event\":\"ready\"")
                || lower.contains("\"event\": \"ready\"")
            {
                ready_flag.store(true, Ordering::Release);
                ready_sig.notify_waiters();
            } else if lower.contains("error") || lower.contains("failed") || lower.contains("[e]") {
                let mut g = err_slot.lock().unwrap_or_else(|e| e.into_inner());
                if g.is_none() {
                    *g = Some(line);
                }
            }
        })
        .map_err(|e| format!("failed to launch {}: {e}", launch.radio_exe))?;

        let family_label = card.family_name.clone();
        let mut session = Self {
            card,
            vendor_inf,
            previous_wifi,
            wired_active,
            channel,
            radio: Some(radio),
            awdl: None,
            released: AtomicBool::new(false),
            _assets_root: assets.root.clone(),
        };

        // Wait up to 15s for the radio backend to announce readiness.
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ready.load(Ordering::Acquire) {
            if let Some(child) = session.radio.as_mut() {
                if let Ok(Some(status)) = child.child.try_wait() {
                    let detail = radio_err
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take()
                        .unwrap_or_else(|| format!("exited with {status}"));
                    session.release().await;
                    return Err(format!("radio failed to start: {detail}"));
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                session.release().await;
                return Err(format!("timed out waiting for {family_label} radio ready"));
            }
            let _ = tokio::time::timeout(left.min(Duration::from_millis(25)), ready_notify.notified()).await;
        }

        let (he_ok, mac_ok, single_ok, no_ldpc_ok) = awdld_caps_task
            .await
            .unwrap_or((true, true, false, false));
        let use_he80 = match launch.awdld_he80 {
            Some(forced) => forced && he_ok,
            None => he_ok,
        };
        let mut awdl_args = vec!["-c".into(), channel.to_string()];
        if use_he80 {
            awdl_args.extend(["-H".into(), "-M".into(), "1500".into()]);
        }
        if launch.awdl_single_stream && single_ok {
            awdl_args.extend(["-s".into(), "1".into()]);
        }
        if launch.awdl_no_ldpc && no_ldpc_ok {
            awdl_args.push("-L".into());
        }
        if mac_ok {
            awdl_args.extend(["-a".into(), stable_awdl_mac()]);
        }

        let awdl_ready = Arc::new(AtomicBool::new(false));
        let awdl_notify = Arc::new(Notify::new());
        let awdl_flag = awdl_ready.clone();
        let awdl_sig = awdl_notify.clone();
        let awdl_ipv6_fix = Arc::new(AtomicBool::new(false));
        let ipv6_fix_flag = awdl_ipv6_fix.clone();
        let awdl_err = Arc::new(Mutex::new(Option::<String>::None));
        let awdl_err_slot = awdl_err.clone();

        log::info!("starting {} {:?}", assets.awdld.display(), awdl_args);
        let awdl = ManagedChild::spawn(&assets.awdld, &awdl_args, move |line| {
            log::info!("[awdl] {line}");
            let lower = line.to_ascii_lowercase();
            if line.contains("host interface awdl0, index ") {
                awdl_flag.store(true, Ordering::Release);
                awdl_sig.notify_waiters();
            } else if lower.contains("error 1168") || lower.contains("cannot configure ipv6") {
                if !ipv6_fix_flag.swap(true, Ordering::AcqRel) {
                    std::thread::spawn(|| network::ensure_awdl_ipv6("awdl0"));
                }
            } else if lower.contains("error") || lower.contains("fatal") {
                let mut g = awdl_err_slot.lock().unwrap_or_else(|e| e.into_inner());
                if g.is_none() {
                    *g = Some(line);
                }
            }
        })
        .map_err(|e| format!("failed to launch awdld.exe: {e}"))?;
        session.awdl = Some(awdl);

        // Wait up to 15s for awdl0 IPv6 host interface, then raise its metric so it never hijacks routes.
        let awdl_deadline = Instant::now() + Duration::from_secs(15);
        while !awdl_ready.load(Ordering::Acquire) {
            if let Some(child) = session.awdl.as_mut() {
                if let Ok(Some(status)) = child.child.try_wait() {
                    let detail = awdl_err
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .take()
                        .unwrap_or_else(|| format!("exited with {status}"));
                    session.release().await;
                    return Err(format!("awdld failed to start: {detail}"));
                }
            }
            let left = awdl_deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                log::warn!("awdl0 IPv6 readiness check timed out after 15s, checking binding");
                let _ = tokio::task::spawn_blocking(|| network::ensure_awdl_ipv6("awdl0")).await;
                break;
            }
            let _ = tokio::time::timeout(left.min(Duration::from_millis(25)), awdl_notify.notified()).await;
        }
        tokio::spawn(async {
            let _ = tokio::task::spawn_blocking(|| network::set_awdl_metric("awdl0")).await;
        });

        Ok(session)
    }

    pub async fn release(&mut self) {
        if self.released.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(awdl) = self.awdl.take() {
            awdl.stop(false, Duration::from_secs(2)).await;
        }
        if let Some(radio) = self.radio.take() {
            let graceful = self.card.spec.stop_mode == StopMode::Quit;
            radio.stop(graceful, Duration::from_secs(3)).await;
        }
        let inst = self.card.instance_id.clone();
        let inf = self.vendor_inf.clone();
        let prev_wifi = self.previous_wifi.clone();
        let wired = self.wired_active;
        let _ = tokio::task::spawn_blocking(move || {
            handback_sync(&inst, &inf, prev_wifi.as_deref(), wired);
        })
        .await;
    }
}

impl Drop for RadioSession {
    fn drop(&mut self) {
        if self.released.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(mut awdl) = self.awdl.take() {
            let _ = awdl.child.start_kill();
        }
        if let Some(mut radio) = self.radio.take() {
            let _ = radio.child.start_kill();
        }
        handback_sync(
            &self.card.instance_id,
            &self.vendor_inf,
            self.previous_wifi.as_deref(),
            self.wired_active,
        );
    }
}

pub fn handback_sync(
    instance_id: &str,
    vendor_inf: &str,
    previous_wifi: Option<&str>,
    wired_active: bool,
) {
    if let Some(c) = card::find_card(Some(instance_id)) {
        if c.bound_to_proxy() {
            log::info!(
                "restoring {} ({}) to {}",
                c.family_name,
                c.instance_id,
                card::file_name_str(vendor_inf)
            );
            if let Err(e) = card::bind_driver_instance(instance_id, vendor_inf) {
                log::warn!("vendor INF rebind warning: {e}; trying device restart");
                let _ = card::restart_device(instance_id);
            }
            if card::wait_for_driver(instance_id, false, vendor_inf).is_err() {
                let _ = card::restart_device(instance_id);
                let _ = card::wait_for_driver(instance_id, false, vendor_inf);
            }
        }
    }
    if !card::find_card(Some(instance_id)).is_some_and(|c| c.vendor_driver_ready(vendor_inf)) {
        log::error!("vendor driver not ready, retaining recovery snapshot");
        return;
    }
    recovery::clear();
    if !wired_active {
        if let Some(ssid) = previous_wifi {
            log::info!("reconnecting Wi-Fi profile {ssid}");
            network::reconnect_wifi_profile(ssid);
        }
    }
}

/// Restores the vendor driver if a previous session left the card on a proxy driver.
pub fn recover_if_needed() -> Result<bool, String> {
    let Some(c) = card::find_card(None) else {
        return Ok(false);
    };
    if !c.bound_to_proxy() {
        recovery::clear();
        return Ok(false);
    }
    if !card::is_elevated() {
        return Err(
            "Wi-Fi adapter is still bound to proxy driver; run as Administrator to restore"
                .into(),
        );
    }
    let snap = recovery::load().filter(|r| r.instance_id.eq_ignore_ascii_case(&c.instance_id));
    let vendor_inf = snap
        .as_ref()
        .map(|s| s.vendor_inf.clone())
        .or_else(|| card::find_vendor_inf_in_store(&c.hardware_id, c.spec.vendor_patterns))
        .ok_or_else(|| "cannot locate Windows vendor INF to restore Wi-Fi card".to_string())?;
    let prev_wifi = snap.and_then(|s| s.previous_wifi_profile);
    handback_sync(
        &c.instance_id,
        &vendor_inf,
        prev_wifi.as_deref(),
        network::wired_ethernet_up(),
    );
    if !card::find_card(Some(&c.instance_id)).is_some_and(|c| c.vendor_driver_ready(&vendor_inf)) {
        return Err("vendor driver restoration could not be verified".into());
    }
    Ok(true)
}
