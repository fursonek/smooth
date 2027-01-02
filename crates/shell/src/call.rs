//! The call in Discord: who is in it, and who talks. Discord tells it itself, so nothing is asked again and again.
use crate::app::App;
use crate::jobs::Msg;
use crate::ui::g;
use crate::views::topic;
use smooth_compose::Bitmap;
use smooth_core::discord::{app, Call, Person, Wish};
use smooth_platform::discord::{self, Hand, Line, Said, Stand};
use smooth_platform::image::{self, Pixels};
use smooth_platform::util::thread;
use std::collections::HashMap;
use std::rc::Rc;

/// The pictures are small, and only as sharp as the largest scale needs them.
const FACE: u32 = 64;
const BYTES: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    /// Let Discord ask whether we may.
    Connect,
    /// The same from the beginning, as it has allowed less than there is now.
    Anew,
    Wish(Wish),
    /// Show the picture of it, even if it was closed.
    Picture,
    /// Forget that, and which application it was for.
    Forget,
}
pub enum News {
    Said(Said),
    Face(String, Option<Pixels>),
    /// Discord did not do it, and why.
    Failed(Wish, String),
}

#[derive(Default)]
pub struct Talks {
    pub stand: Stand,
    pub call: Option<Call>,
    /// By where they come from. `None`: on its way, or not to be had.
    faces: HashMap<String, Option<Rc<Bitmap>>>,
    line: Option<Line>,
    hand: Option<Hand>,
    /// Whether we may mute and leave, and whether we may share the screen.
    pub can: (bool, bool),
}
impl Talks {
    pub fn people(&self) -> &[Person] {
        self.call.as_ref().map_or(&[], |c| &c.people)
    }
    /// What can be done in the call: what it is, how it looks, what it is called, and whether it is on.
    pub fn wishes(&self) -> Vec<(Wish, char, &'static str, bool)> {
        let Some(c) = self.call.as_ref().filter(|_| self.can.0) else { return vec![] };
        let (muted, deaf) = c.stands();
        let mut all = vec![
            (Wish::Mute, if muted { g::MIC_OFF } else { g::MIC }, if muted { "Unmute" } else { "Mute" }, muted),
            (Wish::Deafen, if deaf { g::MUTE } else { g::HEADPHONES }, if deaf { "Undeafen" } else { "Deafen" }, deaf),
        ];
        if self.can.1 {
            all.push((Wish::Stream, g::SCREEN, if c.streams { "Stop streaming" } else { "Stream" }, c.streams));
        }
        all.push((Wish::Leave, g::HANG_UP, "Leave the call", false));
        all
    }
    pub fn face(&self, p: &Person) -> Option<Rc<Bitmap>> {
        self.faces.get(&p.picture()?).cloned().flatten()
    }
}
/// Who talks, in a few words; while nobody does, how many are there.
pub fn who_talks(c: &Call) -> String {
    let all: Vec<&str> = c.people.iter().filter(|p| p.talks).map(|p| p.name.as_str()).collect();
    match all[..] {
        [] if c.people.len() == 1 => "Nobody else is here".into(),
        [] => format!("{} people", c.people.len()),
        [a] => format!("{a} is talking"),
        [a, b] => format!("{a} and {b} are talking"),
        [a, ..] => format!("{a} and {} others are talking", all.len() - 1),
    }
}
/// What is shown in pictures of it.
pub fn sample(t: &mut Talks) {
    let one = |id: &str, name: &str, talks, muted, deaf| Person { id: id.into(), name: name.into(), talks, muted, deaf, ..Default::default() };
    (t.stand, t.can) = (Stand::In, (true, true));
    t.call = Some(Call {
        name: "Lounge".into(),
        people: vec![one("1", "Mia", true, false, false), one("2", "Ben", false, true, false), one("3", "Ada", false, true, true), one("4", "Yusuf", false, false, false)],
        me: "4".into(),
        streams: false,
    });
}

