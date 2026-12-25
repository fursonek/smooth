//! Windows 11 `start2.bin` container decoding and pinned layout parsing.
//!
//! Pure OS-free logic: the caller supplies file bytes and runs AES-256-CBC decryption.
//! Note: this format is reverse-engineered (not a published Microsoft spec), so callers
//! should handle `None` gracefully and fall back if a future Windows build changes it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

const SEED_XOR_SYM: u32 = 0x3B21_D91E;
const SEED_XOR_PAD: u32 = 0x00AF_4D97;
const HEADER_LEN: usize = 0x2C;
const TOTAL_PAD: usize = 0x200;

/// An entry in the Windows 11 Start menu pinned area.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum StartItem {
    App { id: String },
    Folder { id: String, name: String, items: Vec<String> },
}

impl StartItem {
    pub fn app(id: String) -> Self {
        Self::App { id }
    }
}

/// Extracted AES-256-CBC key, IV, and ciphertext slice from a `start2.bin` buffer.
pub struct Payload<'a> {
    pub key: [u8; 32],
    pub iv: [u8; 16],
    pub ciphertext: &'a [u8],
}

/// Standard MT19937 PRNG matching what StartMenuExperienceHost uses for key material.
struct Mt19937 {
    mt: [u32; 624],
    idx: usize,
}

impl Mt19937 {
    fn new(seed: u32) -> Self {
        let mut mt = [0u32; 624];
        mt[0] = seed;
        for i in 1..624 {
            let s = mt[i - 1] ^ (mt[i - 1] >> 30);
            mt[i] = 1_812_433_253u32.wrapping_mul(s).wrapping_add(i as u32);
        }
        Self { mt, idx: 624 }
    }
    fn twist(&mut self) {
        for i in 0..624 {
            let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % 624] & 0x7FFF_FFFF);
            self.mt[i] = self.mt[(i + 397) % 624] ^ (y >> 1) ^ if y & 1 != 0 { 0x9908_B0DF } else { 0 };
        }
        self.idx = 0;
    }
    fn gen(&mut self) -> u32 {
        if self.idx >= 624 {
            self.twist();
        }
        let mut y = self.mt[self.idx];
        self.idx += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9D2C_5680;
        y ^= (y << 15) & 0xEFC6_0000;
        y ^= y >> 18;
        y
    }
    fn discard(&mut self, n: usize) {
        for _ in 0..n {
            self.gen();
        }
    }
}

fn uniform_uint(mt: &mut Mt19937, r: u32) -> u32 {
    if r == 0 {
        return 0;
    }
    if r == u32::MAX {
        return mt.gen();
    }
    let b = r + 1;
    loop {
        let v = mt.gen();
        if !(u32::MAX / b <= v / b && u32::MAX % b != r) {
            return v % b;
        }
    }
}

fn alpha_numeric(seed: u32, len: usize) -> Vec<u8> {
    let mut mt = Mt19937::new(seed);
    let mut v = mt.gen();
    while v / 0x3E9 > 0x41_7873 {
        v = mt.gen();
    }
    mt.discard((v % 0x3E9) as usize);
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        let mut c = mt.gen();
        while c / 0x60 > 0x02AA_AAA9 {
            c = mt.gen();
        }
        out.push((c % 0x60) as u8 + 0x20);
    }
    out
}

/// Parses the 44-byte header of `start2.bin` and derives the AES-256-CBC key, IV, and ciphertext slice.
pub fn unpack(buf: &[u8]) -> Option<Payload<'_>> {
    if buf.len() < HEADER_LEN + TOTAL_PAD + 16 {
        return None;
    }
    let u32_at = |o: usize| Some(u32::from_le_bytes(buf.get(o..o + 4)?.try_into().ok()?));
    let ft_low = u32_at(0x20)?;
    let ft_high = u32_at(0x24)?;
    let total_len = u32_at(0x28)? as usize;
    if total_len <= TOTAL_PAD || HEADER_LEN.checked_add(total_len)? > buf.len() {
        return None;
    }
    let ct_len = total_len - TOTAL_PAD;
    if ct_len % 16 != 0 {
        return None;
    }
    let pre_pad = (Mt19937::new(SEED_XOR_PAD ^ ft_low).gen() & 0x1FF) as usize;
    let start = HEADER_LEN.checked_add(pre_pad)?;
    let end = start.checked_add(ct_len)?;
    let ciphertext = buf.get(start..end)?;

    let mut m = Mt19937::new(ft_high ^ ft_low ^ SEED_XOR_SYM);
    let key_seed = m.gen();
    let key_len = 64 + uniform_uint(&mut m, 64) as usize;
    let iv_seed = m.gen();
    let key_bytes = alpha_numeric(key_seed, key_len);
    let iv_bytes = alpha_numeric(iv_seed, 16);
    let key: [u8; 32] = key_bytes.get(..32)?.try_into().ok()?;
    let iv: [u8; 16] = iv_bytes.as_slice().try_into().ok()?;
    Some(Payload { key, iv, ciphertext })
}

