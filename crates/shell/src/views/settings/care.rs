//! Updates, security, the addresses in the network, and what makes the computer faster.
use super::windows::Thing;
use super::*;
use crate::pc::{Do, Step};
use smooth_core::address::{dns_name, Proxy};
use smooth_core::i18n::span;
use smooth_core::updates::End;
use smooth_platform::security::Health;
use smooth_platform::shells::{Shell, State as Blocked};

fn ago(at: i64) -> String {
    match smooth_platform::util::now() - at {
        s if s < 60 => "just now".into(),
        s => format!("{} ago", span(s)),
    }
}
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn updates(l: &mut List) {
    let st = l.ui.st;
    let u = &st.pc.updates;
    l.button("Look for updates", "For Windows and for your apps", if u.looking > 0 { "Looking…" } else { "Look" }, if u.looking > 0 { Act::None } else { Act::Pc(Do::Look) });
    if u.restart {
        let t = Thing { warn: true, ..Thing::new(g::RESTART, "Restart to finish", "Updates of Windows wait for it") };
        l.thing(t, &[(tr("Restart"), Kind::Normal, Act::Open(What::Menu(Menu::Power)))]);
    }
    l.section("Windows");
    let looked = u.at.map_or(String::new(), |at| format!("Looked {}", ago(at)));
    let n = u.count(u.windows.iter().map(|w| &w.id));
    match (&u.doing, &u.wrong[0]) {
        (Some(t), _) => l.thing(Thing { lit: true, ..Thing::new(g::DOWNLOAD, "Windows is being updated", t) }, &[]),
        (_, Some(e)) => l.thing(Thing { warn: true, ..Thing::new(g::INFO, "No answer", e) }, &[]),
        _ if u.at.is_none() => l.thing(Thing::new(g::RESTART, "Looking for updates…", "This can take a minute"), &[]),
        _ if u.windows.is_empty() => l.thing(Thing { lit: true, ..Thing::new(g::CHECK, "Windows is up to date", &looked) }, &[]),
        _ => {
            let b = [(tr("Install"), Kind::Primary, Act::Pc(Do::InstallWindows))];
            l.thing(
                Thing::new(g::DOWNLOAD, &count(u.windows.len(), "update for Windows", "updates for Windows"), &format!("{n} chosen. Installing accepts their terms")),
                if n > 0 { &b } else { &[] },
            );
        }
    }
    if u.doing.is_none() {
        for w in &u.windows {
            let kind = [w.optional.then_some("Optional"), w.driver.then_some("Driver")].into_iter().flatten().map(String::from);
            let sub = kind.chain((w.size > 0).then(|| format!("up to {}", bytes(w.size)))).collect::<Vec<_>>().join(", ");
            tick(l, &w.title, &sub, u.chosen.contains(&w.id), &w.id);
        }
    }
    l.section(tr("Apps"));
    let n = u.count(u.apps.iter().map(|a| &a.id));
    let over = u.steps.values().filter(|s| matches!(s, Step::Ended(End::Done | End::Restart))).count();
    match &u.wrong[1] {
        _ if u.apps_run() => {
            let b = [("Stop after this one", Kind::Normal, Act::Pc(Do::StopApps))];
            let t = format!("{over} of {} done. Windows may ask for permission", u.steps.len());
            l.thing(Thing { lit: true, ..Thing::new(g::DOWNLOAD, "Your apps are being updated", &t) }, if u.stopping() { &[] } else { &b });
        }
        Some(e) => l.thing(Thing { warn: true, ..Thing::new(g::INFO, "No list of apps", e) }, &[]),
        None if u.apps.is_empty() && u.looking > 0 => l.thing(Thing::new(g::RESTART, "Looking for updates…", ""), &[]),
        None if u.apps.is_empty() => l.thing(Thing { lit: true, ..Thing::new(g::CHECK, "Your apps are up to date", "As far as winget knows them") }, &[]),
        None if !u.steps.is_empty() => l.thing(Thing::new(g::CHECK, &format!("{over} of {} updated", u.steps.len()), "Look again for the rest"), &[]),
        None => {
            let b = [(tr("Install"), Kind::Primary, Act::Pc(Do::InstallApps))];
            l.thing(
                Thing::new(g::DOWNLOAD, &count(u.apps.len(), "app has a newer version", "apps have a newer version"), &format!("{n} chosen. Installing accepts their terms")),
                if n > 0 { &b } else { &[] },
            );
        }
    }
    for a in &u.apps {
        let versions = format!("{} → {}", a.version, a.to);
        match u.steps.get(&a.id) {
            Some(s) => {
                let (sub, glyph, warn) = match s {
                    Step::Waits => ("Waits", g::CLOCK, false),
                    Step::Runs => ("Being installed…", g::DOWNLOAD, false),
                    Step::Ended(End::Done) => ("Updated", g::CHECK, false),
                    Step::Ended(End::Restart) => ("Updated. Restart Windows to finish", g::CHECK, false),
                    Step::Ended(End::Failed(e)) => (e.as_str(), g::INFO, true),
                };
                l.thing(Thing { warn, lit: *s == Step::Runs, ..Thing::new(glyph, &a.name, sub) }, &[]);
            }
            None => {
                let sub = match () {
                    _ if a.unknown => format!("{} is out. Its own version is unknown, so it may be installed again", a.to),
                    _ if a.alone => format!("{versions}. It usually updates itself"),
                    _ => versions,
                };
                tick(l, &a.name, &sub, u.chosen.contains(&a.id), &a.id);
            }
        }
    }
    if !u.apps.is_empty() {
        l.note("Save your work first: an installer may close the app it updates.");
    }
    if !u.past.is_empty() {
        l.section("Installed lately");
    }
    for p in &u.past {
        let sub = if p.ok { ago(p.at) } else { format!("Did not work, {}", ago(p.at)) };
        l.thing(Thing { warn: !p.ok, ..Thing::new(if p.ok { g::CHECK } else { g::INFO }, &p.title, &sub) }, &[]);
    }
    l.section("More about updates");
    l.by_windows("Pause updates, active hours and the rest", "", "windowsupdate");
}
/// One that can be chosen. They are no settings, so nobody finds them among those.
fn tick(l: &mut List, title: &str, sub: &str, on: bool, id: &str) {
    if l.find.is_none() {
        l.switch(title, sub, on, Act::Pc(Do::Choose(id.into())));
    }
}

