//! A sound when the charger goes in, and a small service that plays it while the computer sleeps.
//!
//! Awake, the shell plays it when it hears of the charger. In Modern Standby Windows pauses ordinary programs but not services, so
//! whoever wants it then as well can let a service play it. That one waits for Windows to tell it of the charger and does nothing in
//! between: no timer, no polling. It runs as `LocalService`, the account with the fewest rights, from a copy of this program in
//! Program Files that only administrators can change, in the efficiency mode of Windows, and keeps the computer awake only for as
//! long as the sound lasts.
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_SERVICE_HANDLE, PBT_POWERSETTINGCHANGE, SW_HIDE};

/// A sound as a WAV file, 24 kHz and one channel, by one of the names in `smooth_core::charge::SOUNDS`.
pub fn wav(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "crystal" => include_bytes!("../res/charge/crystal.wav"),
        "glass" => include_bytes!("../res/charge/glass.wav"),
        "halo" => include_bytes!("../res/charge/halo.wav"),
        "pearl" => include_bytes!("../res/charge/pearl.wav"),
        "spark" => include_bytes!("../res/charge/spark.wav"),
        _ => return None,
    })
}

/// Play it and return at once. A sound of ours that still plays stops.
pub fn play(name: &str) -> bool {
    let Some(w) = wav(name) else { return false };
    // The bytes are static, so they outlive the sound that plays from them.
    unsafe { PlaySoundW(PCWSTR(w.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT).as_bool() }
}
fn play_to_the_end(name: &str) -> bool {
    let Some(w) = wav(name) else { return false };
    unsafe { PlaySoundW(PCWSTR(w.as_ptr() as *const u16), None, SND_MEMORY | SND_SYNC | SND_NODEFAULT).as_bool() }
}

const SERVICE: PCWSTR = w!("SmoothChargeSound");
const SERVICE_NAME: &str = "SmoothChargeSound";

/// Where the service finds which sound was chosen: a place the account it runs as can read.
fn choice_file() -> PathBuf {
    let base = std::env::var_os("ProgramData").map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
    base.join("Smooth").join("charge-sound.txt")
}
/// Tell the service which sound to play: nothing, for none. Only while it is there.
pub fn tell_service(name: &str) {
    let f = choice_file();
    if f.exists() && std::fs::read_to_string(&f).ok().as_deref() != Some(name) {
        let _ = std::fs::write(f, name);
    }
}

/// Is the service there, and does it run?
pub fn service_state() -> (bool, bool) {
    unsafe {
        let Ok(m) = OpenSCManagerW(None, None, SC_MANAGER_CONNECT) else { return (false, false) };
        let state = match OpenServiceW(m, SERVICE, SERVICE_QUERY_STATUS) {
            Ok(s) => {
                let mut st = SERVICE_STATUS::default();
                let running = QueryServiceStatus(s, &mut st).is_ok() && st.dwCurrentState == SERVICE_RUNNING;
                let _ = CloseServiceHandle(s);
                (true, running)
            }
            Err(_) => (false, false),
        };
        let _ = CloseServiceHandle(m);
        state
    }
}

/// Ask Windows, with its question to the user, to put the service in or take it out. It returns at once, unless told to `wait`
/// for it to be done.
pub fn ask_to_install(on: bool, sound: &str, wait: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let sound = if wav(sound).is_some() { sound } else { "" };
    let (file, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(if on { format!("--charge-sound install {sound}") } else { "--charge-sound remove".into() }));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info).is_err() {
            return false;
        }
        if !info.hProcess.is_invalid() {
            if wait {
                WaitForSingleObject(info.hProcess, 60_000);
            }
            let _ = CloseHandle(info.hProcess);
        }
    }
    true
}

/// Where the service runs from: a copy of this program in Program Files, which only administrators can change.
fn service_exe() -> PathBuf {
    let base = std::env::var_os("ProgramFiles").map_or_else(|| PathBuf::from(r"C:\Program Files"), PathBuf::from);
    base.join("Smooth").join("smooth-charge-sound.exe")
}

