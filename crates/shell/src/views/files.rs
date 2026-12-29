//! The Smooth glass file manager: tabs, breadcrumbs, command toolbar, sidebar, Home/Gallery/This PC/Recycle Bin,
//! Details & Grid views, inline rename, real shell icons, and rich Quick Look / Details inspector.
use crate::state::*;
use crate::ui::*;
use smooth_core::date::{clock, Date};
use smooth_core::files::{breadcrumbs, classify_ext, filter_and_sort, is_archive, norm_path, short_place, tab_title, Entry, FileView, FilterKind, HomeTab, Location};
use smooth_core::i18n::{long_date, plural, tr};
use smooth_core::{rect, Rect};
use std::time::Duration;

pub const MIN_W: f32 = 720.0;
pub const MIN_H: f32 = 480.0;
const SIDEBAR: f32 = 208.0;
const DETAILS_W: f32 = 256.0;
const TOP_TABS: f32 = 40.0;
const NAV_H: f32 = 40.0;
const CMD_H: f32 = 42.0;
const FOOT_H: f32 = 34.0;
const ROW_H: f32 = 36.0;
const HEAD_H: f32 = 30.0;
const GRID_CELL: f32 = 124.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListMode {
    Normal,
    HomePlace,
    Recycle,
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let max_w = (ctx.w - 20.0).max(MIN_W.min(ctx.w - 16.0));
    let max_h = (ctx.h - crate::layout::strip(st) - 20.0).max(MIN_H.min(ctx.h - 40.0));
    if st.files.maximized {
        return (max_w, max_h);
    }
    (st.files.size.0.clamp(MIN_W.min(max_w), max_w), st.files.size.1.clamp(MIN_H.min(max_h), max_h))
}

/// Bottom-right resize grip box in surface-local coordinates.
pub fn resize_grip(w: f32, h: f32) -> Rect {
    rect(w - 22.0, h - 22.0, 22.0, 22.0)
}

fn file_bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    bytes(n)
}

fn known_glyph(key: &str) -> char {
    match key {
        "desktop" => g::SCREEN,
        "downloads" => g::DOWNLOAD,
        "documents" => g::FILE,
        "pictures" => g::PICTURE,
        "music" => g::MUSIC,
        "videos" => g::VIDEO,
        _ => g::FOLDER,
    }
}

fn entry_glyph(e: &Entry) -> char {
    if e.dir {
        return g::FOLDER;
    }
    if is_archive(&e.ext) {
        return g::ARCHIVE;
    }
    match classify_ext(&e.ext) {
        FilterKind::Images => g::PICTURE,
        FilterKind::Audio => g::MUSIC,
        FilterKind::Video => g::VIDEO,
        FilterKind::Documents => g::TEXT,
        _ => g::FILE,
    }
}

fn entry_icon_key(e: &Entry) -> Option<String> {
    if e.dir {
        return None;
    }
    if classify_ext(&e.ext) == FilterKind::Images {
        return Some(format!("preview:{}", e.path));
    }
    if matches!(e.ext.as_str(), "exe" | "lnk" | "ico" | "url" | "msi" | "appref-ms") {
        return Some(format!("ficon:{}", e.path));
    }
    if !e.ext.is_empty() {
        return Some(format!("ext:{}", e.ext));
    }
    None
}

fn draw_entry_icon(ui: &Ui, e: &Entry, r: Rect, glyph_sz: f32, alpha: f32) {
    if ui.p.sees(r) {
        if let Some(key) = entry_icon_key(e) {
            if let Some(bmp) = ui.st.icon(&key) {
                ui.p.image_fit(&bmp, r, alpha);
                return;
            }
        }
    }
    let col = if e.dir { ui.c.accent } else { ui.c.dim };
    ui.p.icon(entry_glyph(e), r, glyph_sz, col.alpha(alpha));
}

fn loc_icon(loc: &Location) -> char {
    match loc {
        Location::Home => g::HOME,
        Location::Gallery => g::PICTURE,
        Location::ThisPc => g::SCREEN,
        Location::Network => g::NETWORK,
        Location::Linux => g::TERMINAL,
        Location::RecycleBin => g::DELETE,
        Location::Path(_) => g::FOLDER,
    }
}

fn loc_label(loc: &Location, drives: &[smooth_core::files::Drive]) -> String {
    match loc {
        Location::Home => tr("Home").into(),
        Location::Gallery => tr("Gallery").into(),
        Location::ThisPc => tr("This PC").into(),
        Location::Network => tr("Network").into(),
        Location::Linux => "Linux".into(),
        Location::RecycleBin => tr("Recycle Bin").into(),
        Location::Path(_) => tab_title(loc, drives),
    }
}

fn crumb_label(b: &smooth_core::files::Breadcrumb) -> String {
    match &b.location {
        Location::Home => tr("Home").into(),
        Location::Gallery => tr("Gallery").into(),
        Location::ThisPc => tr("This PC").into(),
        Location::Network => tr("Network").into(),
        Location::RecycleBin => tr("Recycle Bin").into(),
        _ => b.label.clone(),
    }
}

fn entry_kind(e: &Entry) -> String {
    if e.dir {
        return tr("File folder").into();
    }
    if e.ext.is_empty() {
        return tr("File").into();
    }
    format!("{} {}", e.ext.to_ascii_uppercase(), tr("File"))
}

fn format_date(st: &State, ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let d = Date::of(ts);
    let mins = (ts.rem_euclid(86_400)) / 60;
    format!("{:04}-{:02}-{:02} {}", d.y, d.m, d.d, clock(mins, st.h24()))
}

fn visible_entries(st: &State) -> (&[Entry], Vec<usize>) {
    let f = &st.files;
    let src: &[Entry] = match f.location() {
        Location::Home => match f.tab().home_tab {
            HomeTab::Favourites => &f.recent,
            HomeTab::Recent => &f.pinned_entries,
        },
        Location::ThisPc | Location::Network | Location::Linux => &[],
        Location::Gallery | Location::RecycleBin | Location::Path(_) => &f.entries,
    };
    let q = st.draft(Field::FilesSearch);
    let idx = filter_and_sort(src, q, f.filter, st.cfg.files.show_hidden, f.sort, f.asc);
    (src, idx)
}

/// Ordered list of currently displayed entry paths, for keyboard navigation and range selection.
pub fn ordered_paths(st: &State) -> Vec<String> {
    let (src, idx) = visible_entries(st);
    idx.into_iter().map(|i| src[i].path.clone()).collect()
}

fn quick_access_folders(st: &State) -> Vec<(String, String, String, char, bool)> {
    let f = &st.files;
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (key, name, path) in &f.known {
        seen.insert(path.to_ascii_lowercase());
        out.push((name.clone(), path.clone(), tr("Stored locally").into(), known_glyph(key), true));
    }
    for p in &st.cfg.files.pinned {
        let n = norm_path(p);
        if !seen.insert(n.to_ascii_lowercase()) {
            continue;
        }
        let name = n.rsplit('\\').next().filter(|s| !s.is_empty()).unwrap_or(&n).to_string();
        let parent = std::path::Path::new(&n).parent().map(|x| short_place(&x.to_string_lossy(), &f.home_dir)).unwrap_or_default();
        out.push((name, n, parent, g::FOLDER, true));
    }
    out
}

