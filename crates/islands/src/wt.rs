//! Windows Terminal: a tab with something in WSL, or the tab that is there already.
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::{CloseHandle, HWND, WAIT_TIMEOUT};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};

/// A path of that system as Windows sees it.
pub fn path(distro: &str, p: &str) -> PathBuf {
    if distro.is_empty() || !p.starts_with('/') {
        p.into()
    } else {
        format!("\\\\wsl.localhost\\{distro}{}", p.replace('/', "\\")).into()
    }
}

/// Claude Code in a new tab named `title`. It finds that name in `CLAWD_TAB`, and so can say later where it is. Without a `distro` it is
/// the one of Windows. `args` are ours, with nothing in them that is not `plain`.
pub fn open(distro: &str, config: &str, dir: &str, title: &str, args: &str) {
    let ok = |s: &str| if distro.is_empty() { plain_windows(s) } else { plain(s) };
    if !ok(dir) || !(config.is_empty() || ok(config)) || !(distro.is_empty() || plain(distro)) {
        return;
    }
    let title: String = title.chars().filter(|c| plain(&format!("x{c}")) && !"%^!".contains(*c)).collect();
    let mut c = Command::new("wt.exe");
    c.args(["-w", "0", "new-tab"]);
    if distro.is_empty() {
        let config = if config.is_empty() { String::new() } else { format!("set CLAUDE_CONFIG_DIR={config}&") };
        c.args(["--suppressApplicationTitle", "--title", &title, "-d", dir, "cmd.exe", "/k", &format!("set CLAWD_TAB={title}&{config}claude {args}")]);
    } else {
        let config = if config.is_empty() { String::new() } else { format!("CLAUDE_CONFIG_DIR='{config}' ") };
        // Terminal has a profile for each distribution, by its name; without one the tab would look like the default, PowerShell.
        c.args(["-p", distro, "--suppressApplicationTitle", "--title", &title, "wsl.exe", "-d", distro, "--cd", dir, "--", "bash", "-lic"]);
        c.arg(format!("CLAWD_TAB='{title}' {config}exec claude {args}"));
    }
    // It has to stay when Smooth ends.
    let _ = c.creation_flags(CREATE_BREAKAWAY_FROM_JOB.0 | CREATE_NO_WINDOW.0).spawn();
}
/// Nothing that a shell or Terminal would take for more than a word.
pub fn plain(s: &str) -> bool {
    !s.is_empty() && !s.starts_with('-') && !s.contains(|c: char| c.is_control() || ";\"'`$\\&|<>*?".contains(c))
}
fn plain_windows(s: &str) -> bool {
    plain(&s.replace('\\', "/")) && !s.contains(['%', '^', '!'])
}

/// Is it still Claude Code that has this number there?
pub fn alive(distro: &str, pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if !distro.is_empty() {
        return std::fs::read(path(distro, &format!("/proc/{pid}/comm"))).is_ok_and(|n| n.starts_with(b"claude") || n.starts_with(b"node"));
    }
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let there = WaitForSingleObject(p, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(p);
        there
    }
}

fn windows() -> Vec<HWND> {
    let (mut all, mut last) = (vec![], None);
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("CASCADIA_HOSTING_WINDOW_CLASS"), None) } {
        all.push(h);
        last = Some(h);
    }
    all
}
fn front(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

/// Goes to the tab with this in its name. Without one it only shows Terminal.
pub fn go(name: &str) -> bool {
    let all = windows();
    for h in &all {
        if tab(*h, name).unwrap_or(false) {
            front(*h);
            return true;
        }
    }
    if let Some(h) = all.first() {
        front(*h);
    }
    false
}
fn tab(h: HWND, name: &str) -> Result<bool> {
    if name.is_empty() {
        return Ok(false);
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let what = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TabItemControlTypeId.0))?;
        let tabs = uia.ElementFromHandle(h)?.FindAll(TreeScope_Descendants, &what)?;
        for i in 0..tabs.Length()? {
            let t = tabs.GetElement(i)?;
            if t.CurrentName()?.to_string().contains(name) {
                t.GetCurrentPattern(UIA_SelectionItemPatternId)?.cast::<IUIAutomationSelectionItemPattern>()?.Select()?;
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_plain_words_reach_a_shell() {
        assert!(super::plain("/home/me/my project"));
        for bad in ["", "-x", "a;b", "$(x)", "a\"b", "a'b", "a&b", "a\nb"] {
            assert!(!super::plain(bad), "{bad}");
        }
        assert!(super::plain_windows("C:\\Users\\me\\my app") && !super::plain_windows("C:\\%x%"));
    }
    #[test]
    fn a_path_of_linux_is_a_share_of_windows() {
        assert_eq!(super::path("Debian", "/home/me").to_string_lossy(), "\\\\wsl.localhost\\Debian\\home\\me");
        assert_eq!(super::path("", "C:\\x").to_string_lossy(), "C:\\x");
    }
}