impl App {
    /// Listens, or stops listening, as the settings want it. With `ask` Discord may ask the user.
    pub fn follow_call(&mut self, ask: bool) {
        // Each copy would make the pass of the other one worthless when it gets a new one.
        if self.run.trial && !crate::loads::alone() {
            return;
        }
        let t = &mut self.st.talks;
        (t.line, t.hand, t.call, t.stand, t.can) = (None, None, None, Stand::Ask, (false, false));
        self.dirty |= topic::CALL;
        let c = &self.st.cfg.discord;
        let Some(app) = app(&c.app).filter(|_| c.call) else { return };
        let link = self.link.clone();
        let back = self.link.clone();
        self.st.talks.hand = Some(Hand::new(app.clone(), move |w, e| back.send(Msg::Talk(News::Failed(w, e)))));
        self.st.talks.line = Some(discord::listen(app, ask, move |s| link.send(Msg::Talk(News::Said(s)))));
    }
    pub fn talk(&mut self, d: Do) {
        match d {
            Do::Connect => self.follow_call(true),
            Do::Picture => self.show_call(),
            Do::Anew => {
                (self.st.talks.line, self.st.talks.hand) = (None, None);
                discord::forget();
                self.follow_call(true);
            }
            Do::Wish(w) => self.wish(w),
            Do::Forget => {
                self.set(|c| c.discord.app.clear());
                // Only now: until the line is closed it could be written once more.
                discord::forget();
            }
        }
    }
    fn wish(&mut self, w: Wish) {
        let t = &self.st.talks;
        let (Some(c), Some(h)) = (&t.call, &t.hand) else { return };
        // Discord asks in its own window what to share, and nobody would see that.
        if w == Wish::Stream && !c.streams {
            let is = |x: &&smooth_platform::wins::Win| smooth_core::video::is_discord(&smooth_platform::util::file_stem(&x.exe));
            match self.st.wins.iter().find(is) {
                Some(x) => drop(smooth_platform::wins::activate(x.hwnd)),
                None => drop(smooth_platform::util::open("discord://-/")),
            }
        }
        h.wish(w, c.stands());
    }
    pub fn talk_news(&mut self, n: News) {
        self.dirty |= topic::CALL;
        let t = &mut self.st.talks;
        match n {
            // Something a line said that is closed by now.
            News::Said(_) if t.line.is_none() => {}
            News::Said(Said::Stand(s)) => t.stand = s,
            News::Said(Said::Can(voice, stream)) => t.can = (voice, stream),
            News::Failed(w, e) => {
                let what = match w {
                    Wish::Mute => "Discord did not change the microphone",
                    Wish::Deafen => "Discord did not change the sound",
                    Wish::Stream => "Discord did not start or stop the stream",
                    Wish::Leave => "Discord did not leave the call",
                };
                return self.say(what, &e);
            }
            News::Said(Said::Call(c)) => {
                let begins = t.call.is_none() && c.is_some();
                t.call = c;
                if t.call.is_none() {
                    t.faces.clear();
                }
                self.fetch_faces();
                if begins && !self.st.cfg.bar.met_call {
                    self.set(|c| c.bar.meet_call());
                }
            }
            News::Face(k, p) => {
                if let Some(f) = t.faces.get_mut(&k) {
                    *f = p.map(|p| Bitmap::new(p.w, p.h, p.bgra));
                }
                return;
            }
        }
        self.look_for_video();
    }
    fn fetch_faces(&mut self) {
        if !self.st.cfg.discord.faces {
            return;
        }
        let t = &mut self.st.talks;
        let new: Vec<String> = t.people().iter().filter_map(Person::picture).filter(|k| !t.faces.contains_key(k)).collect();
        if new.is_empty() {
            return;
        }
        t.faces.extend(new.iter().map(|k| (k.clone(), None)));
        let link = self.link.clone();
        thread("faces", move || {
            for k in new {
                let p = smooth_platform::web::fetch(&k, BYTES, |_| {}).and_then(|b| image::decode(&b, FACE)).ok();
                link.send(Msg::Talk(News::Face(k, p)));
            }
        });
    }
}