fn content_height(st: &State, width: f32) -> f32 {
    let f = &st.files;
    match f.location() {
        Location::Home => {
            let mut h = 12.0;
            h += 34.0;
            if f.quick_open {
                let qa = quick_access_folders(st);
                let cols = ((width / 205.0).floor() as usize).clamp(2, 4);
                let rows = qa.len().div_ceil(cols);
                h += rows as f32 * 58.0 + 12.0;
            }
            h += 42.0;
            if f.fav_open {
                let (_, idx) = visible_entries(st);
                h += if idx.is_empty() { 140.0 } else { HEAD_H + idx.len() as f32 * 44.0 + 14.0 };
            }
            h
        }
        Location::ThisPc => {
            let cols = ((width / 240.0).floor() as usize).clamp(1, 4);
            let rows = f.drives.len().max(1).div_ceil(cols);
            44.0 + rows as f32 * 86.0 + 16.0
        }
        Location::Linux => {
            let cols = ((width / 220.0).floor() as usize).clamp(1, 4);
            let rows = f.wsl.len().max(1).div_ceil(cols);
            44.0 + rows as f32 * 72.0 + 16.0
        }
        Location::Network => 180.0,
        Location::Gallery | Location::RecycleBin | Location::Path(_) => {
            let (_, idx) = visible_entries(st);
            if f.loading || f.error.is_some() || idx.is_empty() {
                return 220.0;
            }
            let is_recycle = *f.location() == Location::RecycleBin;
            if !is_recycle && (st.cfg.files.view == FileView::Grid || *f.location() == Location::Gallery) {
                let cols = ((width / (GRID_CELL + 8.0)).floor() as usize).clamp(2, 8);
                let rows = idx.len().div_ceil(cols);
                16.0 + rows as f32 * (GRID_CELL + 10.0) + 16.0
            } else {
                let rh = if is_recycle { 44.0 } else { ROW_H };
                HEAD_H + idx.len() as f32 * rh + 16.0
            }
        }
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let f = &st.files;
    let area = ui.p.area();
    let mut a = area.inset(10.0, 8.0);

    // 1. Top tab strip + window controls (Minimize, Maximize/Restore, Close).
    let mut top = a.cut_top(TOP_TABS);
    let close_r = top.cut_right(32.0).center(30.0, 30.0);
    ui.icon_button(close_r, g::CLOSE, tr("Close"), Act::Close).tip = Some(tr("Close").into());
    let max_r = top.cut_right(34.0).center(30.0, 30.0);
    let max_lbl = if f.maximized { tr("Restore") } else { tr("Maximize") };
    ui.icon_button(max_r, if f.maximized { g::RESTORE } else { g::MAXIMIZE }, max_lbl, Act::FilesMaximize).tip = Some(max_lbl.into());
    let min_r = top.cut_right(34.0).center(30.0, 30.0);
    ui.icon_button(min_r, g::MINIMIZE, tr("Minimize"), Act::MinimizeSheet).tip = Some(tr("Minimize").into());
    top.cut_right(6.0);

    let tab_room = (top.w - 84.0).max(120.0);
    let tab_w = (tab_room / f.tabs.len().max(1) as f32).clamp(96.0, 210.0);
    for (i, t) in f.tabs.iter().enumerate() {
        let tr_rect = top.cut_left(tab_w).inset(2.0, 3.0);
        let active = i == f.active;
        ui.p.fill(tr_rect, 11.0, if active { c.raised } else { c.well });
        let title = loc_label(&t.location, &f.drives);
        let close_w = if f.tabs.len() > 1 { 26.0 } else { 0.0 };
        let body_r = rect(tr_rect.x, tr_rect.y, (tr_rect.w - close_w).max(20.0), tr_rect.h);
        let s = ui.spot(body_r, &title, 11.0, Act::FilesTabSwitch(i));
        s.role = Role::Radio(active);
        s.alt = Act::Open(What::Menu(Menu::FilesTab(i)));
        let mut q = body_r.inset(9.0, 0.0);
        ui.p.icon(loc_icon(&t.location), q.cut_left(16.0), 13.0, if active { c.accent } else { c.dim });
        q.cut_left(7.0);
        ui.text(&title, q, 12.5, if active { 600 } else { 400 }, if active { c.text } else { c.dim });
        if f.tabs.len() > 1 {
            let x_r = rect(tr_rect.right() - 24.0, tr_rect.cy() - 10.0, 20.0, 20.0);
            ui.spot(x_r, tr("Close tab"), 6.0, Act::FilesTabClose(i));
            ui.p.icon(g::CLOSE, x_r, 9.5, c.faint);
        }
    }
    let add_r = top.cut_left(34.0).center(28.0, 28.0);
    ui.icon_button(add_r, g::ADD, tr("New tab"), Act::FilesTabNew);

    // 2. Navigation + Breadcrumb Address Bar + Search Box.
    a.cut_top(4.0);
    let mut nav = a.cut_top(NAV_H);
    let can_back = !f.tab().back.is_empty();
    let can_fwd = !f.tab().forward.is_empty();
    let can_up = smooth_core::files::parent_of(f.location()).is_some();
    for (glyph, tip, enabled, act) in [
        (g::BACK, tr("Back"), can_back, Act::FilesBack),
        (g::FORWARD, tr("Forward"), can_fwd, Act::FilesForward),
        (g::UP_ARROW, tr("Up"), can_up, Act::FilesUp),
        (g::REFRESH, tr("Refresh"), true, Act::FilesRefresh),
    ] {
        let b = nav.cut_left(34.0).center(30.0, 30.0);
        if enabled {
            ui.icon_button(b, glyph, tip, act);
        } else {
            ui.p.icon(glyph, b, 14.0, c.faint.alpha(c.faint.a * 0.45));
        }
    }
    nav.cut_left(6.0);

    let search_w = (nav.w * 0.27).clamp(170.0, 250.0);
    let search_r = nav.cut_right(search_w).inset(0.0, 3.0);
    let search_hint = tr("Search {}").replace("{}", &loc_label(f.location(), &f.drives));
    ui.field(search_r, Field::FilesSearch, &search_hint, Some(g::SEARCH), 12.5);
    nav.cut_right(8.0);

    // Breadcrumb / Path input pill.
    let addr = nav.inset(0.0, 3.0);
    if f.editing_path || st.field == Some(Field::FilesPath) {
        ui.field(addr, Field::FilesPath, r"C:\Users\…", Some(g::FOLDER), 12.5);
    } else {
        ui.p.fill(addr, 11.0, c.well);
        ui.p.stroke(addr, 11.0, 1.0, c.line);
        let mut inner = addr.inset(8.0, 0.0);
        ui.p.icon(loc_icon(f.location()), inner.cut_left(18.0), 13.0, c.dim);
        inner.cut_left(4.0);
        let crumbs = breadcrumbs(f.location(), &f.drives);
        let mut shown = Vec::new();
        let mut used = 0.0;
        let max_w = (inner.w - 28.0).max(60.0);
        for b in crumbs.iter().rev() {
            let lbl = crumb_label(b);
            let w = ui.p.measure(&lbl, 12.5, 400).min(160.0) + 18.0;
            if !shown.is_empty() && used + w + 14.0 > max_w {
                break;
            }
            used += w + 14.0;
            shown.push((b, lbl, w));
        }
        shown.reverse();
        for (idx, (b, lbl, w)) in shown.iter().enumerate() {
            let seg = inner.cut_left(*w).inset(0.0, 3.0);
            let is_last = idx + 1 == shown.len();
            ui.spot(seg, lbl, 7.0, Act::FilesNav(b.location.clone()));
            ui.center(lbl, seg.inset(4.0, 0.0), 12.5, if is_last { 600 } else { 400 }, if is_last { c.text } else { c.dim });
            if !is_last {
                ui.p.icon(g::RIGHT, inner.cut_left(12.0), 9.0, c.faint);
            }
        }
        if inner.w > 10.0 {
            let s = ui.spot(inner, tr("Edit path"), 8.0, Act::FilesEditPath(true));
            s.glow = None;
        }
    }

    // 3. Command Toolbar.
    a.cut_top(4.0);
    let cmd = a.cut_top(CMD_H);
    ui.p.fill(rect(cmd.x, cmd.bottom() - 1.0, cmd.w, 1.0), 0.0, c.line);
    let mut bar_r = cmd.inset(0.0, 4.0);

    let in_dir = f.current_dir().is_some();
    let in_recycle = *f.location() == Location::RecycleBin;
    let sel = f.selected();
    let has_sel = !sel.is_empty();
    let has_clip = f.clip.as_ref().is_some_and(|cl| !cl.paths.is_empty()) || smooth_platform::clipboard::has_files();

    if in_recycle {
        // Recycle Bin dedicated actions: Restore + Empty Recycle Bin.
        let rest_w = ui.p.measure(tr("Restore"), 12.5, 600) + 46.0;
        let rest_r = bar_r.cut_left(rest_w).inset(0.0, 1.0);
        if has_sel {
            ui.p.fill(rest_r, 10.0, c.card);
            ui.spot(rest_r, tr("Restore"), 10.0, Act::FilesRecycleRestore(sel.to_vec()));
            let mut q = rest_r.inset(10.0, 0.0);
            ui.p.icon(g::RESTORE, q.cut_left(14.0), 13.0, c.accent);
            q.cut_left(6.0);
            ui.text(tr("Restore"), q, 12.5, 600, c.text);
        } else {
            ui.p.fill(rest_r, 10.0, c.card.alpha(c.card.a * 0.5));
            let mut q = rest_r.inset(10.0, 0.0);
            ui.p.icon(g::RESTORE, q.cut_left(14.0), 13.0, c.faint);
            q.cut_left(6.0);
            ui.text(tr("Restore"), q, 12.5, 400, c.faint);
        }
        bar_r.cut_left(6.0);
        let emp_w = ui.p.measure(tr("Empty Recycle Bin"), 12.5, 600) + 46.0;
        let emp_r = bar_r.cut_left(emp_w).inset(0.0, 1.0);
        if !f.entries.is_empty() {
            ui.p.fill(emp_r, 10.0, c.bad.alpha(0.14));
            ui.spot(emp_r, tr("Empty Recycle Bin"), 10.0, Act::FilesConfirm(FileConfirm::EmptyRecycleBin));
            let mut q = emp_r.inset(10.0, 0.0);
            ui.p.icon(g::DELETE, q.cut_left(14.0), 13.0, c.bad);
            q.cut_left(6.0);
            ui.text(tr("Empty Recycle Bin"), q, 12.5, 600, c.bad);
        } else {
            ui.p.fill(emp_r, 10.0, c.card.alpha(c.card.a * 0.5));
            let mut q = emp_r.inset(10.0, 0.0);
            ui.p.icon(g::DELETE, q.cut_left(14.0), 13.0, c.faint);
            q.cut_left(6.0);
            ui.text(tr("Empty Recycle Bin"), q, 12.5, 400, c.faint);
        }
        bar_r.cut_left(6.0);
        ui.p.fill(rect(bar_r.x, bar_r.y + 6.0, 1.0, bar_r.h - 12.0), 0.0, c.line);
        bar_r.cut_left(7.0);
    } else {
        // "+ New" dropdown button.
        let new_w = ui.p.measure(tr("New"), 12.5, 600) + 58.0;
        let new_r = bar_r.cut_left(new_w).inset(0.0, 1.0);
        if in_dir {
            ui.p.fill(new_r, 10.0, c.card);
            ui.spot(new_r, tr("New"), 10.0, Act::Open(What::Menu(Menu::FilesNew)));
            let mut nq = new_r.inset(10.0, 0.0);
            ui.p.icon(g::ADD, nq.cut_left(14.0), 12.5, c.accent);
            nq.cut_left(6.0);
            ui.text(tr("New"), nq.cut_left(nq.w - 14.0), 12.5, 600, c.text);
            ui.p.icon(g::DOWN, nq, 9.5, c.dim);
        } else {
            ui.p.fill(new_r, 10.0, c.card.alpha(c.card.a * 0.5));
            let mut nq = new_r.inset(10.0, 0.0);
            ui.p.icon(g::ADD, nq.cut_left(14.0), 12.5, c.faint);
            nq.cut_left(6.0);
            ui.text(tr("New"), nq, 12.5, 400, c.faint);
        }
        bar_r.cut_left(6.0);
        ui.p.fill(rect(bar_r.x, bar_r.y + 6.0, 1.0, bar_r.h - 12.0), 0.0, c.line);
        bar_r.cut_left(7.0);

        // Cut / Copy / Paste / Rename / Copy path / Delete icons.
        let first_sel = sel.first().cloned();
        let tools: [(char, &str, bool, Act); 6] = [
            (g::CUT, tr("Cut"), has_sel, Act::FilesCut(sel.to_vec())),
            (g::COPY, tr("Copy"), has_sel, Act::FilesCopy(sel.to_vec())),
            (g::PASTE, tr("Paste"), in_dir && has_clip, Act::FilesPaste(None)),
            (g::RENAME, tr("Rename"), sel.len() == 1, first_sel.as_ref().map_or(Act::None, |p| Act::FilesRenameStart(p.clone()))),
            (g::SHARE, tr("Copy the path"), sel.len() == 1, first_sel.as_ref().map_or(Act::None, |p| Act::Copy(p.clone()))),
            (g::DELETE, tr("Delete"), has_sel, Act::FilesDelete(sel.to_vec(), false)),
        ];
        for (glyph, tip, enabled, act) in tools {
            let b = bar_r.cut_left(34.0).center(30.0, 30.0);
            if enabled {
                let s = ui.spot(b, tip, 9.0, act);
                s.tip = Some(tip.into());
                ui.p.icon(glyph, b, 14.5, if glyph == g::DELETE { c.bad } else { c.text });
            } else {
                ui.p.icon(glyph, b, 14.5, c.faint.alpha(c.faint.a * 0.42));
            }
        }
        bar_r.cut_left(4.0);
        ui.p.fill(rect(bar_r.x, bar_r.y + 6.0, 1.0, bar_r.h - 12.0), 0.0, c.line);
        bar_r.cut_left(7.0);
    }

    // Sort / View / Filter dropdowns.
    for (glyph, label, active, menu) in [
        (g::SORT, tr("Sort"), false, Menu::FilesSort),
        (if st.cfg.files.view == FileView::Grid { g::GRID } else { g::LIST }, tr("View"), false, Menu::FilesView),
        (g::FILTER, tr("Filter"), f.filter != FilterKind::All || st.cfg.files.show_hidden, Menu::FilesFilter),
    ] {
        let w = ui.p.measure(label, 12.5, 400) + 60.0;
        let b = bar_r.cut_left(w).inset(0.0, 1.0);
        if active {
            ui.p.fill(b, 9.0, c.accent.alpha(0.18));
        }
        ui.spot(b, label, 9.0, Act::Open(What::Menu(menu)));
        let mut q = b.inset(9.0, 0.0);
        ui.p.icon(glyph, q.cut_left(14.0), 13.0, if active { c.accent } else { c.dim });
        q.cut_left(6.0);
        ui.text(label, q.cut_left(q.w - 12.0), 12.5, 400, if active { c.accent } else { c.text });
        ui.p.icon(g::DOWN, q, 9.0, c.faint);
        bar_r.cut_left(4.0);
    }

    // Right-aligned Details pane toggle.
    let det_w = ui.p.measure(tr("Details"), 12.5, 600) + 48.0;
    let det_r = bar_r.cut_right(det_w).inset(0.0, 1.0);
    if st.cfg.files.details {
        ui.p.fill(det_r, 9.0, c.raised);
    }
    let ds = ui.spot(det_r, tr("Details"), 9.0, Act::FilesToggleDetails);
    ds.role = Role::Toggle(st.cfg.files.details);
    let mut dq = det_r.inset(9.0, 0.0);
    ui.p.icon(g::PANE, dq.cut_left(15.0), 13.5, if st.cfg.files.details { c.accent } else { c.dim });
    dq.cut_left(6.0);
    ui.text(tr("Details"), dq, 12.5, if st.cfg.files.details { 600 } else { 400 }, c.text);

    // 4. Bottom Status Bar.
    let mut foot = a.cut_bottom(FOOT_H);
    ui.p.fill(rect(foot.x, foot.y, foot.w, 1.0), 0.0, c.line);
    let (src, visible) = visible_entries(st);
    let count_n = match f.location() {
        Location::ThisPc => f.drives.len(),
        Location::Linux => f.wsl.len(),
        _ => visible.len(),
    };
    let fresh_msg = f.status_msg.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(5)).map(|(m, _)| m.as_str());
    let status = if let Some(msg) = fresh_msg {
        msg.to_string()
    } else if !sel.is_empty() {
        let sel_bytes: u64 = src.iter().filter(|e| !e.dir && sel.iter().any(|p| p.eq_ignore_ascii_case(&e.path))).map(|e| e.size).sum();
        let base = format!("{} · {}", plural(count_n as u64, "item", "items"), tr("{} selected").replace("{}", &sel.len().to_string()));
        if sel_bytes > 0 {
            format!("{base} · {}", file_bytes(sel_bytes))
        } else {
            base
        }
    } else {
        plural(count_n as u64, "item", "items")
    };
    // Bottom-left Settings shortcut.
    let set_w = ui.p.measure(tr("Settings"), 12.5, 400) + 48.0;
    let set_r = foot.cut_left(set_w).inset(0.0, 3.0);
    ui.spot(set_r, tr("Settings"), 8.0, Act::Open(What::Settings(Page::General)));
    let mut sq = set_r.inset(8.0, 0.0);
    ui.p.icon(g::SETTINGS, sq.cut_left(15.0), 13.0, c.dim);
    sq.cut_left(6.0);
    ui.text(tr("Settings"), sq, 12.5, 400, c.dim);
    foot.cut_left(12.0);
    ui.text(&status, foot.inset(0.0, 4.0), 12.0, 400, if fresh_msg.is_some() { c.accent } else { c.faint });

    // Subtle bottom-right resize grip indicator.
    if !f.maximized {
        let gbox = resize_grip(area.w, area.h);
        for (ox, oy) in [(13.0, 13.0), (17.0, 13.0), (13.0, 17.0)] {
            ui.p.fill(rect(gbox.right() - ox, gbox.bottom() - oy, 2.0, 2.0), 1.0, c.faint);
        }
    }

    // 5. Left Sidebar.
    let mut side = a.cut_left(SIDEBAR);
    ui.p.fill(rect(side.right() - 1.0, side.y + 4.0, 1.0, side.h - 8.0), 0.0, c.line);
    side = side.inset(2.0, 8.0);
    side.cut_right(6.0);

    nav_item(ui, &mut side, g::HOME, tr("Home"), *f.location() == Location::Home, false, None, 0.0, Act::FilesNav(Location::Home), Act::Open(What::Menu(Menu::FilesNavPlace(Location::Home))));
    nav_item(
        ui,
        &mut side,
        g::PICTURE,
        tr("Gallery"),
        *f.location() == Location::Gallery,
        false,
        None,
        0.0,
        Act::FilesNav(Location::Gallery),
        Act::Open(What::Menu(Menu::FilesNavPlace(Location::Gallery))),
    );
    let bin_badge = (f.recycle_count > 0).then(|| f.recycle_count.to_string());
    nav_item(
        ui,
        &mut side,
        g::DELETE,
        tr("Recycle Bin"),
        *f.location() == Location::RecycleBin,
        false,
        bin_badge.as_deref(),
        0.0,
        Act::FilesNav(Location::RecycleBin),
        Act::Open(What::Menu(Menu::RecycleBin)),
    );

    side.cut_top(6.0);
    ui.p.fill(rect(side.x + 8.0, side.y, side.w - 16.0, 1.0), 0.0, c.line);
    side.cut_top(7.0);

    for (name, path, _, glyph, pinned) in quick_access_folders(st) {
        let loc = Location::Path(path.clone());
        let active = f.location().is_same(&loc);
        nav_item(ui, &mut side, glyph, &name, active, pinned, None, 0.0, Act::FilesNav(loc), Act::Open(What::Menu(Menu::FilesDrive(path))));
    }

    side.cut_top(6.0);
    ui.p.fill(rect(side.x + 8.0, side.y, side.w - 16.0, 1.0), 0.0, c.line);
    side.cut_top(7.0);

    nav_item(ui, &mut side, g::SCREEN, tr("This PC"), *f.location() == Location::ThisPc, false, None, 0.0, Act::FilesNav(Location::ThisPc), Act::Open(What::Menu(Menu::FilesThisPc)));
    if f.pc_open {
        for d in &f.drives {
            let loc = Location::Path(d.path.clone());
            let active = f.location().is_same(&loc);
            nav_item(ui, &mut side, g::DISK, &d.title(), active, false, None, 14.0, Act::FilesNav(loc), Act::Open(What::Menu(Menu::FilesDrive(d.path.clone()))));
        }
    }
    nav_item(
        ui,
        &mut side,
        g::NETWORK,
        tr("Network"),
        *f.location() == Location::Network,
        false,
        None,
        0.0,
        Act::FilesNav(Location::Network),
        Act::Open(What::Menu(Menu::FilesNavPlace(Location::Network))),
    );
    if !f.wsl.is_empty() {
        nav_item(ui, &mut side, g::TERMINAL, "Linux", *f.location() == Location::Linux, false, None, 0.0, Act::FilesNav(Location::Linux), Act::Open(What::Menu(Menu::FilesNavPlace(Location::Linux))));
    }

    // 6. Optional Right Details / Quick Look Pane.
    if st.cfg.files.details && a.w > 640.0 {
        let det = a.cut_right(DETAILS_W);
        ui.p.fill(rect(det.x, det.y + 4.0, 1.0, det.h - 8.0), 0.0, c.line);
        draw_details(ui, det.inset(14.0, 12.0));
    }

    // 7. Main Scrollable Viewport.
    let main = a.inset(10.0, 4.0);
    let total = content_height(st, main.w).max(main.h);
    ui.out.body = Some((main, total));
}

