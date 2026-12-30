//! The island at the top of the screen in each of its forms, made up: `smooth --render notch-music out.png`.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use crate::notch::{Face, NotchState, Say, Tab};
use crate::state::*;
use crate::views::notch as look;
use smooth_core::agents::{Agent, Phase};
use smooth_core::notch::{Activity, Places};
use smooth_platform as os;
use std::time::{Duration, Instant};

/// The forms there are, by the names `scene` knows.
#[cfg(test)]
pub const ALL: &[&str] = &[
    "rest",
    "music",
    "paused",
    "two",
    "four",
    "download",
    "downloads",
    "timer",
    "voice",
    "muted",
    "agent",
    "event",
    "message",
    "messages",
    "code",
    "copied",
    "volume",
    "low",
    "charging",
    "camera",
    "call",
    "call-hide",
    "small-music",
    "small-paused",
    "small-two",
    "small-four",
    "small-six",
    "small-download",
    "small-downloads",
    "small-timer",
    "small-voice",
    "small-alone",
    "small-muted",
    "small-silent",
    "small-agent",
    "small-event",
    "small-messages",
    "small-code",
    "small-low",
    "small-camera",
    "open-music",
    "open-day",
    "open-download",
    "open-downloads",
    "open-timer",
    "open-voice",
    "open-agents",
    "open-message",
    "open-battery",
    "open-camera",
    "grown",
];

/// Put a made-up day into that form. `small-` before the name of a pill: without its text.
pub fn scene(st: &mut State, name: &str) -> Option<Face> {
    let face = match name.strip_prefix("small-") {
        Some(name) => form(st, name).filter(|f| *f == Face::Pill).map(|_| Face::Icons),
        None => form(st, name),
    };
    st.notch.places = Places::of(&look::running(st, Instant::now()));
    st.pal = look::palette(st);
    face
}
fn form(st: &mut State, name: &str) -> Option<Face> {
    let now = Instant::now();
    let soon = now + Duration::from_secs(60);
    // Only what the picture is about goes on.
    let (track, notes, events) = (st.track.take(), std::mem::take(&mut st.notes), std::mem::take(&mut st.events));
    (st.code, st.timer, st.toast, st.voice, st.agents) = (None, None, None, None, None);
    let own = std::mem::take(&mut st.own);
    st.downloads.clear();
    st.in_use = Default::default();
    st.cfg.notch.on = true;
    st.notch = NotchState::default();
    let day = |st: &mut State| (st.events, st.own) = (events.clone(), own.clone());
    let timer = |left: f32, focus| Some(Timer { total: 1500, ends: now + Duration::from_secs_f32(left), paused: None, focus });
    let agent = |title: &str, phase| Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase, by: smooth_core::agents::Maker::T3, within: vec![] };
    let long = "Are we still on for tomorrow? I can bring the prints, and Ania asked whether the small room is free from ten. If not, we could meet downstairs and walk over together.";
    let one = Tab::One;
    Some(match name {
        "rest" => Face::Rest,
        "music" => {
            st.track = track;
            Face::Pill
        }
        "paused" => {
            st.track = track.map(|t| os::media::Track { playing: false, ..t });
            st.notch.paused = Some(now);
            Face::Pill
        }
        "two" => {
            st.track = track;
            st.agents = Some(vec![agent("Dark theme", Phase::Approval)]);
            Face::Pill
        }
        "four" => {
            st.track = track;
            downloads(st, 1);
            st.agents = Some(vec![agent("Release notes", Phase::Question)]);
            st.timer = timer(1040.0, true);
            Face::Pill
        }
        "six" => {
            st.track = track;
            downloads(st, 1);
            call(st, false);
            st.timer = timer(1040.0, true);
            st.in_use.camera = vec!["MSEdge".into()];
            (st.notes, st.notch.fresh) = (notes, vec![(1, now)]);
            Face::Pill
        }
        "alone" => {
            call(st, false);
            Face::Pill
        }
        "download" | "open-download" => {
            downloads(st, 1);
            if name == "download" {
                Face::Pill
            } else {
                Face::Open(one(Activity::Downloads))
            }
        }
        "downloads" | "open-downloads" => {
            downloads(st, 3);
            st.track = track;
            if name == "downloads" {
                Face::Pill
            } else {
                Face::Open(one(Activity::Downloads))
            }
        }
        "timer" | "open-timer" => {
            st.timer = timer(1040.0, true);
            if name == "timer" {
                Face::Pill
            } else {
                Face::Open(one(Activity::Timer))
            }
        }
        "voice" | "muted" | "silent" | "open-voice" => {
            call(st, name == "muted");
            if name == "silent" {
                st.voice.iter_mut().for_each(|v| v.talking = false);
            }
            st.track = track;
            if name == "open-voice" {
                Face::Open(one(Activity::Voice))
            } else {
                Face::Pill
            }
        }
        "agent" | "open-agents" => {
            st.agents = Some(vec![agent("Release notes", Phase::Approval), agent("Dark theme", Phase::Question)]);
            if name == "agent" {
                Face::Pill
            } else {
                Face::Open(one(Activity::Agents))
            }
        }
        "event" => {
            day(st);
            st.events.iter_mut().for_each(|e| e.link = Some("https://meet.google.com/abc".into()));
            st.now = st.events.first()?.start - 230;
            st.track = track;
            Face::Pill
        }
        "message" | "grown" | "messages" | "open-message" => {
            let mut n = notes.first()?.clone();
            if name != "message" && name != "messages" {
                n.body = long.into();
            }
            (st.notes, st.notch.fresh) = (notes, vec![(2, now), (1, now)]);
            st.notes[0] = n.clone();
            if matches!(name, "message" | "grown") {
                st.toast = Some(Toast { note: n, until: soon, to: To::Sender });
            }
            match name {
                "message" => Face::Moment,
                "messages" => Face::Pill,
                "grown" => Face::Grown,
                _ => {
                    st.track = track;
                    Face::Open(one(Activity::Messages))
                }
            }
        }
        "code" | "copied" => {
            st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: name == "copied", until: soon });
            Face::Pill
        }
        "volume" => {
            (st.volume_until, st.sound.volume) = (Some(soon), 0.6);
            Face::Moment
        }
        "low" => {
            st.battery = Some(os::power::Battery { percent: 9, charging: false, plugged: false, saver: false, minutes: Some(24) });
            st.notch.empty = Some(now);
            Face::Pill
        }
        "charging" | "open-battery" => {
            st.battery = Some(os::power::Battery { percent: 64, charging: true, plugged: true, saver: false, minutes: None });
            st.notch.says = Some((Say::Battery, soon));
            if name == "charging" {
                Face::Moment
            } else {
                Face::Open(one(Activity::Charging))
            }
        }
        "camera" | "open-camera" => {
            st.in_use.camera = vec!["MSEdge".into()];
            if name == "camera" {
                Face::Pill
            } else {
                Face::Open(one(Activity::Camera))
            }
        }
        "call" | "call-hide" => {
            let can = name == "call";
            let face = can.then(|| os::image::load(r"C:\Windows\Web\Wallpaper\ThemeA\img20.jpg", 128).ok()).flatten();
            st.notch.ring(os::calls::Ringing { id: 1, app: "Discord".into(), source: "MSEdge".into(), name: "Ola Nowak".into(), face, answer: can, decline: can });
            Face::Ringing
        }
        "open-music" => {
            day(st);
            st.track = track;
            Face::Open(one(Activity::Music))
        }
        "open-day" => {
            day(st);
            Face::Open(Tab::Day)
        }
        _ => return None,
    })
}

