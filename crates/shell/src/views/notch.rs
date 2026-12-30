//! What the island at the top of the screen looks like. Each activity is one line with a picture, a name and a
//! quieter line below it; opened, it is a small card. Which of them are shown is decided in `core/notch.rs`, when and on
//! which screen in `shell/notch.rs`.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use super::bar::{doing, percent, spaced, speed, volume_glyph};
use super::downloads::state_name;
use crate::notch::{Do, Face, Sample, Tab, Try};
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Bitmap, TextStyle};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::date::{countdown, minutes, Date};
use smooth_core::i18n::{capital, long_date, month, span, tr, weekday_short};
use smooth_core::notch::{self as core, Activity, Look, Now, Small, HIGH, IN_PILL, LITTLE};
use smooth_core::{rect, Rect};
use smooth_platform::calls::Ringing;
use smooth_platform::loads::{Download, State as Doing, Sum};
use smooth_platform::media::{Cmd, Track};
use smooth_platform::notify::Note;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The buttons of a call, as on every telephone.
const ANSWER: Color = rgb(0x30d158);
const DECLINE: Color = rgb(0xff453a);
const PHONE: char = '\u{E717}';

/// At the ends of the pill, and between a picture and its text.
const END: f32 = 10.0;
const NEXT: f32 = 9.0;
const PIC: f32 = 25.0;
const SIGN: f32 = 24.0;
const NAME: f32 = 12.5;
const LINE: f32 = 11.0;
/// On both sides of the line between two.
const APART: f32 = 11.0;
/// The same without text: at the ends, between a picture and its sign, on both sides of the line, and how large a picture is.
const TIP: f32 = 8.0;
const CLOSE: f32 = 7.0;
const SPLIT: f32 = 9.0;
const DOT: f32 = 22.0;
/// The arrow that opens it.
const ARROW: f32 = 11.0;
/// Of a card.
const PAD: f32 = 12.0;
const HEAD: f32 = 24.0;
const WIDE: f32 = 560.0;
const CARD: f32 = 344.0;
const DAY: f32 = 104.0;
/// the row for how loud the song is, and how much wider its card is with it.
const LOUD: f32 = 26.0;
/// How many of a kind a card lists.
const ROWS: usize = 3;
const ROW: f32 = 44.0;

/// The colours in it: black, whatever the theme is, or those of the other glass.
pub fn palette(st: &State) -> Palette {
    // A contrast theme is there to be seen everywhere.
    if st.cfg.notch.look == Look::Glass || st.contrast.is_some() {
        return st.pal;
    }
    // On a light theme the accent is darker than can be seen on black.
    let accent = smooth_core::color::readable(st.pal.accent);
    let black = Color::BLACK;
    Palette { tint: (black, black), solid: black, rim: (Color::WHITE.alpha(0.0), Color::WHITE.alpha(0.0)), card: Color::WHITE.alpha(0.09), ..Palette::new(true, accent, st.cfg.look.tint) }
}

// What there is to show. While somebody tries it out, the sample stands in for all of it.

pub fn track(st: &State) -> Option<&Track> {
    st.notch.sample.as_ref().map_or(st.track.as_ref(), |s| s.track.as_ref())
}
fn cover(st: &State) -> Option<(&Rc<Bitmap>, Option<Color>)> {
    match &st.notch.sample {
        Some(s) => s.cover.as_ref().map(|c| (&c.0, c.1)),
        None => st.cover.as_ref().map(|c| (&c.1, c.2)),
    }
}
fn tune(st: &State, c: &Palette) -> Color {
    cover(st).and_then(|k| k.1).filter(|_| st.cfg.look.album_colour).unwrap_or(c.accent)
}
pub fn downloads(st: &State) -> &[Download] {
    st.notch.sample.as_ref().map_or(&st.downloads, |s| &s.downloads)
}
/// What says something on the bar belongs to one of the activities.
pub fn kind_of(t: &Toast) -> Activity {
    match t.to {
        To::Thread(_) => Activity::Agents,
        To::Open(_) | To::File(_) => Activity::Downloads,
        To::Timer(_) => Activity::Timer,
        To::Event(_) => Activity::Events,
        To::Sender | To::Flash | To::Update => Activity::Messages,
    }
}
pub fn toast(st: &State) -> Option<&Toast> {
    match &st.notch.sample {
        Some(s) => s.toast.as_ref(),
        None => st.toast.as_ref().filter(|t| st.cfg.notch.shows(kind_of(t)) && t.until > Instant::now()),
    }
}
/// The newest message nobody has looked at, and how many there are.
fn message(st: &State) -> Option<(&Note, usize)> {
    if let Some(t) = toast(st).filter(|t| kind_of(t) == Activity::Messages) {
        return Some((&t.note, (st.notch.fresh.len()).max(1)));
    }
    let there = || st.notch.fresh.iter().rev().filter_map(|f| st.notes.iter().find(|n| n.id == f.0));
    Some((there().next()?, there().count()))
}
fn code(st: &State) -> Option<&Code> {
    st.code.as_ref().filter(|c| st.notch.sample.is_none() && c.until > Instant::now())
}
fn waiting(st: &State) -> Vec<&smooth_core::agents::Agent> {
    st.agents.iter().flatten().filter(|a| a.phase.waits()).collect()
}
/// When it starts, what it is, and where one takes part.
pub fn next_event(st: &State) -> Option<(i64, &str, Option<&str>)> {
    let events = st.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str(), e.link.as_deref()));
    let own = st.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str(), None));
    events.chain(own).filter(|e| (st.now - 300..=st.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
}
fn minutes_to(st: &State, start: i64) -> i64 {
    (start - st.now + 59).div_euclid(60).max(0)
}

/// All that goes on now and is wanted.
pub fn running(st: &State, now: Instant) -> Vec<Now> {
    if let Some(s) = &st.notch.sample {
        let mut v = vec![];
        s.track.iter().for_each(|_| v.push(Now::new(Activity::Music)));
        (!s.downloads.is_empty()).then(|| v.push(Now::new(Activity::Downloads)));
        return v;
    }
    let mut v = vec![];
    let mut put = |a: Activity, on: bool, soon: bool| {
        if on && st.cfg.notch.shows(a) {
            v.push(Now { what: a, soon });
        }
    };
    let within = |at: Option<Instant>, a: Activity| at.is_some_and(|t| now < t + Duration::from_secs(core::stays_for(a)));
    put(Activity::Voice, st.voice.is_some(), false);
    put(Activity::Timer, st.timer.is_some(), false);
    put(Activity::Agents, !waiting(st).is_empty(), false);
    put(Activity::Camera, !st.in_use.camera.is_empty(), false);
    put(Activity::Downloads, !st.downloads.is_empty(), false);
    put(Activity::Music, st.track.as_ref().is_some_and(|t| t.playing || within(st.notch.paused, Activity::Music)), false);
    let event = next_event(st);
    put(Activity::Events, event.is_some(), event.is_some_and(|e| minutes_to(st, e.0) <= core::SOON));
    // A code is only good for a moment.
    put(Activity::Messages, code(st).is_some() || message(st).is_some(), code(st).is_some());
    put(Activity::Charging, st.battery.is_some_and(|b| !b.plugged && b.percent <= core::LOW) && within(st.notch.empty, Activity::Charging), false);
    v
}
/// The same, each by a name that changes when it is news: another song, another download.
pub fn known(st: &State, now: Instant) -> Vec<core::Fact> {
    let mut out = vec![];
    for n in running(st, now) {
        let mut put = |what: String| out.push((n.what, what));
        match n.what {
            Activity::Calls | Activity::Volume => {}
            Activity::Voice => put(st.voice.as_ref().map_or(String::new(), |v| v.name.into())),
            Activity::Timer => put(st.timer.as_ref().map_or(String::new(), |t| format!("{} {}", t.total, t.focus))),
            Activity::Agents => waiting(st).into_iter().for_each(|a| put(format!("{} {:?}", a.id, a.phase))),
            Activity::Camera => st.in_use.camera.iter().for_each(|c| put(c.clone())),
            Activity::Downloads => downloads(st).iter().for_each(|d| put(d.key.clone())),
            // One that has been stopped is none.
            Activity::Music => track(st).filter(|t| t.playing).into_iter().for_each(|t| put(format!("{} {}", t.title, t.artist))),
            Activity::Events => next_event(st).into_iter().for_each(|e| put(format!("{} {} {}", e.0, e.1, n.soon))),
            Activity::Messages => code(st).into_iter().for_each(|c| put(c.digits.clone())),
            // These are said when they happen, as messages are, and that is long enough.
            Activity::Charging => {}
        }
    }
    out
}
/// What it says for a moment.
pub fn moment(st: &State, now: Instant) -> Option<Activity> {
    let shows = |a: &Activity| st.cfg.notch.shows(*a);
    if st.notch.sample.is_none() && st.volume_until.is_some_and(|t| t > now) && shows(&Activity::Volume) {
        return Some(Activity::Volume);
    }
    if let Some(t) = toast(st) {
        return Some(kind_of(t));
    }
    st.notch.says.as_ref().filter(|s| s.1 > now).map(|s| s.0.activity()).filter(shows)
}

// One line of the pill.

enum Pic<'a> {
    Cover,
    App(String),
    Glyph(char, Color),
    Ring(char, f32, Color),
    Sender(&'a Note),
}
enum Sign {
    None,
    Wave(bool),
    Ring(u8, Color),
    Glyph(char, Color),
    /// So many of them.
    Count(usize),
    /// Of a call.
    Voice(Mic),
    Close(Act),
}
struct Item<'a> {
    what: Activity,
    pic: Pic<'a>,
    name: String,
    line: String,
    /// What is worth its room without the text, too.
    word: Option<String>,
    /// Of the second line, if it is not a quiet one.
    tone: Option<Color>,
    sign: Sign,
    join: Option<String>,
    act: Act,
}

