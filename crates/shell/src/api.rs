//! Answers other programs. Requests come in on threads of the pipe and are dealt with on the
//! interface's own, like everything else. What there is to ask for is in `core/api.rs`.
use crate::acts::At;
use crate::app::App;
use crate::jobs::{Link, Msg};
use crate::overlay::Slot;
use crate::state::*;
use crate::views::topic;
use serde_json::{json, Value};
use smooth_core::api::{self, day, moment, show_moment, Method};
use smooth_core::config::Island;
use smooth_core::date::{Date, DAY};
use smooth_core::stash::{Sort, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{quickadd, search};
use smooth_platform::{audio, media, notify, pipe, stats, util, wins};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A request and the way back to whoever waits for it.
pub struct Ask {
    method: &'static Method,
    params: Value,
    back: SyncSender<Result<Value, String>>,
    /// Set by whoever is first: us when we begin, or the one who waited when it gives up. What was given up is
    /// not done later, or a second try would do it twice.
    settled: Arc<AtomicBool>,
}

/// Each data folder has its own.
fn name() -> String {
    format!(r"\\.\pipe\Smooth-{:016x}", crate::guard::data_id())
}
pub fn serve(link: &Link) -> pipe::Server {
    let link = Mutex::new(link.clone());
    pipe::Server::start(&name(), api::LONGEST, move |line| {
        api::answer(line, &mut |method, params| {
            let (back, answer) = sync_channel(1);
            let settled = Arc::new(AtomicBool::new(false));
            link.lock().map_err(|_| "Smooth is ending")?.send(Msg::Api(Ask { method, params, back, settled: settled.clone() }));
            match answer.recv_timeout(Duration::from_secs(10)) {
                Ok(r) => r,
                Err(_) if !settled.swap(true, SeqCst) => Err("Smooth is busy; nothing was done".into()),
                // It has begun, so there will be an answer.
                Err(_) => answer.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| Err("Smooth has begun, but does not answer".into())),
            }
        })
    })
}

// The programs that ask: `smooth --api` and `smooth --mcp`.

