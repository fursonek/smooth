//! The player's own volume. A browser audio session is shared by multiple tabs,
//! so never substitute the Windows mixer for an unavailable control.
use crate::{media::Track, util, wins, Post};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_MOUSEMOVE, WM_MOUSEWHEEL};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    key: u64,
    app: String,
    title: String,
    artist: String,
}

impl From<&Track> for Source {
    fn from(t: &Track) -> Self {
        Self { key: t.key, app: t.app.to_lowercase(), title: t.title.to_lowercase(), artist: t.artist.to_lowercase() }
    }
}

impl Source {
    /// Browser sessions share a mixer channel. Never redirect a tab slider
    /// to another tab or to the whole browser when its range disappears.
    pub fn for_player(t: &Track) -> Option<Self> {
        let s = Self::from(t);
        let app = s.app.strip_suffix(".exe").unwrap_or(&s.app);
        let supported = matches!(app, "chrome" | "firefox" | "brave" | "msedge" | "vivaldi" | "opera" | "browser" | "chromium" | "arc" | "zen" | "spotify")
            || app.starts_with("spotifyab.spotifymusic_")
            || app.starts_with("spotifymusic_")
            || app.starts_with("microsoft.microsoftedge_");
        supported.then_some(s)
    }

    fn matches(&self, w: &wins::Win) -> bool {
        let exe = util::file_stem(&w.exe).to_lowercase();
        let name = self.app.strip_suffix(".exe").unwrap_or(&self.app);
        if name.is_empty() || exe.is_empty() {
            return false;
        }
        let same = name == exe
            || self.app == w.aumid.to_lowercase()
            || self.app == w.exe.to_lowercase()
            || self.app.starts_with(&format!("{exe}."))
            || exe == "spotify" && (self.app.starts_with("spotifymusic_") || self.app.starts_with("spotifyab.spotifymusic_"))
            || exe == "msedge" && self.app.starts_with("microsoft.microsoftedge_");
        if !same {
            return false;
        }
        if matches!(exe.as_str(), "chrome" | "firefox" | "brave" | "msedge" | "vivaldi" | "opera" | "browser" | "chromium" | "arc" | "zen") {
            // Accessibility exposes the selected tab, which might not be the one playing.
            let caption = w.title.to_lowercase();
            let clean = |s: &str| s.chars().filter(|v| v.is_alphanumeric()).collect::<String>();
            let title = clean(&self.title);
            if let Some(video) = crate::media::youtube::caption(&w.title) {
                return !title.is_empty() && clean(&video.to_lowercase()) == title;
            }
            return (self.title.chars().count() >= 3 && caption.contains(&self.title))
                || (title.chars().count() >= 5 && clean(&caption).contains(&title))
                || (caption.contains("twitch") && self.artist.chars().count() >= 3 && caption.starts_with(&format!("{} - twitch", self.artist)));
        }
        true
    }
}

pub enum Cmd {
    Watch(Option<Source>),
    Set(Source, f32),
}

fn volume_label(label: &str) -> bool {
    let name = label.trim().to_lowercase();
    let label = name.split(['(', ':', '–']).next().unwrap_or("").trim();
    matches!(
        label,
        "volume"
            | "volume slider"
            | "change volume"
            | "adjust volume"
            | "player volume"
            | "громкость"
            | "изменить громкость"
            | "регулятор громкости"
            | "уровень громкости"
            | "громкость плеера"
            | "ползунок громкости"
            | "lautstärke"
            | "volumen"
            | "volume du lecteur"
            | "głośność"
            | "音量"
            | "볼륨"
    )
}

fn has_class(classes: &str, name: &str) -> bool {
    classes.split_ascii_whitespace().any(|c| c == name)
}

fn volume_button(uia: &IUIAutomation2, player: &IUIAutomationElement) -> Option<IUIAutomationElement> {
    unsafe {
        let button = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_ButtonControlTypeId.0.into()).ok()?;
        let buttons = player.FindAll(TreeScope_Descendants, &button).ok()?;
        for i in 0..buttons.Length().ok()?.min(80) {
            let item = buttons.GetElement(i).ok()?;
            let class = item.CurrentClassName().ok()?.to_string();
            if has_class(&class, "ytp-mute-button") || has_class(&class, "ytp-volume-icon") {
                return Some(item);
            }
        }
        None
    }
}