/// The first, and how many more there are.
fn and_more(n: usize) -> String {
    if n > 1 {
        format!(" +{}", n - 1)
    } else {
        String::new()
    }
}
fn level_tone(c: &Palette, p: u8, charging: bool) -> Color {
    match p {
        _ if charging => c.good,
        p if p <= core::LOW => c.bad,
        p if p <= 30 => c.warn,
        _ => c.good,
    }
}
fn elapsed(since: Instant) -> String {
    countdown(since.elapsed().as_secs() as i64)
}
fn download_line(st: &State, d: &Download) -> String {
    let state = || if d.state == Doing::Running && d.speed > 0.0 { speed(&st.cfg.bar, d.speed) } else { state_name(d.state).to_string() };
    match (d.share(), d.left()) {
        (Some(v), Some(s)) => format!("{} · {}", percent(v), tr("{} left").replace("{}", &span(s))),
        (Some(v), None) => format!("{} · {}", percent(v), state()),
        (None, _) => format!("{} · {}", bytes(d.done), state()),
    }
}

/// `says`: it is being said, not only there.
fn item<'a>(st: &'a State, c: &Palette, a: Activity, says: bool) -> Option<Item<'a>> {
    let open = Act::Notch(Do::Open(Tab::One(a)));
    let of = |pic, name: String, line: String| Item { what: a, pic, name, line, word: None, tone: None, sign: Sign::None, join: None, act: open.clone() };
    Some(match a {
        Activity::Calls | Activity::Volume => return None,
        Activity::Voice => {
            let v = st.voice.as_ref()?;
            Item { sign: Sign::Voice(st.voice_state()), tone: Some(c.good), ..of(Pic::App(v.exe.clone()), v.name.into(), elapsed(v.since)) }
        }
        Activity::Timer => {
            // It is over: only the word about it is left.
            if let Some(t) = toast(st).filter(|t| kind_of(t) == a && (says || st.timer.is_none())) {
                return Some(Item { act: leads_to(t), ..of(Pic::Ring(g::CHECK, 1.0, c.good), t.note.title.clone(), t.note.body.clone()) });
            }
            let t = st.timer.as_ref()?;
            let (time, full) = t.shown();
            let what = if t.paused.is_some() {
                tr("Paused")
            } else if t.focus {
                tr("Focus")
            } else {
                tr("Timer")
            };
            Item { word: Some(time.clone()), ..of(Pic::Ring(if t.focus { g::FOCUS } else { g::TIMER }, full, c.accent), time, what.into()) }
        }
        Activity::Agents => {
            let all = waiting(st);
            // Finished or stopped: only the word about it is left.
            if let (true, Some(t)) = (says || all.is_empty(), toast(st).filter(|t| kind_of(t) == a)) {
                return Some(Item { tone: all.first().map(|_| c.warn), act: leads_to(t), ..of(agent_pic(st, c), t.note.title.clone(), t.note.body.clone()) });
            }
            let first = all.first()?;
            // Next to another there is only room for that much.
            let line = if st.notch.places.pill.len() < 2 || says { doing(first.phase) } else { tr("Needs you") };
            let sign = if all.len() > 1 { Sign::Count(all.len()) } else { Sign::None };
            Item { sign, tone: Some(c.warn), ..of(agent_pic(st, c), first.title.clone(), line.into()) }
        }
        Activity::Camera => {
            let who = st.in_use.camera.first()?;
            of(Pic::Glyph(g::CAMERA, c.good), tr("Camera in use").into(), format!("{}{}", st.app_name(who), and_more(st.in_use.camera.len())))
        }
        Activity::Downloads => {
            if let Some(t) = toast(st).filter(|t| says && kind_of(t) == a) {
                return Some(Item { act: leads_to(t), ..of(Pic::Ring(g::CHECK, 1.0, c.good), t.note.title.clone(), t.note.body.clone()) });
            }
            let all = downloads(st);
            let first = all.first()?;
            if all.len() > 1 {
                let s = Sum::of(all);
                let line = s.share().map_or(String::new(), |v| format!("{} · ", percent(v))) + &speed(&st.cfg.bar, s.speed);
                return Some(of(Pic::Ring(g::DOWNLOAD, s.share().unwrap_or(0.0), c.accent), super::downloads::several(all.len()), line));
            }
            of(Pic::Ring(g::DOWNLOAD, first.share().unwrap_or(0.0), c.accent), first.name.clone(), download_line(st, first))
        }
        Activity::Music => {
            let t = track(st)?;
            let artist = if t.artist.is_empty() { st.app_name(&t.app) } else { t.artist.clone() };
            Item { sign: Sign::Wave(t.playing), ..of(Pic::Cover, t.title.clone(), artist) }
        }
        Activity::Events => {
            if let Some(t) = toast(st).filter(|t| says && kind_of(t) == a) {
                let join = match &t.to {
                    To::Event(link) => link.clone(),
                    _ => None,
                };
                return Some(Item { join, act: Act::Notch(Do::Open(Tab::Day)), ..of(Pic::Glyph(g::CALENDAR, c.accent), t.note.title.clone(), t.note.body.clone()) });
            }
            let (start, title, link) = next_event(st)?;
            let left = minutes_to(st, start);
            let time = format!("{left} {}", tr("min"));
            let when = if left > 0 { tr("in {}").replace("{}", &time) } else { tr("now").to_string() };
            let word = Some(if left > 0 { time } else { when.clone() });
            let join = link.filter(|_| left <= core::SOON).map(str::to_string);
            Item { join, word, act: Act::Notch(Do::Open(Tab::Day)), ..of(Pic::Glyph(g::CALENDAR, c.accent), title.into(), when) }
        }
        Activity::Messages => {
            if let Some(k) = code(st).filter(|_| toast(st).is_none()) {
                let (line, sign) = if k.copied { (tr("Copied").into(), Sign::Glyph(g::CHECK, c.good)) } else { (tr("Code from {}").replace("{}", &k.from), Sign::Glyph(g::COPY, c.dim)) };
                return Some(Item { sign, act: Act::CopyCode, ..of(Pic::Glyph(g::KEY, c.dim), spaced(&k.digits), line) });
            }
            let (n, many) = message(st)?;
            let body = n.body.replace('\n', " ");
            let (name, line) = match (n.title.is_empty(), body.is_empty()) {
                (true, _) => (n.app.clone(), body),
                (_, true) => (n.title.clone(), n.app.clone()),
                _ => (n.title.clone(), body),
            };
            let sign = match many {
                _ if says => Sign::Close(Act::NoteDismiss(n.id)),
                0 | 1 => Sign::None,
                n => Sign::Count(n),
            };
            let to = toast(st).filter(|_| says).map_or(open.clone(), leads_to);
            Item { sign, act: to, ..of(Pic::Sender(n), name, line) }
        }
        Activity::Charging => {
            let b = st.battery?;
            let (glyph, name) = if b.plugged { (g::BOLT, tr("Charging")) } else { (g::BATTERY[1], tr("Battery low")) };
            let line = b.minutes.filter(|_| !b.plugged).map_or_else(|| tr("Plugged in").to_string(), |m| tr("{} left").replace("{}", &span(m as i64 * 60)));
            let tone = level_tone(c, b.percent, b.plugged);
            Item {
                sign: Sign::Ring(b.percent, tone),
                ..of(
                    Pic::Glyph(glyph, tone),
                    if b.plugged && b.percent >= 100 { tr("Fully charged") } else { name }.into(),
                    if b.plugged || b.minutes.is_some() { line } else { tr("Plug it in soon").into() },
                )
            }
        }
    })
}
fn agent_pic<'a>(st: &State, c: &Palette) -> Pic<'a> {
    st.t3().map_or(Pic::Glyph(g::CODE, c.dim), |a| Pic::App(a.id.clone()))
}
fn leads_to(t: &Toast) -> Act {
    super::note::whole(t).1
}