#[allow(clippy::too_many_arguments)]
fn nav_item(ui: &mut Ui, y: &mut Rect, glyph: char, label: &str, active: bool, pinned: bool, badge: Option<&str>, indent: f32, act: Act, alt: Act) {
    if y.h < 32.0 {
        return;
    }
    let c = ui.c;
    let r = y.cut_top(32.0).inset(0.0, 1.0);
    if active {
        ui.p.fill(r, 9.0, c.raised);
        ui.p.fill(rect(r.x + 2.0, r.cy() - 7.0, 3.0, 14.0), 1.5, c.accent);
    }
    let s = ui.spot(r, label, 9.0, act);
    s.role = Role::Radio(active);
    s.alt = alt;
    let mut q = r.inset(10.0, 0.0);
    if indent > 0.0 {
        q.cut_left(indent);
    }
    ui.p.icon(glyph, q.cut_left(16.0), 13.5, if active { c.accent } else { c.dim });
    q.cut_left(9.0);
    if let Some(b) = badge {
        let bw = (ui.p.measure(b, 10.5, 600) + 12.0).max(20.0);
        let br = q.cut_right(bw).center(bw, 18.0);
        ui.p.fill(br, 9.0, c.well);
        ui.center(b, br, 10.5, 600, c.dim);
        q.cut_right(4.0);
    } else if pinned {
        ui.p.icon(g::PIN, q.cut_right(14.0), 10.5, c.faint);
        q.cut_right(4.0);
    }
    ui.text(label, q, 12.5, if active { 600 } else { 400 }, if active { c.text } else { c.dim });
}