fn ask(m: &Method, params: &Value) -> Result<Value, String> {
    let line = pipe::ask(&name(), &api::ask(m.name, params), Duration::from_secs(30)).map_err(|e| match e.kind() {
        std::io::ErrorKind::TimedOut => "Smooth does not answer",
        _ => "Smooth is not running, or does not let other programs in (Settings, Privacy)",
    })?;
    api::answered(&line)
}
/// `smooth --api [method [name=value …]]`. Returns the exit code.
pub fn command(args: &[String]) -> i32 {
    let Some(first) = args.first() else {
        for m in api::METHODS {
            let params: Vec<_> = m.params.iter().map(|p| if p.must { format!(" {}=…", p.name) } else { format!(" [{}=…]", p.name) }).collect();
            println!("{}{}\n    {}", m.name, params.concat(), m.about);
        }
        return 0;
    };
    let r = api::method(first).ok_or_else(|| format!("there is no method `{first}`")).and_then(|m| {
        let p = m.typed(&args[1..])?;
        m.check(&p)?;
        ask(m, &p)
    });
    match r {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
/// A server of the Model Context Protocol, for the program that started us.
pub fn mcp() {
    let (mut from, mut to) = (std::io::stdin().lock(), std::io::stdout().lock());
    while let Ok(Some(l)) = pipe::line(&mut from, api::LONGEST) {
        if l.is_empty() {
            continue;
        }
        if let Some(a) = api::mcp(&l, &mut |m, p| ask(m, &p)) {
            if writeln!(to, "{a}").and_then(|_| to.flush()).is_err() {
                break;
            }
        }
    }
}

/// Parameters that have been checked already.
struct Given(Value);
impl Given {
    fn text(&self, k: &str) -> Option<&str> {
        self.0.get(k)?.as_str()
    }
    fn whole(&self, k: &str) -> Option<i64> {
        self.0.get(k)?.as_i64()
    }
    fn flag(&self, k: &str) -> Option<bool> {
        self.0.get(k)?.as_bool()
    }
    fn day(&self, k: &str) -> Option<Date> {
        day(self.text(k)?)
    }
    fn id(&self) -> u64 {
        self.whole("id").unwrap_or(0) as u64
    }
    fn limit(&self) -> usize {
        self.whole("limit").unwrap_or(50) as usize
    }
    /// A text with something in it.
    fn words(&self, k: &str) -> Result<Option<String>, String> {
        match self.text(k).map(str::trim) {
            Some("") => Err(format!("`{k}` is empty")),
            t => Ok(t.map(Into::into)),
        }
    }
}

fn todo(t: &Todo) -> Value {
    json!({"id": t.id, "text": t.text, "done": t.done, "day": t.day.key()})
}
fn own(e: &OwnEvent) -> Value {
    json!({"id": e.id, "title": e.title, "start": show_moment(e.start)})
}
fn gone(what: &str) -> String {
    format!("there is no {what} with this id")
}
fn percent(v: f32) -> i64 {
    (v * 100.0).round() as i64
}

impl App {
    /// Let other programs in, or not, as the settings say.
    pub fn open_door(&mut self) {
        let on = self.st.cfg.api.on;
        if on != self.door.is_some() {
            self.door = on.then(|| serve(&self.link));
        }
    }
    pub fn requested(&mut self, a: Ask) {
        if a.settled.swap(true, SeqCst) {
            return;
        }
        let c = &self.st.cfg.api;
        let r = if !c.on {
            Err("Smooth does not let other programs in (Settings, Privacy)".into())
        } else if a.method.private && !c.private {
            Err(format!("{} needs the permission for private things (Settings, Privacy)", a.method.name))
        } else {
            self.serve(a.method.name, Given(a.params))
        };
        let _ = a.back.try_send(r);
    }
    /// As if it had been clicked on the pill.
    fn as_clicked(&mut self, a: Act) {
        let at = At { monitor: self.st.monitor, slot: Slot::Bar(Island::Pill), from: Default::default(), x: 0.0, y: 0.0 };
        self.act(a, at);
    }

    fn serve(&mut self, name: &str, p: Given) -> Result<Value, String> {
        let today = self.st.today();
        let ok = Ok(json!({"ok": true}));
        match name {
            "status" => Ok(json!({"version": env!("CARGO_PKG_VERSION"), "now": show_moment(self.st.now), "private": self.st.cfg.api.private})),

            "todos_list" => {
                let (done, day) = (p.flag("done"), p.day("day"));
                Ok(self.st.todos.iter().filter(|t| done.is_none_or(|d| d == t.done) && day.is_none_or(|d| d == t.day)).map(todo).collect())
            }
            "todos_add" => {
                let text = p.words("text")?.unwrap_or_default();
                let t = Todo { id: self.st.fresh_id(), text, done: false, day: p.day("day").unwrap_or(today) };
                let v = todo(&t);
                self.st.todos.push(t);
                self.todos_changed();
                Ok(v)
            }
            "todos_update" => {
                let text = p.words("text")?;
                let t = self.st.todos.iter_mut().find(|t| t.id == p.id()).ok_or_else(|| gone("to-do"))?;
                t.text = text.unwrap_or(std::mem::take(&mut t.text));
                t.done = p.flag("done").unwrap_or(t.done);
                t.day = p.day("day").unwrap_or(t.day);
                let v = todo(t);
                self.todos_changed();
                Ok(v)
            }
            "todos_remove" => {
                let i = self.st.todos.iter().position(|t| t.id == p.id()).ok_or_else(|| gone("to-do"))?;
                self.st.todos.remove(i);
                self.todos_changed();
                ok
            }

            "events_list" => {
                let from = p.day("from").unwrap_or(today);
                let to = p.day("to").unwrap_or(from.add(7));
                let (from, to) = (from.at(0), to.at(0) + DAY);
                let mine = self.st.own.iter().filter(|e| (from..to).contains(&e.start)).map(|e| (e.start, own(e)));
                let theirs = self.st.events.iter().filter(|e| e.start < to && (e.end > from || e.start >= from));
                let theirs = theirs.map(|e| (e.start, json!({"title": e.title, "place": e.place, "start": show_moment(e.start), "end": show_moment(e.end), "all_day": e.all_day})));
                let mut v: Vec<_> = mine.chain(theirs).collect();
                v.sort_by_key(|e| e.0);
                Ok(v.into_iter().map(|e| e.1).collect())
            }
            "events_add" => {
                let title = p.words("title")?.unwrap_or_default();
                let e = OwnEvent { id: self.st.fresh_id(), title, start: p.text("start").and_then(moment).unwrap_or(self.st.now) };
                let v = own(&e);
                self.st.own.push(e);
                self.events_changed();
                Ok(v)
            }
            "events_update" => {
                let title = p.words("title")?;
                let e = self.st.own.iter_mut().find(|e| e.id == p.id()).ok_or_else(|| gone("event"))?;
                e.title = title.unwrap_or(std::mem::take(&mut e.title));
                e.start = p.text("start").and_then(moment).unwrap_or(e.start);
                let v = own(e);
                self.events_changed();
                Ok(v)
            }
            "events_remove" => {
                let i = self.st.own.iter().position(|e| e.id == p.id()).ok_or_else(|| gone("event"))?;
                self.st.own.remove(i);
                self.events_changed();
                ok
            }
            "quick_add" => {
                let e = quickadd::parse(p.text("text").unwrap_or(""), today, today).ok_or("there is nothing to add in this text")?;
                let id = self.st.fresh_id();
                Ok(match e.minutes {
                    None => {
                        let t = Todo { id, text: e.title, done: false, day: e.day };
                        let v = json!({"todo": todo(&t)});
                        self.st.todos.push(t);
                        self.todos_changed();
                        v
                    }
                    Some(m) => {
                        let e = OwnEvent { id, title: e.title, start: e.day.at(m) };
                        let v = json!({"event": own(&e)});
                        self.st.own.push(e);
                        self.events_changed();
                        v
                    }
                })
            }

            "timer_get" => Ok(self.timer_now()),
            "timer_start" => {
                self.timer(Timer::new(p.whole("seconds").unwrap_or(60), p.flag("focus").unwrap_or(false)));
                Ok(self.timer_now())
            }
            "timer_control" => {
                let paused = self.st.timer.as_ref().ok_or("no timer is running")?.paused.is_some();
                match p.text("action") {
                    Some("stop") => self.as_clicked(Act::TimerStop),
                    Some("pause") if !paused => self.as_clicked(Act::TimerPause),
                    Some("resume") if paused => self.as_clicked(Act::TimerPause),
                    _ => {}
                }
                Ok(self.timer_now())
            }

            "media_get" => Ok(self.st.track.as_ref().map_or(
                Value::Null,
                |t| json!({"title": t.title, "artist": t.artist, "app": self.st.app_name(&t.app), "playing": t.playing, "position": t.now().round() as i64, "length": t.duration.round() as i64}),
            )),
            "media_control" => {
                let t = self.st.track.as_ref().ok_or("nothing is playing")?;
                let cmd = match p.text("action").unwrap_or("") {
                    "play" => (!t.playing).then_some(media::Cmd::Toggle),
                    "pause" => t.playing.then_some(media::Cmd::Toggle),
                    "next" if t.can_next => Some(media::Cmd::Next),
                    "previous" if t.can_prev => Some(media::Cmd::Prev),
                    "seek" if t.can_seek => Some(media::Cmd::Seek(p.whole("position").ok_or("`position` is missing")? as f64)),
                    _ => return Err("the player does not offer that now".into()),
                };
                if let Some(c) = cmd {
                    self.as_clicked(Act::Media(c));
                }
                ok
            }

            "sound_get" => {
                let s = &self.st.sound;
                let devices: Vec<_> = s.devices.iter().map(|d| json!({"id": d.id, "name": d.name, "active": d.id == s.device})).collect();
                let apps: Vec<_> = s.sessions.iter().map(|a| json!({"program": util::file_stem(&a.exe), "volume": percent(a.volume), "muted": a.muted})).collect();
                Ok(json!({"volume": percent(s.volume), "muted": s.muted, "devices": devices, "programs": apps}))
            }
            "sound_set" => {
                if let Some(d) = p.text("device") {
                    if !self.st.sound.devices.iter().any(|x| x.id == d) {
                        return Err(gone("device"));
                    }
                    self.as_clicked(Act::Output(d.into()));
                }
                if let Some(v) = p.whole("volume") {
                    self.st.sound.volume = v as f32 / 100.0;
                    let _ = self.to.audio.send(audio::Cmd::Volume(v as f32 / 100.0));
                    self.dirty |= topic::SOUND;
                }
                if p.flag("muted").is_some_and(|m| m != self.st.sound.muted) {
                    self.as_clicked(Act::Mute);
                }
                Ok(json!({"volume": percent(self.st.sound.volume), "muted": self.st.sound.muted}))
            }
            "pill_say" => {
                let title = p.words("title")?.unwrap_or_default();
                let shown = !self.quiet();
                if shown {
                    self.say(&title, p.text("body").unwrap_or(""));
                }
                Ok(json!({"shown": shown}))
            }

            "apps_list" => {
                let q = p.text("query").unwrap_or("").trim();
                let st = &self.st;
                let mut v: Vec<(i32, Value)> = vec![];
                for a in &st.apps {
                    let Some(score) = (if q.is_empty() { Some(0) } else { search::score(q, &a.name) }) else { continue };
                    let task = st.tasks.iter().find(|t| t.id == a.id);
                    let on_bar = task.is_some() as i32 * 10_000;
                    v.push((-score - on_bar, json!({"id": a.id, "name": a.name, "windows": task.map_or(0, |t| t.windows.len()), "pinned": task.is_some_and(|t| t.pinned)})));
                }
                v.sort_by_key(|x| x.0);
                Ok(v.into_iter().take(p.limit()).map(|x| x.1).collect())
            }
            "apps_open" => {
                let id = p.text("id").unwrap_or("").to_string();
                match self.st.tasks.iter().find(|t| t.id == id).and_then(|t| t.windows.first().copied()) {
                    Some(h) => self.as_clicked(Act::Window(h)),
                    // Only what is installed: this is no way to run just any file.
                    None if self.st.app(&id).is_some() => self.as_clicked(Act::Launch(id)),
                    None => return Err(gone("app")),
                }
                ok
            }

            "system_get" => {
                // The processor is only watched while its island is on the bar.
                let cpu = self.st.cfg.bar.order.contains(&Island::Cpu).then(|| self.st.cpu.back().map(|v| percent(*v))).flatten();
                let s = stats::Sampler::default().sample(&stats::Ask { disks: true, ..Default::default() });
                let disks: Vec<_> = s.disks.iter().map(|d| json!({"letter": d.letter.to_string(), "label": d.label, "free": d.free, "total": d.total})).collect();
                let battery = self.st.battery.as_ref().map(|b| json!({"percent": b.percent, "charging": b.charging, "plugged": b.plugged, "minutes": b.minutes}));
                Ok(json!({
                    "cpu": cpu, "memory": {"used": s.mem_used, "total": s.mem_total}, "disks": disks, "battery": battery,
                    "network": {"online": self.st.net.online, "wireless": self.st.net.wireless},
                }))
            }
            "weather_get" => {
                let (Some(w), Some(t)) = (&self.st.weather, &self.st.cfg.weather.town) else { return Ok(Value::Null) };
                let sky = |s| format!("{s:?}").to_lowercase();
                let days: Vec<_> = w.days.iter().map(|d| json!({"day": d.date.key(), "low": d.low, "high": d.high, "sky": sky(d.sky)})).collect();
                Ok(json!({"town": t.name, "celsius": w.temp, "feels": w.feels, "wind_kmh": w.wind, "humidity": w.humidity, "sky": sky(w.sky), "days": days}))
            }
            "limits_get" => Ok(self
                .st
                .accounts
                .iter()
                .map(|a| {
                    let w: Vec<_> = a.windows.iter().map(|w| json!({"name": crate::views::widgets::window_name(w), "used": w.used, "resets_at": (w.resets_at > 0).then_some(w.resets_at)})).collect();
                    json!({"name": a.name, "maker": a.maker, "seen_at": a.seen, "limits": w})
                })
                .collect()),

            "settings_get" => api::setting(&self.st.cfg, p.text("key")),
            "settings_set" => {
                let key = p.text("key").unwrap_or("").to_string();
                let new = api::with_setting(&self.st.cfg, &key, &p.0["value"])?;
                self.set(|c| *c = new);
                api::setting(&self.st.cfg, Some(&key))
            }

            "clips_list" => {
                let ids = self.st.stash.find(p.text("query").unwrap_or(""), Sort::All);
                let v = ids.iter().filter_map(|id| self.st.stash.get(*id)).filter_map(|i| {
                    let (kind, what) = match &i.kind {
                        StashKind::Text(t) => ("text", json!(t)),
                        StashKind::Files(f) => ("files", json!(f)),
                        StashKind::Image(f) => ("picture", json!(f)),
                        StashKind::Code { .. } => return None,
                    };
                    Some(json!({"id": i.id, "kind": kind, "content": what, "copied": show_moment(util::to_local(i.at)), "kept": i.pinned}))
                });
                Ok(v.take(p.limit()).collect())
            }
            "clips_add" => {
                let t = p.text("text").unwrap_or("").to_string();
                if t.is_empty() {
                    return Err("`text` is empty".into());
                }
                if !self.copy(&t) {
                    return Err("another program is using the clipboard".into());
                }
                if self.remembers(&t) {
                    self.keep(StashKind::Text(t));
                }
                ok
            }
            "clips_copy" | "clips_remove" => {
                if self.st.stash.get(p.id()).is_none_or(|i| matches!(i.kind, StashKind::Code { .. })) {
                    return Err(gone("copied thing"));
                }
                self.as_clicked(if name == "clips_copy" { Act::StashCopy(p.id()) } else { Act::StashDelete(p.id()) });
                ok
            }

            "notifications_list" => {
                if !self.st.cfg.reads_notifications() {
                    return Err("nothing in the settings needs notifications, so Smooth does not read them".into());
                }
                let v = self.st.notes.iter().take(p.limit());
                Ok(v.map(|n| {
                    let code = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)).is_some();
                    let text = |t: &str| if code { Value::Null } else { t.into() };
                    json!({"id": n.id, "app": n.app, "title": text(&n.title), "body": text(&n.body), "login_code": code, "at": show_moment(util::to_local(n.at))})
                })
                .collect())
            }
            "notifications_dismiss" => {
                let n: Option<&notify::Note> = self.st.notes.iter().find(|n| n.id as u64 == p.id());
                let id = n.ok_or_else(|| gone("notification"))?.id;
                self.as_clicked(Act::NoteDismiss(id));
                ok
            }

            "windows_list" => Ok(self
                .st
                .wins
                .iter()
                .map(|w| {
                    let app = self.st.owner.get(&w.hwnd).map(|id| self.st.app_name(id));
                    json!({"id": w.hwnd, "title": w.title, "app": app, "minimized": w.minimized, "active": w.hwnd == self.st.active})
                })
                .collect()),
            "windows_control" => {
                let h = self.st.wins.iter().find(|w| w.hwnd as u64 == p.id()).ok_or_else(|| gone("window"))?.hwnd;
                match p.text("action") {
                    Some("activate") => self.as_clicked(Act::Window(h)),
                    Some("minimize") => wins::minimize(h),
                    _ => self.as_clicked(Act::CloseWindow(h)),
                }
                ok
            }
            "screen_time_get" => {
                self.screen_time();
                let d = p.day("day").unwrap_or(today);
                let v: Vec<_> = self.st.screen.top(d, usize::MAX).into_iter().map(|(a, s)| json!({"program": a, "seconds": s})).collect();
                Ok(json!({"day": d.key(), "total": self.st.screen.total(d), "programs": v}))
            }
            _ => Err("not yet".into()),
        }
    }
    fn timer_now(&self) -> Value {
        self.st.timer.as_ref().map_or(Value::Null, |t| {
            let secs = t.left().as_secs_f64();
            if t.counts_up() {
                return json!({"stopwatch": true, "passed": secs as i64, "paused": t.paused.is_some()});
            }
            json!({"total": t.total, "left": secs.ceil() as i64, "paused": t.paused.is_some(), "focus": t.focus})
        })
    }
}

#[cfg(test)]
mod tests {
    /// Reads this very file, so that nothing on the list is left without an answer.
    #[test]
    fn every_method_is_there() {
        let code = include_str!("api.rs");
        let missing: Vec<_> = smooth_core::api::METHODS.iter().filter(|m| !code.contains(&format!("\"{}\" ", m.name))).map(|m| m.name).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
