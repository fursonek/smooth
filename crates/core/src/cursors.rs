//! Pure Windows cursor theme logic: all 17 roles, automatic filename-based role detection,
//! theme library serialization, and `.cur`/`.ani` preview parsing. No OS calls live here.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// All 17 standard Windows mouse cursor roles supported by `HKCU\Control Panel\Cursors`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CursorRole {
    Arrow,
    Help,
    AppStarting,
    Wait,
    Crosshair,
    IBeam,
    NWPen,
    No,
    SizeNS,
    SizeWE,
    SizeNWSE,
    SizeNESW,
    SizeAll,
    UpArrow,
    Hand,
    Pin,
    Person,
}

impl CursorRole {
    pub const ALL: [CursorRole; 17] = [
        CursorRole::Arrow,
        CursorRole::Help,
        CursorRole::AppStarting,
        CursorRole::Wait,
        CursorRole::Crosshair,
        CursorRole::IBeam,
        CursorRole::NWPen,
        CursorRole::No,
        CursorRole::SizeNS,
        CursorRole::SizeWE,
        CursorRole::SizeNWSE,
        CursorRole::SizeNESW,
        CursorRole::SizeAll,
        CursorRole::UpArrow,
        CursorRole::Hand,
        CursorRole::Pin,
        CursorRole::Person,
    ];

