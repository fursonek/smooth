//! Native Rust File Explorer view, styled with Smooth's glass design system.
//! Uses Nano Banana soft-glass file icons, native Windows thumbnails, and live BFS disk search.
use crate::file_icons::{self, FileIcon};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::explorer::{
    breadcrumbs, file_category, file_name, format_bytes, format_modified, ClipboardOp, EntryKind, FilesPopup, ShortcutKind, SortKey, SortOrder, ViewMode,
};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub const W: f32 = 1020.0;
pub const H: f32 = 660.0;
const NAV: f32 = 220.0;
const ROW_H: f32 = 40.0;
const GRID_COLS: usize = 5;
const GRID_H: f32 = 112.0;
const PROPS_W: f32 = 264.0;

pub fn size(_st: &State, ctx: Ctx) -> (f32, f32) {
    (W.min((ctx.w - 28.0).max(520.0)), H.min((ctx.h - 86.0).max(380.0)))
}

fn shortcut_glyph(k: ShortcutKind) -> char {
    match k {
        ShortcutKind::Home => g::HOME,
        ShortcutKind::Desktop => g::SCREEN,
        ShortcutKind::Documents => g::FILE,
        ShortcutKind::Downloads => g::DOWNLOAD,
        ShortcutKind::Pictures => g::PICTURE,
        ShortcutKind::Music => g::HEADPHONES,
        ShortcutKind::Videos => g::PLAY,
    }
}