fn volume_point(button: RECT, slider: RECT) -> Option<POINT> {
    let mid_y = (button.top + button.bottom) / 2;
    if slider.right - slider.left < 28 || !(-4..=12).contains(&(slider.left - button.right)) || mid_y < slider.top || mid_y >= slider.bottom {
        return None;
    }
    Some(POINT { x: slider.left + 15, y: mid_y })
}

fn coords(p: POINT) -> LPARAM {
    LPARAM(((p.y as u16 as u32) << 16 | p.x as u16 as u32) as isize)
}

// These messages go exclusively to the matching browser window. No global
// input, button down/up, capture, focus change or cursor positioning.
struct VolumeBar {
    window: wins::Win,
    button: RECT,
}

impl VolumeBar {
    fn send(&self, mut p: POINT, delta: i32, tracking: bool) -> Option<()> {
        let w = &self.window;
        let h = util::hwnd(w.hwnd);
        unsafe {
            if IsIconic(h).as_bool() || wins::pid(h) != w.pid || wins::title(w.hwnd) != w.title {
                return None;
            }
            let (msg, flags) = if delta == 0 {
                ScreenToClient(h, &mut p).as_bool().then_some(())?;
                // Chromium discards ordinary hover when the pointer is over
                // Smooth. Carry the slider drag flag only in this message.
                const MK_LBUTTON: usize = 1;
                (WM_MOUSEMOVE, if tracking { MK_LBUTTON } else { 0 })
            } else {
                if [VK_CONTROL, VK_MENU, VK_SHIFT].iter().any(|key| GetAsyncKeyState(key.0 as i32) < 0) {
                    return None;
                }
                (WM_MOUSEWHEEL, (delta as u16 as usize) << 16)
            };
            (SendMessageTimeoutW(h, msg, WPARAM(flags), coords(p), SMTO_ABORTIFHUNG, 120, None).0 != 0).then_some(())
        }
    }

    fn center(&self) -> POINT {
        let r = self.button;
        POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }
    }
}

impl Drop for VolumeBar {
    fn drop(&mut self) {
        let mut p = self.center();
        p.y = self.button.top - 12;
        let _ = self.send(p, 0, false);
    }
}

struct Control {
    window: wins::Win,
    element: IUIAutomationElement,
    range: IUIAutomationRangeValuePattern,
    youtube: Option<IUIAutomationElement>,
}

