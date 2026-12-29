//! The Gemini chat panel: API key onboarding, scrollable conversation, streaming replies.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, TextStyle};
use smooth_core::gemini::{Message, Role};
use smooth_core::i18n::tr;
use smooth_core::rect;

const PAD: f32 = 18.0;
const HEADER_H: f32 = 32.0;
const COMPOSER_H: f32 = 40.0;
const BUBBLE_PAD_X: f32 = 12.0;
const BUBBLE_PAD_Y: f32 = 9.0;
const BUBBLE_GAP: f32 = 10.0;
const TEXT_SIZE: f32 = 13.0;
const COPY_SPACE: f32 = 28.0;

pub fn size(ctx: Ctx) -> (f32, f32) {
    (440.0f32.min(ctx.w - 24.0), 540.0f32.min(ctx.h - 90.0))
}

fn user_max_w(area_w: f32) -> f32 {
    (area_w * 0.82).min(area_w - 24.0).max(80.0)
}

fn measure_bubble(sh: &Shared, msg: &Message, area_w: f32, busy: bool) -> (f32, f32) {
    match msg.role {
        Role::User => {
            let max_text_w = (user_max_w(area_w) - BUBBLE_PAD_X * 2.0).max(40.0);
            let (tw, th) = sh.measure(&msg.text, TEXT_SIZE, 400, Some(max_text_w));
            let bw = (tw + BUBBLE_PAD_X * 2.0 + 2.0).clamp(48.0, user_max_w(area_w));
            let bh = (th + BUBBLE_PAD_Y * 2.0 + 1.0).max(36.0);
            (bw, bh)
        }
        Role::Model => {
            let bw = (area_w - 4.0).max(80.0);
            let text = if msg.text.is_empty() && busy { tr("Thinking…") } else { msg.text.as_str() };
            let right_pad = if msg.text.is_empty() { BUBBLE_PAD_X } else { BUBBLE_PAD_X + COPY_SPACE };
            let max_text_w = (bw - BUBBLE_PAD_X - right_pad).max(40.0);
            let (_, th) = sh.measure(text, TEXT_SIZE, 400, Some(max_text_w));
            let bh = (th + BUBBLE_PAD_Y * 2.0 + 1.0).max(38.0);
            (bw, bh)
        }
        Role::Error => {
            let bw = (area_w - 4.0).max(80.0);
            let max_text_w = (bw - BUBBLE_PAD_X * 2.0).max(40.0);
            let (_, th) = sh.measure(&msg.text, TEXT_SIZE, 400, Some(max_text_w));
            let bh = (th + BUBBLE_PAD_Y * 2.0 + 1.0).max(36.0);
            (bw, bh)
        }
    }
}