fn draw_details(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let f = &st.files;
    let (src, _) = visible_entries(st);
    let sel = f.selected();
    let in_recycle = *f.location() == Location::RecycleBin;

    // Multi-selection summary & bulk actions.
    if sel.len() > 1 {
        let matched: Vec<&Entry> = src.iter().filter(|e| sel.iter().any(|p| p.eq_ignore_ascii_case(&e.path))).collect();
        let total_size: u64 = matched.iter().filter(|e| !e.dir).map(|e| e.size).sum();
        let pic_r = r.cut_top(108.0);
        ui.p.fill(pic_r, 14.0, c.card);
        ui.p.icon(g::COPY, pic_r, 38.0, c.accent);
        r.cut_top(12.0);
        let headline = tr("{} selected").replace("{}", &sel.len().to_string());
        ui.text(&headline, r.cut_top(22.0), 14.5, 600, c.text);
        if total_size > 0 {
            ui.text(&file_bytes(total_size), r.cut_top(20.0), 12.5, 400, c.dim);
        }
        r.cut_top(10.0);
        ui.p.fill(rect(r.x, r.y, r.w, 1.0), 0.0, c.line);
        r.cut_top(12.0);
        if in_recycle {
            if r.h >= 72.0 {
                ui.button(r.cut_top(34.0), Some(g::RESTORE), tr("Restore"), Kind::Primary, Act::FilesRecycleRestore(sel.to_vec()));
                r.cut_top(6.0);
                ui.button(r.cut_top(32.0), Some(g::DELETE), tr("Delete permanently"), Kind::Normal, Act::FilesConfirm(FileConfirm::RecyclePurge(sel.to_vec())));
            }
        } else if r.h >= 112.0 {
            ui.button(r.cut_top(34.0), Some(g::COPY), tr("Copy"), Kind::Primary, Act::FilesCopy(sel.to_vec()));
            r.cut_top(6.0);
            ui.button(r.cut_top(32.0), Some(g::ARCHIVE), tr("Compress to ZIP"), Kind::Normal, Act::FilesCompress(sel.to_vec()));
            r.cut_top(6.0);
            ui.button(r.cut_top(32.0), Some(g::DELETE), tr("Delete"), Kind::Normal, Act::FilesDelete(sel.to_vec(), false));
        }
        return;
    }

    let picked = sel.first().and_then(|p| src.iter().find(|e| e.path.eq_ignore_ascii_case(p)));
    let Some(e) = picked else {
        ui.empty(r, g::PANE, &loc_label(f.location(), &f.drives), tr("Select a file to see its details"));
        return;
    };

    let preview_matches = f.preview_path.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&e.path));
    if !e.dir && preview_matches && f.preview_text.is_some() {
        let snippet = f.preview_text.as_deref().unwrap_or("");
        let box_r = r.cut_top(148.0);
        ui.p.fill(box_r, 12.0, c.well);
        ui.p.stroke(box_r, 12.0, 1.0, c.line);
        let mut inner = box_r.inset(10.0, 8.0);
        for line in snippet.lines().take(9) {
            if inner.h < 14.0 {
                break;
            }
            let row = inner.cut_top(14.5);
            ui.text(line, row, 10.5, 400, c.dim);
        }
    } else {
        let pic_r = r.cut_top(116.0);
        if !e.dir && classify_ext(&e.ext) == FilterKind::Images {
            ui.p.fill(pic_r, 14.0, c.well);
            draw_entry_icon(ui, e, pic_r.inset(8.0, 8.0), 42.0, 1.0);
        } else {
            ui.p.fill(pic_r, 14.0, c.card);
            draw_entry_icon(ui, e, pic_r.center(56.0, 56.0), 42.0, 1.0);
        }
    }
    r.cut_top(12.0);
    let h = ui.para(&e.name, r, 14.0, c.text);
    r.cut_top(h + 4.0);
    ui.text(&entry_kind(e), r.cut_top(18.0), 12.0, 400, c.dim);
    r.cut_top(10.0);
    ui.p.fill(rect(r.x, r.y, r.w, 1.0), 0.0, c.line);
    r.cut_top(10.0);

    let mut meta_row = |label: &str, val: String| {
        if val.is_empty() || r.h < 38.0 {
            return;
        }
        ui.text(label, r.cut_top(16.0), 11.5, 600, c.faint);
        let h = ui.para(&val, r, 12.0, c.dim);
        r.cut_top(h + 8.0);
    };
    if e.dir {
        if preview_matches {
            if let Some((dirs, files)) = f.folder_info {
                let summary = format!("{} · {}", plural(dirs as u64, "folder", "folders"), plural(files as u64, "file", "files"));
                meta_row(tr("Contents"), summary);
            }
        }
    } else {
        meta_row(tr("Size"), file_bytes(e.size));
    }
    if e.modified > 0 {
        let label = if in_recycle { tr("Date deleted") } else { tr("Date modified") };
        meta_row(label, format!("{} {}", long_date(Date::of(e.modified)), clock((e.modified.rem_euclid(86_400)) / 60, st.h24())));
    }
    meta_row(if in_recycle { tr("Original location") } else { tr("Location") }, e.parent.clone());

    if in_recycle {
        if r.h >= 78.0 {
            r.cut_top(6.0);
            ui.button(r.cut_top(34.0), Some(g::RESTORE), tr("Restore"), Kind::Primary, Act::FilesRecycleRestore(vec![e.path.clone()]));
            r.cut_top(6.0);
            ui.button(r.cut_top(32.0), Some(g::DELETE), tr("Delete permanently"), Kind::Normal, Act::FilesConfirm(FileConfirm::RecyclePurge(vec![e.path.clone()])));
        }
    } else if r.h >= 78.0 {
        r.cut_top(6.0);
        ui.button(r.cut_top(34.0), Some(g::WINDOW), tr("Open"), Kind::Primary, Act::FilesActivate(e.path.clone(), e.dir));
        if !e.dir && r.h >= 76.0 {
            r.cut_top(6.0);
            ui.button(r.cut_top(32.0), Some(g::APPS), tr("Open with…"), Kind::Normal, Act::FilesOpenWith(e.path.clone()));
        }
        if r.h >= 38.0 {
            r.cut_top(6.0);
            ui.button(r.cut_top(32.0), Some(g::INFO), tr("Properties"), Kind::Normal, Act::FilesProperties(e.path.clone()));
        }
    }
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    let f = &st.files;
    let a = ui.p.area();

    // Background click target clears selection on left-click and opens context menu on right-click.
    let bg = ui.spot(a, "", 0.0, Act::FilesClearSelection);
    bg.glow = None;
    if f.current_dir().is_some() || *f.location() == Location::RecycleBin {
        bg.alt = Act::Open(What::Menu(Menu::FilesBlank));
    }

    match f.location() {
        Location::Home => draw_home(ui, a),
        Location::ThisPc => draw_this_pc(ui, a),
        Location::Linux => draw_linux(ui, a),
        Location::Network => ui.empty(rect(a.x, a.y + 20.0, a.w, 160.0), g::NETWORK, tr("Network"), tr("Enter a network address in the path bar")),
        Location::Gallery | Location::RecycleBin | Location::Path(_) => {
            if f.loading {
                ui.empty(rect(a.x, a.y + 20.0, a.w, 160.0), g::REFRESH, tr("Loading…"), "");
                return;
            }
            if let Some(err) = &f.error {
                ui.empty(rect(a.x, a.y + 20.0, a.w, 160.0), g::INFO, tr("Could not open this folder"), err);
                if let Location::Path(path) = f.location() {
                    ui.button(rect(a.x, a.y + 182.0, a.w, 32.0).inset(12.0, 0.0), Some(g::FOLDER), tr("Open in Windows Explorer"), Kind::Normal, Act::FilesExplorer(path.clone()));
                }
                return;
            }
            let (src, idx) = visible_entries(st);
            if idx.is_empty() {
                let q = st.draft(Field::FilesSearch);
                if !q.trim().is_empty() {
                    ui.empty(rect(a.x, a.y + 20.0, a.w, 160.0), g::SEARCH, tr("Nothing found"), q);
                } else if *f.location() == Location::RecycleBin {
                    ui.empty(rect(a.x, a.y + 20.0, a.w, 160.0), g::DELETE, tr("Recycle Bin is empty"), "");
                } else {
                    ui.empty(rect(a.x, a.y + 20.0, a.w, 160.0), g::FOLDER, tr("This folder is empty"), "");
                }
                return;
            }
            if *f.location() == Location::RecycleBin {
                draw_list(ui, a, src, &idx, ListMode::Recycle);
            } else if st.cfg.files.view == FileView::Grid || *f.location() == Location::Gallery {
                draw_grid(ui, a, src, &idx);
            } else {
                draw_list(ui, a, src, &idx, ListMode::Normal);
            }
        }
    }
}

