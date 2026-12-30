//! A folder of the bar: its name, and the apps in it to start them or bring them forward.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::rect;

const COLS: usize = 4;
const HEADER: f32 = 36.0;
const PAD: f32 = 12.0;

pub fn size(st: &State, ctx: Ctx, id: u32) -> (f32, f32) {
    let n = st.in_folder(id, ctx.monitor).len().max(1);
    // Room for the name also above two apps.
    let w = n.clamp(3, COLS) as f32 * APP_W + 2.0 * PAD;
    (w, (n.div_ceil(COLS) as f32 * APP_H + HEADER + 4.0 + 2.0 * PAD).min(ctx.h - 90.0))
}

pub fn draw(ui: &mut Ui, id: u32) {
    let st = ui.st;
    let Some(f) = st.bar_folder(id) else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let header = a.cut_top(HEADER);
    if st.field == Some(Field::FolderName) && st.naming == Some(id) {
        ui.field(header.inset(8.0, 0.0), Field::FolderName, tr("Folder name"), None, 15.0);
    } else {
        let title = header.center((ui.p.measure(&f.name, 15.0, 600) + 32.0).clamp(72.0, header.w), 30.0);
        let s = ui.spot(title, &f.name, 11.0, Act::NameBarFolder(id));
        s.alt = Act::Open(What::Menu(Menu::BarFolder(id)));
        s.tip = Some(tr("Rename").into());
        ui.center(&f.name, title.inset(8.0, 0.0), 15.0, 600, ui.c.text);
    }
    a.cut_top(4.0);
    ui.out.body = Some((a, st.in_folder(id, ui.ctx.monitor).len().div_ceil(COLS) as f32 * APP_H));
}

pub fn body(ui: &mut Ui, id: u32) {
    let st = ui.st;
    let mut a = ui.p.area();
    for row in st.in_folder(id, ui.ctx.monitor).chunks(COLS) {
        let line = a.cut_top(APP_H);
        let from = line.cx() - row.len() as f32 * APP_W / 2.0;
        for (i, t) in row.iter().enumerate() {
            let menu = Act::Open(What::Menu(Menu::App(t.id.clone())));
            let r = rect(from + i as f32 * APP_W, line.y, APP_W, APP_H);
            super::widgets::app_tile(ui, r, t, &st.app_name(&t.id), Act::App(t.id.clone()), menu);
        }
    }
}