/// Numbers that change must not make it twitch.
fn steady(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_digit() { '8' } else { c }).collect()
}
fn text_width(sh: &Shared, i: &Item, most: f32) -> f32 {
    let w = |s: &str, size, weight| sh.measure(&steady(s), size, weight, None).0.max(sh.measure(s, size, weight, None).0);
    (w(&i.name, NAME, 600).max(w(&i.line, LINE, 400)).ceil() + 2.0).min(most)
}
fn join_width(sh: &Shared) -> f32 {
    sh.measure(tr("Join"), 11.5, 600, None).0.ceil() + 24.0
}
fn width(sh: &Shared, i: &Item, most: f32) -> f32 {
    let sign = if matches!(i.sign, Sign::None) { 0.0 } else { NEXT + SIGN };
    PIC + NEXT + text_width(sh, i, most) + sign + if i.join.is_some() { NEXT + join_width(sh) } else { 0.0 }
}
/// How wide a text may get: alone, next to another, and when something is said.
fn most(items: usize, says: bool) -> f32 {
    match (says, items) {
        (true, _) => 260.0,
        (_, 1) => 170.0,
        _ => 112.0,
    }
}
fn in_pill<'a>(st: &'a State, c: &Palette) -> Vec<Item<'a>> {
    st.notch.places.pill.iter().take(IN_PILL).filter_map(|a| item(st, c, *a, false)).collect()
}
fn pill_width(sh: &Shared, items: &[Item], says: bool) -> f32 {
    let most = most(items.len(), says);
    let all: f32 = items.iter().map(|i| width(sh, i, most)).sum();
    // A last sign that is round sits closer to the end than text does.
    let end = match items.last().map(|i| &i.sign) {
        Some(Sign::None) if items.last().is_some_and(|i| i.join.is_none()) => 5.0,
        _ => 0.0,
    };
    all + items.len().saturating_sub(1) as f32 * (APART * 2.0 + 1.0) + END * 2.0 + end
}

// The pill without text.

/// What is left of an activity then.
enum Mark<'a> {
    Pic,
    /// A picture in a ring.
    Level(u8, Color),
    Wave,
    Pause,
    Mic(Mic),
    Word(&'a str),
}
/// `alone`: nothing else is in the pill, so it also says which program it is.
fn marks<'a>(i: &'a Item, alone: bool) -> Vec<Mark<'a>> {
    let mut v = match (&i.sign, i.what) {
        (Sign::Voice(mic), _) if alone => vec![Mark::Pic, Mark::Mic(*mic)],
        (Sign::Voice(mic), _) => vec![Mark::Mic(*mic)],
        (Sign::Wave(on), _) => vec![Mark::Pic, if *on { Mark::Wave } else { Mark::Pause }],
        (Sign::Ring(p, col), _) => vec![Mark::Level(*p, *col)],
        _ => vec![Mark::Pic],
    };
    v.extend(i.word.as_deref().map(Mark::Word));
    v
}
fn mark_width(sh: &Shared, i: &Item, m: &Mark) -> f32 {
    match m {
        Mark::Pic if matches!(i.pic, Pic::Glyph(..)) => 18.0,
        Mark::Pic | Mark::Level(..) => DOT,
        // Five bars, with gaps that are all the same.
        Mark::Wave => 20.0,
        Mark::Pause => 11.0,
        Mark::Mic(_) => 19.0,
        Mark::Word(s) => sh.measure(&steady(s), NAME, 600, None).0.max(sh.measure(s, NAME, 600, None).0).ceil() + 1.0,
    }
}
fn icon_width(sh: &Shared, i: &Item, alone: bool) -> f32 {
    let all = marks(i, alone);
    all.iter().map(|m| mark_width(sh, i, m)).sum::<f32>() + (all.len() - 1) as f32 * CLOSE
}
/// What has no place in the pill nor beside it, for the arrow.
fn hidden(st: &State) -> Option<Tab> {
    let first = st.notch.places.waiting.iter().find(|a| a.opens())?;
    Some(if *first == Activity::Events { Tab::Day } else { Tab::One(*first) })
}
/// Text and round signs need more room at the end than a picture does.
fn tip(m: Option<Mark>) -> f32 {
    match m {
        Some(Mark::Word(_)) => TIP + 4.0,
        Some(Mark::Pause | Mark::Wave) => TIP + 3.0,
        Some(Mark::Mic(_)) => TIP + 1.0,
        _ => TIP,
    }
}
fn icons_width(st: &State, sh: &Shared, items: &[Item]) -> f32 {
    let alone = items.len() == 1;
    let all: f32 = items.iter().map(|i| icon_width(sh, i, alone)).sum();
    let ends = items.first().map_or(0.0, |i| tip(marks(i, alone).into_iter().next()))
        + if hidden(st).is_some() { SPLIT * 2.0 + 1.0 + ARROW + TIP + 3.0 } else { items.last().map_or(0.0, |i| tip(marks(i, alone).into_iter().last())) };
    all + items.len().saturating_sub(1) as f32 * (SPLIT * 2.0 + 1.0) + ends
}
fn split(ui: &Ui, x: &mut f32) {
    let h = ui.p.area().h;
    ui.p.fill(rect(*x + SPLIT, h / 2.0 - 8.0, 1.0, 16.0), 0.0, ui.c.text.alpha(0.2));
    *x += SPLIT * 2.0 + 1.0;
}
fn icons(ui: &mut Ui, items: &[Item]) {
    let (st, c, h) = (ui.st, ui.c, ui.p.area().h);
    let sh = ui.p.shared();
    let alone = items.len() == 1;
    let mut x = items.first().map_or(TIP, |i| tip(marks(i, alone).into_iter().next()));
    for (n, i) in items.iter().enumerate() {
        if n > 0 {
            split(ui, &mut x);
        }
        let whole = rect(x, 0.0, icon_width(sh, i, alone), h);
        // Nobody can read it, so it says all of it to those who listen.
        let s = ui.spot(whole.inset(-5.0, 3.0), &format!("{}: {}", name(i.what), i.name), 11.0, i.act.clone());
        s.detail = match &i.sign {
            // How long a call lasts would be old by then: it is not painted again for that.
            Sign::Voice(mic) => mic.off().unwrap_or_default().into(),
            _ => i.line.clone(),
        };
        s.alt = Act::Open(What::Settings(Page::Notch));
        for m in marks(i, alone) {
            let w = mark_width(sh, i, &m);
            let r = rect(x, 0.0, w, h).center(w, DOT);
            match m {
                Mark::Pic => {
                    match (&i.pic, cover(st)) {
                        (Pic::Cover, Some((b, _))) => ui.p.image(b, r, 6.0, 1.0),
                        (Pic::Glyph(gl, col), _) => ui.p.icon(*gl, r, 16.0, *col),
                        _ => picture(ui, &i.pic, r),
                    }
                    if i.what == Activity::Agents {
                        ui.p.circle(r.right() - 1.0, r.y + 4.0, 3.5, c.warn);
                    }
                }
                Mark::Level(p, col) => {
                    ui.p.ring(r.cx(), r.cy(), DOT / 2.0 - 1.2, 2.4, p as f32 / 100.0, col, col.alpha(0.22));
                    if let Pic::Glyph(gl, tone) = &i.pic {
                        ui.p.icon(*gl, r, 10.5, *tone);
                    }
                }
                Mark::Wave if st.look.animations => {
                    ui.out.wave = Some((r.center(20.0, 14.0), tune(st, &c)));
                    ui.out.dance = true;
                }
                Mark::Wave => still(ui, r.center(20.0, 14.0), tune(st, &c)),
                Mark::Pause => ui.p.icon(g::PAUSE, r, 11.0, c.dim),
                Mark::Mic(mic) => super::bar::voice_dot(ui, r, mic),
                Mark::Word(s) => ui.center(s, rect(x, -0.5, w, h), NAME, 600, c.text),
            }
            x += w + CLOSE;
        }
        x -= CLOSE;
    }
    if let Some(tab) = hidden(st) {
        split(ui, &mut x);
        let r = rect(x, 0.0, ARROW, h);
        ui.p.icon(g::DOWN, r.offset(0.0, 0.5), 9.5, c.dim);
        let more: Vec<&str> = st.notch.places.waiting.iter().map(|a| name(*a)).collect();
        let s = ui.spot(r.inset(-6.0, 3.0), tr("More"), 11.0, Act::Notch(Do::Open(tab)));
        s.detail = more.join(", ");
        s.alt = Act::Open(What::Settings(Page::Notch));
    }
}
/// The form the pill has now: with names while there is something new, if it has none otherwise.
pub fn pill(st: &State, now: Instant) -> Face {
    if st.cfg.notch.small == Small::Text || st.notch.told.is_some_and(|t| t > now) {
        Face::Pill
    } else {
        Face::Icons
    }
}
/// How high the bubbles beside this are.
pub fn beside(st: &State, f: &Face) -> f32 {
    match f {
        Face::Pill | Face::Moment => HIGH,
        _ => st.cfg.notch.small.high(),
    }
}

