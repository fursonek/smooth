//! Pure rules for theming other windows' frames and syncing Windows' app theme.
use crate::color::Palette;
use crate::config::Theme;
use std::collections::BTreeMap;

/// Win32 style bits used to tell framed top-level windows from borderless overlays.
const WS_CAPTION: u32 = 0x00c0_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

/// DWM frame colours derived from Smooth's active palette, in `COLORREF` (`0x00BBGGRR`) order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowChrome {
    pub dark: bool,
    pub caption: u32,
    pub text: u32,
    pub border: u32,
}

impl WindowChrome {
    pub fn from_palette(p: &Palette) -> Self {
        // Keep the 1px border subtly tied to the accent without overwhelming inactive windows.
        let border = p.solid.mix(p.accent, if p.dark { 0.26 } else { 0.22 });
        Self { dark: p.dark, caption: p.solid.colorref(), text: p.text.colorref(), border: border.colorref() }
    }
}

/// Desired value of `AppsUseLightTheme` (`false` = dark, `true` = light), or `None` to leave Windows alone.
pub fn target_apps_light(theme: Theme, sync: bool) -> Option<bool> {
    match (sync, theme) {
        (true, Theme::Dark) => Some(false),
        (true, Theme::Light) => Some(true),
        _ => None,
    }
}

/// Whether a top-level window's frame should receive DWM theme attributes.
///
/// Dialogs (`#32770`, including Windows file pickers) are allowed even when owned,
/// while shell chrome, popup menus, child windows and click-through overlays are skipped.
pub fn should_theme_window(class: &str, style: u32, ex_style: u32, has_owner: bool) -> bool {
    if style & WS_CHILD != 0 {
        return false;
    }
    if ex_style & WS_EX_NOACTIVATE != 0 {
        return false;
    }
    if ex_style & (WS_EX_TRANSPARENT | WS_EX_LAYERED) == (WS_EX_TRANSPARENT | WS_EX_LAYERED) {
        return false;
    }
    if matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
            | "DV2ControlHost"
            | "Shell_InputSwitchTopLevelWindow"
            | "Windows.UI.Core.CoreWindow"
            | "tooltips_class32"
            | "#32768"
            | "SysShadow"
            | "ThumbnailDeviceHelperWnd"
            | "Ghost"
    ) {
        return false;
    }
    let framed = style & (WS_CAPTION | WS_THICKFRAME) != 0;
    if !framed {
        return false;
    }
    let dialog = class == "#32770";
    if !dialog && ex_style & WS_EX_TOOLWINDOW != 0 {
        return false;
    }
    if !dialog && has_owner && style & WS_CAPTION != WS_CAPTION {
        return false;
    }
    true
}

/// Record of Windows state modified by Smooth so exit, the guard process or `--restore` can undo it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Backup {
    /// `None`: untouched; `Some(None)`: value was absent; `Some(Some(v))`: original DWORD value.
    pub apps_light: Option<Option<u32>>,
    /// Smooth applied DWM attributes to other windows.
    pub windows: bool,
    /// Original `DWMWA_USE_IMMERSIVE_DARK_MODE` flag per touched top-level HWND.
    pub dark: BTreeMap<isize, bool>,
}

