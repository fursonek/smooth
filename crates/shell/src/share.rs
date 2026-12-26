//! Handing something to a phone: finding one, watching how it goes, and saying how it went.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::state::*;
use crate::views::{clips, share, topic};
use smooth_core::i18n::tr;
use smooth_core::qr;
use smooth_core::share::Load;
use smooth_core::stash::StashKind;
use smooth_platform::share::{self as phone, Event};
use std::sync::Arc;

/// What is running for it.
#[derive(Default)]
pub struct Errand {
    code: Option<Arc<phone::Code>>,
    finder: Option<phone::Finder>,
    sending: Option<phone::Sending>,
    /// Which one it is. Words from an earlier one may still be on their way.
    run: u64,
}

/// A thing from the list, the way a phone takes it.
pub fn load(k: &StashKind) -> Load {
    match k {
        StashKind::Files(f) => Load::Files(f.clone()),
        StashKind::Image(p) => Load::Files(vec![p.clone()]),
        StashKind::Text(t) => Load::Text(t.clone()),
        StashKind::Code { code, .. } => Load::Text(code.clone()),
    }
}

impl App {
    pub fn share(&mut self, load: Load, monitor: Option<isize>) {
        // One at a time; the one under way is worth a look.
        if !self.st.share.as_ref().is_some_and(Share::busy) {
            self.errand.sending = None;
            self.errand.run += 1;
            self.errand.code = phone::Code::new().ok().map(Arc::new);
            let picture = self.errand.code.as_ref().and_then(|c| qr::code(&c.link)).map(Box::new);
            self.st.share = Some(Share { load, phones: vec![], to: None, code: picture, step: Step::Looking });
            self.errand.finder = Some(phone::find(self.errand.code.clone(), self.hear_phones()));
            self.cancel(Tick::Share);
        }
        self.dirty |= topic::SHARE;
        self.open(What::Share, monitor, None);
    }
    fn hear_phones(&self) -> smooth_platform::Post<Event> {
        let (run, post) = (self.errand.run, self.link.post(|(run, e)| Msg::Share(run, e)));
        Arc::new(move |e| post((run, e)))
    }
    pub fn share_again(&mut self) {
        if let Some(s) = self.st.share.take() {
            self.share(s.load, None);
        }
    }
    pub fn share_to(&mut self, id: &str) {
        let post = self.hear_phones();
        let Some(s) = self.st.share.as_mut().filter(|s| s.step == Step::Looking) else { return };
        let Some(p) = s.phones.iter().find(|p| p.id == id).cloned() else { return };
        self.errand.finder = None;
        self.errand.sending = Some(phone::send(p.at, s.load.clone(), self.errand.code.clone().filter(|_| p.invited), post));
        (s.to, s.step) = (Some(p), Step::Calling);
        self.dirty |= topic::SHARE;
    }
    pub fn share_stop(&mut self) {
        self.forget_share();
        if self.panel() == Some(&What::Share) {
            self.close(true);
        }
    }
    fn forget_share(&mut self) {
        (self.errand.finder, self.errand.sending, self.errand.code) = (None, None, None);
        self.errand.run += 1;
        self.st.share = None;
        self.cancel(Tick::Share);
        self.dirty |= topic::SHARE;
    }
    /// Nobody is called while nobody looks. What is under way goes on in the pill.
    pub fn share_unseen(&mut self) {
        if self.panel() != Some(&What::Share) && self.st.share.as_ref().is_some_and(|s| !s.busy()) {
            self.forget_share();
        }
    }
    pub fn share_event(&mut self, run: u64, e: Event) {
        if run != self.errand.run {
            return;
        }
        let seen = self.panel() == Some(&What::Share);
        let Some(s) = &mut self.st.share else { return };
        self.dirty |= topic::SHARE;
        match e {
            Event::Found(p) => {
                let (id, invited) = (p.id.clone(), p.invited);
                // The same phone may have come back under another name in the network.
                s.phones.retain(|o| o.id != p.id && (o.at.ip() != p.at.ip() || o.name != p.name));
                s.phones.push(p);
                // Whoever scans the code has made the choice.
                if invited {
                    self.share_to(&id);
                }
            }
            Event::Lost(id) => s.phones.retain(|p| p.id != id),
            Event::Asking(pin) => {
                let words = format!("{} {pin}", tr("Accept it on the phone"));
                s.step = Step::Asking(pin);
                crate::uia::announce(self, &words);
            }
            Event::Sent(n, of) => s.step = Step::Sending(n, of),
            Event::Done | Event::Failed(_) => {
                s.step = match e {
                    Event::Failed(w) => Step::Failed(w),
                    _ => Step::Done,
                };
                let ok = s.step == Step::Done;
                let (title, body) = (share::headline(s), if ok { clips::load_title(&s.load) } else { share::word(s) });
                self.errand.sending = None;
                if seen {
                    crate::uia::announce(self, &format!("{title} {body}"));
                    if ok {
                        self.later(Tick::Share, 2200);
                    }
                } else {
                    self.forget_share();
                    self.say(&title, &body);
                }
            }
        }
    }
}