/// Strips the `W~` (Win32) or `P~` (packaged) prefix used inside `start2.bin`.
pub fn strip_prefix(id: &str) -> &str {
    id.strip_prefix("W~").or_else(|| id.strip_prefix("P~")).unwrap_or(id)
}

/// Parses decrypted `start2.bin` JSON into top-level pinned apps and folders in display order.
pub fn parse_layout(json: &str) -> Vec<StartItem> {
    let Ok(v) = serde_json::from_str::<Value>(json.trim_start_matches('\u{feff}')) else { return vec![] };
    let Some(list) = v.get("pinnedList").and_then(|x| x.as_array()) else { return vec![] };
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let is_folder = entry.get("pinType").and_then(|x| x.as_u64()) == Some(2) || entry.get("items").and_then(|x| x.as_array()).is_some();
        if is_folder {
            let id = entry.get("id").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let name = entry.get("name").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let items: Vec<String> = entry
                .get("items")
                .and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .filter_map(|c| c.get("id").and_then(|x| x.as_str()).map(strip_prefix).filter(|s| !s.is_empty()).map(str::to_string))
                .collect();
            if !items.is_empty() && !id.is_empty() {
                out.push(StartItem::Folder { id, name, items });
            }
        } else if let Some(id) = entry.get("id").and_then(|x| x.as_str()).map(strip_prefix).filter(|s| !s.is_empty()) {
            out.push(StartItem::app(id.to_string()));
        }
    }
    out
}

/// Flattens a layout into all pinned app IDs, including those inside folders.
pub fn flatten(items: &[StartItem]) -> Vec<String> {
    let mut out = vec![];
    for item in items {
        match item {
            StartItem::App { id } => out.push(id.clone()),
            StartItem::Folder { items, .. } => out.extend(items.iter().cloned()),
        }
    }
    out
}

/// Moves an element from `from` to `to` while preserving the order of all other elements.
pub fn move_root(layout: &mut Vec<StartItem>, from: usize, to: usize) {
    move_vec(layout, from, to);
}

/// Moves an app inside `folder_id` from `from` to `to`.
pub fn move_in_folder(layout: &mut Vec<StartItem>, folder_id: &str, from: usize, to: usize) {
    if let Some(StartItem::Folder { items, .. }) = layout.iter_mut().find(|i| matches!(i, StartItem::Folder { id, .. } if id == folder_id)) {
        move_vec(items, from, to);
    }
}

fn move_vec<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from == to || from >= v.len() || to >= v.len() {
        return;
    }
    let item = v.remove(from);
    v.insert(to, item);
}

/// Returns `true` if any folder (optionally excluding `exclude_id`) has the exact same trimmed name.
pub fn has_folder_name(layout: &[StartItem], name: &str, exclude_id: Option<&str>) -> bool {
    let want = name.trim();
    layout.iter().any(|item| match item {
        StartItem::Folder { id, name, .. } => exclude_id != Some(id.as_str()) && name.trim() == want,
        _ => false,
    })
}

/// Renames `folder_id` in place. Returns `false` if not found.
pub fn rename_folder(layout: &mut [StartItem], folder_id: &str, new_name: &str) -> bool {
    if let Some(StartItem::Folder { name, .. }) = layout.iter_mut().find(|i| matches!(i, StartItem::Folder { id, .. } if id == folder_id)) {
        *name = new_name.trim().to_string();
        return true;
    }
    false
}