pub fn security(l: &mut List) {
    let st = l.ui.st;
    let pc = &st.pc;
    l.section("Protection");
    l.there("Virus scanner and firewall", Page::Security);
    if let Some(s) = &pc.security {
        let row = |l: &mut List, h: Health, title: &str, good: &str, poor: &str, b: super::windows::Buttons| {
            let (sub, warn) = match h {
                Health::Good => (good, false),
                Health::Poor => (poor, true),
                Health::Paused => ("Switched off for a while", true),
                Health::Unknown => ("Windows does not say", false),
            };
            l.thing(Thing { warn, lit: h == Health::Good, ..Thing::new(g::SHIELD, title, sub) }, if warn { b } else { &[] });
        };
        let open = |to: &str| [(tr("Open"), Kind::Normal, Act::Url(format!("windowsdefender://{to}")))];
        row(l, s.virus, "Virus scanner", "It is on", "It is off or out of date", &open("threat"));
        row(l, s.firewall, "Firewall", "On for every network", "Off for some networks", &[("Switch on", Kind::Primary, Act::Pc(Do::Firewall))]);
        row(l, s.asks, "Permission for changes to Windows", "Windows asks before a program makes them", "Windows does not ask", &open(""));
        for (on, title, yes, no) in [
            (s.secure_boot, "Secure start", "Only a genuine Windows can start", "Off. It is switched on in the settings of the mainboard"),
            (s.isolated, "Core isolation", "The core of Windows is kept apart from programs", "Off"),
        ] {
            if let Some(on) = on {
                let b = if title == "Core isolation" { open("coreisolation").to_vec() } else { vec![] };
                l.thing(Thing { lit: on, ..Thing::new(g::LOCK, title, if on { yes } else { no }) }, if on { &[] } else { &b });
            }
        }
        if let Some(at) = s.signatures {
            l.section("Viruses");
            let busy = |label| if pc.scanning { ("Busy…", Act::None) } else { label };
            let (label, act) = busy(("Scan", Act::Pc(Do::Scan)));
            l.button("Quick scan", pc.scan.unwrap_or("Looks where viruses usually are"), label, act);
            let (label, act) = busy(("Renew", Act::Pc(Do::Renew)));
            l.button("List of known viruses", &format!("Renewed {}", ago(at)), label, act);
        }
    }
    l.section(tr("Privacy"));
    l.more("Location", "", "privacy-location");
    l.more("Camera", "", "privacy-webcam");
    l.more("Microphone", "", "privacy-microphone");
    l.more("What else apps may do", "", "privacy");
    l.section("More about security");
    l.button("Windows Security", "Everything about protection, in its own window", tr("Open"), Act::Url("windowsdefender:".into()));
    l.by_windows("Encryption of this computer", "", "deviceencryption");
    l.by_windows("Ways to sign in", "", "signinoptions");
}