impl Control {
    fn find(uia: &IUIAutomation2, source: &Source) -> Option<Self> {
        let mut candidates = wins::Lister::default().list(false).into_iter().map(|(w, _)| w).filter(|w| source.matches(w));
        let window = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        unsafe {
            let mut root = uia.ElementFromHandle(util::hwnd(window.hwnd)).ok()?;
            if crate::media::youtube::caption(&window.title).is_some() {
                // Recommendation previews can expose additional sliders and mute buttons.
                let main = uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &"movie_player".into()).ok()?;
                root = root.FindFirst(TreeScope_Descendants, &main).ok()?;
            }
            let slider = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_SliderControlTypeId.0.into()).ok()?;
            let all = root.FindAll(TreeScope_Descendants, &slider).ok()?;
            let mut found = None;
            let count = all.Length().ok()?;
            if count > 128 {
                return None;
            }
            for n in 0..count {
                let item = all.GetElement(n).ok()?;
                if !volume_label(&item.CurrentName().ok()?.to_string()) {
                    continue;
                }
                if found.is_some() {
                    return None;
                }
                let range = item.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId).ok()?;
                let youtube = if has_class(&item.CurrentClassName().ok()?.to_string(), "ytp-volume-panel") { Some(volume_button(uia, &root)?) } else { None };
                found = Some(Self { window: window.clone(), element: item, range, youtube });
            }
            found
        }
    }

    fn youtube_step(&self, button: &IUIAutomationElement, target: f32, bar: &mut Option<VolumeBar>) -> Option<f32> {
        let pause = |ms| std::thread::sleep(Duration::from_millis(ms));
        unsafe {
            let level = || self.range.CurrentValue().ok().filter(|v| (0.0..=100.0).contains(v)).map(|v| v.round() as i32);
            let before = level()?;
            let step = ((target.clamp(0.0, 1.0) * 100.0).round() as i32 - before).clamp(-10, 10);
            if step == 0 {
                return Some(before as f32 / 100.0);
            }
            let r = button.CurrentBoundingRectangle().ok()?;
            if r.right - r.left < 12 || r.bottom <= r.top {
                return None;
            }
            let opening = bar.is_none();
            let bar = bar.get_or_insert_with(|| VolumeBar { window: self.window.clone(), button: r });
            if r != bar.button {
                return None;
            }
            for i in 0..32 {
                if opening || i > 0 {
                    let mut p = bar.center();
                    p.x += i % 8 - 4;
                    bar.send(p, 0, true)?;
                    pause(16);
                }
                let slider = self.element.CurrentBoundingRectangle().ok()?;
                let Some(point) = volume_point(r, slider) else { continue };
                bar.send(point, 0, true)?;
                pause(22);
                let next = self.element.CurrentBoundingRectangle().ok()?;
                if button.CurrentBoundingRectangle().ok()? != r || level()? != before {
                    return None;
                }
                // A new drag may overlap the previous hide animation. In this
                // case reopen the control before issuing any wheel event.
                if volume_point(r, next) != Some(point) || next.right < slider.right {
                    continue;
                }
                bar.send(point, 0, true)?;
                bar.send(point, step * 12, false)?;
                for _ in 0..20 {
                    pause(12);
                    let actual = level()?;
                    if actual != before {
                        return (actual == before + step).then_some(actual as f32 / 100.0);
                    }
                }
                return None;
            }
            None
        }
    }

    fn access(&self, set: Option<f32>) -> Option<f32> {
        self.adjust(set, &mut None)
    }

    fn adjust(&self, set: Option<f32>, bar: &mut Option<VolumeBar>) -> Option<f32> {
        let w = &self.window;
        if wins::pid(util::hwnd(w.hwnd)) != w.pid || wins::title(w.hwnd) != w.title {
            return None;
        }
        unsafe {
            if !self.element.CurrentIsEnabled().ok()?.as_bool() || !volume_label(&self.element.CurrentName().ok()?.to_string()) || self.range.CurrentIsReadOnly().ok()?.as_bool() {
                return None;
            }
            let (lo, hi) = (self.range.CurrentMinimum().ok()?, self.range.CurrentMaximum().ok()?);
            if !lo.is_finite() || !hi.is_finite() || hi <= lo {
                return None;
            }
            if let Some(v) = set {
                if !v.is_finite() {
                    return None;
                }
                if let Some(button) = &self.youtube {
                    if lo != 0.0 || hi != 100.0 {
                        return None;
                    }
                    return self.youtube_step(button, v, bar);
                }
                // Twitch publishes percentages via aria-valuenow, but its HTML
                // input accepts fractions. Writing e.g. 38 would clamp to 100%.
                let twitch = self.element.CurrentAutomationId().ok()?.to_string().starts_with("player-volume-slider-");
                if !twitch && hi > 1.0 && (w.title.to_lowercase().contains(" - twitch") || self.element.CurrentClassName().ok()?.to_string().split_whitespace().any(|name| name == "tw-range")) {
                    // A changed Twitch control must not receive percentages as fractions.
                    return None;
                }
                let normalized = f64::from(v.clamp(0.0, 1.0));
                self.range.SetValue(if twitch { normalized } else { lo + normalized * (hi - lo) }).ok()?;
                if twitch {
                    let expected = (normalized * (hi - lo) + lo).round();
                    for _ in 0..10 {
                        std::thread::sleep(Duration::from_millis(15));
                        if (self.range.CurrentValue().ok()? - expected).abs() < 0.5 {
                            break;
                        }
                    }
                }
            }
            let value = ((self.range.CurrentValue().ok()? - lo) / (hi - lo)) as f32;
            value.is_finite().then(|| value.clamp(0.0, 1.0))
        }
    }
}

pub(crate) fn client() -> Option<IUIAutomation2> {
    unsafe {
        // A normal UIA write focuses the remote slider, which dismisses Home
        // and breaks mouse capture. Only use a client that can leave focus alone.
        let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        uia.SetAutoSetFocus(false).ok()?;
        uia.SetConnectionTimeout(500).ok()?;
        uia.SetTransactionTimeout(500).ok()?;
        Some(uia)
    }
}

