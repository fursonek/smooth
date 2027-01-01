//! Windows of Remote Desktop, which send the keys to another computer.

/// Whether Ctrl+Esc typed into this window would open the Start menu of another computer.
/// `class` is the window class, `exe` the path of its program. The dialog of `mstsc` that asks where to connect is
/// another window, and keeps the keys on this computer.
pub fn takes_start_keys(class: &str, exe: &str) -> bool {
    // The session of Remote Desktop, the windows inside it, its picture, and a RemoteApp window.
    const CLASSES: [&str; 7] = ["TscShellContainerClass", "TscShellAxHostClass", "UIMainClass", "UIContainerClass", "IHWindowClass", "OPContainerClass", "RAIL_WINDOW"];
    if CLASSES.iter().any(|c| class.eq_ignore_ascii_case(c)) {
        return true;
    }
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    // The Windows App and the older clients draw every session in a process of their own.
    ["msrdc.exe", "rdclient.windows.exe", "vmconnect.exe"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_of_remote_desktop_takes_the_keys_for_start() {
        let mstsc = r"C:\Windows\System32\mstsc.exe";
        for class in ["TscShellContainerClass", "TscShellAxHostClass", "UIMainClass", "UIContainerClass", "IHWindowClass", "OPContainerClass", "RAIL_WINDOW", "tscshellcontainerclass"] {
            assert!(takes_start_keys(class, mstsc), "{class}");
        }
        // The Windows App and Hyper-V, also when the class is one of theirs.
        assert!(takes_start_keys("TscShellContainerClass", r"C:\Program Files\Windows App\msrdc.exe"));
        assert!(takes_start_keys("RAIL_WINDOW", r"C:\Windows\System32\msrdc.exe"));
        assert!(takes_start_keys("HwndWrapper", r"C:\Program Files\Remote Desktop\msrdc.exe"));
        assert!(takes_start_keys("ApplicationFrameWindow", r"C:\Program Files\WindowsApps\rdclient.windows.exe"));
        assert!(takes_start_keys("VmConnect", r"C:\Windows\System32\vmconnect.exe"));
        assert!(takes_start_keys("", r"D:/Tools/MSRDC.EXE"));
    }

    #[test]
    fn other_windows_keep_the_keys_on_this_computer() {
        // Asking where to connect is still this computer.
        assert!(!takes_start_keys("#32770", r"C:\Windows\System32\mstsc.exe"));
        for (class, exe) in [
            ("CabinetWClass", r"C:\Windows\explorer.exe"),
            ("Chrome_WidgetWin_1", r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            ("Win32 Window:MainWindow", r"C:\Program Files\Windows App\Windows365.exe"),
            ("Notepad", r"C:\Windows\System32\notepad.exe"),
            ("", ""),
        ] {
            assert!(!takes_start_keys(class, exe), "{class} {exe}");
        }
        // A name that only looks like one of them.
        assert!(!takes_start_keys("Static", r"C:\Apps\notmsrdc.exe"));
        assert!(!takes_start_keys("Static", r"C:\Apps\msrdc.exe.bak"));
    }
}