fn draw_home(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let f = &st.files;
    a.cut_top(8.0);

    // Collapsible "Quick access" header.
    let mut qa_head = a.cut_top(30.0);
    let toggle_r = qa_head.cut_left(180.0);
    ui.spot(toggle_r, tr("Quick access"), 8.0, Act::FilesToggleSection(0));
    ui.p.icon(if f.quick_open { g::DOWN } else { g::RIGHT }, rect(toggle_r.x + 4.0, toggle_r.y, 16.0, toggle_r.h), 10.0, c.dim);
    ui.text(tr("Quick access"), rect(toggle_r.x + 24.0, toggle_r.y, toggle_r.w - 24.0, toggle_r.h), 13.5, 600, c.text);

    if f.quick_open {
        a.cut_top(4.0);
        let qa = quick_access_folders(st);
        let cols = ((a.w / 205.0).floor() as usize).clamp(2, 4);
        let gap = 8.0;
        let cw = (a.w - gap * (cols as f32 - 1.0)) / cols as f32;
        for row in qa.chunks(cols) {
            let line = a.cut_top(54.0);
            for (i, (name, path, sub, glyph, pinned)) in row.iter().enumerate() {
                let card = rect(line.x + i as f32 * (cw + gap), line.y, cw, 50.0);
                let s = ui.spot(card, name, 12.0, Act::FilesNav(Location::Path(path.clone())));
                s.alt = Act::Open(What::Menu(Menu::FilesDrive(path.clone())));
                if ui.p.sees(card) {
                    ui.p.fill(card, 12.0, c.card);
                    let mut q = card.inset(12.0, 6.0);
                    let ic = q.cut_left(30.0);
                    ui.p.icon(*glyph, ic, 22.0, c.accent);
                    q.cut_left(10.0);
                    if *pinned {
                        ui.p.icon(g::PIN, rect(q.right() - 12.0, q.bottom() - 14.0, 12.0, 12.0), 10.0, c.faint);
                    }
                    ui.text(name, rect(q.x, q.y + 1.0, q.w - 14.0, 18.0), 13.0, 600, c.text);
                    ui.text(sub, rect(q.x, q.y + 20.0, q.w - 16.0, 16.0), 11.5, 400, c.dim);
                }
            }
            a.cut_top(4.0);
        }
        a.cut_top(8.0);
    }

    // Collapsible "Recent" / "Pinned" section.
    let mut fav_head = a.cut_top(34.0);
    let chev = fav_head.cut_left(24.0);
    ui.spot(chev, tr("Recent"), 8.0, Act::FilesToggleSection(1));
    ui.p.icon(if f.fav_open { g::DOWN } else { g::RIGHT }, chev, 10.0, c.dim);
    let pw = ((ui.p.measure(tr("Recent"), 12.5, 600).max(ui.p.measure(tr("Pinned"), 12.5, 600)) + 28.0) * 2.0).clamp(180.0, (fav_head.w - 12.0).max(180.0));
    let pills = fav_head.cut_left(pw).inset(0.0, 1.0);
    ui.segments(
        pills,
        &[
            (tr("Recent").into(), f.tab().home_tab == HomeTab::Favourites, Act::FilesHomeTab(HomeTab::Favourites)),
            (tr("Pinned").into(), f.tab().home_tab == HomeTab::Recent, Act::FilesHomeTab(HomeTab::Recent)),
        ],
    );
    a.cut_top(6.0);

    if f.fav_open {
        let (src, idx) = visible_entries(st);
        if idx.is_empty() {
            let empty_msg = if f.tab().home_tab == HomeTab::Recent { tr("No pinned folders") } else { tr("No recent files") };
            ui.empty(rect(a.x, a.y + 10.0, a.w, 120.0), if f.tab().home_tab == HomeTab::Recent { g::PIN } else { g::FILE }, empty_msg, "");
        } else {
            draw_list(ui, a, src, &idx, ListMode::HomePlace);
        }
    }
}

fn draw_this_pc(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    a.cut_top(8.0);
    ui.text(tr("Devices and drives"), a.cut_top(28.0), 13.5, 600, c.text);
    a.cut_top(6.0);
    let cols = ((a.w / 240.0).floor() as usize).clamp(1, 4);
    let gap = 10.0;
    let cw = (a.w - gap * (cols as f32 - 1.0)) / cols as f32;
    for row in st.files.drives.chunks(cols) {
        let line = a.cut_top(76.0);
        for (i, d) in row.iter().enumerate() {
            let card = rect(line.x + i as f32 * (cw + gap), line.y, cw, 72.0);
            let s = ui.spot(card, &d.title(), 16.0, Act::FilesNav(Location::Path(d.path.clone())));
            s.alt = Act::Open(What::Menu(Menu::FilesDrive(d.path.clone())));
            if ui.p.sees(card) {
                ui.card(card);
                let mut q = card.inset(14.0, 10.0);
                ui.p.icon(g::DISK, q.cut_left(34.0), 26.0, c.accent);
                q.cut_left(10.0);
                ui.text(&d.title(), q.cut_top(20.0), 13.0, 600, c.text);
                q.cut_top(4.0);
                let bar = q.cut_top(7.0);
                ui.p.fill(bar, 3.5, c.track);
                let ratio = d.ratio();
                let fill_col = if ratio > 0.9 {
                    c.bad
                } else if ratio > 0.8 {
                    c.warn
                } else {
                    c.accent
                };
                ui.p.fill(rect(bar.x, bar.y, (bar.w * ratio).max(4.0), bar.h), 3.5, fill_col);
                q.cut_top(4.0);
                let info = tr("{} free of {}").replacen("{}", &bytes(d.free()), 1).replacen("{}", &bytes(d.total), 1);
                ui.text(&info, q, 11.5, 400, c.dim);
            }
        }
        a.cut_top(10.0);
    }
}

fn draw_linux(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    a.cut_top(8.0);
    ui.text("Linux (WSL)", a.cut_top(28.0), 13.5, 600, c.text);
    a.cut_top(6.0);
    let cols = ((a.w / 220.0).floor() as usize).clamp(1, 4);
    let gap = 10.0;
    let cw = (a.w - gap * (cols as f32 - 1.0)) / cols as f32;
    for row in st.files.wsl.chunks(cols) {
        let line = a.cut_top(62.0);
        for (i, (name, path)) in row.iter().enumerate() {
            let card = rect(line.x + i as f32 * (cw + gap), line.y, cw, 58.0);
            let s = ui.spot(card, name, 16.0, Act::FilesNav(Location::Path(path.clone())));
            s.alt = Act::Open(What::Menu(Menu::FilesDrive(path.clone())));
            if ui.p.sees(card) {
                ui.card(card);
                let mut q = card.inset(14.0, 8.0);
                ui.p.icon(g::TERMINAL, q.cut_left(28.0), 22.0, c.accent);
                q.cut_left(10.0);
                ui.text(name, q.cut_top(22.0), 13.5, 600, c.text);
                ui.text(path, q, 11.5, 400, c.dim);
            }
        }
        a.cut_top(10.0);
    }
}

fn draw_list(ui: &mut Ui, mut a: Rect, src: &[Entry], idx: &[usize], mode: ListMode) {
    let (st, c) = (ui.st, ui.c);
    let f = &st.files;
    let show_place = mode != ListMode::Normal;
    let row_h = if show_place { 44.0 } else { ROW_H };

    // Column header row (progressively collapse secondary columns on narrow widths).
    let head = a.cut_top(HEAD_H);
    let size_w = if head.w >= 340.0 { 88.0 } else { 0.0 };
    let type_w = if head.w >= 470.0 { 116.0 } else { 0.0 };
    let date_w = if head.w >= 580.0 { 138.0 } else { 0.0 };
    let name_w = (head.w - size_w - type_w - date_w - 16.0).max(120.0);
    let date_col_label = if mode == ListMode::Recycle { tr("Date deleted") } else { tr("Date modified") };
    let mut cols = vec![(rect(head.x + 12.0, head.y, name_w, head.h), tr("Name"), smooth_core::files::SortBy::Name)];
    if date_w > 0.0 {
        cols.push((rect(head.x + 12.0 + name_w, head.y, date_w, head.h), date_col_label, smooth_core::files::SortBy::Modified));
    }
    if type_w > 0.0 {
        cols.push((rect(head.x + 12.0 + name_w + date_w, head.y, type_w, head.h), tr("Type"), smooth_core::files::SortBy::Type));
    }
    if size_w > 0.0 {
        cols.push((rect(head.x + 12.0 + name_w + date_w + type_w, head.y, size_w, head.h), tr("Size"), smooth_core::files::SortBy::Size));
    }
    for (r, label, sb) in cols {
        let active = f.sort == sb;
        let arrow = if active {
            if f.asc {
                " ↑"
            } else {
                " ↓"
            }
        } else {
            ""
        };
        ui.spot(r, label, 7.0, Act::FilesSort(sb));
        ui.text(&format!("{label}{arrow}"), r.inset(4.0, 0.0), 12.0, if active { 600 } else { 400 }, if active { c.text } else { c.faint });
    }
    ui.p.fill(rect(head.x, head.bottom() - 1.0, head.w, 1.0), 0.0, c.line);

    let cut_set = f.clip.as_ref().filter(|cl| cl.op == smooth_core::files::ClipOp::Cut);

    for &i in idx {
        let e = &src[i];
        let row = a.cut_top(row_h);
        let q = row.inset(2.0, 1.0);
        let selected = f.selected().iter().any(|p| p.eq_ignore_ascii_case(&e.path));
        let is_cut = cut_set.is_some_and(|cl| cl.paths.iter().any(|p| p.eq_ignore_ascii_case(&e.path)));
        let renaming = mode != ListMode::Recycle && f.renaming.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&e.path));

        if !renaming {
            let s = ui.spot(q, &e.name, 10.0, Act::FilesSelect(e.path.clone()));
            s.role = Role::Radio(selected);
            s.alt = if mode == ListMode::Recycle { Act::Open(What::Menu(Menu::RecycleEntry(e.path.clone()))) } else { Act::Open(What::Menu(Menu::FileEntry(e.path.clone(), e.dir))) };
        }
        let visible = ui.p.sees(row);
        if visible && selected {
            ui.p.fill(q, 10.0, c.accent.alpha(if c.dark { 0.22 } else { 0.16 }));
            ui.p.stroke(q, 10.0, 1.0, c.accent.alpha(0.45));
        }
        if renaming {
            // Paint inline rename field AFTER row selection fill so it is never obscured.
            ui.field(rect(q.x + 36.0, q.y + 3.0, (name_w - 30.0).max(140.0), q.h - 6.0), Field::FilesRename, &e.name, None, 13.0);
        }
        if !visible {
            continue;
        }

        let alpha = if is_cut || e.hidden { 0.52 } else { 1.0 };
        let icon_r = rect(q.x + 10.0, q.cy() - 10.0, 20.0, 20.0);
        draw_entry_icon(ui, e, icon_r, 15.0, alpha);

        if !renaming {
            let text_col = c.text.alpha(alpha);
            if show_place {
                let place = short_place(&e.parent, &f.home_dir);
                ui.text(&e.name, rect(q.x + 38.0, q.y + 4.0, name_w - 34.0, 18.0), 13.0, 400, text_col);
                ui.text(&place, rect(q.x + 38.0, q.y + 22.0, name_w - 34.0, 16.0), 11.0, 400, c.faint);
            } else {
                ui.text(&e.name, rect(q.x + 38.0, q.y, name_w - 34.0, q.h), 13.0, 400, text_col);
            }
        }

        if date_w > 0.0 {
            ui.text(&format_date(st, e.modified), rect(head.x + 16.0 + name_w, q.y, date_w - 8.0, q.h), 12.0, 400, c.dim.alpha(alpha));
        }
        if type_w > 0.0 {
            ui.text(&entry_kind(e), rect(head.x + 16.0 + name_w + date_w, q.y, type_w - 8.0, q.h), 12.0, 400, c.dim.alpha(alpha));
        }
        if size_w > 0.0 && !e.dir {
            ui.right(&file_bytes(e.size), rect(head.x + 12.0 + name_w + date_w + type_w, q.y, size_w - 10.0, q.h), 12.0, 400, c.dim.alpha(alpha));
        }
    }
}