pub fn size(st: &State, sh: &Shared, f: &Face) -> (f32, f32) {
    let c = palette(st);
    match f {
        Face::Rest => (sh.measure(&steady(&st.clock(minutes(st.now))), NAME, 600, None).0.ceil() + 34.0, 26.0),
        Face::Bubble(_) => (HIGH, HIGH),
        Face::Icons => (icons_width(st, sh, &in_pill(st, &c)).ceil(), LITTLE),
        Face::Ringing => (340.0, 72.0),
        Face::Pill => (pill_width(sh, &in_pill(st, &c), false).ceil(), HIGH),
        Face::Moment => match moment(st, Instant::now()) {
            Some(Activity::Volume) => (236.0, HIGH),
            Some(a) => item(st, &c, a, true).map_or((120.0, HIGH), |i| (pill_width(sh, &[i], true).ceil(), if a == Activity::Messages { 46.0 } else { HIGH })),
            None => (120.0, HIGH),
        },
        Face::Grown => (CARD, letter_height(st, sh)),
        Face::Open(tab) => {
            let w = match tab {
                Tab::One(Activity::Music) if track(st).is_some() => WIDE + LOUD,
                Tab::Day | Tab::One(Activity::Music | Activity::Events) => WIDE,
                _ => CARD,
            };
            let head = if has_head(st, *tab) { HEAD + 8.0 } else { 2.0 };
            (w, PAD * 2.0 + head + inside(st, sh, *tab))
        }
    }
}
/// Of its lower corners.
pub fn radius(f: &Face) -> f32 {
    match f {
        Face::Rest => 12.0,
        Face::Pill | Face::Icons | Face::Bubble(_) => core::ROUND,
        Face::Moment => core::ROUND + 2.0,
        Face::Ringing => 24.0,
        Face::Grown | Face::Open(_) => 28.0,
    }
}
/// The row with the small tabs is not worth its room for one of them.
fn has_head(st: &State, tab: Tab) -> bool {
    matches!(tab, Tab::Day | Tab::One(Activity::Music | Activity::Events)) || st.notch.places.tabs(tab.activity()).len() > 1
}
/// How high the card is without that row.
fn inside(st: &State, sh: &Shared, tab: Tab) -> f32 {
    let list = |n: usize| n.clamp(1, ROWS) as f32 * ROW;
    match tab {
        Tab::One(Activity::Music) if track(st).is_some() => DAY + LOUD,
        Tab::Day | Tab::One(Activity::Music | Activity::Events) => DAY,
        Tab::One(a) => match a {
            Activity::Voice => 40.0 + 10.0 + 14.0 + 10.0 + 32.0,
            Activity::Timer => 56.0,
            Activity::Downloads if downloads(st).len() < 2 => 40.0 + 10.0 + 24.0 + 8.0 + 32.0,
            Activity::Downloads => list(downloads(st).len()),
            Activity::Agents => list(waiting(st).len()),
            Activity::Camera => list(st.in_use.camera.len()),
            Activity::Messages => letter_height(st, sh) - PAD * 2.0,
            _ => 56.0,
        },
    }
}

pub fn title(st: &State, f: &Face) -> String {
    let what = match f {
        Face::Rest | Face::Pill | Face::Icons => None,
        Face::Bubble(a) => Some(*a),
        Face::Open(t) => t.activity(),
        Face::Ringing => Some(Activity::Calls),
        Face::Moment | Face::Grown => moment(st, Instant::now()),
    };
    what.map_or(tr("Motion island"), name).to_string()
}
pub fn name(a: Activity) -> &'static str {
    match a {
        Activity::Calls => tr("Incoming calls"),
        Activity::Voice => tr("Voice chat"),
        Activity::Timer => tr("Timer and focus"),
        Activity::Agents => tr("AI agents"),
        Activity::Camera => tr("Camera in use"),
        Activity::Downloads => tr("Downloads"),
        Activity::Music => tr("Music"),
        Activity::Events => tr("Next appointment"),
        Activity::Messages => tr("Notifications"),
        Activity::Charging => tr("Battery"),
        Activity::Volume => tr("Volume"),
    }
}
fn glyph(a: Activity) -> char {
    match a {
        Activity::Calls => PHONE,
        Activity::Voice => g::MIC,
        Activity::Timer => g::TIMER,
        Activity::Agents => g::CODE,
        Activity::Camera => g::CAMERA,
        Activity::Downloads => g::DOWNLOAD,
        Activity::Music => '\u{EC4F}',
        Activity::Events => g::CALENDAR,
        Activity::Messages => g::BELL,
        Activity::Charging => g::BATTERY[6],
        Activity::Volume => g::VOLUME[3],
    }
}

// Painting.

fn picture(ui: &mut Ui, p: &Pic, r: Rect) {
    let c = ui.c;
    match p {
        Pic::Cover => match cover(ui.st) {
            Some((b, _)) => ui.p.image(b, r, r.h * 0.26, 1.0),
            None => {
                ui.p.fill(r, r.h * 0.26, tune(ui.st, &c).alpha(0.28));
                ui.p.icon(glyph(Activity::Music), r, r.h * 0.5, tune(ui.st, &c));
            }
        },
        Pic::App(id) => ui.picture(&IconRef::App(id.clone()), r),
        Pic::Glyph(gl, col) => ui.p.icon(*gl, r, r.h * 0.66, *col),
        Pic::Ring(gl, v, col) => {
            let q = r.h / 2.0;
            ui.p.ring(r.cx(), r.cy(), q - 1.4, 2.6, *v, *col, col.alpha(0.22));
            ui.p.icon(*gl, r, r.h * 0.42, c.text);
        }
        Pic::Sender(n) => ui.sender(n, r),
    }
}
/// A number in a ring, as large as the place is.
fn gauge(ui: &Ui, r: Rect, p: u8, col: Color) {
    let q = r.h.min(r.w) / 2.0;
    let line = (q * 0.19).max(2.2);
    ui.p.ring(r.cx(), r.cy(), q - line / 2.0, line, p as f32 / 100.0, col, col.alpha(0.2));
    let size = (q * 0.78).min(15.0);
    ui.center(&p.to_string(), r.inset(-4.0, 0.0), if p > 99 { size * 0.84 } else { size }, 600, ui.c.text);
}
/// Bars of music that stands still.
fn still(ui: &Ui, r: Rect, col: Color) {
    let step = r.w / 5.0;
    for n in 0..5 {
        ui.p.circle(r.x + step * (n as f32 + 0.5), r.cy(), step * 0.31, col);
    }
}

fn one(ui: &mut Ui, i: &Item, x: f32, w: f32, h: f32) {
    let c = ui.c;
    let mut a = rect(x, 0.0, w, h);
    let s = ui.spot(a.inset(-6.0, 3.0), &i.name, 12.0, i.act.clone());
    s.detail = i.line.clone();
    s.alt = Act::Open(What::Settings(Page::Notch));
    let pic = a.cut_left(PIC);
    let size = if h > HIGH { 30.0 } else { PIC };
    let shift = (size - PIC).max(0.0);
    let r = pic.center(size, size).offset(shift / 2.0, 0.0);
    picture(
        ui,
        &i.pic,
        match i.pic {
            // Icons have a rim of their own.
            Pic::App(_) => r.inset(-1.0, -1.0),
            Pic::Cover => r.inset(0.5, 0.5),
            _ => r,
        },
    );
    a.cut_left(NEXT + shift);
    match &i.sign {
        Sign::None => {}
        sign => {
            let r = a.cut_right(SIGN).center(SIGN, SIGN);
            a.cut_right(NEXT);
            match sign {
                Sign::Wave(true) if ui.st.look.animations => {
                    ui.out.wave = Some((r.center(23.0, 16.0), tune(ui.st, &c)));
                    ui.out.dance = true;
                }
                Sign::Wave(_) => still(ui, r.center(23.0, 16.0), tune(ui.st, &c)),
                Sign::Ring(p, col) => gauge(ui, r, *p, *col),
                Sign::Glyph(gl, col) => ui.p.icon(*gl, r, 14.0, *col),
                Sign::Voice(mic) => super::bar::voice_dot(ui, r, *mic),
                Sign::Count(n) => {
                    ui.p.fill(r.center(SIGN, 18.0), 9.0, c.track);
                    ui.center(&n.to_string(), r, 11.0, 600, c.text);
                }
                Sign::Close(act) => {
                    ui.p.icon(g::CLOSE, r, 11.0, c.dim);
                    ui.spot(r, tr("Dismiss"), r.h / 2.0, act.clone());
                }
                Sign::None => {}
            }
        }
    }
    if let Some(url) = &i.join {
        let w = join_width(ui.p.shared());
        let r = a.cut_right(w).center(w, 24.0);
        a.cut_right(NEXT);
        ui.p.fill(r, 12.0, c.accent);
        ui.center(tr("Join"), r, 11.5, 600, c.on_accent);
        ui.spot(r, tr("Join"), 12.0, Act::Join(url.clone())).detail = i.name.clone();
    }
    let t = a.center(a.w, 31.0);
    // As if it were a little higher: letters that go below the line are few.
    let t = rect(t.x, t.y - 0.5, t.w, t.h);
    if i.line.is_empty() {
        ui.text(&i.name, a, NAME, 600, c.text);
    } else {
        ui.text(&i.name, rect(t.x, t.y, t.w, 17.0), NAME, 600, c.text);
        ui.text(&i.line, rect(t.x, t.y + 16.0, t.w, 15.0), LINE, 400, i.tone.unwrap_or(c.dim));
    }
}
fn line_up(ui: &mut Ui, items: &[Item], says: bool) {
    let (c, h) = (ui.c, ui.p.area().h);
    let most = most(items.len(), says);
    let sh = ui.p.shared();
    let mut x = END;
    for (n, i) in items.iter().enumerate() {
        if n > 0 {
            x += APART;
            ui.p.fill(rect(x, h / 2.0 - 10.0, 1.0, 20.0), 0.0, c.line);
            x += 1.0 + APART;
        }
        let w = width(sh, i, most);
        one(ui, i, x, w, h);
        x += w;
    }
}