fn io(e: std::io::Error) -> windows::core::Error {
    windows::core::Error::new(E_FAIL, e.to_string())
}

/// As an administrator: copy the program, write the choice where the service reads it and let users change it, and put the
/// service in. The choice is only ever one of the names of the sounds; the service plays nothing else.
pub fn install(sound: &str) -> windows::core::Result<()> {
    remove()?;
    let exe = service_exe();
    std::fs::create_dir_all(exe.parent().unwrap()).map_err(io)?;
    std::fs::copy(std::env::current_exe().map_err(io)?, &exe).map_err(io)?;
    let choice = choice_file();
    std::fs::create_dir_all(choice.parent().unwrap()).map_err(io)?;
    std::fs::write(&choice, if wav(sound).is_some() { sound } else { "" }).map_err(io)?;
    // So that a change of the sound in the settings, which run without rights, still reaches the service.
    let icacls = std::process::Command::new(crate::util::system("icacls.exe")).arg(&choice).args(["/grant", "*S-1-5-32-545:M"]).creation_flags(0x0800_0000).status();
    if !icacls.is_ok_and(|s| s.success()) {
        return Err(windows::core::Error::new(E_ACCESSDENIED, "icacls"));
    }
    let bin = HSTRING::from(format!("\"{}\" --charge-sound service", exe.display()));
    unsafe {
        let m = OpenSCManagerW(None, None, SC_MANAGER_CREATE_SERVICE)?;
        let s = CreateServiceW(
            m,
            SERVICE,
            w!("Smooth charging sound"),
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            &bin,
            None,
            None,
            None,
            w!("NT AUTHORITY\\LocalService"),
            None,
        );
        let _ = CloseServiceHandle(m);
        let s = s?;
        let r = StartServiceW(s, None);
        let _ = CloseServiceHandle(s);
        r
    }
}

/// As an administrator: stop the service, take it out, and remove its copy of the program and the choice.
pub fn remove() -> windows::core::Result<()> {
    unsafe {
        let m = OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?;
        // DELETE, which `windows` keeps elsewhere.
        if let Ok(s) = OpenServiceW(m, SERVICE, SERVICE_STOP | SERVICE_QUERY_STATUS | 0x0001_0000) {
            let mut st = SERVICE_STATUS::default();
            let _ = ControlService(s, SERVICE_CONTROL_STOP, &mut st);
            for _ in 0..40 {
                if QueryServiceStatus(s, &mut st).is_err() || st.dwCurrentState == SERVICE_STOPPED {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let _ = DeleteService(s);
            let _ = CloseServiceHandle(s);
        }
        let _ = CloseServiceHandle(m);
    }
    let exe = service_exe();
    // The process may take a moment to let go of its file.
    for _ in 0..20 {
        if !exe.exists() || std::fs::remove_file(&exe).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    let choice = choice_file();
    let _ = std::fs::remove_file(&choice);
    // Each folder only if nothing else is in it.
    for dir in [exe.parent(), choice.parent()].into_iter().flatten() {
        let _ = std::fs::remove_dir(dir);
    }
    if exe.exists() {
        return Err(windows::core::Error::new(E_ACCESSDENIED, "in use"));
    }
    Ok(())
}

struct Run {
    /// The handle of the service, as a number so that it can go between threads.
    status: isize,
    /// Was the charger out the last time Windows said? Nothing is known before the first word.
    out: Option<bool>,
    stop: bool,
}
static RUN: OnceLock<Mutex<Run>> = OnceLock::new();
static WAKE: OnceLock<(Mutex<bool>, std::sync::Condvar)> = OnceLock::new();
static PLAYING: AtomicBool = AtomicBool::new(false);

/// Started by Windows as the service: hand the thread to the service dispatcher.
pub fn run_service() -> bool {
    let name = HSTRING::from(SERVICE_NAME);
    let table =
        [SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_ptr() as *mut u16), lpServiceProc: Some(service_main) }, SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR::null(), lpServiceProc: None }];
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()).is_ok() }
}