fn draw_grid(ui: &mut Ui, mut a: Rect, src: &[Entry], idx: &[usize]) {
    let (st, c) = (ui.st, ui.c);
    let f = &st.files;
    a.cut_top(8.0);
    let gap = 8.0;
    let cols = ((a.w / (GRID_CELL + gap)).floor() as usize).clamp(2, 8);
    let cw = (a.w - gap * (cols as f32 - 1.0)) / cols as f32;
    let cut_set = f.clip.as_ref().filter(|cl| cl.op == smooth_core::files::ClipOp::Cut);

    for row in idx.chunks(cols) {
        let line = a.cut_top(GRID_CELL + 2.0);
        for (col_i, &i) in row.iter().enumerate() {
            let e = &src[i];
            let card = rect(line.x + col_i as f32 * (cw + gap), line.y, cw, GRID_CELL);
            let selected = f.selected().iter().any(|p| p.eq_ignore_ascii_case(&e.path));
            let is_cut = cut_set.is_some_and(|cl| cl.paths.iter().any(|p| p.eq_ignore_ascii_case(&e.path)));
            let renaming = f.renaming.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(&e.path));
            let alpha = if is_cut || e.hidden { 0.52 } else { 1.0 };

            let mut q = card.inset(8.0, 8.0);
            let pic = q.cut_top(70.0);
            q.cut_top(4.0);

            if !renaming {
                let s = ui.spot(card, &e.name, 13.0, Act::FilesSelect(e.path.clone()));
                s.role = Role::Radio(selected);
                s.alt = Act::Open(What::Menu(Menu::FileEntry(e.path.clone(), e.dir)));
            }
            let visible = ui.p.sees(card);
            if visible {
                ui.p.fill(card, 13.0, if selected { c.accent.alpha(if c.dark { 0.22 } else { 0.16 }) } else { c.card });
                if selected {
                    ui.p.stroke(card, 13.0, 1.0, c.accent.alpha(0.55));
                }
            }
            if renaming {
                // Paint inline rename field AFTER card fill so it stays visible in Grid view.
                ui.field(rect(q.x, q.y, q.w, 28.0), Field::FilesRename, &e.name, None, 12.0);
            }
            if !visible {
                continue;
            }
            if !e.dir && classify_ext(&e.ext) == FilterKind::Images {
                draw_entry_icon(ui, e, pic, 34.0, alpha);
            } else {
                draw_entry_icon(ui, e, pic.center(44.0, 44.0), 34.0, alpha);
            }
            if !renaming {
                ui.center(&e.name, q, 12.0, 400, c.text.alpha(alpha));
            }
        }
        a.cut_top(gap);
    }
}

fn format_int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn long_stamp(st: &State, ts: i64) -> String {
    if ts <= 0 {
        return "—".into();
    }
    format!("{} · {}", long_date(Date::of(ts)), clock((ts.rem_euclid(86_400)) / 60, st.h24()))
}

pub fn props_size(st: &State) -> (f32, f32) {
    let is_drive = st.files.props.as_ref().is_some_and(|p| p.is_drive);
    if is_drive {
        (448.0, 392.0)
    } else {
        (456.0, 522.0)
    }
}

pub fn draw_props(ui: &mut Ui, path: &str) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(18.0, 16.0);

    // Header bar with icon, editable name (or drive title), and window controls.
    let mut head = a.cut_top(52.0);
    let close_r = head.cut_right(32.0).center(30.0, 30.0);
    ui.icon_button(close_r, g::CLOSE, tr("Close"), Act::CloseMenu).tip = Some(tr("Close").into());
    let min_r = head.cut_right(32.0).center(30.0, 30.0);
    ui.icon_button(min_r, g::MINIMIZE, tr("Minimize"), Act::CloseMenu).tip = Some(tr("Minimize").into());
    head.cut_right(6.0);

    let props = st.files.props.as_ref().filter(|p| p.path.eq_ignore_ascii_case(path));
    let ic_r = head.cut_left(48.0).center(48.0, 48.0);
    ui.p.fill(ic_r, 13.0, c.card);
    if let Some(p) = props {
        if p.is_drive {
            ui.p.icon(g::DISK, ic_r, 24.0, c.accent);
        } else if p.dir {
            ui.p.icon(g::FOLDER, ic_r, 24.0, c.accent);
        } else {
            let fake =
                Entry { name: p.name.clone(), path: p.path.clone(), parent: p.parent.clone(), dir: false, size: p.size, modified: p.modified, ext: p.ext.clone(), hidden: p.hidden, system: p.system };
            draw_entry_icon(ui, &fake, ic_r.inset(6.0, 6.0), 24.0, 1.0);
        }
    } else {
        ui.p.icon(g::INFO, ic_r, 22.0, c.accent);
    }
    head.cut_left(12.0);

    if let Some(p) = props {
        if p.is_drive {
            let letter = p.path.chars().next().unwrap_or('C');
            let title = if p.drive_label.is_empty() { format!("{} ({letter}:)", tr("Local Disk")) } else { format!("{} ({letter}:)", p.drive_label) };
            ui.text(&title, head.cut_top(26.0), 15.5, 600, c.text);
            let fs = p.fs_name.as_deref().unwrap_or("NTFS");
            ui.text(fs, head, 12.0, 400, c.dim);
        } else {
            ui.field(head.cut_top(34.0), Field::PropsName, &p.name, None, 13.5);
            let kind = if p.dir {
                tr("File folder").to_string()
            } else if p.ext.is_empty() {
                tr("File").to_string()
            } else {
                format!("{} {}", p.ext.to_ascii_uppercase(), tr("File"))
            };
            ui.text(&kind, rect(head.x + 12.0, head.y + 2.0, head.w - 12.0, 16.0), 11.5, 400, c.dim);
        }
    } else {
        ui.text(tr("Properties"), head.cut_top(24.0), 15.0, 600, c.text);
        ui.text(tr("Loading…"), head, 12.0, 400, c.dim);
        return;
    }

    let p = props.unwrap();
    a.cut_top(12.0);

    // Footer action bar pinned at bottom.
    let mut foot = a.cut_bottom(36.0);
    a.cut_bottom(10.0);
    let win_r = foot.cut_right(36.0).center(34.0, 34.0);
    let ws = ui.icon_button(win_r, g::MORE, tr("Windows Properties"), Act::FilesWindowsProps(p.path.clone()));
    ws.tip = Some(tr("Windows Properties").into());
    foot.cut_right(8.0);
    let cols = foot.columns(2, 8.0);
    ui.button(cols[0], Some(g::WINDOW), tr("Open"), Kind::Primary, Act::FilesActivate(p.path.clone(), p.dir));
    if p.dir {
        ui.button(cols[1], Some(g::TERMINAL), tr("Open in Terminal"), Kind::Normal, Act::FilesTerminal(p.path.clone()));
    } else {
        ui.button(cols[1], Some(g::APPS), tr("Open with…"), Kind::Normal, Act::FilesOpenWith(p.path.clone()));
    }

    if p.is_drive {
        let stor = a.cut_top(116.0);
        ui.card(stor);
        let mut q = stor.inset(14.0, 12.0);
        ui.text(tr("Storage"), q.cut_top(20.0), 12.5, 600, c.text);
        q.cut_top(8.0);
        let bar = q.cut_top(10.0);
        ui.p.fill(bar, 5.0, c.track);
        let ratio = if p.drive_total == 0 { 0.0 } else { (p.drive_used as f64 / p.drive_total as f64).clamp(0.0, 1.0) as f32 };
        let fill_col = if ratio > 0.9 {
            c.bad
        } else if ratio > 0.8 {
            c.warn
        } else {
            c.accent
        };
        ui.p.fill(rect(bar.x, bar.y, (bar.w * ratio).max(6.0), bar.h), 5.0, fill_col);
        q.cut_top(12.0);
        let free = p.drive_total.saturating_sub(p.drive_used);
        let stats = q.columns(3, 8.0);
        for (cell, lbl, val) in [(stats[0], tr("Used"), bytes(p.drive_used)), (stats[1], tr("Free"), bytes(free)), (stats[2], tr("Total"), bytes(p.drive_total))] {
            ui.text(lbl, rect(cell.x, cell.y, cell.w, 16.0), 11.0, 600, c.faint);
            ui.text(&val, rect(cell.x, cell.y + 18.0, cell.w, 20.0), 13.0, 600, c.text);
        }
        a.cut_top(10.0);
        let info = a.cut_top(88.0);
        ui.card(info);
        let mut iq = info.inset(14.0, 10.0);
        prop_row(ui, iq.cut_top(32.0), tr("Location"), &p.path, Some(Act::Copy(p.path.clone())));
        ui.p.fill(rect(iq.x, iq.y, iq.w, 1.0), 0.0, c.line);
        iq.cut_top(4.0);
        prop_row(ui, iq.cut_top(32.0), tr("File system"), p.fs_name.as_deref().unwrap_or("—"), None);
        return;
    }

    // 1. General info card: Location + Size.
    let gen = a.cut_top(116.0);
    ui.card(gen);
    let mut gq = gen.inset(14.0, 10.0);
    prop_row(ui, gq.cut_top(30.0), tr("Location"), &p.parent, Some(Act::Copy(p.path.clone())));
    ui.p.fill(rect(gq.x, gq.y + 2.0, gq.w, 1.0), 0.0, c.line);
    gq.cut_top(6.0);
    let size_text = if p.dir {
        if p.calculating {
            tr("Calculating…").to_string()
        } else {
            file_bytes(p.folder_bytes.unwrap_or(0))
        }
    } else {
        format!("{} ({} B)", file_bytes(p.size), format_int(p.size))
    };
    prop_row(ui, gq.cut_top(28.0), tr("Size"), &size_text, None);
    if p.dir {
        let count_text = if p.calculating { "—".to_string() } else { format!("{} · {}", plural(p.folder_dirs as u64, "folder", "folders"), plural(p.folder_files as u64, "file", "files")) };
        prop_row(ui, gq.cut_top(26.0), tr("Contents"), &count_text, None);
    } else {
        prop_row(ui, gq.cut_top(26.0), tr("Type"), &if p.ext.is_empty() { tr("File").to_string() } else { format!(".{}", p.ext) }, None);
    }

    a.cut_top(10.0);
    // 2. Timestamps card.
    let dates = a.cut_top(110.0);
    ui.card(dates);
    let mut dq = dates.inset(14.0, 10.0);
    prop_row(ui, dq.cut_top(28.0), tr("Created"), &long_stamp(st, p.created), None);
    ui.p.fill(rect(dq.x, dq.y + 1.0, dq.w, 1.0), 0.0, c.line);
    dq.cut_top(3.0);
    prop_row(ui, dq.cut_top(28.0), tr("Date modified"), &long_stamp(st, p.modified), None);
    ui.p.fill(rect(dq.x, dq.y + 1.0, dq.w, 1.0), 0.0, c.line);
    dq.cut_top(3.0);
    prop_row(ui, dq.cut_top(28.0), tr("Accessed"), &long_stamp(st, p.accessed), None);

    a.cut_top(10.0);
    // 3. Attributes toggles card.
    let attr = a.cut_top(92.0);
    ui.card(attr);
    let mut aq = attr.inset(14.0, 6.0);
    let ro_r = aq.cut_top(38.0);
    ui.text(tr("Read-only"), rect(ro_r.x, ro_r.y, ro_r.w - 56.0, ro_r.h), 13.0, 400, c.text);
    ui.toggle(ro_r, 2.0, 10.0, p.readonly, tr("Read-only"), Act::FilesSetAttr(p.path.clone(), !p.readonly, p.hidden));
    ui.p.fill(rect(aq.x, aq.y, aq.w, 1.0), 0.0, c.line);
    aq.cut_top(2.0);
    let hid_r = aq.cut_top(38.0);
    ui.text(tr("Hidden"), rect(hid_r.x, hid_r.y, hid_r.w - 56.0, hid_r.h), 13.0, 400, c.text);
    ui.toggle(hid_r, 2.0, 10.0, p.hidden, tr("Hidden"), Act::FilesSetAttr(p.path.clone(), p.readonly, !p.hidden));
}