    /// Stable string key for JSON storage.
    pub fn id(self) -> &'static str {
        self.reg_value()
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.reg_value().eq_ignore_ascii_case(s))
    }

    /// Exact registry value name under `HKCU\Control Panel\Cursors`.
    pub fn reg_value(self) -> &'static str {
        match self {
            CursorRole::Arrow => "Arrow",
            CursorRole::Help => "Help",
            CursorRole::AppStarting => "AppStarting",
            CursorRole::Wait => "Wait",
            CursorRole::Crosshair => "Crosshair",
            CursorRole::IBeam => "IBeam",
            CursorRole::NWPen => "NWPen",
            CursorRole::No => "No",
            CursorRole::SizeNS => "SizeNS",
            CursorRole::SizeWE => "SizeWE",
            CursorRole::SizeNWSE => "SizeNWSE",
            CursorRole::SizeNESW => "SizeNESW",
            CursorRole::SizeAll => "SizeAll",
            CursorRole::UpArrow => "UpArrow",
            CursorRole::Hand => "Hand",
            CursorRole::Pin => "Pin",
            CursorRole::Person => "Person",
        }
    }

    /// Human-readable Windows cursor role name.
    pub fn label(self) -> &'static str {
        match self {
            CursorRole::Arrow => "Normal Select",
            CursorRole::Help => "Help Select",
            CursorRole::AppStarting => "Working in Background",
            CursorRole::Wait => "Busy",
            CursorRole::Crosshair => "Precision Select",
            CursorRole::IBeam => "Text Select",
            CursorRole::NWPen => "Handwriting",
            CursorRole::No => "Unavailable",
            CursorRole::SizeNS => "Vertical Resize",
            CursorRole::SizeWE => "Horizontal Resize",
            CursorRole::SizeNWSE => "Diagonal Resize 1",
            CursorRole::SizeNESW => "Diagonal Resize 2",
            CursorRole::SizeAll => "Move",
            CursorRole::UpArrow => "Alternate Select",
            CursorRole::Hand => "Link Select",
            CursorRole::Pin => "Location Select",
            CursorRole::Person => "Person Select",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CursorTheme {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_at: i64,
    /// Map of `CursorRole::id()` → filename inside the theme's managed directory.
    pub roles: BTreeMap<String, String>,
}

impl CursorTheme {
    pub fn role_file(&self, role: CursorRole) -> Option<&str> {
        self.roles.get(role.id()).map(|s| s.as_str())
    }
    pub fn assigned_count(&self) -> usize {
        self.roles.len()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CursorLibrary {
    pub themes: Vec<CursorTheme>,
    pub active_id: Option<String>,
    /// Original Windows cursor registry values captured before Smooth first changed them.
    pub backup: Option<BTreeMap<String, String>>,
}

/// Normalize a filename stem into lowercase alphanumeric words for matching.
fn normalize_stem(path_or_name: &str) -> (String, String) {
    let base = path_or_name.rsplit(['\\', '/']).next().unwrap_or(path_or_name);
    let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
    let lower = stem.to_ascii_lowercase();
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).collect();
    let joined = tokens.join(" ");
    (lower, joined)
}

/// Score how well a filename matches a given `CursorRole`. Returns 0 if no match.
fn match_score(role: CursorRole, raw_lower: &str, normalized: &str) -> u32 {
    let words: Vec<&str> = normalized.split(' ').filter(|w| !w.is_empty()).collect();
    let has_word = |w: &str| words.contains(&w);
    let has_sub = |s: &str| raw_lower.contains(s) || normalized.contains(s);
    // Strip common Windows prefixes like `aero_`, `cursor_`, `win11_`, `bibata_`.
    let core = normalized
        .trim_start_matches("aero ")
        .trim_start_matches("cursor ")
        .trim_start_matches("mouse ")
        .trim_start_matches("windows ")
        .trim_start_matches("win11 ")
        .trim_start_matches("win10 ")
        .trim_start_matches("default ")
        .trim();

    match role {
        CursorRole::Arrow => {
            if matches!(core, "arrow" | "normal" | "normal select" | "pointer" | "left ptr" | "standard") {
                100
            } else if has_word("normal") || has_word("arrow") {
                // Avoid stealing `uparrow` or `working`/`alternate` arrow variants.
                if has_sub("up") || has_sub("alt") || has_sub("help") || has_sub("work") || has_sub("busy") || has_sub("wait") {
                    0
                } else {
                    70
                }
            } else if has_word("pointer") || has_word("default") {
                55
            } else {
                0
            }
        }
        CursorRole::Help => {
            if matches!(core, "helpsel" | "help" | "help select" | "question") {
                100
            } else if has_sub("helpsel") || has_word("help") || has_sub("question") || has_sub("whats this") {
                80
            } else {
                0
            }
        }
        CursorRole::AppStarting => {
            if matches!(core, "working" | "working in background" | "appstarting" | "app starting" | "background" | "progress") {
                100
            } else if has_sub("appstarting") || has_sub("working") || has_sub("background") || has_sub("progress") || has_sub("half busy") || has_sub("left ptr watch") {
                85
            } else if has_word("work") {
                65
            } else {
                0
            }
        }
        CursorRole::Wait => {
            if matches!(core, "busy" | "wait" | "hourglass" | "watch" | "loading") {
                100
            } else if has_word("busy") || has_word("wait") || has_sub("hourglass") || has_word("watch") || has_word("loading") {
                if has_sub("background") || has_sub("working") {
                    0
                } else {
                    80
                }
            } else {
                0
            }
        }
        CursorRole::Crosshair => {
            if matches!(core, "prec" | "precision" | "precision select" | "cross" | "crosshair") {
                100
            } else if has_sub("crosshair") || has_sub("precision") || has_word("cross") || has_word("prec") {
                85
            } else {
                0
            }
        }
        CursorRole::IBeam => {
            if matches!(core, "select" | "ibeam" | "i beam" | "text" | "text select" | "beam" | "xterm") {
                100
            } else if has_sub("ibeam") || has_sub("i beam") || has_word("text") || has_word("beam") || has_sub("xterm") {
                85
            } else {
                0
            }
        }
        CursorRole::NWPen => {
            if matches!(core, "pen" | "nwpen" | "handwriting" | "handwrite" | "pencil") {
                100
            } else if has_sub("handwriting") || has_sub("handwrite") || has_sub("nwpen") || has_word("pen") || has_word("pencil") {
                90
            } else {
                0
            }
        }
        CursorRole::No => {
            if matches!(core, "unavail" | "unavailable" | "no" | "forbidden" | "not allowed" | "blocked" | "denied") {
                100
            } else if has_sub("unavail") || has_sub("forbidden") || has_sub("not allowed") || has_word("no") || has_word("blocked") || has_sub("prohibit") || has_sub("no drop") {
                85
            } else {
                0
            }
        }
        CursorRole::SizeNS => {
            if matches!(core, "ns" | "sizens" | "vertical" | "vertical resize" | "size ns" | "vsize" | "resize v") {
                100
            } else if has_sub("sizens") || has_sub("vertical") || has_word("ns") || has_sub("v resize") || has_sub("ns resize") || has_sub("n s") {
                85
            } else {
                0
            }
        }
        CursorRole::SizeWE => {
            if matches!(core, "ew" | "we" | "sizewe" | "horizontal" | "horizontal resize" | "size we" | "hsize" | "resize h") {
                100
            } else if has_sub("sizewe") || has_sub("horizontal") || has_word("ew") || has_word("we") || has_sub("h resize") || has_sub("ew resize") || has_sub("e w") {
                85
            } else {
                0
            }
        }
        CursorRole::SizeNWSE => {
            if matches!(core, "nwse" | "sizenwse" | "dgn1" | "diag1" | "diagonal 1" | "diagonal resize 1" | "size nwse") {
                100
            } else if has_sub("nwse") || has_sub("dgn1") || has_sub("diag1") || has_sub("diagonal 1") || has_sub("diagonal resize 1") || has_sub("nw se") {
                90
            } else {
                0
            }
        }
        CursorRole::SizeNESW => {
            if matches!(core, "nesw" | "sizenesw" | "dgn2" | "diag2" | "diagonal 2" | "diagonal resize 2" | "size nesw") {
                100
            } else if has_sub("nesw") || has_sub("dgn2") || has_sub("diag2") || has_sub("diagonal 2") || has_sub("diagonal resize 2") || has_sub("ne sw") {
                90
            } else {
                0
            }
        }
        CursorRole::SizeAll => {
            if matches!(core, "move" | "sizeall" | "size all" | "all" | "fleur" | "drag") {
                100
            } else if has_sub("sizeall") || has_word("move") || has_sub("fleur") || has_word("all") {
                if has_sub("resize") && !has_sub("all") {
                    0
                } else {
                    80
                }
            } else {
                0
            }
        }
        CursorRole::UpArrow => {
            if matches!(core, "up" | "alt" | "alternate" | "alternate select" | "uparrow" | "up arrow") {
                100
            } else if has_sub("uparrow") || has_sub("alternate") || has_word("alt") || has_word("up") {
                80
            } else {
                0
            }
        }
        CursorRole::Hand => {
            if matches!(core, "link" | "link select" | "hand" | "hand2" | "pointing hand") {
                100
            } else if has_sub("handwriting") || has_sub("handwrite") {
                0
            } else if has_word("link") || has_word("hand") || has_sub("hand2") {
                85
            } else {
                0
            }
        }
        CursorRole::Pin => {
            if matches!(core, "pin" | "location" | "location select" | "map") {
                100
            } else if has_word("pin") || has_sub("location") {
                85
            } else {
                0
            }
        }
        CursorRole::Person => {
            if matches!(core, "person" | "person select" | "user" | "profile" | "people") {
                100
            } else if has_word("person") || has_word("people") || has_word("user") {
                85
            } else {
                0
            }
        }
    }
}

/// Automatically assign cursor files (full paths or filenames) to Windows cursor roles.
/// Uses greedy highest-score bipartite matching so each file is assigned at most once.
pub fn auto_assign(files: &[String]) -> BTreeMap<CursorRole, String> {
    let mut candidates: Vec<(u32, CursorRole, usize)> = Vec::new();
    for (idx, path) in files.iter().enumerate() {
        let lower_ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        if lower_ext != "cur" && lower_ext != "ani" {
            continue;
        }
        let (raw, norm) = normalize_stem(path);
        for role in CursorRole::ALL {
            let mut score = match_score(role, &raw, &norm);
            if score > 0 {
                // Prefer animated cursors slightly for busy/working roles.
                if lower_ext == "ani" && matches!(role, CursorRole::Wait | CursorRole::AppStarting) {
                    score += 5;
                }
                candidates.push((score, role, idx));
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));

    let mut assigned = BTreeMap::new();
    let mut used_files = vec![false; files.len()];
    for (_, role, idx) in candidates {
        if !assigned.contains_key(&role) && !used_files[idx] {
            assigned.insert(role, files[idx].clone());
            used_files[idx] = true;
        }
    }
    assigned
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AniMeta {
    pub frames: u32,
    pub steps: u32,
    pub jiffies: u32,
}

/// Extract basic metadata from a RIFF `ACON` `.ani` file.
pub fn parse_ani_meta(bytes: &[u8]) -> Option<AniMeta> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"ACON" {
        return None;
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let tag = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        pos += 8;
        if pos + size > bytes.len() {
            break;
        }
        if tag == b"anih" && size >= 36 {
            let frames = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?);
            let steps = u32::from_le_bytes(bytes[pos + 8..pos + 12].try_into().ok()?);
            let jiffies = u32::from_le_bytes(bytes[pos + 28..pos + 32].try_into().ok()?);
            return Some(AniMeta { frames, steps, jiffies });
        }
        pos += size + (size & 1);
    }
    None
}

/// A single decoded cursor frame with its display duration in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedFrame {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    pub delay_ms: u32,
}

/// Extract all embedded frames and display delays (in ms) from a RIFF `ACON` `.ani` file,
/// honoring `anih`, `rate`, and `seq` chunks.
pub fn parse_ani_all_frames(bytes: &[u8]) -> Option<Vec<DecodedFrame>> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"ACON" {
        return None;
    }
    let mut default_jiffies = 6u32;
    let mut rates: Vec<u32> = Vec::new();
    let mut seq: Vec<u32> = Vec::new();
    let mut raw_icons: Vec<Vec<u8>> = Vec::new();
    collect_ani_chunks(&bytes[12..], &mut default_jiffies, &mut rates, &mut seq, &mut raw_icons);
    if raw_icons.is_empty() {
        return None;
    }
    let mut decoded: Vec<Option<(u32, u32, Vec<u8>)>> = Vec::with_capacity(raw_icons.len());
    for ic in &raw_icons {
        decoded.push(parse_cur_preview(ic));
    }
    let indices: Vec<usize> = if seq.is_empty() {
        (0..raw_icons.len()).collect()
    } else {
        seq.into_iter().map(|i| i as usize).filter(|&i| i < raw_icons.len()).collect()
    };
    let mut frames = Vec::with_capacity(indices.len());
    for (step, idx) in indices.into_iter().enumerate() {
        if let Some((w, h, bgra)) = decoded[idx].clone() {
            let jiffies = rates.get(step).copied().unwrap_or(default_jiffies).max(1);
            // 1 jiffy = 1/60 s = 16.667 ms. Clamp to sane range [20ms, 2000ms].
            let delay_ms = ((jiffies as f32 * 1000.0) / 60.0).round().clamp(20.0, 2000.0) as u32;
            frames.push(DecodedFrame { w, h, bgra, delay_ms });
        }
    }
    (!frames.is_empty()).then_some(frames)
}

