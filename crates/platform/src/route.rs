//! The output of a single program. Windows has no documented way to set it, only what its own mixer uses, and that is called by
//! position: if Windows changes it, whoever calls it can crash. So the shell never does. A second copy of the program does it, says how
//! it went and ends. If that one falls, nothing else does.
use crate::Post;
use smooth_core::route::{heard, id, path, say, Answer, Ask};
use std::ffi::c_void;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::WinRT::RoGetActivationFactory;

/// The option that makes a copy of the program the helper.
pub const HELPER: &str = "--route";

/// Windows 11. A Windows that has neither this nor the one below is not asked.
#[interface("ab3d4648-e242-459f-b02f-541c70306324")]
unsafe trait IAudioPolicyConfig: IUnknown {
    // Of every WinRT interface.
    fn a1(&self) -> HRESULT;
    fn a2(&self) -> HRESULT;
    fn a3(&self) -> HRESULT;
    // Not needed.
    fn b1(&self) -> HRESULT;
    fn b2(&self) -> HRESULT;
    fn b3(&self) -> HRESULT;
    fn b4(&self) -> HRESULT;
    fn b5(&self) -> HRESULT;
    fn b6(&self) -> HRESULT;
    fn b7(&self) -> HRESULT;
    fn b8(&self) -> HRESULT;
    fn b9(&self) -> HRESULT;
    fn b10(&self) -> HRESULT;
    fn b11(&self) -> HRESULT;
    fn b12(&self) -> HRESULT;
    fn b13(&self) -> HRESULT;
    fn b14(&self) -> HRESULT;
    fn b15(&self) -> HRESULT;
    fn b16(&self) -> HRESULT;
    fn b17(&self) -> HRESULT;
    fn b18(&self) -> HRESULT;
    fn b19(&self) -> HRESULT;
    fn set(&self, pid: u32, flow: EDataFlow, role: ERole, output: *mut c_void) -> HRESULT;
    fn get(&self, pid: u32, flow: EDataFlow, role: ERole, output: *mut *mut c_void) -> HRESULT;
}

/// The same functions in the same order in Windows 10.
const BEFORE: GUID = GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
fn policy() -> Result<IAudioPolicyConfig> {
    unsafe {
        let all: IUnknown = RoGetActivationFactory(h!("Windows.Media.Internal.AudioPolicyConfig"))?;
        all.cast().or_else(|_| {
            let mut found = std::ptr::null_mut();
            all.query(&BEFORE, &mut found).ok()?;
            Ok(IAudioPolicyConfig::from_raw(found))
        })
    }
}

/// Answers one question after the other, so that the last click wins. The answer comes with the program it is about, and is `None` if
/// it could not be done. Runs until the sender is dropped, and does nothing while nobody asks.
pub fn start(post: Post<(String, Option<Answer>)>) -> Sender<Ask> {
    let (tx, rx) = channel::<Ask>();
    crate::util::thread("route", move || {
        while let Ok(first) = rx.recv() {
            let mut waiting = vec![first];
            while !waiting.is_empty() {
                waiting.extend(rx.try_iter());
                let ask = waiting.remove(0);
                if ask.outdated(&waiting) {
                    continue;
                }
                let answer = run(&ask);
                waiting.extend(rx.try_iter());
                // The next answer is the one to show.
                if waiting.iter().all(|w| w.exe != ask.exe) {
                    post((ask.exe, answer));
                }
            }
        }
    });
    tx
}
fn run(ask: &Ask) -> Option<Answer> {
    let mut c = Command::new(std::env::current_exe().ok()?);
    c.arg(HELPER).arg(&ask.exe).args(&ask.to).stdin(Stdio::null()).stderr(Stdio::null());
    let out = c.output().ok()?;
    heard(&String::from_utf8_lossy(&out.stdout)).filter(|_| out.status.success())
}

/// What the helper does.
pub fn help(exe: &str, to: Option<&str>) -> Result<()> {
    unsafe {
        // Whatever happens here is no news for anybody but the shell, which waits for it.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(5));
            std::process::exit(1)
        });
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let pids = crate::audio::processes(exe)?;
        let Some(pid) = pids.first() else {
            println!("{}", say(&Answer::Gone));
            return Ok(());
        };
        let windows = policy()?;
        if let Some(to) = to {
            let output = HSTRING::from(path(to));
            // It is only lent. An empty one is a null pointer, which takes the choice back.
            let raw: *mut c_void = std::mem::transmute_copy(&output);
            for pid in &pids {
                for role in [eConsole, eMultimedia] {
                    windows.set(*pid, eRender, role, raw).ok()?;
                }
            }
        }
        let mut raw = std::ptr::null_mut();
        windows.get(*pid, eRender, eMultimedia, &mut raw).ok()?;
        let output: HSTRING = std::mem::transmute(raw);
        println!("{}", say(&Answer::Output(id(&output.to_string_lossy()).into())));
        Ok(())
    }
}