fn set_status(h: SERVICE_STATUS_HANDLE, state: SERVICE_STATUS_CURRENT_STATE) {
    let st = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_POWEREVENT } else { 0 },
        ..Default::default()
    };
    unsafe {
        let _ = SetServiceStatus(h, &st);
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
    let Ok(h) = RegisterServiceCtrlHandlerExW(SERVICE, Some(handler), None) else { return };
    let _ = RUN.set(Mutex::new(Run { status: h.0 as isize, out: None, stop: false }));
    let _ = WAKE.set((Mutex::new(false), std::sync::Condvar::new()));
    economical(true);
    let notice = RegisterPowerSettingNotification(HANDLE(h.0), &GUID_ACDC_POWER_SOURCE, DEVICE_NOTIFY_SERVICE_HANDLE);
    set_status(h, SERVICE_RUNNING);
    // Sleeps until the handler has something for it: a charger that went in, or the end.
    let (lock, bell) = WAKE.get().unwrap();
    loop {
        let mut rung = lock.lock().unwrap();
        while !*rung {
            rung = bell.wait(rung).unwrap();
        }
        *rung = false;
        drop(rung);
        if RUN.get().is_some_and(|r| r.lock().unwrap().stop) {
            break;
        }
        if PLAYING.swap(true, Ordering::AcqRel) {
            continue;
        }
        let sound = std::fs::read_to_string(choice_file()).unwrap_or_default();
        let sound = sound.trim();
        if wav(sound).is_some() {
            let _awake = Awake::new();
            economical(false);
            play_to_the_end(sound);
            economical(true);
        }
        PLAYING.store(false, Ordering::Release);
    }
    if let Ok(n) = notice {
        let _ = UnregisterPowerSettingNotification(n);
    }
    set_status(h, SERVICE_STOPPED);
}

fn ring() {
    if let Some((lock, bell)) = WAKE.get() {
        *lock.lock().unwrap() = true;
        bell.notify_one();
    }
}

unsafe extern "system" fn handler(control: u32, kind: u32, data: *mut c_void, _: *mut c_void) -> u32 {
    let Some(run) = RUN.get() else { return ERROR_CALL_NOT_IMPLEMENTED.0 };
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            let h = {
                let mut r = run.lock().unwrap();
                r.stop = true;
                r.status
            };
            set_status(SERVICE_STATUS_HANDLE(h as *mut c_void), SERVICE_STOP_PENDING);
            ring();
            NO_ERROR.0
        }
        SERVICE_CONTROL_POWEREVENT if kind == PBT_POWERSETTINGCHANGE && !data.is_null() => {
            let s = &*(data as *const POWERBROADCAST_SETTING);
            if s.PowerSetting == GUID_ACDC_POWER_SOURCE && s.DataLength >= 4 {
                // 0: the charger, 1: the battery, 2: a short-term source such as a UPS.
                let source = std::ptr::read_unaligned(s.Data.as_ptr() as *const u32);
                let out = source != 0;
                let was = run.lock().unwrap().out.replace(out);
                if was == Some(true) && !out {
                    ring();
                }
            }
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

/// The efficiency mode of Windows for this process: slower and thriftier, and its timers may be late.
fn economical(on: bool) {
    let mask = PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
    let state = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: mask, StateMask: if on { mask } else { 0 } };
    unsafe {
        let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &state as *const _ as *const c_void, std::mem::size_of_val(&state) as u32);
    }
}

/// Keeps the computer from going back to deep sleep while it lasts.
struct Awake(Option<HANDLE>);
impl Awake {
    fn new() -> Awake {
        let why = HSTRING::from("Playing the charging sound");
        let reason = REASON_CONTEXT {
            Version: windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(why.as_ptr() as *mut u16) },
        };
        let h = unsafe { PowerCreateRequest(&reason) }.ok();
        if let Some(h) = h {
            unsafe {
                let _ = PowerSetRequest(h, PowerRequestSystemRequired);
                let _ = PowerSetRequest(h, PowerRequestExecutionRequired);
            }
        }
        Awake(h)
    }
}
impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}
