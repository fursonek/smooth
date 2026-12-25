//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

// Packaged applications can return a generic file icon instead of the service logo.
// The same key is used in the bar and the expanded panel.
const CODEX_DARK: &str = "provider:codex-dark";
const CODEX_LIGHT: &str = "provider:codex-light";
const AGY: &str = "provider:antigravity";

pub fn provider(maker: &str, dark: bool) -> Option<&'static str> {
    match maker {
        "Antigravity" => Some(AGY),
        "Codex" => Some(if dark { CODEX_DARK } else { CODEX_LIGHT }),
        _ => None,
    }
}

/// Read the current installation's assets on the icon worker. No app icons are bundled.
fn codex_logo(dark: bool) -> Option<Pixels> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::PackageManager;

    let packages = PackageManager::new().ok()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from("OpenAI.Codex_2p2nqsd0c76g0")).ok()?;
    let suffix = if dark { "unplated" } else { "lightunplated" };
    let logo = format!(r"assets\Square44x44Logo.targetsize-256_altform-{suffix}.png");
    packages.into_iter().find_map(|pkg| {
        let dir = std::path::PathBuf::from(pkg.InstalledPath().ok()?.to_string_lossy());
        image::load(dir.join(&logo).to_str()?, 64).ok()
    })
}

fn antigravity_logo() -> Option<Pixels> {
    let local = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let icon = local.join(r"Programs\antigravity\resources\app.asar.unpacked\icon.ico");
    image::load(icon.to_str()?, 64).ok()
}

/// Slow; runs on a worker thread.
pub fn load(key: &str) -> Option<Pixels> {
    match key {
        CODEX_DARK | CODEX_LIGHT => return codex_logo(key == CODEX_DARK),
        AGY => return antigravity_logo(),
        _ => {}
    }
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, crate::jobs::BIG).ok().or_else(|| apps::preview(p, 256));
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
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, 96).ok();
    }
    apps::icon(key, SIZE.load(Relaxed)).or_else(|| apps::sender_icon(key))
}