/// Deletes `folder_id`. If `keep_pinned` is `true`, its apps stay pinned in place at root.
pub fn delete_folder(layout: &mut Vec<StartItem>, folder_id: &str, keep_pinned: bool) {
    let Some(pos) = layout.iter().position(|i| matches!(i, StartItem::Folder { id, .. } if id == folder_id)) else {
        return;
    };
    let StartItem::Folder { items, .. } = layout.remove(pos) else { return };
    if keep_pinned {
        for (i, app_id) in items.into_iter().enumerate() {
            if !layout.iter().any(|x| matches!(x, StartItem::App { id } if id.eq_ignore_ascii_case(&app_id))) {
                layout.insert(pos + i, StartItem::app(app_id));
            }
        }
    }
}

/// Creates a new folder containing `app_id` (removing it from any previous location).
pub fn create_folder(layout: &mut Vec<StartItem>, name: &str, app_id: &str, folder_id: String) -> String {
    unpin(layout, app_id);
    layout.push(StartItem::Folder { id: folder_id.clone(), name: name.trim().to_string(), items: vec![app_id.to_string()] });
    folder_id
}

/// Lists all `(id, name)` folders in display order.
pub fn folders(layout: &[StartItem]) -> Vec<(String, String)> {
    layout
        .iter()
        .filter_map(|item| match item {
            StartItem::Folder { id, name, .. } => Some((id.clone(), name.clone())),
            _ => None,
        })
        .collect()
}

/// Returns the folder ID containing `app_id`, if any.
pub fn folder_of<'a>(layout: &'a [StartItem], app_id: &str) -> Option<&'a str> {
    layout.iter().find_map(|item| match item {
        StartItem::Folder { id, items, .. } if items.iter().any(|x| x.eq_ignore_ascii_case(app_id)) => Some(id.as_str()),
        _ => None,
    })
}

/// Removes `app_id` from the root and all folders, dropping empty folders.
pub fn unpin(layout: &mut Vec<StartItem>, app_id: &str) {
    layout.retain_mut(|item| match item {
        StartItem::App { id } => !id.eq_ignore_ascii_case(app_id),
        StartItem::Folder { items, .. } => {
            items.retain(|x| !x.eq_ignore_ascii_case(app_id));
            !items.is_empty()
        }
    });
}

/// Pins `app_id` to the Start root, preserving folders (moves it out of any folder).
pub fn pin_to_root(layout: &mut Vec<StartItem>, app_id: &str) {
    if layout.iter().any(|i| matches!(i, StartItem::App { id } if id.eq_ignore_ascii_case(app_id))) {
        return;
    }
    unpin(layout, app_id);
    layout.push(StartItem::app(app_id.to_string()));
}