impl Backup {
    pub fn is_empty(&self) -> bool {
        self.apps_light.is_none() && !self.windows && self.dark.is_empty()
    }
    pub fn format(&self) -> String {
        let mut out = String::new();
        match self.apps_light {
            Some(Some(v)) => out.push_str(&format!("apps_light={v}\n")),
            Some(None) => out.push_str("apps_light=absent\n"),
            None => {}
        }
        if self.windows {
            out.push_str("windows=1\n");
        }
        for (h, d) in &self.dark {
            out.push_str(&format!("dark={h}:{}\n", u8::from(*d)));
        }
        out
    }
    pub fn parse(text: &str) -> Backup {
        let mut b = Backup::default();
        for line in text.lines() {
            let Some((k, v)) = line.trim().split_once('=') else { continue };
            match (k.trim(), v.trim()) {
                ("apps_light", "absent") => b.apps_light = Some(None),
                ("apps_light", n) => {
                    if let Ok(x) = n.parse::<u32>() {
                        b.apps_light = Some(Some(x.min(1)));
                    }
                }
                ("windows", "1") => b.windows = true,
                ("dark", pair) => {
                    let Some((h, f)) = pair.split_once(':') else { continue };
                    if let (Ok(id), Ok(flag)) = (h.trim().parse::<isize>(), f.trim().parse::<u8>()) {
                        if id != 0 && flag <= 1 {
                            b.dark.insert(id, flag == 1);
                        }
                    }
                }
                _ => {}
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::rgb;

    const WS_OVERLAPPEDWINDOW: u32 = 0x00cf_0000;

    #[test]
    fn chrome_matches_palette_and_keeps_contrast() {
        for dark in [true, false] {
            let p = Palette::new(dark, rgb(0x7aa2f7), 0.7);
            let c = WindowChrome::from_palette(&p);
            assert_eq!(c.dark, dark);
            assert_eq!(c.caption, p.solid.colorref());
            assert_eq!(c.text, p.text.colorref());
            assert_ne!(c.border, c.caption);
        }
    }

    #[test]
    fn sync_only_overrides_for_explicit_theme() {
        assert_eq!(target_apps_light(Theme::Dark, false), None);
        assert_eq!(target_apps_light(Theme::Light, false), None);
        assert_eq!(target_apps_light(Theme::Auto, true), None);
        assert_eq!(target_apps_light(Theme::Dark, true), Some(false));
        assert_eq!(target_apps_light(Theme::Light, true), Some(true));
    }

    #[test]
    fn filters_shell_and_overlays_but_keeps_apps_explorer_and_pickers() {
        assert!(should_theme_window("Notepad", WS_OVERLAPPEDWINDOW, 0, false));
        assert!(should_theme_window("CabinetWClass", WS_OVERLAPPEDWINDOW, 0, false));
        assert!(should_theme_window("ApplicationFrameWindow", WS_OVERLAPPEDWINDOW, 0, false));
        // Owned File Picker / common dialog must still be themed.
        assert!(should_theme_window("#32770", WS_CAPTION | WS_THICKFRAME, 0, true));
        assert!(should_theme_window("#32770", WS_CAPTION, WS_EX_TOOLWINDOW, true));

        assert!(!should_theme_window("Shell_TrayWnd", WS_OVERLAPPEDWINDOW, 0, false));
        assert!(!should_theme_window("Progman", WS_OVERLAPPEDWINDOW, 0, false));
        assert!(!should_theme_window("WorkerW", WS_OVERLAPPEDWINDOW, 0, false));
        assert!(!should_theme_window("Notepad", WS_OVERLAPPEDWINDOW | WS_CHILD, 0, false));
        assert!(!should_theme_window("Notepad", WS_OVERLAPPEDWINDOW, WS_EX_NOACTIVATE, false));
        assert!(!should_theme_window("Notepad", WS_OVERLAPPEDWINDOW, WS_EX_TRANSPARENT | WS_EX_LAYERED, false));
        assert!(!should_theme_window("Notepad", WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW, false));
        assert!(!should_theme_window("Splash", 0, 0, false));
        assert!(!should_theme_window("OwnedFrame", WS_THICKFRAME, 0, true));
    }

    #[test]
    fn backup_round_trip_and_garbage() {
        for b in [
            Backup { apps_light: Some(Some(0)), windows: true, dark: BTreeMap::from([(123, false), (456, true)]) },
            Backup { apps_light: Some(Some(1)), windows: false, dark: BTreeMap::new() },
            Backup { apps_light: Some(None), windows: true, dark: BTreeMap::from([(789, false)]) },
            Backup { apps_light: None, windows: true, dark: BTreeMap::new() },
            Backup { apps_light: None, windows: false, dark: BTreeMap::from([(42, true)]) },
        ] {
            assert!(!b.is_empty());
            assert_eq!(Backup::parse(&b.format()), b);
        }
        assert!(Backup::default().is_empty());
        assert_eq!(
            Backup::parse("apps_light=9\nwindows=1\ndark=100:0\ndark=0:1\ndark=200:2\ndark=bad\r\njunk\n"),
            Backup { apps_light: Some(Some(1)), windows: true, dark: BTreeMap::from([(100, false)]) }
        );
        assert_eq!(Backup::parse("apps_light=nope\nwindows=0\n"), Backup::default());
        assert_eq!(Backup::parse(""), Backup::default());
    }
}