fn collect_ani_chunks(data: &[u8], default_jiffies: &mut u32, rates: &mut Vec<u32>, seq: &mut Vec<u32>, icons: &mut Vec<Vec<u8>>) {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let tag = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        pos += 8;
        if pos + size > data.len() {
            break;
        }
        let body = &data[pos..pos + size];
        if tag == b"anih" && body.len() >= 32 {
            let j = u32::from_le_bytes([body[28], body[29], body[30], body[31]]);
            if j > 0 {
                *default_jiffies = j;
            }
        } else if tag == b"rate" {
            for ch in body.chunks_exact(4) {
                rates.push(u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
            }
        } else if tag == b"seq " {
            for ch in body.chunks_exact(4) {
                seq.push(u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
            }
        } else if tag == b"LIST" && body.len() >= 4 && &body[0..4] == b"fram" {
            collect_ani_chunks(&body[4..], default_jiffies, rates, seq, icons);
        } else if tag == b"icon" && body.len() >= 22 && icons.len() < 120 {
            icons.push(body.to_vec());
        }
        pos += size + (size & 1);
    }
}

/// Extract the first embedded `.cur`/`.ico` frame from a RIFF `ACON` `.ani` file.
pub fn parse_ani_first_frame(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"ACON" {
        return None;
    }
    find_icon_chunk(&bytes[12..]).map(|s| s.to_vec())
}

fn find_icon_chunk(data: &[u8]) -> Option<&[u8]> {
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let tag = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        pos += 8;
        if pos + size > data.len() {
            break;
        }
        let body = &data[pos..pos + size];
        if tag == b"LIST" && body.len() >= 4 && &body[0..4] == b"fram" {
            if let Some(found) = find_icon_chunk(&body[4..]) {
                return Some(found);
            }
        } else if tag == b"icon" && body.len() >= 22 {
            return Some(body);
        }
        pos += size + (size & 1);
    }
    None
}