/// Pins `app_id` directly inside `folder_id`, preserving all other folders.
pub fn pin_to_folder(layout: &mut Vec<StartItem>, folder_id: &str, app_id: &str) {
    if folder_of(layout, app_id) == Some(folder_id) {
        return;
    }
    // Remove from root and other folders without dropping the destination folder.
    layout.retain_mut(|item| match item {
        StartItem::App { id } => !id.eq_ignore_ascii_case(app_id),
        StartItem::Folder { id, items, .. } => {
            if id != folder_id {
                items.retain(|x| !x.eq_ignore_ascii_case(app_id));
            }
            id == folder_id || !items.is_empty()
        }
    });
    if let Some(StartItem::Folder { items, .. }) = layout.iter_mut().find(|i| matches!(i, StartItem::Folder { id, .. } if id == folder_id)) {
        if !items.iter().any(|x| x.eq_ignore_ascii_case(app_id)) {
            items.push(app_id.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mt19937_matches_reference_first_word() {
        // Known standard MT19937 output for seed 5489.
        assert_eq!(Mt19937::new(5489).gen(), 3_499_211_612);
    }

    #[test]
    fn unpack_rejects_short_or_corrupt_buffers() {
        assert!(unpack(&[]).is_none());
        let mut buf = vec![0u8; HEADER_LEN + TOTAL_PAD + 16];
        // total_len = 0x210 (16-byte ciphertext + 0x200 padding)
        buf[0x28..0x2C].copy_from_slice(&(TOTAL_PAD as u32 + 16).to_le_bytes());
        let p = unpack(&buf).expect("valid header");
        assert_eq!(p.ciphertext.len(), 16);
        // Non-multiple-of-16 ciphertext rejected.
        buf[0x28..0x2C].copy_from_slice(&(TOTAL_PAD as u32 + 15).to_le_bytes());
        assert!(unpack(&buf).is_none());
    }

    #[test]
    fn parses_apps_and_folders_preserving_order() {
        let json = r#"{
            "pinnedList": [
                { "id": "P~Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "pinnedBy": 32 },
                {
                    "id": "{11111111-2222-3333-4444-555555555555}",
                    "pinnedBy": 4,
                    "pinType": 2,
                    "name": "Games",
                    "items": [
                        { "id": "W~steam://rungameid/3513350", "pinnedBy": 32 },
                        { "id": "P~Some.Game!App", "pinnedBy": 4 }
                    ]
                },
                {
                    "id": "{empty}",
                    "pinType": 2,
                    "name": "Empty",
                    "items": []
                },
                { "id": "W~C:\\App\\app.exe", "pinnedBy": 32 }
            ]
        }"#;
        let items = parse_layout(json);
        assert_eq!(
            items,
            vec![
                StartItem::app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into()),
                StartItem::Folder {
                    id: "{11111111-2222-3333-4444-555555555555}".into(),
                    name: "Games".into(),
                    items: vec!["steam://rungameid/3513350".into(), "Some.Game!App".into()],
                },
                StartItem::app(r"C:\App\app.exe".into()),
            ]
        );
        assert_eq!(
            flatten(&items),
            vec!["Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "steam://rungameid/3513350", "Some.Game!App", r"C:\App\app.exe"]
        );
        assert_eq!(folders(&items), vec![("{11111111-2222-3333-4444-555555555555}".into(), "Games".into())]);
        assert_eq!(folder_of(&items, "Some.Game!App"), Some("{11111111-2222-3333-4444-555555555555}"));
        let mut edited = items.clone();
        pin_to_folder(&mut edited, "{11111111-2222-3333-4444-555555555555}", "NewApp");
        assert_eq!(folder_of(&edited, "NewApp"), Some("{11111111-2222-3333-4444-555555555555}"));
        pin_to_root(&mut edited, "NewApp");
        assert_eq!(folder_of(&edited, "NewApp"), None);
        assert!(edited.iter().any(|i| matches!(i, StartItem::App { id } if id == "NewApp")));
        unpin(&mut edited, "NewApp");
        assert!(!flatten(&edited).iter().any(|id| id == "NewApp"));
        move_root(&mut edited, 0, 2);
        assert!(matches!(&edited[2], StartItem::App { id } if id == "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        move_in_folder(&mut edited, "{11111111-2222-3333-4444-555555555555}", 0, 1);
        if let StartItem::Folder { items, .. } = &edited[0] {
            assert_eq!(items[0], "Some.Game!App");
        } else {
            panic!("expected folder at index 0");
        }
        let created = create_folder(&mut edited, "  Created  ", "Some.Game!App", "{new-1}".into());
        assert_eq!(created, "{new-1}");
        assert_eq!(folder_of(&edited, "Some.Game!App"), Some("{new-1}"));
        assert!(folders(&edited).iter().any(|(id, name)| id == "{new-1}" && name == "Created"));
        // Exact-case duplicate check.
        assert!(has_folder_name(&edited, "Created", None));
        assert!(!has_folder_name(&edited, "created", None));
        assert!(!has_folder_name(&edited, "Created", Some("{new-1}")));
        assert!(rename_folder(&mut edited, "{new-1}", "Renamed"));
        assert!(has_folder_name(&edited, "Renamed", None));
        // Delete and ungroup keeps apps pinned.
        delete_folder(&mut edited, "{new-1}", true);
        assert!(!has_folder_name(&edited, "Renamed", None));
        assert!(flatten(&edited).iter().any(|id| id == "Some.Game!App"));
        // Delete and unpin removes all apps inside.
        delete_folder(&mut edited, "{11111111-2222-3333-4444-555555555555}", false);
        assert!(!flatten(&edited).iter().any(|id| id == "steam://rungameid/3513350"));
        assert!(parse_layout("not json").is_empty());
    }
}