fn prop_row(ui: &mut Ui, mut r: Rect, label: &str, value: &str, copy: Option<Act>) {
    let c = ui.c;
    let lw = 112.0;
    ui.text(label, r.cut_left(lw), 12.0, 600, c.faint);
    if let Some(act) = copy {
        let cr = r.cut_right(28.0).center(26.0, 26.0);
        let s = ui.icon_button(cr, g::COPY, tr("Copy the path"), act);
        s.tip = Some(tr("Copy the path").into());
        r.cut_right(4.0);
    }
    ui.text(value, r, 12.5, 400, c.text);
}

pub fn open_with_size() -> (f32, f32) {
    (404.0, 456.0)
}

fn open_with_candidates(st: &State) -> Vec<(String, String, IconRef, bool)> {
    let q = smooth_core::search::plain(st.draft(Field::OpenWithSearch).trim());
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for app in &st.files.open_with {
        if !q.is_empty() && !smooth_core::search::plain(&app.name).contains(&q) {
            continue;
        }
        if seen.insert(app.name.to_ascii_lowercase()) {
            out.push((app.name.clone(), app.exe.clone(), IconRef::File(format!("ficon:{}", app.exe)), true));
        }
    }
    for app in &st.apps {
        if app.target.is_empty() {
            continue;
        }
        if !q.is_empty() && !smooth_core::search::plain(&app.name).contains(&q) {
            continue;
        }
        if seen.insert(app.name.to_ascii_lowercase()) {
            out.push((app.name.clone(), app.target.clone(), IconRef::App(app.id.clone()), false));
        }
    }
    out
}

pub fn draw_open_with(ui: &mut Ui, path: &str) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(16.0, 14.0);

    let mut head = a.cut_top(44.0);
    let close_r = head.cut_right(32.0).center(30.0, 30.0);
    ui.icon_button(close_r, g::CLOSE, tr("Close"), Act::CloseMenu).tip = Some(tr("Close").into());
    let min_r = head.cut_right(32.0).center(30.0, 30.0);
    ui.icon_button(min_r, g::MINIMIZE, tr("Minimize"), Act::CloseMenu).tip = Some(tr("Minimize").into());
    let fname = std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
    ui.text(tr("Open with"), head.cut_top(22.0), 15.0, 600, c.text);
    ui.text(fname, head, 12.0, 400, c.dim);

    a.cut_top(8.0);
    ui.field(a.cut_top(34.0), Field::OpenWithSearch, tr("Search apps"), Some(g::SEARCH), 12.5);
    a.cut_top(8.0);

    let mut foot = a.cut_bottom(36.0);
    a.cut_bottom(8.0);
    let more_w = ui.p.measure(tr("More apps"), 13.0, 600) + 56.0;
    ui.button(foot.cut_left(more_w), Some(g::APPS), tr("More apps"), Kind::Normal, Act::FilesWindowsOpenWith(path.to_string()));
    let close_w = ui.p.measure(tr("Cancel"), 13.0, 600) + 34.0;
    ui.button(foot.cut_right(close_w), None, tr("Cancel"), Kind::Quiet, Act::CloseMenu);

    let list = open_with_candidates(st);
    let total = (list.len().max(1) as f32) * 44.0 + 8.0;
    ui.out.body = Some((a, total));
}

pub fn open_with_body(ui: &mut Ui, path: &str) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let list = open_with_candidates(st);
    if list.is_empty() {
        ui.empty(rect(a.x, a.y + 10.0, a.w, 120.0), g::APPS, tr("Nothing found"), "");
        return;
    }
    for (name, exe, icon, recommended) in list {
        let row = a.cut_top(44.0);
        let q = row.inset(2.0, 2.0);
        ui.spot(q, &name, 11.0, Act::FilesLaunchWith(exe.clone(), path.to_string()));
        if !ui.p.sees(row) {
            continue;
        }
        let mut inner = q.inset(10.0, 0.0);
        let ir = inner.cut_left(26.0).center(24.0, 24.0);
        match &icon {
            IconRef::File(k) => {
                if let Some(b) = st.icon(k) {
                    ui.p.image_fit(&b, ir, 1.0);
                } else {
                    ui.p.icon(g::APPS, ir, 16.0, c.accent);
                }
            }
            _ => ui.picture(&icon, ir),
        }
        inner.cut_left(10.0);
        if recommended {
            let bw = ui.p.measure(tr("Recommended"), 10.5, 600) + 14.0;
            let br = inner.cut_right(bw).center(bw, 20.0);
            ui.p.fill(br, 10.0, c.accent.alpha(0.16));
            ui.center(tr("Recommended"), br, 10.5, 600, c.accent);
            inner.cut_right(6.0);
        }
        ui.text(&name, inner, 13.0, if recommended { 600 } else { 400 }, c.text);
    }
}

pub fn confirm_size() -> (f32, f32) {
    (404.0, 184.0)
}

pub fn draw_confirm(ui: &mut Ui, kind: &FileConfirm) {
    let c = ui.c;
    let mut a = ui.p.area().inset(20.0, 18.0);
    let (title, body, confirm_label, confirm_act) = match kind {
        FileConfirm::EmptyRecycleBin => {
            (tr("Empty Recycle Bin?").to_string(), tr("All items in the Recycle Bin will be permanently deleted.").to_string(), tr("Empty Recycle Bin").to_string(), Act::FilesRecycleEmpty)
        }
        FileConfirm::PermanentDelete(paths) => (
            tr("Delete permanently?").to_string(),
            tr("{} will be permanently deleted and cannot be recovered.").replace("{}", &plural(paths.len() as u64, "item", "items")),
            tr("Delete permanently").to_string(),
            Act::FilesDelete(paths.clone(), true),
        ),
        FileConfirm::RecyclePurge(paths) => (
            tr("Delete permanently?").to_string(),
            tr("{} will be permanently deleted and cannot be recovered.").replace("{}", &plural(paths.len() as u64, "item", "items")),
            tr("Delete permanently").to_string(),
            Act::FilesRecyclePurge(paths.clone()),
        ),
    };

    let mut top = a.cut_top(38.0);
    let ic = top.cut_left(36.0).center(34.0, 34.0);
    ui.p.fill(ic, 10.0, c.bad.alpha(0.16));
    ui.p.icon(g::DELETE, ic, 17.0, c.bad);
    top.cut_left(12.0);
    ui.text(&title, top, 15.5, 600, c.text);

    a.cut_top(8.0);
    ui.para(&body, a.cut_top(48.0), 13.0, c.dim);

    let mut foot = a.cut_bottom(36.0);
    let confirm_w = (ui.p.measure(&confirm_label, 13.0, 600) + 34.0).max(126.0);
    let conf_r = foot.cut_right(confirm_w);
    ui.p.fill(conf_r, 12.0, c.bad);
    ui.center(&confirm_label, conf_r.inset(8.0, 0.0), 13.0, 600, c.on_accent);
    ui.spot(conf_r, &confirm_label, 12.0, confirm_act);

    foot.cut_right(8.0);
    let cancel_w = (ui.p.measure(tr("Cancel"), 13.0, 600) + 34.0).max(88.0);
    ui.button(foot.cut_right(cancel_w), None, tr("Cancel"), Kind::Normal, Act::CloseMenu);
}

