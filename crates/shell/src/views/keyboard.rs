//! Раскладка в строке состояния. Флаги рисуются без шрифтовых зависимостей и внешних файлов.
use crate::state::Act;
use crate::ui::{Role, Ui};
use smooth_core::color::{rgb, Color};
use smooth_core::config::KeyboardIndicator;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::keyboard::{Flag, Layout};

pub const WIDTH: f32 = 36.0;

pub fn label(layout: &Layout) -> String {
    tr("Keyboard layout: {} ({})").replacen("{}", &layout.name, 1).replacen("{}", &layout.code, 1)
}

pub fn draw(ui: &mut Ui, r: Rect, layout: &Layout) {
    let a = rect(r.x + (r.w - 24.0) / 2.0, (r.h - 16.0) / 2.0, 24.0, 16.0);
    let white = rgb(0xffffff);
    let red = rgb(0xc8102e);
    let blue = rgb(0x21468b);
    // Для языков без собственного рисунка и в текстовом режиме показываем код Windows.
    let flag = if ui.st.cfg.bar.keyboard_indicator == KeyboardIndicator::Flag { layout.flag } else { Flag::Other };
    match flag {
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
        Flag::Other => ui.center(&layout.code, r, 12.0, 600, ui.c.text),
    }
    if flag != Flag::Other {
        ui.p.stroke(a, 1.0, 0.6, Color::WHITE.alpha(0.35));
    }
    let label = label(layout);
    let spot = ui.spot(rect(r.x, 4.0, r.w, r.h - 8.0), &label, 0.0, Act::None);
    spot.role = Role::Text;
    spot.glow = None;
    spot.detail = layout.code.clone();
    spot.tip = Some(label);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Page, State};
    use crate::ui::{Ctx, Spot};
    use crate::views::{bar, settings};
    use smooth_compose::Gfx;
    use smooth_core::config::{Config, Island};
    use smooth_platform::util::SystemLook;
    use windows::Win32::System::WinRT::*;

    #[test]
    fn layout_sync_redraws_flag_text_and_tooltip_in_place() {
        use crate::state::What;
        use crate::views::{topic, topics};
        assert_ne!(topics(&What::Island(Island::Status)) & topic::KEYBOARD, 0);
        assert_eq!(topics(&What::Island(Island::Apps)) & topic::KEYBOARD, 0);
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = Gfx::new().unwrap();
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let look = SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Config::default(), look);
        let frame = |st: &State, code: &str| {
            let (w, h) = bar::size(st, &gfx.shared, ctx, Island::Status);
            gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let mut ui = Ui::new(p, st, ctx);
                bar::draw(&mut ui, Island::Status);
                let spot = ui.out.spots.iter().find(|s| s.role == Role::Text).unwrap();
                assert_eq!(spot.detail, code);
                assert!(spot.label.contains(code));
                assert_eq!(spot.tip.as_ref(), Some(&spot.label));
            })
            .unwrap()
        };
        // Не меняем фокус и не пересоздаём состояние панели между переключениями.
        for mode in [KeyboardIndicator::Flag, KeyboardIndicator::Text] {
            st.cfg.bar.keyboard_indicator = mode;
            st.keyboard = smooth_platform::keyboard::from_language_id(0x0419);
            let ru = frame(&st, "RU");
            st.keyboard = st.keyboard.updated(0x0409).unwrap();
            assert!(frame(&st, "EN") != ru);
            st.keyboard = st.keyboard.updated(0x0419).unwrap();
            assert!(frame(&st, "RU") == ru);
        }
    }

    // Создаём настоящие элементы меню и панели без перехвата рабочего стола Windows.
    #[test]
    fn menu_changes_the_indicator_and_releases_its_space_when_hidden() {
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        let gfx = Gfx::new().unwrap();
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let look = SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Config::parse("[bar]\nedge = 'top'\npins = ['editor', 'mail']"), look);
        st.keyboard = smooth_platform::keyboard::from_language_id(0x0419);
        let width = bar::size(&st, &gfx.shared, ctx, Island::Status).0;
        let config_path = std::env::temp_dir().join(format!("smooth-indicator-{}.toml", std::process::id()));
        let mut expected = st.cfg.clone();
        let controls = |st: &State| {
            let mut buttons: Vec<Spot> = Vec::new();
            gfx.offscreen(612, 620, 1.0, |p| {
                let mut ui = Ui::new(p, st, ctx);
                settings::body(&mut ui, Page::Bar);
                buttons = ui.out.spots.into_iter().filter(|s| s.detail == tr("Keyboard layout")).collect();
            })
            .unwrap();
            buttons
        };
        use KeyboardIndicator::{Flag, Hidden, Text};
        for (index, label, mode) in [(1, "Text", Text), (2, "Hide", Hidden), (0, "Flag", Flag)] {
            let buttons = controls(&st);
            assert_eq!(buttons.len(), 3);
            assert_eq!(buttons[index].label, tr(label));
            let Act::Set(change) = &buttons[index].act else { panic!("missing layout action") };
            change(&mut st.cfg);
            expected.bar.keyboard_indicator = mode;
            assert_eq!(st.cfg, expected);
            st.cfg.save(&config_path).unwrap();
            st.cfg = Config::load(&config_path);
            assert_eq!(st.cfg, expected);
            for (i, button) in controls(&st).iter().enumerate() {
                assert_eq!(button.role, Role::Radio(i == index));
            }
            let (w, h) = bar::size(&st, &gfx.shared, ctx, Island::Status);
            assert_eq!(w, if mode == Hidden { width - WIDTH } else { width });
            gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                bar::draw(&mut ui, Island::Status);
                let mut spots = ui.out.spots.iter().filter(|s| s.role == Role::Text);
                if mode != Hidden {
                    let spot = spots.next().unwrap();
                    assert_eq!(spot.detail, "RU");
                    assert_eq!(spot.tip.as_ref(), Some(&spot.label));
                    assert_eq!(spot.r.w, WIDTH);
                }
                assert!(spots.next().is_none());
            })
            .unwrap();
        }
        std::fs::remove_file(config_path).unwrap();
    }
}
