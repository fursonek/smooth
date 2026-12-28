//! Небольшие флаги без emoji, шрифтовых зависимостей и внешних файлов.
use crate::state::Act;
use crate::ui::{Role, Ui};
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::keyboard::{Flag, Layout};
pub const WIDTH: f32 = 36.0;
pub fn draw(ui: &mut Ui, r: Rect, layout: &Layout) {
    let a = rect(r.x + (r.w - 24.0) / 2.0, (r.h - 16.0) / 2.0, 24.0, 16.0);
    let white = rgb(0xffffff);
    let red = rgb(0xc8102e);
    let blue = rgb(0x21468b);
    match layout.flag {
        Flag::Russia => {
            for (i, col) in [white, rgb(0x0039a6), rgb(0xd52b1e)].into_iter().enumerate() {
                ui.p.fill(rect(a.x, a.y + a.h * i as f32 / 3.0, a.w, a.h / 3.0), 0.0, col);
            }
        }
        Flag::UnitedStates => {
            ui.p.fill(a, 0.0, white);
            for i in (0..13).step_by(2) {
                ui.p.fill(rect(a.x, a.y + a.h * i as f32 / 13.0, a.w, a.h / 13.0), 0.0, rgb(0xb31942));
            }
            let canton = rect(a.x, a.y, a.w * 0.4, a.h * 7.0 / 13.0);
            ui.p.fill(canton, 0.0, rgb(0x0a3161));
            for row in 0..9 {
                let columns = if row % 2 == 0 { 6 } else { 5 };
                for col in 0..columns {
                    let x = (col as f32 + if columns == 6 { 0.5 } else { 1.0 }) * canton.w / 6.0;
                    ui.p.circle(canton.x + x, canton.y + (row as f32 + 0.5) * canton.h / 9.0, 0.28, white);
                }
            }
        }
        Flag::UnitedKingdom => {
            ui.p.fill(a, 0.0, blue);
            // Диагонали составлены из узких полос и не зависят от наличия шрифта флагов.
            for x in 0..24 {
                let y = x as f32 * a.h / a.w;
                for yy in [y, a.h - y] {
                    ui.p.fill(rect(a.x + x as f32, a.y + (yy - 1.6).max(0.0), 1.0, 3.2f32.min(a.h - (yy - 1.6).max(0.0))), 0.0, white);
                    ui.p.fill(rect(a.x + x as f32, a.y + (yy - 0.65).max(0.0), 1.0, 1.3f32.min(a.h - (yy - 0.65).max(0.0))), 0.0, red);
                }
            }
            ui.p.fill(rect(a.x + a.w * 0.4, a.y, a.w * 0.2, a.h), 0.0, white);
            ui.p.fill(rect(a.x, a.y + a.h * 0.35, a.w, a.h * 0.3), 0.0, white);
            ui.p.fill(rect(a.x + a.w * 0.45, a.y, a.w * 0.1, a.h), 0.0, red);
            ui.p.fill(rect(a.x, a.y + a.h * 0.42, a.w, a.h * 0.16), 0.0, red);
        }
        Flag::Other => ui.center(&layout.code, a, 12.0, 600, ui.c.text),
    }
    if layout.flag != Flag::Other {
        ui.p.stroke(a, 1.0, 0.6, Color::WHITE.alpha(0.35));
    }
    let label = tr("Keyboard layout: {} ({})").replacen("{}", &layout.name, 1).replacen("{}", &layout.code, 1);
    let spot = ui.spot(rect(r.x, 4.0, r.w, r.h - 8.0), &label, 0.0, Act::None);
    spot.role = Role::Text;
    spot.glow = None;
    spot.detail = layout.code.clone();
    spot.tip = Some(label);
}