pub fn addresses(l: &mut List) {
    let st = l.ui.st;
    let pc = &st.pc;
    l.section("Address");
    l.there("IP address and DNS", Page::Network);
    // Those that lead somewhere. Virtual ones are changed by who made them.
    let all: Vec<_> = pc.adapters.iter().filter(|a| a.router.is_some() || !a.given && a.number == pc.adapter).collect();
    if all.len() > 1 {
        for a in &all {
            l.one_of(&a.name, a.number == pc.adapter, Act::Pc(Do::Adapter(a.number)));
        }
    }
    let Some(a) = all.iter().find(|a| a.number == pc.adapter) else { return };
    if let Some((ip, prefix)) = a.ip {
        let router = a.router.map_or(String::new(), |r| format!(", router {r}"));
        let sub = format!("{}, subnet {}{router}", a.name, smooth_core::address::mask(prefix));
        let text = ip.to_string();
        l.thing(Thing { lit: true, ..Thing::new(g::GLOBE, &text, &sub) }, &[(tr("Copy"), Kind::Normal, Act::Copy(text.clone()))]);
    }
    let hand = pc.by_hand;
    l.choose("IP address", "", &[("Automatic".into(), !hand, Act::Pc(Do::ByHand(false))), ("By hand".into(), hand, Act::Pc(Do::ByHand(true)))]);
    if hand {
        l.field("Address", "", Field::Address, "192.168.1.20");
        l.field("Subnet mask", "", Field::Mask, "255.255.255.0");
        l.field("Router", "", Field::Router, "192.168.1.1");
        l.button("Use this address", "With a wrong one you are offline until you choose Automatic", "Use", Act::Pc(Do::UseAddress));
    }
    let label = if a.dns_given { "As the network says" } else { dns_name(&a.dns).map_or("Your own", |n| n.split(',').next().unwrap_or(n)) };
    l.select("DNS", "Who finds the address of a page", label, 150.0, Menu::Dns(a.number));
    l.field("Your own DNS", "Press Enter to use it", Field::Dns, "1.1.1.1, 1.0.0.1");
}

pub fn proxy(l: &mut List) {
    let Some(p) = &l.ui.st.pc.proxy else { return l.there("Proxy", Page::Network) };
    let with = |f: &dyn Fn(&mut Proxy)| {
        let mut p = p.clone();
        f(&mut p);
        Act::Pc(Do::Proxy(p))
    };
    l.section("Proxy");
    l.switch("Find a proxy by itself", "Asks the network whether there is one", p.detect, with(&|p| p.detect ^= true));
    l.field("Proxy", "Name and port. Press Enter to use it", Field::Proxy, "proxy.example.com:8080");
    if !p.server.is_empty() {
        l.switch("Use this proxy", "", p.on, with(&|p| p.on ^= true));
        l.field("Not for", "Names with semicolons between them", Field::ProxyPast, "localhost;*.example.com");
    }
    l.field("Script for the proxy", "Its address. Press Enter to use it", Field::ProxyScript, "https://");
    if !p.script.is_empty() {
        l.switch("Use this script", "", p.use_script, with(&|p| p.use_script ^= true));
    }
}

/// What a program of Windows is, and what is lost without it.
fn shell(s: Shell) -> (&'static str, &'static str) {
    match s {
        Shell::Start => ("Block the Start menu of Windows", "It opens no more, even while Uni Launcher is closed"),
        Shell::Search => ("Block the search of Windows", "Searching in its Start menu stops too"),
        Shell::Widgets => ("Block the widgets of Windows", "News and weather beside the taskbar"),
        Shell::Phone => ("Block \u{201c}Resume\u{201d} from the phone", "Offers to go on with what was open on your phone"),
    }
}
pub fn speed(l: &mut List) {
    let st = l.ui.st;
    let Some(s) = st.pc.speed.as_ref().filter(|s| !s.shells.is_empty()) else { return l.there("Memory and programs of Windows", Page::Power) };
    l.switch("Clear the memory cache when it runs short", "For games that stutter. Windows asks you once", s.clears, Act::Pc(Do::ClearAlways(!s.clears)));
    let sub = s.memory.map_or(String::new(), |m| format!("{} free, {} filled with files", bytes(m.free), bytes(m.cache)));
    l.button("Clear it now", &sub, "Clear", Act::Pc(Do::Clear));
    for (shell_, state) in &s.shells {
        let (title, sub) = shell(*shell_);
        let blocked = *state == Blocked::Blocked;
        match state {
            Blocked::ByOther => l.thing(Thing::new(g::CHECK, title, "Another program blocks it already"), &[]),
            // Who opens it with the Windows key needs it.
            _ if *shell_ == Shell::Start && st.cfg.search.windows_start && !blocked => {}
            _ => l.switch(title, sub, blocked, Act::Pc(Do::Block(*shell_, !blocked))),
        }
    }
}
