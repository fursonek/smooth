//! Windows Mouse Cursor Theme Manager view, styled with Smooth's glass design system.
//! Includes live animated `.ani` previewing and an enlarged preview card for the selected role.
use crate::state::*;
use crate::ui::*;
use smooth_core::cursors::CursorRole;
use smooth_core::i18n::tr;
use smooth_core::rect;

pub const W: f32 = 980.0;
pub const H: f32 = 660.0;
const NAV: f32 = 236.0;
const ROLE_COLS: usize = 2;
const ROLE_H: f32 = 76.0;

pub fn size(_st: &State, ctx: Ctx) -> (f32, f32) {
    (W.min((ctx.w - 28.0).max(520.0)), H.min((ctx.h - 86.0).max(380.0)))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let cs = &st.cursors;
    let mut a = ui.p.area();

    // Left sidebar: Saved theme library + Restore Defaults.
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut brand = nav.cut_top(40.0);
    brand.cut_left(8.0);
    ui.p.icon(g::BRUSH, brand.cut_left(20.0), 17.0, c.accent);
    brand.cut_left(9.0);
    ui.text(tr("Cursor Themes"), brand, 15.0, 600, c.text);
    nav.cut_top(6.0);

    ui.button(nav.cut_top(34.0), Some(g::ADD), "New theme", Kind::Normal, Act::CursorNewDraft);
    nav.cut_top(12.0);

    let restore = nav.cut_bottom(34.0);
    ui.button(restore, Some(g::RESTART), "Restore defaults", Kind::Normal, Act::CursorRestoreDefaults);
    nav.cut_bottom(8.0);

    ui.text("Library", nav.cut_top(22.0).inset(6.0, 0.0), 11.0, 600, c.faint);
    if cs.library.themes.is_empty() {
        ui.para("No saved themes yet. Import .cur or .ani files to create one.", nav.cut_top(60.0).inset(6.0, 4.0), 11.5, c.faint);
    } else {
        for t in &cs.library.themes {
            let r = nav.cut_top(50.0).inset(0.0, 2.0);
            let editing = cs.editing_id.as_deref() == Some(&t.id);
            let active = cs.library.active_id.as_deref() == Some(&t.id);
            ui.p.fill(r, 10.0, if editing { c.well } else { c.card });
            if active {
                ui.p.stroke(r, 10.0, 1.0, c.accent.alpha(0.65));
            }
            ui.spot(r, &t.name, 10.0, Act::CursorSelectTheme(t.id.clone())).role = Role::Radio(editing);
            let mut q = r.inset(11.0, 7.0);
            let mut top_l = q.cut_top(18.0);
            if active {
                let badge = top_l.cut_right(44.0).center(42.0, 16.0);
                ui.p.fill(badge, 8.0, c.accent.alpha(0.22));
                ui.center("Active", badge, 9.5, 600, c.accent);
            }
            ui.text(&t.name, top_l, 12.5, if editing { 600 } else { 400 }, c.text);
            let sub = format!("{}/{} roles", t.assigned_count(), CursorRole::ALL.len());
            ui.text(&sub, q, 11.0, 400, c.faint);
        }
    }

    // Divider.
    ui.p.fill(rect(a.x, a.y + 14.0, 1.0, a.h - 28.0), 0.0, c.line);
    let mut main = a.inset(20.0, 14.0);

    // Header.
    let mut head = main.cut_top(38.0);
    ui.icon_button(head.cut_right(32.0).center(30.0, 30.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(8.0);
    ui.button(head.cut_right(130.0).center(126.0, 32.0), Some(g::FOLDER), "Import folder…", Kind::Normal, Act::CursorImportFolder);
    head.cut_right(6.0);
    ui.button(head.cut_right(124.0).center(120.0, 32.0), Some(g::ADD), "Import files…", Kind::Normal, Act::CursorImportFiles);
    head.cut_right(10.0);

    let title = if let Some(id) = &cs.editing_id {
        cs.library.themes.iter().find(|t| &t.id == id).map_or("Edit theme", |t| t.name.as_str())
    } else {
        "New cursor theme"
    };
    ui.text(title, head.cut_top(22.0), 18.0, 600, c.text);
    let sub = if cs.auto_matched > 0 {
        format!("{} of {} roles mapped · {} auto-detected", cs.draft_roles.len(), CursorRole::ALL.len(), cs.auto_matched)
    } else {
        format!("{} of {} roles mapped · Drag & drop .cur / .ani or folders", cs.draft_roles.len(), CursorRole::ALL.len())
    };
    ui.text(&sub, head, 11.5, 400, c.dim);
    main.cut_top(10.0);

    // Inline delete confirmation or notice banner.
    if let Some(del_id) = &cs.delete_confirm {
        let mut b = main.cut_top(40.0);
        ui.p.fill(b, 11.0, c.bad.alpha(0.14));
        ui.p.stroke(b, 11.0, 1.0, c.bad.alpha(0.45));
        b = b.inset(12.0, 6.0);
        ui.button(b.cut_right(68.0), None, tr("Cancel"), Kind::Normal, Act::CursorDeleteCancel);
        b.cut_right(6.0);
        ui.button(b.cut_right(76.0), Some(g::DELETE), tr("Delete"), Kind::Primary, Act::CursorDeleteConfirm);
        b.cut_right(8.0);
        let tname = cs.library.themes.iter().find(|t| &t.id == del_id).map_or("this theme", |t| t.name.as_str());
        ui.text(&format!("Delete \"{tname}\" and its stored cursor files?"), b, 12.0, 600, c.text);
        main.cut_top(8.0);
    } else if let Some((msg, is_err)) = &cs.notice {
        let col = if *is_err { c.bad } else { c.good };
        let mut b = main.cut_top(34.0);
        ui.p.fill(b, 10.0, col.alpha(0.14));
        b = b.inset(12.0, 0.0);
        ui.icon_button(b.cut_right(26.0).center(24.0, 24.0), g::CLOSE, "Dismiss", Act::CursorDismissBanner);
        ui.text(msg, b, 12.0, 600, col);
        main.cut_top(8.0);
    }

    // Theme metadata + Selected Role Enlarged Animated Preview side-by-side.
    let mut top_row = main.cut_top(96.0);
    let mut spotlight = top_row.cut_right(252.0);
    top_row.cut_right(10.0);

    ui.card(spotlight);
    spotlight = spotlight.inset(12.0, 10.0);
    let sel_role = cs.selected_role.unwrap_or(CursorRole::Arrow);
    let big_box = spotlight.cut_left(74.0).center(72.0, 72.0);
    ui.p.fill(big_box, 12.0, c.well);
    ui.p.stroke(big_box, 12.0, 1.0, c.line);
    spotlight.cut_left(10.0);
    if let Some(path) = cs.draft_roles.get(&sel_role) {
        if let Some(bmp) = cs.preview(path) {
            ui.p.image_fit(&bmp, big_box.inset(8.0, 8.0), 1.0);
        } else {
            ui.p.icon(g::PICKER, big_box, 24.0, c.accent);
        }
        ui.text(sel_role.label(), spotlight.cut_top(20.0), 12.5, 600, c.text);
        ui.text(&smooth_core::explorer::file_name(path), spotlight.cut_top(16.0), 10.5, 400, c.dim);
        let meta = if let Some((count, avg_ms)) = cs.frame_info(path) {
            if count > 1 { format!("Animated · {count} frames ({avg_ms} ms)") } else { "Static cursor (.cur)".into() }
        } else {
            "Preview loaded".into()
        };
        ui.text(&meta, spotlight, 10.5, 600, c.accent);
    } else {
        ui.p.icon(g::PICKER, big_box, 22.0, c.faint);
        ui.text(sel_role.label(), spotlight.cut_top(20.0), 12.5, 600, c.text);
        ui.text("Unassigned", spotlight.cut_top(16.0), 11.0, 400, c.faint);
        ui.text("Uses Windows default", spotlight, 10.0, 400, c.faint);
    }

    ui.card(top_row);
    let mut meta = top_row.inset(14.0, 12.0);
    let mut fields = meta.cut_top(32.0);
    let name_w = (fields.w * 0.44).max(140.0);
    ui.field(fields.cut_left(name_w), Field::CursorName, "Theme name", None, 12.5);
    fields.cut_left(10.0);
    ui.field(fields, Field::CursorDesc, "Description (optional)", None, 12.5);
    meta.cut_top(10.0);

    let mut acts = meta;
    ui.button(acts.cut_right(112.0), Some(g::CHECK), "Apply theme", Kind::Primary, Act::CursorApplyCurrent);
    acts.cut_right(8.0);
    ui.button(acts.cut_right(94.0), None, "Save theme", Kind::Normal, Act::CursorSaveTheme);
    if let Some(id) = &cs.editing_id {
        acts.cut_right(8.0);
        ui.button(acts.cut_right(82.0), None, "Duplicate", Kind::Normal, Act::CursorDuplicateTheme(id.clone()));
        acts.cut_right(8.0);
        ui.button(acts.cut_right(70.0), Some(g::DELETE), tr("Delete"), Kind::Normal, Act::CursorDeleteAsk(id.clone()));
    }
    if cs.busy {
        ui.text("Working…", acts, 12.0, 400, c.accent);
    }

    main.cut_top(12.0);
    let rows = CursorRole::ALL.len().div_ceil(ROLE_COLS);
    ui.out.body = Some((main, rows as f32 * ROLE_H + 8.0));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let cs = &st.cursors;
    let mut a = ui.p.area();
    let sel_role = cs.selected_role.unwrap_or(CursorRole::Arrow);

    for chunk in CursorRole::ALL.chunks(ROLE_COLS) {
        let row = a.cut_top(ROLE_H);
        for (&role, cell) in chunk.iter().zip(row.columns(ROLE_COLS, 10.0)) {
            let r = cell.inset(0.0, 4.0);
            let is_sel = role == sel_role;
            ui.card(r);
            if is_sel {
                ui.p.stroke(r, 14.0, 1.2, c.accent.alpha(0.75));
            }
            ui.spot(r, role.label(), 14.0, Act::CursorSelectRole(role)).glow = None;
            let mut q = r.inset(10.0, 8.0);

            let pbox = q.cut_left(50.0).center(48.0, 48.0);
            ui.p.fill(pbox, 10.0, c.well);
            ui.p.stroke(pbox, 10.0, 1.0, c.line);

            let assigned = cs.draft_roles.get(&role);
            if let Some(path) = assigned {
                if let Some(bmp) = cs.preview(path) {
                    ui.p.image_fit(&bmp, pbox.inset(5.0, 5.0), 1.0);
                } else {
                    ui.p.icon(g::PICKER, pbox, 18.0, c.accent);
                }
            } else {
                ui.p.icon(g::PICKER, pbox, 16.0, c.faint);
            }

            q.cut_left(10.0);
            let mut btns = q.cut_right(if assigned.is_some() { 94.0 } else { 64.0 });
            if assigned.is_some() {
                ui.icon_button(btns.cut_right(26.0).center(26.0, 26.0), g::CLOSE, "Clear role", Act::CursorClearRole(role));
                btns.cut_right(4.0);
            }
            ui.button(btns.center(btns.w, 28.0), None, "Choose", Kind::Normal, Act::CursorAssignFile(role));
            q.cut_right(6.0);

            let mut top_l = q.cut_top(22.0);
            if let Some(path) = assigned {
                let is_ani = path.to_ascii_lowercase().ends_with(".ani");
                let badge = top_l.cut_right(34.0).center(32.0, 16.0);
                ui.p.fill(badge, 6.0, if is_ani { c.accent.alpha(0.22) } else { c.track });
                ui.center(if is_ani { "ANI" } else { "CUR" }, badge, 9.0, 600, if is_ani { c.accent } else { c.dim });
            } else {
                let badge = top_l.cut_right(50.0).center(48.0, 16.0);
                ui.p.fill(badge, 6.0, c.track.alpha(0.7));
                ui.center("DEFAULT", badge, 8.5, 600, c.faint);
            }
            ui.text(role.label(), top_l, 12.5, 600, c.text);
            let sub = assigned.map(|p| smooth_core::explorer::file_name(p)).unwrap_or_else(|| "Unassigned (Windows default)".into());
            ui.text(&sub, q, 11.0, 400, if assigned.is_some() { c.dim } else { c.faint });
        }
    }
}