fn bubble(ui: &mut Ui, a: Activity) {
    let (st, c) = (ui.st, ui.c);
    let r = ui.p.area();
    // It hangs from the edge, so its middle seems to be a little lower.
    let k = if r.h < HIGH { DOT } else { 24.0 };
    let r = r.center(k, k);
    let Some(i) = item(st, &c, a, false) else { return };
    let s = ui.spot(ui.p.area().inset(3.0, 3.0), &format!("{}: {}", name(a), i.name), 13.0, i.act.clone());
    s.detail = i.line.clone();
    s.alt = Act::Open(What::Settings(Page::Notch));
    match (&i.pic, &i.sign) {
        (Pic::Glyph(gl, col), Sign::Ring(p, tone)) => {
            ui.p.ring(r.cx(), r.cy(), k / 2.0 - 1.2, 2.4, *p as f32 / 100.0, *tone, tone.alpha(0.2));
            ui.p.icon(*gl, r, 11.0, *col);
        }
        (Pic::Cover, _) => match cover(st) {
            Some((b, _)) => ui.p.image(b, r, k * 0.29, 1.0),
            None => picture(ui, &i.pic, r),
        },
        (Pic::Glyph(gl, col), _) => ui.p.icon(*gl, r, 15.0, *col),
        _ => picture(ui, &i.pic, r),
    }
}

fn volume(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(13.0, 0.0);
    ui.p.icon(volume_glyph(st), a.cut_left(18.0), 15.0, c.text);
    a.cut_left(11.0);
    let v = if st.sound.muted { 0.0 } else { st.sound.volume };
    ui.right(&percent(v), a.cut_right(38.0), 12.5, 600, c.text);
    a.cut_right(11.0);
    let b = a.center(a.w, 5.0);
    ui.p.fill(b, 2.5, c.track);
    if v > 0.0 {
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(5.0), b.h), 2.5, c.accent);
    }
}

pub fn draw(ui: &mut Ui, f: &Face) {
    let (st, c) = (ui.st, ui.c);
    match f {
        Face::Rest => {
            let a = ui.p.area();
            ui.center(&st.clock(minutes(st.now)), rect(a.x, a.y - 1.0, a.w, a.h), NAME, 600, c.text);
            ui.spot(a, tr("Motion island"), 10.0, Act::Notch(Do::Open(Tab::Day))).alt = Act::Open(What::Settings(Page::Notch));
        }
        Face::Pill => {
            let items = in_pill(st, &c);
            line_up(ui, &items, false)
        }
        Face::Icons => {
            let items = in_pill(st, &c);
            icons(ui, &items)
        }
        Face::Bubble(a) => bubble(ui, *a),
        Face::Moment => match moment(st, Instant::now()) {
            Some(Activity::Volume) => volume(ui),
            Some(a) => {
                if let Some(i) = item(st, &c, a, true) {
                    line_up(ui, &[i], true);
                }
            }
            None => {}
        },
        Face::Grown => {
            let a = ui.p.area().inset(PAD + 2.0, PAD);
            letter(ui, a)
        }
        Face::Ringing => ringing(ui),
        Face::Open(tab) => card(ui, *tab),
    }
}

/// Somebody calls.
fn ringing(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(r) = st.notch.ringing() else { return };
    let mut a = ui.p.area().inset(14.0, 0.0);
    let face = a.cut_left(46.0).center(46.0, 46.0);
    match &r.face {
        Some(b) => ui.p.image(b, face, 23.0, 1.0),
        None => {
            ui.p.fill(face, 23.0, c.track);
            let l: String = r.call.name.chars().next().unwrap_or('?').to_uppercase().collect();
            ui.center(&l, face, 20.0, 600, c.text);
        }
    }
    if !r.call.source.is_empty() {
        ui.picture(&IconRef::App(r.call.source.clone()), rect(face.right() - 17.0, face.bottom() - 17.0, 19.0, 19.0));
    }
    a.cut_left(12.0);
    // The same receiver, put down.
    let mut key = |ui: &mut Ui, col: Color, (gl, turned): (char, f32), label: &str, act: Act| {
        let b = a.cut_right(42.0).center(42.0, 42.0);
        a.cut_right(10.0);
        ui.p.circle(b.cx(), b.cy(), 21.0, col);
        ui.p.icon_turned(gl, b, 18.0, if col == c.track { c.text } else { Color::WHITE }, turned);
        ui.spot(b, label, 21.0, act).detail = r.call.name.clone();
    };
    let (id, app) = (r.call.id, &r.call.app);
    let green = if r.call.answer { tr("Answer").to_string() } else { tr("Open {}").replace("{}", app) };
    key(ui, ANSWER, (PHONE, 0.0), &green, Act::Notch(Do::Answer(id)));
    // Without a way to say no, it only goes away here, and the cross says so.
    if r.call.decline {
        key(ui, DECLINE, (PHONE, 135.0), tr("Decline"), Act::Notch(Do::Decline(id)));
    } else {
        key(ui, c.track, (g::CLOSE, 0.0), tr("Hide"), Act::Notch(Do::Decline(id)));
    }
    let t = a.center(a.w, 40.0);
    ui.text(app, rect(t.x, t.y, t.w, 16.0), 11.5, 400, c.dim);
    ui.text(&r.call.name, rect(t.x, t.y + 15.0, t.w, 24.0), 17.0, 600, c.text);
}

/// The row at the top of an open one: what else goes on, and the way to the settings.
fn head(ui: &mut Ui, mut a: Rect, open: Tab) {
    let (st, c) = (ui.st, ui.c);
    let set = a.cut_right(26.0);
    ui.p.icon(g::SETTINGS, set, 13.0, c.dim);
    ui.spot(set, tr("Settings"), 9.0, Act::Open(What::Settings(Page::Notch)));
    let mut tabs: Vec<Tab> = st.notch.places.tabs(open.activity()).into_iter().filter(|t| *t != Activity::Events).map(Tab::One).collect();
    if !tabs.contains(&open) && open != Tab::Day && open != Tab::One(Activity::Events) {
        tabs.insert(0, open);
    }
    tabs.push(Tab::Day);
    for t in tabs {
        let on = t == open || t == Tab::Day && open == Tab::One(Activity::Events);
        let (gl, label) = match t {
            Tab::Day => (g::CALENDAR, tr("Today")),
            Tab::One(a) => (glyph(a), name(a)),
        };
        let w = if on { ui.p.measure(label, 11.5, 600).ceil().min(150.0) + 36.0 } else { 28.0 };
        let r = a.cut_left(w);
        a.cut_left(4.0);
        if on {
            ui.p.fill(r, r.h / 2.0, c.track);
            ui.text(label, rect(r.x + 27.0, r.y, r.w - 34.0, r.h), 11.5, 600, c.text);
        }
        ui.p.icon(gl, rect(r.x + if on { 7.0 } else { 6.0 }, r.y, 16.0, r.h), 12.5, if on { c.text } else { c.dim });
        ui.spot(r, label, r.h / 2.0, Act::Notch(Do::Open(t))).role = Role::Radio(on);
    }
}
fn card(ui: &mut Ui, tab: Tab) {
    let mut a = ui.p.area().inset(PAD, PAD);
    if has_head(ui.st, tab) {
        let r = a.cut_top(HEAD);
        a.cut_top(8.0);
        head(ui, r, tab);
    } else {
        a.cut_top(2.0);
    }
    let a = match tab {
        Tab::Day | Tab::One(Activity::Music | Activity::Events) => a,
        _ => a.inset(4.0, 0.0),
    };
    match tab {
        Tab::Day | Tab::One(Activity::Events) => day(ui, a),
        Tab::One(what) => match what {
            Activity::Music => music(ui, a),
            Activity::Voice => voice(ui, a),
            Activity::Timer => timer(ui, a),
            Activity::Downloads => loads(ui, a),
            Activity::Agents => agents(ui, a),
            Activity::Camera => camera(ui, a),
            Activity::Messages => letter(ui, a),
            Activity::Charging => battery(ui, a),
            _ => {}
        },
    }
}

fn round_key(ui: &mut Ui, r: Rect, gl: char, label: &str, big: bool, act: Act) {
    let c = ui.c;
    if big {
        ui.p.circle(r.cx(), r.cy(), r.h / 2.0, c.text);
        ui.p.icon(gl, r, r.h * 0.42, if c.dark { rgb(0x0a0a0c) } else { Color::WHITE });
    } else {
        ui.p.icon(gl, r, r.h * 0.5, c.text);
    }
    ui.spot(r, label, r.h / 2.0, act);
}

fn music(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = track(st) else { return day(ui, a) };
    let tint = tune(st, &c);
    let r = a.cut_left(328.0 + LOUD);
    a.cut_left(18.0);
    ui.p.fill_gradient(r, 18.0, &[(0.0, tint.alpha(0.34)), (1.0, tint.alpha(0.10))], true);
    let mut q = r.inset(10.0, 10.0);
    let pic = q.cut_left(84.0 + LOUD);
    picture(ui, &Pic::Cover, pic);
    q.cut_left(13.0);
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    let w = 18.0;
    if !t.app.is_empty() {
        ui.picture(&IconRef::App(t.app.clone()), rect(q.right() - w, q.y + 1.0, w, w));
    }
    ui.text(&t.title, rect(q.x, q.y - 1.0, q.w - w - 6.0, 19.0), 14.0, 600, c.text);
    ui.text(artist, rect(q.x, q.y + 17.0, q.w, 16.0), 12.0, 400, c.dim);
    loud(ui, q.cut_bottom(LOUD), &t.app.clone(), tint);
    let mut keys = q.cut_bottom(32.0);
    if t.duration > 0.0 {
        let now = t.now();
        let v = (now / t.duration) as f32;
        let hit = rect(q.x, q.y + 35.0, q.w, 14.0);
        let bar = hit.center(hit.w, 4.0);
        ui.p.fill(bar, 2.0, c.text.alpha(0.18));
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint.mix(c.text, 0.35));
        if t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 4.5, c.text);
            let s = ui.spot(hit, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let time = |s: f64| countdown(s as i64);
        ui.text(&time(now), keys.cut_left(42.0), 10.5, 400, c.dim);
        ui.right(&time(t.duration), keys.cut_right(42.0), 10.5, 400, c.dim);
    }
    let m = keys.center(116.0, 32.0);
    let at = |n: f32| rect(m.x + n * 42.0, m.y, 32.0, 32.0);
    if t.can_prev {
        round_key(ui, at(0.0), g::PREV, tr("Previous"), false, Act::Media(Cmd::Prev));
    }
    let (gl, label) = if t.playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
    round_key(ui, at(1.0), gl, label, true, Act::Media(Cmd::Toggle));
    if t.can_next {
        round_key(ui, at(2.0), g::NEXT, tr("Next"), false, Act::Media(Cmd::Next));
    }
    week(ui, a, 5, 1);
}

