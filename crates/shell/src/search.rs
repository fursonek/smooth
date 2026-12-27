//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h
}

/// Turn Windows identifiers such as Microsoft.ODBCDataSources into search terms.
fn canonical_label(canonical: &str) -> String {
    let id = canonical.rsplit('.').next().unwrap_or_default();
    let mut label = String::new();
    let mut chars = id.chars().peekable();
    let mut previous = ' ';
    while let Some(c) = chars.next() {
        if matches!(c, '_' | '-') {
            label.push(' ');
        } else {
            if c.is_uppercase() && (previous.is_lowercase() || previous.is_uppercase() && chars.peek().is_some_and(|c| c.is_lowercase())) {
                label.push(' ');
            }
            label.push(c);
        }
        previous = c;
    }
    label
}

fn control_panel_score(q: &str, item: &smooth_platform::apps::ControlPanelItem) -> Option<i32> {
    // Some older applets expose a named shell path instead of a registered class.
    let legacy = item.target.rsplit('\\').next().filter(|name| name.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')).unwrap_or_default();
    let extra: &[&str] = if item.canonical.eq_ignore_ascii_case("Microsoft.CredentialManager") || item.target.to_ascii_uppercase().ends_with("{1206F5F1-0569-412C-8FEC-3204630DFB70}") {
        &["Credentials Manager", "Credential Manager", "Windows credentials", "Web credentials"]
    } else {
        &[]
    };
    search::score(q, &item.name)
        .max(search::score(q, &item.registered_name))
        .max(search::score(q, legacy))
        .max(search::score(q, &item.canonical))
        .max(search::score(q, &canonical_label(&item.canonical)))
        .max(extra.iter().filter_map(|alias| search::score(q, alias)).max())
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let mut v = vec![];
    if let Some(x) = calc::eval(q, smooth_platform::util::decimal_comma()) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if let Some(s) = quickadd::timer(q) {
        v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::i18n::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    for a in &st.apps {
        if let Some(s) = search::score(q, &a.name).max(search::target_score(q, &a.target)) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    let commands: [(&'static str, char, Act); 13] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() {
            continue;
        }
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
        }
    }
    for (name, url, glyph) in PAGES {
        let aliases: &[&str] = match *url {
            "ms-settings:appsfeatures" => &["add or remove programs", "uninstall apps"],
            "ms-settings:display" => &["screen resolution", "display settings", "multiple monitors"],
            "ms-settings:windowsupdate" => &["check for updates"],
            "ms-settings:network" => &["network settings"],
            "ms-settings:printers" => &["add a printer"],
            "ms-settings:personalization-background" => &["desktop background"],
            "ms-settings:about" => &["device specifications"],
            _ => &[],
        };
        let alias = aliases.iter().filter_map(|a| search::score(q, a)).max();
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)).max(alias) {
            v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45));
        }
    }
    for item in &st.control_panel {
        if let Some(s) = control_panel_score(q, item) {
            let icon = IconRef::App(item.target.trim_start_matches("shell:").into());
            v.push(hit(&item.name, tr("Windows settings"), icon, tr("Settings"), Act::Url(item.target.clone()), s - 50));
        }
    }
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    let e = st.cfg.search.engine;
    v.push(hit(q, &tr("Search with {}").replace("{}", e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40));
    sort(&mut v);
    v
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() {
        v.extend(previous.iter().filter(|h| matches!(h.icon, IconRef::File(_))).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn executable_names_beat_partial_names_and_preserve_app_actions() {
        let mut st = state();
        for (id, name, target) in
            [("git", "Git CMD", r"C:\Git\git-cmd.exe"), ("prompt", "Command Prompt", r"C:\Windows\System32\cmd.exe"), ("events", "Event Viewer", r"C:\Windows\System32\eventvwr.msc")]
        {
            st.apps.push(smooth_platform::apps::App { id: id.into(), name: name.into(), target: target.into(), ..Default::default() });
        }
        for q in ["cmd", "CMD.EXE", "command prompt"] {
            let hits = results(&st, q);
            assert!(matches!(&hits[0].act, Act::Launch(id) if id == "prompt"));
            assert!(hits[0].more.iter().any(|a| matches!(&a.2, Act::Admin(id) if id == "prompt")));
        }
        assert_eq!(results(&st, "eventvwr")[0].title, "Event Viewer");
        assert_eq!(results(&st, "eventvwr.msc")[0].title, "Event Viewer");
        assert_eq!(results(&st, "git cmd")[0].title, "Git CMD");
        assert!(search::target_score("Windows", r"C:\Windows\system32\cmd.exe").is_none());
        assert!(search::target_score("cmd", r"C:\test\cmd.txt").is_none());
    }

    #[test]
    fn control_panel_outranks_an_open_browser_search() {
        let mut st = state();
        let path = "shell:::{26EE0668-A00A-44D7-9371-BEB064C98683}\\0\\::{1206F5F1-0569-412C-8FEC-3204630DFB70}";
        st.control_panel.push(smooth_platform::apps::ControlPanelItem { name: "Gestionnaire d’identification".into(), target: path.into(), ..Default::default() });
        st.wins.push(smooth_platform::wins::Win { hwnd: 2, title: "credentials manager - Google - Brave".into(), aumid: String::new(), exe: String::new(), pid: 1, minimized: false, monitor: 1 });
        for q in ["credential manager", "credentials manager", "windows credentials"] {
            let hits = results(&st, q);
            assert!(matches!(&hits[0].act, Act::Url(u) if u == path));
            assert_eq!(hits.iter().filter(|h| matches!(&h.act, Act::Url(u) if u == path)).count(), 1);
        }
    }

    #[test]
    fn canonical_names_find_localized_applets_across_categories() {
        use smooth_platform::apps::ControlPanelItem;
        let mut st = state();
        let examples = [
            ("device manager", "Gestionnaire de périphériques", "Microsoft.DeviceManager"),
            ("power options", "Options d’alimentation", "Microsoft.PowerOptions"),
            ("network and sharing center", "Centre Réseau et partage", "Microsoft.NetworkAndSharingCenter"),
            ("file history", "Historique des fichiers", "Microsoft.FileHistory"),
            ("odbc data sources", "Sources de données ODBC", "Microsoft.ODBCDataSources"),
            ("bitlocker drive encryption", "Chiffrement de lecteur BitLocker", "Microsoft.BitLockerDriveEncryption"),
        ];
        for (q, name, canonical) in examples {
            let target = format!("shell:{canonical}");
            st.control_panel.push(ControlPanelItem { name: name.into(), target: target.clone(), canonical: canonical.into(), ..Default::default() });
            assert!(matches!(&results(&st, q)[0].act, Act::Url(u) if u == &target), "{q}");
            assert_eq!(results(&st, q)[0].title, name);
            assert!(matches!(&results(&st, name)[0].act, Act::Url(u) if u == &target), "{name}");
        }
        st.control_panel.push(ControlPanelItem { name: "Utilitaire".into(), target: "shell:tool".into(), registered_name: "Vendor Utility".into(), ..Default::default() });
        assert_eq!(results(&st, "vendor utility")[0].title, "Utilitaire");
        st.control_panel.push(ControlPanelItem { name: "Polices".into(), target: r"shell:::{control}\0\Fonts".into(), ..Default::default() });
        assert_eq!(results(&st, "fonts")[0].title, "Polices");
        let fonts = st.control_panel.last_mut().unwrap();
        fonts.target = r"shell:::{control}\0\Polices".into();
        fonts.canonical = "Fonts".into();
        assert_eq!(results(&st, "fonts")[0].title, "Polices");
    }

    #[test]
    fn localized_tools_stay_above_browser_titles_and_files_after_refresh() {
        use smooth_platform::{apps::ControlPanelItem, files, wins::Win};
        let mut st = state();
        for (canonical, name, queries) in [
            ("Microsoft.DeviceManager", "Geräte-Manager", &["  DEVICE MANAGER  ", "Gerate-Manager", "Microsoft.DeviceManager"][..]),
            ("Microsoft.PowerOptions", "Opciones de energía", &["power options", "opciones de energia"]),
            ("Microsoft.FileHistory", "Historique des fichiers", &["file history", "historique des fichiers"]),
            ("Fonts", "Polices", &["fonts", "polices"]),
        ] {
            let target = format!(r"shell:::{{control}}\0\{name}");
            st.control_panel.push(ControlPanelItem { name: name.into(), target: target.clone(), canonical: canonical.into(), ..Default::default() });
            for q in queries {
                st.wins = vec![Win { hwnd: 2, title: format!("{} - Search - Browser", q.trim()), aumid: String::new(), exe: String::new(), pid: 1, minimized: false, monitor: 1 }];
                let previous = vec![file_hit(&files::Hit { name: q.trim().into(), path: r"C:\Temp\same-name.txt".into(), folder: false })];
                let hits = refresh(&st, q, &previous);
                assert_eq!(hits[0].title, name, "{q}");
                assert!(matches!(&hits[0].act, Act::Url(u) if u == &target), "{q}");
                assert_eq!(hits.iter().filter(|h| matches!(&h.icon, IconRef::File(_))).count(), 1, "{q}");
            }
        }
    }

    #[test]
    #[ignore = "requires the Windows desktop app catalog and Credential Manager"]
    fn local_windows_catalog() {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        // SAFETY: this dedicated test thread owns its COM initialization.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        let mut st = state();
        st.apps = smooth_platform::apps::installed();
        st.control_panel = smooth_platform::apps::control_panel().unwrap();
        assert!(st.control_panel.iter().any(|item| item.canonical == "Microsoft.DeviceManager"));
        assert!(st.control_panel.iter().any(|item| item.canonical == "Microsoft.PowerOptions"));
        assert!(st.control_panel.iter().any(|item| item.canonical == "Fonts"));
        let identified = st.control_panel.iter().filter(|item| !item.canonical.is_empty()).count();
        println!("{identified} Control Panel items have a canonical or known-folder name");
        for item in st.control_panel.iter().filter(|item| item.canonical.is_empty()) {
            println!("{} ({}) uses registered name {:?}", item.name, item.target, item.registered_name);
        }
        // Resolve the exact target without opening anything or mutating Windows settings.
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
        for (query, canonical) in [
            ("credentials manager", "Microsoft.CredentialManager"),
            ("device manager", "Microsoft.DeviceManager"),
            ("power options", "Microsoft.PowerOptions"),
            ("fonts", "Fonts"),
            ("file history", "Microsoft.FileHistory"),
            ("network and sharing center", "Microsoft.NetworkAndSharingCenter"),
        ] {
            let hits = results(&st, query);
            let Act::Url(target) = &hits[0].act else { panic!("{query}: unexpected top hit {}", hits[0].title) };
            assert!(st.control_panel.iter().any(|item| item.target == *target && item.canonical == canonical), "{query}: {target}");
            let item: windows::core::Result<IShellItem> = unsafe { SHCreateItemFromParsingName(&windows::core::HSTRING::from(target), None) };
            assert!(item.is_ok(), "{query}: {target} could not be resolved");
        }
        for item in &st.control_panel {
            let hits = results(&st, &item.name);
            assert!(hits.iter().any(|hit| matches!(&hit.act, Act::Url(u) if u == &item.target)), "{} missing from its own name results", item.name);
        }
        unsafe { CoUninitialize() };
        println!("{} apps, {} controls", st.apps.len(), st.control_panel.len());
        for q in ["cmd", "cmd.exe", "regedit", "services.msc", "credentials manager", "device manager", "power options"] {
            let hits = results(&st, q);
            println!("{q}: {}", hits[0].title);
        }
        assert!(matches!(&results(&st, "cmd")[0].act, Act::Launch(id) if st.app(id).unwrap().target.to_ascii_lowercase().ends_with(r"\cmd.exe")));
        assert!(matches!(&results(&st, "credentials manager")[0].act, Act::Url(u) if u.ends_with("{1206F5F1-0569-412C-8FEC-3204630DFB70}")));
    }

    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert!(matches!(&results(&st, "add or remove programs")[0].act, Act::Url(u) if u == "ms-settings:appsfeatures"));
        assert!(matches!(&results(&st, "check for updates")[0].act, Act::Url(u) if u == "ms-settings:windowsupdate"));
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("таймер 10"), "Timer 10m");
        assert_eq!(first("таймер 1ч 30м"), "Timer 1h 30m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
