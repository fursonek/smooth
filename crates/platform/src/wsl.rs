//! The Linux inside Windows. Whoever looks into it goes through here, so that nothing starts it that only wants to look.
use crate::util::{reg_text, system, utf16};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// The distribution Windows takes when nobody says which.
pub fn usual() -> Option<String> {
    const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let id = reg_text(HKEY_CURRENT_USER, LXSS, "DefaultDistribution")?;
    reg_text(HKEY_CURRENT_USER, &format!(r"{LXSS}\{id}"), "DistributionName")
}
/// What a script prints in there. `None` while the distribution is off: to look into it would start it.
pub fn sh(distro: &str, script: &str) -> Option<Vec<u8>> {
    let runs = ask(&["--list", "--running", "--quiet"]).is_some_and(|b| utf16(&b).lines().any(|l| l.trim().eq_ignore_ascii_case(distro)));
    runs.then(|| ask(&["-d", distro, "--exec", "sh", "-c", script])).flatten()
}
/// What `wsl.exe` answers, if it does so in time, not at too great length, and all went well.
fn ask(args: &[&str]) -> Option<Vec<u8>> {
    const MOST: u64 = 8 << 20;
    // With that variable its own words would not be UTF-16.
    let mut c = Command::new(system("wsl.exe"));
    c.args(args).env_remove("WSL_UTF8").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut p = c.creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    let out = p.stdout.take()?;
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut b = vec![];
        let whole = out.take(MOST).read_to_end(&mut b).is_ok_and(|n| (n as u64) < MOST);
        let _ = tx.send(whole.then_some(b));
    });
    let b = rx.recv_timeout(Duration::from_secs(10)).ok().flatten();
    if b.is_none() {
        let _ = p.kill();
    }
    p.wait().ok()?.success().then_some(b?)
}