/// what the player is allowed to be as loud as. Without a sound of its own to be found it is that of the PC.
fn sound_of<'a>(st: &'a State, app: &str) -> Option<&'a smooth_platform::audio::Session> {
    let mut own = st.sound.sessions.iter().filter(|s| s.is_of(app));
    own.clone().find(|s| s.playing).or_else(|| own.next())
}
/// How loud the player is, with a button to mute it.
fn loud(ui: &mut Ui, a: Rect, app: &str, tint: Color) {
    let (st, c) = (ui.st, ui.c);
    let own = sound_of(st, app);
    let (volume, muted) = own.map_or((st.sound.volume, st.sound.muted), |s| (s.volume, s.muted));
    let (mute, slide) = match own {
        Some(s) => (Act::MuteApp(s.exe.clone(), !s.muted), Slide::App(s.exe.clone())),
        None => (Act::Mute, Slide::Volume),
    };
    let r = rect(a.x, a.bottom() - 22.0, a.w, 22.0);
    let b = rect(r.x - 4.0, r.y, 24.0, 22.0);
    let gl = match (volume * 100.0) as u32 {
        _ if muted => g::MUTE,
        0 => g::VOLUME[0],
        1..=33 => g::VOLUME[1],
        34..=66 => g::VOLUME[2],
        _ => g::VOLUME[3],
    };
    ui.p.icon(gl, b, 13.0, if muted { c.dim } else { c.text });
    ui.spot(b, if muted { tr("Unmute") } else { tr("Mute") }, 8.0, mute).role = Role::Toggle(muted);
    let v = if muted { 0.0 } else { volume.clamp(0.0, 1.0) };
    ui.right(&percent(v), rect(r.right() - 38.0, r.y, 38.0, r.h), 10.5, 400, c.dim);
    let hit = rect(r.x + 26.0, r.y + 3.0, r.w - 26.0 - 42.0, 16.0);
    let bar = hit.center(hit.w, 4.0);
    ui.p.fill(bar, 2.0, c.text.alpha(0.18));
    ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint.mix(c.text, 0.35));
    ui.p.circle(bar.x + bar.w * v, bar.cy(), 4.5, c.text);
    let s = ui.spot(hit, tr("Volume"), 0.0, Act::Slide(slide));
    s.role = Role::Slider;
    s.glow = None;
    s.value = v;
}

/// The month, `days` days around today, and the next appointments.
fn week(ui: &mut Ui, mut a: Rect, days: i64, events: usize) {
    let (st, c) = (ui.st, ui.c);
    let today = st.today();
    let mut top = a.cut_top(48.0);
    let short: String = capital(month(today.m)).chars().take(3).collect();
    let w = ui.p.measure(&short, 21.0, 600).ceil() + 14.0;
    ui.text(&short, top.cut_left(w), 21.0, 600, c.text);
    let first = if days == 7 { today.week_start(st.first_day()) } else { today.add(-(days / 2)) };
    for (n, r) in top.columns(days as usize, 0.0).into_iter().enumerate() {
        let d = first.add(n as i64);
        let on = d == today;
        // Days further away are fainter.
        let far = (d.days() - today.days()).unsigned_abs() as f32 / days as f32;
        let col = if on { c.accent } else { c.dim.alpha(c.dim.a * (1.0 - far * 0.9).max(0.45)) };
        ui.center(weekday_short(d.weekday()).trim_end_matches('.'), rect(r.x, r.y + 4.0, r.w, 14.0), 9.5, 600, if on { c.accent } else { c.faint });
        ui.center(&d.d.to_string(), rect(r.x, r.y + 18.0, r.w, 22.0), if on { 17.0 } else { 13.5 }, 600, col);
        if !st.agenda(d).is_empty() {
            ui.p.circle(r.cx(), r.y + 44.0, 1.6, if on { c.accent } else { c.faint });
        }
    }
    a.cut_top(8.0);
    let day = Date::of(st.now);
    let list: Vec<_> = st.agenda(day).into_iter().filter(|e| e.1.max(e.0) >= st.now - 300).collect();
    let r = |a: &mut Rect| {
        let r = a.cut_top(if events > 1 { 22.0 } else { 44.0 });
        a.cut_top(4.0);
        r
    };
    if list.is_empty() {
        let q = r(&mut a);
        ui.text(tr("Nothing planned"), rect(q.x, q.y, q.w, 22.0), 12.0, 400, c.dim);
        return;
    }
    for (start, end, title, ..) in list.iter().take(events) {
        let q = r(&mut a);
        let all_day = end - start >= 86_400;
        let when = if all_day {
            tr("All day").to_string()
        } else if end > start {
            format!("{} – {}", st.clock(minutes(*start)), st.clock(minutes(*end)))
        } else {
            st.clock(minutes(*start))
        };
        let live = !all_day && *start <= st.now && st.now < *end;
        ui.p.fill(rect(q.x, q.y + 4.0, 3.0, q.h - 8.0), 1.5, if live { c.bad } else { c.accent });
        let t = rect(q.x + 11.0, q.y, q.w - 11.0, q.h);
        if events > 1 {
            let w = ui.p.measure(&when, 11.5, 400).ceil() + 4.0;
            ui.right(&when, rect(t.right() - w, t.y, w, t.h), 11.5, 400, c.dim);
            ui.text(title, rect(t.x, t.y, t.w - w - 8.0, t.h), 12.5, 600, c.text);
        } else {
            ui.text(title, rect(t.x, t.y + 4.0, t.w, 18.0), 12.5, 600, c.text);
            ui.text(&when, rect(t.x, t.y + 21.0, t.w, 16.0), 11.0, 400, c.dim);
        }
    }
}
fn day(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = a;
    let mut l = a.cut_left(196.0);
    l.cut_left(6.0);
    a.cut_left(18.0);
    let time = st.clock(minutes(st.now));
    ui.text(&time, rect(l.x, l.y + 2.0, l.w, 50.0), 42.0, 600, c.text);
    ui.text(&capital(&long_date(st.today())), rect(l.x, l.y + 54.0, l.w, 18.0), 12.5, 400, c.dim);
    if let Some(w) = &st.weather {
        ui.text(&format!("{} {}", super::bar::sky_glyph(w.sky, w.day), super::bar::degrees(st, w.temp)), rect(l.x, l.y + 76.0, l.w, 20.0), 13.0, 600, c.text);
    }
    ui.spot(rect(all.x, all.y, 196.0, all.h), tr("Home"), 14.0, Act::Open(What::Home)).detail = time;
    ui.p.fill(rect(a.x - 9.0, a.y + 6.0, 1.0, a.h - 12.0), 0.0, c.line);
    a.cut_left(8.0);
    let link = next_event(st).filter(|e| minutes_to(st, e.0) <= core::SOON).and_then(|e| Some((e.1, e.2?)));
    if let Some((title, url)) = link {
        let w = join_width(ui.p.shared());
        let r = rect(a.right() - w, a.bottom() - 25.0, w, 24.0);
        ui.p.fill(r, 12.0, c.accent);
        ui.center(tr("Join"), r, 11.5, 600, c.on_accent);
        ui.spot(r, tr("Join"), 12.0, Act::Join(url.to_string())).detail = title.to_string();
    }
    week(ui, a, 7, if link.is_some() { 1 } else { 2 });
}

/// Picture, name and a quieter line, as at the top of most cards. Gives back what is left on the right.
fn intro(ui: &mut Ui, r: Rect, pic: &Pic, title: &str, line: &str, tone: Option<Color>, room: f32) {
    let c = ui.c;
    let mut r = r;
    picture(ui, pic, r.cut_left(38.0).center(38.0, 38.0));
    r.cut_left(12.0);
    let w = r.w - room;
    ui.text(title, rect(r.x, r.cy() - 19.0, w, 20.0), 14.0, 600, c.text);
    ui.text(line, rect(r.x, r.cy() + 1.0, w, 17.0), 12.0, 400, tone.unwrap_or(c.dim));
}
fn keys(ui: &mut Ui, r: Rect, all: Vec<(Option<char>, String, Kind, Act)>) {
    let cells = r.columns(all.len(), 8.0);
    for ((gl, label, kind, act), r) in all.into_iter().zip(cells) {
        ui.button(r, gl, &label, kind, act);
    }
}