fn draw_file_icon(ui: &Ui, icon: FileIcon, r: Rect, opacity: f32) {
    if let Some(bmp) = file_icons::get(icon) {
        ui.p.image_fit(&bmp, r, opacity);
    } else {
        let gl = match icon {
            FileIcon::Folder => g::FOLDER,
            FileIcon::Drive => g::DISK,
            FileIcon::Image => g::PICTURE,
            FileIcon::Video => g::PLAY,
            FileIcon::Audio => g::HEADPHONES,
            FileIcon::Code => g::CODE,
            FileIcon::Text => g::TEXT,
            _ => g::FILE,
        };
        ui.p.icon(gl, r, r.h.min(r.w) * 0.72, ui.c.dim.alpha(opacity));
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let f = &st.files;
    let mut a = ui.p.area();

    // Left sidebar: Shortcuts + Drives (with Nano Banana drive artwork).
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut brand = nav.cut_top(40.0);
    brand.cut_left(6.0);
    draw_file_icon(ui, FileIcon::Folder, brand.cut_left(22.0).center(20.0, 20.0), 1.0);
    brand.cut_left(9.0);
    ui.text(tr("File Explorer"), brand, 15.0, 600, c.text);
    nav.cut_top(4.0);

    ui.text(tr("Quick access"), nav.cut_top(22.0).inset(8.0, 0.0), 11.0, 600, c.faint);
    for sc in &f.shortcuts {
        let r = nav.cut_top(31.0).inset(0.0, 1.0);
        let active = f.path.eq_ignore_ascii_case(&sc.path);
        if active {
            ui.p.fill(r, 9.0, c.well);
        }
        ui.spot(r, &sc.name, 9.0, Act::FilesGo(sc.path.clone())).role = Role::Radio(active);
        let mut q = r.inset(9.0, 0.0);
        ui.p.icon(shortcut_glyph(sc.kind), q.cut_left(16.0), 13.5, if active { c.accent } else { c.dim });
        q.cut_left(9.0);
        ui.text(&sc.name, q, 12.5, if active { 600 } else { 400 }, c.text);
    }

    if !f.favorites.is_empty() {
        nav.cut_top(8.0);
        ui.text("Favorites", nav.cut_top(20.0).inset(8.0, 0.0), 11.0, 600, c.faint);
        for fav in &f.favorites {
            let r = nav.cut_top(28.0).inset(0.0, 1.0);
            let active = f.path.eq_ignore_ascii_case(fav);
            if active {
                ui.p.fill(r, 8.0, c.well);
            }
            let lbl = {
                let n = file_name(fav);
                if n.is_empty() { fav.clone() } else { n }
            };
            let s = ui.spot(r, &lbl, 8.0, Act::FilesGo(fav.clone()));
            s.role = Role::Radio(active);
            s.alt = Act::FilesToggleFavorite(fav.clone());
            s.tip = Some(format!("{fav} (right-click to unpin)"));
            let mut q = r.inset(9.0, 0.0);
            ui.p.icon(g::PIN, q.cut_left(15.0), 12.0, c.accent);
            q.cut_left(8.0);
            ui.text(&lbl, q, 12.0, if active { 600 } else { 400 }, c.text);
        }
    }

    nav.cut_top(10.0);
    ui.text(tr("Drives"), nav.cut_top(22.0).inset(8.0, 0.0), 11.0, 600, c.faint);
    for d in &f.drives {
        let has_space = d.ready && d.total_bytes > 0;
        let card_h = if has_space { 76.0 } else { 40.0 };
        let r = nav.cut_top(card_h).inset(0.0, 2.0);
        let active = f.path.eq_ignore_ascii_case(&d.root);
        ui.p.fill(r, 10.0, if active { c.well } else { c.card.alpha(0.65) });
        if active {
            ui.p.stroke(r, 10.0, 1.0, c.accent.alpha(0.45));
        }
        let name = d.display_name();
        let spot = ui.spot(r, &name, 10.0, Act::FilesGo(d.root.clone()));
        spot.role = Role::Radio(active);
        if !d.ready {
            spot.tip = Some("Drive unavailable".into());
        }
        let mut q = r.inset(9.0, 7.0);
        let mut top = q.cut_top(19.0);
        draw_file_icon(ui, FileIcon::Drive, top.cut_left(18.0).center(17.0, 17.0), if d.ready { 1.0 } else { 0.4 });
        top.cut_left(6.0);
        let media = d.media_label();
        let badge_w = (ui.p.measure(media, 9.5, 600) + 10.0).min(56.0);
        let br = top.cut_right(badge_w).center(badge_w, 15.0);
        ui.p.fill(br, 4.0, c.track);
        ui.center(media, br, 9.0, 600, c.faint);
        top.cut_right(4.0);
        ui.text(&name, top, 11.5, if active { 600 } else { 500 }, if d.ready { c.text } else { c.faint });
        if has_space {
            let pct = d.used_percent();
            let frac = d.used_fraction();
            let bar_col = if frac >= 0.90 {
                c.bad
            } else if frac >= 0.75 {
                smooth_core::color::rgb(0xe8a838)
            } else {
                c.accent
            };
            q.cut_top(4.0);
            let mut meta_top = q.cut_top(13.0);
            ui.right(&format!("{pct}% used"), meta_top.cut_right(58.0), 10.0, 600, if frac >= 0.90 { c.bad } else { c.dim });
            ui.text(&format!("{} total", format_bytes(d.total_bytes)), meta_top, 10.0, 400, c.faint);
            q.cut_top(3.0);
            let bar = q.cut_top(5.0);
            ui.p.fill(bar, 2.5, c.track);
            let fill_w = (bar.w * frac).max(if frac > 0.0 { 3.0 } else { 0.0 });
            if fill_w > 0.0 {
                ui.p.fill(rect(bar.x, bar.y, fill_w, 5.0), 2.5, bar_col);
            }
            q.cut_top(4.0);
            ui.text(&format!("{} used · {} free", format_bytes(d.used_bytes()), format_bytes(d.free_bytes)), q.cut_top(13.0), 10.0, 400, c.faint);
        } else if !d.ready {
            ui.text("Unavailable", q.cut_top(13.0), 10.0, 400, c.faint);
        }
    }

    // Divider between sidebar and main content.
    ui.p.fill(rect(a.x, a.y + 14.0, 1.0, a.h - 28.0), 0.0, c.line);
    let mut main = a.inset(18.0, 12.0);

    // Tab bar (shown once 2+ tabs exist so single-tab standalone matches the integrated Explorer 1:1).
    if f.tabs.len() > 1 {
        let mut tbar = main.cut_top(28.0);
        let add_r = tbar.cut_right(26.0).center(24.0, 22.0);
        ui.icon_button(add_r, g::ADD, "New tab (Ctrl+T)", Act::FilesTabNew);
        tbar.cut_right(6.0);
        let tab_count = f.tabs.len();
        let tab_w = ((tbar.w - (tab_count as f32 * 4.0)) / tab_count.max(1) as f32).clamp(84.0, 180.0);
        for (idx, tab) in f.tabs.iter().enumerate() {
            let active = idx == f.active_tab;
            let tr_r = tbar.cut_left(tab_w).center(tab_w, 24.0);
            ui.p.fill(tr_r, 7.0, if active { c.well } else { c.card.alpha(0.5) });
            if active {
                ui.p.stroke(tr_r, 7.0, 1.0, c.accent.alpha(0.45));
            }
            let mut inner = tr_r.inset(8.0, 0.0);
            if tab_count > 1 {
                let cr = inner.cut_right(16.0).center(14.0, 14.0);
                ui.spot(cr, "Close tab (Ctrl+W)", 4.0, Act::FilesTabClose(idx));
                ui.p.icon(g::CLOSE, cr, 9.0, c.faint);
            }
            ui.spot(inner, &tab.path, 6.0, Act::FilesTabSwitch(idx)).role = Role::Radio(active);
            ui.text(&tab.title(), inner, 11.0, if active { 600 } else { 400 }, if active { c.text } else { c.dim });
            tbar.cut_left(4.0);
        }
        main.cut_top(4.0);
    }

    // Top bar: nav buttons, breadcrumb/path bar, scope selector, live search, close.
    let mut top = main.cut_top(36.0);
    ui.icon_button(top.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Close"), Act::Close);
    top.cut_right(6.0);

    let search_r = top.cut_right(196.0).center(196.0, 32.0);
    let search_hint = match f.search_scope {
        smooth_core::explorer::SearchScope::Folder => "Filter folder…".into(),
        smooth_core::explorer::SearchScope::Subfolders => "Search subfolders…".into(),
        smooth_core::explorer::SearchScope::Drive => format!("Search {}…", smooth_core::explorer::drive_root_of(&f.path)),
    };
    ui.field(search_r, Field::FilesSearch, &search_hint, Some(g::SEARCH), 12.0);
    if !st.draft(Field::FilesSearch).is_empty() || f.search_results.is_some() {
        ui.icon_button(rect(search_r.right() - 26.0, search_r.cy() - 11.0, 22.0, 22.0), g::CLOSE, "Clear search", Act::FilesSearchClear);
    }
    top.cut_right(5.0);
    let scope_lbl = f.search_scope.label();
    let scope_w = (ui.p.measure(scope_lbl, 11.0, 600) + 16.0).max(58.0);
    let scope_r = top.cut_right(scope_w).center(scope_w, 28.0);
    ui.p.fill(scope_r, 8.0, c.card);
    ui.spot(scope_r, "Click to cycle search scope (Folder / Subfolders / Drive)", 8.0, Act::FilesSearchScopeCycle);
    ui.center(scope_lbl, scope_r, 11.0, 600, c.accent);
    top.cut_right(6.0);

    let can_back = f.history.can_back();
    let can_fwd = f.history.can_forward();
    let b_back = ui.icon_button(top.cut_left(30.0).center(28.0, 28.0), g::BACK, "Back (Alt+Left)", if can_back { Act::FilesBack } else { Act::None });
    if !can_back {
        b_back.glow = None;
    }
    let b_fwd = ui.icon_button(top.cut_left(30.0).center(28.0, 28.0), g::RIGHT, "Forward (Alt+Right)", if can_fwd { Act::FilesForward } else { Act::None });
    if !can_fwd {
        b_fwd.glow = None;
    }
    ui.icon_button(top.cut_left(30.0).center(28.0, 28.0), g::UP, "Up (Alt+Up)", Act::FilesUp);
    ui.icon_button(top.cut_left(30.0).center(28.0, 28.0), g::REFRESH, "Refresh (F5)", Act::FilesRefresh);
    top.cut_left(6.0);

    // Breadcrumbs or editable path field.
    let path_r = top.center(top.w, 32.0);
    if f.editing_path {
        ui.field(path_r, Field::FilesPath, r"C:\...", Some(g::FOLDER), 12.5);
    } else {
        ui.p.fill(path_r, 10.0, c.well);
        let mut bc = path_r.inset(8.0, 0.0);
        ui.icon_button(bc.cut_right(26.0).center(24.0, 24.0), g::EDIT, "Edit path (Ctrl+L)", Act::FilesEditPath);
        let crumbs = breadcrumbs(&f.path);
        let max_crumbs = crumbs.len();
        let skip = if max_crumbs > 5 { max_crumbs - 5 } else { 0 };
        if skip > 0 {
            ui.text("… ›", bc.cut_left(24.0), 12.0, 400, c.faint);
        }
        for (idx, cr) in crumbs.iter().enumerate().skip(skip) {
            let is_last = idx + 1 == max_crumbs;
            let w = (ui.p.measure(&cr.label, 12.0, if is_last { 600 } else { 400 }) + 12.0).min(130.0);
            if bc.w < w {
                break;
            }
            let r = bc.cut_left(w).center(w, 24.0);
            ui.spot(r, &cr.path, 6.0, Act::FilesGo(cr.path.clone()));
            ui.center(&cr.label, r, 12.0, if is_last { 600 } else { 400 }, if is_last { c.text } else { c.dim });
            if !is_last && bc.w > 12.0 {
                ui.center("›", bc.cut_left(10.0), 11.0, 400, c.faint);
            }
        }
        if bc.w > 24.0 {
            ui.spot(bc, "Edit path", 6.0, Act::FilesEditPath).glow = None;
        }
    }

    main.cut_top(8.0);

    // Action toolbar.
    let mut bar = main.cut_top(32.0);
    let sel = f.selected_list();
    let has_sel = !sel.is_empty();
    let one_sel = sel.len() == 1;

    // Windows 11-style compact glass command bar.
    fn cmd_sep(ui: &mut Ui, b: &mut Rect) {
        let s = b.cut_left(9.0);
        ui.p.fill(rect(s.cx(), s.y + 7.0, 1.0, (s.h - 14.0).max(12.0)), 0.0, ui.c.line);
    }
    fn cmd_icon(ui: &mut Ui, b: &mut Rect, glyph: char, tip: &str, enabled: bool, act: Act) {
        let r = b.cut_left(30.0).center(28.0, 28.0);
        if enabled {
            let s = ui.spot(r, tip, 7.0, act);
            s.tip = Some(tip.into());
            ui.p.icon(glyph, r, 14.0, ui.c.text);
        } else {
            ui.p.icon(glyph, r, 14.0, ui.c.faint.alpha(0.55));
        }
        b.cut_left(2.0);
    }
    fn cmd_drop(ui: &mut Ui, b: &mut Rect, glyph: char, label: &str, tip: &str, open_now: bool, target: FilesPopup) {
        let w = ui.p.measure(label, 12.0, 500) + 60.0;
        let r = b.cut_left(w).center(w, 28.0);
        if open_now {
            ui.p.fill(r, 7.0, ui.c.well);
        }
        let next = if open_now { None } else { Some(target) };
        let s = ui.spot(r, tip, 7.0, Act::FilesPopup(next));
        s.tip = Some(tip.into());
        let mut q = r.inset(10.0, 0.0);
        ui.p.icon(glyph, q.cut_left(15.0), 13.0, if open_now { ui.c.accent } else { ui.c.text });
        q.cut_left(6.0);
        ui.p.icon(g::DOWN, q.cut_right(11.0), 9.0, ui.c.faint);
        q.cut_right(4.0);
        ui.text(label, q, 12.0, 500, ui.c.text);
        b.cut_left(2.0);
    }

    const G_CUT: char = '\u{E8C6}';
    const G_RENAME: char = '\u{E8AC}';
    const G_SORT: char = '\u{E8CB}';
    const G_DETAILS: char = '\u{E8A1}';

    // A. New dropdown.
    cmd_drop(ui, &mut bar, g::ADD, "New", "Create new folder or file (Ctrl+Shift+N)", matches!(f.popup, Some(FilesPopup::New)), FilesPopup::New);
    cmd_sep(ui, &mut bar);

    // B. Compact icon-only file operations group.
    cmd_icon(ui, &mut bar, G_CUT, "Cut (Ctrl+X)", has_sel, if has_sel { Act::FilesCut(sel.clone()) } else { Act::None });
    cmd_icon(ui, &mut bar, g::COPY, "Copy (Ctrl+C)", has_sel, if has_sel { Act::FilesCopy(sel.clone()) } else { Act::None });
    cmd_icon(ui, &mut bar, g::PASTE, "Paste (Ctrl+V)", f.clipboard.is_some(), if f.clipboard.is_some() { Act::FilesPaste } else { Act::None });
    cmd_icon(ui, &mut bar, G_RENAME, "Rename (F2)", one_sel, if one_sel { Act::FilesRenameStart(sel[0].clone()) } else { Act::None });
    cmd_icon(ui, &mut bar, g::SHARE, "Share", one_sel, if one_sel { Act::FilesShare(sel[0].clone()) } else { Act::None });
    cmd_icon(ui, &mut bar, g::DELETE, "Delete to Recycle Bin (Del)", has_sel, if has_sel { Act::FilesDeleteAsk(sel.clone()) } else { Act::None });
    cmd_sep(ui, &mut bar);

    // C. Sort dropdown.
    cmd_drop(ui, &mut bar, G_SORT, "Sort", "Sort items", matches!(f.popup, Some(FilesPopup::Sort)), FilesPopup::Sort);

    // D. View dropdown.
    let view_glyph = if f.view.is_grid() { g::APPS } else { g::TODO };
    cmd_drop(ui, &mut bar, view_glyph, "View", "Change layout and view options", matches!(f.popup, Some(FilesPopup::View)), FilesPopup::View);
    cmd_sep(ui, &mut bar);

    // E. Three-dot More menu.
    let more_open = matches!(f.popup, Some(FilesPopup::More));
    let more_r = bar.cut_left(30.0).center(28.0, 28.0);
    if more_open {
        ui.p.fill(more_r, 7.0, c.well);
    }
    let more_next = if more_open { None } else { Some(FilesPopup::More) };
    ui.icon_button(more_r, g::MORE, "More actions", Act::FilesPopup(more_next));

    // F. Details pane toggle on the far right.
    let det_open = f.properties.is_some();
    let det_w = ui.p.measure("Details", 12.0, 500) + 48.0;
    let det_r = bar.cut_right(det_w).center(det_w, 28.0);
    if det_open {
        ui.p.fill(det_r, 7.0, c.well);
    }
    let prop_target = if det_open { None } else { sel.first().cloned().or_else(|| Some(f.path.clone())) };
    let det_spot = ui.spot(det_r, "Toggle Details pane (Space)", 7.0, Act::FilesProperties(prop_target));
    det_spot.role = Role::Toggle(det_open);
    let mut dq = det_r.inset(10.0, 0.0);
    ui.p.icon(G_DETAILS, dq.cut_left(15.0), 13.0, if det_open { c.accent } else { c.text });
    dq.cut_left(6.0);
    ui.text("Details", dq, 12.0, 500, if det_open { c.accent } else { c.text });

    main.cut_top(6.0);

    // Inline live search status banner (shows progress, denied count, truncation, and cancel).
    if let Some(sp) = &f.search_progress {
        if f.searching || f.search_results.is_some() {
            let mut b = main.cut_top(34.0);
            ui.p.fill(b, 10.0, if f.searching { c.accent.alpha(0.14) } else { c.card });
            b = b.inset(12.0, 0.0);
            if f.searching {
                ui.button(b.cut_right(72.0).center(68.0, 24.0), None, tr("Cancel"), Kind::Normal, Act::FilesCancelOp);
                b.cut_right(8.0);
            } else {
                ui.button(b.cut_right(64.0).center(60.0, 24.0), None, "Clear", Kind::Normal, Act::FilesSearchClear);
                b.cut_right(8.0);
            }
            let mut notes = Vec::new();
            if sp.access_denied > 0 {
                notes.push(format!("{} inaccessible", sp.access_denied));
            }
            if sp.truncated {
                notes.push("result limit reached".into());
            }
            if sp.cancelled {
                notes.push("cancelled".into());
            }
            let suffix = if notes.is_empty() { String::new() } else { format!(" · {}", notes.join(" · ")) };
            let msg = if f.searching {
                format!("Searching {}… {} found ({} folders scanned){suffix}", f.search_root, sp.found, sp.dirs_scanned)
            } else {
                format!("Found {} {} in {} ({} folders scanned){suffix}", sp.found, if sp.found == 1 { "match" } else { "matches" }, f.search_root, sp.dirs_scanned)
            };
            ui.text(&msg, b, 11.5, 600, if f.searching { c.accent } else { c.dim });
            main.cut_top(6.0);
        }
    }

    // Inline contextual banners (new folder, rename, delete confirm, progress, error).
    if f.new_folder {
        let mut b = main.cut_top(42.0);
        ui.card(b);
        b = b.inset(10.0, 6.0);
        ui.button(b.cut_right(68.0), None, tr("Cancel"), Kind::Normal, Act::FilesEditCancel);
        b.cut_right(6.0);
        ui.button(b.cut_right(72.0), None, "Create", Kind::Primary, Act::FilesNewFolderCommit);
        b.cut_right(8.0);
        ui.field(b, Field::FilesNewFolder, "New folder name", Some(g::FOLDER), 12.5);
        main.cut_top(6.0);
    } else if f.new_file {
        let mut b = main.cut_top(42.0);
        ui.card(b);
        b = b.inset(10.0, 6.0);
        ui.button(b.cut_right(68.0), None, tr("Cancel"), Kind::Normal, Act::FilesEditCancel);
        b.cut_right(6.0);
        ui.button(b.cut_right(72.0), None, "Create", Kind::Primary, Act::FilesNewFileCommit);
        b.cut_right(8.0);
        ui.field(b, Field::FilesNewFile, "New file name", Some(g::FILE), 12.5);
        main.cut_top(6.0);
    } else if f.renaming.is_some() {
        let mut b = main.cut_top(42.0);
        ui.card(b);
        b = b.inset(10.0, 6.0);
        ui.button(b.cut_right(68.0), None, tr("Cancel"), Kind::Normal, Act::FilesEditCancel);
        b.cut_right(6.0);
        ui.button(b.cut_right(68.0), None, "Rename", Kind::Primary, Act::FilesRenameCommit);
        b.cut_right(8.0);
        ui.field(b, Field::FilesRename, "New name", Some(g::EDIT), 12.5);
        main.cut_top(6.0);
    } else if let Some(targets) = &f.delete_confirm {
        let mut b = main.cut_top(42.0);
        ui.p.fill(b, 12.0, c.bad.alpha(0.14));
        ui.p.stroke(b, 12.0, 1.0, c.bad.alpha(0.45));
        b = b.inset(12.0, 6.0);
        ui.button(b.cut_right(68.0), None, tr("Cancel"), Kind::Normal, Act::FilesDeleteCancel);
        b.cut_right(6.0);
        ui.button(b.cut_right(112.0), Some(g::DELETE), "Move to Bin", Kind::Primary, Act::FilesDeleteConfirm);
        b.cut_right(8.0);
        let msg = if targets.len() == 1 {
            format!("Move \"{}\" to Recycle Bin?", smooth_core::explorer::file_name(&targets[0]))
        } else {
            format!("Move {} items to Recycle Bin?", targets.len())
        };
        ui.text(&msg, b, 12.5, 600, c.text);
        main.cut_top(6.0);
    }

    if let Some(p) = &f.progress {
        let mut b = main.cut_top(44.0);
        ui.card(b);
        b = b.inset(12.0, 6.0);
        ui.button(b.cut_right(68.0).center(64.0, 26.0), None, tr("Cancel"), Kind::Normal, Act::FilesCancelOp);
        b.cut_right(10.0);
        let mut top_l = b.cut_top(16.0);
        let detail = if p.total_bytes > 0 {
            format!("{} / {}", format_bytes(p.done_bytes), format_bytes(p.total_bytes))
        } else {
            format!("{}/{}", p.done_items, p.total_items)
        };
        ui.right(&detail, top_l.cut_right(120.0), 11.0, 600, c.dim);
        ui.text(&format!("{} {}", p.label, p.current), top_l, 11.5, 600, c.text);
        let track = b.cut_top(12.0);
        let trk = rect(track.x, track.cy() - 2.5, track.w, 5.0);
        ui.p.fill(trk, 2.5, c.track);
        ui.p.fill(rect(trk.x, trk.y, (trk.w * p.fraction()).max(5.0), 5.0), 2.5, c.accent);
        main.cut_top(6.0);
    }

    if let Some(err) = &f.error {
        let mut b = main.cut_top(34.0);
        ui.p.fill(b, 10.0, c.bad.alpha(0.14));
        b = b.inset(12.0, 0.0);
        ui.icon_button(b.cut_right(26.0).center(24.0, 24.0), g::CLOSE, "Dismiss", Act::FilesDismissError);
        ui.text(err, b, 12.0, 600, c.bad);
        main.cut_top(6.0);
    }

    // Footer status bar.
    let mut foot = main.cut_bottom(24.0);
    let vis = f.visible(st.draft(Field::FilesSearch));
    let status_text = if let Some(s) = &f.status {
        s.clone()
    } else if let Some(cb) = &f.clipboard {
        let op = if cb.op == ClipboardOp::Cut { "cut" } else { "copied" };
        format!("{} {} · {} items ({op})", vis.len(), if vis.len() == 1 { "item" } else { "items" }, cb.paths.len())
    } else if !sel.is_empty() {
        format!("{} items · {} selected", vis.len(), sel.len())
    } else {
        format!("{} {}", vis.len(), if vis.len() == 1 { "item" } else { "items" })
    };
    ui.right("Enter Search · F2 Rename · Del Bin · Ctrl+C/X/V", foot.cut_right(290.0), 10.5, 400, c.faint);
    ui.text(&status_text, foot, 11.5, 400, c.dim);
    main.cut_bottom(4.0);

    // Optional Preview & Properties drawer on the right.
    if let Some(prop_path) = &f.properties {
        let drawer = main.cut_right(PROPS_W);
        main.cut_right(10.0);
        draw_properties(ui, drawer, prop_path);
    }

    // List / Details column headers (clickable to sort).
    let is_row_view = matches!(f.view, ViewMode::List | ViewMode::Details | ViewMode::Content);
    if is_row_view {
        let mut hdr = main.cut_top(26.0).inset(10.0, 0.0);
        let arrow = |k: SortKey| {
            if f.sort_key == k {
                if f.sort_order == SortOrder::Asc { " ↑" } else { " ↓" }
            } else {
                ""
            }
        };
        let sz_r = hdr.cut_right(82.0);
        ui.spot(sz_r, "Sort by size", 6.0, Act::FilesSort(SortKey::Size));
        ui.right(&format!("Size{}", arrow(SortKey::Size)), sz_r, 11.0, 600, c.faint);
        let ty_r = hdr.cut_right(88.0);
        ui.spot(ty_r, "Sort by type", 6.0, Act::FilesSort(SortKey::Type));
        ui.text(&format!("Type{}", arrow(SortKey::Type)), ty_r, 11.0, 600, c.faint);
        let md_r = hdr.cut_right(124.0);
        ui.spot(md_r, "Sort by modified", 6.0, Act::FilesSort(SortKey::Modified));
        ui.text(&format!("Modified{}", arrow(SortKey::Modified)), md_r, 11.0, 600, c.faint);
        hdr.cut_left(30.0);
        ui.spot(hdr, "Sort by name", 6.0, Act::FilesSort(SortKey::Name));
        ui.text(&format!("Name{}", arrow(SortKey::Name)), hdr, 11.0, 600, c.faint);
        ui.p.fill(rect(main.x, main.y, main.w, 1.0), 0.0, c.line);
        main.cut_top(2.0);
    }

    let row_h = if f.compact_view { 30.0 } else { match f.view { ViewMode::Content => 52.0, _ => ROW_H } };
    let (grid_cols, grid_h) = match f.view {
        ViewMode::ExtraLarge => (3, 168.0),
        ViewMode::Large => (4, 136.0),
        ViewMode::Small => (6, 86.0),
        ViewMode::Tiles => (3, 68.0),
        _ => (GRID_COLS, GRID_H),
    };
    let total_h = if is_row_view {
        (vis.len() as f32 * row_h).max(main.h)
    } else {
        (vis.len().div_ceil(grid_cols) as f32 * grid_h).max(main.h)
    };
    ui.out.body = Some((main, total_h));
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let f = &st.files;
    let mut a = ui.p.area();

    if f.loading {
        ui.empty(a, g::REFRESH, "Loading…", &f.path);
        return;
    }
    let vis = f.visible(st.draft(Field::FilesSearch));
    if vis.is_empty() {
        let sub = if f.searching {
            "Scanning folders…"
        } else if f.search_results.is_some() {
            if f.search_progress.as_ref().is_some_and(|p| p.access_denied > 0) {
                "No matches found (some folders were inaccessible)"
            } else {
                "No matching files or folders"
            }
        } else if !st.draft(Field::FilesSearch).is_empty() {
            "Press Enter to search the entire drive / folder"
        } else {
            "This folder is empty"
        };
        ui.spot(a, "Folder background", 0.0, Act::FilesClearSelection).alt = Act::Open(What::Menu(Menu::ExplorerBg));
        ui.empty(a, if f.searching { g::SEARCH } else { g::FOLDER }, sub, &f.path);
        return;
    }
    let entries = f.active_entries();
    let in_search = f.search_results.is_some();
    let is_cut = |p: &str| {
        f.clipboard.as_ref().is_some_and(|cb| cb.op == ClipboardOp::Cut && cb.paths.iter().any(|x| x == p))
    };

    let is_row_view = matches!(f.view, ViewMode::List | ViewMode::Details | ViewMode::Content);
    let row_h = if f.compact_view { 30.0 } else { match f.view { ViewMode::Content => 52.0, _ => ROW_H } };
    let (grid_cols, grid_h, icon_sz, thumb_w, thumb_h) = match f.view {
        ViewMode::ExtraLarge => (3, 168.0, 92.0, 148.0, 100.0),
        ViewMode::Large => (4, 136.0, 66.0, 114.0, 74.0),
        ViewMode::Small => (6, 86.0, 32.0, 44.0, 32.0),
        ViewMode::Tiles => (3, 68.0, 38.0, 42.0, 42.0),
        _ => (GRID_COLS, GRID_H, 46.0, 88.0, 48.0),
    };
    let display_name = |name: &str, ext: &str, kind: EntryKind| -> String {
        if f.show_extensions || kind == EntryKind::Folder || ext.is_empty() {
            name.to_string()
        } else {
            let suffix = format!(".{ext}");
            if name.len() > suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(&suffix) {
                name[..name.len() - suffix.len()].to_string()
            } else {
                name.to_string()
            }
        }
    };

    if is_row_view {
        for idx in vis {
            let e = &entries[idx];
            let r = a.cut_top(row_h).inset(2.0, 1.5);
            let selected = f.selected.contains(&e.path);
            if selected {
                ui.p.fill(r, 9.0, c.accent.alpha(0.20));
                ui.p.stroke(r, 9.0, 1.0, c.accent.alpha(0.55));
            }
            let dname = display_name(&e.name, &e.ext, e.kind);
            let s = ui.spot(r, &dname, 9.0, Act::FilesSelect(e.path.clone(), false));
            s.alt = Act::FilesPopup(Some(FilesPopup::Context { path: e.path.clone(), x: r.x + 80.0, y: r.cy() }));
            let mut q = r.inset(8.0, 0.0);
            let op = if is_cut(&e.path) || e.hidden { 0.5 } else { 1.0 };
            let isz = if f.view == ViewMode::Content { 34.0 } else if f.compact_view { 18.0 } else { 22.0 };
            let icon_r = q.cut_left(isz + 4.0).center(isz, isz);
            let thumb = f.thumb(e);
            if let Some(CachedThumb::Image { bmp, .. }) = &thumb {
                ui.p.image(bmp, icon_r, 5.0, op);
            } else {
                draw_file_icon(ui, FileIcon::of(&e.ext, e.kind), icon_r, op);
            }
            q.cut_left(8.0);
            let size_s = if e.kind == EntryKind::Folder { "—".into() } else { format_bytes(e.size) };
            ui.right(&size_s, q.cut_right(82.0), 11.5, 400, c.faint);
            ui.text(file_category(&e.ext, e.kind), q.cut_right(88.0), 11.5, 400, c.faint);
            ui.text(&format_modified(e.modified), q.cut_right(124.0), 11.5, 400, c.faint);
            let open_r = q.cut_right(26.0).center(22.0, 22.0);
            ui.icon_button(open_r, g::WINDOW, tr("Open"), Act::FilesOpen(e.path.clone()));
            if in_search || f.view == ViewMode::Content {
                ui.text(&dname, rect(q.x, q.y + 4.0, q.w, 18.0), 12.5, if selected { 600 } else { 400 }, c.text.alpha(op));
                let sub = if in_search { e.path.clone() } else { format!("{} · {}", file_category(&e.ext, e.kind), format_bytes(e.size)) };
                ui.text(&sub, rect(q.x, q.y + 22.0, q.w, 15.0), 10.0, 400, c.faint);
            } else {
                ui.text(&dname, q, 12.5, if selected { 600 } else { 400 }, c.text.alpha(op));
            }
        }
    } else if f.view == ViewMode::Tiles {
        for chunk in vis.chunks(grid_cols) {
            let row = a.cut_top(grid_h);
            for (idx, cell) in chunk.iter().zip(row.columns(grid_cols, 8.0)) {
                let e = &entries[*idx];
                let r = cell.inset(0.0, 4.0);
                let selected = f.selected.contains(&e.path);
                ui.p.fill(r, 10.0, if selected { c.accent.alpha(0.20) } else { c.card });
                if selected {
                    ui.p.stroke(r, 10.0, 1.0, c.accent.alpha(0.55));
                }
                let dname = display_name(&e.name, &e.ext, e.kind);
                let s = ui.spot(r, &dname, 10.0, Act::FilesSelect(e.path.clone(), false));
                s.alt = Act::FilesPopup(Some(FilesPopup::Context { path: e.path.clone(), x: r.cx(), y: r.cy() }));
                let op = if is_cut(&e.path) || e.hidden { 0.5 } else { 1.0 };
                let mut q = r.inset(10.0, 8.0);
                let pic = q.cut_left(44.0).center(38.0, 38.0);
                let thumb = f.thumb(e);
                if let Some(CachedThumb::Image { bmp, .. }) = &thumb {
                    ui.p.image(bmp, pic, 6.0, op);
                } else {
                    draw_file_icon(ui, FileIcon::of(&e.ext, e.kind), pic, op);
                }
                q.cut_left(8.0);
                ui.text(&dname, q.cut_top(20.0), 12.0, if selected { 600 } else { 400 }, c.text.alpha(op));
                let meta = if e.kind == EntryKind::Folder { file_category(&e.ext, e.kind).into() } else { format!("{} · {}", file_category(&e.ext, e.kind), format_bytes(e.size)) };
                ui.text(&meta, q, 10.0, 400, c.faint);
            }
        }
    } else {
        for chunk in vis.chunks(grid_cols) {
            let row = a.cut_top(grid_h);
            for (idx, cell) in chunk.iter().zip(row.columns(grid_cols, 8.0)) {
                let e = &entries[*idx];
                let r = cell.inset(0.0, 4.0);
                let selected = f.selected.contains(&e.path);
                ui.p.fill(r, 12.0, if selected { c.accent.alpha(0.20) } else { c.card });
                if selected {
                    ui.p.stroke(r, 12.0, 1.0, c.accent.alpha(0.55));
                }
                let dname = display_name(&e.name, &e.ext, e.kind);
                let s = ui.spot(r, &dname, 12.0, Act::FilesSelect(e.path.clone(), false));
                s.alt = Act::FilesPopup(Some(FilesPopup::Context { path: e.path.clone(), x: r.cx(), y: r.cy() }));
                let op = if is_cut(&e.path) || e.hidden { 0.5 } else { 1.0 };
                let mut q = r.inset(8.0, 8.0);
                let pic = q.cut_top((grid_h - 52.0).max(36.0));
                let thumb = f.thumb(e);
                if let Some(CachedThumb::Image { bmp, .. }) = &thumb {
                    ui.p.image(bmp, pic.center(pic.w.min(thumb_w), thumb_h), 8.0, op);
                } else {
                    draw_file_icon(ui, FileIcon::of(&e.ext, e.kind), pic.center(icon_sz, icon_sz), op);
                }
                ui.center(&dname, q.cut_top(19.0), 11.5, if selected { 600 } else { 400 }, c.text.alpha(op));
                let meta = if e.kind == EntryKind::Folder { file_category(&e.ext, e.kind).into() } else { format_bytes(e.size) };
                ui.center(&meta, q, 10.0, 400, c.faint);
            }
        }
    }
    if a.h > 24.0 {
        ui.spot(a, "Folder background", 0.0, Act::FilesClearSelection).alt = Act::Open(What::Menu(Menu::ExplorerBg));
    }
}

fn draw_properties(ui: &mut Ui, mut r: Rect, path: &str) {
    let c = ui.c;
    ui.card(r);
    r = r.inset(14.0, 14.0);
    let mut head = r.cut_top(26.0);
    ui.icon_button(head.cut_right(26.0).center(24.0, 24.0), g::CLOSE, tr("Close"), Act::FilesProperties(None));
    ui.text("Preview & Details", head, 13.5, 600, c.text);
    r.cut_top(8.0);

    let entry = ui.st.files.entry(path);
    let name = entry.map(|e| e.name.clone()).unwrap_or_else(|| smooth_core::explorer::file_name(path));
    let thumb = entry.and_then(|e| ui.st.files.thumb(e));
    let p_h = if ui.st.files.preview_zoom { 200.0 } else { 132.0 };
    let pbox = r.cut_top(p_h);
    ui.p.fill(pbox, 10.0, c.well);
    ui.p.stroke(pbox, 10.0, 1.0, c.line);

    let mut dims_str = String::new();
    match &thumb {
        Some(CachedThumb::Image { bmp, src_w, src_h }) => {
            ui.p.image_fit(bmp, pbox.inset(6.0, 6.0), 1.0);
            ui.spot(pbox, "Toggle preview zoom", 10.0, Act::FilesPreviewZoomToggle).glow = None;
            if *src_w > 0 && *src_h > 0 {
                dims_str = format!("{src_w} × {src_h} px");
            }
        }
        Some(CachedThumb::Text { snippet, .. }) => {
            let preview_txt: String = snippet.lines().take(9).collect::<Vec<_>>().join("\n");
            ui.p.text(&preview_txt, pbox.inset(8.0, 6.0), smooth_compose::TextStyle { size: 9.5, weight: 400, align: Align::Left, color: c.dim, wrap: true });
        }
        _ => {
            let icon = entry.map(|e| FileIcon::of(&e.ext, e.kind)).unwrap_or(FileIcon::Unknown);
            draw_file_icon(ui, icon, pbox.center(64.0, 64.0), 1.0);
        }
    }

    r.cut_top(8.0);
    ui.center(&name, r.cut_top(20.0), 12.5, 600, c.text);
    r.cut_top(6.0);

    let mut kv = |k: &str, v: &str| {
        let mut row = r.cut_top(20.0);
        ui.text(k, row.cut_left(68.0), 11.0, 600, c.faint);
        ui.text(v, row, 11.0, 400, c.dim);
    };
    if let Some(e) = entry {
        kv("Type", file_category(&e.ext, e.kind));
        let sz_s = if e.kind == EntryKind::Folder { "Folder".to_string() } else { format_bytes(e.size) };
        kv("Size", &sz_s);
        if !dims_str.is_empty() {
            kv("Size (px)", &dims_str);
        }
        kv("Modified", &format_modified(e.modified));
        let mut flags = Vec::new();
        if e.readonly { flags.push("Read-only"); }
        if e.hidden { flags.push("Hidden"); }
        let flags_s = if flags.is_empty() { "Normal".to_string() } else { flags.join(", ") };
        kv("Flags", &flags_s);
    }
    r.cut_top(6.0);
    ui.text("Location", r.cut_top(15.0), 11.0, 600, c.faint);
    ui.p.text(path, r.cut_top(48.0), smooth_compose::TextStyle { size: 10.5, weight: 400, align: Align::Left, color: c.dim, wrap: true });
    r.cut_top(8.0);
    ui.button(r.cut_top(28.0), Some(g::WINDOW), "Open externally", Kind::Primary, Act::FilesOpen(path.into()));
    r.cut_top(5.0);
    ui.button(r.cut_top(28.0), Some(g::COPY), tr("Copy the path"), Kind::Normal, Act::Copy(path.into()));
    r.cut_top(5.0);
    ui.button(r.cut_top(28.0), Some(g::TEXT), "Copy file name", Kind::Normal, Act::FilesCopyName(path.into()));
    r.cut_top(5.0);
    ui.button(r.cut_top(28.0), Some(g::FOLDER), "Show in parent folder", Kind::Normal, Act::FilesShowInParent(path.into()));
    r.cut_top(5.0);
    ui.button(r.cut_top(28.0), Some(g::INFO), "Windows Details…", Kind::Normal, Act::FilesPropertiesNative(path.into()));
}

/// Draw the shared solid elevated glass dropdown menu (`New`, `Sort`, `View`, `More`) or right-click Context menu.
/// Called on a topmost layer above `body` in BOTH `surface.rs` (integrated) and `standalone.rs`!
pub fn draw_popup(ui: &mut Ui, bounds: Rect) {
    let f = &ui.st.files;
    let Some(popup) = &f.popup else { return };
    let c = ui.c;
    let sel = f.selected_list();
    let has_sel = !sel.is_empty();
    let one_sel = sel.len() == 1;
    let tab_offset = if f.tabs.len() > 1 { 32.0 } else { 0.0 };
    let menu_y = bounds.y + 92.0 + tab_offset;
    let base_x = bounds.x + NAV + 18.0;

    enum Item {
        Sep,
        Row(char, String, bool, bool, Act),
    }
    let mut items: Vec<Item> = Vec::new();
    let (mut mx, mut my, mw) = match popup {
        FilesPopup::New => {
            items.push(Item::Row(g::FOLDER, "Folder".into(), false, true, Act::FilesNewFolderStart));
            items.push(Item::Sep);
            items.push(Item::Row(g::FILE, "Text Document (.txt)".into(), false, true, Act::FilesNewTemplate("New Text Document.txt".into())));
            items.push(Item::Row(g::TEXT, "Markdown Note (.md)".into(), false, true, Act::FilesNewTemplate("Note.md".into())));
            items.push(Item::Row(g::CODE, "JSON File (.json)".into(), false, true, Act::FilesNewTemplate("data.json".into())));
            (base_x, menu_y, 210.0)
        }
        FilesPopup::Sort => {
            items.push(Item::Row(g::TEXT, "Name".into(), f.sort_key == SortKey::Name, true, Act::FilesSort(SortKey::Name)));
            items.push(Item::Row(g::CLOCK, "Date modified".into(), f.sort_key == SortKey::Modified, true, Act::FilesSort(SortKey::Modified)));
            items.push(Item::Row(g::APPS, "Type".into(), f.sort_key == SortKey::Type, true, Act::FilesSort(SortKey::Type)));
            items.push(Item::Row(g::DISK, "Size".into(), f.sort_key == SortKey::Size, true, Act::FilesSort(SortKey::Size)));
            items.push(Item::Sep);
            items.push(Item::Row(g::UP, "Ascending".into(), f.sort_order == SortOrder::Asc, true, Act::FilesSortOrder(SortOrder::Asc)));
            items.push(Item::Row(g::DOWN, "Descending".into(), f.sort_order == SortOrder::Desc, true, Act::FilesSortOrder(SortOrder::Desc)));
            items.push(Item::Sep);
            items.push(Item::Row(g::REFRESH, "Reset sorting".into(), false, true, Act::FilesSortReset));
            (base_x + 286.0, menu_y, 196.0)
        }
        FilesPopup::View => {
            for mode in [ViewMode::ExtraLarge, ViewMode::Large, ViewMode::Medium, ViewMode::Small, ViewMode::List, ViewMode::Details, ViewMode::Tiles, ViewMode::Content] {
                items.push(Item::Row(if mode.is_grid() { g::APPS } else { g::TODO }, mode.label().into(), f.view == mode, true, Act::FilesView(mode)));
            }
            items.push(Item::Sep);
            items.push(Item::Row(g::SLIDERS, "Compact view".into(), f.compact_view, true, Act::FilesToggleCompact));
            items.push(Item::Row(g::EDIT, "File name extensions".into(), f.show_extensions, true, Act::FilesToggleExtensions));
            items.push(Item::Row(g::HIDE, "Hidden items".into(), f.show_hidden, true, Act::FilesToggleHidden));
            let det_on = f.properties.is_some();
            let det_t = if det_on { None } else { sel.first().cloned().or_else(|| Some(f.path.clone())) };
            items.push(Item::Row(g::INFO, "Details pane".into(), det_on, true, Act::FilesProperties(det_t)));
            (base_x + 362.0, menu_y, 214.0)
        }
        FilesPopup::More => {
            let fav_target = sel.first().cloned().unwrap_or_else(|| f.path.clone());
            let is_fav = f.favorites.iter().any(|x| x.eq_ignore_ascii_case(&fav_target));
            items.push(Item::Row(g::FOLDER, "Compress to ZIP file".into(), false, has_sel, if has_sel { Act::FilesCompressZip(sel.clone()) } else { Act::None }));
            items.push(Item::Row(g::PIN, if is_fav { "Remove from Favorites" } else { "Add to Favorites" }.into(), is_fav, true, Act::FilesToggleFavorite(fav_target)));
            items.push(Item::Row(g::COPY, "Copy path".into(), false, has_sel, if has_sel { Act::Copy(sel.join("\r\n")) } else { Act::Copy(f.path.clone()) }));
            items.push(Item::Sep);
            items.push(Item::Row(g::CHECK, "Select all".into(), false, true, Act::FilesSelectAll));
            items.push(Item::Row(g::CLOSE, "Select none".into(), false, has_sel, Act::FilesClearSelection));
            items.push(Item::Row(g::REFRESH, "Invert selection".into(), false, true, Act::FilesInvertSelection));
            items.push(Item::Sep);
            let prop_t = sel.first().cloned().unwrap_or_else(|| f.path.clone());
            items.push(Item::Row(g::INFO, "Properties".into(), false, true, Act::FilesProperties(Some(prop_t))));
            items.push(Item::Row(g::CODE, "Open in Terminal".into(), false, true, Act::FilesOpenTerminal(f.path.clone())));
            (base_x + 432.0, menu_y, 214.0)
        }
        FilesPopup::Context { path, x, y } => {
            let is_fav = f.favorites.iter().any(|z| z.eq_ignore_ascii_case(path));
            items.push(Item::Row(g::WINDOW, "Open".into(), false, true, Act::FilesOpen(path.clone())));
            items.push(Item::Row(g::APPS, "Open with…".into(), false, true, Act::FilesOpenWith(path.clone())));
            items.push(Item::Sep);
            items.push(Item::Row('\u{E8C6}', "Cut".into(), false, true, Act::FilesCut(vec![path.clone()])));
            items.push(Item::Row(g::COPY, "Copy".into(), false, true, Act::FilesCopy(vec![path.clone()])));
            items.push(Item::Row(g::PASTE, "Paste".into(), false, f.clipboard.is_some(), if f.clipboard.is_some() { Act::FilesPaste } else { Act::None }));
            items.push(Item::Row('\u{E8AC}', "Rename".into(), false, true, Act::FilesRenameStart(path.clone())));
            items.push(Item::Row(g::SHARE, "Share".into(), false, true, Act::FilesShare(path.clone())));
            items.push(Item::Row(g::DELETE, "Delete".into(), false, true, Act::FilesDeleteAsk(vec![path.clone()])));
            items.push(Item::Sep);
            items.push(Item::Row(g::FOLDER, "Compress to ZIP file".into(), false, true, Act::FilesCompressZip(vec![path.clone()])));
            items.push(Item::Row(g::PIN, if is_fav { "Remove from Favorites" } else { "Add to Favorites" }.into(), is_fav, true, Act::FilesToggleFavorite(path.clone())));
            items.push(Item::Row(g::COPY, "Copy path".into(), false, true, Act::Copy(path.clone())));
            items.push(Item::Row(g::INFO, "Properties".into(), false, true, Act::FilesProperties(Some(path.clone()))));
            (*x, *y, 212.0)
        }
    };

    let item_h = 28.0;
    let sep_h = 9.0;
    let mh: f32 = 12.0 + items.iter().map(|i| if matches!(i, Item::Sep) { sep_h } else { item_h }).sum::<f32>();
    if mx + mw > bounds.right() - 8.0 {
        mx = (bounds.right() - mw - 8.0).max(bounds.x + 8.0);
    }
    if my + mh > bounds.bottom() - 8.0 {
        my = (bounds.bottom() - mh - 8.0).max(bounds.y + 8.0);
    }
    let mr = rect(mx, my, mw, mh);

    // Subtle click-outside catch area (closes the popup without triggering controls underneath).
    ui.spot(bounds, "Close menu", 0.0, Act::FilesPopup(None)).glow = None;

    // Soft depth shadow so the menu separates cleanly from rows behind it.
    let shadow_col = smooth_core::color::rgb(0x000000).alpha(if c.dark { 0.45 } else { 0.16 });
    ui.p.fill(rect(mr.x + 2.0, mr.y + 6.0, mr.w, mr.h), 12.0, shadow_col);
    // Nearly opaque elevated glass surface so file rows never bleed through.
    let menu_bg = if c.dark {
        smooth_core::color::rgb(0x202530).alpha(0.99)
    } else {
        smooth_core::color::rgb(0xf7f9fc).alpha(0.99)
    };
    ui.p.fill(mr, 12.0, menu_bg);
    ui.p.stroke(mr, 12.0, 1.0, if c.dark { smooth_core::color::rgb(0xffffff).alpha(0.14) } else { c.line });

    let mut y = mr.y + 6.0;
    for it in items {
        match it {
            Item::Sep => {
                ui.p.fill(rect(mr.x + 10.0, y + 4.0, mr.w - 20.0, 1.0), 0.0, c.line);
                y += sep_h;
            }
            Item::Row(glyph, label, checked, enabled, act) => {
                let r = rect(mr.x + 5.0, y, mr.w - 10.0, item_h);
                if enabled {
                    ui.spot(r, &label, 7.0, act);
                }
                let mut q = r.inset(8.0, 0.0);
                ui.p.icon(glyph, q.cut_left(16.0), 13.0, if !enabled { c.faint.alpha(0.45) } else if checked { c.accent } else { c.dim });
                q.cut_left(7.0);
                if checked {
                    ui.p.icon(g::CHECK, q.cut_right(14.0), 11.0, c.accent);
                }
                ui.text(&label, q, 12.0, if checked { 600 } else { 400 }, if enabled { c.text } else { c.faint.alpha(0.55) });
                y += item_h;
            }
        }
    }
    let _ = one_sel;
    let _ = file_name;
}
