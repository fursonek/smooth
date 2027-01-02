//! Storage, installed apps, the wallpaper and the windows of games.
use super::windows::Thing;
use super::*;
use crate::pc::Do;
use smooth_core::removal::Remove;
use smooth_platform::engine::Cmd;
use smooth_platform::wallpaper::Fit;

pub fn storage(l: &mut List) {
    let st = l.ui.st;
    let pc = &st.pc;
    l.section(tr("Disks"));
    l.there(tr("Disks"), Page::Storage);
    for d in &pc.disks {
        let used = d.total.saturating_sub(d.free);
        let sub = format!("{} of {} used, {} free", bytes(used), bytes(d.total), bytes(d.free));
        disk(l, &d.name(), &sub, used as f32 / d.total.max(1) as f32, d.letter);
    }
    l.section("Free up space");
    match &pc.junk {
        _ if pc.cleaning => l.thing(Thing::new(g::DELETE, "Old temporary files", "Deleting…"), &[]),
        None => l.note("Counting what could go…"),
        Some(j) => {
            let (temp, bin) = (format!("{}, not touched for a week", bytes(j.temp)), bytes(j.bin));
            let clean = [(tr("Delete"), Kind::Normal, Act::Open(What::Menu(Menu::Clean)))];
            l.thing(Thing::new(g::DELETE, "Old temporary files", if j.temp > 0 { &temp } else { "Nothing to delete" }), if j.temp > 0 { &clean } else { &[] });
            let empty = [("Empty", Kind::Normal, Act::EmptyRecycleBin)];
            l.thing(Thing::new(g::DELETE, tr("Recycle Bin"), if j.bin > 0 { &bin } else { "Empty" }), if j.bin > 0 { &empty } else { &[] });
        }
    }
    l.there("Old temporary files", Page::Storage);
    if let Some((_, exe)) = st.winrust_options.programs.iter().find(|p| p.0 == "Disk analysis") {
        l.button("What takes up the space", "WinRust's disk analysis", tr("Open"), Act::Jump(exe.clone(), String::new()));
    }
    l.by_windows("Clean up by itself", "And the rest of an old Windows", "storagesense");
    l.section("Make folders smaller");
    l.note("Windows keeps the files of a folder smaller on the disk, and games and programs read them as before. An update of a game writes some of them at full size again.");
    for (f, x) in &pc.folders {
        folder(l, f, x);
    }
    l.button("A game from Steam", "", tr("Choose"), Act::Open(What::Menu(Menu::Folders)));
    l.button("Another folder", "", tr("Choose"), Act::Pc(Do::Folder(None)));
}

fn disk(l: &mut List, name: &str, sub: &str, full: f32, letter: char) {
    if l.find.is_some() {
        return;
    }
    let r = l.a.cut_top(76.0).inset(0.0, 3.0);
    if l.dry {
        return;
    }
    let (c, ui) = (l.ui.c, &mut *l.ui);
    ui.plate(r, ROW_RADIUS, c.card);
    let q = r.inset(ROW_PAD, 0.0);
    ui.text(name, rect(q.x, q.y + 9.0, q.w * 0.5, 20.0), 13.5, 400, c.text);
    ui.right(sub, rect(q.x + q.w * 0.4, q.y + 9.0, q.w * 0.6, 20.0), 12.0, 400, c.faint);
    let b = rect(q.x, q.y + 42.0, q.w, 10.0);
    ui.p.fill(b, 5.0, c.track);
    ui.p.fill(rect(b.x, b.y, (b.w * full).max(10.0), b.h), 5.0, if full > 0.92 { c.warn } else { c.accent });
    ui.spot(r, name, ROW_RADIUS, Act::Url(format!("{letter}:\\"))).detail = sub.into();
}

fn folder(l: &mut List, f: &str, x: &crate::pc::Folder) {
    let game = l.ui.st.apps.iter().find(|a| !a.place.is_empty() && crate::pc::path(&a.place).eq_ignore_ascii_case(f));
    let name = game.map_or_else(|| f.rsplit('\\').next().unwrap_or(f).to_string(), |a| a.name.clone());
    let sub = match x.sizes {
        _ if x.busy => "Windows is working on it. This takes minutes for a large game".into(),
        None => "Counting…".to_string(),
        Some((all, real)) if x.small() => format!("{} take {}, {} saved", bytes(all), bytes(real), bytes(all - real)),
        Some((all, _)) => bytes(all),
    };
    let mut b = vec![];
    if !x.busy && x.sizes.is_some() {
        if x.small() {
            b.push(("Full size", Kind::Normal, Act::Pc(Do::Shrink(f.into(), false))));
        } else {
            b.push((tr("Remove"), Kind::Quiet, Act::Pc(Do::Leave(f.into()))));
            b.push(("Make smaller", Kind::Normal, Act::Pc(Do::Shrink(f.into(), true))));
        }
    }
    l.thing(Thing { lit: x.small(), ..Thing::new(if game.is_some() { g::GAMEPAD } else { g::FOLDER }, &name, &sub) }, &b);
}