pub fn display_size(st: &State) -> (f32, f32) {
    let multi = st.display_infos.len() > 1;
    let d = st.display_infos.get(st.display_pick).or_else(|| st.display_infos.first());
    let has_rates = d.is_some_and(|x| x.rates.len() > 1);
    let has_bright = d.is_some_and(|x| st.screens.iter().any(|s| s.monitor == x.monitor)) || !st.screens.is_empty();
    let mut h = 16.0 + 52.0 + 12.0; // padding + header
    if multi {
        h += 42.0;
    }
    h += if has_rates { 104.0 } else { 78.0 } + 10.0; // display card
    h += if has_bright { 134.0 } else { 90.0 } + 10.0; // brightness + night + dark card
    h += 104.0 + 12.0; // smooth scale + theme card
    h += 36.0 + 16.0; // footer + bottom padding
    (456.0, h)
}

pub fn draw_display(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(18.0, 16.0);
    let d = st.display_infos.get(st.display_pick).or_else(|| st.display_infos.first());

    // Header matching Smooth's glass Properties dialog.
    let mut head = a.cut_top(52.0);
    let close_r = head.cut_right(32.0).center(30.0, 30.0);
    ui.icon_button(close_r, g::CLOSE, tr("Close"), Act::CloseMenu).tip = Some(tr("Close").into());
    let min_r = head.cut_right(32.0).center(30.0, 30.0);
    ui.icon_button(min_r, g::MINIMIZE, tr("Minimize"), Act::CloseMenu).tip = Some(tr("Minimize").into());
    head.cut_right(6.0);

    let ic_r = head.cut_left(48.0).center(48.0, 48.0);
    ui.p.fill(ic_r, 13.0, c.card);
    ui.p.icon(g::SCREEN, ic_r, 24.0, c.accent);
    head.cut_left(12.0);
    ui.text(tr("Display settings"), head.cut_top(26.0), 15.5, 600, c.text);
    let sub = match d {
        Some(x) => format!("{} · {} × {} · {} Hz", x.name, x.width, x.height, x.hz),
        None => tr("Display").into(),
    };
    ui.text(&sub, head, 12.0, 400, c.dim);
    a.cut_top(12.0);

    // Footer action bar.
    let mut foot = a.cut_bottom(36.0);
    a.cut_bottom(12.0);
    let win_r = foot.cut_right(36.0).center(34.0, 34.0);
    let ws = ui.icon_button(win_r, g::MORE, tr("Windows Display settings"), Act::Url("ms-settings:display".into()));
    ws.tip = Some(tr("Windows Display settings").into());
    foot.cut_right(8.0);
    let cols = foot.columns(2, 8.0);
    ui.button(cols[0], Some(g::BRUSH), tr("Personalise"), Kind::Primary, Act::Open(What::Settings(Page::Look)));
    ui.button(cols[1], Some(g::SETTINGS), tr("Settings"), Kind::Normal, Act::Open(What::Settings(Page::General)));

    // Multi-monitor selector when 2+ screens are connected.
    if st.display_infos.len() > 1 {
        let segs: Vec<_> = st.display_infos.iter().enumerate().map(|(i, x)| (format!("{} · {}", i + 1, x.name), i == st.display_pick, Act::SelectDisplay(i))).collect();
        ui.segments(a.cut_top(34.0), &segs);
        a.cut_top(8.0);
    }

    // 1. Resolution, Scale & Refresh Rate card.
    let has_rates = d.is_some_and(|x| x.rates.len() > 1);
    let spec = a.cut_top(if has_rates { 104.0 } else { 78.0 });
    ui.card(spec);
    let mut sq = spec.inset(14.0, 10.0);
    let res_text = d.map_or_else(|| "—".into(), |x| format!("{} × {} · {}%", x.width, x.height, x.scale_pct));
    prop_row(ui, sq.cut_top(28.0), tr("Resolution"), &res_text, None);
    ui.p.fill(rect(sq.x, sq.y + 1.0, sq.w, 1.0), 0.0, c.line);
    sq.cut_top(5.0);
    if let Some(x) = d.filter(|x| x.rates.len() > 1) {
        let mut rrow = sq.cut_top(42.0);
        ui.text(tr("Refresh rate"), rrow.cut_left(112.0), 12.0, 600, c.faint);
        let segs: Vec<_> = x.rates.iter().map(|&hz| (format!("{hz} Hz"), hz == x.hz, Act::SetRefreshRate(x.device.clone(), hz))).collect();
        ui.segments(rrow.inset(0.0, 4.0), &segs);
    } else {
        let hz_text = d.map_or_else(|| "—".into(), |x| format!("{} Hz", x.hz));
        prop_row(ui, sq.cut_top(26.0), tr("Refresh rate"), &hz_text, None);
    }
    a.cut_top(10.0);

    // 2. Brightness, Night light & Dark mode card.
    let bright = match d {
        Some(x) => st.screens.iter().find(|s| s.monitor == x.monitor),
        None => st.screens.first(),
    };
    let light_card = a.cut_top(if bright.is_some() { 134.0 } else { 90.0 });
    ui.card(light_card);
    let mut lq = light_card.inset(14.0, 8.0);
    if let Some(b) = bright {
        let mut brow = lq.cut_top(38.0);
        let pct = smooth_core::i18n::percent((b.level * 100.0).round());
        ui.right(&pct, brow.cut_right(44.0), 12.5, 600, c.dim);
        brow.cut_right(6.0);
        ui.slider(brow.inset(0.0, 3.0), b.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(b.monitor));
        lq.cut_top(4.0);
        ui.p.fill(rect(lq.x, lq.y, lq.w, 1.0), 0.0, c.line);
        lq.cut_top(4.0);
    }
    let night_on = st.night.unwrap_or(false);
    let nr = lq.cut_top(36.0);
    ui.text(tr("Night light"), rect(nr.x, nr.y, nr.w - 56.0, nr.h), 13.0, 400, c.text);
    ui.toggle(nr, 2.0, 10.0, night_on, tr("Night light"), Act::Night(!night_on));
    ui.p.fill(rect(lq.x, lq.y, lq.w, 1.0), 0.0, c.line);
    lq.cut_top(2.0);
    let dr = lq.cut_top(36.0);
    ui.text(tr("Dark mode"), rect(dr.x, dr.y, dr.w - 56.0, dr.h), 13.0, 400, c.text);
    ui.toggle(dr, 2.0, 10.0, st.all_dark, tr("Dark mode"), Act::AllDark(!st.all_dark));
    a.cut_top(10.0);

    // 3. Smooth UI Scale & Theme card.
    let ui_card = a.cut_top(104.0);
    ui.card(ui_card);
    let mut uq = ui_card.inset(14.0, 8.0);
    let sz = st.size.unwrap_or(st.cfg.general.size);
    let mut srow = uq.cut_top(38.0);
    ui.text(tr("Size"), srow.cut_left(76.0), 12.5, 600, c.faint);
    ui.right(&smooth_core::i18n::percent(sz.round()), srow.cut_right(44.0), 12.5, 600, c.dim);
    srow.cut_right(6.0);
    let v = (sz - smooth_core::config::General::SIZE_MIN) / (smooth_core::config::General::SIZE_MAX - smooth_core::config::General::SIZE_MIN);
    ui.slider(srow.inset(0.0, 3.0), v, Some(g::SLIDERS), tr("Size"), Slide::Size);
    uq.cut_top(4.0);
    ui.p.fill(rect(uq.x, uq.y, uq.w, 1.0), 0.0, c.line);
    uq.cut_top(6.0);
    let mut trow = uq.cut_top(36.0);
    ui.text(tr("Theme"), trow.cut_left(76.0), 12.5, 600, c.faint);
    let cur_t = st.cfg.look.theme;
    let set_t = |t: smooth_core::config::Theme| Act::Set(std::rc::Rc::new(move |c| c.look.theme = t));
    ui.segments(
        trow.inset(0.0, 1.0),
        &[
            (tr("Dark").into(), cur_t == smooth_core::config::Theme::Dark, set_t(smooth_core::config::Theme::Dark)),
            (tr("Light").into(), cur_t == smooth_core::config::Theme::Light, set_t(smooth_core::config::Theme::Light)),
            (tr("Auto").into(), cur_t == smooth_core::config::Theme::Auto, set_t(smooth_core::config::Theme::Auto)),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};

    #[test]
    fn off_strip_folders_keep_clickable_spots() {
        let easel = Easel::new();
        let mut st = state();
        st.files.tab_mut().go(Location::Path(r"C:\Test".into()));
        st.files.entries = (0..30)
            .map(|i| Entry {
                name: format!("Folder {i:02}"),
                path: format!(r"C:\Test\Folder {i:02}"),
                parent: r"C:\Test".into(),
                dir: true,
                size: 0,
                modified: 0,
                ext: String::new(),
                hidden: false,
                system: false,
            })
            .collect();
        // Paint only the second 480px strip (scrolled offset -480) to mirror Body::paint's final strip pass.
        let total = content_height(&st, 700.0);
        let out = easel.draw(&st, screen(1080.0), (700.0, 480.0), |ui| {
            ui.p.inner(rect(0.0, -480.0, 700.0, total), |p| {
                let mut inner = Ui::new(p, &st, screen(1080.0));
                body(&mut inner);
                ui.out = inner.out;
            });
        });
        assert!(out.spots.iter().any(|s| matches!(&s.act, Act::FilesSelect(p) if p == r"C:\Test\Folder 00")), "top-strip folder lost its hit spot when painting a lower strip");
    }
}