/// Decode a `.cur` / `.ico` image (or first frame of `.ani`) into premultiplied BGRA pixels.
/// Chooses the entry closest to 48×48 (preferring higher bit depth).
pub fn parse_cur_preview(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let data = if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"ACON" {
        parse_ani_first_frame(bytes)?
    } else {
        bytes.to_vec()
    };
    if data.len() < 6 {
        return None;
    }
    let kind = u16::from_le_bytes([data[2], data[3]]);
    if kind != 1 && kind != 2 {
        return None;
    }
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    if count == 0 || data.len() < 6 + count * 16 {
        return None;
    }
    let mut best: Option<(i32, usize, usize, u32, u32)> = None;
    for i in 0..count {
        let e = &data[6 + i * 16..6 + (i + 1) * 16];
        let w = if e[0] == 0 { 256 } else { e[0] as u32 };
        let h = if e[1] == 0 { 256 } else { e[1] as u32 };
        let size = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let offset = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
        if offset.saturating_add(size) > data.len() || size < 40 {
            continue;
        }
        let score = -(w as i32 - 48).abs() * 2 + (w.min(64) as i32);
        if best.is_none_or(|b| score > b.0) {
            best = Some((score, offset, size, w, h));
        }
    }
    let (_, offset, size, dir_w, dir_h) = best?;
    let img = &data[offset..offset + size];
    if img.len() < 40 {
        return None;
    }
    // PNG-encoded icon frames are handled by platform fallback if needed.
    if &img[0..4] == b"\x89PNG" {
        return None;
    }
    let hdr_size = u32::from_le_bytes(img[0..4].try_into().ok()?) as usize;
    if hdr_size < 40 || img.len() < hdr_size {
        return None;
    }
    let w = i32::from_le_bytes(img[4..8].try_into().ok()?).unsigned_abs().max(1);
    let h_raw = i32::from_le_bytes(img[8..12].try_into().ok()?);
    let h = (h_raw.unsigned_abs() / 2).max(1);
    let bpp = u16::from_le_bytes([img[14], img[15]]);
    let colors_used = u32::from_le_bytes(img[32..36].try_into().ok()?) as usize;
    let w = if w == 0 { dir_w } else { w };
    let h = if h == 0 { dir_h } else { h };
    if w > 512 || h > 512 {
        return None;
    }

    let palette_entries = match bpp {
        1 => if colors_used == 0 { 2 } else { colors_used },
        4 => if colors_used == 0 { 16 } else { colors_used },
        8 => if colors_used == 0 { 256 } else { colors_used },
        _ => 0,
    };
    let pal_off = hdr_size;
    let pal_bytes = palette_entries * 4;
    let xor_off = pal_off + pal_bytes;
    if xor_off >= img.len() {
        return None;
    }
    let xor_stride = ((w as usize * bpp as usize + 31) / 32) * 4;
    let and_off = xor_off + xor_stride * h as usize;
    let and_stride = ((w as usize + 31) / 32) * 4;

    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h as usize {
        let src_y = h as usize - 1 - y;
        let row_xor = xor_off + src_y * xor_stride;
        let row_and = and_off + src_y * and_stride;
        for x in 0..w as usize {
            let masked = if row_and + (x / 8) < img.len() {
                (img[row_and + x / 8] >> (7 - (x % 8))) & 1 != 0
            } else {
                false
            };
            let (mut b, mut g, mut r, mut a) = match bpp {
                32 => {
                    let p = row_xor + x * 4;
                    if p + 3 >= img.len() {
                        (0, 0, 0, 0)
                    } else {
                        (img[p], img[p + 1], img[p + 2], img[p + 3])
                    }
                }
                24 => {
                    let p = row_xor + x * 3;
                    if p + 2 >= img.len() {
                        (0, 0, 0, 0)
                    } else {
                        (img[p], img[p + 1], img[p + 2], if masked { 0 } else { 255 })
                    }
                }
                8 => {
                    let p = row_xor + x;
                    let idx = img.get(p).copied().unwrap_or(0) as usize;
                    let po = pal_off + idx * 4;
                    if po + 2 >= img.len() {
                        (0, 0, 0, 0)
                    } else {
                        (img[po], img[po + 1], img[po + 2], if masked { 0 } else { 255 })
                    }
                }
                4 => {
                    let p = row_xor + x / 2;
                    let byte = img.get(p).copied().unwrap_or(0);
                    let idx = if x % 2 == 0 { byte >> 4 } else { byte & 0x0F } as usize;
                    let po = pal_off + idx * 4;
                    if po + 2 >= img.len() {
                        (0, 0, 0, 0)
                    } else {
                        (img[po], img[po + 1], img[po + 2], if masked { 0 } else { 255 })
                    }
                }
                1 => {
                    let p = row_xor + x / 8;
                    let byte = img.get(p).copied().unwrap_or(0);
                    let idx = ((byte >> (7 - (x % 8))) & 1) as usize;
                    let po = pal_off + idx * 4;
                    if po + 2 >= img.len() {
                        (0, 0, 0, 0)
                    } else {
                        (img[po], img[po + 1], img[po + 2], if masked { 0 } else { 255 })
                    }
                }
                _ => return None,
            };
            if bpp == 32 && a == 0 && !masked && (r != 0 || g != 0 || b != 0) {
                // Legacy 32-bit cursors sometimes leave alpha zero and rely on the AND mask.
                a = 255;
            }
            if masked && bpp != 32 {
                b = 0;
                g = 0;
                r = 0;
                a = 0;
            }
            // Premultiply for Direct2D.
            let af = a as f32 / 255.0;
            let dst = (y * w as usize + x) * 4;
            out[dst] = (b as f32 * af).round() as u8;
            out[dst + 1] = (g as f32 * af).round() as u8;
            out[dst + 2] = (r as f32 * af).round() as u8;
            out[dst + 3] = a;
        }
    }
    Some((w, h, out))
}

