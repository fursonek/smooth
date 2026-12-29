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
    vault::lend(target);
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
            | Act::EndTask(_)
            | Act::EndProcess(_)
            | Act::EndProgram(_)
            | Act::Set(_)
            | Act::Hush(..)
            | Act::Only(_)
            | Act::RestartExplorer
            | Act::Keyboard(_)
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
        // A menu is gone once something was chosen from it.
        let chosen = at.slot == Slot::Menu;
        if chosen {
            self.close_menu();
        }
        let done = chosen && brings_nothing(&a);
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                let mut point = (at.x, at.y);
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
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = (floats(&self.st, &w) || matches!(w, What::Widget(smooth_core::config::Island::Apps))).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),
            // The menu has the keyboard at the moment.
            Act::Keyboard(id) => self.type_with(if self.before != 0 { self.before } else { wins::foreground() }, id),

            Act::App(id) if at.slot == Slot::Bar(Island::Apps) && self.st.cfg.bar.several == Several::Show && self.windows_of(&id, at.monitor).len() > 1 => {
                let w = What::Windows(id);
                // Those that pointing has brought stay with the first click.
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    self.open(w, Some(at.monitor), Some(at.from))
                }
            }
            Act::App(id) => self.app(&id, at.monitor, at.from),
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
                    Some(notify::Note { click: Some(Click::Tell(words)), aumid, app, .. }) if !aumid.is_empty() => self.hand_over(aumid, &app, words),
                    Some(n) if n.tray.as_ref().is_some_and(tray::balloon_clicked) => {
                        // Not every program listens. Then its window has to do.
                        let front = wins::foreground();
                        let there = n.tray.as_ref().is_some_and(|i| tray::owner_pid(i) == tray::window_pid(front));
                        if !n.aumid.is_empty() && !there {
                            self.unanswered = Some((self.st.sender(&n), front));
                            self.later(Tick::Answer, 1000);
                        }
                    }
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
                self.stop_live_wallpaper(false);
                let (x, y) = self.screen(at.monitor).map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
                util::thread("set wallpaper", move || {
                    wallpaper::set(&p, x, y);
                });
            }
            Act::ChooseVideo => {
                jobs::choose_video(&self.link);
            }
            Act::ApplyVideo(p) => {
                self.apply_live_wallpaper(p);
            }
            Act::ClearVideoPreview => {
                self.st.video_preview = None;
                self.dirty |= topic::WALL;
            }
            Act::RestoreWallpaper => {
                self.stop_live_wallpaper(true);
            }
            Act::LivePauseToggle => {
                self.set(|c| c.wallpaper.paused ^= true);
                self.sync_live_wallpaper();
            }
            Act::LiveMuteToggle => {
                self.set(|c| c.wallpaper.muted ^= true);
                self.sync_live_wallpaper();
            }

            Act::ControllerStart => self.controller.start(),
            Act::ControllerStop => self.controller.stop(),
            Act::ControllerRegenerate => self.controller.regenerate_session(),
            Act::ControllerApprove => self.controller.approve(),
            Act::ControllerReject => self.controller.reject(),
            Act::ControllerDisconnect => self.controller.disconnect(),
            Act::ControllerProfile(id) => self.controller.set_profile(id),
            Act::ControllerTest => self.controller.toggle_test_mode(),
            Act::ControllerRefreshDiag => self.controller.refresh_diagnostics(),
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
                self.expect();
                self.close(false);
                let tools = self.st.cfg.tools.clone();
                // How to select a file is different in every program, so another one shows the folder.
                util::thread("open", move || {
                    vault::lend(&p);
                    match std::path::Path::new(&p).parent().and_then(|d| d.to_str()) {
                        Some(d) if tools.chosen(Tool::Files).is_some() => launch(&tools, d),
                        _ => util::reveal(&p),
                    }
                });
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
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
                match &done {
                    Ok(()) if to == Claude::Code => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Ok(()) => {}
                    Err(e) => self.say(tr("That did not work"), e),
                }
                if done.is_ok() || to == Claude::Off {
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
            Act::PerfToggle => {
                self.st.perf_open ^= true;
                self.dirty |= topic::STATS | topic::VIEW;
                self.demand();
            }
            Act::PerfMode(mode) => {
                self.set(move |c| c.perf.mode = mode);
                if mode == smooth_core::config::PerfMode::Off {
                    self.st.perf_open = false;
                }
                self.look_around();
            }
            Act::QuickShareSelect => {
                jobs::choose_quick_share_files(&self.link);
            }
            Act::QuickShareApprove(id) => self.quick_share_approve(&id),
            Act::QuickShareDeny(id) => self.quick_share_deny(&id),
            Act::QuickShareCancel => self.quick_share_cancel(),
            Act::QuickShareStop => self.quick_share_stop(smooth_core::quickshare::QuickSharePhase::Idle),
            Act::QuickShareReset => self.quick_share_stop(smooth_core::quickshare::QuickSharePhase::Idle),
            // File Explorer actions.
            Act::FilesOpen(p) => self.files_open(&p),
            Act::FilesGo(p) => self.files_go(p, true),
            Act::FilesBack => {
                if let Some(p) = self.st.files.history.go_back() {
                    self.files_go(p, false);
                }
            }
            Act::FilesForward => {
                if let Some(p) = self.st.files.history.go_forward() {
                    self.files_go(p, false);
                }
            }
            Act::FilesUp => {
                if let Some(parent) = smooth_core::explorer::parent_path(&self.st.files.path) {
                    self.files_go(parent, true);
                }
            }
            Act::FilesRefresh => {
                let p = self.st.files.path.clone();
                if !p.is_empty() {
                    self.files_go(p, false);
                }
                jobs::explorer_drives(&self.link);
            }
            Act::FilesView(v) => {
                self.st.files.view = v;
                self.dirty |= topic::VIEW;
            }
            Act::FilesSort(k) => {
                if self.st.files.sort_key == k {
                    self.st.files.sort_order = self.st.files.sort_order.flip();
                } else {
                    self.st.files.sort_key = k;
                    self.st.files.sort_order = smooth_core::explorer::SortOrder::Asc;
                }
                self.dirty |= topic::VIEW;
            }
            Act::FilesToggleHidden => {
                self.st.files.show_hidden ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::FilesSelect(p, multi) => {
                let ctrl = crate::win::held(windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL);
                if multi || ctrl {
                    if !self.st.files.selected.remove(&p) {
                        self.st.files.selected.insert(p.clone());
                    }
                    self.st.files.anchor = Some(p);
                } else {
                    self.st.files.selected.clear();
                    self.st.files.selected.insert(p.clone());
                    self.st.files.anchor = Some(p.clone());
                    if self.st.files.properties.is_some() {
                        self.st.files.properties = Some(p);
                    }
                }
                self.dirty |= topic::VIEW;
            }
            Act::FilesSelectAll => {
                let vis = self.st.files.visible(self.st.draft(Field::FilesSearch));
                let paths: Vec<String> = vis.into_iter().filter_map(|i| self.st.files.active_entries().get(i).map(|e| e.path.clone())).collect();
                self.st.files.selected = paths.into_iter().collect();
                self.dirty |= topic::VIEW;
            }
            Act::FilesClearSelection => {
                self.st.files.selected.clear();
                self.dirty |= topic::VIEW;
            }
            Act::FilesNewFolderStart => {
                self.st.files.renaming = None;
                self.st.files.delete_confirm = None;
                self.st.files.new_folder = true;
                self.st.drafts.insert(Field::FilesNewFolder, TextBox::new("New folder"));
                self.set_field(Some(Field::FilesNewFolder));
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FilesNewFolderCommit => self.submit(Field::FilesNewFolder),
            Act::FilesRenameStart(p) => {
                let cur = smooth_core::explorer::file_name(&p);
                self.st.files.new_folder = false;
                self.st.files.delete_confirm = None;
                self.st.files.renaming = Some(p);
                self.st.drafts.insert(Field::FilesRename, TextBox::new(&cur));
                self.set_field(Some(Field::FilesRename));
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FilesRenameCommit => self.submit(Field::FilesRename),
            Act::FilesEditCancel => {
                self.st.files.new_folder = false;
                self.st.files.renaming = None;
                self.st.files.editing_path = false;
                self.set_field(None);
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FilesCopy(paths) => {
                if !paths.is_empty() {
                    let n = paths.len();
                    self.st.files.clipboard = Some(smooth_core::explorer::FileClipboard { op: smooth_core::explorer::ClipboardOp::Copy, paths });
                    self.st.files.status = Some(format!("Copied {n} {}", if n == 1 { "item" } else { "items" }));
                    self.dirty |= topic::VIEW;
                }
            }
            Act::FilesCut(paths) => {
                if !paths.is_empty() {
                    let n = paths.len();
                    self.st.files.clipboard = Some(smooth_core::explorer::FileClipboard { op: smooth_core::explorer::ClipboardOp::Cut, paths });
                    self.st.files.status = Some(format!("Cut {n} {}", if n == 1 { "item" } else { "items" }));
                    self.dirty |= topic::VIEW;
                }
            }
            Act::FilesPaste => {
                if let Some(cb) = self.st.files.clipboard.clone() {
                    let is_move = cb.op == smooth_core::explorer::ClipboardOp::Cut;
                    if is_move {
                        self.st.files.clipboard = None;
                    }
                    self.files_transfer(cb.paths, self.st.files.path.clone(), is_move);
                }
            }
            Act::FilesDeleteAsk(paths) => {
                if !paths.is_empty() {
                    self.st.files.new_folder = false;
                    self.st.files.renaming = None;
                    self.st.files.delete_confirm = Some(paths);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::FilesDeleteConfirm => {
                if let Some(paths) = self.st.files.delete_confirm.take() {
                    self.st.files.selected.clear();
                    self.st.files.status = Some("Moving to Recycle Bin…".into());
                    jobs::explorer_delete(&self.link, paths);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::FilesDeleteCancel => {
                self.st.files.delete_confirm = None;
                self.dirty |= topic::VIEW;
            }
            Act::FilesProperties(p) => {
                self.st.files.properties = p;
                self.dirty |= topic::VIEW;
            }
            Act::FilesPropertiesNative(p) => {
                util::thread("props", move || smooth_platform::explorer::show_properties(&p));
            }
            Act::FilesCancelOp => {
                if let Some(flag) = &self.st.files.cancel_flag {
                    flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Act::FilesSearchClear => {
                self.st.drafts.insert(Field::FilesSearch, TextBox::default());
                self.st.files.search_results = None;
                self.st.files.searching = false;
                if let Some(flag) = &self.st.files.cancel_flag {
                    flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FilesEditPath => {
                let p = self.st.files.path.clone();
                self.st.files.editing_path = true;
                self.st.drafts.insert(Field::FilesPath, TextBox::new(&p));
                self.set_field(Some(Field::FilesPath));
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FilesDismissError => {
                self.st.files.error = None;
                self.dirty |= topic::VIEW;
            }
            Act::FilesOpenStandalone => {
                // Unified architecture: no separate standalone window; refresh integrated Explorer.
                let p = self.st.files.path.clone();
                if !p.is_empty() {
                    self.files_go(p, false);
                }
            }
            Act::FilesPreviewZoomToggle => {
                self.st.files.preview_zoom ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::FilesSearchScopeCycle => {
                self.st.files.search_scope = self.st.files.search_scope.next();
                let q = self.st.draft(Field::FilesSearch).trim().to_string();
                if !q.is_empty() {
                    self.files_search(q);
                }
                self.dirty |= topic::VIEW;
            }
            Act::FilesNewFileStart => {
                self.st.files.new_folder = false;
                self.st.files.new_file = true;
                self.st.files.renaming = None;
                self.st.files.delete_confirm = None;
                self.st.drafts.insert(Field::FilesNewFile, TextBox::new("new-file.txt"));
                self.set_field(Some(Field::FilesNewFile));
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FilesNewFileCommit => self.submit(Field::FilesNewFile),
            Act::FilesOpenTerminal(dir) => {
                if let Err(e) = smooth_platform::explorer::open_in_terminal(&dir) {
                    self.st.files.error = Some(e);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::FilesCopyName(path) => {
                let name = smooth_core::explorer::file_name(&path);
                self.copy(&name);
                self.st.files.status = Some("Copied file name".into());
                self.dirty |= topic::VIEW;
            }
            Act::FilesShowInParent(path) => {
                if let Some(parent) = smooth_core::explorer::parent_path(&path) {
                    self.files_go(parent, true);
                    self.st.files.selected.clear();
                    self.st.files.selected.insert(path);
                    self.dirty |= topic::VIEW;
                }
            }
            Act::FilesQuickLook => {
                if self.st.files.properties.is_some() {
                    self.st.files.properties = None;
                } else if let Some(first) = self.st.files.selected_list().into_iter().next() {
                    self.st.files.properties = Some(first);
                }
                self.dirty |= topic::VIEW;
            }
            Act::FilesTabNew | Act::FilesTabSwitch(_) | Act::FilesTabClose(_) => {}
            Act::FilesPopup(p) => {
                self.st.files.popup = p;
                self.dirty |= topic::VIEW;
            }
            Act::FilesShare(p) => {
                self.st.files.popup = None;
                jobs::explorer_share(&self.link, p);
                self.dirty |= topic::VIEW;
            }
            Act::FilesOpenWith(p) => {
                self.st.files.popup = None;
                smooth_platform::explorer::open_with(&p);
                self.dirty |= topic::VIEW;
            }
            Act::FilesCompressZip(paths) => {
                self.st.files.popup = None;
                if !paths.is_empty() {
                    let dir = self.st.files.path.clone();
                    self.st.files.status = Some("Compressing to ZIP…".into());
                    jobs::explorer_zip(&self.link, paths, dir);
                }
                self.dirty |= topic::VIEW;
            }
            Act::FilesToggleFavorite(p) => {
                self.st.files.popup = None;
                if let Some(pos) = self.st.files.favorites.iter().position(|x| x.eq_ignore_ascii_case(&p)) {
                    self.st.files.favorites.remove(pos);
                    self.st.files.status = Some("Removed from Favorites".into());
                } else {
                    self.st.files.favorites.push(p);
                    self.st.files.status = Some("Added to Favorites".into());
                }
                self.dirty |= topic::VIEW;
            }
            Act::FilesInvertSelection => {
                self.st.files.popup = None;
                let vis = self.st.files.visible(self.st.draft(Field::FilesSearch));
                let entries = self.st.files.active_entries();
                let mut next = std::collections::HashSet::new();
                for i in vis {
                    if let Some(e) = entries.get(i) {
                        if !self.st.files.selected.contains(&e.path) {
                            next.insert(e.path.clone());
                        }
                    }
                }
                self.st.files.selected = next;
                self.dirty |= topic::VIEW;
            }
            Act::FilesSortOrder(o) => {
                self.st.files.sort_order = o;
                self.st.files.popup = None;
                self.dirty |= topic::VIEW;
            }
            Act::FilesSortReset => {
                self.st.files.sort_key = smooth_core::explorer::SortKey::Name;
                self.st.files.sort_order = smooth_core::explorer::SortOrder::Asc;
                self.st.files.popup = None;
                self.dirty |= topic::VIEW;
            }
            Act::FilesToggleExtensions => {
                self.st.files.show_extensions ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::FilesToggleCompact => {
                self.st.files.compact_view ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::FilesNewTemplate(name) => {
                self.st.files.popup = None;
                self.st.files.new_folder = false;
                self.st.files.new_file = true;
                self.st.files.renaming = None;
                self.st.files.delete_confirm = None;
                self.st.drafts.insert(Field::FilesNewFile, TextBox::new(&name));
                self.set_field(Some(Field::FilesNewFile));
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            // Cursor Theme Manager actions.
            Act::CursorImportFiles => jobs::cursor_import_files(&self.link),
            Act::CursorImportFolder => jobs::cursor_import_folder(&self.link),
            Act::CursorSelectRole(role) => {
                self.st.cursors.selected_role = Some(role);
                self.dirty |= topic::VIEW;
            }
            Act::CursorAssignFile(role) => jobs::cursor_pick_role(&self.link, role),
            Act::CursorClearRole(role) => {
                self.st.cursors.draft_roles.remove(&role);
                self.dirty |= topic::VIEW;
            }
            Act::CursorSelectTheme(id) => self.cursor_select_theme(&id),
            Act::CursorNewDraft => {
                self.st.cursors.editing_id = None;
                self.st.cursors.draft_roles.clear();
                self.st.cursors.auto_matched = 0;
                self.st.cursors.delete_confirm = None;
                self.st.drafts.insert(Field::CursorName, TextBox::default());
                self.st.drafts.insert(Field::CursorDesc, TextBox::default());
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::CursorSaveTheme => self.cursor_save(false),
            Act::CursorApplyCurrent => self.cursor_save(true),
            Act::CursorDuplicateTheme(id) => {
                self.st.cursors.busy = true;
                jobs::cursor_duplicate(&self.link, id);
                self.dirty |= topic::VIEW;
            }
            Act::CursorDeleteAsk(id) => {
                self.st.cursors.delete_confirm = Some(id);
                self.dirty |= topic::VIEW;
            }
            Act::CursorDeleteConfirm => {
                if let Some(id) = self.st.cursors.delete_confirm.take() {
                    self.st.cursors.busy = true;
                    if self.st.cursors.editing_id.as_deref() == Some(id.as_str()) {
                        self.st.cursors.editing_id = None;
                        self.st.cursors.draft_roles.clear();
                        self.st.drafts.insert(Field::CursorName, TextBox::default());
                        self.st.drafts.insert(Field::CursorDesc, TextBox::default());
                    }
                    jobs::cursor_delete(&self.link, id);
                    self.dirty |= topic::VIEW | topic::EDIT;
                }
            }
            Act::CursorDeleteCancel => {
                self.st.cursors.delete_confirm = None;
                self.dirty |= topic::VIEW;
            }
            Act::CursorRestoreDefaults => {
                self.st.cursors.busy = true;
                jobs::cursor_restore_defaults(&self.link);
                self.dirty |= topic::VIEW;
            }
            Act::CursorDismissBanner => {
                self.st.cursors.notice = None;
                self.dirty |= topic::VIEW;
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
        }
        if done {
            self.leave_menu();
        }
    }

    pub fn windows_of(&self, id: &str, monitor: isize) -> Vec<isize> {
        self.st.windows_on(id, monitor).iter().map(|w| w.hwnd).collect()
    }
    /// A click on an app: launch it if closed, toggle/restore a single window, or open
    /// the thumbnail chooser when multiple windows (e.g. Chrome profiles) are open.
    fn app(&mut self, id: &str, monitor: isize, from: Rect) {
        let w = self.windows_of(id, monitor);
        if w.is_empty() {
            let own = self.st.cfg.bar.by_tray.iter().any(|x| x == id);
            let icon = self.st.blinking.get(id).cloned().or_else(|| own.then(|| self.icon_behind(id)).flatten());
            return match icon {
                Some(i) if self.windows_behind(id).is_empty() => self.call_back(id, &i),
                _ => self.launch(id.to_string(), false),
            };
        }
        if w.len() > 1 {
            let target = What::Windows(id.to_string());
            if self.is_open(&target, monitor) && !self.soft {
                self.close(true);
            } else {
                self.open(target, Some(monitor), Some(from));
            }
            return;
        }
        self.turn_to(id, &w);
    }
    /// The same for some windows, front to back, and the picture they share.
    fn turn_to(&mut self, id: &str, w: &[isize]) {
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| wins::minimized(w[i]));
        match front.filter(|_| !away) {
            Some(i) => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(w[0]);
            }
        }
    }
    /// A click on a notification whose program finds the right place by itself, and comes to the front there.
    fn hand_over(&mut self, aumid: String, app: &str, words: String) {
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
            if !notify::clicked(&aumid, &words) {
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
            Field::Search | Field::Filter | Field::Clips | Field::Find => {}
            Field::FolderName => self.set_field(None),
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
            Field::Name | Field::Words | Field::Engine | Field::Github | Field::CursorName | Field::CursorDesc => self.set_field(None),
            Field::FilesSearch => {
                if !text.is_empty() {
                    self.files_search(text);
                }
            }
            Field::FilesPath => {
                self.st.files.editing_path = false;
                self.set_field(None);
                if !text.is_empty() {
                    self.files_go(text, true);
                }
                self.dirty |= topic::VIEW;
            }
            Field::FilesNewFolder => {
                if !text.is_empty() {
                    let dir = self.st.files.path.clone();
                    self.st.files.new_folder = false;
                    self.set_field(None);
                    jobs::explorer_mkdir(&self.link, dir, text);
                    self.dirty |= topic::VIEW;
                }
            }
            Field::FilesNewFile => {
                if !text.is_empty() {
                    let dir = self.st.files.path.clone();
                    self.st.files.new_file = false;
                    self.set_field(None);
                    jobs::explorer_mkfile(&self.link, dir, text);
                    self.dirty |= topic::VIEW;
                }
            }
            Field::FilesRename => {
                if let Some(target) = self.st.files.renaming.take() {
                    self.set_field(None);
                    if !text.is_empty() {
                        jobs::explorer_rename(&self.link, target, text);
                    }
                    self.dirty |= topic::VIEW;
                }
            }
        }
    }

    pub fn files_go(&mut self, path: String, push_history: bool) {
        let clean = smooth_core::explorer::display_path(&path);
        if push_history {
            self.st.files.history.push(clean.clone());
        }
        self.st.files.path = clean.clone();
        self.st.files.loading = true;
        self.st.files.error = None;
        self.st.files.status = None;
        self.st.files.selected.clear();
        self.st.files.search_results = None;
        self.st.files.searching = false;
        self.st.files.editing_path = false;
        self.st.files.new_folder = false;
        self.st.files.renaming = None;
        self.st.files.delete_confirm = None;
        self.st.files.req_id = self.st.files.req_id.wrapping_add(1);
        let id = self.st.files.req_id;
        jobs::explorer_list(&self.link, id, clean);
        self.dirty |= topic::VIEW;
    }

    pub fn files_open(&mut self, path: &str) {
        let is_dir = self
            .st
            .files
            .entry(path)
            .is_some_and(|e| e.kind == smooth_core::explorer::EntryKind::Folder)
            || std::path::Path::new(path).is_dir();
        if is_dir {
            self.files_go(path.to_string(), true);
        } else {
            let p = path.to_string();
            util::thread("open-file", move || {
                util::open(&p);
            });
        }
    }

    pub fn files_search(&mut self, query: String) {
        if let Some(flag) = &self.st.files.cancel_flag {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.st.files.cancel_flag = Some(cancel.clone());
        self.st.files.search_results = Some(Vec::new());
        self.st.files.search_progress = Some(smooth_core::explorer::SearchProgress::default());
        self.st.files.search_root = self.st.files.path.clone();
        self.st.files.searching = true;
        self.st.files.search_req_id = self.st.files.search_req_id.wrapping_add(1);
        let id = self.st.files.search_req_id;
        let scope = self.st.files.search_scope;
        self.st.files.search_root = match scope {
            smooth_core::explorer::SearchScope::Drive => smooth_core::explorer::drive_root_of(&self.st.files.path),
            _ => self.st.files.path.clone(),
        };
        jobs::explorer_search_scoped(&self.link, id, self.st.files.path.clone(), query, scope, cancel);
        self.dirty |= topic::VIEW;
    }

    pub fn files_transfer(&mut self, sources: Vec<String>, dest_dir: String, is_move: bool) {
        if sources.is_empty() {
            return;
        }
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.st.files.cancel_flag = Some(cancel.clone());
        self.st.files.progress = Some(smooth_core::explorer::OpProgress {
            label: if is_move { "Moving…".into() } else { "Copying…".into() },
            total_items: sources.len(),
            ..Default::default()
        });
        let on_prog = self.link.post(jobs::Msg::FilesProgress);
        let _ = on_prog;
        jobs::explorer_transfer(&self.link, sources, dest_dir, is_move, cancel);
        self.dirty |= topic::VIEW;
    }

    pub fn cursor_select_theme(&mut self, id: &str) {
        let Some(t) = self.st.cursors.library.themes.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let mut roles = std::collections::BTreeMap::new();
        for role in smooth_core::cursors::CursorRole::ALL {
            if let Some(p) = smooth_platform::cursors::theme_cursor_path(&t, role) {
                roles.insert(role, p.to_string_lossy().into_owned());
            }
        }
        self.st.cursors.editing_id = Some(t.id);
        self.st.cursors.draft_roles = roles;
        self.st.cursors.auto_matched = 0;
        self.st.cursors.delete_confirm = None;
        self.st.drafts.insert(Field::CursorName, TextBox::new(&t.name));
        self.st.drafts.insert(Field::CursorDesc, TextBox::new(&t.description));
        self.dirty |= topic::VIEW | topic::EDIT;
    }

    pub fn cursor_save(&mut self, apply_after: bool) {
        let name = self.st.draft(Field::CursorName).trim().to_string();
        let desc = self.st.draft(Field::CursorDesc).trim().to_string();
        if name.is_empty() {
            self.st.cursors.notice = Some(("Enter a theme name before saving".into(), true));
            self.set_field(Some(Field::CursorName));
            self.dirty |= topic::VIEW | topic::EDIT;
            return;
        }
        if self.st.cursors.draft_roles.is_empty() {
            self.st.cursors.notice = Some(("Import or assign at least one cursor file".into(), true));
            self.dirty |= topic::VIEW;
            return;
        }
        self.st.cursors.busy = true;
        self.st.cursors.notice = None;
        jobs::cursor_save(
            &self.link,
            name,
            desc,
            self.st.cursors.draft_roles.clone(),
            self.st.cursors.editing_id.clone(),
            apply_after,
        );
        self.dirty |= topic::VIEW;
    }

    pub fn cursor_ingest_paths(&mut self, raw_paths: Vec<String>) {
        let mut cursor_files = Vec::new();
        for p in raw_paths {
            let path = std::path::Path::new(&p);
            if path.is_dir() {
                cursor_files.extend(smooth_platform::cursors::scan_cursor_folder(&p));
            } else if smooth_platform::cursors::is_cursor_file(path) {
                cursor_files.push(p);
            }
        }
        if cursor_files.is_empty() {
            self.st.cursors.notice = Some(("No .cur or .ani files found".into(), true));
            self.dirty |= topic::VIEW;
            return;
        }
        let detected = smooth_core::cursors::auto_assign(&cursor_files);
        let matched = detected.len();
        for (role, path) in detected {
            self.st.cursors.draft_roles.insert(role, path);
        }
        self.st.cursors.auto_matched = matched;
        if self.st.draft(Field::CursorName).trim().is_empty() {
            if let Some(parent) = cursor_files.first().and_then(|p| std::path::Path::new(p).parent()) {
                let guess = parent.file_name().and_then(|n| n.to_str()).unwrap_or("Imported Theme");
                self.st.drafts.insert(Field::CursorName, TextBox::new(guess));
            }
        }
        self.st.cursors.notice = Some((
            format!("Found {} cursor files · auto-assigned {matched} roles", cursor_files.len()),
            false,
        ));
        self.dirty |= topic::VIEW | topic::EDIT;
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
