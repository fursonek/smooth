//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{floats, grows_from, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use crate::win;
use smooth_core::agents::Maker;
use smooth_core::config::{Island, Several, Tool, Tools};
use smooth_core::edit::TextBox;
use smooth_core::files::{ClipOp, FileClipboard, Location, SortBy};
use smooth_core::i18n::tr;
use smooth_core::layout::Seat;
use smooth_core::removal::Remove;
use smooth_core::start::{StartPins, Tile};
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::toast::Click;
use smooth_core::{feeds, quickadd, rect, Rect};
use smooth_platform::{apps, audio, clipboard, desks, media, net, notify, power, stats, taskbar, tray, util, vault, wallpaper, wins};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

/// Open an address, a file or a program, or what stands in for it. Takes a while, so call it on its own thread.
pub fn launch(tools: &Tools, target: &str) {
    let Ok(exported) = vault::lend(target) else { return };
    let target = exported.as_str();
    if let Some((t, words)) = Tool::of(target, std::path::Path::new(target).is_dir()) {
        // One that is gone leaves the work to Windows again.
        if let Some(p) = tools.chosen(t).filter(|p| std::path::Path::new(p).is_file()) {
            util::run(p, &words, false);
            return;
        }
    }
    util::open(target);
}

/// Whether an entry of a menu is done at once, without a window or a panel that would want the keyboard.
fn brings_nothing(a: &Act) -> bool {
    matches!(
        a,
        Act::None
            | Act::Pin(_)
            | Act::Unpin(_)
            | Act::StartPin(..)
            | Act::ResetIcon(_)
            | Act::HideApp(_)
            | Act::CloseApp(_)
            | Act::MinimizeApp(_)
            | Act::MinimizeWindow(_)
            | Act::EndTask(_)
            | Act::EndProcess(_)
            | Act::EndProgram(_)
            | Act::Set(_)
            | Act::Hush(..)
            | Act::Only(_)
            | Act::RestartExplorer
            | Act::Keyboard(_)
            | Act::DesktopRefresh
            | Act::Copy(_)
            | Act::FilesNewFolder(_)
            | Act::FilesNewFile(_)
            | Act::FilesPaste(_)
            | Act::FilesCut(_)
            | Act::FilesCopy(_)
            | Act::FilesDelete(..)
            | Act::FilesSort(_)
            | Act::FilesSortDir
            | Act::FilesView(_)
            | Act::FilesFilter(_)
            | Act::FilesToggleHidden
            | Act::FilesToggleDetails
            | Act::FilesPin(_)
            | Act::FilesClearSelection
            | Act::FilesTabOpen(_)
            | Act::FilesDuplicate(_)
            | Act::FilesCompress(_)
            | Act::FilesExtract(..)
            | Act::FilesRecycleRestore(_)
            | Act::FilesRecycleEmpty
            | Act::FilesRecyclePurge(_)
            | Act::FilesSetAttr(..)
            | Act::FilesTabDuplicate(_)
            | Act::FilesTabCloseOthers(_)
            | Act::CloseMenu
            | Act::SetWidgetPlace(..)
            | Act::ResetWidgetPos(_)
            | Act::SelectDisplay(_)
            | Act::SetRefreshRate(..)
    )
}

/// Dialog actions that update state in place without closing the glass dialog.
fn keeps_dialog(a: &Act) -> bool {
    matches!(
        a,
        Act::Field(_)
            | Act::Slide(_)
            | Act::Set(_)
            | Act::Night(_)
            | Act::AllDark(_)
            | Act::SelectDisplay(_)
            | Act::SetRefreshRate(..)
            | Act::FilesSetAttr(..)
            | Act::Copy(_)
            | Act::Submit(Field::PropsName)
            | Act::None
    )
}

