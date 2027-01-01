//! A notification on a card of its own, in a corner of the screen.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::Color;
use smooth_core::i18n::{pair, tr};
use smooth_core::{rect, Rect};

const W: f32 = 360.0;
/// Where the words begin, and how wide they may be.
const X: f32 = 66.0;
const WORDS: f32 = W - X - 18.0;
const TOP: f32 = 54.0;
/// Four lines.
const MOST: f32 = 68.0;

/// What it says, and where a click on it leads.
pub fn whole(t: &Toast) -> (String, Act) {
    let act = match &t.to {
        To::Sender | To::Flash | To::Timer(_) | To::Event(_) => Act::NoteOpen(t.note.id),
        To::Thread(id) => Act::Agent(id.clone()),
        To::File(p) if smooth_core::downloads::starts_something(p) => Act::Reveal(p.clone()),
        To::File(p) => Act::Url(p.clone()),
        To::Update => Act::Open(What::Update),
    };
    (pair(t.note.whole_sender(), format!("{}. {}", t.note.title, t.note.body)), act)
}
/// A right click on it leads to a menu about whoever sent it, if that is not us.
pub fn about(st: &State, n: &smooth_platform::notify::Note, flash: bool) -> Option<Act> {
    (!n.aumid.is_empty()).then(|| Act::Open(What::Menu(Menu::Sender(st.sender(n), flash))))
}
/// What else can be done about it: the words on the button, what they mean, and how wide it is.
pub fn extra(sh: &Shared, t: &Toast) -> Option<(String, &'static str, Act, f32)> {
    let (label, name, act) = match &t.to {
        To::Timer(_) => (format!("+5 {}", tr("min")), tr("Five more minutes"), Act::Snooze),
        To::Event(Some(link)) => (tr("Join").into(), tr("Join"), Act::Join(link.clone())),
        _ => return None,
    };
    let w = sh.measure(&label, 13.0, 600, None).0.ceil() + 24.0;
    Some((label, name, act, w))
}
/// Who it is from, or the file or the colour it is about.
pub fn face(ui: &mut Ui, t: &Toast, r: Rect) {
    let n = &t.note;
    if let To::File(p) = &t.to {
        return ui.picture(&IconRef::File(p.clone()), r.center(32.0, 32.0));
    }
    match Color::parse(&n.body) {
        _ if !n.aumid.is_empty() || n.face.is_some() => ui.sender(n, r.center(34.0, 34.0)),
        Some(picked) => ui.p.fill(r.center(30.0, 30.0), 9.0, picked),
        None if n.app == smooth_core::APP => super::welcome::mark(ui, r.center(26.0, 26.0)),
        None => ui.p.icon(g::BELL, r, 20.0, ui.c.dim),
    }
}

pub fn size(st: &State, sh: &Shared) -> (f32, f32) {
    let Some(t) = &st.toast else { return (W, 64.0) };
    let n = &t.note;
    let has_app = !n.app.is_empty() && n.app != n.title;
    let has_body = !n.body.is_empty();
    let has_extra = matches!(t.to, To::Timer(_) | To::Event(Some(_)));
    if !has_body {
        return (W, if has_extra { TOP + 14.0 } else { 64.0 });
    }
    let body_h = sh.measure(&n.body, 12.5, 400, Some(WORDS)).1.min(MOST).ceil() + 1.0;
    let top = if has_app { TOP } else { 38.0 };
    (W, top + body_h + 14.0)
}
pub fn draw(ui: &mut Ui) {
    let (st, c, a) = (ui.st, ui.c, ui.p.area());
    let Some(t) = &st.toast else { return };
    let n = &t.note;
    let has_app = !n.app.is_empty() && n.app != n.title;
    let has_body = !n.body.is_empty();
    let compact = !has_body && !matches!(t.to, To::Timer(_) | To::Event(Some(_)));
    let close_w = if matches!(t.to, To::File(_)) { 64.0 } else { 34.0 };
    let (label, act) = whole(t);
    let s = ui.spot(a, &label, super::radius(st, &What::Note, (a.w, a.h)), act);
    s.take = super::bar::offered(st);
    s.alt = about(st, n, t.to == To::Flash).unwrap_or(Act::None);
    let title = if n.title.is_empty() { &n.app } else { &n.title };
    let icon_y = if compact { (a.h - 36.0) / 2.0 } else { 16.0 };
    face(ui, t, rect(16.0, icon_y, 36.0, 36.0));
    match (has_app, has_body) {
        (false, false) => {
            let title_y = if compact { (a.h - 20.0) / 2.0 } else { 14.0 };
            ui.headline(title, n.source.as_deref(), rect(X, title_y, WORDS - close_w, 20.0), 13.5);
        }
        (true, false) => {
            ui.text(&n.app, rect(X, 13.0, WORDS - close_w - 6.0, 17.0), 11.5, 400, c.faint);
            ui.headline(title, n.source.as_deref(), rect(X, 31.0, WORDS - close_w, 20.0), 13.5);
        }
        (false, true) => {
            ui.headline(title, n.source.as_deref(), rect(X, 14.0, WORDS - close_w, 20.0), 13.5);
            ui.p.text(&n.body, rect(X, 38.0, WORDS, a.h - 38.0 - 14.0), TextStyle { size: 12.5, weight: 400, align: Align::Left, color: c.dim, wrap: true });
        }
        (true, true) => {
            ui.text(&n.app, rect(X, 13.0, WORDS - close_w - 6.0, 17.0), 11.5, 400, c.faint);
            ui.headline(title, n.source.as_deref(), rect(X, 31.0, WORDS - close_w, 20.0), 13.5);
            ui.p.text(&n.body, rect(X, TOP, WORDS, a.h - TOP - 14.0), TextStyle { size: 12.5, weight: 400, align: Align::Left, color: c.dim, wrap: true });
        }
    }
    if let Some((label, name, act, w)) = extra(ui.p.shared(), t) {
        ui.button(rect(a.w - w - 14.0, a.h - 42.0, w, 28.0), None, &label, Kind::Normal, act).label = name.into();
    }
    let btn_y = if compact { (a.h - 28.0) / 2.0 } else { 8.0 };
    ui.icon_button(rect(a.w - 38.0, btn_y, 28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
    if let To::File(p) = &t.to {
        ui.icon_button(rect(a.w - 68.0, btn_y, 28.0, 28.0), g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn compact_and_no_app_sizes_match_content() {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let make = |app: &str, title: &str, body: &str, to: To| Toast {
            note: smooth_platform::notify::Note {
                id: 1,
                app: app.into(),
                aumid: String::new(),
                title: title.into(),
                body: body.into(),
                at: 0,
                face: None,
                click: None,
                source: None,
                tray: None,
                asks: false,
            },
            until: Instant::now() + Duration::from_secs(5),
            to,
        };
        let mut st = crate::ui::tests::state();
        st.toast = Some(make("", "ChatGPT has a new notification", "", To::Sender));
        assert_eq!(size(&st, &sh), (W, 64.0));
        st.toast = Some(make("ChatGPT", "ChatGPT", "", To::Sender));
        assert_eq!(size(&st, &sh), (W, 64.0));
        st.toast = Some(make("", "Headline", "Body line", To::Sender));
        let no_app_h = size(&st, &sh).1;
        st.toast = Some(make("App", "Headline", "Body line", To::Sender));
        let with_app_h = size(&st, &sh).1;
        assert!(no_app_h < with_app_h, "{no_app_h} should be < {with_app_h}");
        st.toast = Some(make("Smooth", "Timer done", "", To::Timer(false)));
        assert_eq!(size(&st, &sh), (W, TOP + 14.0));
    }
}