pub fn programs(l: &mut List) {
    let st = l.ui.st;
    if !st.pc.defaults.is_empty() {
        l.section("What opens links and files");
    }
    for (kind, app) in &st.pc.defaults {
        l.thing(Thing::new(g::LINK, kind, app), &[]);
    }
    l.more("Change the default apps", "Windows lets nobody else do that", "defaultapps");
    l.section("Installed apps");
    l.by_windows("Drivers and other parts", "Everything Windows lists, with its size", "appsfeatures");
    l.there("Uninstall an app", Page::Programs);
    if l.find.is_some() {
        return;
    }
    let r = l.a.cut_top(46.0).inset(0.0, 4.0);
    if !l.dry {
        l.ui.field(r, Field::Programs, "Find an app", Some(g::SEARCH), 13.0);
    }
    let q = st.query(Field::Programs);
    let mut all: Vec<_> = st.apps.iter().filter(|a| !matches!(a.remove, Remove::No | Remove::List) && (q.trim().is_empty() || mentions(&q, &[&a.name]))).collect();
    all.sort_by_key(|a| a.name.to_lowercase());
    for a in &all {
        app(l, &a.id, &a.name);
    }
    if all.is_empty() {
        l.note(tr("Nothing found"));
    }
}
fn app(l: &mut List, id: &str, name: &str) {
    let r = l.a.cut_top(54.0).inset(0.0, 2.0);
    if l.dry {
        return;
    }
    let (c, ui) = (l.ui.c, &mut *l.ui);
    ui.plate(r, ROW_RADIUS, c.card);
    let mut q = r.inset(ROW_PAD, 0.0);
    let i = q.cut_left(28.0).center(28.0, 28.0);
    ui.picture(&IconRef::App(id.into()), i);
    q.cut_left(14.0);
    let label = tr("Uninstall");
    let w = ui.p.measure(label, 13.0, 600) + 28.0;
    ui.button(q.cut_right(w).center(w, 32.0), None, label, Kind::Normal, Act::Open(What::Menu(Menu::Uninstall(id.into())))).detail = name.into();
    q.cut_right(8.0);
    ui.text(name, q, 13.5, 400, c.text);
}

pub fn wallpaper(l: &mut List) {
    let st = l.ui.st;
    let pc = &st.pc;
    // The one the settings are on.
    let n = pc.number(l.ui.ctx.monitor);
    if st.displays.len() > 1 {
        l.note("What you choose is for the screen this window is on.");
    }
    if let Some(e) = &pc.engine {
        let now = e.on(n).filter(|_| e.runs).and_then(|i| e.all.get(i));
        l.section("Wallpaper Engine");
        if e.runs {
            l.choose("Movement", "", &[(tr("Play").to_string(), false, Act::Pc(Do::Engine(Cmd::Play))), (tr("Pause").to_string(), false, Act::Pc(Do::Engine(Cmd::Pause)))]);
            l.choose(tr("Sound"), "", &[(tr("On").to_string(), false, Act::Pc(Do::Engine(Cmd::Unmute))), (tr("Off").to_string(), false, Act::Pc(Do::Engine(Cmd::Mute)))]);
        }
        if let Some(w) = now {
            l.button("Show the picture of Windows instead", &w.title, "Switch off", Act::Pc(Do::Engine(Cmd::Leave(n))));
        }
        l.button("More wallpapers, and their settings", "", tr("Open"), Act::Url("steam://rungameid/431960".into()));
        let all: Vec<Tile4> = e.all.iter().map(|w| (w.preview.as_str(), w.title.clone(), now == Some(w), Act::Pc(Do::Engine(Cmd::Show(w.folder.clone(), n))))).collect();
        tiles(l, &all);
    }
    l.there("Wallpaper Engine", Page::Wallpaper);
    l.section("Pictures");
    l.button("A picture of your own", "", tr("Choose"), Act::Pc(Do::Picture(None)));
    if let Some(now) = pc.fit {
        let all = [("Fill", Fit::Fill), ("Fit", Fit::Fit), ("Stretch", Fit::Stretch), ("Centre", Fit::Centre), ("Tile", Fit::Tile)];
        l.choose("On the screen", "", &all.map(|(name, f)| (name.to_string(), f == now, Act::Pc(Do::Fit(f)))));
    }
    let all: Vec<Tile4> = st.wallpapers.iter().map(|p| (p.as_str(), smooth_platform::util::file_stem(p), false, Act::Pc(Do::Picture(Some(p.clone()))))).collect();
    tiles(l, &all);
    l.section("More about the wallpaper");
    l.by_windows("Slideshow, Spotlight and plain colours", "", "personalization-background");
}