impl App {
    /// Switch something of the network on or off. Answers from before that do not count.
    fn switch(&mut self, c: net::Cmd) {
        self.switched += 1;
        let _ = self.to.net.send(c);
    }
    pub fn run_dialog(&mut self) {
        self.close(false);
        util::thread("run", || {
            taskbar::run_dialog();
        });
    }
    pub fn show_desktop(&mut self) {
        self.close(false);
        if !taskbar::toggle_desktop() {
            self.say(tr("Show desktop"), tr("That did not work"));
        }
    }
    /// Does something with the virtual desktops, or says that Windows did not take it.
    fn at_desks(&mut self, done: impl FnOnce() -> bool) {
        self.close(false);
        if !self.run.hands_off && !done() {
            self.say(tr("Virtual desktops"), tr("That did not work"));
        }
    }
    /// So many desktops further, but not past the last or the first one.
    pub fn next_desk(&mut self, by: isize) {
        let now = self.st.desks.shown as isize;
        let to = (now + by).clamp(0, self.st.desks.all.len() as isize - 1);
        if to != now {
            self.at_desks(|| desks::go(to - now));
        }
    }
    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it, unless an interactive glass dialog keeps focus.
        let menu_from = self.shown.menu.as_ref().map(|p| (p.from.x, p.from.y));
        let in_dialog = self.shown.menu.as_ref().is_some_and(|p| matches!(&p.what, What::Menu(m) if m.is_dialog()));
        let chosen = at.slot == Slot::Menu && !(in_dialog && keeps_dialog(&a));
        if chosen {
            self.close_menu();
        }
        let done = chosen && brings_nothing(&a);
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                let mut point = if at.slot == Slot::Menu { menu_from.unwrap_or((at.x, at.y)) } else { (at.x, at.y) };
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if let Slot::Bar(i) = at.slot {
                    if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i)) {
                        let was = self.screen(at.monitor).and_then(|s| s.island(i));
                        // The keyboard goes back to the same window, only later.
                        let before = self.before;
                        self.close(false);
                        self.before = before;
                        if let Some((was, is)) = was.zip(self.screen(at.monitor).and_then(|s| s.resting_island(&self.st, i))) {
                            point = crate::layout::follow_island(self.st.cfg.bar.edge, point, was, is);
                        }
                    }
                }
                self.open_menu(What::Menu(m), at.monitor, point.0, point.1)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(What::Start) if self.st.cfg.search.windows_start => {
                self.close(false);
                taskbar::open_start();
            }
            Act::Toggle(w) => {
                if crate::overlay::is_sheet(&w) {
                    if self.is_open(&w, at.monitor) {
                        self.close_sheet(true)
                    } else {
                        self.open(w, Some(at.monitor), None)
                    }
                } else if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (floats(&self.st, &w) || matches!(w, What::Widget(smooth_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => {
                if at.slot == Slot::Window {
                    self.close_sheet(true);
                } else {
                    self.close(true);
                }
            }
            Act::MinimizeSheet => self.minimize_sheet(),
            Act::SettingsMaximize => {
                self.st.settings_maximized ^= true;
                self.dirty |= topic::VIEW;
            }
            // The menu has the keyboard at the moment.
            Act::Keyboard(id) => self.type_with(if self.before != 0 { self.before } else { wins::foreground() }, id),

            Act::App(id) if id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) && self.st.cfg.general.files_key => {
                // Behave like Windows' taskbar Explorer button: minimize if in front, restore/raise if minimized or behind another app.
                let front_is_files = self.files_open() && self.shown.sheet.as_ref().and_then(|p| self.screen(p.monitor)).is_some_and(|s| wins::foreground() == s.sinput);
                if front_is_files {
                    self.minimize_sheet();
                } else {
                    self.open(What::Files, Some(at.monitor), None);
                }
            }
            Act::App(id) if at.slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.several == Several::Show && self.windows_of(&id, at.monitor).len() > 1 => {
                let w = What::Windows(id);
                // Those that pointing has brought stay with the first click.
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    self.open(w, Some(at.monitor), Some(at.from))
                }
            }
            Act::App(id) => self.app(&id, at.monitor),
            Act::Seek(to) => {
                if let Some(t) = self.st.track.as_mut().filter(|t| t.can_seek) {
                    (t.position, t.at) = (to, Instant::now());
                    let _ = self.to.media.send(media::Cmd::Seek(to));
                    self.dirty |= topic::MEDIA;
                }
            }
            Act::Playing(id) => {
                let own: Vec<(isize, &str)> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| (w.hwnd, w.title.as_str())).collect();
                let song = self.st.track.as_ref().map_or("", |t| &t.title);
                self.bring(&id, smooth_core::tasks::playing(song, &own, self.st.active));
            }
            Act::One(id, w) => self.turn_to(&self.st.icon_of(&id, w), &[w]),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) | Act::NewWindow(id) if id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) && self.st.cfg.general.files_key => {
                self.open(What::Files, Some(at.monitor), None);
            }
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::Jump(exe, args) => {
                self.expect();
                self.close(false);
                util::thread("launch", move || {
                    util::run(&exe, &args, false);
                });
            }
            Act::Document(id, file) => self.open_files(id, vec![file]),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id.clone());
                }
                let profile = self.st.profile(&id).cloned();
                self.set(|c| {
                    c.bar.pins = Some(v);
                    c.bar.hidden_apps.retain(|h| *h != id);
                    c.bar.profiles.extend(profile.map(|p| (id, p)));
                });
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                self.arrange(|p| p.set_pin(&id, on));
            }
            Act::StartTile(Tile::App(id)) => self.launch(id, false),
            Act::StartTile(Tile::Folder(id)) => self.show_folder(Some(id)),
            Act::EditFolder(id) => {
                self.show_folder(Some(id));
                let Some(f) = self.st.start_folder() else { return };
                let mut name = TextBox::new(&f.name);
                name.select_all();
                self.st.drafts.insert(Field::FolderName, name);
                self.set_field(Some(Field::FolderName));
            }
            Act::TakePins => jobs::start_pins(&self.link),
            Act::AppFolder(name) => {
                if !self.st.open_folders.remove(&name) {
                    self.st.open_folders.insert(name);
                }
                self.dirty |= topic::VIEW;
            }
            Act::Letter(l) => self.go_to_letter(at.monitor, l, false),
            Act::Ungroup(id) => self.arrange(|p| p.ungroup(id)),
            Act::Group(app, with) => self.arrange(|p| {
                p.group(&Tile::App(app), &with, tr("New folder"));
            }),
            Act::MoveOut(id, app) => self.arrange(|p| {
                p.move_out(id, &app);
            }),
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => {
                let profile = self.st.profile(&id).cloned();
                self.set(|c| {
                    c.bar.hidden_apps.push(id.clone());
                    c.bar.profiles.extend(profile.map(|p| (id, p)));
                });
            }
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    wins::close(h);
                }
            }
            Act::MinimizeApp(id) => {
                for h in self.windows_of(&id, at.monitor) {
                    wins::minimize(h);
                }
                self.after(Tick::Windows, 150);
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::EndProgram(p) => {
                if !stats::end(&p) {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&p.exe));
                }
                self.later(Tick::Stats, 200);
            }
            Act::Window(h) => {
                self.close(false);
                wins::activate(h);
            }
            Act::ShowDesktop => self.show_desktop(),
            Act::MinimizeWindow(h) => {
                self.end_peek();
                if wins::minimized(h) {
                    wins::activate(h);
                } else {
                    wins::minimize(h);
                }
                self.after(Tick::Windows, 150);
            }
            Act::Desktop(n) if n == self.st.desks.shown => self.at_desks(desks::task_view),
            Act::Desktop(n) => self.next_desk(n as isize - self.st.desks.shown as isize),
            Act::NewDesktop => self.at_desks(desks::add),
            Act::CloseDesktop => self.at_desks(desks::close),
            Act::TaskView => self.at_desks(desks::task_view),
            Act::EmptyRecycleBin => {
                self.expect();
                self.close(false);
                util::thread("empty bin", util::empty_recycle_bin);
            }
            Act::Hush(id, flash) => {
                if self.st.toast.as_ref().is_some_and(|t| self.st.sender(&t.note) == id) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                self.set(|c| {
                    let list = if flash { &mut c.alerts.no_flash } else { &mut c.alerts.muted };
                    if list.contains(&id) {
                        list.retain(|x| *x != id);
                    } else {
                        list.push(id);
                    }
                });
            }
            Act::Eject(n) => {
                if let Some(d) = self.st.drives.iter().find(|d| d.number == n && !self.st.ejecting.contains(&n)).cloned() {
                    self.st.ejecting.push(n);
                    self.dirty |= topic::POWER;
                    jobs::eject(&self.link, d);
                }
            }
            Act::CloseWindow(h) => self.close_window(h),

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        if let Some(k) = &mut self.st.keys {
                            k.hold = true;
                        }
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(Timer::new(s, false)),
            Act::Focus => self.timer(Timer::new(self.st.cfg.home.focus_minutes * 60, true)),
            Act::Stopwatch => self.timer(Timer::up(Duration::ZERO)),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    if t.paused.is_some() {
                        t.go_on();
                    } else {
                        t.paused = Some(t.left());
                    }
                }
                self.timer_changed();
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.timer_changed();
            }

            Act::Join(link) => {
                if self.st.toast.as_ref().is_some_and(|t| matches!(t.to, To::Event(_))) {
                    self.dismiss(0);
                }
                self.act(Act::Url(link), at);
            }
            Act::Snooze => {
                if let Some(Toast { to: To::Timer(focus), .. }) = self.st.toast {
                    self.dismiss(0);
                    self.timer(Timer::new(5 * 60, focus));
                }
            }
            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                if self.screen(at.monitor).is_some_and(|s| crate::views::crowded_out(&self.st, s.ctx)) {
                    self.st.month = false;
                }
                self.dirty |= topic::VIEW;
            }
            Act::Only(key) => {
                self.st.only = key;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Words(path) => {
                self.close(true);
                jobs::words(&self.link, path);
            }
            Act::Peek => self.peek(),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                let session = self.st.agents.iter().flatten().find(|a| a.id == id && a.by != Maker::T3);
                let shows = self.st.app_by(Maker::OpenCode).filter(|_| session.is_some_and(|a| a.by == Maker::OpenCode));
                if let Some(app) = shows {
                    self.act(Act::Url(smooth_platform::opencode::link(&app.name, &id)), at);
                } else if let Some(a) = session {
                    let (window, title) = (self.st.window(a).map(|w| w.hwnd), a.title.clone());
                    match window {
                        Some(h) => self.act(Act::Window(h), at),
                        None => self.say(tr("Its window was not found"), &title),
                    }
                } else if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.note(id).cloned();
                // After a while of focus: to the break that has begun, and to what came in the meantime.
                let home = self.st.toast.as_ref().is_some_and(|t| t.note.id == id && t.to == To::Timer(true));
                self.dismiss(id);
                match note {
                    _ if home => self.open(What::Home, Some(at.monitor), None),
                    Some(notify::Note { click: Some(Click::Open(l)), .. }) => self.act(Act::Url(l), at),
                    Some(notify::Note { click: Some(c @ Click::Tell(_)), aumid, app, .. }) if !aumid.is_empty() => self.hand_over(aumid, &app, c),
                    Some(n) if n.tray.as_ref().is_some_and(tray::balloon_clicked) => {
                        // Not every program listens. Then its window has to do.
                        let front = wins::foreground();
                        let there = n.tray.as_ref().is_some_and(|i| tray::owner_pid(i) == tray::window_pid(front));
                        if !n.aumid.is_empty() && !there {
                            self.unanswered = Some((self.st.sender(&n), front));
                            self.later(Tick::Answer, 1000);
                        }
                    }
                    Some(notify::Note { click: Some(c), aumid, app, .. }) if !aumid.is_empty() => self.hand_over(aumid, &app, c),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::NotesDismiss(ids) => ids.into_iter().for_each(|id| self.dismiss(id)),
            Act::Unfold(from) => {
                self.st.unfolded = Some(from).filter(|f| self.st.unfolded.as_ref() != Some(f));
                self.dirty |= topic::NOTES;
            }
            Act::NotesClear => {
                self.to.notes(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy_code(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Forecast(n) => {
                self.st.forecast = n;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                // The one for a to-do may have to leave.
                self.set_field(None);
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.chose(&h);
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                // As in Windows, Shift with Restart leads to the recovery options.
                let shift = win::held(VK_SHIFT);
                self.close(false);
                self.save_now();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::Hibernate => util::session::hibernate(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(shift),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                self.switch(net::Cmd::WifiPower(on));
                if on {
                    self.after(Tick::Rescan, 0);
                }
                self.dirty |= topic::NET;
            }
            Act::RefreshWifi => self.after(Tick::Rescan, 0),
            Act::Airplane(on) => {
                self.st.net.airplane = Some(on);
                if on {
                    for x in [&mut self.st.net.wifi, &mut self.st.net.bluetooth] {
                        *x = x.map(|_| false);
                    }
                }
                self.switch(net::Cmd::Airplane(on));
                self.dirty |= topic::NET;
            }
            Act::Hotspot(on) => {
                self.st.net.hotspot = Some(on);
                self.switch(net::Cmd::Hotspot(on));
                self.dirty |= topic::NET;
            }
            Act::Vpn(name, on) => {
                let _ = self.to.net.send(net::Cmd::Vpn(name, on));
            }
            Act::Night(on) => {
                self.st.night = Some(on);
                // Windows may miss one of two changes made at the same time.
                self.later(Tick::Night, 150);
                self.dirty |= topic::POWER;
            }
            Act::AllDark(on) => {
                self.st.all_dark = on;
                util::thread("dark mode", move || util::set_all_dark(on));
                self.dirty |= topic::POWER;
            }
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                self.switch(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Device(id, connect) => {
                let _ = self.to.net.send(net::Cmd::Ask(id, connect));
            }
            Act::Connect(ssid, ask) => {
                (self.st.wifi_open, self.st.wifi_forget, self.st.wifi_show) = (None, None, false);
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Network(ssid) => {
                let open = (self.st.wifi_open.as_ref() != Some(&ssid)).then_some(ssid);
                self.set_field(None);
                self.forget_password();
                self.st.wifi_open = open;
                self.dirty |= topic::VIEW;
            }
            Act::Disconnect => {
                self.st.wifi_open = None;
                self.dirty |= topic::VIEW;
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::ShowPassword => {
                self.st.wifi_show ^= true;
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::AskForget(ssid) => {
                self.st.wifi_forget = ssid;
                self.dirty |= topic::VIEW;
            }
            Act::Forget(ssid) => {
                (self.st.wifi_open, self.st.wifi_forget) = (None, None);
                self.dirty |= topic::VIEW;
                let _ = self.to.net.send(net::Cmd::Forget(ssid));
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mixer => {
                self.st.mixer ^= true;
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            // Shown only once it is true: somebody relies on not being heard.
            Act::Quiet(on) => {
                let _ = self.to.audio.send(audio::Cmd::MuteMicrophones(on));
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                self.st.mode = Some(m);
                let _ = self.to.power.send(power::Pick::Mode(m));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                self.st.plans.iter_mut().for_each(|p| p.active = p.id == id);
                let _ = self.to.power.send(power::Pick::Plan(id));
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => {
                let (x, y) = self.screen(at.monitor).map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
                util::thread("set wallpaper", move || {
                    wallpaper::set(&p, x, y);
                })
            }
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::RunDialog => self.run_dialog(),
            Act::Terminal(admin) => {
                self.expect();
                self.close(false);
                util::thread("terminal", move || {
                    // Where Windows has no terminal of its own, there is PowerShell.
                    let own = std::env::var("LOCALAPPDATA").map(|d| d + r"\Microsoft\WindowsApps\wt.exe").ok().filter(|p| std::fs::symlink_metadata(p).is_ok());
                    util::run(&own.unwrap_or_else(|| util::system(r"WindowsPowerShell\v1.0\powershell.exe")), "", admin);
                });
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                let tools = self.st.cfg.tools.clone();
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    launch(&tools, &u);
                });
            }
            Act::Unlist(p) => {
                self.st.recent.retain(|r| !r.1.eq_ignore_ascii_case(&p));
                self.dirty |= topic::SEARCH;
                jobs::forget_recent(&self.link, p);
            }
            Act::Reveal(p) => {
                if self.st.cfg.general.files_key && self.st.cfg.tools.chosen(Tool::Files).is_none() {
                    let norm = smooth_core::files::norm_path(&p);
                    let path = std::path::Path::new(&norm);
                    let (dir, sel) = if path.is_dir() {
                        (norm, None)
                    } else if let Some(parent) = path.parent() {
                        (smooth_core::files::norm_path(&parent.to_string_lossy()), Some(norm))
                    } else {
                        (norm, None)
                    };
                    self.st.files.editing_path = false;
                    self.st.files.renaming = None;
                    self.set_field(None);
                    self.st.drafts.remove(&Field::FilesSearch);
                    self.st.files.tab_mut().go(Location::Path(dir));
                    if let Some(s) = sel {
                        self.st.files.tab_mut().selected = vec![s.clone()];
                        self.st.files.tab_mut().anchor = Some(s);
                    }
                    if self.files_open() {
                        self.files_load();
                    } else {
                        self.open(What::Files, Some(at.monitor), None);
                    }
                } else {
                    self.expect();
                    self.close(false);
                    let tools = self.st.cfg.tools.clone();
                    // How to select a file is different in every program, so another one shows the folder.
                    let link = self.link.clone();
                    util::thread("open", move || {
                        let p = match vault::lend(&p) {
                            Ok(path) => path,
                            Err(_) => {
                                link.send(jobs::Msg::StashVaultFailed);
                                return;
                            }
                        };
                        match std::path::Path::new(&p).parent().and_then(|d| d.to_str()) {
                            Some(d) if tools.chosen(Tool::Files).is_some() => launch(&tools, d),
                            _ => util::reveal(&p),
                        }
                    });
                }
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    if !self.files_open() && !in_dialog {
                        self.close(true);
                    }
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Here => jobs::here(&self.link),
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::Install => {
                if let Err(e) = crate::install::begin() {
                    self.say(tr("That did not work"), &e.message());
                }
            }
            Act::ChooseTool(t) => {
                self.close(false);
                jobs::choose_tool(&self.link, t);
            }
            Act::KeepSettings => {
                self.close(false);
                jobs::keep_settings(&self.link, self.st.cfg.clone());
            }
            Act::LoadSettings => {
                self.close(false);
                jobs::load_settings(&self.link);
            }
            Act::Claude(to) => {
                let done = if to == Claude::Code { crate::install::claude_setup() } else { crate::install::claude_undo() };
                let app_ok = to == Claude::Code && self.st.found.claude;
                match &done {
                    Ok(()) if to == Claude::Code => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Ok(()) => {}
                    Err(_) if app_ok => {}
                    Err(e) => self.say(tr("That did not work"), e),
                }
                if done.is_ok() || app_ok || to == Claude::Off {
                    self.set(|c| {
                        c.ai.claude = to != Claude::Off;
                        // Off is off: nothing is started either.
                        c.ai.ask_claude &= c.ai.claude;
                    });
                }
                self.after(Tick::Limits, 0);
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::Quit => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run(&util::explorer(), "", false);
                }
            }),
            Act::FilesNav(loc) => {
                self.st.files.editing_path = false;
                self.st.files.renaming = None;
                self.set_field(None);
                self.st.drafts.remove(&Field::FilesSearch);
                let changed = self.st.files.tab_mut().go(loc);
                if !self.files_open() {
                    self.open(What::Files, Some(at.monitor), None);
                } else if changed {
                    self.files_load();
                } else {
                    self.dirty |= topic::FILES;
                }
            }
            Act::FilesBack => {
                self.st.files.editing_path = false;
                self.st.files.renaming = None;
                self.set_field(None);
                if self.st.files.tab_mut().go_back() {
                    self.files_load();
                }
            }
            Act::FilesForward => {
                self.st.files.editing_path = false;
                self.st.files.renaming = None;
                self.set_field(None);
                if self.st.files.tab_mut().go_forward() {
                    self.files_load();
                }
            }
            Act::FilesUp => {
                self.st.files.editing_path = false;
                self.st.files.renaming = None;
                self.set_field(None);
                if self.st.files.tab_mut().go_up() {
                    self.files_load();
                }
            }
            Act::FilesRefresh => {
                jobs::files_boot(&self.link, self.st.cfg.files.pinned.clone());
                self.files_load();
            }
            Act::FilesTabNew => {
                self.st.files.editing_path = false;
                self.st.files.renaming = None;
                self.set_field(None);
                self.st.files.tabs.push(smooth_core::files::TabState::new(Location::Home));
                self.st.files.active = self.st.files.tabs.len() - 1;
                self.files_load();
            }
            Act::FilesTabOpen(loc) => {
                self.st.files.editing_path = false;
                self.st.files.renaming = None;
                self.set_field(None);
                self.st.files.tabs.push(smooth_core::files::TabState::new(loc));
                self.st.files.active = self.st.files.tabs.len() - 1;
                if !self.files_open() {
                    self.open(What::Files, Some(at.monitor), None);
                } else {
                    self.files_load();
                }
            }
            Act::FilesTabSwitch(i) => {
                if i < self.st.files.tabs.len() && i != self.st.files.active {
                    self.st.files.active = i;
                    self.st.files.editing_path = false;
                    self.st.files.renaming = None;
                    self.set_field(None);
                    self.files_load();
                }
            }
            Act::FilesTabClose(i) => {
                if self.st.files.tabs.len() > 1 && i < self.st.files.tabs.len() {
                    let was_active = i == self.st.files.active;
                    self.st.files.tabs.remove(i);
                    if i < self.st.files.active {
                        self.st.files.active -= 1;
                        self.dirty |= topic::FILES;
                    } else if was_active {
                        self.st.files.editing_path = false;
                        self.st.files.renaming = None;
                        self.set_field(None);
                        if self.st.files.active >= self.st.files.tabs.len() {
                            self.st.files.active = self.st.files.tabs.len() - 1;
                        }
                        self.files_load();
                    } else {
                        self.dirty |= topic::FILES;
                    }
                }
            }
            Act::FilesTabDuplicate(i) => {
                if let Some(loc) = self.st.files.tabs.get(i).map(|t| t.location.clone()) {
                    self.st.files.editing_path = false;
                    self.st.files.renaming = None;
                    self.set_field(None);
                    let at_i = (i + 1).min(self.st.files.tabs.len());
                    self.st.files.tabs.insert(at_i, smooth_core::files::TabState::new(loc));
                    self.st.files.active = at_i;
                    self.files_load();
                }
            }
            Act::FilesTabCloseOthers(i) => {
                if let Some(tab) = self.st.files.tabs.get(i).cloned() {
                    self.st.files.editing_path = false;
                    self.st.files.renaming = None;
                    self.set_field(None);
                    self.st.files.tabs = vec![tab];
                    self.st.files.active = 0;
                    self.files_load();
                }
            }
            Act::FilesSelect(path) => {
                // Blur search/path/rename so keyboard shortcuts (`Enter`, `Delete`, `F2`, `Ctrl+C/V`) work on the selected item.
                self.set_field(None);
                let ctrl = win::held(windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL);
                let shift = win::held(VK_SHIFT);
                let now = Instant::now();
                let in_recycle = *self.st.files.location() == Location::RecycleBin;
                let dbl_ms = tray::double_click_time().max(Duration::from_millis(500));
                let dbl = !ctrl && !shift && !in_recycle && self.st.files.last_click.as_ref().is_some_and(|(p, t)| p.eq_ignore_ascii_case(&path) && now.duration_since(*t) <= dbl_ms);
                if dbl {
                    self.st.files.last_click = None;
                    let dir = self
                        .st
                        .files
                        .entries
                        .iter()
                        .chain(&self.st.files.recent)
                        .chain(&self.st.files.pinned_entries)
                        .find(|e| e.path.eq_ignore_ascii_case(&path))
                        .map_or_else(|| std::path::Path::new(&path).is_dir(), |e| e.dir);
                    self.act(Act::FilesActivate(path, dir), at);
                } else {
                    self.st.files.last_click = if !ctrl && !shift { Some((path.clone(), now)) } else { None };
                    if shift {
                        let ordered = crate::views::files::ordered_paths(&self.st);
                        let tab = self.st.files.tab_mut();
                        let range = smooth_core::files::select_range(&ordered, tab.anchor.as_deref().unwrap_or(&path), &path);
                        if tab.anchor.is_none() {
                            tab.anchor = Some(path);
                        }
                        tab.selected = range;
                    } else if ctrl {
                        let tab = self.st.files.tab_mut();
                        if let Some(pos) = tab.selected.iter().position(|p| p.eq_ignore_ascii_case(&path)) {
                            tab.selected.remove(pos);
                        } else {
                            tab.selected.push(path.clone());
                        }
                        tab.anchor = Some(path);
                    } else {
                        let tab = self.st.files.tab_mut();
                        tab.selected = vec![path.clone()];
                        tab.anchor = Some(path);
                    }
                    self.files_preview_selected();
                    self.dirty |= topic::FILES;
                }
            }
            Act::FilesClearSelection => {
                self.set_field(None);
                let tab = self.st.files.tab_mut();
                if !tab.selected.is_empty() {
                    tab.selected.clear();
                    tab.anchor = None;
                    self.st.files.preview_path = None;
                    self.st.files.preview_text = None;
                    self.st.files.folder_info = None;
                    self.dirty |= topic::FILES;
                }
            }
            Act::FilesActivate(path, is_dir) => {
                if is_dir {
                    self.act(Act::FilesNav(Location::Path(path)), at);
                } else {
                    // File Explorer is a normal non-topmost window, so launched files open cleanly in front while Files stays open behind.
                    self.expect();
                    util::sta_thread("open-file", move || {
                        util::open(&path);
                    });
                }
            }
            Act::FilesOpenWith(path) => {
                let norm = smooth_core::files::norm_path(&path);
                self.st.drafts.remove(&Field::OpenWithSearch);
                self.st.files.open_with.clear();
                jobs::file_open_with(&self.link, norm.clone());
                self.open_menu(What::Menu(Menu::FileOpenWith(norm)), at.monitor, at.x, at.y);
                self.set_field(Some(Field::OpenWithSearch));
            }
            Act::FilesLaunchWith(exe, file) => {
                self.expect();
                self.close_menu();
                util::sta_thread("launch-with", move || {
                    smooth_platform::fs::launch_with(&exe, &file);
                });
            }
            Act::FilesWindowsOpenWith(path) => {
                self.expect();
                self.close_menu();
                util::sta_thread("open-with", move || smooth_platform::fs::open_with(&path));
            }
            Act::FilesDuplicate(path) => {
                let on_desk = smooth_platform::fs::is_on_desktop(&path);
                let note = Some(tr("Duplicated").to_string());
                jobs::files_op(&self.link, on_desk, false, note, move || smooth_platform::fs::duplicate_entry(&path).map(Some));
            }
            Act::FilesCompress(paths) => {
                if paths.is_empty() {
                    return;
                }
                let first_parent = std::path::Path::new(&paths[0]).parent().map(|p| smooth_core::files::norm_path(&p.to_string_lossy()));
                let cur = self.st.files.current_dir().map(smooth_core::files::norm_path);
                let in_cur = matches!((&cur, &first_parent), (Some(c), Some(p)) if c.eq_ignore_ascii_case(p));
                let Some(dest_dir) = (if in_cur { cur.clone() } else { first_parent.or(cur.clone()) }) else { return };
                let open_rename = self.files_open() && cur.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&dest_dir));
                let on_desk = smooth_platform::fs::is_on_desktop(&dest_dir);
                let note = Some(tr("Archive created").to_string());
                jobs::files_op(&self.link, on_desk, open_rename, note, move || smooth_platform::fs::compress_zip(&paths, &dest_dir).map(Some));
            }
            Act::FilesExtract(path, into_folder) => {
                let dest = std::path::Path::new(&path).parent().map(|p| p.to_string_lossy().into_owned()).or_else(|| self.st.files.current_dir().map(String::from));
                let Some(dest_dir) = dest else { return };
                let on_desk = smooth_platform::fs::is_on_desktop(&dest_dir);
                let note = Some(tr("Archive extracted").to_string());
                jobs::files_op(&self.link, on_desk, false, note, move || smooth_platform::fs::extract_archive(&path, &dest_dir, into_folder).map(Some));
            }
            Act::FilesRecycleRestore(paths) => {
                let items: Vec<(String, String, String)> =
                    paths.iter().filter_map(|p| self.st.files.entries.iter().find(|e| e.path.eq_ignore_ascii_case(p)).map(|e| (e.path.clone(), e.parent.clone(), e.name.clone()))).collect();
                if items.is_empty() {
                    return;
                }
                self.st.files.tab_mut().selected.clear();
                let note = Some(tr("Restored").to_string());
                jobs::files_op(&self.link, true, false, note, move || {
                    for (payload, orig_dir, orig_name) in items {
                        smooth_platform::fs::restore_recycle_item(&payload, &orig_dir, &orig_name)?;
                    }
                    Ok(None)
                });
            }
            Act::FilesRecyclePurge(paths) => {
                if paths.is_empty() {
                    return;
                }
                self.st.files.tab_mut().selected.clear();
                let note = Some(tr("Deleted permanently").to_string());
                jobs::files_op(&self.link, true, false, note, move || {
                    for p in paths {
                        smooth_platform::fs::purge_recycle_item(&p)?;
                    }
                    Ok(None)
                });
            }
            Act::FilesRecycleEmpty => {
                self.st.files.tab_mut().selected.clear();
                let note = Some(tr("Recycle Bin emptied").to_string());
                jobs::files_op(&self.link, true, false, note, move || smooth_platform::fs::empty_recycle_bin().map(|()| None));
            }
            Act::FilesConfirm(kind) => {
                self.open_menu(What::Menu(Menu::FileConfirm(kind)), at.monitor, at.x, at.y);
            }
            Act::FilesEditPath(on) => {
                self.st.files.editing_path = on;
                if on {
                    let cur = match self.st.files.location() {
                        Location::Path(p) => p.clone(),
                        loc => smooth_core::files::tab_title(loc, &self.st.files.drives),
                    };
                    let mut tb = TextBox::new(&cur);
                    tb.select_all();
                    self.st.drafts.insert(Field::FilesPath, tb);
                    self.set_field(Some(Field::FilesPath));
                } else if self.st.field == Some(Field::FilesPath) {
                    self.set_field(None);
                }
                self.dirty |= topic::FILES | topic::EDIT;
            }
            Act::FilesNewFolder(dir) => {
                let from_desktop = dir.is_some();
                let Some(target) = dir.or_else(|| self.st.files.current_dir().map(String::from)) else { return };
                let base = tr("New folder").to_string();
                let note = Some(tr("Folder created").to_string());
                jobs::files_op(&self.link, from_desktop, !from_desktop, note, move || smooth_platform::fs::create_folder(&target, &base).map(Some));
            }
            Act::FilesNewFile(dir) => {
                let from_desktop = dir.is_some();
                let Some(target) = dir.or_else(|| self.st.files.current_dir().map(String::from)) else { return };
                let base = tr("New text document").to_string();
                let note = Some(tr("File created").to_string());
                jobs::files_op(&self.link, from_desktop, !from_desktop, note, move || smooth_platform::fs::create_file(&target, &base, "txt").map(Some));
            }
            Act::FilesCut(paths) => {
                if !paths.is_empty() {
                    if !self.run.hands_off {
                        clipboard::write_files(self.link_host(), &paths, true);
                    }
                    self.st.files.clip = Some(FileClipboard { op: ClipOp::Cut, paths });
                    self.st.files.status_msg = Some((tr("Cut to clipboard").into(), Instant::now()));
                    self.dirty |= topic::FILES;
                }
            }
            Act::FilesCopy(paths) => {
                if !paths.is_empty() {
                    if !self.run.hands_off {
                        clipboard::write_files(self.link_host(), &paths, false);
                    }
                    self.st.files.clip = Some(FileClipboard { op: ClipOp::Copy, paths });
                    self.st.files.status_msg = Some((tr("Copied to clipboard").into(), Instant::now()));
                    self.dirty |= topic::FILES;
                }
            }
            Act::FilesPaste(dest) => {
                let from_desktop = dest.is_some();
                let Some(target) = dest.or_else(|| self.st.files.current_dir().map(String::from)) else { return };
                let clip = if !self.run.hands_off {
                    clipboard::read_files(self.link_host()).map(|(paths, cut)| FileClipboard { op: if cut { ClipOp::Cut } else { ClipOp::Copy }, paths }).or_else(|| self.st.files.clip.clone())
                } else {
                    self.st.files.clip.clone()
                };
                let Some(clip) = clip.filter(|c| !c.paths.is_empty()) else { return };
                let is_cut = clip.op == ClipOp::Cut;
                let note = Some(if is_cut { tr("Moved") } else { tr("Pasted") }.to_string());
                jobs::files_op_full(&self.link, from_desktop, false, is_cut, note, move || smooth_platform::fs::paste_entries(&clip.paths, &target, is_cut).map(|()| None));
            }
            Act::FilesRenameStart(path) => {
                let name = std::path::Path::new(&path).file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                let is_dir = self.st.files.entries.iter().chain(&self.st.files.recent).find(|e| e.path.eq_ignore_ascii_case(&path)).map_or_else(|| std::path::Path::new(&path).is_dir(), |e| e.dir);
                let stem = smooth_core::files::rename_stem_len(&name, is_dir);
                self.st.files.renaming = Some(path);
                let mut tb = TextBox::new(&name);
                tb.anchor = 0;
                tb.caret = stem.min(tb.len());
                self.st.drafts.insert(Field::FilesRename, tb);
                self.set_field(Some(Field::FilesRename));
                self.dirty |= topic::FILES | topic::EDIT;
            }
            Act::FilesRenameDialog(path) => {
                let norm = smooth_core::files::norm_path(&path);
                let fname = std::path::Path::new(&norm).file_name().and_then(|s| s.to_str()).unwrap_or(&norm).to_string();
                let is_dir = std::path::Path::new(&norm).is_dir();
                let stem = smooth_core::files::rename_stem_len(&fname, is_dir);
                if let Some(prev) = self.st.files.props_cancel.take() {
                    prev.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.st.files.props_cancel = Some(cancel.clone());
                self.st.files.props = None;
                let mut tb = TextBox::new(&fname);
                tb.anchor = 0;
                tb.caret = stem.min(tb.len());
                self.st.drafts.insert(Field::PropsName, tb);
                jobs::file_props(&self.link, norm.clone(), cancel);
                self.open_menu(What::Menu(Menu::FileProps(norm)), at.monitor, at.x, at.y);
                self.set_field(Some(Field::PropsName));
            }
            Act::FilesDelete(paths, permanent) => {
                if !paths.is_empty() {
                    self.st.files.tab_mut().selected.clear();
                    let refresh = !permanent || paths.iter().any(|p| smooth_platform::fs::is_on_desktop(p));
                    let note = Some(if permanent { tr("Deleted permanently") } else { tr("Delete completed") }.to_string());
                    jobs::files_op(&self.link, refresh, false, note, move || smooth_platform::fs::delete_entries(&paths, permanent).map(|()| None));
                }
            }
            Act::FilesSort(sb) => {
                if self.st.files.sort == sb {
                    self.st.files.asc = !self.st.files.asc;
                } else {
                    self.st.files.sort = sb;
                    self.st.files.asc = sb != SortBy::Modified;
                }
                self.dirty |= topic::FILES;
            }
            Act::FilesSortDir => {
                self.st.files.asc = !self.st.files.asc;
                self.dirty |= topic::FILES;
            }
            Act::FilesView(v) => self.set(|c| c.files.view = v),
            Act::FilesFilter(k) => {
                self.st.files.filter = k;
                self.dirty |= topic::FILES;
            }
            Act::FilesToggleHidden => self.set(|c| c.files.show_hidden ^= true),
            Act::FilesToggleDetails => {
                self.set(|c| c.files.details ^= true);
                self.files_preview_selected();
            }
            Act::FilesToggleSection(which) => {
                if which == 0 {
                    self.st.files.quick_open = !self.st.files.quick_open;
                } else {
                    self.st.files.fav_open = !self.st.files.fav_open;
                }
                self.dirty |= topic::FILES;
            }
            Act::FilesHomeTab(t) => {
                self.st.files.tab_mut().home_tab = t;
                self.dirty |= topic::FILES;
            }
            Act::FilesPin(path) => {
                let n = smooth_core::files::norm_path(&path);
                self.set(|c| {
                    if let Some(i) = c.files.pinned.iter().position(|p| p.eq_ignore_ascii_case(&n)) {
                        c.files.pinned.remove(i);
                    } else {
                        c.files.pinned.push(n.clone());
                    }
                });
                jobs::files_boot(&self.link, self.st.cfg.files.pinned.clone());
            }
            Act::FilesMaximize => {
                self.st.files.maximized = !self.st.files.maximized;
                self.dirty |= topic::FILES | topic::VIEW;
            }
            Act::FilesTerminal(dir) => {
                self.expect();
                util::thread("terminal", move || smooth_platform::fs::open_terminal(&dir));
            }
            Act::FilesCmd(dir) => {
                self.expect();
                util::thread("cmd", move || smooth_platform::fs::open_cmd(&dir));
            }
            Act::FilesExplorer(path) => {
                self.expect();
                util::thread("explorer-open", move || {
                    if std::path::Path::new(&path).is_dir() {
                        util::run(&util::explorer(), &format!("\"{path}\""), false);
                    } else {
                        util::reveal(&path);
                    }
                });
            }
            Act::FilesProperties(path) => {
                let norm = smooth_core::files::norm_path(&path);
                if let Some(prev) = self.st.files.props_cancel.take() {
                    prev.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.st.files.props_cancel = Some(cancel.clone());
                self.st.files.props = None;
                let fname = std::path::Path::new(&norm).file_name().and_then(|s| s.to_str()).unwrap_or(&norm).to_string();
                self.st.drafts.insert(Field::PropsName, TextBox::new(&fname));
                jobs::file_props(&self.link, norm.clone(), cancel);
                self.open_menu(What::Menu(Menu::FileProps(norm)), at.monitor, at.x, at.y);
            }
            Act::FilesWindowsProps(path) => {
                self.expect();
                self.close_menu();
                util::sta_thread("properties", move || smooth_platform::fs::properties(&path));
            }
            Act::FilesSetAttr(path, readonly, hidden) => {
                if let Some(p) = self.st.files.props.as_mut().filter(|p| p.path.eq_ignore_ascii_case(&path)) {
                    p.readonly = readonly;
                    p.hidden = hidden;
                    self.dirty |= topic::FILES | topic::VIEW;
                }
                let p_check = path.clone();
                jobs::files_op(&self.link, false, false, None, move || smooth_platform::fs::set_attributes(&p_check, readonly, hidden).map(|()| None));
            }
            Act::CloseMenu => self.leave_menu(),
            Act::SetWidgetPlace(w, place) => {
                self.set(|c| c.set_widget_place(w, place));
                let removed_from_bar = !matches!(place, smooth_core::config::WidgetPlace::Bar | smooth_core::config::WidgetPlace::Both);
                if removed_from_bar && self.panel() == Some(&What::Widget(w.island())) {
                    self.close(false);
                }
                match w {
                    smooth_core::config::DesktopWidget::Ai => self.after(Tick::Limits, 0),
                    smooth_core::config::DesktopWidget::Github => self.later(Tick::Github, 0),
                }
            }
            Act::ResetWidgetPos(w) => {
                self.set(|c| c.widgets.set_pos(w, None));
            }
            Act::OpenDisplaySettings => {
                self.st.display_infos = util::display_infos();
                self.st.display_pick = self.st.display_infos.iter().position(|d| d.monitor == at.monitor).unwrap_or(0);
                self.st.all_dark = util::all_dark();
                if !self.waiting(Tick::Night) {
                    self.st.night = smooth_platform::night::get();
                }
                let _ = self.to.light.send(power::Cmd::Refresh);
                self.open_menu(What::Menu(Menu::DisplaySettings), at.monitor, at.x, at.y);
            }
            Act::OpenSystemProps => {
                self.st.system_info = Some(util::system_info());
                if self.st.files.drives.is_empty() {
                    jobs::files_boot(&self.link, self.st.cfg.files.pinned.clone());
                }
                self.open(What::Settings(Page::System), Some(at.monitor), None);
            }
            Act::SelectDisplay(i) => {
                if i < self.st.display_infos.len() {
                    self.st.display_pick = i;
                    self.dirty |= topic::VIEW;
                }
            }
            Act::SetRefreshRate(dev, hz) => {
                if util::set_refresh_rate(&dev, hz) {
                    self.st.display_infos = util::display_infos();
                    self.dirty |= topic::VIEW;
                    self.say(tr("Display settings"), &format!("{hz} Hz"));
                } else {
                    self.say(tr("That did not work"), &format!("{hz} Hz"));
                }
            }
            Act::DesktopRefresh => util::sta_thread("desktop-refresh", smooth_platform::fs::refresh_desktop),
        }
        if done {
            self.leave_menu();
        }
    }

    pub fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str, monitor: isize) {
        let w = self.windows_of(id, monitor);
        if w.is_empty() {
            let own = self.st.cfg.bar.by_tray.iter().any(|x| x == id);
            let icon = self.st.blinking.get(id).cloned().or_else(|| own.then(|| self.icon_behind(id)).flatten());
            return match icon {
                Some(i) if self.windows_behind(id).is_empty() => self.call_back(id, &i),
                _ => self.launch(id.to_string(), false),
            };
        }
        self.turn_to(id, &w);
    }
    /// The same for some windows, front to back, and the picture they share.
    fn turn_to(&mut self, id: &str, w: &[isize]) {
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| wins::minimized(w[i]));
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(w[0]);
            }
        }
    }
    /// A click on a notification whose program finds the right place by itself, and comes to the front there.
    fn hand_over(&mut self, aumid: String, app: &str, click: Click) {
        let id = self.st.sender_of(&aumid, app);
        let front = wins::foreground();
        self.expect();
        self.close(false);
        // A window that stays where it is has to be brought. A program that is only starting would open two.
        if !self.windows_behind(&id).is_empty() {
            self.unanswered = Some((id.clone(), front));
            self.later(Tick::Answer, 1000);
        }
        let link = self.link.clone();
        util::thread("click", move || {
            if !notify::clicked(&aumid, &click) {
                link.send(crate::jobs::Msg::Unheard(id));
            }
        });
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    pub fn show(&mut self, id: &str) {
        match self.st.blinking.get(id).cloned() {
            Some(i) if self.windows_behind(id).is_empty() => self.call_back(id, &i),
            _ => self.bring_any(id),
        }
    }
    /// The window of it that comes first, or a new one.
    pub fn bring_any(&mut self, id: &str) {
        self.bring(id, smooth_core::tasks::to_show(&self.windows_behind(id), self.st.active));
    }
    /// Bring back a program that runs without a window: a click on its icon in the notification area. If nothing comes of
    /// it, it is started like any other.
    fn call_back(&mut self, id: &str, i: &tray::Icon) {
        let front = wins::foreground();
        self.expect();
        self.close(false);
        self.starts(id);
        let (x, y) = self.pointer();
        tray::click(i, tray::Click::Left, x, y, windows::Win32::Foundation::RECT { left: x, top: y, right: x + 1, bottom: y + 1 });
        self.unanswered = Some((id.into(), front));
        self.later(Tick::Answer, 1000);
    }
    /// The windows of whoever said something, on whatever screen they are.
    pub fn windows_behind(&self, id: &str) -> Vec<isize> {
        // A program that is not in the app list goes by its path, but its messages have the name it gives itself.
        let of = |mine: &dyn Fn(&str) -> bool| self.st.wins.iter().filter(|w| mine(&w.aumid) || self.st.owner.get(&w.hwnd).is_some_and(|o| mine(o))).map(|w| w.hwnd).collect::<Vec<_>>();
        let all = of(&|o| o == id);
        if all.is_empty() {
            // A browser does not say which of its profiles it was.
            return of(&|o| smooth_core::tasks::is_profile(o, id));
        }
        all
    }
    fn bring(&mut self, id: &str, window: Option<isize>) {
        let Some(w) = window else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(&self.st.icon_of(id, w), Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        let profile = self.st.profile(&id).cloned();
        util::thread("launch", move || {
            if let Some(p) = profile {
                let (program, args) = p.start();
                util::run(&program, &args, admin);
            } else {
                apps::launch(&id, admin);
            }
        });
    }
    /// Files were dropped on an app: it opens them.
    pub fn open_files(&mut self, id: String, files: Vec<String>) {
        self.expect();
        self.close(false);
        self.starts(&id);
        let exe = self.st.wins.iter().find(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.exe.clone()).unwrap_or_default();
        let (link, name, profile) = (self.link.clone(), self.st.app_name(&id), self.st.profile(&id).cloned());
        util::thread("open", move || {
            let opened =
                if let Some((program, own)) = profile.map(|p| p.start()) { util::run(&program, &smooth_core::tasks::arguments(&own, &files), false) } else { apps::open_files(&id, &exe, &files) };
            if !opened {
                link.send(crate::jobs::Msg::NotOpened(name));
            }
        });
    }
    fn timer(&mut self, t: Timer) {
        self.st.timer = Some(t);
        self.timer_changed();
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    fn dismiss(&mut self, id: u32) {
        // Windows may have filed the message of a tray icon under a number of its own.
        let shown = self.st.toast.as_ref().map(|t| &t.note).filter(|n| n.id == 0 && id == 0);
        if let Some(filed) = shown.and_then(|c| self.st.notes.iter().find(|n| self.st.same_message(c, n))).map(|n| n.id) {
            self.to.notes(notify::Cmd::Remove(filed));
            self.st.notes.retain(|n| n.id != filed);
        }
        if id != 0 {
            self.to.notes(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
        }
        if let Some(Toast { to: To::Timer(_), .. }) = self.st.toast.take_if(|t| t.note.id == id) {
            audio::ring(false);
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let mut point = (at.x, at.y);
            if screen.edge.upright() && matches!(at.slot, Slot::Bar(_)) {
                // Programs open their menus at that point, above or below it. This way it is beside the bar.
                let s = Seat { off: crate::layout::strip(&self.st), ..screen.seat(rect(at.x, at.y, 0.0, 0.0)) };
                let r = screen.edge.place((screen.ctx.w, screen.ctx.h), s);
                point = (r.x, r.y);
            }
            let (x, y, place) = screen.on_desktop(point, at.from);
            // Some programs open their menu with the left button too.
            if c == tray::Click::Right || self.shown.panel.is_none() {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y, place);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn copy_code(&self, t: &str) -> bool {
        self.run.hands_off || clipboard::write_secret(self.link_host(), t)
    }
    /// Remember what was picked for what was typed.
    pub fn chose(&mut self, h: &Hit) {
        if let Some(what) = crate::search::habit(h) {
            let typed = self.st.draft(Field::Search).to_string();
            self.st.habits.learn(&typed, what, util::now());
            self.unsaved.habits = true;
            self.after(Tick::Save, 500);
        }
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Change what is pinned in Start. From the first change on it has pins of its own.
    pub fn arrange(&mut self, f: impl FnOnce(&mut StartPins)) {
        let mut pins = self.st.start_pins();
        f(&mut pins);
        self.set(|c| c.bar.start_pins = Some(pins));
        if self.st.start_folder.is_some() && self.st.start_folder().is_none() {
            self.show_folder(None);
        }
    }
    pub fn show_folder(&mut self, id: Option<u32>) {
        self.show_focus(None);
        self.set_field(id.is_none().then_some(Field::Search));
        self.st.start_folder = id;
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.dirty |= topic::VIEW;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips | Field::Find | Field::FilesSearch | Field::OpenWithSearch => {}
            Field::FolderName => self.set_field(None),
            Field::PropsName => {
                if let Some(p) = self.st.files.props.clone() {
                    if !p.is_drive && !text.is_empty() && text != p.name {
                        if !smooth_core::files::validate_name(&text) {
                            self.say(tr("That did not work"), &text);
                            return;
                        }
                        self.set_field(None);
                        let old = p.path.clone();
                        let on_desk = smooth_platform::fs::is_on_desktop(&old);
                        let note = Some(tr("Renamed").to_string());
                        self.leave_menu();
                        jobs::files_op(&self.link, on_desk, false, note, move || smooth_platform::fs::rename_entry(&old, &text).map(Some));
                    } else {
                        self.set_field(None);
                    }
                } else {
                    self.set_field(None);
                }
                self.dirty |= topic::FILES | topic::EDIT;
            }
            Field::FilesPath => {
                self.st.files.editing_path = false;
                self.set_field(None);
                let loc = smooth_core::files::parse_location(&text);
                if self.st.files.tab_mut().go(loc) {
                    self.files_load();
                } else {
                    self.dirty |= topic::FILES;
                }
            }
            Field::FilesRename => {
                self.set_field(None);
                if let Some(old) = self.st.files.renaming.take() {
                    let orig = std::path::Path::new(&old).file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if !text.is_empty() && text != orig {
                        let note = Some(tr("Renamed").to_string());
                        jobs::files_op(&self.link, false, false, note, move || smooth_platform::fs::rename_entry(&old, &text).map(Some));
                    }
                }
                self.dirty |= topic::FILES | topic::EDIT;
            }
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                // On another day's page a day has to be named only to mean a different one.
                let page = if f == Field::Agenda { self.st.day } else { today };
                let Some(e) = quickadd::parse(&text, today, page) else { return };
                let day = e.day;
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                        self.written = Some(self.st.own.len() - 1);
                    }
                }
                clear(self);
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(Timer::new(s, false));
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.st.wifi_show = false;
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let from = text.trim().trim_matches('"').to_string();
                if let Some(url) = smooth_core::feeds::calendar(&from).or_else(|| smooth_core::feeds::calendar_file(&from)) {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                } else if !from.is_empty() {
                    let path = from.contains('\\') || from.starts_with("file://") || (!from.contains("://") && from.contains('/'));
                    self.say(tr(if path { "There is no such file" } else { "Only addresses that start with https:// work" }), "");
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Name | Field::Words | Field::Engine | Field::Github => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::FolderName => {
                if let Some(id) = self.st.start_folder().map(|f| f.id) {
                    self.arrange(|p| p.rename(id, &t));
                }
            }
            Field::Name => self.set(|c| c.general.name = t),
            Field::Words => self.set(|c| c.pill.words = t),
            Field::Engine => {
                let own = if t.is_empty() || t.contains("://") { t } else { format!("https://{t}") };
                self.set(|c| c.search.own = own)
            }
            Field::Github => {
                let name = feeds::github_user(&t).to_string();
                self.set(|c| c.feeds.github = name)
            }
            Field::FilesPath => {
                self.st.files.editing_path = false;
                self.dirty |= topic::FILES;
            }
            Field::FilesRename => {
                if let Some(old) = self.st.files.renaming.take() {
                    let orig = std::path::Path::new(&old).file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if !t.is_empty() && t != orig {
                        let note = Some(tr("Renamed").to_string());
                        jobs::files_op(&self.link, false, false, note, move || smooth_platform::fs::rename_entry(&old, &t).map(Some));
                    }
                    self.dirty |= topic::FILES;
                }
            }
            Field::PropsName => {
                if let Some(p) = self.st.files.props.clone() {
                    if !p.is_drive && !t.is_empty() && t != p.name && smooth_core::files::validate_name(&t) {
                        let old = p.path.clone();
                        let on_desk = smooth_platform::fs::is_on_desktop(&old);
                        let note = Some(tr("Renamed").to_string());
                        jobs::files_op(&self.link, on_desk, false, note, move || smooth_platform::fs::rename_entry(&old, &t).map(Some));
                    }
                }
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            // Our own copies do not come by like those of others.
            if self.st.cfg.feeds.clipboard {
                self.keep(StashKind::Text(hex.clone()));
            }
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}