/// COM calls stay on a dedicated thread. While the panel is closed it sleeps.
pub fn start(post: Post<(Source, Option<f32>)>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    util::thread("player volume", move || {
        let mut uia = None;
        let mut watching = None;
        let mut control: Option<Control> = None;
        let mut pending = None;
        let mut bar = None;
        loop {
            let command = if pending.is_some() {
                None
            } else if watching.is_none() {
                let Ok(c) = rx.recv() else { break };
                Some(c)
            } else {
                // Keep one bar open across a burst of slider changes.
                match rx.recv_timeout(Duration::from_millis(if bar.is_some() { 220 } else { 1000 })) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) if bar.is_some() => {
                        bar = None;
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => None,
                }
            };
            let mut set = pending.take();
            for c in command.into_iter().chain(rx.try_iter()) {
                match c {
                    Cmd::Watch(source) => {
                        bar = None;
                        watching = source;
                        control = None;
                        set = None;
                    }
                    Cmd::Set(source, v) if watching.as_ref() == Some(&source) => {
                        set = Some(v);
                    }
                    _ => {}
                }
            }
            let Some(source) = &watching else { continue };
            if uia.is_none() {
                uia = client();
            }
            // Never redirect a drag to a different slider if the original disappeared.
            if control.is_none() && set.is_none() {
                control = uia.as_ref().and_then(|u| Control::find(u, source));
            }
            let value = control.as_ref().and_then(|c| c.adjust(set, &mut bar));
            if let (Some(goal), Some(actual)) = (set, value) {
                if bar.is_some() && (goal.clamp(0.0, 1.0) - actual).abs() > 0.0051 {
                    pending = Some(goal);
                    continue;
                }
            }
            if value.is_none() {
                bar = None;
            }
            let value = value.or_else(|| control.as_ref().filter(|c| c.youtube.is_some() && set.is_some())?.access(None));
            if value.is_none() {
                control = None;
            }
            post((source.clone(), value));
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_target_the_visible_volume_bar_on_the_same_row() {
        let speaker = RECT { left: -1500, top: 998, right: -1460, bottom: 1039 };
        let slider = RECT { left: -1460, right: -1408, ..speaker };
        let point = volume_point(speaker, slider).unwrap();
        assert_eq!(point, POINT { x: -1445, y: 1018 });
        assert_eq!(coords(point).0 as i16, -1445);
        assert_eq!((coords(point).0 >> 16) as i16, 1018);
        assert_eq!(volume_point(speaker, RECT::default()), None);
        assert_eq!(volume_point(speaker, RECT { right: -1454, ..slider }), None);
        assert_eq!(volume_point(speaker, RECT { bottom: 1010, ..slider }), None);
        assert_eq!(volume_point(speaker, RECT { left: -1437, ..slider }), None);
        assert!(has_class("ytp-volume-panel ytp-volume-control-hover", "ytp-volume-panel"));
        assert!(!has_class("ytp-volume-panel-extra", "ytp-volume-panel"));
    }

    #[test]
    fn only_the_matching_tab_and_the_volume_control() {
        let t = Source { key: 1, app: "chrome".into(), title: "a live stream".into(), artist: "streamer".into() };
        let mut w = wins::Win { hwnd: 1, title: "streamer - Twitch - Google Chrome".into(), aumid: "Chrome".into(), exe: r"C:\Chrome\chrome.exe".into(), pid: 1, minimized: false, monitor: 1 };
        assert!(t.matches(&w));
        w.title = "Another stream - Twitch - Google Chrome".into();
        assert!(!t.matches(&w));
        w.title = "A live stream - Google Chrome".into();
        assert!(t.matches(&w));
        w.title = "A live\u{200b} stream - YouTube - Google Chrome".into();
        assert!(t.matches(&w));
        w.title = "A live stream replay - YouTube - Google Chrome".into();
        assert!(!t.matches(&w));
        assert!(volume_label("Change volume") && volume_label("Громкость (M)"));
        assert!(!volume_label("Change progress") && !volume_label("Microphone volume"));
    }

    #[test]
    #[ignore = "needs the local test player fixture in a separate Chrome window"]
    fn set_test_player_volume() {
        let marker = "Smooth test player 21C7";
        let source = Source { key: 1, app: "chrome".into(), title: marker.to_lowercase(), artist: String::new() };
        let (tx, rx) = channel();
        let worker = start(std::sync::Arc::new(move |v| {
            let _ = tx.send(v);
        }));
        worker.send(Cmd::Watch(Some(source.clone()))).unwrap();
        let read = || rx.recv_timeout(Duration::from_secs(5)).unwrap().1;
        let mut initial = read();
        for _ in 0..4 {
            if initial.is_some() {
                break;
            }
            initial = read();
        }
        assert_eq!(initial, Some(0.37));
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let front = wins::foreground();
        let panel = unsafe { CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("Smooth test panel"), WS_POPUP | WS_VISIBLE, -24000, -24000, 50, 50, None, None, None, None).unwrap() };
        util::foreground(panel);
        assert_eq!(wins::foreground(), util::id(panel));
        worker.send(Cmd::Set(source, 0.63)).unwrap();
        let mut changed = false;
        for _ in 0..100 {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            if wins::Lister::default().list(false).iter().any(|(w, _)| w.title.starts_with(&format!("{marker} changed 63"))) {
                changed = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(250));
        let retained = wins::foreground() == util::id(panel);
        unsafe {
            if retained {
                let _ = SetForegroundWindow(util::hwnd(front));
            }
            DestroyWindow(panel).unwrap();
        }
        assert!(changed, "test player did not receive the new value");
        assert!(retained, "slider took focus away from the test panel");
    }

    #[test]
    #[ignore = "needs the local ARIA slider fixture in a separate Chrome window"]
    fn change_aria_volume() {
        let source = Source { key: 1, app: "chrome".into(), title: "smooth test player 21c7 wheel".into(), artist: String::new() };
        let (tx, rx) = channel();
        let worker = start(std::sync::Arc::new(move |v| {
            let _ = tx.send(v);
        }));
        worker.send(Cmd::Watch(Some(source.clone()))).unwrap();
        let read = || rx.recv_timeout(Duration::from_secs(5)).unwrap().1;
        let mut initial = read();
        for _ in 0..4 {
            if initial.is_some() {
                break;
            }
            initial = read();
        }
        assert_eq!(initial, Some(0.49));
        let front = wins::foreground();
        for goal in [0.46, 0.13, 0.49] {
            worker.send(Cmd::Set(source.clone(), goal)).unwrap();
            assert_eq!(read(), Some(goal));
        }
        for goal in [0.45, 0.41, 0.38, 0.36, 0.29] {
            worker.send(Cmd::Set(source.clone(), goal)).unwrap();
        }
        assert_eq!(read(), Some(0.29));
        assert_eq!(wins::foreground(), front);
    }
    #[test]
    #[ignore = "changes an open YouTube video's volume briefly, then restores it"]
    fn open_youtube_volume_round_trip() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
        let windows = wins::Lister::default().list(false).into_iter().map(|(w, _)| w).collect::<Vec<_>>();
        let mut tabs = windows.iter().filter(|w| util::file_stem(&w.exe).eq_ignore_ascii_case("chrome")).filter_map(|w| crate::media::youtube::caption(&w.title));
        let title = tabs.next().expect("open a YouTube video in Chrome").to_lowercase();
        assert!(tabs.next().is_none(), "multiple YouTube windows");
        let source = Source { key: 1, app: "chrome".into(), title, artist: String::new() };
        let uia = client().unwrap();
        let c = Control::find(&uia, &source).expect("no volume control");
        assert!(c.youtube.is_some());
        let (tx, rx) = channel();
        let worker = start(std::sync::Arc::new(move |v| {
            let _ = tx.send(v);
        }));
        worker.send(Cmd::Watch(Some(source.clone()))).unwrap();
        let read = || rx.recv_timeout(Duration::from_secs(5)).ok().and_then(|v| v.1);
        let initial = read().unwrap();
        assert_eq!(c.access(None), Some(initial));
        assert!(initial > 0.15);
        let goal = ((initial * 100.0).round() - 12.0) / 100.0;
        let front = wins::foreground();
        worker.send(Cmd::Set(source.clone(), goal)).unwrap();
        let changed = read();
        let observed = c.access(None);
        for attempt in 0..3 {
            if c.access(None) == Some(initial) {
                break;
            }
            if c.access(None).is_none() {
                break;
            }
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(500));
            }
            let _ = worker.send(Cmd::Set(source.clone(), initial));
            let _ = read();
        }
        let restored = c.access(None);
        let _ = worker.send(Cmd::Watch(None));
        eprintln!("Initial {initial}, requested {goal}, result {changed:?}, observed {observed:?}, restored {restored:?}");
        assert_eq!(restored, Some(initial));
        assert_eq!(observed, Some(goal));
        assert_eq!(changed, Some(goal));
        assert_eq!(wins::foreground(), front);
    }

    #[test]
    #[ignore = "read-only check against an open Spotify player"]
    fn read_spotify_volume() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
        let source = Source { key: 1, app: "spotify.exe".into(), title: String::new(), artist: String::new() };
        let uia = client().unwrap();
        let c = Control::find(&uia, &source).expect("Spotify slider");
        assert!((0.0..=1.0).contains(&c.access(None).unwrap()));
    }
}
