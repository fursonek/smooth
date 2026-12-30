//! The bar's wallpaper picker. Browsing never changes the desktop.
use crate::state::Act;
use crate::ui::{g, Ctx, Kind, Role, Ui};
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::util::file_stem;

const PAD: f32 = 16.0;
const FOOT: f32 = 40.0;

pub fn size(ctx: Ctx) -> (f32, f32) {
    let width = (ctx.w - 32.0).min(844.0);
    (width, (width * 0.18 + 82.0).min(ctx.h - 100.0))
}

/// The centre opens to landscape, the neighbours narrow into swatches. Interpolate
/// both edges together so the gaps stay open even halfway through a step.
fn card(strip: Rect, offset: f32) -> Rect {
    let d = offset.abs();
    let mix = |a: f32, b: f32, c: f32, end: f32| {
        if d <= 1.0 {
            a + (b - a) * d
        } else if d <= 2.0 {
            b + (c - b) * (d - 1.0)
        } else {
            c + (end - c) * (d - 2.0) * 2.0
        }
    };
    let x = mix(0.0, 0.265, 0.433, 0.5) * strip.w * offset.signum();
    let w = mix(0.32, 0.184, 0.128, 0.0) * strip.w;
    let h = mix(1.0, 0.86, 0.72, 0.62) * strip.h;
    strip.center(w, h).offset(x, 0.0)
}

fn tool(ui: &mut Ui, r: Rect, glyph: char, label: &str, act: Act) {
    ui.icon_button(r, glyph, label, act).tip = Some(label.to_owned());
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut strip = ui.p.area().inset(PAD, 10.0);
    let mut row = strip.cut_bottom(FOOT);
    strip.cut_bottom(10.0);
    strip.cut_top(6.0);
    let folder = smooth_platform::wallpaper::folder(&st.cfg.look.wallpaper_folder);
    let path_label = folder.to_string_lossy();
    let choose = tr("Choose folder");
    let import = tr("Import wallpaper");
    let n = st.wallpapers.len();
    let selected = st.wall_wheel.index(n);
    if st.wall_importing {
        ui.empty(strip, g::PICTURE, tr("Importing wallpaper…"), &path_label);
        return;
    }
    if n == 0 {
        let title = if st.wall_loading {
            tr("Wallpaper folder")
        } else if st.wall_unavailable {
            tr("Folder unavailable")
        } else {
            tr("No wallpapers in this folder")
        };
        ui.empty(strip, g::FOLDER, title, &path_label);
        let w = |s| ui.p.measure(s, 13.0, 600).ceil() + 48.0;
        let (left, right) = (w(choose), w(import));
        if left + right + 10.0 <= row.w {
            let mut buttons = row.center(left + right + 10.0, 34.0);
            ui.button(buttons.cut_left(left), Some(g::FOLDER), choose, Kind::Normal, Act::PickWallpaperFolder);
            ui.button(buttons.cut_right(right), Some(g::ADD), import, Kind::Primary, Act::ImportWallpaper);
        } else {
            tool(ui, row.center(FOOT, FOOT).offset(-24.0, 0.0), g::FOLDER, choose, Act::PickWallpaperFolder);
            tool(ui, row.center(FOOT, FOOT).offset(24.0, 0.0), g::ADD, import, Act::ImportWallpaper);
        }
        return;
    }
    let button = ui.icon_button(row.cut_left(FOOT), g::FOLDER, choose, Act::PickWallpaperFolder);
    button.detail = path_label.into_owned();
    button.tip = Some(format!("{choose} · {}", button.detail));
    tool(ui, row.cut_left(FOOT), g::ADD, import, Act::ImportWallpaper);
    tool(ui, row.cut_left(FOOT), g::SETTINGS, tr("Personalisation"), Act::Url("ms-settings:personalization-background".into()));
    let Some(path) = st.wallpapers.get(selected) else {
        return;
    };
    let apply = Act::Wallpaper(path.clone());
    for (i, offset) in st.wall_wheel.visible(n) {
        let r = card(strip, offset);
        if r.w < 2.0 {
            continue;
        }
        let p = &st.wallpapers[i];
        let d = offset.abs();
        let radius = 13.0f32.min(r.w * 0.5);
        let alpha = (1.0 - d.min(2.0) * 0.14) * ((2.5 - d) * 2.0).min(1.0);
        ui.p.fill(r, radius, c.well);
        if let Some(b) = st.icon(&format!("wall:{p}")) {
            ui.p.image(&b, r, radius, alpha);
        } else if r.w > 36.0 {
            ui.p.icon(g::PICTURE, r, 22.0, c.faint);
        }
        ui.p.stroke(r, radius, 1.0, if c.dark { Color::WHITE } else { Color::BLACK }.alpha(0.12));
        if d < 1.0 {
            ui.p.stroke(r.inset(-4.0, -4.0), radius + 4.0, 2.0, c.accent.alpha(1.0 - d));
        }
        if r.w < 36.0 {
            continue;
        }
        if p.eq_ignore_ascii_case(&st.wall_current) {
            let b = rect(r.right() - 32.0, r.y + 8.0, 24.0, 24.0);
            ui.p.fill(b, 12.0, Color::BLACK.alpha(0.64));
            ui.p.icon(g::CHECK, b, 12.0, Color::WHITE);
        }
        let act = if i == selected { apply.clone() } else { Act::BrowseWallpaper(st.wall_wheel.distance(i, n)) };
        let spot = ui.spot(r, &file_stem(p), radius, act);
        spot.role = Role::Radio(i == selected);
        spot.detail = p.clone();
    }
    let label = tr("Choose");
    let width = ui.p.measure(label, 13.0, 600).ceil() + 48.0;
    ui.button(row.cut_right(width).inset(0.0, 3.0), Some(g::CHECK), label, Kind::Primary, apply);
    if row.w > 270.0 {
        ui.center(&format!("{} / {n}", selected + 1), row.cut_right(78.0), 12.0, 500, c.dim);
    }
    let name = file_stem(path);
    let half = (strip.cx() - row.x).min(row.right() - strip.cx()).max(0.0);
    let mut caption = rect(strip.cx() - half, row.y, half * 2.0, row.h);
    if n > 1 && caption.w >= 100.0 {
        caption = caption.center(caption.w.min(strip.w * 0.34).max(100.0), FOOT);
        ui.icon_button(caption.cut_left(FOOT), g::LEFT, tr("Previous"), Act::BrowseWallpaper(-1));
        ui.icon_button(caption.cut_right(FOOT), g::RIGHT, tr("Next"), Act::BrowseWallpaper(1));
    }
    if caption.w > 30.0 {
        ui.center(&name, caption, 13.5, 600, c.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fit_without_overlapping_during_a_turn() {
        let a = rect(16.0, 16.0, 812.0, 150.0);
        for k in -250..=150 {
            let offset = k as f32 / 100.0;
            let (r, next) = (card(a, offset), card(a, offset + 1.0));
            assert!(r.x >= a.x && next.right() <= a.right() + 0.01);
            assert!(r.right() <= next.x, "{offset}");
        }
    }
}
