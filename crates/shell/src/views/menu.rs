//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::{AtRest, Bar, Calendar, Config, DateShows, Detail, Engine};
use smooth_core::files::{FileView, FilterKind, SortBy};
use smooth_core::i18n::tr;
use smooth_core::jumps;
use smooth_core::removal::{self, Remove};
use smooth_core::start::Tile;
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};
use smooth_platform::stats::{may_end, Process};
use smooth_platform::util;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// And one below it that says more.
const NOTE: char = '\u{1}';
const NOTE_H: f32 = 22.0;
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
pub fn ending(st: &State, p: &Process) -> String {
    tr("End {}?").replace("{}", &st.app_name(&p.exe))
}
/// What can be done with a program from a list of the hungriest: nothing with most of what belongs to Windows.
pub fn program(p: &Process) -> Option<Act> {
    p.exe.contains('\\').then(|| Act::Open(What::Menu(Menu::Program(p.clone()))))
}
fn items(st: &State, ctx: Ctx, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    let says = |glyph, label| Some(Item { glyph, label, act: Act::None, bad: false });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, ctx.monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            // Above the rest, as on the taskbar of Windows. The other lines need about 400 pixels.
            let most = (((ctx.h - 480.0) / ROW) as usize).clamp(3, 12);
            for group in jumps::fit(&st.jumps, most, &["New window", tr("New window")]) {
                let glyph = if group.title.is_empty() { g::RIGHT } else { g::CLOCK };
                if !group.title.is_empty() {
                    v.push(i(QUESTION, &group.title, Act::None));
                }
                let act = |j: &jumps::Jump| if j.exe.is_empty() { Act::Document(id.clone(), j.args.clone()) } else { Act::Jump(j.exe.clone(), j.args.clone()) };
                v.extend(group.jumps.iter().map(|j| i(glyph, &j.label, act(j))));
                v.push(None);
            }
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if st.in_tray {
                let (k, on) = (id.clone(), st.cfg.bar.by_tray.contains(id));
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| if on { c.bar.by_tray.retain(|x| *x != k) } else { c.bar.by_tray.push(k.clone()) }));
                v.push(i(if on { g::CHECK } else { NONE }, tr("Open by its tray icon"), act));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())));
            if st.cfg.bar.icons.contains_key(id) {
                v.push(i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())));
            }
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::MINIMIZE, tr("Minimize"), Act::MinimizeApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
                // Last, where Windows has it.
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
            }
            v
        }
        Menu::One(id, window) => {
            let mut v = items(st, ctx, &Menu::App(id.clone()));
            if st.windows_on(id, ctx.monitor).len() > 1 {
                v.push(i(g::CLOSE, tr("Close window"), Act::CloseWindow(*window)));
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            let start = st.start_pins();
            if let Some(f) = st.start_folder().filter(|f| f.apps.contains(id)) {
                v.push(i(g::BACK, tr("Move out of folder"), Act::MoveOut(f.id, id.clone())));
            } else if let Some(next) = start.neighbour(id) {
                // What dragging does, for the keyboard.
                v.extend(start.folders().take(4).map(|f| i(g::FOLDER, &tr("Move to {}").replacen("{}", &f.name, 1), Act::Group(id.clone(), Tile::Folder(f.id)))));
                v.push(i(g::ADD, &tr("New folder with {}").replacen("{}", &st.app_name(next), 1), Act::Group(id.clone(), Tile::App(next.into()))));
            }
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if st.cfg.search.all_apps && !start.contains(id) {
                let (k, hidden) = (id.clone(), st.cfg.search.hidden.contains(id));
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| if hidden { c.search.hidden.retain(|x| *x != k) } else { c.search.hidden.push(k.clone()) }));
                v.push(if hidden { i(g::APPS, tr("Show again"), act) } else { i(g::HIDE, tr("Hide from Start"), act) });
            }
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Letters => vec![],
        Menu::StartFolder(id) => {
            vec![i(g::FOLDER, tr("Open folder"), Act::StartTile(smooth_core::start::Tile::Folder(*id))), i(g::EDIT, tr("Rename"), Act::EditFolder(*id)), i(g::APPS, tr("Ungroup"), Act::Ungroup(*id))]
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::Program(p) => {
            let mut v = vec![i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.exe.clone()))];
            if may_end(p) {
                v.extend([None, bad(g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(p.clone()))))]);
            }
            v
        }
        Menu::Reset(p) => {
            let (what, keys) = super::settings::reset(*p);
            let does = Act::Set(std::rc::Rc::new(move |c| *c = c.reset(&keys)));
            vec![says(QUESTION, what.into()), says(NOTE, tr("What you pinned, hid or named stays").into()), None, bad(g::RESTART, tr("Reset"), does), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::End(p) => {
            let lost = says(NOTE, tr("What is not saved in it is lost").into());
            vec![says(QUESTION, ending(st, p)), lost, None, bad(g::STOP, tr("End task"), Act::EndProgram(p.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            let mut v = vec![
                i(g::WINDOW, tr("Open"), Act::Url(path.clone())),
                i(g::APPS, tr("Open with…"), Act::FilesOpenWith(path.clone())),
                i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())),
                i(g::COPY, tr("Copy the path"), Act::Copy(path.clone())),
                None,
                i(g::INFO, tr("Properties"), Act::FilesProperties(path.clone())),
            ];
            // The search finds files that are on no list.
            if st.recent.iter().any(|r| r.1.eq_ignore_ascii_case(path)) {
                v.extend([None, i(g::CLOSE, tr("Remove from the list"), Act::Unlist(path.clone()))]);
            }
            v
        }
        Menu::Bar => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)), None];
            }
            if !super::bar::opens_quick(st) {
                v.extend([i(g::WIFI[4], tr("Quick settings"), Act::Open(What::Quick(Quick::Main))), None]);
            }
            v.extend([
                i(g::FOLDER, tr("Files"), Act::Open(What::Files)),
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::ISLANDS, tr("What is on the bar"), Act::Open(What::Settings(Page::Islands))),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url(smooth_platform::util::system("taskmgr.exe"))),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Calendar => {
            let line = |of: Calendar| {
                i(if st.cfg.general.calendar == of { g::CHECK } else { NONE }, super::settings::calendar_name(of), Act::Set(std::rc::Rc::new(move |c: &mut Config| c.general.calendar = of)))
            };
            Calendar::MAIN.map(line).into()
        }
        Menu::SecondCalendar => {
            let line = |of: Calendar| {
                i(
                    if st.cfg.general.second_calendar == of { g::CHECK } else { NONE },
                    super::settings::calendar_name(of),
                    Act::Set(std::rc::Rc::new(move |c: &mut Config| c.general.second_calendar = of)),
                )
            };
            Calendar::ALL.iter().filter(|of| **of != st.cfg.general.calendar).map(|of| line(*of)).collect()
        }
        Menu::Fonts => {
            let now = st.cfg.look.font.as_str();
            let line = |font: &str, label: &str| {
                let chosen = font.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut Config| c.look.font = chosen.clone()));
                i(if now.eq_ignore_ascii_case(font) { g::CHECK } else { NONE }, label, act)
            };
            // The one in use comes first, even if it is not installed any more.
            let used = Some(now).filter(|n| !n.is_empty()).map(|n| line(n, n));
            let others = st.fonts.iter().filter(|f| !f.eq_ignore_ascii_case(now)).map(|f| line(f, f));
            [line("", tr("Like Windows"))].into_iter().chain(used).chain([None]).chain(others).collect()
        }
        Menu::Engine => {
            let now = st.cfg.search.engine;
            let line = |e: Engine, label: &str| i(if now == e { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c: &mut Config| c.search.engine = e)));
            Engine::KNOWN.iter().map(|k| line(k.0, k.1)).chain([None, line(Engine::Own, tr("Another one"))]).collect()
        }
        Menu::System => {
            let tools = ["Installed apps", "Power options", "Event Viewer", "About this PC", "Device Manager", "Network connections", "Disk Management", "Computer Management"];
            let mut v: Vec<_> = tools.into_iter().filter_map(search::tool).map(|(glyph, label, act)| i(glyph, label, act)).collect();
            v.extend([
                i(g::CODE, tr("Terminal"), Act::Terminal(false)),
                i(g::SHIELD, tr("Terminal (Admin)"), Act::Terminal(true)),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url(util::system("taskmgr.exe"))),
                i(g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
                i(g::FOLDER, tr("File Explorer"), Act::Url(util::files())),
                i(g::SEARCH, tr("Search"), Act::Open(What::Start)),
                i(g::WINDOW, tr("Run"), Act::RunDialog),
                None,
                i(g::POWER, tr("Shut down or sign out"), Act::Open(What::Menu(Menu::Power))),
                i(g::HIDE, tr("Show desktop"), Act::ShowDesktop),
            ]);
            v
        }
        Menu::Screens => {
            let now = st.only().map(|d| &d.key);
            let line = |key: Option<&String>, label: &str| i(if now == key { g::CHECK } else { NONE }, label, Act::Only(key.cloned()));
            [line(None, tr("All screens"))].into_iter().chain(st.choice().iter().map(|d| line(Some(&d.key), &d.name))).collect()
        }
        Menu::Date => {
            let line = |d: DateShows| {
                let act = Act::Set(std::rc::Rc::new(move |c: &mut smooth_core::config::Config| c.status.date = d));
                i(if st.cfg.status.date == d { g::CHECK } else { NONE }, &super::settings::date_name(st, d), act)
            };
            DateShows::ALL.iter().map(|d| line(*d)).collect()
        }
        Menu::Keyboard => {
            let now = &st.keyboard;
            let mut v: Vec<_> = now.layouts.iter().map(|l| i(if l.id == now.id { g::CHECK } else { NONE }, &l.name, Act::Keyboard(l.id))).collect();
            v.extend([None, i(g::SETTINGS, tr("Language settings"), Act::Url("ms-settings:regionlanguage".into()))]);
            v
        }
        Menu::AtRest => {
            let now = st.cfg.pill.at_rest;
            let line = |(which, label): (AtRest, &str)| i(if now == which { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.pill.at_rest = which)));
            super::settings::at_rest().map(line).into()
        }
        Menu::Desktops => {
            let desks = &st.desks;
            let mut v: Vec<_> = (0..desks.all.len()).map(|n| i(if n == desks.shown { g::CHECK } else { NONE }, &super::bar::desk_name(st, n), Act::Desktop(n))).collect();
            v.extend([None, i(g::ADD, tr("New desktop"), Act::NewDesktop)]);
            if desks.all.len() > 1 {
                v.push(i(g::CLOSE, tr("Close desktop"), Act::CloseDesktop));
            }
            v.extend([i(g::TASK_VIEW, tr("Task View"), Act::TaskView), None, i(g::ISLANDS, tr("What is on the bar"), Act::Open(What::Settings(Page::Islands)))]);
            v
        }
        Menu::Drive => {
            let bar = &st.cfg.bar;
            let line = |to: String, label: &str, now| i(if now { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.bar.drive = to.clone())));
            let shown = bar.drives(&st.stats.disks, |d| d.letter);
            let all = bar.drive == Bar::ALL_DRIVES;
            let mut v: Vec<_> = st.stats.disks.iter().map(|d| line(d.letter.into(), &d.name(), !all && shown.contains(d))).collect();
            v.push(line(Bar::ALL_DRIVES.into(), tr("All together"), all));
            v
        }
        Menu::RecycleBin => {
            if st.cfg.general.files_key {
                vec![i(g::FOLDER, tr("Open"), Act::FilesNav(smooth_core::files::Location::RecycleBin)), None, bad(g::DELETE, tr("Empty Recycle Bin"), Act::FilesConfirm(FileConfirm::EmptyRecycleBin))]
            } else {
                vec![i(g::FOLDER, tr("Open"), Act::Url(super::bar::BIN.into())), None, bad(g::DELETE, tr("Empty Recycle Bin"), Act::EmptyRecycleBin)]
            }
        }
        Menu::Adapter => {
            let now = &st.cfg.bar.adapter;
            let line = |id: &str, label: &str| {
                let to = id.to_string();
                i(if now == id { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.bar.adapter = to.clone())))
            };
            std::iter::once(line("", tr("Automatic"))).chain(st.adapters.iter().map(|a| line(&a.id, &a.name))).collect()
        }
        Menu::Card => {
            let now = &st.cfg.bar.card;
            let line = |to: &str, label: &str| {
                let to = to.to_string();
                i(if *now == to { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.bar.card = to.clone())))
            };
            std::iter::once(line("", tr("Automatic"))).chain(st.cards().iter().map(|c| line(c, c))).collect()
        }
        Menu::Limits => {
            let now = st.cfg.ai.detail;
            let line = |(which, label): (Detail, &str)| i(if now == which { g::CHECK } else { NONE }, label, Act::Set(std::rc::Rc::new(move |c| c.ai.detail = which)));
            super::settings::details().map(line).into()
        }
        Menu::Power => {
            let mut v = vec![i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)), i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep))];
            if st.can_hibernate {
                v.push(i(g::HIBERNATE, tr("Hibernate"), Act::Session(Session::Hibernate)));
            }
            v.extend([
                i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
                None,
                i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
                i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
            ]);
            v
        }
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone())), i(g::HIDE, tr("Hide this icon"), super::quick::toggle_hidden(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Sender(id, flash) => {
            let mut v = vec![i(if st.cfg.alerts.muted.contains(id) { g::CHECK } else { g::MUTE }, &tr("Keep {} quiet").replace("{}", &st.app_name(id)), Act::Hush(id.clone(), false))];
            if *flash {
                v.push(i(g::HIDE, tr("Ignore when it flashes"), Act::Hush(id.clone(), true)));
            }
            v
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.color().is_some() => v.extend(x.color().into_iter().flat_map(|c| [c.css_rgb(), c.css_hsl()]).map(|t| i(g::COPY, &t, Act::Copy(t.clone())))),
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))]);
                    if st.reads == Some(true) {
                        v.push(i(g::TEXT, tr("Copy the text in it"), Act::Words(p.clone())));
                    }
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
        Menu::Desktop(x, y) => {
            let desktop = smooth_platform::fs::desktop_dir();
            let dir = desktop.clone().unwrap_or_default();
            let has_clip = st.files.clip.as_ref().is_some_and(|c| !c.paths.is_empty()) || smooth_platform::clipboard::has_files();
            let mut v = vec![
                i(g::TERMINAL, tr("Command Prompt"), Act::FilesCmd(dir)),
                i(g::REFRESH, tr("Refresh"), Act::DesktopRefresh),
                i(g::FOLDER, tr("Open Files"), Act::Open(What::Files)),
                None,
                i(g::NEW_FOLDER, tr("New folder"), Act::FilesNewFolder(desktop.clone())),
                i(g::FILE, tr("New text document"), Act::FilesNewFile(desktop.clone())),
            ];
            if has_clip {
                v.push(i(g::PASTE, tr("Paste"), Act::FilesPaste(desktop)));
            }
            v.extend([None, i(g::MORE, tr("More options"), Act::Open(What::Menu(Menu::DesktopMore(*x, *y))))]);
            v
        }
        Menu::DesktopMore(x, y) => {
            let desktop = smooth_platform::fs::desktop_dir();
            let mut v = vec![bad(g::DELETE, tr("Empty Recycle Bin"), Act::FilesConfirm(FileConfirm::EmptyRecycleBin))];
            if let Some(d) = desktop {
                v.push(i(g::INFO, tr("Properties"), Act::FilesProperties(d)));
            }
            v.extend([
                None,
                i(g::SCREEN, tr("Display settings"), Act::OpenDisplaySettings),
                i(g::BRUSH, tr("Personalise"), Act::Open(What::Settings(Page::Look))),
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                None,
                i(g::LEFT, tr("Back"), Act::Open(What::Menu(Menu::Desktop(*x, *y)))),
            ]);
            v
        }
        Menu::DesktopItem(path, is_dir) => {
            let pinned = st.cfg.files.pinned.iter().any(|p| p.eq_ignore_ascii_case(path));
            let ext = std::path::Path::new(path).extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::FilesActivate(path.clone(), *is_dir))];
            if *is_dir {
                v.push(i(g::TERMINAL, tr("Open in Terminal"), Act::FilesTerminal(path.clone())));
                v.push(i(g::TERMINAL, tr("Command Prompt"), Act::FilesCmd(path.clone())));
                v.push(i(if pinned { g::UNPIN } else { g::PIN }, if pinned { tr("Unpin from Quick access") } else { tr("Pin to Quick access") }, Act::FilesPin(path.clone())));
            } else if !matches!(ext.as_str(), "lnk" | "url" | "exe") {
                v.push(i(g::APPS, tr("Open with…"), Act::FilesOpenWith(path.clone())));
            }
            v.extend([
                None,
                i(g::CUT, tr("Cut"), Act::FilesCut(vec![path.clone()])),
                i(g::COPY, tr("Copy"), Act::FilesCopy(vec![path.clone()])),
                i(g::RENAME, tr("Rename"), Act::FilesRenameDialog(path.clone())),
                i(g::SHARE, tr("Copy the path"), Act::Copy(path.clone())),
                None,
            ]);
            if !*is_dir && smooth_core::files::is_archive(&ext) {
                v.push(i(g::ARCHIVE, tr("Extract here"), Act::FilesExtract(path.clone(), false)));
                v.push(i(g::NEW_FOLDER, tr("Extract to folder"), Act::FilesExtract(path.clone(), true)));
            } else {
                v.push(i(g::ARCHIVE, tr("Compress to ZIP"), Act::FilesCompress(vec![path.clone()])));
            }
            v.extend([None, i(g::INFO, tr("Properties"), Act::FilesProperties(path.clone())), bad(g::DELETE, tr("Delete"), Act::FilesDelete(vec![path.clone()], false))]);
            v
        }
        Menu::DesktopWidget(w) => {
            let mut v = vec![];
            if st.cfg.widgets.pos(*w).is_some() {
                v.push(i(g::REFRESH, tr("Reset position"), Act::ResetWidgetPos(*w)));
            }
            v.push(i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Dev))));
            v
        }
        Menu::FileEntry(path, is_dir) => {
            let pinned = st.cfg.files.pinned.iter().any(|p| p.eq_ignore_ascii_case(path));
            let sel = st.files.selected();
            let targets = if sel.len() > 1 && sel.iter().any(|p| p.eq_ignore_ascii_case(path)) { sel.to_vec() } else { vec![path.clone()] };
            let ext = std::path::Path::new(path).extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::FilesActivate(path.clone(), *is_dir))];
            if *is_dir {
                v.push(i(g::ADD, tr("Open in new tab"), Act::FilesTabOpen(smooth_core::files::Location::Path(path.clone()))));
                v.push(i(g::TERMINAL, tr("Open in Terminal"), Act::FilesTerminal(path.clone())));
                v.push(i(if pinned { g::UNPIN } else { g::PIN }, if pinned { tr("Unpin from Quick access") } else { tr("Pin to Quick access") }, Act::FilesPin(path.clone())));
            } else {
                v.push(i(g::APPS, tr("Open with…"), Act::FilesOpenWith(path.clone())));
            }
            v.extend([
                i(g::FOLDER, tr("Open in Windows Explorer"), Act::FilesExplorer(path.clone())),
                None,
                i(g::CUT, tr("Cut"), Act::FilesCut(targets.clone())),
                i(g::COPY, tr("Copy"), Act::FilesCopy(targets.clone())),
                i(g::ADD, tr("Duplicate"), Act::FilesDuplicate(path.clone())),
                i(g::SHARE, tr("Copy the path"), Act::Copy(path.clone())),
                i(g::RENAME, tr("Rename"), Act::FilesRenameStart(path.clone())),
                None,
            ]);
            if !*is_dir && targets.len() == 1 && smooth_core::files::is_archive(&ext) {
                v.push(i(g::ARCHIVE, tr("Extract here"), Act::FilesExtract(path.clone(), false)));
                v.push(i(g::NEW_FOLDER, tr("Extract to folder"), Act::FilesExtract(path.clone(), true)));
            } else {
                v.push(i(g::ARCHIVE, tr("Compress to ZIP"), Act::FilesCompress(targets.clone())));
            }
            v.extend([None, i(g::INFO, tr("Properties"), Act::FilesProperties(path.clone())), bad(g::DELETE, tr("Delete"), Act::FilesDelete(targets, false))]);
            v
        }
        Menu::FilesDrive(path) => {
            let pinned = st.cfg.files.pinned.iter().any(|p| p.eq_ignore_ascii_case(path));
            let mut v = vec![
                i(g::WINDOW, tr("Open"), Act::FilesActivate(path.clone(), true)),
                i(g::ADD, tr("Open in new tab"), Act::FilesTabOpen(smooth_core::files::Location::Path(path.clone()))),
                i(g::TERMINAL, tr("Open in Terminal"), Act::FilesTerminal(path.clone())),
            ];
            if pinned {
                v.push(i(g::UNPIN, tr("Unpin from Quick access"), Act::FilesPin(path.clone())));
            }
            v.extend([i(g::FOLDER, tr("Open in Windows Explorer"), Act::FilesExplorer(path.clone())), None, i(g::INFO, tr("Properties"), Act::FilesProperties(path.clone()))]);
            v
        }
        Menu::FilesThisPc => {
            vec![
                i(g::WINDOW, tr("Open"), Act::FilesNav(smooth_core::files::Location::ThisPc)),
                i(g::ADD, tr("Open in new tab"), Act::FilesTabOpen(smooth_core::files::Location::ThisPc)),
                i(g::REFRESH, tr("Refresh"), Act::FilesRefresh),
                None,
                i(g::SCREEN, tr("Display settings"), Act::OpenDisplaySettings),
                i(g::INFO, tr("Properties"), Act::OpenSystemProps),
            ]
        }
        Menu::FilesNavPlace(loc) => {
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::FilesNav(loc.clone())), i(g::ADD, tr("Open in new tab"), Act::FilesTabOpen(loc.clone())), i(g::REFRESH, tr("Refresh"), Act::FilesRefresh)];
            match loc {
                smooth_core::files::Location::Network => {
                    v.push(None);
                    v.push(i(g::NETWORK, tr("Settings"), Act::Url("ms-settings:network".into())));
                }
                smooth_core::files::Location::Linux => {
                    v.push(None);
                    v.push(i(g::TERMINAL, tr("Open in Terminal"), Act::FilesTerminal(st.files.home_dir.clone())));
                }
                _ => {}
            }
            v
        }
        Menu::FilesTab(idx) => {
            let mut v = vec![i(g::ADD, tr("New tab"), Act::FilesTabNew), i(g::COPY, tr("Duplicate tab"), Act::FilesTabDuplicate(*idx))];
            if st.files.tabs.len() > 1 {
                v.push(None);
                v.push(i(g::CLOSE, tr("Close tab"), Act::FilesTabClose(*idx)));
                v.push(i(g::CLOSE, tr("Close other tabs"), Act::FilesTabCloseOthers(*idx)));
            }
            v
        }
        Menu::RecycleEntry(path) => {
            let sel = st.files.selected();
            let targets = if sel.len() > 1 && sel.iter().any(|p| p.eq_ignore_ascii_case(path)) { sel.to_vec() } else { vec![path.clone()] };
            vec![
                i(g::RESTORE, tr("Restore"), Act::FilesRecycleRestore(targets.clone())),
                bad(g::DELETE, tr("Delete permanently"), Act::FilesConfirm(FileConfirm::RecyclePurge(targets))),
                None,
                bad(g::DELETE, tr("Empty Recycle Bin"), Act::FilesConfirm(FileConfirm::EmptyRecycleBin)),
            ]
        }
        Menu::FilesBlank => {
            match st.files.location() {
                smooth_core::files::Location::RecycleBin => {
                    let mut v = vec![i(g::REFRESH, tr("Refresh"), Act::FilesRefresh)];
                    if !st.files.entries.is_empty() {
                        v.push(None);
                        v.push(bad(g::DELETE, tr("Empty Recycle Bin"), Act::FilesConfirm(FileConfirm::EmptyRecycleBin)));
                    }
                    return v;
                }
                smooth_core::files::Location::ThisPc => {
                    return vec![
                        i(g::REFRESH, tr("Refresh"), Act::FilesRefresh),
                        None,
                        i(g::SCREEN, tr("Display settings"), Act::OpenDisplaySettings),
                        i(g::INFO, tr("Properties"), Act::OpenSystemProps),
                    ];
                }
                smooth_core::files::Location::Home | smooth_core::files::Location::Gallery => {
                    return vec![i(g::REFRESH, tr("Refresh"), Act::FilesRefresh)];
                }
                smooth_core::files::Location::Network => {
                    return vec![i(g::REFRESH, tr("Refresh"), Act::FilesRefresh), None, i(g::NETWORK, tr("Settings"), Act::Url("ms-settings:network".into()))];
                }
                smooth_core::files::Location::Linux => {
                    return vec![i(g::REFRESH, tr("Refresh"), Act::FilesRefresh), None, i(g::TERMINAL, tr("Open in Terminal"), Act::FilesTerminal(st.files.home_dir.clone()))];
                }
                smooth_core::files::Location::Path(_) => {}
            }
            let dir = st.files.current_dir().map(String::from);
            let has_clip = st.files.clip.as_ref().is_some_and(|c| !c.paths.is_empty()) || smooth_platform::clipboard::has_files();
            let mut v = vec![i(g::REFRESH, tr("Refresh"), Act::FilesRefresh)];
            if has_clip {
                v.push(i(g::PASTE, tr("Paste"), Act::FilesPaste(None)));
            }
            v.extend([None, i(g::NEW_FOLDER, tr("New folder"), Act::FilesNewFolder(None)), i(g::FILE, tr("New text document"), Act::FilesNewFile(None))]);
            if let Some(d) = dir {
                v.extend([
                    None,
                    i(g::TERMINAL, tr("Open in Terminal"), Act::FilesTerminal(d.clone())),
                    i(g::FOLDER, tr("Open in Windows Explorer"), Act::FilesExplorer(d.clone())),
                    i(g::INFO, tr("Properties"), Act::FilesProperties(d)),
                ]);
            }
            v
        }
        Menu::FilesNew => {
            vec![i(g::NEW_FOLDER, tr("New folder"), Act::FilesNewFolder(None)), i(g::FILE, tr("New text document"), Act::FilesNewFile(None))]
        }
        Menu::FilesSort => {
            let f = &st.files;
            let row = |sb: SortBy, label: &str| i(if f.sort == sb { g::CHECK } else { NONE }, label, Act::FilesSort(sb));
            vec![
                row(SortBy::Name, tr("Name")),
                row(SortBy::Modified, tr("Date modified")),
                row(SortBy::Type, tr("Type")),
                row(SortBy::Size, tr("Size")),
                None,
                i(if f.asc { g::CHECK } else { NONE }, tr("Ascending"), if f.asc { Act::None } else { Act::FilesSortDir }),
                i(if !f.asc { g::CHECK } else { NONE }, tr("Descending"), if !f.asc { Act::None } else { Act::FilesSortDir }),
            ]
        }
        Menu::FilesView => {
            let cur = st.cfg.files.view;
            vec![
                i(if cur == FileView::Details { g::CHECK } else { NONE }, tr("List"), Act::FilesView(FileView::Details)),
                i(if cur == FileView::Grid { g::CHECK } else { NONE }, tr("Grid"), Act::FilesView(FileView::Grid)),
                None,
                i(if st.cfg.files.show_hidden { g::CHECK } else { NONE }, tr("Show hidden files"), Act::FilesToggleHidden),
                i(if st.cfg.files.details { g::CHECK } else { NONE }, tr("Details pane"), Act::FilesToggleDetails),
            ]
        }
        Menu::FilesFilter => {
            let cur = st.files.filter;
            let label = |k: FilterKind| match k {
                FilterKind::All => tr("All"),
                FilterKind::Folders => tr("Folders"),
                FilterKind::Documents => tr("Documents"),
                FilterKind::Images => tr("Pictures"),
                FilterKind::Audio => tr("Audio"),
                FilterKind::Video => tr("Video"),
            };
            FilterKind::ALL.iter().map(|&k| i(if cur == k { g::CHECK } else { NONE }, label(k), Act::FilesFilter(k))).collect()
        }
        Menu::FileProps(_) | Menu::FileOpenWith(_) | Menu::FileConfirm(_) | Menu::DisplaySettings => vec![],
    }
}

