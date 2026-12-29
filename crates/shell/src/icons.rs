//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, wins};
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
const CLAUDE: &str = "provider:claude";
const AGY: &str = "provider:antigravity";
const TRIPO: &str = "provider:tripo-studio";
const SKYDIVE: &str = "OpenAI.Codex_2p2nqsd0c76g0!Skydive";

pub fn provider(maker: &str, dark: bool) -> Option<&'static str> {
    match maker {
        "Claude" => Some(CLAUDE),
        "Antigravity" => Some(AGY),
        "Tripo Studio" => Some(TRIPO),
        "Codex" => Some(if dark { CODEX_DARK } else { CODEX_LIGHT }),
        _ => None,
    }
}

/// Skydive and ChatGPT share an MSIX package but have different application assets.
fn package_logo(family: &str, relative: &str, size: u32) -> Option<Pixels> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::PackageManager;

    let packages = PackageManager::new().ok()?.FindPackagesByUserSecurityIdPackageFamilyName(&HSTRING::new(), &HSTRING::from(family)).ok()?;
    packages.into_iter().find_map(|pkg| {
        let dir = std::path::PathBuf::from(pkg.InstalledPath().ok()?.to_string_lossy());
        image::load(dir.join(relative).to_str()?, size).ok()
    })
}

fn is_skydive(key: &str) -> bool {
    key.eq_ignore_ascii_case(SKYDIVE) || key.rsplit_once('\\').is_some_and(|(dir, name)| name.eq_ignore_ascii_case("Skydive.exe") && dir.to_ascii_lowercase().ends_with(r"\app\resources\skydive"))
}

fn antigravity_logo() -> Option<Pixels> {
    let local = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let icon = local.join(r"Programs\antigravity\resources\app.asar.unpacked\icon.ico");
    image::load(icon.to_str()?, 64).ok()
}

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<isize>) -> Option<Pixels> {
    match key {
        CLAUDE => {
            return package_logo("Claude_pzs8sxrjxfjjc", r"assets\Square44x44Logo.targetsize-256_altform-unplated.png", 64)
                .or_else(|| apps::icon("Claude_pzs8sxrjxfjjc!Claude", 64));
        }
        CODEX_DARK | CODEX_LIGHT => {
            let suffix = if key == CODEX_DARK { "unplated" } else { "lightunplated" };
            return package_logo("OpenAI.Codex_2p2nqsd0c76g0", &format!(r"assets\Square44x44Logo.targetsize-256_altform-{suffix}.png"), 64);
        }
        // Original favicon from https://studio.tripo3d.com/logo-48x48.png
        TRIPO => return image::decode(include_bytes!("../assets/tripo-studio.png"), 48).ok(),
        _ if is_skydive(key) => {
            if let Some(p) = package_logo("OpenAI.Codex_2p2nqsd0c76g0", r"app\resources\skydive\Square44x44Logo.targetsize-256_altform-unplated.png", SIZE.load(Relaxed) as u32) {
                return Some(p);
            }
        }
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
    // Without an icon in the program Windows would only give a blank one.
    let own = window.filter(|_| ext == "exe" && !apps::has_icon(key)).and_then(wins::icon);
    own.or_else(|| apps::icon(key, SIZE.load(Relaxed))).or_else(|| apps::sender_icon(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_keys_stay_distinct() {
        assert_eq!(provider("Claude", true), Some(CLAUDE));
        assert_eq!(provider("Claude", false), Some(CLAUDE));
        assert_ne!(CLAUDE, AGY);
        assert_eq!(provider("Codex", true), Some(CODEX_DARK));
        assert_eq!(provider("Codex", false), Some(CODEX_LIGHT));
        assert_eq!(provider("Antigravity", true), Some(AGY));
        assert_eq!(provider("Tripo Studio", true), Some(TRIPO));
        assert_eq!(provider("Tripo Studio", false), Some(TRIPO));
        assert!(is_skydive(SKYDIVE));
        assert!(is_skydive(r"C:\WindowsApps\OpenAI.Codex_version\app\resources\skydive\Skydive.exe"));
        assert!(!is_skydive("OpenAI.Codex_2p2nqsd0c76g0!App"));
        assert!(!is_skydive(r"C:\Games\Skydive.exe"));
        assert!(!is_skydive(CODEX_DARK));
    }
}
