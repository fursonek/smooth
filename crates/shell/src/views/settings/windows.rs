//! The pages about Windows itself: what Smooth can change is changed here, and the rest is a click away.
use super::super::bar::{battery_glyph, device_color, device_glyph, net_glyph, percent as hundredths, volume_glyph};
use super::super::quick;
use super::*;
use crate::pc::Do;
use smooth_core::i18n::pair;
use smooth_platform::power::Mode;

/// What the buttons of a row say and do. The first one is next to the words.
pub type Buttons<'x> = &'x [(&'x str, Kind, Act)];

/// A network, a device or a battery, which comes and goes.
pub struct Thing<'x> {
    pub glyph: char,
    pub title: &'x str,
    pub sub: &'x str,
    pub warn: bool,
    pub lit: bool,
    pub battery: Option<(u8, bool)>,
}
impl<'x> Thing<'x> {
    pub fn new(glyph: char, title: &'x str, sub: &'x str) -> Self {
        Thing { glyph, title, sub, warn: false, lit: false, battery: None }
    }
}

pub fn size_name((w, h): (u32, u32)) -> String {
    format!("{w} × {h}")
}
pub fn scale_name(s: &smooth_platform::display::Screen, p: u32) -> String {
    if p == s.best {
        format!("{} (recommended)", percent(p))
    } else {
        percent(p)
    }
}
pub fn idle_name(seconds: u32) -> String {
    match seconds {
        0 => tr("Never").into(),
        60 => "1 minute".into(),
        3600 => "1 hour".into(),
        s if s % 3600 == 0 => format!("{} hours", s / 3600),
        s if s % 60 == 0 && s < 3600 => format!("{} minutes", s / 60),
        s => smooth_core::i18n::span(s as i64),
    }
}

impl List<'_, '_, '_> {
    /// They are no settings, so nobody finds them among those.
    pub fn thing(&mut self, t: Thing, buttons: Buttons) {
        let Some((r, mut q)) = self.plate(&t) else { return };
        let (c, ui) = (self.ui.c, &mut *self.ui);
        for (label, kind, act) in buttons.iter().rev() {
            let w = ui.p.measure(label, 13.0, 600) + 28.0;
            ui.button(q.cut_right(w).center(w, 32.0), None, label, *kind, act.clone()).detail = t.title.into();
            q.cut_right(8.0);
        }
        if let Some((percent, charging)) = t.battery {
            ui.right(&smooth_core::i18n::percent(percent), q.cut_right(48.0), 13.0, 600, device_color(percent, charging, &c));
            q.cut_right(8.0);
        }
        words(ui, r, q, &t);
    }
    /// The background of such a row, and the room right of its symbol.
    pub fn plate(&mut self, t: &Thing) -> Option<(Rect, Rect)> {
        if self.find.is_some() {
            return None;
        }
        let r = self.a.cut_top(if t.sub.is_empty() { 50.0 } else { 62.0 }).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.plate(r, ROW_RADIUS, c.card);
        let mut q = r.inset(ROW_PAD, 0.0);
        self.ui.p.icon(t.glyph, q.cut_left(20.0), 16.0, if t.lit { c.accent } else { c.dim });
        q.cut_left(14.0);
        Some((r, q))
    }
    /// A slider with room to be set exactly.
    pub fn level(&mut self, title: &str, sub: &str, glyph: char, at: f32, label: &str, slide: Slide) {
        let Some(q) = self.row(title, sub, 360.0) else { return };
        self.ui.slider(rect(q.right() - 358.0, q.cy() - 15.0, 292.0, 30.0), at, Some(glyph), &pair(title, sub), slide);
        let color = self.ui.c.text;
        self.ui.right(label, rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
    }
    /// One of several, with its whole row to click on.
    pub fn one_of(&mut self, label: &str, on: bool, act: Act) {
        if self.find.is_some() {
            return;
        }
        let r = self.a.cut_top(46.0).inset(0.0, 2.0);
        if !self.dry {
            quick::choice(self.ui, r, label, on, act);
        }
    }
    /// What is changed elsewhere: in WinRust's settings where they have a page for it, or else in those of Windows.
    pub fn more(&mut self, title: &str, sub: &str, page: &str) {
        self.button(title, sub, tr("Open"), Act::Url(format!("ms-settings:{page}")));
    }
    /// What WinRust's page does not have, although it stands in for that of Windows.
    pub fn by_windows(&mut self, title: &str, sub: &str, page: &str) {
        self.button(title, sub, tr("Open"), Act::Jump(format!("ms-settings:{page}"), String::new()));
    }
    /// Only the open page is kept up to date on these, so a search leads there.
    pub fn there(&mut self, title: &str, p: Page) {
        if self.find.is_some() {
            self.button(title, "", tr("Open"), Act::Open(What::Settings(p)));
        }
    }
}

fn words(ui: &mut Ui, r: Rect, q: Rect, t: &Thing) {
    let c = ui.c;
    if t.sub.is_empty() {
        return ui.text(t.title, q, 13.5, 400, c.text);
    }
    ui.text(t.title, rect(q.x, r.y + 9.0, q.w, 20.0), 13.5, if t.lit { 600 } else { 400 }, c.text);
    ui.text(t.sub, rect(q.x, r.y + 29.0, q.w, 18.0), 12.0, 400, if t.warn { c.warn } else { c.faint });
}

pub fn display(l: &mut List) {
    let st = l.ui.st;
    if let Some(t) = &st.pc.trial {
        let left = t.until.saturating_duration_since(std::time::Instant::now()).as_secs_f32().ceil() as u32;
        let sub = format!("Without an answer it goes back in {left} s");
        let t = Thing { lit: true, ..Thing::new(g::SCREEN, "Does this look right?", &sub) };
        l.thing(t, &[("Go back", Kind::Normal, Act::Pc(Do::Back)), ("Keep it", Kind::Primary, Act::Pc(Do::Keep))]);
    }
    if !st.screens.is_empty() {
        l.section(tr("Brightness"));
    }
    let all = st.cfg.quick.all_screens;
    let here = st.screens.iter().find(|s| s.monitor == l.ui.ctx.monitor).or(st.screens.first());
    for s in st.screens.iter().filter(|s| !all || here.is_some_and(|h| h.monitor == s.monitor)) {
        let name = st.displays.iter().find(|d| d.monitor == s.monitor).map_or("", |d| &d.name);
        let sub = match st.screens.len() {
            1 => "",
            _ if all => tr("All screens"),
            _ => name,
        };
        l.level(tr("Brightness"), sub, g::SUN, s.level, &hundredths(s.level), Slide::Brightness(s.monitor));
    }
    if st.screens.len() > 1 {
        l.toggle(tr("One brightness slider for all screens"), "", all, |c| c.quick.all_screens ^= true);
    }
    for s in &st.pc.screens {
        let n = st.displays.iter().find(|d| d.monitor == s.monitor).map_or(s.label.as_str(), |d| &d.name);
        l.section("Picture");
        let sub = if st.pc.screens.len() > 1 { n } else { "" };
        l.select("Resolution", sub, &size_name(s.size), 90.0, Menu::Resolution(s.device.clone()));
        if s.rates.len() > 1 {
            l.select("Refresh rate", sub, &format!("{} Hz", s.rate), 90.0, Menu::Rate(s.device.clone()));
        }
        if let Some(p) = s.scale {
            l.select("Size of text and apps", sub, &scale_name(s, p), 150.0, Menu::Scale(s.device.clone()));
        }
    }
    if st.pc.plugged > 1 {
        use smooth_platform::display::Together;
        l.section("Several screens");
        let items = [("Only the first", Together::First), ("Duplicate", Together::Same), ("Extend", Together::Wide), ("Only the second", Together::Second)];
        l.choose("Use them", "", &items.map(|(name, t)| (name.to_string(), st.pc.together == Some(t), Act::Pc(Do::Together(t)))));
    }
    l.section("Colours");
    if let Some(on) = st.night {
        l.switch(tr("Night light"), "Warmer colours for the evening", on, Act::Night(!on));
    }
    l.switch(tr("Dark mode"), "For Windows and the apps that follow it", st.all_dark, Act::AllDark(!st.all_dark));
    l.section("More about the display");
    l.by_windows("Main screen, arrangement, HDR and rotation", "", "display");
    l.by_windows("Hours of the night light", "", "nightlight");
}

pub fn sound(l: &mut List) {
    let st = l.ui.st;
    let s = &st.sound;
    l.section(tr("Volume"));
    let label = if s.muted { tr("Muted").to_string() } else { hundredths(s.volume) };
    l.level(tr("Volume"), "", volume_glyph(st), if s.muted { 0.0 } else { s.volume }, &label, Slide::Volume);
    l.switch(tr("Mute"), "", s.muted, Act::Mute);
    match s.quiet {
        Some(on) => l.switch(tr("Mute microphones"), "All of them, for every program", on, Act::Quiet(!on)),
        None => l.there(tr("Mute microphones"), Page::Sound),
    }
    if !s.devices.is_empty() {
        l.section(tr("Play through"));
    }
    l.there(tr("Play through"), Page::Sound);
    for d in &s.devices {
        l.one_of(&d.name, d.id == s.device, Act::Output(d.id.clone()));
    }
    l.section(tr("Apps"));
    l.there("Volume of each app", Page::Sound);
    if l.find.is_none() {
        let r = l.a.cut_top(quick::session_height(st) + 14.0).inset(0.0, 3.0);
        if !l.dry {
            let card = l.ui.c.card;
            l.ui.plate(r, ROW_RADIUS, card);
            quick::sessions(l.ui, r.inset(ROW_PAD - 4.0, 4.0));
        }
    }
    l.section("More about sound");
    l.more("Devices", "Microphones, and the settings of each device", "sound");
    l.by_windows("Output of each app", "Windows can send each one to another device", "apps-volume");
}

pub fn network(l: &mut List) {
    let st = l.ui.st;
    let n = &st.net;
    l.section(tr("Network"));
    let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
    l.thing(Thing { glyph: net_glyph(st), title: name, sub: if n.online { tr("Connected") } else { "" }, warn: false, lit: n.online, battery: None }, &[]);
    if let Some(on) = n.airplane {
        l.switch(tr("Airplane mode"), "", on, Act::Airplane(!on));
    }
    match n.hotspot {
        Some(on) => l.switch(tr("Hotspot"), "Share this connection with other devices", on, Act::Hotspot(!on)),
        None => l.there(tr("Hotspot"), Page::Network),
    }
    if let Some(on) = n.wifi {
        l.section("Wi-Fi");
        l.switch("Wi-Fi", "", on, Act::Wifi(!on));
        if on {
            networks(l);
        }
    }
    l.section("VPN");
    for v in &n.vpns {
        let busy = n.dialing.as_ref().filter(|(name, _)| *name == v.name).map(|(_, connect)| quick::under_way(*connect));
        let sub = busy.unwrap_or(if v.connected { tr("Connected") } else { tr("Not connected") });
        let t = Thing { glyph: g::VPN, title: &v.name, sub, warn: false, lit: v.connected, battery: None };
        let button = (if v.connected { tr("Disconnect") } else { tr("Connect") }, Kind::Normal, Act::Vpn(v.name.clone(), !v.connected));
        l.thing(t, if busy.is_some() { &[] } else { std::slice::from_ref(&button) });
    }
    l.by_windows("Add or change a VPN", "", "network-vpn");
    super::care::addresses(l);
    super::care::proxy(l);
    l.section("More about the network");
    l.more("All adapters", "", "network");
    l.by_windows("Name and password of the hotspot", "", "network-mobilehotspot");
}

fn networks(l: &mut List) {
    let st = l.ui.st;
    let n = &st.net;
    if n.blocked {
        return l.button(tr("Windows hides the network list"), tr("Allow location access for desktop apps"), tr("Open settings"), Act::Url("ms-settings:privacy-location".into()));
    }
    for w in &n.networks {
        let is = |o: &Option<String>| o.as_deref() == Some(&w.ssid);
        let (joining, failed, asks) = (is(&n.joining), is(&n.failed) && !w.connected, is(&st.wifi_ask));
        let forget = is(&st.wifi_forget);
        let sub = match () {
            _ if joining => tr("Connecting…"),
            _ if forget => tr("Forget this network?"),
            _ if w.connected => tr("Connected"),
            _ if failed => tr("Could not connect"),
            _ if w.known => "Saved",
            _ if w.secure => "Asks for a password",
            _ => "Open to everybody",
        };
        let t = Thing { glyph: g::WIFI[(w.signal as usize / 25).clamp(1, 4)], title: &w.ssid, sub, warn: failed && !joining && !forget, lit: w.connected, battery: None };
        if asks && !joining {
            password(l, &t);
            continue;
        }
        let mut b = vec![];
        if forget {
            b.push((tr("Cancel"), Kind::Normal, Act::AskForget(None)));
            b.push((tr("Forget"), Kind::Primary, Act::Forget(w.ssid.clone())));
        } else if !joining {
            if w.known {
                b.push((tr("Forget"), Kind::Quiet, Act::AskForget(Some(w.ssid.clone()))));
            }
            b.push(if w.connected { (tr("Disconnect"), Kind::Normal, Act::Disconnect) } else { (tr("Connect"), Kind::Normal, Act::Connect(w.ssid.clone(), w.secure && !w.known)) });
        }
        l.thing(t, &b);
    }
    if n.networks.is_empty() {
        l.note(tr("Looking for networks…"));
    } else if l.find.is_none() {
        let (label, act) = if n.scanning { (tr("Refreshing…"), Act::None) } else { (tr("Refresh"), Act::RefreshWifi) };
        l.button("Networks nearby", "", label, act);
    }
}

/// The password is typed in the row of its network, where nothing else moves.
fn password(l: &mut List, t: &Thing) {
    let Some((r, mut q)) = l.plate(t) else { return };
    let ui = &mut *l.ui;
    let label = tr("Connect");
    let w = ui.p.measure(label, 13.0, 600) + 28.0;
    ui.button(q.cut_right(w).center(w, 32.0), None, label, Kind::Primary, Act::Submit(Field::WifiPassword)).detail = t.title.into();
    q.cut_right(4.0);
    let show = ui.st.wifi_show;
    ui.icon_button(q.cut_right(34.0).center(32.0, 32.0), if show { g::HIDE } else { g::SEE }, tr("Show password"), Act::ShowPassword).role = Role::Toggle(show);
    q.cut_right(4.0);
    ui.field(q.cut_right(230.0).center(230.0, 34.0), Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
    q.cut_right(8.0);
    words(ui, r, q, t);
}

pub fn bluetooth(l: &mut List) {
    let st = l.ui.st;
    let n = &st.net;
    l.section("Bluetooth");
    match n.bluetooth {
        Some(on) => l.switch("Bluetooth", "", on, Act::Bluetooth(!on)),
        None => l.note("This computer has no Bluetooth, or Windows does not tell about it."),
    }
    if n.bluetooth == Some(true) {
        l.button("Add a device", "", tr("Open"), Act::Url(quick::DEVICES.into()));
    }
    if !n.devices.is_empty() {
        l.section("Paired devices");
    }
    for d in &n.devices {
        let (sub, warn) = match n.asked(d) {
            Some(a) if !a.failed => (quick::under_way(a.connect), false),
            Some(a) => (if a.connect { tr("Could not connect") } else { tr("That did not work") }, true),
            None => (if d.connected { tr("Connected") } else { tr("Paired") }, false),
        };
        // Windows lets only headphones and speakers be asked. The others connect by themselves.
        let button = quick::device(st, d).and_then(|act| match act {
            Act::Device(_, connect) => Some((if connect { tr("Connect") } else { tr("Disconnect") }, Kind::Normal, act)),
            _ => None,
        });
        let t = Thing { glyph: device_glyph(d.kind), title: &d.name, sub: &quick::charging(sub, d), warn, lit: d.connected, battery: d.battery.map(|b| (b, d.charging)) };
        l.thing(t, button.as_slice());
    }
    if !n.others.is_empty() {
        l.section("With a receiver or cable");
    }
    for d in &n.others {
        let how = if d.via.is_empty() { tr("Connected") } else { d.via };
        l.thing(Thing { glyph: device_glyph(d.kind), title: &d.name, sub: &quick::charging(how, d), warn: false, lit: true, battery: d.battery.map(|b| (b, d.charging)) }, &[]);
    }
    l.section("More about devices");
    l.more("All devices", "See more about them, or remove one", "bluetooth");
}

pub fn power(l: &mut List) {
    let st = l.ui.st;
    if st.battery.is_some() || st.mode.is_some() {
        l.section(tr("Power"));
    }
    if let Some(b) = &st.battery {
        l.thing(Thing { glyph: battery_glyph(b), title: &smooth_core::i18n::percent(b.percent), sub: &quick::battery(b), warn: false, lit: true, battery: None }, &[]);
    }
    if let Some(m) = st.mode {
        let items = [Mode::Efficiency, Mode::Balanced, Mode::Performance].map(|x| (quick::mode_name(x).to_string(), x == m, Act::Mode(x)));
        l.choose(tr("Mode"), "", &items);
    }
    if !st.plans.is_empty() {
        l.section(tr("Plan"));
        l.there(tr("Plan"), Page::Power);
    }
    for p in &st.plans {
        l.one_of(&p.name, p.active, Act::Plan(p.id));
    }
    if let Some(i) = &st.pc.idle {
        l.section("When nobody is there");
        for (battery, when) in [(false, "Plugged in"), (true, "On battery")].into_iter().filter(|x| !x.0 || st.battery.is_some()) {
            let sub = if st.battery.is_some() { when } else { "" };
            l.select("Turn the screen off after", sub, &idle_name(i.screen[battery as usize]), 90.0, Menu::Idle(false, battery));
            l.select("Sleep after", sub, &idle_name(i.sleep[battery as usize]), 90.0, Menu::Idle(true, battery));
        }
    } else {
        l.there("Sleep", Page::Power);
    }
    l.section("Speed");
    l.toggle("Quiet background programs", "Minimised programs save power, unless they play something", st.cfg.games.quiet, |c| c.games.quiet ^= true);
    super::care::speed(l);
    l.section("More about power");
    l.by_windows("Lid, power button and hibernation", "", "powersleep");
    if st.battery.is_some() {
        l.more("Battery saver and battery use", "", "batterysaver");
    }
}

/// What has no page here. Each opens where it can be changed.
pub fn more(l: &mut List) {
    l.section(tr("Apps"));
    l.more("Apps that start with Windows", "", "startupapps");
    l.section("Desktop");
    l.by_windows("Lock screen", "", "lockscreen");
    l.more("Colours of Windows", "", "personalization-colors");
    l.section("System");
    l.more("About this computer", "", "about");
    l.section("Devices");
    l.more("Printers and scanners", "", "printers");
    l.more("Mouse", "", "mousetouchpad");
    l.more("Keyboard", "", "typing");
    l.section("You and this computer");
    l.more("Accounts and sign-in", "", "yourinfo");
    l.more("Date and time", "", "dateandtime");
    l.more("Language and region", "", "regionlanguage");
    l.more("Accessibility", "Larger text, magnifier, captions", "easeofaccess");
    l.section("Everything else");
    // Past WinRust, which would take the place of these.
    l.by_windows("All settings of Windows", "In its own window", "");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_core::edit::TextBox;
    use smooth_platform::net::Wifi;

    fn page(st: &State, p: Page) -> Out {
        Easel::new().draw(st, screen(1080.0), (600.0, 3000.0), |ui| body(ui, p))
    }
    #[test]
    fn windows_comes_first_and_every_page_can_be_reached_on_a_low_screen() {
        assert!(Page::FIRST.windows());
        assert!(Page::ALL.is_sorted_by_key(|p| !p.windows()));
        let st = state();
        for h in [1080.0, 600.0] {
            let ctx = screen(h);
            let size = (W, H.min(h - 90.0));
            let mut found = vec![];
            // On a low screen the pages about Smooth are behind one row, and so are the others from there.
            for p in [Page::FIRST, Page::General] {
                let out = Easel::new().draw(&st, ctx, size, |ui| draw(ui, p));
                for s in &out.spots {
                    let Act::Open(What::Settings(to)) = s.act else { continue };
                    assert!(s.r.h >= 18.0 && s.r.bottom() <= size.1, "{h} {to:?}");
                    found.push(to);
                }
                assert!(found.contains(&Page::FIRST) && found.contains(&Page::General));
            }
            assert!(pages(&st).iter().all(|p| found.contains(p)), "{h}");
        }
    }
    #[test]
    fn a_network_asks_for_its_password_only_when_it_needs_one() {
        let mut st = state();
        let wifi = |ssid: &str, known, connected| Wifi { ssid: ssid.into(), signal: 80, secure: true, known, connected, profile: String::new() };
        st.net.wifi = Some(true);
        st.net.networks = vec![wifi("Mine", true, true), wifi("Saved", true, false), wifi("New", false, false)];
        let out = page(&st, Page::Network);
        let asks = |name: &str| out.spots.iter().find_map(|s| if let Act::Connect(n, ask) = &s.act { (n == name).then_some(*ask) } else { None });
        assert_eq!((asks("Mine"), asks("Saved"), asks("New")), (None, Some(false), Some(true)));
        // Forgetting is asked about first.
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Forget(_))));
        st.wifi_forget = Some("Mine".into());
        assert!(page(&st, Page::Network).spots.iter().any(|s| matches!(&s.act, Act::Forget(n) if n == "Mine")));
        st.wifi_ask = Some("New".into());
        let out = page(&st, Page::Network);
        assert_eq!(out.spots.iter().filter(|s| matches!(s.act, Act::Submit(Field::WifiPassword))).count(), 1);
        // While it is off there is nothing to join.
        st.net.wifi = Some(false);
        assert!(!page(&st, Page::Network).spots.iter().any(|s| matches!(s.act, Act::Connect(..) | Act::Disconnect)));
    }
    #[test]
    fn a_page_is_as_high_when_measured_as_when_painted() {
        let st = state();
        for p in Page::ALL.into_iter().filter(|p| p.windows()) {
            Easel::new().draw(&st, screen(1080.0), (600.0, 3000.0), |ui| {
                let a = rect(0.0, 0.0, 600.0, 3000.0);
                assert_eq!(fill(ui, a, true, p), fill(ui, a, false, p), "{p:?}");
            });
        }
    }
    #[test]
    fn a_search_finds_the_switch_and_not_the_networks() {
        let mut st = state();
        st.net.wifi = Some(true);
        st.net.networks = vec![Wifi { ssid: "Airplane".into(), signal: 80, secure: true, known: false, connected: false, profile: String::new() }];
        st.net.airplane = Some(false);
        st.drafts.insert(Field::Find, TextBox::new("airplane"));
        let out = page(&st, Page::Display);
        assert!(out.spots.iter().any(|s| matches!(s.act, Act::Airplane(true))));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Connect(..))));
    }
    #[test]
    fn only_what_is_chosen_is_installed_and_nothing_while_it_runs() {
        use crate::pc::Step;
        use smooth_core::updates::App;
        let mut st = state();
        let has = |st: &State, d: Do| page(st, Page::Update).spots.iter().filter(|s| matches!(&s.act, Act::Pc(x) if *x == d)).count();
        st.pc.updates.at = Some(1);
        st.pc.updates.apps = ["a", "b"].map(|i| App { id: i.into(), name: i.into(), ..Default::default() }).into();
        assert_eq!((has(&st, Do::Look), has(&st, Do::InstallApps), has(&st, Do::Choose("a".into()))), (1, 0, 1));
        st.pc.updates.chosen.insert("a".into());
        assert_eq!((has(&st, Do::InstallApps), has(&st, Do::InstallWindows)), (1, 0));
        st.pc.updates.steps.insert("a".into(), Step::Runs);
        assert_eq!((has(&st, Do::InstallApps), has(&st, Do::StopApps), has(&st, Do::Choose("a".into()))), (0, 1, 0));
        // They are no settings, so a search leaves them out.
        st.drafts.insert(Field::Find, TextBox::new("look for updates"));
        assert_eq!((has(&st, Do::Look), has(&st, Do::Choose("b".into()))), (1, 0));
    }
    #[test]
    fn what_is_still_needed_or_blocked_by_others_cannot_be_blocked() {
        use smooth_platform::shells::{Shell, State as Blocked};
        let mut st = state();
        let blocks = |st: &State, s: Shell| page(st, Page::Power).spots.iter().filter(|x| matches!(x.act, Act::Pc(Do::Block(y, _)) if y == s)).count();
        st.pc.speed = Some(crate::pc::Speed { shells: vec![(Shell::Start, Blocked::Free), (Shell::Search, Blocked::ByOther)], ..Default::default() });
        st.cfg.search.windows_start = false;
        assert_eq!((blocks(&st, Shell::Start), blocks(&st, Shell::Search)), (1, 0));
        // The Windows key opens it.
        st.cfg.search.windows_start = true;
        assert_eq!(blocks(&st, Shell::Start), 0);
        // But whoever has blocked it can take that back.
        st.pc.speed.as_mut().unwrap().shells[0].1 = Blocked::Blocked;
        assert_eq!(blocks(&st, Shell::Start), 1);
    }
    #[test]
    fn a_firewall_can_only_be_switched_on() {
        use smooth_platform::security::{Health, Security};
        let mut st = state();
        let offers = |st: &State| page(st, Page::Security).spots.iter().filter(|s| matches!(s.act, Act::Pc(Do::Firewall))).count();
        let s = Security { virus: Health::Good, firewall: Health::Good, asks: Health::Good, signatures: None, secure_boot: None, isolated: None };
        st.pc.security = Some(s);
        assert_eq!(offers(&st), 0);
        st.pc.security.as_mut().unwrap().firewall = Health::Poor;
        assert_eq!(offers(&st), 1);
    }
    #[test]
    fn only_games_can_be_made_borderless() {
        use smooth_platform::wins::Win;
        let mut st = state();
        let win = |hwnd, exe: &str| Win { hwnd, title: "x".into(), aumid: String::new(), exe: exe.into(), pid: 0, minimized: false, monitor: 0 };
        st.wins = vec![win(1, r"C:\Brave\brave.exe"), win(2, r"D:\Steam\steamapps\common\A\a.exe"), win(3, r"D:\b.exe"), win(4, r"D:\c.exe")];
        // Windows knows two of them, and is wrong about one.
        st.pc.games = vec![r"c:\brave\brave.exe".into(), r"d:\b.exe".into()];
        let offers = |st: &State| page(st, Page::Games).spots.iter().filter_map(|s| if let Act::Pc(Do::Borderless(h, true)) = s.act { Some(h) } else { None }).collect::<Vec<_>>();
        assert_eq!(offers(&st), [2, 3]);
        st.cfg.games.exes = vec![r"D:\c.exe".into()];
        assert_eq!(offers(&st), [2, 3, 4]);
        // One that has lost its frame gets it back, whatever it is.
        st.pc.borderless.insert(1);
        assert!(page(&st, Page::Games).spots.iter().any(|s| matches!(s.act, Act::Pc(Do::Borderless(1, false)))));
    }
    #[test]
    fn times_read_as_one_says_them() {
        assert_eq!([0, 60, 600, 3600, 7200].map(idle_name), ["Never", "1 minute", "10 minutes", "1 hour", "2 hours"]);
    }
    #[test]
    fn a_new_picture_is_asked_about_only_while_it_is_tried_out() {
        use smooth_platform::display::{Together, Undo};
        let mut st = state();
        let asks = |st: &State| page(st, Page::Display).spots.iter().filter(|s| matches!(s.act, Act::Pc(Do::Keep | Do::Back))).count();
        assert_eq!(asks(&st), 0);
        st.pc.trial = Some(crate::pc::Trial::new(Undo::Together(Together::Wide)));
        assert_eq!(asks(&st), 2);
    }
}
