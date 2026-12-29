//! Smooth Files view: browser state, shared layout, painting, pointer/keyboard behavior and overlays.
use crate::ui::g;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::date::Date;
use smooth_core::files::browse::{Activation, Browser, Entry, SortKey, Tracker};
use smooth_core::i18n::{plural, tr};
use smooth_core::rect;
use smooth_core::Rect;
use smooth_platform::folder::{Known, ListError, Place, PlaceKind, Row};
use smooth_platform::util::to_local;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Window tint under the Files surfaces. Glass stays translucent but keeps text contrast.
pub fn glass_surface(pal: &Palette, glass: bool) -> smooth_core::color::Color {
    if glass {
        pal.solid.alpha(if pal.dark { 0.80 } else { 0.86 })
    } else {
        pal.solid
    }
}

/// High Contrast ignores glass tint and theme decoration: use documented system colours, opaque.
pub fn high_contrast_palette() -> Palette {
    let raw = smooth_platform::util::high_contrast_colors();
    let rgb = |v: u32| smooth_core::color::Color { r: (v & 0xff) as f32 / 255.0, g: ((v >> 8) & 0xff) as f32 / 255.0, b: ((v >> 16) & 0xff) as f32 / 255.0, a: 1.0 };
    let (window, text, highlight, highlight_text, face, gray) = (rgb(raw[0]), rgb(raw[1]), rgb(raw[2]), rgb(raw[3]), rgb(raw[4]), rgb(raw[5]));
    Palette {
        dark: window.luminance() < 0.5,
        text,
        dim: text,
        faint: gray,
        card: window,
        track: face,
        well: window,
        raised: face,
        glow: face,
        line: text,
        accent: highlight,
        on_accent: highlight_text,
        tint: (window, window),
        solid: window,
        rim: (text, text),
        edge: Some(text),
        good: text,
        warn: text,
        bad: text,
    }
}

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

pub const HEADER: f32 = 44.0;
pub const TOOLBAR: f32 = 40.0;
pub const COLUMN: f32 = 28.0;
pub const STATUS: f32 = 26.0;
pub const ROW_H: f32 = 34.0;
const MENU_W: f32 = 232.0;
const MENU_H: f32 = 30.0;
const CRUMB_GAP: f32 = 18.0;
const CRUMB_PILL_X: f32 = 122.0;
const CRUMB_TEXT_X: f32 = CRUMB_PILL_X + 11.0;
const SIZE_RIGHT_PAD: f32 = 18.0;
const CRUMB_ELLIPSIS: &str = "…";

#[derive(Clone, Copy, Debug)]
pub struct Pointer {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub right: bool,
    pub ctrl: bool,
    pub shift: bool,
}

/// One accessibility-visible row. `id` is snapshot-local (position+2); the provider also carries the
/// exact path so a stale provider can never activate a different entry after sorting or scrolling.
#[derive(Clone, Debug)]
pub struct UiaRow {
    pub name: String,
    pub path: PathBuf,
    pub selected: bool,
    pub focused: bool,
    pub rect: Rect,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    None,
    Changed,
    Navigate(PathBuf),
    OpenPath(PathBuf),
    Explore { path: PathBuf, select: Option<PathBuf> },
    CopyPath(PathBuf),
    Refresh,
}

struct Request {
    id: u64,
    folder: PathBuf,
    reveal: Option<PathBuf>,
}

#[derive(Clone, Debug)]
struct Menu {
    x: f32,
    y: f32,
    target: PathBuf,
    folder: bool,
}