/// The letters stand in rows, so that they are close to each other.
const LETTER: f32 = 38.0;
const LETTERS: usize = 7;

fn letters(ui: &mut Ui) {
    let mut a = ui.p.area().inset(7.0, 7.0);
    let all = crate::views::start::letters(ui.st);
    for row in all.chunks(LETTERS) {
        let mut line = a.cut_top(LETTER);
        for (l, _) in row {
            let (r, l) = (line.cut_left(LETTER), l.to_string());
            ui.spot(r.inset(1.0, 1.0), &l, 11.0, Act::Letter(l.chars().next().unwrap_or_default()));
            ui.center(&l, r, 14.0, 600, ui.c.text);
        }
    }
}

/// So much of a list without end is seen at once. The half row says that there is more.
const SEEN: f32 = 10.5 * ROW;
fn scrolls(m: &Menu) -> bool {
    *m == Menu::Fonts
}
/// The languages are read down one column after the other, so that all of them are seen at once.
fn columns(m: &Menu) -> usize {
    match m {
        Menu::Language => 3,
        _ => 1,
    }
}
fn tall(i: &Option<Item>, row: f32) -> f32 {
    match i {
        None => GAP,
        Some(i) if i.glyph == NOTE => NOTE_H,
        Some(_) => row,
    }
}
fn height(items: &[Option<Item>], row: f32) -> f32 {
    items.iter().map(|i| tall(i, row)).sum()
}
/// Less where a long menu would not fit above the bar otherwise.
fn row_height(ctx: Ctx, items: &[Option<Item>]) -> f32 {
    let rows = items.iter().flatten().count().max(1);
    let room = ctx.h - 90.0 - (items.len() - rows) as f32 * GAP;
    (room / rows as f32).floor().clamp(20.0, ROW)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    match m {
        Menu::Letters => {
            let n = crate::views::start::letters(st).len().max(1);
            return (n.min(LETTERS) as f32 * LETTER + 14.0, n.div_ceil(LETTERS) as f32 * LETTER + 14.0);
        }
        Menu::FileProps(_) => return super::files::props_size(st),
        Menu::FileOpenWith(_) => return super::files::open_with_size(),
        Menu::FileConfirm(_) => return super::files::confirm_size(),
        Menu::DisplaySettings => return super::files::display_size(st),
        _ => {}
    }
    let v = items(st, ctx, m);
    let w = v.iter().flatten().map(|i| match i.glyph {
        QUESTION => sh.measure(&i.label, 13.0, 600, None).0 - 28.0,
        NOTE => sh.measure(&i.label, 12.0, 400, None).0 - 28.0,
        _ => sh.measure(&i.label, 13.0, 400, None).0,
    });
    let cols = columns(m);
    let w = w.fold(if cols > 1 { 0.0 } else { 120.0 }, f32::max).min(if matches!(m, Menu::App(_)) { 400.0 } else { 320.0 });
    let first = &v[..v.len().div_ceil(cols)];
    let h = if scrolls(m) { height(&v, ROW).min(SEEN) } else { height(first, row_height(ctx, first)) };
    ((w.ceil() + 54.0) * cols as f32 + 14.0, h + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    match m {
        Menu::Letters => return letters(ui),
        Menu::FileProps(p) => return super::files::draw_props(ui, p),
        Menu::FileOpenWith(p) => return super::files::draw_open_with(ui, p),
        Menu::FileConfirm(c) => return super::files::draw_confirm(ui, c),
        Menu::DisplaySettings => return super::files::draw_display(ui),
        _ => {}
    }
    let mut a = ui.p.area().inset(7.0, 7.0);
    let mut items = items(ui.st, ui.ctx, m);
    if scrolls(m) {
        ui.out.body = Some((a, height(&items, ROW)));
        return;
    }
    let (n, w) = (items.len().div_ceil(columns(m)), a.w / columns(m) as f32);
    let row = row_height(ui.ctx, &items[..n]);
    while !items.is_empty() {
        let rest = items.split_off(n.min(items.len()));
        rows(ui, a.cut_left(w), std::mem::replace(&mut items, rest), row);
    }
}
/// The rows of a menu that scrolls.
pub fn body(ui: &mut Ui, m: &Menu) {
    rows(ui, ui.p.area(), items(ui.st, ui.ctx, m), ROW);
}
fn rows(ui: &mut Ui, mut a: Rect, items: Vec<Option<Item>>, row: f32) {
    let c = ui.c;
    for i in items {
        let r = a.cut_top(tall(&i, row));
        let Some(i) = i else {
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        if i.glyph == NOTE {
            ui.text(&i.label, rect(r.x + 11.0, r.y - 5.0, r.w - 22.0, 18.0), 12.0, 400, c.dim);
            continue;
        }
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if i.glyph != NONE {
            ui.p.icon(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_typeface_in_use_comes_first_and_only_once() {
        let mut st = crate::ui::tests::state();
        st.fonts = ["Arial", "Consolas", "Georgia"].map(String::from).into();
        let mut list = |font: &str| {
            st.cfg.look.font = font.into();
            let all = items(&st, crate::ui::tests::screen(1080.0), &Menu::Fonts);
            let chosen: Vec<_> = all.iter().flatten().filter(|i| i.glyph == g::CHECK).map(|i| i.label.clone()).collect();
            (chosen, all.into_iter().flatten().skip(1).map(|i| i.label).collect::<Vec<_>>())
        };
        assert_eq!(list(""), (vec!["Like Windows".into()], vec!["Arial".into(), "Consolas".into(), "Georgia".into()]));
        assert_eq!(list("georgia"), (vec!["georgia".into()], vec!["georgia".into(), "Arial".into(), "Consolas".into()]));
        assert_eq!(list("Gone").1.len(), 4, "one that is not there any more can be seen and left");
    }
}
