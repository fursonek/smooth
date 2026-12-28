//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use crate::views::bar::doing;
use crate::views::launcher;
use crate::views::quick::mode_name;
use crate::views::settings::page;
use smooth_core::agents::Phase;
use smooth_core::bookmarks::Bookmark;
use smooth_core::command::{self, Shell};
use smooth_core::config::Theme;
use smooth_core::date::countdown;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::slash::{self, Group, Typed, Word};
use smooth_core::{calc, query, quickadd, search};
use smooth_platform::stats::Program;
use smooth_platform::util::file_stem;
use std::rc::Rc;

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
/// What a result is remembered by. None for the web, sums and timers, which are made of what was typed, and for windows,
/// which close. What ends the session has none either: a habit should not bring it closer to a hasty Enter.
fn key(h: &Hit) -> Option<String> {
    match (&h.act, &h.icon) {
        (Act::Launch(id), _) => Some(id.clone()),
        (Act::Url(path), IconRef::File(_)) => Some(path.clone()),
        (Act::Url(u), _) if h.sub == smooth_core::APP || h.sub == tr("Windows settings") => Some(u.clone()),
        (Act::Open(w), _) if h.sub == smooth_core::APP => Some(format!("{w:?}")),
        (Act::Focus, _) => Some("Focus".into()),
        (Act::ColorPicker, _) => Some("ColorPicker".into()),
        // By the word alone: what followed it was typed.
        (Act::Fill(t), _) => match slash::typed(t) {
            Some(Typed::Word(w, _)) => Some(format!("/{}", w.entry().word)),
            _ => None,
        },
        _ => None,
    }
}
/// Count what is being opened. Says whether there is something new to save.
pub fn learn(st: &mut State, h: &Hit) -> bool {
    let Some(k) = key(h).filter(|_| st.cfg.search.learn) else { return false };
    st.habits.used(&k, st.now);
    true
}
/// Both here and in `learn` the time is `st.now`: local and up to a minute old, which is nothing against weeks.
fn habit(st: &State, h: &Hit) -> i32 {
    if st.habits.is_empty() || !st.cfg.search.learn {
        return 0;
    }
    key(h).map_or(0, |k| st.habits.boost(&k, st.now))
}
pub fn file_hit(st: &State, f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h.score += habit(st, &h);
    h
}
/// A command, in every shell there is. Nothing runs before one of them is chosen.
fn commands(st: &State, command: &str) -> Vec<Hit> {
    // A sign on its own is a command that is still being typed.
    let shells = Shell::ALL.into_iter().filter(|_| !command.is_empty());
    // The list of apps is at hand; looking for the file would be work with every key.
    let there = |s: &Shell| *s != Shell::Terminal || st.apps.iter().any(|a| a.id.starts_with("Microsoft.WindowsTerminal"));
    let run = |s: Shell| {
        let act = |admin| Act::Run(s, command.into(), admin);
        let mut h = hit(command, &tr("Run in {}").replace("{}", s.name()), IconRef::Glyph(g::CODE), tr("Command"), act(false), 1000);
        h.more = vec![(g::SHIELD, tr("Run as administrator"), act(true)), (g::COPY, tr("Copy"), Act::Copy(command.into()))];
        h
    };
    shells.filter(there).map(run).collect()
}
/// What a result is, for those who hear the list. Of a command that is the shell; the rest is the same in every line.
pub fn spoken(h: &Hit) -> &str {
    if matches!(h.act, Act::Run(..)) {
        &h.sub
    } else {
        h.kind
    }
}
/// What Ctrl+Enter does with a result.
pub fn as_admin(h: &Hit) -> Option<Act> {
    h.more.iter().map(|m| &m.2).find(|a| matches!(a, Act::Admin(_) | Act::Run(_, _, true))).cloned()
}

/// The best few of what browsers keep, so that everything else keeps its place.
fn bookmarks(st: &State, q: &str) -> Vec<Hit> {
    const MAX: usize = 4;
    if q.chars().count() < 2 {
        return vec![];
    }
    let mut v: Vec<(i32, &Bookmark)> = vec![];
    for b in &st.bookmarks {
        // Among thousands of titles there are always some with the right letters in between others, which is worth 200 at most.
        let good = |s: &i32| *s > 200;
        let title = search::score(q, &b.title).filter(good).map(|s| s - 40);
        let host = search::score(q, b.host()).filter(good).map(|s| s - 200);
        v.extend(title.max(host).map(|s| (s, b)));
    }
    v.sort_by_key(|(s, b)| (-s, b.title.len()));
    v.truncate(MAX);
    let hit =
        |(s, b): (i32, &Bookmark)| Hit { more: vec![(g::COPY, tr("Copy"), Act::Copy(b.url.clone()))], ..hit(&b.title, &b.url, IconRef::Glyph(g::GLOBE), tr("Bookmark"), Act::Url(b.url.clone()), s) };
    v.into_iter().map(hit).collect()
}