#[derive(Clone, Debug)]
struct Properties {
    name: String,
    path: PathBuf,
    folder: bool,
    size: Option<u64>,
    modified: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
struct CrumbPiece {
    index: Option<usize>,
    x: f32,
    width: f32,
    separator: bool,
    current: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Body {
    Error,
    Loading,
    Empty,
    NoMatches,
    Rows,
}

pub struct FilesView {
    browser: Browser,
    tracker: Tracker,
    session: u64,
    requested: Option<Request>,
    loading: bool,
    error: Option<String>,
    places: Vec<Place>,
    filter_focus: bool,
    focus_visible: bool,
    scroll_top: usize,
    menu: Option<Menu>,
    properties: Option<Properties>,
    utc_times: bool,
    snap_cursor: bool,
    high_contrast: bool,
    hover: Option<(f32, f32)>,
}

fn synthetic_places() -> Vec<Place> {
    let mut out = Vec::new();
    let mut push = |kind, path: &str| out.push(Place { kind, path: PathBuf::from(path) });
    push(PlaceKind::Known(Known::Home), r"C:\Users\Ada");
    push(PlaceKind::Known(Known::Desktop), r"C:\Users\Ada\Desktop");
    push(PlaceKind::Known(Known::Downloads), r"C:\Users\Ada\Downloads");
    push(PlaceKind::Known(Known::Documents), r"C:\Users\Ada\Documents");
    push(PlaceKind::Known(Known::Pictures), r"C:\Users\Ada\Pictures");
    push(PlaceKind::Drive('C'), r"C:\");
    push(PlaceKind::Drive('D'), r"D:\");
    out
}

impl FilesView {
    /// Production constructor. Places load off the UI thread and are installed via `set_places`.
    pub fn new(folder: PathBuf) -> Self {
        Self::with_places(folder, Vec::new())
    }

    pub fn set_places(&mut self, places: Vec<Place>) {
        self.places = places;
    }

    fn with_places(folder: PathBuf, places: Vec<Place>) -> Self {
        Self {
            browser: Browser::new(folder),
            tracker: Tracker::default(),
            session: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
            requested: None,
            loading: false,
            error: None,
            places,
            filter_focus: false,
            focus_visible: false,
            scroll_top: 0,
            menu: None,
            properties: None,
            utc_times: false,
            snap_cursor: false,
            high_contrast: false,
            hover: None,
        }
    }

    pub fn set_high_contrast(&mut self, on: bool) {
        self.high_contrast = on;
    }

    /// Tracks pointer position for hover fills; returns true when the position changed.
    pub fn hover_at(&mut self, x: f32, y: f32) -> bool {
        let next = Some((x, y));
        if self.hover == next {
            return false;
        }
        self.hover = next;
        true
    }

    /// Deterministic fixture for tests and the render harness; never reads the real filesystem.
    pub fn fixture() -> Self {
        let folder = PathBuf::from(r"C:\Projects\smooth");
        let mut view = Self::with_places(folder.clone(), synthetic_places());
        view.utc_times = true;
        let row = |name: &str, is_folder: bool, size: Option<u64>, modified: Option<i64>| Entry { name: name.into(), path: folder.join(name), folder: is_folder, size, modified };
        view.browser.set_entries(vec![
            row("design", true, None, Some(1_767_225_600)),
            row("docs", true, None, Some(1_767_139_200)),
            row("src", true, None, Some(1_767_398_400)),
            row("tests", true, None, Some(1_767_312_000)),
            row("README.md", false, Some(2_048), Some(1_767_398_400)),
            row("Cargo.toml", false, Some(1_284), Some(1_767_225_600)),
            row("notes-2026-12-29.md", false, Some(864), Some(1_767_398_400)),
            row("স্ক্রিনশট.png", false, Some(184_320), Some(1_767_398_400)),
            row("অনেক_লম্বা_বাংলা_স্ক্রিনশট_ফাইলের_নাম_২০২৬_আরও_অনেক_লম্বা_নাম_পরীক্ষা.png", false, Some(245_760), Some(1_767_398_400)),
        ]);
        view.browser.reveal(folder.join("README.md"));
        view
    }

    pub fn session(&self) -> u64 {
        self.session
    }

    pub fn accepts(&self, window: u64) -> bool {
        self.session == window
    }

    pub fn folder(&self) -> &Path {
        self.browser.folder()
    }

    #[cfg(test)]
    pub fn browser(&self) -> &Browser {
        &self.browser
    }

    #[cfg(test)]
    pub fn loading(&self) -> bool {
        self.loading
    }

    #[cfg(test)]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn active_request_folder(&self) -> Option<&Path> {
        self.requested.as_ref().map(|r| r.folder.as_path())
    }

    /// Bounded UIA rows: only currently visible entries, with their painted client rectangles.
    pub fn uia_rows(&self, w: f32, h: f32) -> (Rect, Vec<UiaRow>) {
        let sidebar = Self::sidebar_width(w);
        let rows_y = HEADER + TOOLBAR + COLUMN;
        let list = rect(sidebar, rows_y, (w - sidebar).max(0.0), (h - STATUS - rows_y).max(0.0));
        let entries = self.browser.entries();
        let visible = self.browser.visible_indices();
        let mut rows = Vec::new();
        for (line, pos) in self.view_range(Self::rows_for(h)).enumerate() {
            let Some(&index) = visible.get(pos) else { continue };
            let entry = &entries[index];
            let y = rows_y + line as f32 * ROW_H;
            rows.push(UiaRow {
                name: entry.name.clone(),
                path: entry.path.clone(),
                selected: self.browser.is_selected(index),
                focused: self.browser.cursor() == Some(entry.path.as_path()),
                rect: rect(sidebar + 6.0, y, (w - sidebar - 12.0).max(0.0), ROW_H),
            });
        }
        (list, rows)
    }

    pub fn uia_select(&mut self, path: &Path, mode: smooth_core::files::browse::SelectionMode) -> Outcome {
        if self.browser.select_path(path, mode) {
            self.focus_visible = true;
            Outcome::Changed
        } else {
            Outcome::None
        }
    }

    pub fn uia_focus(&mut self, path: &Path) -> Outcome {
        if self.browser.focus_path(path) {
            self.focus_visible = true;
            Outcome::Changed
        } else {
            Outcome::None
        }
    }

    pub fn uia_invoke(&mut self, path: &Path) -> Outcome {
        let Some(position) = self.browser.visible_indices().iter().position(|&i| self.browser.entries()[i].path.as_path() == path) else {
            return Outcome::None;
        };
        self.browser.click(position, false, false);
        self.focus_visible = true;
        self.activate_at(position)
    }

    /// Start a listing request without changing what is currently displayed.
    #[cfg(test)]
    pub fn begin_listing(&mut self, folder: PathBuf) -> u64 {
        self.begin_listing_with_reveal(folder, None)
    }

    fn begin_listing_with_reveal(&mut self, folder: PathBuf, reveal: Option<PathBuf>) -> u64 {
        let id = self.tracker.begin();
        self.requested = Some(Request { id, folder, reveal });
        self.loading = true;
        self.error = None;
        id
    }

    /// Show a folder, optionally revealing an item. The requested folder becomes the displayed folder through
    /// `apply_listing`; old rows are cleared now because a new folder is being entered.
    pub fn show(&mut self, folder: PathBuf, select: Option<PathBuf>) -> u64 {
        self.menu = None;
        self.properties = None;
        let changed = self.browser.folder() != folder;
        self.browser.navigate(folder.clone());
        if changed {
            self.filter_focus = false;
            self.scroll_top = 0;
            self.snap_cursor = false;
        }
        if let Some(select) = &select {
            self.browser.reveal(select.clone());
        }
        self.begin_listing_with_reveal(folder, select)
    }

    pub fn apply_listing(&mut self, id: u64, folder: PathBuf, result: Result<Vec<Row>, ListError>) -> bool {
        let Some(request) = self.requested.as_ref() else {
            return false;
        };
        if request.id != id || request.folder != folder {
            return false;
        }
        if !self.tracker.accept(id) {
            return false;
        }
        let reveal = self.requested.take().and_then(|r| r.reveal);
        self.loading = false;
        match result {
            Ok(rows) => {
                self.browser.navigate(folder);
                self.snap_cursor = reveal.is_some();
                if let Some(reveal) = reveal {
                    self.browser.reveal(reveal);
                }
                self.browser.set_entries(rows.into_iter().map(entry_from_row).collect());
                self.error = None;
                true
            }
            Err(ListError::Cancelled) => false,
            Err(ListError::Unreadable(_)) => {
                self.error = Some(tr("Can't open this folder").into());
                false
            }
        }
    }

    fn body(&self) -> Body {
        if self.error.is_some() {
            Body::Error
        } else if self.loading && self.browser.entries().is_empty() {
            Body::Loading
        } else if self.browser.entries().is_empty() {
            Body::Empty
        } else if self.browser.visible_indices().is_empty() {
            Body::NoMatches
        } else {
            Body::Rows
        }
    }

    pub fn clamp_scroll(&mut self, h: f32) {
        let rows = Self::rows_for(h);
        if rows == 0 {
            self.scroll_top = 0;
            return;
        }
        if self.snap_cursor {
            self.reveal_cursor(rows);
            self.snap_cursor = false;
        }
        self.scroll_top = self.view_range(rows).start;
    }

    fn error_button(w: f32) -> Rect {
        let sidebar = Self::sidebar_width(w);
        rect(sidebar + 24.0, HEADER + TOOLBAR + COLUMN + 88.0, 238.0, 34.0)
    }

    fn rows_for(h: f32) -> usize {
        (((h - STATUS - (HEADER + TOOLBAR + COLUMN)).max(0.0)) / ROW_H).floor().max(0.0) as usize
    }

    fn filter_rect(w: f32) -> Rect {
        let width = if w < 760.0 { 170.0 } else { 220.0 };
        rect((w - width - 14.0).max(122.0), HEADER + 5.0, width, 30.0)
    }

    fn filter_clear_rect(w: f32) -> Rect {
        let filter = Self::filter_rect(w);
        rect(filter.x + filter.w - 30.0, filter.y + 4.0, 24.0, 24.0)
    }

    fn clear_filter(&mut self) {
        self.browser.set_query("");
        self.scroll_top = 0;
        self.filter_focus = true;
        self.focus_visible = true;
    }

    /// Shared paint/hit layout for breadcrumbs. Long paths collapse to root › … › current.
    fn crumb_pieces(crumbs: &[(String, PathBuf)], widths: &[f32], ellipsis_width: f32, start: f32, end: f32) -> Vec<CrumbPiece> {
        let available = (end - start).max(0.0);
        if crumbs.is_empty() || available <= 0.0 {
            return Vec::new();
        }
        let width = |index: usize| widths.get(index).copied().unwrap_or(0.0).max(0.0);
        let total: f32 = (0..crumbs.len()).map(width).sum::<f32>() + CRUMB_GAP * (crumbs.len().saturating_sub(1) as f32);
        if total <= available {
            let mut x = start;
            let mut pieces = Vec::with_capacity(crumbs.len());
            for index in 0..crumbs.len() {
                let last = index + 1 == crumbs.len();
                let piece_width = width(index) + if last { 0.0 } else { CRUMB_GAP };
                pieces.push(CrumbPiece { index: Some(index), x, width: piece_width, separator: !last, current: last });
                x += piece_width;
            }
            return pieces;
        }
        let last = crumbs.len() - 1;
        let last_width = width(last);
        if crumbs.len() > 2 {
            let first_width = width(0) + CRUMB_GAP;
            if first_width + ellipsis_width + last_width <= available {
                let ellipsis_x = start + first_width;
                let last_x = ellipsis_x + ellipsis_width;
                return vec![
                    CrumbPiece { index: Some(0), x: start, width: first_width, separator: true, current: false },
                    CrumbPiece { index: None, x: ellipsis_x, width: ellipsis_width, separator: true, current: false },
                    CrumbPiece { index: Some(last), x: last_x, width: last_width, separator: false, current: true },
                ];
            }
            if ellipsis_width + last_width <= available {
                return vec![
                    CrumbPiece { index: None, x: start, width: ellipsis_width, separator: true, current: false },
                    CrumbPiece { index: Some(last), x: start + ellipsis_width, width: last_width, separator: false, current: true },
                ];
            }
        }
        vec![CrumbPiece { index: Some(last), x: start, width: last_width.min(available), separator: false, current: true }]
    }

    fn sidebar_width(w: f32) -> f32 {
        if w < 760.0 {
            150.0
        } else {
            190.0
        }
    }

    fn view_range(&self, rows: usize) -> Range<usize> {
        let total = self.browser.visible_indices().len();
        let max = total.saturating_sub(rows);
        let start = self.scroll_top.min(max);
        start..(start + rows).min(total)
    }

    fn reveal_cursor(&mut self, rows: usize) {
        if rows == 0 {
            return;
        }
        let Some(pos) = self.browser.cursor_position() else {
            return;
        };
        if pos < self.scroll_top {
            self.scroll_top = pos;
        } else if pos >= self.scroll_top + rows {
            self.scroll_top = pos + 1 - rows;
        }
    }

    fn activate_at(&mut self, position: usize) -> Outcome {
        match self.browser.activate(position) {
            Activation::EnterFolder(path) => {
                self.browser.navigate(path.clone());
                self.scroll_top = 0;
                self.filter_focus = false;
                Outcome::Navigate(path)
            }
            Activation::OpenFile(path) => Outcome::OpenPath(path),
            Activation::None => Outcome::None,
        }
    }

    fn press_caption_button(&mut self, pointer: Pointer, shared: &Shared) -> Outcome {
        let Pointer { x, y, w, h, right, ctrl, shift } = pointer;
        let sidebar = Self::sidebar_width(w);
        let filter = Self::filter_rect(w);
        let toolbar_y = HEADER;
        // Toolbar navigation buttons.
        if y >= toolbar_y && y < toolbar_y + TOOLBAR {
            for (index, hit) in [(0usize, 14.0f32), (1, 48.0), (2, 82.0)] {
                if x >= hit && x < hit + 30.0 {
                    let moved = match index {
                        0 => self.browser.back(),
                        1 => self.browser.forward(),
                        _ => self.browser.up(),
                    };
                    if let Some(path) = moved {
                        self.scroll_top = 0;
                        self.filter_focus = false;
                        return Outcome::Navigate(path);
                    }
                    return Outcome::Changed;
                }
            }
            // Filter field: clear button first, then focusing the field.
            if !self.browser.query().is_empty() && Self::filter_clear_rect(w).contains(x, y) {
                self.clear_filter();
                return Outcome::Changed;
            }
            if filter.contains(x, y) {
                self.filter_focus = true;
                self.focus_visible = true;
                return Outcome::Changed;
            }
            // Breadcrumbs use the same layout as paint, including collapsed ancestors.
            let crumbs = self.browser.crumbs();
            let widths: Vec<f32> = crumbs
                .iter()
                .enumerate()
                .map(|(index, (label, _))| {
                    let weight: u16 = if index + 1 == crumbs.len() { 500 } else { 400 };
                    shared.measure(label, 12.5, weight, None).0
                })
                .collect();
            let ellipsis_width = shared.measure(CRUMB_ELLIPSIS, 12.5, 400, None).0 + CRUMB_GAP;
            let end = (filter.x - 10.0).max(CRUMB_TEXT_X);
            for piece in Self::crumb_pieces(&crumbs, &widths, ellipsis_width, CRUMB_TEXT_X, end) {
                if x >= piece.x && x < piece.x + piece.width {
                    if let Some(index) = piece.index {
                        if !piece.current {
                            let target = crumbs[index].1.clone();
                            if target != self.browser.folder() {
                                self.browser.navigate(target.clone());
                                self.scroll_top = 0;
                                return Outcome::Navigate(target);
                            }
                        }
                    }
                    return Outcome::Changed;
                }
            }
            return Outcome::Changed;
        }
        // Column headers.
        let col_y = HEADER + TOOLBAR;
        if y >= col_y && y < col_y + COLUMN && x >= sidebar {
            let columns = Columns::new(w, sidebar);
            let key = if x < columns.size_x {
                Some(SortKey::Name)
            } else if x < columns.size_x + columns.size_w {
                Some(SortKey::Size)
            } else if columns.type_w > 0.0 && x < columns.type_x + columns.type_w {
                Some(SortKey::Kind)
            } else {
                Some(SortKey::Modified)
            };
            if let Some(key) = key {
                self.browser.toggle_sort(key);
                return Outcome::Changed;
            }
        }
        if self.body() == Body::Error && Self::error_button(w).contains(x, y) {
            return Outcome::Explore { path: self.browser.folder().to_path_buf(), select: None };
        }
        // Sidebar places.
        if x < sidebar && y >= HEADER + TOOLBAR && y < h - STATUS {
            let top = HEADER + TOOLBAR + 8.0;
            for (index, place) in self.places.iter().enumerate() {
                let py = top + index as f32 * ROW_H;
                if y >= py && y < py + ROW_H {
                    let folder = self.browser.folder();
                    if place.path != folder {
                        let path = place.path.clone();
                        self.browser.navigate(path.clone());
                        self.scroll_top = 0;
                        self.filter_focus = false;
                        return Outcome::Navigate(path);
                    }
                    return Outcome::Changed;
                }
            }
        }
        let _ = (right, ctrl, shift);
        Outcome::None
    }

    /// Pointer press. `right` is the secondary button; `ctrl`/`shift` are keyboard modifiers.
    pub fn press(&mut self, pointer: Pointer, shared: &Shared) -> Outcome {
        let Pointer { x, y, w, h, right, ctrl, shift } = pointer;
        if self.properties.is_some() {
            let modal = properties_modal_rect(w, h);
            if properties_close_rect(w, h).contains(x, y) || !modal.contains(x, y) {
                self.properties = None;
            }
            return Outcome::Changed;
        }
        if let Some(menu) = self.menu.clone() {
            let mr = rect(menu.x, menu.y, MENU_W, MENU_H * 5.0 + 8.0);
            if mr.contains(x, y) {
                let index = (((y - menu.y - 4.0) / MENU_H).floor() as isize).clamp(0, 4) as usize;
                return self.menu_action(index);
            }
            self.menu = None;
            return Outcome::Changed;
        }
        let sidebar = Self::sidebar_width(w);
        let rows_y = HEADER + TOOLBAR + COLUMN;
        let rows = Self::rows_for(h);
        if self.body() == Body::Rows && x >= sidebar && y >= rows_y && y < h - STATUS && rows > 0 {
            if let Some(pos) = self.row_position(x, y, w, h, rows) {
                if right {
                    let entry = self.entry_at_position(pos);
                    if let Some(entry) = entry {
                        let is_selected = self.browser.visible_indices().get(pos).is_some_and(|&index| self.browser.is_selected(index));
                        if !is_selected {
                            self.browser.click(pos, false, false);
                        }
                        let mx = x.min((w - MENU_W - 8.0).max(0.0));
                        let my = y.min((h - (MENU_H * 5.0 + 8.0) - 8.0).max(0.0));
                        self.menu = Some(Menu { x: mx, y: my, target: entry.path, folder: entry.folder });
                        self.filter_focus = false;
                        return Outcome::Changed;
                    }
                } else {
                    self.browser.click(pos, ctrl, shift);
                    self.filter_focus = false;
                    self.focus_visible = true;
                    return Outcome::Changed;
                }
            }
        }
        let outcome = self.press_caption_button(pointer, shared);
        if outcome == Outcome::None {
            if self.filter_focus && !Self::filter_rect(w).contains(x, y) {
                self.filter_focus = false;
                return Outcome::Changed;
            }
            return Outcome::Changed;
        }
        outcome
    }

    pub fn double_click(&mut self, x: f32, y: f32, w: f32, h: f32) -> Outcome {
        if self.properties.is_some() || self.menu.is_some() || self.body() != Body::Rows {
            return Outcome::None;
        }
        let sidebar = Self::sidebar_width(w);
        let rows_y = HEADER + TOOLBAR + COLUMN;
        let rows = Self::rows_for(h);
        if x >= sidebar && y >= rows_y && y < h - STATUS {
            if let Some(pos) = self.row_position(x, y, w, h, rows) {
                self.browser.click(pos, false, false);
                self.focus_visible = true;
                return self.activate_at(pos);
            }
        }
        Outcome::None
    }

    fn entry_at_position(&self, position: usize) -> Option<Entry> {
        let &index = self.browser.visible_indices().get(position)?;
        self.browser.entries().get(index).cloned()
    }

    fn row_position(&self, x: f32, y: f32, w: f32, h: f32, rows: usize) -> Option<usize> {
        let sidebar = Self::sidebar_width(w);
        if x < sidebar || rows == 0 {
            return None;
        }
        let rows_y = HEADER + TOOLBAR + COLUMN;
        if y < rows_y || y >= h - STATUS {
            return None;
        }
        let line = ((y - rows_y) / ROW_H).floor() as usize;
        let range = self.view_range(rows);
        let pos = range.start + line;
        (pos < range.end).then_some(pos)
    }

    fn menu_action(&mut self, index: usize) -> Outcome {
        let Some(menu) = self.menu.take() else {
            return Outcome::None;
        };
        match index {
            0 => {
                if menu.folder {
                    self.browser.navigate(menu.target.clone());
                    self.scroll_top = 0;
                    Outcome::Navigate(menu.target)
                } else {
                    Outcome::OpenPath(menu.target)
                }
            }
            1 => {
                if menu.folder {
                    Outcome::Explore { path: menu.target, select: None }
                } else {
                    let parent = menu.target.parent().map(Path::to_path_buf).unwrap_or_else(|| self.browser.folder().to_path_buf());
                    Outcome::Explore { path: parent, select: Some(menu.target) }
                }
            }
            2 => {
                let parent = menu.target.parent().map(Path::to_path_buf).unwrap_or_else(|| self.browser.folder().to_path_buf());
                Outcome::Explore { path: parent, select: Some(menu.target) }
            }
            3 => Outcome::CopyPath(menu.target),
            _ => {
                if let Some(entry) = self.browser.entries().iter().find(|e| e.path == menu.target).cloned() {
                    self.properties = Some(Properties { name: entry.name, path: entry.path, folder: entry.folder, size: entry.size, modified: entry.modified });
                    Outcome::Changed
                } else {
                    Outcome::None
                }
            }
        }
    }

    pub fn wheel(&mut self, delta: i32, h: f32) -> Outcome {
        if self.properties.is_some() || self.menu.is_some() {
            return Outcome::None;
        }
        let rows = Self::rows_for(h);
        if rows == 0 {
            return Outcome::None;
        }
        let total = self.browser.visible_indices().len();
        let max = total.saturating_sub(rows);
        let step = ((delta / 120).abs().max(1) * 3) as usize;
        if delta > 0 {
            self.scroll_top = self.scroll_top.saturating_sub(step);
        } else {
            self.scroll_top = self.scroll_top.saturating_add(step).min(max);
        }
        self.scroll_top = self.scroll_top.min(max);
        Outcome::Changed
    }

    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool, rows: usize) -> Outcome {
        if self.properties.is_some() {
            if vk == 0x1B {
                self.properties = None;
                return Outcome::Changed;
            }
            return Outcome::None;
        }
        if self.menu.is_some() {
            if vk == 0x1B {
                self.menu = None;
                return Outcome::Changed;
            }
            return Outcome::None;
        }
        if vk == 0x1B {
            if self.filter_focus || !self.browser.query().is_empty() {
                self.browser.set_query("");
                self.filter_focus = false;
                self.scroll_top = 0;
            } else {
                self.browser.clear_selection();
            }
            self.focus_visible = true;
            return Outcome::Changed;
        }
        if vk == 0x74 {
            return Outcome::Refresh;
        }
        if ctrl && vk == 0x46 {
            self.filter_focus = true;
            self.focus_visible = true;
            return Outcome::Changed;
        }
        if self.filter_focus && vk == 0x08 {
            let mut q = self.browser.query().to_string();
            q.pop();
            self.browser.set_query(&q);
            self.scroll_top = 0;
            return Outcome::Changed;
        }
        if self.filter_focus && !matches!(vk, 0x26 | 0x28 | 0x24 | 0x23 | 0x21 | 0x22 | 0x0D | 0x09 | 0x25 | 0x27) {
            return Outcome::None;
        }
        if alt && vk == 0x25 {
            if let Some(path) = self.browser.back() {
                self.scroll_top = 0;
                self.filter_focus = false;
                return Outcome::Navigate(path);
            }
            return Outcome::None;
        }
        if alt && vk == 0x27 {
            if let Some(path) = self.browser.forward() {
                self.scroll_top = 0;
                self.filter_focus = false;
                return Outcome::Navigate(path);
            }
            return Outcome::None;
        }
        if alt && vk == 0x26 {
            if let Some(path) = self.browser.up() {
                self.scroll_top = 0;
                self.filter_focus = false;
                return Outcome::Navigate(path);
            }
            return Outcome::None;
        }
        if !alt && vk == 0x08 {
            if let Some(path) = self.browser.back() {
                self.scroll_top = 0;
                self.filter_focus = false;
                return Outcome::Navigate(path);
            }
            return Outcome::None;
        }
        self.focus_visible = true;
        self.filter_focus = false;
        match vk {
            0x26 | 0x25 => {
                self.browser.move_cursor(-1, shift);
                self.reveal_cursor(rows);
                Outcome::Changed
            }
            0x28 | 0x27 => {
                self.browser.move_cursor(1, shift);
                self.reveal_cursor(rows);
                Outcome::Changed
            }
            0x24 => {
                self.browser.jump_cursor(false, shift);
                self.reveal_cursor(rows);
                Outcome::Changed
            }
            0x23 => {
                self.browser.jump_cursor(true, shift);
                self.reveal_cursor(rows);
                Outcome::Changed
            }
            0x21 => {
                let step = rows.max(1) as i32;
                self.browser.move_cursor(-step, shift);
                self.scroll_top = self.scroll_top.saturating_sub(rows.max(1));
                self.reveal_cursor(rows);
                Outcome::Changed
            }
            0x22 => {
                let step = rows.max(1) as i32;
                self.browser.move_cursor(step, shift);
                let total = self.browser.visible_indices().len();
                let max = total.saturating_sub(rows.max(1));
                self.scroll_top = (self.scroll_top + rows.max(1)).min(max);
                self.reveal_cursor(rows);
                Outcome::Changed
            }
            0x0D => {
                if self.body() != Body::Rows {
                    return Outcome::None;
                }
                if let Some(position) = self.browser.cursor_position().or_else(|| (!self.browser.visible_indices().is_empty()).then_some(0)) {
                    return self.activate_at(position);
                }
                Outcome::None
            }
            0x41 if ctrl => {
                self.browser.select_all();
                Outcome::Changed
            }
            _ => Outcome::None,
        }
    }

    pub fn char_input(&mut self, c: char) -> Outcome {
        if !self.filter_focus || c.is_control() {
            return Outcome::None;
        }
        let mut q = self.browser.query().to_string();
        q.push(c);
        self.browser.set_query(&q);
        self.scroll_top = 0;
        Outcome::Changed
    }

    pub fn key_with_height(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool, h: f32) -> Outcome {
        let rows = Self::rows_for(h);
        self.key(vk, ctrl, shift, alt, rows)
    }

    pub fn paint(&self, p: &mut Painter, w: f32, h: f32, pal: &Palette) {
        let sidebar = Self::sidebar_width(w);
        let filter = Self::filter_rect(w);
        let skin = Skin::new(pal, self.high_contrast);
        let (mx, my) = self.hover.unwrap_or((-10000.0, -10000.0));
        let hovered = |r: Rect| mx >= r.x && mx < r.x + r.w && my >= r.y && my < r.y + r.h;
        macro_rules! text {
            ($s:expr, $r:expr, $size:expr, $weight:expr, $color:expr, $align:expr) => {
                p.text($s, $r, TextStyle { size: $size, weight: $weight, align: $align, color: $color, wrap: false })
            };
        }

        // Header and custom caption controls.
        p.fill(rect(0.0, 0.0, w, HEADER.min(h)), 0.0, skin.chrome);
        p.fill(rect(0.0, HEADER.min(h) - 1.0, w, 1.0), 0.0, skin.line);
        text!(tr("Files"), rect(20.0, 0.0, (w - 160.0).max(0.0), HEADER.min(h)), 18.0, 600, pal.text, Align::Left);
        let bw = 46.0;
        for (i, glyph) in ["–", "□", "×"].iter().enumerate() {
            let x = (w - bw * (3 - i) as f32).max(0.0);
            let hit = rect(x, 0.0, bw, HEADER.min(h));
            let hot = hovered(hit);
            if hot {
                let fill = if i == 2 { skin.close_hover } else { skin.hover };
                p.fill(rect(x + 7.0, 8.0, 32.0, 28.0), 6.0, fill);
            }
            let color = if hot && i == 2 { skin.on_close } else { pal.text };
            text!(glyph, hit, 15.0, 500, color, Align::Center);
        }

        // Toolbar: navigation, breadcrumb address bar and search.
        let ty = HEADER;
        p.fill(rect(0.0, ty, w, TOOLBAR.min((h - ty).max(0.0))), 0.0, skin.chrome);
        p.fill(rect(0.0, ty + TOOLBAR.min((h - ty).max(0.0)) - 1.0, w, 1.0), 0.0, skin.line);
        for (i, glyph) in ["←", "→", "↑"].iter().enumerate() {
            let x = 14.0 + i as f32 * 34.0;
            let can = [self.browser.can_back(), self.browser.can_forward(), self.browser.can_up()][i];
            let hit = rect(x, ty + 5.0, 30.0, 30.0);
            let visual = rect(x - 1.0, ty + 6.0, 32.0, 28.0);
            if can && hovered(hit) {
                p.fill(visual, 6.0, skin.hover);
            }
            let color = if can {
                pal.text
            } else if self.high_contrast {
                pal.dim
            } else {
                pal.dim.alpha(0.36)
            };
            text!(glyph, visual, 15.0, 500, color, Align::Center);
        }
        let crumbs = self.browser.crumbs();
        let crumb_end = (filter.x - 10.0).max(CRUMB_TEXT_X);
        let pill = rect(CRUMB_PILL_X, ty + 5.0, (crumb_end - CRUMB_PILL_X).max(0.0), 30.0);
        if pill.w > 4.0 {
            p.fill(pill, 8.0, skin.recessed);
            p.stroke(pill, 8.0, 1.0, skin.border);
        }
        let widths: Vec<f32> = crumbs
            .iter()
            .enumerate()
            .map(|(index, (label, _))| {
                let weight: u16 = if index + 1 == crumbs.len() { 600 } else { 400 };
                p.measure(label, 12.5, weight)
            })
            .collect();
        let ellipsis_width = p.measure(CRUMB_ELLIPSIS, 12.5, 400) + CRUMB_GAP;
        let pieces = Self::crumb_pieces(&crumbs, &widths, ellipsis_width, CRUMB_TEXT_X, crumb_end);
        p.clip(rect(CRUMB_PILL_X, ty, (crumb_end - CRUMB_PILL_X).max(0.0), TOOLBAR));
        for piece in &pieces {
            let (label, color, weight): (&str, _, u16) = match piece.index {
                Some(index) => (crumbs[index].0.as_str(), if piece.current { pal.text } else { pal.dim }, if piece.current { 600 } else { 400 }),
                None => (CRUMB_ELLIPSIS, pal.dim, 400),
            };
            text!(label, rect(piece.x, ty + 5.0, piece.width, 30.0), 12.5, weight, color, Align::Left);
            if piece.separator {
                let center = piece.x + piece.width - CRUMB_GAP / 2.0;
                text!("›", rect(center - 8.0, ty + 5.0, 16.0, 30.0), 12.5, 400, if self.high_contrast { pal.dim } else { pal.dim.alpha(0.72) }, Align::Center);
            }
        }
        p.unclip();
        p.fill(filter, 8.0, skin.recessed);
        p.stroke(filter, 8.0, if self.filter_focus { 1.5 } else { 1.0 }, if self.filter_focus { pal.accent } else { skin.border });
        let mut search = filter.inset(10.0, 0.0);
        p.icon(g::SEARCH, search.cut_left(16.0), 14.0, pal.dim);
        let query = self.browser.query();
        if query.is_empty() {
            text!(tr("Search this folder"), rect(filter.x + 34.0, filter.y, filter.w - 42.0, filter.h), 12.5, 400, pal.dim, Align::Left);
        } else {
            let text_width = (filter.w - 42.0 - 26.0).max(0.0);
            text!(query, rect(filter.x + 34.0, filter.y, text_width, filter.h), 12.5, 400, pal.text, Align::Left);
            text!("×", Self::filter_clear_rect(w), 14.0, 500, pal.dim, Align::Center);
        }

        // Sidebar with distinct glyphs, active pill and drive divider.
        let side = rect(0.0, HEADER + TOOLBAR, sidebar, (h - HEADER - TOOLBAR - STATUS).max(0.0));
        p.fill(side, 0.0, skin.sidebar);
        let top = HEADER + TOOLBAR + 8.0;
        p.clip(side);
        let mut drive_seen = false;
        for (index, place) in self.places.iter().enumerate() {
            let y = top + index as f32 * ROW_H;
            if y > h - STATUS {
                break;
            }
            let is_drive = matches!(place.kind, PlaceKind::Drive(_));
            if is_drive && !drive_seen {
                p.fill(rect(14.0, y - 4.0, (sidebar - 28.0).max(0.0), 1.0), 0.0, skin.line);
                drive_seen = true;
            }
            let selected = place.path == self.browser.folder();
            let row = rect(8.0, y, sidebar - 16.0, ROW_H - 4.0);
            if selected {
                p.fill(row, 8.0, if self.high_contrast { pal.well } else { skin.selected });
                p.fill(rect(8.0, y + 5.0, 3.0, ROW_H - 14.0), 1.5, pal.accent);
            } else if hovered(row) {
                p.fill(row, 8.0, if self.high_contrast { pal.raised } else { skin.hover });
            }
            let icon_color = if selected { pal.text } else { pal.dim };
            p.icon(place_glyph(&place.kind), rect(16.0, y, 22.0, ROW_H - 4.0), 14.0, icon_color);
            let label: String = match place.kind {
                PlaceKind::Known(Known::Home) => tr("Home").into(),
                PlaceKind::Known(Known::Desktop) => tr("Desktop").into(),
                PlaceKind::Known(Known::Downloads) => tr("Downloads").into(),
                PlaceKind::Known(Known::Documents) => tr("Documents").into(),
                PlaceKind::Known(Known::Pictures) => tr("Pictures").into(),
                PlaceKind::Drive(c) => format!("{c}:"),
            };
            let weight = if selected { 600 } else { 400 };
            text!(&label, rect(44.0, y, sidebar - 52.0, ROW_H - 4.0), 12.5, weight, if selected { pal.text } else { pal.dim }, Align::Left);
        }
        p.unclip();
        p.fill(rect(sidebar, HEADER + TOOLBAR, 1.0, h - HEADER - TOOLBAR), 0.0, skin.line);

        // Column headers.
        let columns = Columns::new(w, sidebar);
        let cy = HEADER + TOOLBAR;
        p.fill(rect(sidebar, cy, w - sidebar, COLUMN), 0.0, skin.column);
        let sort = self.browser.sort();
        let arrow = |key: SortKey| {
            if sort.key == key {
                if sort.ascending {
                    " ▲"
                } else {
                    " ▼"
                }
            } else {
                ""
            }
        };
        let header_color = if self.high_contrast { pal.dim } else { pal.dim.alpha(0.82) };
        let header = |label: &str, x: f32, width: f32, key: SortKey, align: Align| {
            if width <= 0.0 {
                return;
            }
            let s = format!("{}{}", label.to_uppercase(), arrow(key));
            text!(&s, rect(x, cy, width, COLUMN), 11.5, 600, header_color, align);
        };
        header(tr("Name"), columns.name_x, columns.name_w, SortKey::Name, Align::Left);
        header(tr("Size"), columns.size_x, columns.size_w - SIZE_RIGHT_PAD, SortKey::Size, Align::Right);
        header(tr("Type"), columns.type_x, columns.type_w, SortKey::Kind, Align::Left);
        header(tr("Modified"), columns.modified_x, columns.modified_w, SortKey::Modified, Align::Left);
        p.fill(rect(sidebar, cy + COLUMN - 1.0, w - sidebar, 1.0), 0.0, skin.line);

        // Details area.
        let rows_y = cy + COLUMN;
        let area = rect(sidebar, rows_y, w - sidebar, (h - STATUS - rows_y).max(0.0));
        p.fill(area, 0.0, skin.canvas);
        p.clip(area);
        let entries = self.browser.entries();
        let visible = self.browser.visible_indices();
        if let Some(error) = &self.error {
            text!(error, rect(sidebar + 24.0, rows_y + 48.0, (w - sidebar - 48.0).max(0.0), 28.0), 14.0, 500, pal.text, Align::Left);
            let button = rect(sidebar + 24.0, rows_y + 88.0, 238.0, 34.0);
            p.fill(button, 8.0, skin.recessed);
            p.stroke(button, 8.0, 1.0, skin.border);
            text!(tr("Open in Windows Explorer"), button, 12.5, 500, pal.text, Align::Center);
        } else if self.loading && entries.is_empty() {
            text!(tr("Loading…"), rect(sidebar + 24.0, rows_y + 48.0, (w - sidebar - 48.0).max(0.0), 28.0), 14.0, 400, pal.dim, Align::Left);
        } else if entries.is_empty() {
            text!(tr("This folder is empty"), rect(sidebar + 24.0, rows_y + 48.0, (w - sidebar - 48.0).max(0.0), 28.0), 14.0, 400, pal.dim, Align::Left);
        } else if visible.is_empty() {
            text!(tr("No matches"), rect(sidebar + 24.0, rows_y + 48.0, (w - sidebar - 48.0).max(0.0), 28.0), 14.0, 400, pal.dim, Align::Left);
        } else {
            let rows = Self::rows_for(h);
            let range = self.view_range(rows);
            for (line, pos) in range.clone().enumerate() {
                let entry = &entries[visible[pos]];
                let y = rows_y + line as f32 * ROW_H;
                let selected = self.browser.is_selected(visible[pos]);
                let row = rect(sidebar + 8.0, y + 1.0, (w - sidebar - 16.0).max(0.0), ROW_H - 2.0);
                if selected {
                    p.fill(row, 6.0, if self.high_contrast { pal.accent } else { skin.selected });
                    p.fill(rect(sidebar + 11.0, y + 8.0, 3.0, ROW_H - 16.0), 1.5, pal.accent);
                } else if hovered(row) {
                    p.fill(row, 6.0, if self.high_contrast { pal.raised } else { skin.hover });
                }
                let is_cursor = self.browser.cursor() == Some(entry.path.as_path());
                if is_cursor && self.focus_visible {
                    p.stroke(row, 6.0, 1.5, pal.accent);
                }
                let on_row = if selected && self.high_contrast {
                    pal.on_accent
                } else if selected {
                    pal.text
                } else {
                    pal.dim
                };
                let icon_color = if selected && self.high_contrast {
                    pal.on_accent
                } else if entry.folder {
                    if self.high_contrast {
                        pal.text
                    } else {
                        skin.folder_icon
                    }
                } else if self.high_contrast {
                    pal.text
                } else {
                    file_tint(entry, &skin)
                };
                p.icon(entry_glyph(entry), rect(sidebar + 18.0, y, 18.0, ROW_H), 14.0, icon_color);
                text!(&entry.name, rect(columns.name_x, y, columns.name_w, ROW_H), 12.5, if selected { 600 } else { 400 }, if selected { on_row } else { pal.text }, Align::Left);
                text!(&size_text(entry), rect(columns.size_x, y, columns.size_w - SIZE_RIGHT_PAD, ROW_H), 11.5, 400, if selected { on_row } else { pal.dim }, Align::Right);
                if columns.type_w > 0.0 {
                    text!(&type_text(entry), rect(columns.type_x, y, columns.type_w, ROW_H), 11.5, 400, if selected { on_row } else { pal.dim }, Align::Left);
                }
                text!(&modified_text(entry.modified, self.utc_times), rect(columns.modified_x, y, columns.modified_w, ROW_H), 11.5, 400, if selected { on_row } else { pal.dim }, Align::Left);
            }
        }
        p.unclip();

        // Full-width unified status surface with a hairline top border.
        let sy = (h - STATUS).max(0.0);
        p.fill(rect(0.0, sy, w, STATUS.min(h)), 0.0, skin.status);
        p.fill(rect(0.0, sy, w, 1.0), 0.0, skin.line);
        let mut status = plural(visible.len() as u64, "item", "items");
        if self.browser.selected_count() > 0 {
            status.push_str(&format!(" · {} {}", self.browser.selected_count(), tr("selected")));
        }
        if self.loading && !entries.is_empty() {
            status.push_str(&format!(" · {}", tr("Loading…")));
        }
        text!(&status, rect(sidebar + 14.0, sy, (w - sidebar - 28.0).max(0.0), STATUS), 11.5, 400, pal.dim, Align::Left);

        // Context menu.
        if let Some(menu) = &self.menu {
            let r = rect(menu.x, menu.y, MENU_W, MENU_H * 5.0 + 8.0);
            p.fill(r, 10.0, pal.solid);
            p.stroke(r, 10.0, 1.0, pal.line);
            let labels = [tr("Open"), tr("Open in Windows Explorer"), tr("Show in folder"), tr("Copy path"), tr("Properties")];
            for (i, label) in labels.iter().enumerate() {
                text!(label, rect(r.x + 14.0, r.y + 4.0 + i as f32 * MENU_H, r.w - 28.0, MENU_H), 12.5, 400, pal.text, Align::Left);
            }
        }
        if let Some(props) = &self.properties {
            p.fill(rect(0.0, 0.0, w, h), 0.0, black_alpha(0.28));
            let m = properties_modal_rect(w, h);
            p.fill(m, 12.0, pal.solid);
            p.stroke(m, 12.0, 1.0, pal.line);
            text!(tr("Properties"), rect(m.x + 20.0, m.y + 14.0, m.w - 76.0, 30.0), 15.0, 600, pal.text, Align::Left);
            let close = properties_close_rect(w, h);
            text!("×", close, 16.0, 500, pal.dim, Align::Center);
            let rows = [
                (tr("Name"), props.name.clone()),
                (tr("Path"), props.path.display().to_string()),
                (tr("Type"), if props.folder { tr("Folder").into() } else { tr("File").into() }),
                (tr("Size"), if props.folder { "—".into() } else { props.size.map(human_size).unwrap_or_else(|| "—".into()) }),
                (tr("Modified"), modified_text(props.modified, self.utc_times)),
            ];
            for (i, (label, value)) in rows.iter().enumerate() {
                let y = m.y + 54.0 + i as f32 * 34.0;
                text!(label, rect(m.x + 20.0, y, 86.0, 26.0), 12.0, 500, pal.dim, Align::Left);
                text!(value, rect(m.x + 112.0, y, m.w - 132.0, 26.0), 12.0, 400, pal.text, Align::Left);
            }
        }
    }
}

fn black_alpha(alpha: f32) -> smooth_core::color::Color {
    smooth_core::color::Color::BLACK.alpha(alpha)
}

#[derive(Clone, Copy)]
struct Skin {
    chrome: Color,
    sidebar: Color,
    canvas: Color,
    column: Color,
    status: Color,
    line: Color,
    hover: Color,
    selected: Color,
    recessed: Color,
    border: Color,
    folder_icon: Color,
    doc_icon: Color,
    code_icon: Color,
    media_icon: Color,
    close_hover: Color,
    on_close: Color,
}

impl Skin {
    fn new(pal: &Palette, high_contrast: bool) -> Self {
        if high_contrast {
            return Skin {
                chrome: pal.card,
                sidebar: pal.card,
                canvas: pal.card,
                column: pal.card,
                status: pal.card,
                line: pal.line,
                hover: pal.raised,
                selected: pal.accent,
                recessed: pal.well,
                border: pal.line,
                folder_icon: pal.text,
                doc_icon: pal.text,
                code_icon: pal.text,
                media_icon: pal.text,
                close_hover: pal.accent,
                on_close: pal.on_accent,
            };
        }
        if pal.dark {
            Skin {
                chrome: rgb(0x181A1F).alpha(0.82),
                sidebar: rgb(0x1C1F26).alpha(0.80),
                canvas: rgb(0x121418).alpha(0.10),
                column: rgb(0x16181D).alpha(0.78),
                status: rgb(0x181A1F).alpha(0.90),
                line: rgb(0xFFFFFF).alpha(0.06),
                hover: rgb(0xFFFFFF).alpha(0.08),
                selected: rgb(0xFFFFFF).alpha(0.075),
                recessed: rgb(0x0D0F13).alpha(0.55),
                border: rgb(0xFFFFFF).alpha(0.10),
                folder_icon: rgb(0xE8B84B),
                doc_icon: rgb(0xB9BFC9),
                code_icon: rgb(0x9BB7DA),
                media_icon: rgb(0xA79BEA),
                close_hover: rgb(0xC42B1C),
                on_close: rgb(0xFFFFFF),
            }
        } else {
            Skin {
                chrome: rgb(0xF3F4F6).alpha(0.94),
                sidebar: rgb(0xEFF1F4).alpha(0.90),
                canvas: rgb(0xFAFAFB).alpha(0.12),
                column: rgb(0xF5F6F8).alpha(0.90),
                status: rgb(0xF3F4F6).alpha(0.94),
                line: rgb(0x000000).alpha(0.07),
                hover: rgb(0x000000).alpha(0.05),
                selected: rgb(0x000000).alpha(0.055),
                recessed: rgb(0x000000).alpha(0.035),
                border: rgb(0x000000).alpha(0.10),
                folder_icon: rgb(0xD99A2B),
                doc_icon: rgb(0x6F7681),
                code_icon: rgb(0x4C6B9A),
                media_icon: rgb(0x7A63C7),
                close_hover: rgb(0xC42B1C),
                on_close: rgb(0xFFFFFF),
            }
        }
    }
}

fn place_glyph(kind: &PlaceKind) -> char {
    match kind {
        PlaceKind::Known(Known::Home) => g::HOME,
        PlaceKind::Known(Known::Desktop) => g::DESKTOP,
        PlaceKind::Known(Known::Downloads) => g::DOWNLOAD,
        PlaceKind::Known(Known::Documents) => g::FILE,
        PlaceKind::Known(Known::Pictures) => g::PICTURE,
        PlaceKind::Drive(_) => g::DISK,
    }
}

fn entry_glyph(entry: &Entry) -> char {
    if entry.folder {
        return g::FOLDER_FILLED;
    }
    let ext = entry.path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if is_media_ext(&ext) {
        g::PICTURE
    } else {
        g::FILE
    }
}

fn is_media_ext(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico")
}

fn is_code_ext(ext: &str) -> bool {
    matches!(ext, "toml" | "rs" | "json" | "yaml" | "yml" | "js" | "ts" | "tsx" | "jsx" | "css" | "html" | "xml" | "sh" | "ps1" | "py" | "c" | "h" | "cpp")
}

fn file_tint(entry: &Entry, skin: &Skin) -> Color {
    let ext = entry.path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if is_media_ext(&ext) {
        skin.media_icon
    } else if is_code_ext(&ext) {
        skin.code_icon
    } else {
        skin.doc_icon
    }
}

struct Columns {
    name_x: f32,
    name_w: f32,
    size_x: f32,
    size_w: f32,
    type_x: f32,
    type_w: f32,
    modified_x: f32,
    modified_w: f32,
}

impl Columns {
    fn new(w: f32, sidebar: f32) -> Self {
        let left = sidebar + 14.0;
        let total = (w - left - 12.0).max(0.0);
        let narrow = w < 760.0;
        let type_w = if narrow { 0.0 } else { 104.0 };
        let modified_w = if narrow { 108.0 } else { 128.0 };
        let size_w = 78.0;
        let gutter = 18.0;
        let name_w = (total - size_w - type_w - modified_w - gutter).max(60.0);
        let size_x = left + name_w + gutter;
        let type_x = size_x + size_w;
        let modified_x = type_x + type_w;
        Columns { name_x: left + 26.0, name_w: name_w - 26.0, size_x, size_w, type_x, type_w, modified_x, modified_w }
    }
}

fn properties_modal_rect(w: f32, h: f32) -> Rect {
    let width = 430.0_f32.min((w - 32.0).max(280.0));
    let height = 270.0_f32.min((h - 32.0).max(200.0));
    rect((w - width) / 2.0, (h - height) / 2.0, width, height)
}
fn properties_close_rect(w: f32, h: f32) -> Rect {
    let m = properties_modal_rect(w, h);
    rect(m.x + m.w - 42.0, m.y + 8.0, 34.0, 34.0)
}
fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}
fn size_text(entry: &Entry) -> String {
    if entry.folder {
        "—".into()
    } else {
        entry.size.map(human_size).unwrap_or_else(|| "—".into())
    }
}
fn type_text(entry: &Entry) -> String {
    if entry.folder {
        tr("Folder").into()
    } else {
        entry.path.extension().map(|e| format!("{} {}", tr("File"), e.to_string_lossy().to_uppercase())).unwrap_or_else(|| tr("File").into())
    }
}
fn modified_text(modified: Option<i64>, utc: bool) -> String {
    let Some(raw) = modified else {
        return "—".into();
    };
    let seconds = if utc { raw } else { to_local(raw) };
    let day = Date::of(seconds);
    let minutes = seconds.rem_euclid(86_400) / 60;
    format!("{} {:02}:{:02}", day.key(), minutes / 60, minutes % 60)
}

/// `Row` and `Entry` are both foreign to this crate, so this is a free function rather than a `From` impl.
pub fn entry_from_row(row: Row) -> Entry {
    Entry { name: row.name, path: row.path, folder: row.folder, size: row.size, modified: row.modified }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_platform::folder::{ListError, Row};
    use std::path::{Path, PathBuf};

    #[test]
    fn entry_from_row_preserves_unicode_path_folder_size_and_modified() {
        let row = Row { name: "প্রকল্প".into(), path: PathBuf::from(r"C:\Users\Ada\প্রকল্প & notes"), folder: true, size: None, modified: Some(1_700_000_000) };
        let entry = entry_from_row(row.clone());
        assert_eq!(entry.name, "প্রকল্প");
        assert_eq!(entry.path, row.path);
        assert!(entry.folder);
        assert_eq!(entry.size, None);
        assert_eq!(entry.modified, Some(1_700_000_000));
        let file = entry_from_row(Row { name: "নোট.txt".into(), path: PathBuf::from(r"C:\Users\Ada\নোট.txt"), folder: false, size: Some(42), modified: None });
        assert_eq!(file.path, Path::new(r"C:\Users\Ada\নোট.txt"));
        assert!(!file.folder);
        assert_eq!(file.size, Some(42));
        assert_eq!(file.modified, None);
    }

    #[test]
    fn two_views_have_different_sessions() {
        let a = FilesView::fixture();
        let b = FilesView::fixture();
        assert_ne!(a.session(), b.session());
    }

    #[test]
    fn breadcrumb_layout_handles_wide_narrow_two_part_and_tiny_widths() {
        let crumbs: Vec<(String, PathBuf)> = ["C:\\", "Users", "Ada", "Projects", "smooth"].into_iter().map(|label| (label.to_string(), PathBuf::from(label))).collect();
        let widths = [20.0, 34.0, 26.0, 46.0, 42.0];
        let ellipsis = 28.0;
        let wide = FilesView::crumb_pieces(&crumbs, &widths, ellipsis, 122.0, 420.0);
        assert_eq!(wide.len(), crumbs.len());
        assert!(wide.windows(2).all(|pair| pair[0].x + pair[0].width <= pair[1].x + 0.001));
        let narrow = FilesView::crumb_pieces(&crumbs, &widths, ellipsis, 122.0, 240.0);
        assert_eq!(narrow.iter().map(|piece| piece.index).collect::<Vec<_>>(), vec![Some(0), None, Some(4)]);
        assert!(narrow.last().is_some_and(|piece| piece.current));
        assert!(narrow.iter().all(|piece| piece.x >= 122.0 && piece.x + piece.width <= 240.001));

        let two = crumbs[..2].to_vec();
        let exact = FilesView::crumb_pieces(&two, &widths[..2], ellipsis, 122.0, 194.0);
        assert_eq!(exact.len(), 2);
        assert!(exact.last().is_some_and(|piece| piece.x + piece.width <= 194.001));
        let two_narrow = FilesView::crumb_pieces(&two, &widths[..2], ellipsis, 122.0, 192.0);
        assert_eq!(two_narrow.len(), 1);
        assert_eq!(two_narrow[0].index, Some(1));

        let root = vec![("C:\\".to_string(), PathBuf::from("C:\\"))];
        let tiny = FilesView::crumb_pieces(&root, &[20.0], ellipsis, 122.0, 132.0);
        assert_eq!(tiny.len(), 1);
        assert_eq!(tiny[0].index, Some(0));
        assert!(tiny[0].current && tiny[0].width <= 10.001);
        let long_current = vec![("Release Candidate".to_string(), PathBuf::from("C:\\Release Candidate"))];
        let clipped = FilesView::crumb_pieces(&long_current, &[120.0], ellipsis, 122.0, 172.0);
        assert_eq!(clipped.len(), 1);
        assert!(clipped[0].current && clipped[0].width <= 50.001);
    }

    #[test]
    fn geometry_keeps_size_and_breadcrumb_padding() {
        let columns = Columns::new(1000.0, 190.0);
        let size_right = columns.size_x + columns.size_w - SIZE_RIGHT_PAD;
        assert!(size_right <= columns.type_x - 16.0);
        assert!(size_right >= columns.type_x - 18.001);
        const {
            assert!(CRUMB_TEXT_X >= CRUMB_PILL_X + 10.0);
            assert!(CRUMB_TEXT_X <= CRUMB_PILL_X + 12.0);
        }
    }

    #[test]
    fn filter_clear_rect_stays_inside_the_field_and_clears_query() {
        let mut view = FilesView::fixture();
        view.browser.set_query("alpha");
        let filter = FilesView::filter_rect(640.0);
        let clear = FilesView::filter_clear_rect(640.0);
        assert!(filter.contains(clear.x + clear.w / 2.0, clear.y + clear.h / 2.0));
        view.clear_filter();
        assert_eq!(view.browser.query(), "");
        assert!(view.filter_focus);
    }

    fn over_color(fg: smooth_core::color::Color, bg: smooth_core::color::Color) -> smooth_core::color::Color {
        let a = fg.a;
        smooth_core::color::Color { r: fg.r * a + bg.r * (1.0 - a), g: fg.g * a + bg.g * (1.0 - a), b: fg.b * a + bg.b * (1.0 - a), a: 1.0 }
    }

    #[test]
    fn glass_surface_keeps_text_readable_over_extreme_wallpapers() {
        for dark in [true, false] {
            let pal = Palette::new(dark, smooth_core::color::rgb(0x4f7cff), 0.72);
            let solid = glass_surface(&pal, false);
            assert_eq!(solid.a, 1.0);
            let glass = glass_surface(&pal, true);
            assert!(glass.a > 0.75 && glass.a < 0.95);
            for background in [smooth_core::color::Color::WHITE, smooth_core::color::Color::BLACK] {
                let scene = over_color(glass, background);
                let body = over_color(pal.text, scene);
                let hint = over_color(pal.dim, scene);
                assert!(body.contrast(scene) >= 4.5, "text contrast dark={dark}: {}", body.contrast(scene));
                assert!(hint.contrast(scene) >= 4.5, "hint contrast dark={dark}: {}", hint.contrast(scene));
            }
        }
    }

    #[test]
    fn fixture_has_the_render_rows_and_readme_selected() {
        let v = FilesView::fixture();
        let names: Vec<&str> = v.browser().entries().iter().map(|e| e.name.as_str()).collect();
        for want in ["design", "docs", "src", "tests", "README.md", "Cargo.toml", "notes-2026-12-29.md", "স্ক্রিনশট.png"] {
            assert!(names.contains(&want), "missing fixture row {want}");
        }
        let readme = v.folder().join("README.md");
        assert_eq!(v.browser().selected(), vec![readme]);
    }

    #[test]
    fn stale_listing_is_ignored_and_native_path_is_kept() {
        let mut v = FilesView::fixture();
        let displayed = v.folder().to_path_buf();
        let old = v.begin_listing(displayed.clone());
        let new = v.begin_listing(PathBuf::from(r"C:\Users\Ada"));
        assert!(!v.apply_listing(old, displayed.clone(), Ok(vec![])));
        assert_eq!(v.folder(), displayed);
        assert!(!v.apply_listing(new, displayed.clone(), Ok(vec![])));
        assert_eq!(v.folder(), displayed);
    }

    #[test]
    fn stale_listing_with_same_folder_is_ignored() {
        let mut other = FilesView::fixture();
        let same_folder = other.folder().to_path_buf();
        let old_other = other.begin_listing(same_folder.clone());
        let _latest = other.begin_listing(same_folder.clone());
        assert!(!other.apply_listing(old_other, same_folder, Ok(vec![])));
    }

    #[test]
    fn active_listing_applies_rows_and_errors_do_not_replace_them() {
        let mut v = FilesView::fixture();
        let folder = PathBuf::from(r"C:\Projects");
        let id = v.begin_listing(folder.clone());
        assert_ne!(v.folder(), folder);
        let row = Row { name: "new.txt".into(), path: folder.join("new.txt"), folder: false, size: Some(1), modified: Some(2) };
        assert!(v.apply_listing(id, folder.clone(), Ok(vec![row.clone()])));
        assert!(!v.loading());
        assert!(v.error().is_none());
        assert_eq!(v.folder(), folder);
        assert_eq!(v.browser().entries().len(), 1);
        assert_eq!(v.browser().entries()[0].name, "new.txt");
        let id2 = v.begin_listing(folder.clone());
        assert!(v.loading());
        assert!(!v.apply_listing(id2, folder.clone(), Err(ListError::Cancelled)));
        assert!(!v.loading());
        assert_eq!(v.browser().entries()[0].name, "new.txt");
        let id3 = v.begin_listing(folder.clone());
        assert!(!v.apply_listing(id3, folder.clone(), Err(ListError::Unreadable("denied".into()))));
        assert!(!v.loading());
        assert!(v.error().is_some());
        assert_eq!(v.browser().entries()[0].name, "new.txt");
    }

    #[test]
    fn wrong_folder_result_does_not_consume_the_active_request() {
        let mut v = FilesView::fixture();
        let old = v.folder().to_path_buf();
        let new = PathBuf::from(r"C:\Users\Ada");
        let id = v.begin_listing(new.clone());
        assert!(!v.apply_listing(id, old, Ok(vec![])));
        assert!(v.apply_listing(id, new.clone(), Ok(vec![])));
        assert_eq!(v.folder(), new);
    }

    #[test]
    fn session_accepts_only_its_own_window_messages() {
        let a = FilesView::fixture();
        let b = FilesView::fixture();
        assert!(a.accepts(a.session()));
        assert!(!a.accepts(b.session()));
        assert!(!a.accepts(0));
    }
}