pub fn slugify_id(name: &str) -> String {
    let mut s = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            s.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !s.is_empty() {
            s.push('-');
            dash = true;
        }
    }
    let trimmed = s.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "theme".into()
    } else {
        trimmed
    }
}

pub fn duplicate_name(existing: &[String], base: &str) -> String {
    let cand = format!("{base} Copy");
    if !existing.iter().any(|n| n.eq_ignore_ascii_case(&cand)) {
        return cand;
    }
    for i in 2..1000 {
        let next = format!("{base} Copy {i}");
        if !existing.iter().any(|n| n.eq_ignore_ascii_case(&next)) {
            return next;
        }
    }
    format!("{base} Copy")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_assign_maps_windows_and_common_packs() {
        let files = vec![
            r"C:\pack\aero_arrow.cur".into(),
            r"C:\pack\aero_helpsel.cur".into(),
            r"C:\pack\aero_working.ani".into(),
            r"C:\pack\aero_busy.ani".into(),
            r"C:\pack\crosshair.cur".into(),
            r"C:\pack\ibeam.cur".into(),
            r"C:\pack\aero_pen.cur".into(),
            r"C:\pack\aero_unavail.cur".into(),
            r"C:\pack\aero_ns.cur".into(),
            r"C:\pack\aero_ew.cur".into(),
            r"C:\pack\aero_nwse.cur".into(),
            r"C:\pack\aero_nesw.cur".into(),
            r"C:\pack\aero_move.cur".into(),
            r"C:\pack\aero_up.cur".into(),
            r"C:\pack\aero_link.cur".into(),
            r"C:\pack\aero_pin.cur".into(),
            r"C:\pack\aero_person.cur".into(),
        ];
        let map = auto_assign(&files);
        assert_eq!(map.len(), 17);
        assert_eq!(map[&CursorRole::Arrow], r"C:\pack\aero_arrow.cur");
        assert_eq!(map[&CursorRole::Help], r"C:\pack\aero_helpsel.cur");
        assert_eq!(map[&CursorRole::AppStarting], r"C:\pack\aero_working.ani");
        assert_eq!(map[&CursorRole::Wait], r"C:\pack\aero_busy.ani");
        assert_eq!(map[&CursorRole::NWPen], r"C:\pack\aero_pen.cur");
        assert_eq!(map[&CursorRole::Hand], r"C:\pack\aero_link.cur");
        assert_eq!(map[&CursorRole::Pin], r"C:\pack\aero_pin.cur");
        assert_eq!(map[&CursorRole::Person], r"C:\pack\aero_person.cur");
    }

    #[test]
    fn auto_assign_does_not_confuse_handwriting_with_hand() {
        let files = vec!["handwriting.cur".into(), "hand.cur".into()];
        let map = auto_assign(&files);
        assert_eq!(map.get(&CursorRole::NWPen).map(String::as_str), Some("handwriting.cur"));
        assert_eq!(map.get(&CursorRole::Hand).map(String::as_str), Some("hand.cur"));
    }

    #[test]
    fn parse_minimal_32bit_cur() {
        let mut cur = Vec::new();
        // ICONDIR
        cur.extend_from_slice(&0u16.to_le_bytes());
        cur.extend_from_slice(&2u16.to_le_bytes()); // CUR
        cur.extend_from_slice(&1u16.to_le_bytes()); // 1 entry
        // ICONDIRENTRY (1x1)
        let img_size = 40u32 + 4 + 4;
        cur.extend_from_slice(&[1, 1, 0, 0]);
        cur.extend_from_slice(&0u16.to_le_bytes());
        cur.extend_from_slice(&0u16.to_le_bytes());
        cur.extend_from_slice(&img_size.to_le_bytes());
        cur.extend_from_slice(&22u32.to_le_bytes());
        // BITMAPINFOHEADER
        cur.extend_from_slice(&40u32.to_le_bytes());
        cur.extend_from_slice(&1i32.to_le_bytes());
        cur.extend_from_slice(&2i32.to_le_bytes()); // height * 2
        cur.extend_from_slice(&1u16.to_le_bytes());
        cur.extend_from_slice(&32u16.to_le_bytes());
        cur.extend_from_slice(&[0u8; 24]);
        // XOR pixel (BGRA = 0, 128, 255, 255)
        cur.extend_from_slice(&[0, 128, 255, 255]);
        // AND mask row
        cur.extend_from_slice(&[0, 0, 0, 0]);
        let (w, h, px) = parse_cur_preview(&cur).unwrap();
        assert_eq!((w, h), (1, 1));
        assert_eq!(px, vec![0, 128, 255, 255]);
    }
}