/// What a running program is called: like the app, if it is one.
pub fn program_name(st: &State, p: &Program) -> String {
    st.app_name(st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&p.exe)).map_or(&p.exe, |a| &a.id))
}
/// The running programs of that name. Choosing one only asks.
fn to_end(st: &State, name: &str) -> Vec<Hit> {
    // Less than this is not the beginning of a word: "kill time" does not mean RuntimeBroker.
    let vague = 400 * name.split_whitespace().count() as i32;
    let found = st.programs.iter().filter_map(|p| {
        let title = program_name(st, p);
        let s = search::score(name, &title).max(search::score(name, &file_stem(&p.exe))).filter(|s| *s > vague)?;
        let sub = if p.ids.len() > 1 { format!("{} · {}", p.exe, p.ids.len()) } else { p.exe.clone() };
        Some(hit(&title, &sub, IconRef::App(p.exe.clone()), tr("Process"), Act::Open(What::Menu(Menu::End(p.clone()))), 900 + (s / 10).min(99)))
    });
    let mut v: Vec<Hit> = found.collect();
    sort(&mut v);
    v.truncate(5);
    v
}

/// Everything that can be answered at once. Files arrive later, from `file_hit`, and what `kill` can end from `State::programs`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    if let Some(t) = slash::typed(q) {
        return words(st, q, t);
    }
    if let Some(c) = command::typed(q) {
        // The field takes no more than this, so the end may be missing, and half a command may do anything.
        let whole = query.chars().count() < TextBox::MOST;
        return if whole { commands(st, c) } else { vec![] };
    }
    let e = st.cfg.search.engine;
    let web = hit(q, &tr("Search with {}").replace("{}", e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40);
    let asked = query::parse(q, st.today());
    // Only files have a size or an extension, so nothing else can be meant.
    if st.cfg.search.files && asked.filters() {
        return vec![web];
    }
    let named = asked.words.as_str();
    let mut v = vec![web];
    if let Some(x) = calc::eval(q, smooth_platform::util::decimal_comma()) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    if let Some(name) = search::end(q) {
        v.extend(to_end(st, name));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if let Some(s) = quickadd::timer(q) {
        v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::i18n::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    for a in &st.apps {
        if let Some(s) = search::score(named, &a.name) {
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
    for (name, glyph, act) in commands.clone() {
        if name == "Weather" && st.weather.is_none() {
            continue;
        }
        if let Some(s) = search::score(named, tr(name)).max(search::score(named, name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
        }
    }
    for e in slash::ALL {
        // Some are listed above already. The weather is only there once it has arrived, its card at any time.
        if commands.iter().any(|c| c.0 == e.name && (c.0 != "Weather" || st.weather.is_some())) {
            continue;
        }
        if let Some(s) = search::score(named, tr(e.name)).max(search::score(named, e.name)) {
            let fill = || (Act::Fill(format!("/{} ", e.word)), String::new());
            let (act, why) = match action(st, e.is, "").filter(|_| !e.is.shows()) {
                // What cannot be done now says why.
                Some(h) if matches!(h.act, Act::None) => (h.act, h.sub),
                Some(h) => (h.act, String::new()),
                None => fill(),
            };
            let sub = if why.is_empty() { smooth_core::APP } else { &why };
            v.push(hit(tr(e.name), sub, IconRef::Glyph(glyph(e.is)), tr("Command"), act, s - 30));
        }
    }
    for (name, url, glyph) in PAGES {
        if let Some(s) = search::score(named, tr(name)).max(search::score(named, name)) {
            v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45));
        }
    }
    for w in &st.wins {
        if named.chars().count() >= 3 {
            if let Some(s) = search::score(named, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    v.extend(bookmarks(st, named));
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    v.iter_mut().for_each(|h| h.score += habit(st, h));
    sort(&mut v);
    v
}
fn glyph(w: Word) -> char {
    match w {
        Word::Music | Word::Play => g::PLAY,
        Word::Next => g::NEXT,
        Word::Previous => g::PREV,
        Word::Sound => g::VOLUME[3],
        Word::Mute => g::MUTE,
        Word::Weather | Word::Light => g::SUN,
        Word::Calendar | Word::Add => g::CALENDAR,
        Word::Todo => g::TODO,
        Word::Timer => g::TIMER,
        Word::Stop => g::STOP,
        Word::Focus => g::FOCUS,
        Word::Notes | Word::Clear => g::BELL,
        Word::Quiet | Word::Dark => g::MOON,
        Word::Code => g::KEY,
        Word::Clips => g::STASH,
        Word::Limits => g::BOLT,
        Word::Agents => g::PERSON,
        Word::Github => g::CODE,
        Word::ScreenTime => g::CLOCK,
        Word::Settings | Word::Quick => g::SETTINGS,
        Word::Wifi => g::WIFI[4],
        Word::Bluetooth => g::BLUETOOTH,
        Word::Brightness => g::SUN,
        Word::Power | Word::Balanced => g::POWER,
        Word::Efficiency => g::LEAF,
        Word::Performance => g::SPEED,
        Word::Cpu => g::CPU,
        Word::Memory => g::MEMORY,
        Word::Disks => g::DISK,
        Word::Network => g::NETWORK,
        Word::Tray => g::APPS,
        Word::Wallpaper => g::PICTURE,
    }
}
/// The word and its short form, as the list of words shows them. Made once, as a kind of result is never made anew.
fn said(w: Word) -> &'static str {
    static SAID: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
        let both = |e: &slash::Entry| if e.short.is_empty() { format!("/{}", e.word) } else { format!("/{}  /{}", e.word, e.short) };
        slash::ALL.iter().map(both).collect()
    });
    slash::ALL.iter().position(|e| e.is == w).map_or("", |i| &SAID[i])
}

/// What Enter does with a word and what follows it. `None`: nothing but to show its card.
fn action(st: &State, w: Word, arg: &str) -> Option<Hit> {
    use smooth_platform::media::Cmd;
    use smooth_platform::power::Mode;
    let row = |title: &str, sub: &str, act: Act| hit(title, sub, IconRef::Glyph(glyph(w)), tr("Command"), act, 0);
    let done = |title: &str, sub: &str, act: Act| row(title, sub, Act::Slash(Box::new(act), None));
    let back = |title: &str, sub: &str, act: Act| row(title, sub, Act::Slash(Box::new(act), Some(w)));
    let name = tr(w.entry().name);
    let no = |why: &str| row(name, why, Act::None);
    let on_off = |on: bool| if on { tr("On") } else { tr("Off") };
    let percent = |v: f32| smooth_core::i18n::percent((v * 100.0).round());
    let timer = st.timer.as_ref().map(|t| countdown(t.left().as_secs() as i64)).unwrap_or_default();
    let example = || {
        let fill = format!("/{} ", w.entry().word);
        row(name, &format!("{fill}{}", w.entry().example), Act::Fill(fill))
    };
    Some(match w {
        Word::Play | Word::Next | Word::Previous => {
            let Some(t) = &st.track else { return Some(no(tr("Nothing is playing"))) };
            let (cmd, can) = match w {
                Word::Next => (Cmd::Next, t.can_next),
                Word::Previous => (Cmd::Prev, t.can_prev),
                _ => (Cmd::Toggle, true),
            };
            let song = [t.title.as_str(), t.artist.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            if can {
                done(name, &song, Act::Media(cmd))
            } else {
                no(tr("Not available"))
            }
        }
        Word::Mute | Word::Sound => {
            let v = if w == Word::Sound { Some(slash::level(arg, st.sound.volume)?) } else { None };
            let Some(out) = st.sound.devices.iter().find(|d| d.id == st.sound.device) else { return Some(no(tr("No output"))) };
            let now = if st.sound.muted { tr("Muted").to_string() } else { percent(st.sound.volume) };
            match v {
                Some(v) => back(&format!("{name}: {}", percent(v)), &now, Act::Level(Slide::Volume, v)),
                None => done(if st.sound.muted { tr("Unmute") } else { name }, &format!("{} · {now}", out.name), Act::Mute),
            }
        }
        Word::Brightness => {
            // Only the screen the search is on, as in the quick settings.
            let Some(s) = st.screens.iter().find(|s| s.monitor == st.monitor) else { return Some(no(tr("Not available"))) };
            match slash::level(arg, s.level) {
                Some(v) => done(&format!("{name}: {}", percent(v)), &percent(s.level), Act::Level(Slide::Brightness(s.monitor), v)),
                None => {
                    let mut h = example();
                    h.title = format!("{name}: {}", percent(s.level));
                    h
                }
            }
        }
        Word::Add | Word::Todo => {
            let field = if w == Word::Add { Field::Agenda } else { Field::Todo };
            let Some(e) = quickadd::parse(arg, st.today(), st.today()) else { return (w == Word::Add).then(example) };
            let when = [(e.day != st.today()).then(|| smooth_core::i18n::long_date(e.day)), e.minutes.map(|m| st.clock(m))];
            let when = when.into_iter().flatten().collect::<Vec<_>>().join(" · ");
            // With a time, a to-do is an appointment.
            let what = if w == Word::Add || e.minutes.is_some() { tr("Add an appointment") } else { tr("Add a to-do") };
            let then = if w == Word::Add { Word::Calendar } else { Word::Todo };
            row(&format!("{what}: {}", e.title), &when, Act::Slash(Box::new(Act::Jot(field, arg.into())), Some(then)))
        }
        Word::Timer => {
            let s = quickadd::duration(arg)?;
            done(&format!("{name} {}", smooth_core::i18n::exact(s)), &timer, Act::Timer(s))
        }
        Word::Stop if st.timer.is_some() => done(name, &timer, Act::TimerStop),
        Word::Stop => no(tr("Not available")),
        Word::Focus => done(&format!("{name} {}", smooth_core::i18n::exact(st.cfg.home.focus_minutes * 60)), &timer, Act::Focus),
        Word::Quiet => {
            let is = st.cfg.alerts.do_not_disturb;
            let to = slash::switch(arg).unwrap_or(!is);
            done(&format!("{name}: {}", on_off(to)), on_off(is), Act::Set(Rc::new(move |c| c.alerts.do_not_disturb = to)))
        }
        Word::Clear if st.notes.is_empty() => no(tr("No notifications")),
        Word::Clear => done(name, &st.notes.len().to_string(), Act::NotesClear),
        Word::Code => match &st.code {
            Some(c) => done(name, &format!("{} · {}", c.digits, c.from), Act::CopyCode),
            None => no(tr("Not available")),
        },
        Word::Wifi | Word::Bluetooth => {
            let to = slash::switch(arg)?;
            let is = if w == Word::Wifi { st.net.wifi } else { st.net.bluetooth };
            let Some(is) = is else { return Some(no(tr("Not available"))) };
            back(&format!("{name}: {}", on_off(to)), on_off(is), if w == Word::Wifi { Act::Wifi(to) } else { Act::Bluetooth(to) })
        }
        Word::Dark | Word::Light => {
            let dark = w == Word::Dark;
            let theme = if dark { Theme::Dark } else { Theme::Light };
            done(name, if st.pal.dark == dark { tr("On") } else { "" }, Act::Set(Rc::new(move |c| c.look.theme = theme)))
        }
        Word::Efficiency | Word::Balanced | Word::Performance => {
            let Some(is) = st.mode else { return Some(no(tr("Not available"))) };
            let to = match w {
                Word::Efficiency => Mode::Efficiency,
                Word::Balanced => Mode::Balanced,
                _ => Mode::Performance,
            };
            done(name, mode_name(is), Act::Mode(to))
        }
        _ => return None,
    })
}

/// The pages of the settings, found by their names.
fn settings_pages(part: &str) -> Vec<Hit> {
    let found = Page::ALL.into_iter().filter(|p| part.is_empty() || search::score(part, page(*p).1).is_some());
    found.map(|p| hit(page(p).1, "", IconRef::Glyph(page(p).0), tr("Settings"), Act::Open(What::Settings(p)), 0)).collect()
}
/// The agents that wait, work or have failed.
fn agents(st: &State, part: &str) -> Vec<Hit> {
    let busy = st.agents.iter().flatten().filter(|a| a.phase.waits() || matches!(a.phase, Phase::Working | Phase::Failed));
    busy.filter(|a| part.is_empty() || search::score(part, &a.title).is_some())
        .map(|a| {
            let icon = match a.phase {
                Phase::Working => g::PERSON,
                Phase::Failed => g::CLOSE,
                _ => g::BELL,
            };
            let sub = [doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
            hit(&a.title, &sub, IconRef::Glyph(icon), tr("Agents"), Act::Agent(a.id.clone()), 0)
        })
        .collect()
}

/// What a query that starts with a slash finds: words, or what one of them stands for. No files, pages or web.
fn words(st: &State, query: &str, typed: Typed) -> Vec<Hit> {
    let part = match typed {
        Typed::Word(Word::Settings, arg) => return settings_pages(arg),
        Typed::Word(Word::Agents, arg) => return agents(st, arg),
        Typed::Word(w, arg) => {
            let show = || {
                // The card is there already in the search in the middle of the screen.
                let card = launcher::card(query);
                let open = w.shows() && card.is_some() && st.card != card;
                open.then(|| hit(tr(w.entry().name), tr(w.entry().group.name()), IconRef::Glyph(glyph(w)), said(w), Act::Fill(query.into()), 0))
            };
            return action(st, w, arg).or_else(show).into_iter().collect();
        }
        Typed::Part(part) => part.to_lowercase(),
    };
    // Those that begin with it come first, then those with such a name, each in the order of the groups.
    let rank = |e: &slash::Entry| {
        if e.word.starts_with(&part) || e.short.starts_with(&part) {
            Some(0)
        } else {
            search::score(&part, tr(e.name)).max(search::score(&part, e.name)).map(|_| 1)
        }
    };
    let mut found: Vec<_> = Group::ALL.iter().flat_map(|g| slash::ALL.iter().filter(move |e| e.group == *g)).filter_map(|e| Some((rank(e)?, e))).collect();
    found.sort_by_key(|f| f.0);
    found
        .into_iter()
        .map(|(_, e)| {
            let group = tr(e.group.name());
            let fill = format!("/{} ", e.word);
            let mut sub = if e.example.is_empty() { group.to_string() } else { format!("{group} · {fill}{}", e.example) };
            let mut act = Act::Fill(fill);
            // An action that needs nothing more is done at once.
            if let Some(h) = action(st, e.is, "").filter(|_| !e.is.shows() && e.example.is_empty()) {
                if matches!(h.act, Act::None) {
                    sub = format!("{group} · {}", h.sub);
                }
                act = h.act;
            }
            hit(tr(e.name), &sub, IconRef::Glyph(glyph(e.is)), said(e.is), act, 0)
        })
        .collect()
}
pub fn sort(v: &mut [Hit]) {
    // Files come with an order of their own.
    let len = |h: &Hit| if matches!(h.icon, IconRef::File(_)) { usize::MAX } else { h.title.len() };
    v.sort_by_key(|h| (std::cmp::Reverse(h.score), len(h)));
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier, with the score they came with.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    if !v.is_empty() && command::typed(query).is_none() && slash::typed(query).is_none() {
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
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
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
    fn a_command_can_only_be_run() {
        let mut st = state();
        let shells = |v: &[Hit]| {
            let one = |h: &Hit| match &h.act {
                Act::Run(s, c, false) if c == "echo  2+2 > a.txt" && h.title == *c => *s,
                _ => panic!("{} is not the command", h.title),
            };
            v.iter().map(one).collect::<Vec<_>>()
        };
        let q = " > echo  2+2 > a.txt ";
        assert_eq!(shells(&results(&st, q)), [Shell::PowerShell, Shell::Cmd]);
        // The apps are known a moment later. Files found for what was typed before have nothing to do with it.
        st.apps.push(smooth_platform::apps::App { id: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(), name: "Terminal".into(), ..Default::default() });
        let file = file_hit(&st, &smooth_platform::files::Hit { name: "echo.txt".into(), path: r"C:\echo.txt".into(), folder: false });
        let v = refresh(&st, q, &[file]);
        assert_eq!(shells(&v), Shell::ALL);
        assert_eq!((v[1].sub.as_str(), spoken(&v[1]), spoken(&results(&st, "notep")[0])), ("Run in Command Prompt", "Run in Command Prompt", "App"));
        // What was too long for the field has lost its end.
        let mut field = TextBox::default();
        field.insert(&format!("> echo {}", "x".repeat(3000)));
        assert!(results(&st, &field.text).is_empty());
        assert_eq!(results(&st, &field.text[..TextBox::MOST - 1]).len(), 3);
        // A sign alone is no command, and nothing to search the web for.
        assert!(results(&st, ">").is_empty() && refresh(&st, " > ", &v).is_empty());
        assert!(!results(&st, "a > b").iter().any(|h| matches!(h.act, Act::Run(..))));
    }
    #[test]
    fn only_apps_and_commands_run_as_administrator() {
        let st = state();
        assert!(matches!(as_admin(&results(&st, "notep")[0]), Some(Act::Admin(id)) if id == "notepad"));
        assert!(matches!(as_admin(&results(&st, "> dir")[1]), Some(Act::Run(Shell::Cmd, c, true)) if c == "dir"));
        assert!(as_admin(&results(&st, "2+2")[0]).is_none());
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
    #[test]
    fn a_program_ends_only_after_a_question() {
        let mut st = state();
        let p = |exe: &str, n: u32| Program { exe: exe.into(), ids: (0..n).map(|i| (8 + i, 1)).collect() };
        st.programs = vec![p(r"C:\B\Browser.exe", 12), p(r"C:\N\n.exe", 1), p(r"C:\Ź\Źródło.exe", 1), p(r"C:\W\RuntimeBroker.exe", 2)];
        st.apps[0].target = r"c:\n\N.EXE".into();
        st.apps.push(smooth_platform::apps::App { id: "b".into(), name: "Skills Browser".into(), ..Default::default() });
        for (q, title, sub) in [
            ("kill browser", "Browser", r"C:\B\Browser.exe · 12"),
            // An app goes by its name, and by that of its file.
            ("KILL notepad", "Notepad", r"C:\N\n.exe"),
            ("kill n.exe", "Notepad", r"C:\N\n.exe"),
            ("kill zrodlo", "Źródło", r"C:\Ź\Źródło.exe"),
        ] {
            let v = results(&st, q);
            assert_eq!((v[0].title.as_str(), v[0].sub.as_str()), (title, sub), "{q}");
            assert!(matches!(&v[0].act, Act::Open(What::Menu(Menu::End(p))) if st.programs.contains(p)));
            assert!(v.iter().any(|h| matches!(h.act, Act::Url(_))), "the web is still there");
        }
        let any = |st: &State, q: &str| results(st, q).iter().any(|h| matches!(h.act, Act::Open(What::Menu(Menu::End(_)))));
        assert!(results(&st, "kill browser").iter().all(|h| !matches!(h.act, Act::EndProgram(_))));
        assert!(["browser", "kill", "kill bill", "kill time", "kill bwsr", "skill browser"].iter().all(|q| !any(&st, q)));
        assert_eq!(results(&st, "kill bill")[0].title, "kill bill");
        st.programs = (0..30).map(|i| p(&format!(r"C:\{i}\tool.exe"), 1)).collect();
        assert_eq!(results(&st, "kill tool").len(), 6);
        st.programs.clear();
        assert!(!any(&st, "kill browser"));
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
    /// A day on which everything can be done.
    fn busy() -> State {
        let mut st = state();
        st.track = Some(smooth_platform::media::Track { title: "Song".into(), playing: true, can_next: true, can_prev: true, ..track() });
        st.sound.device = "a".into();
        st.sound.devices = vec![smooth_platform::audio::Device { id: "a".into(), name: "Desk".into(), headphones: false }];
        st.sound.volume = 0.5;
        st.screens = vec![smooth_platform::power::Screen { monitor: st.monitor, level: 0.3 }];
        st.net.wifi = Some(true);
        st.net.bluetooth = Some(false);
        st.mode = Some(smooth_platform::power::Mode::Balanced);
        st.timer = Some(Timer { total: 60, ends: std::time::Instant::now(), paused: None, focus: false });
        st.notes = vec![smooth_platform::notify::Note { id: 1, app: "Mail".into(), aumid: String::new(), title: "Hi".into(), body: String::new(), at: 0, face: None, link: None }];
        st.code = Some(Code { digits: "123456".into(), from: "Messages".into(), copied: false, until: std::time::Instant::now() });
        st
    }
    fn track() -> smooth_platform::media::Track {
        smooth_platform::media::Track {
            app: String::new(),
            title: String::new(),
            artist: String::new(),
            cover: None,
            playing: false,
            position: 0.0,
            duration: 0.0,
            at: std::time::Instant::now(),
            can_next: false,
            can_prev: false,
            can_seek: false,
            sources: 1,
        }
    }
    /// What Enter on the first result would do, and the word the search goes back to.
    fn enter(st: &State, q: &str) -> (Act, Option<Word>) {
        match results(st, q).remove(0).act {
            Act::Slash(act, back) => (*act, back),
            other => (other, None),
        }
    }
    #[test]
    fn every_action_word_gives_a_row_or_a_reason() {
        for st in [state(), busy()] {
            for e in slash::ALL.iter().filter(|e| !e.is.shows()) {
                let v = results(&st, &format!("/{}", e.word));
                assert_eq!(v.len(), 1, "{}", e.word);
                assert!(!v[0].title.is_empty() && (!matches!(v[0].act, Act::None) || !v[0].sub.is_empty()), "{} says nothing", e.word);
            }
        }
    }
    #[test]
    fn a_word_does_what_it_says() {
        let st = busy();
        let level = |q: &str| match enter(&st, q) {
            (Act::Level(s, v), back) => (s, (v * 100.0).round() as i32, back),
            _ => panic!("{q} sets nothing"),
        };
        assert_eq!(level("/vol 40"), (Slide::Volume, 40, Some(Word::Sound)));
        assert_eq!(level("/v +10"), (Slide::Volume, 60, Some(Word::Sound)));
        assert_eq!(level("/bright 60"), (Slide::Brightness(st.monitor), 60, None));
        use smooth_platform::media::Cmd;
        assert!(matches!(enter(&st, "/play"), (Act::Media(Cmd::Toggle), None)));
        assert!(matches!(enter(&st, "/nx"), (Act::Media(Cmd::Next), None)));
        assert!(matches!(enter(&st, "/prev"), (Act::Media(Cmd::Prev), None)));
        assert!(matches!(enter(&st, "/mute"), (Act::Mute, None)));
        assert!(matches!(enter(&st, "/timer 10"), (Act::Timer(600), None)));
        assert!(matches!(enter(&st, "/tm 1h 30m"), (Act::Timer(5400), None)));
        assert!(matches!(enter(&st, "/stop"), (Act::TimerStop, None)));
        assert!(matches!(enter(&st, "/focus"), (Act::Focus, None)));
        assert!(matches!(enter(&st, "/clear"), (Act::NotesClear, None)));
        assert!(matches!(enter(&st, "/code"), (Act::CopyCode, None)));
        assert!(matches!(enter(&st, "/wifi off"), (Act::Wifi(false), Some(Word::Wifi))));
        assert!(matches!(enter(&st, "/bt on"), (Act::Bluetooth(true), Some(Word::Bluetooth))));
        assert!(matches!(enter(&st, "/eco"), (Act::Mode(smooth_platform::power::Mode::Efficiency), None)));
        assert!(matches!(enter(&st, "/fast"), (Act::Mode(smooth_platform::power::Mode::Performance), None)));
        for (q, check) in [("/dnd", 0), ("/dark", 1), ("/light", 2)] {
            let (Act::Set(f), None) = enter(&st, q) else { panic!("{q}") };
            let mut cfg = st.cfg.clone();
            f(&mut cfg);
            assert!([cfg.alerts.do_not_disturb, cfg.look.theme == Theme::Dark, cfg.look.theme == Theme::Light][check], "{q}");
        }
        assert!(matches!(enter(&st, "/todo buy milk"), (Act::Jot(Field::Todo, t), Some(Word::Todo)) if t == "buy milk"));
        assert!(matches!(enter(&st, "/add dentist 3pm tomorrow"), (Act::Jot(Field::Agenda, t), Some(Word::Calendar)) if t == "dentist 3pm tomorrow"));
        assert_eq!(results(&st, "/add dentist 3pm tomorrow")[0].title, "Add an appointment: dentist");
        assert_eq!(results(&st, "/todo call mum 5pm")[0].title, "Add an appointment: call mum", "with a time it is one");
        // Nothing is run that was not understood.
        for q in ["/vol loud", "/wifi maybe", "/timer soon", "/todo"] {
            assert!(results(&st, q).iter().all(|h| matches!(h.act, Act::Fill(_))), "{q}");
        }
        // A card that is there already needs no row to lead to it.
        let mut shown = busy();
        shown.card = launcher::card("/w");
        assert!(results(&shown, "/w").is_empty() && matches!(&results(&st, "/w")[..], [h] if matches!(h.act, Act::Fill(_))));
    }
    #[test]
    fn a_slash_is_not_a_search_of_anything_else() {
        let mut st = marked(&[("Weather and music", "https://weather.example/music")]);
        add(&mut st, &["Music Weather"]);
        let file = file_hit(&st, &file("music.txt"));
        for q in ["/", "/mu", "/music", "/weather tomorrow", "/nothing like it", "/usr/bin"] {
            let v = refresh(&st, q, std::slice::from_ref(&file));
            assert!(v.iter().all(|h| !matches!(h.act, Act::Url(_) | Act::Launch(_))), "{q}");
        }
        assert_eq!(results(&st, "/").len(), slash::ALL.len());
        assert_eq!(titles(&st, "/we")[0], "Weather");
        let music = results(&st, "/").remove(0);
        assert_eq!((music.title.as_str(), music.kind), ("Music", "/music  /m"));
        assert!(results(&st, "/add").remove(0).sub.ends_with("/add dentist 3pm tomorrow"));
    }
    #[test]
    fn words_are_found_by_their_names_too() {
        let st = busy();
        let v = results(&st, "music");
        let h = v.iter().find(|h| h.title == "Music" && h.kind == "Command").unwrap();
        assert!(matches!(&h.act, Act::Fill(t) if t == "/music "));
        assert_eq!(titles(&st, "settings").iter().filter(|t| *t == "Settings").count(), 1, "not twice");
    }
    #[test]
    fn a_word_is_learned_but_never_what_followed_it() {
        let st = busy();
        for q in ["/todo buy milk", "/add dentist 3pm", "/vol 40", "/timer 10", "/dnd"] {
            assert_eq!(key(&results(&st, q)[0]), None, "{q}");
        }
        for (q, k) in [("/c secret words", "/clipboard"), ("/w", "/weather"), ("/mus", "/music")] {
            assert_eq!(key(&results(&st, q)[0]).as_deref(), Some(k), "{q}");
        }
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    fn add(st: &mut State, names: &[&str]) {
        st.apps.extend(names.iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }));
    }
    /// Look for something and open the result with this name, as often as it says.
    fn open(st: &mut State, q: &str, title: &str, times: usize) {
        let h = results(st, q).into_iter().find(|h| h.title == title).unwrap();
        (0..times).for_each(|_| assert!(learn(st, &h), "{title}"));
    }
    fn titles(st: &State, q: &str) -> Vec<String> {
        results(st, q).into_iter().map(|h| h.title).collect()
    }
    #[test]
    fn what_was_opened_comes_first_among_similar_ones() {
        let mut st = state();
        assert_eq!(titles(&st, "not")[..2], ["Notion", "Notepad"]);
        open(&mut st, "notep", "Notepad", 1);
        assert_eq!(titles(&st, "not")[..2], ["Notepad", "Notion"]);
        open(&mut st, "notion", "Notion", 3);
        assert_eq!(titles(&st, "not")[..2], ["Notion", "Notepad"]);
        // Months later it is as if nothing had happened.
        open(&mut st, "notep", "Notepad", 9);
        st.now += 400 * 86400;
        assert_eq!(titles(&st, "not")[..2], ["Notion", "Notepad"]);
    }
    #[test]
    fn a_habit_never_beats_a_better_match() {
        let mut st = state();
        add(&mut st, &["Steam Support Center", "Terminal Studio", "Sort Team Emails At Midnight", "Outlook", "Look"]);
        for (q, title) in [("steam", "Steam Support Center"), ("steam", "Sort Team Emails At Midnight"), ("look", "Outlook"), ("stu", "Terminal Studio")] {
            open(&mut st, q, title, 1000);
        }
        // Being open counts too.
        st.tasks = vec![smooth_core::tasks::Task { id: "steam support center".into(), windows: vec![1], pinned: false }];
        assert_eq!(titles(&st, "steam")[..3], ["Steam", "Steam Support Center", "Sort Team Emails At Midnight"]);
        assert_eq!(titles(&st, "look")[..2], ["Look", "Outlook"]);
        add(&mut st, &["Stuff"]);
        assert_eq!(titles(&st, "stu")[..2], ["Stuff", "Terminal Studio"]);
        assert_eq!(titles(&st, "2+2")[0], "4");
    }
    #[test]
    fn without_learning_nothing_is_counted_and_nothing_moves() {
        let mut st = state();
        open(&mut st, "notep", "Notepad", 5);
        st.cfg.search.learn = false;
        assert_eq!(titles(&st, "not")[..2], ["Notion", "Notepad"]);
        let (h, before) = (results(&st, "notion").remove(0), st.habits.clone());
        assert!(!learn(&mut st, &h) && st.habits == before);
        assert_eq!(file_hit(&st, &file("a.txt")).score, 60);
        // What was learned is still there afterwards.
        st.cfg.search.learn = true;
        assert_eq!(titles(&st, "not")[0], "Notepad");
    }
    #[test]
    fn what_was_typed_is_never_remembered() {
        let mut st = state();
        st.wins = vec![smooth_platform::wins::Win { hwnd: 1, title: "Harbour plans".into(), aumid: String::new(), exe: String::new(), pid: 1, minimized: false, monitor: 1 }];
        for (q, kind) in [("yt lofi", "Web"), ("rust-lang.org", "Web"), ("harbour", "Web"), ("harbour", "Open window"), ("2+2*3", "Result"), ("timer 10", "Command"), ("shut", "Command")] {
            let h = results(&st, q).into_iter().find(|h| h.kind == kind).unwrap();
            assert_eq!(key(&h), None, "{q}: {}", h.title);
            assert!(!learn(&mut st, &h) && st.habits.is_empty());
        }
        for (q, k) in [
            ("notep", "notepad"),
            // A word of Smooth comes before the page of Windows with the same name.
            ("wallpaper", "/wallpaper"),
            ("date and time", "ms-settings:dateandtime"),
            ("windows security", "windowsdefender:"),
            ("screenshot", "ms-screenclip:"),
            ("clipboard", "Clips"),
            ("focus", "Focus"),
            ("colour picker", "ColorPicker"),
        ] {
            assert_eq!(key(&results(&st, q)[0]).as_deref(), Some(k));
        }
        assert_eq!(key(&file_hit(&st, &file("a.txt"))).as_deref(), Some(r"C:\a.txt"));
        // Neither a command nor what `kill` ends: one is typed, the other should not come closer to Enter.
        st.programs = vec![Program { exe: r"C:\B\Browser.exe".into(), ids: vec![(8, 1)] }];
        for q in ["> dir", "kill browser"] {
            assert_eq!(key(&results(&st, q)[0]), None, "{q}");
        }
    }
    fn file(name: &str) -> smooth_platform::files::Hit {
        smooth_platform::files::Hit { name: name.into(), path: format!(r"C:\{name}"), folder: false }
    }
    #[test]
    fn a_habit_counts_once_for_a_file() {
        let mut st = state();
        let h = file_hit(&st, &file("notes.txt"));
        (0..3).for_each(|_| assert!(learn(&mut st, &h)));
        assert_eq!((h.score, file_hit(&st, &file("notes.txt")).score, file_hit(&st, &file("nothing.txt")).score), (60, 90, 60));
        let mut v = results(&st, "notep");
        v.push(file_hit(&st, &file("notes.txt")));
        for _ in 0..3 {
            v = refresh(&st, "notep", &v);
            assert_eq!(v.iter().filter(|h| h.title == "notes.txt").map(|h| h.score).collect::<Vec<_>>(), [90]);
        }
        assert_eq!(v[0].title, "Notepad");
    }
    #[test]
    fn a_search_with_a_filter_is_about_files() {
        let mut st = state();
        let titles = |st: &State, q: &str| results(st, q).into_iter().map(|h| h.title).collect::<Vec<_>>();
        for q in ["ext:pdf", "note ext:pdf", "timer 10 size:>1mb", "yt dm:week"] {
            assert_eq!(titles(&st, q), [q]);
        }
        // Not finished yet: the words find what they find without it.
        assert!(titles(&st, "notep ext:").contains(&"Notepad".into()));
        assert_eq!(titles(&st, "size:"), ["size:"]);
        let file = file_hit(&st, &smooth_platform::files::Hit { name: "a.pdf".into(), path: r"C:\a.pdf".into(), folder: false });
        assert_eq!(refresh(&st, "ext:pdf", &[file])[0].title, "a.pdf");
        st.cfg.search.files = false;
        assert!(titles(&st, "notep ext:pdf").contains(&"Notepad".into()));
    }
    fn marked(pages: &[(&str, &str)]) -> State {
        State { bookmarks: pages.iter().filter_map(|(t, u)| Bookmark::new(t, u)).collect(), ..state() }
    }
    fn found(st: &State, q: &str) -> Vec<String> {
        results(st, q).into_iter().filter(|h| h.kind == "Bookmark").map(|h| h.title).collect()
    }
    #[test]
    fn bookmarks_are_found_below_an_app_of_the_same_name() {
        let st = marked(&[("Notion", "https://www.notion.so/"), ("Zażółć", "https://a.example/x"), ("Release notes", "https://github.com/x")]);
        let v = results(&st, "notion");
        assert!(matches!((&v[0].act, &v[1].act), (Act::Launch(id), Act::Url(u)) if id == "notion" && u == "https://www.notion.so/"));
        assert!(matches!(&v[1].more[..], [(_, _, Act::Copy(u))] if u == "https://www.notion.so/"));
        assert_eq!(found(&st, "zazolc"), ["Zażółć"]);
        assert_eq!(found(&st, "github"), ["Release notes"], "by its site");
        assert_eq!(found(&st, "n"), [""; 0], "one letter says too little");
        assert!(search::score("relsnotes", "Release notes").is_some() && found(&st, "relsnotes").is_empty(), "so do letters in between others");
        assert_eq!(found(&state(), "notion"), [""; 0]);
    }
    #[test]
    fn only_the_best_bookmarks_are_shown() {
        let mut st = marked(&[("A page about rust", "https://a.example/"), ("b", "https://rust.example/"), ("Rust book", "https://c.example/")]);
        assert_eq!(found(&st, "rust"), ["Rust book", "b", "A page about rust"]);
        st.bookmarks.extend((0..50).filter_map(|n| Bookmark::new(&format!("Rust {n}"), &format!("https://d.example/{n}"))));
        assert_eq!(found(&st, "rust").len(), 4);
        assert!(results(&st, "rust").iter().any(|h| h.kind == "Web"));
    }
    /// `cargo test --release -p smooth-shell -- --ignored --nocapture many_bookmarks`
    #[test]
    #[ignore = "measures"]
    fn many_bookmarks_do_not_slow_down_typing() {
        let words = ["Guide", "release", "notes", "Rust", "weather", "Zażółć", "how", "to", "build", "documentation", "News", "GitHub"];
        let title = |n: usize| (0..7).map(|k| words[(n * 7 + k * k * 5 + n / 12) % words.len()]).collect::<Vec<_>>().join(" ");
        let mut st = state();
        for on in [false, true] {
            if on {
                st.bookmarks = (0..10_000).filter_map(|n| Bookmark::new(&title(n), &format!("https://www.site{}.example/some/page/{n}", n % 900))).collect();
            }
            for q in ["ru", "github", "rust release", "qqqq", "site12", "how to build documentation"] {
                let mut took = [(); 41].map(|_| {
                    let t = std::time::Instant::now();
                    drop(results(&st, q));
                    t.elapsed()
                });
                took.sort();
                println!("{} bookmarks, {q}: {:?}, at best {:?}", st.bookmarks.len(), took[20], took[0]);
            }
        }
    }
    #[test]
    fn files_stay_in_the_order_they_came_in() {
        let mut st = state();
        add(&mut st, &["Report Viewer"]);
        let mut v: Vec<Hit> = ["report.pdf", "an old report.pdf", "r.pdf"].map(|n| file_hit(&st, &file(n))).into();
        v.extend(results(&st, "report"));
        sort(&mut v);
        let names: Vec<_> = v.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(names, ["Report Viewer", "report.pdf", "an old report.pdf", "r.pdf", "report"]);
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&st, &smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
}