/// So many downloads.
pub fn downloads(st: &mut State, n: usize) {
    use os::loads::{Download, State as Doing};
    use smooth_core::config::DownloadSource as Source;
    const GB: f64 = 1_073_741_824.0;
    let picture = std::path::PathBuf::from(r"C:\Windows\Web\Wallpaper\Windows\img0.jpg");
    let one = |key: &str, name: &str, source, from, done: f64, total: f64, speed: f64, k: usize| Download {
        key: key.into(),
        name: name.into(),
        source,
        from,
        done: (done * GB) as u64,
        total: (total > 0.0).then_some((total * GB) as u64),
        speed: speed * 1048576.0,
        state: if speed > 0.0 { Doing::Running } else { Doing::Queued },
        picture: picture.is_file().then(|| picture.clone()),
        can_pause: source == Source::Store,
        disk: false,
        history: (0..30).map(|i| (speed * 1048576.0 * if i < 4 { i as f64 / 5.0 } else { 0.92 + 0.08 * ((i * k) as f64 * 0.7).sin() }) as f32).collect(),
    };
    let mut all = vec![
        one("steam:1", "Ocean Depths", Source::Steam, "Steam", 9.4, 14.7, 31.6, 1),
        one("epic:1", "Star Harvest", Source::Epic, "Epic Games", 22.4, 41.0, 12.3, 2),
        one("web:1", "holiday-video.mp4", Source::Browsers, "Edge", 0.82, 0.0, 4.1, 3),
    ];
    if let Some(d) = all.get_mut(2) {
        d.picture = None;
    }
    all.truncate(n);
    st.downloads = all;
}
/// A voice chat that has been going for a while.
pub fn call(st: &mut State, muted: bool) {
    // With its own icon where it is installed, as in a real call.
    let discord = std::env::var_os("LOCALAPPDATA").map(|d| std::path::Path::new(&d).join(r"Discord\Discord.exe"));
    let exe = discord.filter(|p| p.is_file()).map_or(r"C:\Windows\System32\notepad.exe".into(), |p| p.to_string_lossy().into_owned());
    let since = Instant::now().checked_sub(Duration::from_secs(754)).unwrap_or_else(Instant::now);
    st.voice = Some(os::voice::Call { name: "Discord", exe, muted, talking: !muted, level: if muted { 0 } else { 13 }, volume: Some(0.7), since });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;
    use crate::views;

    #[test]
    fn every_form_has_a_place_and_says_what_it_is() {
        let gfx = smooth_compose::gfx::Gfx::fonts().unwrap();
        for name in ALL {
            let mut st = render::demo(true, None, None);
            let face = scene(&mut st, name).unwrap_or_else(|| panic!("{name}"));
            let (w, h) = look::size(&st, &gfx, &face);
            let most = smooth_core::notch::MOST;
            assert!(w > 20.0 && h > 20.0 && w <= most.0 && h <= most.1, "{name} is {w} by {h}");
            assert!(!views::title(&st, &What::Notch(face)).is_empty());
            assert_eq!(look::facts(&st, &face), look::facts(&st, &face), "{name}");
        }
    }
    #[test]
    fn it_is_painted_again_only_for_what_it_shows() {
        let changed = |name: &str, f: &dyn Fn(&mut State)| {
            let mut st = render::demo(true, None, None);
            let face = scene(&mut st, name).unwrap();
            let before = look::facts(&st, &face);
            f(&mut st);
            before != look::facts(&st, &face)
        };
        let louder: &dyn Fn(&mut State) = &|st| st.sound.volume = 0.1;
        assert!(!changed("music", louder) && changed("volume", louder));
        assert!(!changed("music", &|st| st.now += 60), "music has no clock");
        assert!(!changed("music", &|st| st.track.as_mut().unwrap().position += 5.0), "nor a line in the pill");
        assert!(changed("open-music", &|st| st.track.as_mut().unwrap().position += 5.0));
        assert!(changed("music", &|st| st.track.as_mut().unwrap().title = "Slow Trains".into()));
        assert!(changed("rest", &|st| st.now += 60) && !changed("rest", &|st| st.now += 1));
        assert!(changed("download", &|st| st.downloads[0].done += 1 << 30));
        let slower: &dyn Fn(&mut State) = &|st| st.downloads[0].history.iter_mut().for_each(|v| *v /= 3.0);
        assert!(changed("download", slower) && !changed("small-download", slower), "nobody can read the time left there");
        assert!(changed("small-timer", &|st| st.timer.as_mut().unwrap().ends += Duration::from_secs(5)));
        assert!(changed("small-music", &|st| st.track.as_mut().unwrap().playing = false));
        let longer: &dyn Fn(&mut State) = &|st| st.voice.as_mut().unwrap().since -= Duration::from_secs(5);
        assert!(changed("voice", longer) && !changed("small-voice", longer));
        assert!(!changed("music", &|st| st.sound.quiet = Some(true)));
    }
    #[test]
    fn a_new_song_is_news_and_the_same_one_is_not() {
        let mut st = render::demo(true, None, None);
        scene(&mut st, "downloads").unwrap();
        let now = Instant::now();
        let mut was = look::known(&st, now);
        let mut news = |st: &State| {
            let is = look::known(st, now);
            !smooth_core::notch::news(&std::mem::replace(&mut was, is.clone()), &is).is_empty()
        };
        let song = |st: &mut State, f: &dyn Fn(&mut os::media::Track)| f(st.track.as_mut().unwrap());
        song(&mut st, &|t| t.position += 9.0);
        st.downloads[0].done += 1 << 28;
        assert!(!news(&st), "it only goes on");
        song(&mut st, &|t| t.title = "Slow Trains".into());
        assert!(news(&st));
        song(&mut st, &|t| t.playing = false);
        assert!(!news(&st), "stopped");
        song(&mut st, &|t| t.playing = true);
        assert!(news(&st), "and on again");
        st.downloads.remove(0);
        assert!(!news(&st), "one is over");
        downloads(&mut st, 3);
        assert!(news(&st));
    }
}