/// A picture with its name below: where it is, what it is called, whether it is the one in use.
type Tile4<'x> = (&'x str, String, bool, Act);
const TILE: f32 = 122.0;
fn tiles(l: &mut List, all: &[Tile4]) {
    if l.find.is_some() {
        return;
    }
    for row in all.chunks(4) {
        let line = l.a.cut_top(TILE);
        if l.dry {
            continue;
        }
        let (c, ui) = (l.ui.c, &mut *l.ui);
        for ((file, name, on, act), r) in row.iter().zip(line.columns(4, 10.0)) {
            let r = rect(r.x, r.y + 4.0, r.w, r.h - 8.0);
            let p = rect(r.x, r.y, r.w, r.h - 24.0);
            match Some(file).filter(|f| !f.is_empty() && ui.p.sees(p)).and_then(|f| ui.st.icon(&format!("wall:{f}"))) {
                Some(b) => ui.p.image(&b, p, 12.0, 1.0),
                None => {
                    ui.plate(p, 12.0, c.card);
                    ui.p.icon(g::PICTURE, p, 18.0, c.faint);
                }
            }
            if *on {
                ui.p.stroke(p, 12.0, 2.5, c.accent);
            }
            ui.text(name, rect(r.x + 4.0, p.bottom() + 3.0, r.w - 8.0, 18.0), 12.0, if *on { 600 } else { 400 }, if *on { c.text } else { c.dim });
            ui.spot(r, name, 12.0, act.clone()).role = Role::Radio(*on);
        }
    }
}

pub fn games(l: &mut List) {
    let st = l.ui.st;
    let always = &st.cfg.games.borderless;
    l.section("Borderless windows");
    l.note("The window of a game loses its frame and fills the screen, so that you can switch to other programs at once. Set the game itself to \u{201c}windowed\u{201d} first.");
    l.there("Make a game borderless", Page::Games);
    let mut any = false;
    for w in st.wins.iter().filter(|w| !w.minimized) {
        let on = st.pc.borderless.contains(&w.hwnd);
        // What was made borderless can always be put back.
        if !on && !st.is_game(w) {
            continue;
        }
        any = true;
        let kept = always.iter().any(|e| e.eq_ignore_ascii_case(&w.exe));
        let mut b = vec![];
        if !kept && !w.exe.is_empty() && on {
            b.push(("Always", Kind::Normal, Act::Pc(Do::Always(w.exe.clone(), true))));
        }
        if !on && smooth_core::games::said(&w.exe, &st.cfg.games.exes) {
            b.push(("No game", Kind::Normal, Act::Pc(Do::Game(w.exe.clone(), false))));
        }
        b.push(if on { ("Put back", Kind::Normal, Act::Pc(Do::Borderless(w.hwnd, false))) } else { ("Borderless", Kind::Normal, Act::Pc(Do::Borderless(w.hwnd, true))) });
        if !on && !w.exe.is_empty() {
            b.insert(0, ("Enlarge", Kind::Normal, Act::Pc(Do::Enlarge(Some(w.hwnd)))));
        }
        let sub = if on && kept {
            "Borderless, and always from now on".into()
        } else if on {
            "Borderless".into()
        } else {
            smooth_platform::util::file_stem(&w.exe)
        };
        l.thing(Thing { lit: on, ..Thing::new(g::GAMEPAD, &w.title, &sub) }, &b);
    }
    if !any {
        l.thing(Thing::new(g::GAMEPAD, "No game is open", "Start one, and it appears here"), &[]);
    }
    l.button("Is a game missing?", "Choose it from the open programs", tr("Choose"), Act::Open(What::Menu(Menu::NewGame)));
    if !always.is_empty() {
        l.section("Always borderless");
    }
    for e in always {
        l.button(&smooth_platform::util::file_stem(e), e, tr("Remove"), Act::Pc(Do::Always(e.clone(), false)));
    }
    l.section("Larger picture");
    l.note("A game in a small window fills the screen, sharper than if the game did that itself. It ends when you switch to another window.");
    l.there("Make a small window fill the screen", Page::Games);
    let sub = if st.pc.shortcut_taken { "Another program uses this shortcut" } else { "For the window in front, and back again" };
    l.toggle("Win + Shift + Z", sub, st.cfg.games.enlarge_key, |c| c.games.enlarge_key ^= true);
    let dots = st.cfg.games.dots;
    l.choose("Picture", "", &[("Sharp".into(), !dots, Act::Set(std::rc::Rc::new(|c| c.games.dots = false))), ("Square pixels".into(), dots, Act::Set(std::rc::Rc::new(|c| c.games.dots = true)))]);
    l.section("More about games");
    l.toggle(tr("Step aside for games"), tr("Hides the bar in full-screen games. Win and Alt+Tab follow your shortcut settings"), st.cfg.games.step_aside, |c| c.games.step_aside ^= true);
    l.by_windows("Game mode and recording", "", "gaming-gamemode");
}
