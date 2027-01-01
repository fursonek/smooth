//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, vault, wins};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Are they seen on a light ground? Some apps have another picture for it.
pub static LIGHT: AtomicBool = AtomicBool::new(false);

/// Do full squares get round corners?
pub static ROUND: AtomicBool = AtomicBool::new(false);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<isize>) -> Option<Pixels> {
    // Windows cannot look into the pictures that were copied.
    let ours = |p, max| vault::ours(p).then(|| image::decode(&vault::read(p).ok()?, max).ok()).flatten();
    if let Some(p) = key.strip_prefix("preview:") {
        return ours(p, 256).or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix(BIG) {
        let big = crate::jobs::BIG;
        return ours(p, big).or_else(|| image::load(p, big).ok()).or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let round = |p| if ROUND.load(Relaxed) { image::round_off(p) } else { p };
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, SIZE.load(Relaxed).max(96) as u32).ok().map(round);
    }
    // Without an icon in the program Windows would only give a blank one.
    let own = window.filter(|_| matches!(ext.as_str(), "exe" | "lnk") && !apps::has_icon(key)).and_then(wins::icon);
    let app = || apps::icon(key, SIZE.load(Relaxed), LIGHT.load(Relaxed));
    own.or_else(app).or_else(|| apps::sender_icon(key)).or_else(|| window.and_then(wins::icon)).map(round)
}

const CACHE_MAGIC: &[u8; 4] = b"SMIC";
const CACHE_VER: u32 = 1;
const CACHE_MAX: usize = 400;

/// Only cache app/shortcut icons on disk; skip ephemeral tray, preview, wallpaper and notification face bitmaps.
pub fn cacheable(key: &str) -> bool {
    !key.is_empty() && !key.starts_with("tray:") && !key.starts_with("preview:") && !key.starts_with(BIG) && !key.starts_with("wall:") && !key.starts_with(FACE)
}

/// Read persisted icons from disk when the cached size/theme/rounding flags match the current display settings.
pub fn load_cache(path: &std::path::Path) -> Vec<(String, Pixels)> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    if bytes.len() < 18 || &bytes[0..4] != CACHE_MAGIC {
        return vec![];
    }
    let u32_at = |at: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)) };
    if u32_at(4) != Some(CACHE_VER) || u32_at(8) != Some(SIZE.load(Relaxed) as u32) || bytes[12] != LIGHT.load(Relaxed) as u8 || bytes[13] != ROUND.load(Relaxed) as u8 {
        return vec![];
    }
    let count = u32_at(14).unwrap_or(0).min(CACHE_MAX as u32) as usize;
    let mut pos = 18;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let Some(klen) = u32_at(pos).map(|n| n as usize) else { break };
        pos += 4;
        let Some(kbytes) = bytes.get(pos..pos + klen) else { break };
        let Ok(key) = std::str::from_utf8(kbytes) else { break };
        pos += klen;
        let (Some(w), Some(h), Some(blen)) = (u32_at(pos), u32_at(pos + 4), u32_at(pos + 8).map(|n| n as usize)) else { break };
        pos += 12;
        let Some(bgra) = bytes.get(pos..pos + blen) else { break };
        pos += blen;
        if w > 0 && h > 0 && blen == (w as usize).saturating_mul(h as usize).saturating_mul(4) {
            out.push((key.to_string(), Pixels { w, h, bgra: bgra.to_vec() }));
        }
    }
    out
}

/// Serialize cached app icons into a compact binary blob for atomic background persistence.
pub fn encode_cache<'a>(entries: impl Iterator<Item = (&'a str, u32, u32, &'a [u8])>) -> Vec<u8> {
    let items: Vec<_> = entries.filter(|(k, w, h, b)| cacheable(k) && *w > 0 && *h > 0 && b.len() == (*w as usize) * (*h as usize) * 4).take(CACHE_MAX).collect();
    let total: usize = 18 + items.iter().map(|(k, _, _, b)| 16 + k.len() + b.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(CACHE_MAGIC);
    out.extend_from_slice(&CACHE_VER.to_le_bytes());
    out.extend_from_slice(&(SIZE.load(Relaxed) as u32).to_le_bytes());
    out.push(LIGHT.load(Relaxed) as u8);
    out.push(ROUND.load(Relaxed) as u8);
    out.extend_from_slice(&(items.len() as u32).to_le_bytes());
    for (k, w, h, b) in items {
        out.extend_from_slice(&(k.len() as u32).to_le_bytes());
        out.extend_from_slice(k.as_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
    }
    out
}