fn voice(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(v) = &st.voice else { return };
    let mic = st.voice_state();
    let off = mic.off();
    let head = a.cut_top(40.0);
    let line = off.unwrap_or_else(|| tr("Voice chat"));
    intro(ui, head, &Pic::App(v.exe.clone()), v.name, line, off.map(|_| c.bad), 76.0);
    ui.right(&elapsed(v.since), rect(head.right() - 72.0, head.y, 72.0, head.h), 15.0, 600, c.good);
    a.cut_top(10.0);
    let meter = a.cut_top(14.0).center(a.w, 6.0);
    ui.p.fill(meter, 3.0, c.track);
    if off.is_none() && v.level > 0 {
        ui.p.fill(rect(meter.x, meter.y, (meter.w * v.level as f32 / 20.0).clamp(6.0, meter.w), meter.h), 3.0, if mic == Mic::Talking { c.good } else { c.dim });
    }
    a.cut_top(10.0);
    let (gl, label) = if v.muted { (g::MIC, tr("Unmute")) } else { (g::MIC_OFF, tr("Mute")) };
    keys(
        ui,
        a.cut_top(32.0),
        vec![(Some(gl), label.into(), if v.muted { Kind::Primary } else { Kind::Normal }, Act::VoiceMute(!v.muted)), (None, tr("Open {}").replace("{}", v.name), Kind::Normal, Act::VoiceOpen)],
    );
}
fn timer(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.timer else { return };
    let (time, full) = t.shown();
    let r = a.cut_left(52.0).center(52.0, 52.0);
    ui.p.ring(r.cx(), r.cy(), 23.5, 5.0, full, c.accent, c.accent.alpha(0.2));
    ui.p.icon(if t.focus { g::FOCUS } else { g::TIMER }, r, 19.0, c.text);
    a.cut_left(14.0);
    let stop = a.cut_right(38.0).center(38.0, 38.0);
    a.cut_right(8.0);
    let go = a.cut_right(38.0).center(38.0, 38.0);
    ui.p.circle(stop.cx(), stop.cy(), 19.0, c.track);
    round_key(ui, stop, g::CLOSE, tr("End"), false, Act::TimerStop);
    let (gl, label) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
    round_key(ui, go, gl, label, true, Act::TimerPause);
    let what = if t.paused.is_some() {
        tr("Paused")
    } else if t.focus {
        tr("Focus: alerts are quiet")
    } else {
        tr("Timer")
    };
    ui.text(&time, rect(a.x, a.cy() - 24.0, a.w, 32.0), 27.0, 600, c.text);
    ui.text(what, rect(a.x, a.cy() + 8.0, a.w - 6.0, 16.0), 12.0, 400, c.dim);
}
fn poster<'a>(st: &State, d: &Download, c: &Palette) -> Result<Rc<Bitmap>, Pic<'a>> {
    let own = d.picture.as_ref().and_then(|p| st.icon(&format!("{}{}", crate::icons::BIG, p.to_string_lossy())));
    own.ok_or(Pic::Ring(g::DOWNLOAD, d.share().unwrap_or(0.0), c.accent))
}
fn loads(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = downloads(st);
    let pause = |d: &Download| {
        let paused = d.state == Doing::Paused;
        (if paused { g::PLAY } else { g::PAUSE }, if paused { tr("Resume") } else { tr("Pause") }, Act::DownloadPause(d.key.clone(), !paused))
    };
    let art = |ui: &mut Ui, d: &Download, r: Rect| match poster(st, d, &c) {
        Ok(b) => ui.p.image(&b, r, r.h * 0.24, 1.0),
        Err(ring) => picture(ui, &ring, r),
    };
    if let [d] = all {
        let head = a.cut_top(40.0);
        let share = d.share().map_or(String::new(), percent);
        intro(ui, head, &Pic::Glyph(' ', c.text), &d.name, &if d.from == d.name { state_name(d.state).to_string() } else { format!("{} · {}", d.from, state_name(d.state)) }, None, 70.0);
        art(ui, d, rect(head.x, head.y + 1.0, 38.0, 38.0));
        ui.right(&share, rect(head.right() - 66.0, head.y, 66.0, head.h), 21.0, 600, c.text);
        a.cut_top(10.0);
        let bar = a.cut_top(5.0);
        ui.p.fill(bar, 2.5, c.track);
        if let Some(v) = d.share() {
            ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(5.0), bar.h), 2.5, c.accent);
        }
        a.cut_top(4.0);
        let under = a.cut_top(15.0);
        let amount = d.total.map_or_else(|| bytes(d.done), |t| format!("{} / {}", bytes(d.done), bytes(t)));
        let fast = if d.state == Doing::Running && d.speed > 0.0 { format!(" · {}", speed(&st.cfg.bar, d.speed)) } else { String::new() };
        ui.text(&(amount + &fast), rect(under.x, under.y, under.w * 0.66, under.h), 11.0, 400, c.dim);
        if let Some(s) = d.left() {
            ui.right(&tr("{} left").replace("{}", &span(s)), under, 11.0, 400, c.dim);
        }
        a.cut_top(8.0);
        let open = if d.source == smooth_core::config::DownloadSource::Browsers { tr("Open folder").to_string() } else { tr("Open {}").replace("{}", d.from) };
        let mut row = vec![(None, open, Kind::Normal, Act::Url(super::downloads::place(d.source)))];
        if d.can_pause {
            let (gl, label, act) = pause(d);
            row.insert(0, (Some(gl), label.to_string(), Kind::Normal, act));
        }
        return keys(ui, a.cut_top(32.0), row);
    }
    for d in all.iter().take(ROWS) {
        let mut r = a.cut_top(ROW).inset(0.0, 4.0);
        let hit = r;
        art(ui, d, r.cut_left(32.0).center(32.0, 32.0));
        r.cut_left(11.0);
        ui.spot(hit.inset(-6.0, 0.0), &d.name, 11.0, Act::Url(super::downloads::place(d.source))).detail = download_line(st, d);
        if d.can_pause {
            let b = r.cut_right(30.0).center(30.0, 30.0);
            let (gl, label, act) = pause(d);
            round_key(ui, b, gl, label, false, act);
            r.cut_right(6.0);
        }
        ui.text(&d.name, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
        ui.text(&download_line(st, d), rect(r.x, r.cy() + 1.0, r.w, 16.0), 11.5, 400, c.dim);
    }
}
fn agents(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for x in waiting(st).into_iter().take(ROWS) {
        let mut r = a.cut_top(ROW).inset(0.0, 4.0);
        picture(ui, &agent_pic(st, &c), r.cut_left(32.0).center(32.0, 32.0));
        r.cut_left(11.0);
        let w = ui.p.measure(tr("Open"), 12.0, 600).ceil() + 28.0;
        let b = r.cut_right(w).center(w, 28.0);
        r.cut_right(8.0);
        ui.p.fill(b, 14.0, c.accent);
        ui.center(tr("Open"), b, 12.0, 600, c.on_accent);
        ui.spot(b, tr("Open"), 14.0, Act::Agent(x.id.clone())).detail = x.title.clone();
        ui.text(&x.title, rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
        let line = if x.project.is_empty() { doing(x.phase).to_string() } else { format!("{} · {}", doing(x.phase), x.project) };
        ui.text(&line, rect(r.x, r.cy() + 1.0, r.w, 16.0), 11.5, 400, c.warn);
    }
}
fn camera(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    for who in st.in_use.camera.iter().take(ROWS) {
        let mut r = a.cut_top(ROW).inset(0.0, 4.0);
        ui.picture(&IconRef::App(who.clone()), r.cut_left(32.0).center(30.0, 30.0));
        r.cut_left(11.0);
        ui.p.icon(g::CAMERA, r.cut_right(24.0), 15.0, c.good);
        ui.text(&st.app_name(who), rect(r.x, r.cy() - 17.0, r.w, 18.0), 13.0, 600, c.text);
        ui.text(tr("Uses the camera"), rect(r.x, r.cy() + 1.0, r.w, 16.0), 11.5, 400, c.dim);
    }
}
fn battery(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(b) = st.battery else { return };
    gauge(ui, a.cut_left(52.0).center(52.0, 52.0), b.percent, level_tone(&c, b.percent, b.plugged));
    a.cut_left(14.0);
    let (name, line) = match (b.plugged, b.minutes) {
        (true, _) if b.percent >= 100 => (tr("Fully charged"), tr("Plugged in").to_string()),
        (true, _) => (tr("Charging"), tr("Plugged in").to_string()),
        (_, Some(m)) => (tr("Battery"), tr("{} left").replace("{}", &span(m as i64 * 60))),
        _ => (tr("Battery"), String::new()),
    };
    ui.text(name, rect(a.x, a.cy() - 20.0, a.w, 22.0), 15.0, 600, c.text);
    ui.text(&line, rect(a.x, a.cy() + 2.0, a.w, 17.0), 12.0, 400, c.dim);
}

/// A message in full. Its text gets up to four lines.
const TEXT: f32 = 12.5;
fn letter_text(st: &State, sh: &Shared) -> f32 {
    let one = sh.measure("Ag", TEXT, 400, Some(200.0)).1;
    message(st).map_or(0.0, |(n, _)| if n.body.is_empty() { 0.0 } else { sh.measure(&n.body, TEXT, 400, Some(CARD - PAD * 2.0 - 8.0)).1.min(one * 4.0).ceil() })
}
fn letter_height(st: &State, sh: &Shared) -> f32 {
    let text = letter_text(st, sh);
    PAD * 2.0 + 40.0 + if text > 0.0 { 10.0 + text } else { 0.0 } + 12.0 + 32.0 + 2.0
}
fn letter(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some((n, many)) = message(st) else { return };
    let ago = super::home::ago(st, n.at);
    let title = if n.title.is_empty() { &n.app } else { &n.title };
    let own = n.aumid.is_empty();
    let line = if n.title.is_empty() || n.app == *title { ago } else { format!("{} · {ago}", n.app) };
    let head = a.cut_top(40.0);
    let more = if many > 1 { format!("+{}", many - 1) } else { String::new() };
    intro(ui, head, &Pic::Sender(n), title, &line, None, 34.0);
    ui.right(&more, rect(head.right() - 32.0, head.y, 32.0, 22.0), 12.0, 600, c.dim);
    let text = letter_text(st, ui.p.shared());
    if text > 0.0 {
        a.cut_top(10.0);
        let r = a.cut_top(text);
        ui.p.text(&n.body, rect(r.x, r.y, r.w, r.h + 1.0), TextStyle { size: TEXT, weight: 400, align: Align::Left, color: c.text, wrap: true });
    }
    a.cut_top(12.0);
    let mut row = a.cut_top(32.0);
    if !own {
        let b = row.cut_right(32.0);
        row.cut_right(6.0);
        let (id, sound) = (n.aumid.clone(), g::MUTE);
        ui.icon_button(
            b,
            sound,
            &tr("Mute {}").replace("{}", &n.app),
            Act::Set(Rc::new(move |cfg| {
                if !cfg.alerts.muted.contains(&id) {
                    cfg.alerts.muted.push(id.clone());
                }
            })),
        );
    }
    let mut all = vec![(None, tr("Dismiss").to_string(), Kind::Normal, Act::NoteDismiss(n.id))];
    if !own {
        all.insert(0, (None, tr("Open").to_string(), Kind::Primary, Act::NoteOpen(n.id)));
    }
    keys(ui, row, all);
}

/// Everything that is painted from, as text: as long as it stays the same, nothing is painted again.
pub fn facts(st: &State, f: &Face) -> String {
    let now = Instant::now();
    let c = palette(st);
    let mut out = format!("{f:?}|{:?}|{:?}|{}|", st.notch.places, (st.pal, st.cfg.notch.look, st.look.animations), smooth_core::i18n::language_code());
    let mut line = |a: Activity, says: bool| {
        if let Some(i) = item(st, &c, a, says) {
            let sign = match &i.sign {
                Sign::None => String::new(),
                Sign::Wave(on) => format!("w{on}"),
                Sign::Ring(p, col) => format!("r{p}{col:?}"),
                Sign::Glyph(gl, col) => format!("g{gl}{col:?}"),
                Sign::Count(n) => format!("n{n}"),
                Sign::Voice(mic) => format!("v{mic:?}"),
                Sign::Close(_) => "x".into(),
            };
            let pic = match &i.pic {
                Pic::Cover => format!("{:?}", cover(st).map(|k| Rc::as_ptr(k.0))),
                Pic::App(id) => format!("{id}{}", st.icons.borrow().get(id).is_some_and(|i| i.is_some())),
                Pic::Glyph(gl, _) => gl.to_string(),
                // A pixel of the ring is worth painting, less is not.
                Pic::Ring(gl, v, _) => format!("{gl}{}", (v * 100.0) as i32),
                Pic::Sender(n) => {
                    let has = |k: String| st.icons.borrow().get(&k).is_some_and(|i| i.is_some());
                    format!("{}{}{:?}", n.id, has(st.sender(n)), n.face.as_ref().map(|f| has(format!("{}{}", crate::icons::FACE, f.path))))
                }
            };
            // The line cannot be seen there, and seconds and speeds in it would only make work.
            let line = if *f == Face::Icons { i.word.as_deref().unwrap_or_default() } else { &i.line };
            out += &format!("{pic}|{}|{line}|{:?}|{sign}|{:?};", i.name, i.tone, i.join);
        }
    };
    match f {
        Face::Rest => out += &st.clock(minutes(st.now)),
        Face::Bubble(a) => line(*a, false),
        Face::Pill | Face::Icons => st.notch.places.pill.iter().for_each(|a| line(*a, false)),
        Face::Moment => match moment(st, now) {
            Some(Activity::Volume) => out += &format!("{:?}", (st.sound.volume, st.sound.muted)),
            Some(a) => line(a, true),
            None => {}
        },
        Face::Ringing => {
            out += &format!(
                "{:?}",
                st.notch.ringing().map(|r| (r.call.id, &r.call.name, &r.call.app, r.call.answer, r.call.decline, r.face.is_some(), st.icons.borrow().get(&r.call.source).is_some_and(|i| i.is_some())))
            )
        }
        // An open one is looked at, and there is only one of it.
        Face::Grown | Face::Open(_) => {
            st.notch.places.all().chain([Activity::Messages]).for_each(|a| line(a, false));
            out += &format!(
                "{:?}",
                (
                    minutes(st.now),
                    track(st).map(|t| (&t.title, t.now() as i64, t.playing, t.can_next, t.can_prev)),
                    st.voice.as_ref().map(|v| (v.level, v.muted, v.since.elapsed().as_secs())),
                    message(st).map(|m| (&m.0.body, m.1))
                )
            );
            out += &format!("{:?}", track(st).map(|t| sound_of(st, &t.app).map_or((st.sound.volume, st.sound.muted), |s| (s.volume, s.muted))));
            out += &format!(
                "{:?}",
                (
                    st.battery,
                    downloads(st).iter().map(|d| (d.done, d.speed as i64, d.state)).collect::<Vec<_>>(),
                    st.weather.as_ref().map(|w| w.temp as i32),
                    st.icons.borrow().values().filter(|i| i.is_some()).count()
                )
            );
        }
    }
    out
}
/// Another page of these fades into the place of the one before.
pub fn key(st: &State, f: &Face) -> String {
    match f {
        Face::Pill | Face::Icons => format!("{f:?}{:?}{:?}", st.notch.places.pill, st.notch.places.pill.contains(&Activity::Music).then(|| track(st).map(|t| &t.title))),
        Face::Moment => {
            let which = toast(st).map(|t| (t.note.id, &t.note.title, &t.note.body));
            format!("moment{:?}{which:?}{:?}", moment(st, Instant::now()), st.notch.says.as_ref().map(|s| &s.0))
        }
        Face::Bubble(a) => format!("bubble{a:?}"),
        f => format!("{f:?}"),
    }
}

/// Is there anything to show in the card of it?
pub fn has(st: &State, a: Activity) -> bool {
    match a {
        Activity::Calls | Activity::Volume => false,
        Activity::Voice => st.voice.is_some(),
        Activity::Timer => st.timer.is_some(),
        Activity::Agents => !waiting(st).is_empty(),
        Activity::Camera => !st.in_use.camera.is_empty(),
        Activity::Downloads => !downloads(st).is_empty(),
        Activity::Music => track(st).is_some(),
        Activity::Events => true,
        Activity::Messages => message(st).is_some(),
        Activity::Charging => st.battery.is_some(),
    }
}

/// Something made up, to see what it looks like.
pub fn sample(what: Try) -> Sample {
    let mut s = Sample::default();
    match what {
        Try::Call => {
            let call = Ringing { id: 0, app: tr("Sample").into(), source: String::new(), name: "Ada Nowak".into(), face: None, answer: true, decline: true };
            s.ringing = Some(crate::notch::Call::new(call));
        }
        Try::Music => {
            // Lights over a dark sky.
            let n = 96u32;
            let mut bgra = vec![];
            for y in 0..n {
                for x in 0..n {
                    let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
                    bgra.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
                }
            }
            s.cover = Some((Bitmap::new(n, n, bgra), Some(rgb(0xf0885a))));
            s.track = Some(Track {
                app: String::new(),
                title: "Northern Lights".into(),
                artist: "The Quiet Hours".into(),
                cover: None,
                playing: true,
                position: 83.0,
                duration: 214.0,
                at: Instant::now(),
                can_next: true,
                can_prev: true,
                can_seek: false,
                rate: 1.0,
                page: None,
                icon: None,
            });
        }
        Try::Download => {
            const MB: u64 = 1 << 20;
            let source = smooth_core::config::DownloadSource::Browsers;
            s.downloads = vec![Download {
                key: "sample".into(),
                name: "trip-photos.zip".into(),
                source,
                from: "Edge",
                done: 744 * MB,
                total: Some(1200 * MB),
                speed: 24.0 * MB as f64,
                state: Doing::Running,
                picture: None,
                can_pause: false,
                disk: false,
                history: vec![24.0 * MB as f32; 10],
            }];
        }
        Try::Message => {
            let body = tr("Are we still on for tomorrow? I can bring the prints.").into();
            let note = Note {
                id: 0,
                app: tr("Sample").into(),
                aumid: String::new(),
                title: "Olek Kowal".into(),
                body,
                at: smooth_platform::util::now(),
                face: None,
                click: None,
                source: None,
                tray: None,
                asks: false,
            };
            s.toast = Some(Toast { note, until: Instant::now() + Duration::from_secs(60), to: To::Sender });
        }
    }
    s
}