fn measure_messages(sh: &Shared, messages: &[Message], area_w: f32, busy: bool) -> f32 {
    let mut y = 2.0;
    for (i, msg) in messages.iter().enumerate() {
        let (_, bh) = measure_bubble(sh, msg, area_w, busy && i + 1 == messages.len());
        y += bh + BUBBLE_GAP;
    }
    y
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    let mut head = a.cut_top(HEADER_H);
    a.cut_top(10.0);

    let mark = head.cut_left(20.0);
    super::marks::draw(ui.p, "gemini", mark.center(18.0, 18.0), c.accent);
    head.cut_left(8.0);

    // Right-side header controls: Settings, optional New chat, and Model picker.
    let settings_btn = head.cut_right(30.0).center(28.0, 28.0);
    ui.icon_button(settings_btn, g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Ai))).tip = Some(tr("Settings").into());

    if st.gemini.has_key && !st.gemini.messages.is_empty() {
        head.cut_right(4.0);
        let clear_btn = head.cut_right(30.0).center(28.0, 28.0);
        let tip = tr("New chat");
        ui.icon_button(clear_btn, g::DELETE, tip, Act::GeminiClear).tip = Some(tip.into());
    }

    if st.gemini.has_key {
        if let Some(model) = st.cfg.gemini.active_model() {
            head.cut_right(6.0);
            let mw = (ui.p.measure(model, 12.0, 600) + 34.0).min(head.w * 0.6).max(64.0);
            let pill_r = head.cut_right(mw).center(mw, 28.0);
            ui.plate(pill_r, 10.0, c.well);
            let mut inner = pill_r.inset(10.0, 0.0);
            ui.p.icon(g::DOWN, inner.cut_right(12.0), 10.0, c.dim);
            inner.cut_right(4.0);
            ui.text(model, inner, 12.0, 600, c.text);
            ui.spot(pill_r, tr("Model"), 10.0, Act::Open(What::Menu(Menu::GeminiModel))).tip = Some(model.into());
        }
    }

    head.cut_right(8.0);
    ui.text("Gemini", head, 15.0, 600, c.text);

    if !st.gemini.has_key {
        let mut box_a = a.center(a.w, 224.0);
        super::marks::draw(ui.p, "gemini", box_a.cut_top(40.0).center(34.0, 34.0), c.accent);
        box_a.cut_top(8.0);
        ui.center(tr("Add a Gemini API key"), box_a.cut_top(24.0), 15.0, 600, c.text);
        ui.center(tr("Saved encrypted on this PC"), box_a.cut_top(20.0), 12.5, 400, c.dim);
        box_a.cut_top(16.0);

        let mut row = box_a.cut_top(COMPOSER_H);
        let save_w = (ui.p.measure(tr("Save"), 13.0, 600) + 28.0).max(68.0);
        let save_r = row.cut_right(save_w);
        row.cut_right(8.0);
        let eye_r = row.cut_right(36.0).center(34.0, 34.0);
        row.cut_right(6.0);
        ui.field(row, Field::GeminiKey, tr("Paste API key"), Some(g::KEY), 13.5);
        let eye_glyph = if st.gemini.show_key { g::HIDE } else { g::SEE };
        ui.icon_button(eye_r, eye_glyph, tr("Show key"), Act::GeminiToggleKey);
        ui.button(save_r, None, tr("Save"), Kind::Primary, Act::Submit(Field::GeminiKey));

        box_a.cut_top(14.0);
        let link_w = (ui.p.measure(tr("Get an API key"), 12.5, 600) + 34.0).min(box_a.w);
        let link_r = box_a.cut_top(34.0).center(link_w, 34.0);
        ui.button(link_r, Some(g::LINK), tr("Get an API key"), Kind::Normal, Act::Url("https://aistudio.google.com/apikey".into()));
        return;
    }

    let Some(active_model) = st.cfg.gemini.active_model() else {
        let mut box_a = a.center(a.w, 224.0);
        super::marks::draw(ui.p, "gemini", box_a.cut_top(40.0).center(34.0, 34.0), c.accent);
        box_a.cut_top(8.0);
        ui.center(tr("Choose a model"), box_a.cut_top(24.0), 15.0, 600, c.text);
        ui.center(tr("Model ID from Google AI Studio"), box_a.cut_top(20.0), 12.5, 400, c.dim);
        box_a.cut_top(16.0);

        let mut row = box_a.cut_top(COMPOSER_H);
        let save_w = (ui.p.measure(tr("Save"), 13.0, 600) + 28.0).max(68.0);
        let save_r = row.cut_right(save_w);
        row.cut_right(8.0);
        ui.field(row, Field::GeminiModel, "gemini-2.5-flash", None, 13.5);
        ui.button(save_r, None, tr("Save"), Kind::Primary, Act::Submit(Field::GeminiModel));

        box_a.cut_top(14.0);
        let link_w = (ui.p.measure(tr("Browse models"), 12.5, 600) + 34.0).min(box_a.w);
        let link_r = box_a.cut_top(34.0).center(link_w, 34.0);
        ui.button(link_r, Some(g::LINK), tr("Browse models"), Kind::Normal, Act::Url("https://ai.google.dev/gemini-api/docs/models".into()));
        return;
    };

    let mut composer = a.cut_bottom(COMPOSER_H);
    a.cut_bottom(10.0);
    let action_r = composer.cut_right(COMPOSER_H);
    composer.cut_right(8.0);
    ui.field(composer, Field::GeminiPrompt, tr("Ask Gemini…"), None, 13.5);
    if st.gemini.busy {
        ui.plate(action_r, 14.0, c.well);
        ui.p.icon(g::STOP, action_r, 15.0, c.text);
        let label = tr("Stop");
        ui.spot(action_r, label, 14.0, Act::GeminiStop).tip = Some(label.into());
    } else {
        ui.p.fill(action_r, 14.0, c.accent);
        ui.p.icon(g::RIGHT, action_r, 15.0, c.on_accent);
        let label = tr("Send");
        ui.spot(action_r, label, 14.0, Act::GeminiSend).tip = Some(label.into());
    }

    if st.gemini.messages.is_empty() {
        let mut center = a.center(a.w - 32.0, 96.0);
        super::marks::draw(ui.p, "gemini", center.cut_top(36.0).center(30.0, 30.0), c.accent.alpha(0.85));
        center.cut_top(8.0);
        ui.center(tr("Ask Gemini anything"), center.cut_top(22.0), 14.0, 600, c.text);
        ui.center(active_model, center.cut_top(18.0), 12.0, 400, c.faint);
        return;
    }

    let total_h = measure_messages(ui.p.shared(), &st.gemini.messages, a.w, st.gemini.busy);
    ui.out.body = Some((a, total_h));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let a = ui.p.area();
    let sh = ui.p.shared();
    let mut y = 2.0;
    for (idx, msg) in st.gemini.messages.iter().enumerate() {
        let is_last = idx + 1 == st.gemini.messages.len();
        let (bw, bh) = measure_bubble(sh, msg, a.w, st.gemini.busy && is_last);
        let r = match msg.role {
            Role::User => rect(a.right() - bw - 4.0, y, bw, bh),
            Role::Model | Role::Error => rect(a.x, y, bw, bh),
        };
        if ui.p.sees(r) {
            match msg.role {
                Role::User => {
                    let fill = if c.edge.is_some() { c.raised } else { c.accent.alpha(0.22) };
                    ui.plate(r, 14.0, fill);
                    let tr_r = rect(r.x + BUBBLE_PAD_X, r.y + BUBBLE_PAD_Y, r.w - BUBBLE_PAD_X * 2.0, r.h - BUBBLE_PAD_Y * 2.0 + 2.0);
                    ui.p.text(&msg.text, tr_r, TextStyle { size: TEXT_SIZE, weight: 400, align: Align::Left, color: c.text, wrap: true });
                }
                Role::Model => {
                    ui.card(r);
                    let has_text = !msg.text.is_empty();
                    let text = if !has_text && st.gemini.busy && is_last { tr("Thinking…") } else { msg.text.as_str() };
                    let color = if has_text { c.text } else { c.dim };
                    let right_pad = if has_text { BUBBLE_PAD_X + COPY_SPACE } else { BUBBLE_PAD_X };
                    let tr_r = rect(r.x + BUBBLE_PAD_X, r.y + BUBBLE_PAD_Y, r.w - BUBBLE_PAD_X - right_pad, r.h - BUBBLE_PAD_Y * 2.0 + 2.0);
                    ui.p.text(text, tr_r, TextStyle { size: TEXT_SIZE, weight: 400, align: Align::Left, color, wrap: true });
                    if has_text {
                        let btn = rect(r.right() - 32.0, r.y + 5.0, 26.0, 26.0);
                        let tip = tr("Copy");
                        ui.icon_button(btn, g::COPY, tip, Act::GeminiCopy(idx)).tip = Some(tip.into());
                    }
                }
                Role::Error => {
                    ui.plate(r, 14.0, c.bad.alpha(0.18));
                    let tr_r = rect(r.x + BUBBLE_PAD_X, r.y + BUBBLE_PAD_Y, r.w - BUBBLE_PAD_X * 2.0, r.h - BUBBLE_PAD_Y * 2.0 + 2.0);
                    ui.p.text(&msg.text, tr_r, TextStyle { size: TEXT_SIZE, weight: 400, align: Align::Left, color: c.bad, wrap: true });
                }
            }
        }
        y += bh + BUBBLE_GAP;
    }
}
