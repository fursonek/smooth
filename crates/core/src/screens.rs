//! Choosing which connected monitors show the bar, without asking Windows.
use crate::config::Bar;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenInfo {
    pub key: String,
    pub aliases: Vec<String>,
    pub device: String,
    pub label: String,
    pub primary: bool,
    pub internal: bool,
    pub w: i32,
    pub h: i32,
}

/// Raw active display path target reported by the OS for one GDI source (`\\.\DISPLAY1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawTarget {
    pub gdi_device: String,
    pub device_path: String,
    pub friendly_name: String,
    pub internal: bool,
    pub available: bool,
}

/// Deterministic identity resolved for one logical GDI monitor across active/cloned targets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub key: String,
    pub aliases: Vec<String>,
    pub label: String,
    pub internal: bool,
}

/// Strips Win32 device prefixes (`\\?\`, `\??\`, `\\.\`) and surrounding whitespace.
pub fn strip_device(s: &str) -> &str {
    let s = s.trim();
    for p in [r"\\?\", r"\??\", r"\\.\"] {
        if let Some(rest) = s.strip_prefix(p) {
            return rest.trim();
        }
    }
    s
}

fn clean_device_path(path: &str) -> &str {
    let s = strip_device(path);
    match s.rsplit_once("#{") {
        Some((head, guid)) if guid.ends_with('}') => head.trim(),
        _ => s,
    }
}

/// Extracts a reboot-stable hardware identifier from `monitorDevicePath`
/// (e.g. `\\?\DISPLAY#DEL4259#5&1a2b3c4d&0&UID4352#{e6f07b5f-...}` →
/// `DISPLAY#DEL4259#5&1a2b3c4d&0&UID4352`), falling back to the GDI device name (`DISPLAY1`).
pub fn hardware_key(device_path: &str, gdi_device: &str) -> String {
    let cleaned = clean_device_path(device_path);
    if !cleaned.is_empty() {
        cleaned.to_string()
    } else {
        strip_device(gdi_device).to_string()
    }
}

/// Resolves primary identity and clone aliases for `gdi_device`, preferring `available` targets
/// with non-empty hardware paths in a deterministic order independent of OS enumeration order.
pub fn resolve_targets(gdi_device: &str, targets: &[RawTarget]) -> ResolvedTarget {
    let want = strip_device(gdi_device);
    let mut matching: Vec<&RawTarget> = targets.iter().filter(|t| !want.is_empty() && eq_ci(strip_device(&t.gdi_device), want)).collect();
    if matching.is_empty() {
        return ResolvedTarget { key: hardware_key("", gdi_device), ..Default::default() };
    }
    matching.sort_by(|a, b| {
        let pa = clean_device_path(&a.device_path);
        let pb = clean_device_path(&b.device_path);
        b.available
            .cmp(&a.available)
            .then_with(|| (!pb.is_empty()).cmp(&!pa.is_empty()))
            .then_with(|| pa.to_lowercase().cmp(&pb.to_lowercase()))
            .then_with(|| a.friendly_name.trim().to_lowercase().cmp(&b.friendly_name.trim().to_lowercase()))
            .then_with(|| b.internal.cmp(&a.internal))
    });
    let any_available = matching.iter().any(|t| t.available);
    let pool: Vec<&RawTarget> = matching.into_iter().filter(|t| !any_available || t.available).collect();
    let first = pool[0];
    let key = hardware_key(&first.device_path, gdi_device);
    let label = pool.iter().map(|t| t.friendly_name.trim()).find(|l| !l.is_empty()).unwrap_or("").to_string();
    let internal = first.internal;
    let mut aliases: Vec<String> = pool.iter().skip(1).map(|t| clean_device_path(&t.device_path).to_string()).filter(|k| !k.is_empty() && !eq_ci(k, &key)).collect();
    clean_list(&mut aliases);
    ResolvedTarget { key, aliases, label, internal }
}

/// Ensures every connected monitor has a distinct key even if a virtual display driver reports
/// the same `monitorDevicePath` for multiple heads.
pub fn ensure_unique_keys(keys: &mut [String], devices: &[String]) {
    let counts: Vec<usize> = keys
        .iter()
        .map(|k| {
            let low = k.to_lowercase();
            keys.iter().filter(|other| !low.is_empty() && other.to_lowercase() == low).count()
        })
        .collect();
    for ((k, count), dev) in keys.iter_mut().zip(counts).zip(devices) {
        let dev = strip_device(dev);
        if count > 1 && !dev.is_empty() {
            *k = format!("{k}#{dev}");
        }
    }
}

/// Stable identifier used to address `all[index]` in actions and saved config.
pub fn screen_id(s: &ScreenInfo, index: usize) -> String {
    let k = s.key.trim();
    if !k.is_empty() {
        return k.to_string();
    }
    let dev = strip_device(&s.device);
    if !dev.is_empty() {
        dev.to_string()
    } else {
        (index + 1).to_string()
    }
}

/// Resolves a live monitor index by stable action target (`key` or GDI device).
pub fn find_screen(all: &[ScreenInfo], target: &str) -> Option<usize> {
    let q = target.trim();
    if q.is_empty() {
        return None;
    }
    all.iter().enumerate().position(|(i, s)| eq_ci(&screen_id(s, i), q) || (!strip_device(&s.device).is_empty() && eq_ci(strip_device(&s.device), strip_device(q))))
}

/// Trims entries, drops empty ones, and deduplicates case-insensitively while preserving order.
pub fn clean_list(list: &mut Vec<String>) {
    let mut seen = Vec::<String>::new();
    *list = std::mem::take(list)
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .filter(|s| {
            let low = s.to_lowercase();
            if seen.contains(&low) {
                false
            } else {
                seen.push(low);
                true
            }
        })
        .collect();
}

/// Human-readable titles for each monitor, numbering identical names (`DELL U2723QE (1)`, `(2)`)
/// and falling back to `built_in` or `{display} {n}` when EDID has no friendly name.
pub fn titles(all: &[ScreenInfo], built_in: &str, display: &str) -> Vec<String> {
    let bases: Vec<String> = all
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let lbl = s.label.trim();
            if !lbl.is_empty() {
                lbl.to_string()
            } else if s.internal {
                built_in.to_string()
            } else if display.is_empty() {
                (i + 1).to_string()
            } else {
                format!("{display} {}", i + 1)
            }
        })
        .collect();
    let lowers: Vec<String> = bases.iter().map(|b| b.to_lowercase()).collect();
    let mut out = Vec::with_capacity(bases.len());
    for (i, base) in bases.iter().enumerate() {
        let total = lowers.iter().filter(|l| !l.is_empty() && **l == lowers[i]).count();
        if total > 1 {
            let nth = lowers[..=i].iter().filter(|l| **l == lowers[i]).count();
            out.push(format!("{base} ({nth})"));
        } else {
            out.push(base.clone());
        }
    }
    out
}

fn eq_ci(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

fn is_display_tag(s: &str) -> bool {
    s.len() > 7 && s.as_bytes()[..7].eq_ignore_ascii_case(b"DISPLAY") && s.as_bytes()[7..].iter().all(u8::is_ascii_digit)
}

fn matches_key(q: &str, candidate: &str, dev: &str) -> bool {
    let c = candidate.trim();
    if c.is_empty() {
        return false;
    }
    if eq_ci(q, c) || eq_ci(clean_device_path(q), c) {
        return true;
    }
    // A virtual display saved as `K#DISPLAY2` while two heads shared `K` still matches `DISPLAY2`
    // when `DISPLAY1` disconnects and `DISPLAY2` reverts to unsuffixed `K`, without matching `DISPLAY1`.
    if let Some((head, tail)) = q.rsplit_once('#') {
        let tail = strip_device(tail);
        if is_display_tag(tail) && !dev.is_empty() && eq_ci(head.trim(), c) && eq_ci(tail, dev) {
            return true;
        }
    }
    false
}

fn matches_entry(raw: &str, index: usize, s: &ScreenInfo, disambiguated: &str) -> bool {
    let q = raw.trim();
    if q.is_empty() {
        return false;
    }
    let dev = strip_device(&s.device);
    if matches_key(q, &s.key, dev) || s.aliases.iter().any(|a| matches_key(q, a, dev)) {
        return true;
    }
    if !dev.is_empty() && eq_ci(strip_device(q), dev) {
        return true;
    }
    if q.eq_ignore_ascii_case("primary") && s.primary {
        return true;
    }
    if q.bytes().all(|b| b.is_ascii_digit()) && q.parse::<usize>().ok() == Some(index + 1) {
        return true;
    }
    let lbl = s.label.trim();
    !lbl.is_empty() && (eq_ci(q, lbl) || (!disambiguated.is_empty() && eq_ci(q, disambiguated)))
}

/// Selects monitor indices for a `SMOOTH_SCREEN` bitmask (`0` delegates to `bar.select_screens`).
/// Falls back to the primary monitor if a non-zero bitmask matches none of the connected screens.
pub fn select_for_run(bar: &Bar, all: &[ScreenInfo], mask: u32) -> Vec<usize> {
    if all.is_empty() {
        return vec![];
    }
    if mask == 0 {
        return bar.select_screens(all);
    }
    let picked: Vec<usize> = (0..all.len()).filter(|&n| n < 32 && (mask >> n) & 1 == 1).collect();
    if picked.is_empty() {
        vec![all.iter().position(|s| s.primary).unwrap_or(0)]
    } else {
        picked
    }
}

impl Bar {
    /// Indices into `all` that should show the bar. Falls back to the primary screen without
    /// mutating `self.screens` when none of the configured screens are currently connected.
    pub fn select_screens(&self, all: &[ScreenInfo]) -> Vec<usize> {
        if all.is_empty() {
            return vec![];
        }
        if self.all_screens {
            return (0..all.len()).collect();
        }
        let fallback = || vec![all.iter().position(|s| s.primary).unwrap_or(0)];
        if self.screens.is_empty() {
            return fallback();
        }
        let disambig = titles(all, "", "");
        let picked: Vec<usize> = (0..all.len()).filter(|&i| self.screens.iter().any(|e| matches_entry(e, i, &all[i], &disambig[i]))).collect();
        if picked.is_empty() {
            fallback()
        } else {
            picked
        }
    }

    /// Toggles `all[index]` in the chosen screen set, refusing to turn off the last active screen.
    /// Returns `true` when the selection changed, `false` when refused or out of range.
    /// Disconnected saved entries (matching no currently connected screen) are preserved.
    pub fn toggle_screen(&mut self, all: &[ScreenInfo], index: usize) -> bool {
        if index >= all.len() {
            return false;
        }
        let mut active = self.select_screens(all);
        if let Some(pos) = active.iter().position(|&i| i == index) {
            if active.len() <= 1 {
                return false;
            }
            active.remove(pos);
        } else {
            active.push(index);
            active.sort_unstable();
        }
        let disambig = titles(all, "", "");
        let mut keys = Vec::new();
        if self.all_screens {
            for &i in &active {
                keys.push(screen_id(&all[i], i));
            }
        } else {
            let safe_active: Vec<&String> = self
                .screens
                .iter()
                .filter(|e| {
                    let mut matched_any = false;
                    for k in 0..all.len() {
                        if matches_entry(e, k, &all[k], &disambig[k]) {
                            if !active.contains(&k) {
                                return false;
                            }
                            matched_any = true;
                        }
                    }
                    matched_any
                })
                .collect();
            for &i in &active {
                let mut covered = false;
                for &e in &safe_active {
                    if matches_entry(e, i, &all[i], &disambig[i]) {
                        keys.push(e.clone());
                        covered = true;
                    }
                }
                if !covered {
                    keys.push(screen_id(&all[i], i));
                }
            }
            for e in &self.screens {
                if !(0..all.len()).any(|k| matches_entry(e, k, &all[k], &disambig[k])) {
                    keys.push(e.clone());
                }
            }
        }
        clean_list(&mut keys);
        self.screens = keys;
        self.all_screens = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_three() -> Vec<ScreenInfo> {
        vec![
            ScreenInfo {
                key: "DISPLAY#DEL4259#5&1a2b3c4d&0&UID4352".into(),
                device: r"\\.\DISPLAY1".into(),
                label: "DELL U2723QE".into(),
                primary: true,
                internal: false,
                w: 2560,
                h: 1440,
                ..Default::default()
            },
            ScreenInfo {
                key: "DISPLAY#GSM5BBF#5&1a2b3c4d&0&UID4356".into(),
                device: r"\\.\DISPLAY2".into(),
                label: "LG UltraGear".into(),
                primary: false,
                internal: false,
                w: 1920,
                h: 1080,
                ..Default::default()
            },
            ScreenInfo {
                key: "DISPLAY#BOE0A1F#4&2f8e9d10&0&UID8388688".into(),
                device: r"\\.\DISPLAY3".into(),
                label: String::new(),
                primary: false,
                internal: true,
                w: 1920,
                h: 1200,
                ..Default::default()
            },
        ]
    }

    #[test]
    fn backwards_compatible_defaults() {
        let all = sample_three();
        let mut bar = Bar::default();
        assert_eq!(bar.select_screens(&[]), Vec::<usize>::new());
        assert_eq!(bar.select_screens(&all), vec![0, 1, 2]);
        bar.all_screens = false;
        assert_eq!(bar.select_screens(&all), vec![0]);
    }

    #[test]
    fn matches_by_key_device_index_label_and_primary() {
        let all = sample_three();
        let pick = |entry: &str| {
            let bar = Bar { all_screens: false, screens: vec![entry.into()], ..Bar::default() };
            bar.select_screens(&all)
        };
        assert_eq!(pick("display#gsm5bbf#5&1a2b3c4d&0&uid4356"), vec![1]);
        assert_eq!(pick(r"\\?\DISPLAY#GSM5BBF#5&1a2b3c4d&0&UID4356#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}"), vec![1]);
        assert_eq!(pick("DISPLAY2"), vec![1]);
        assert_eq!(pick(r"\\.\display2"), vec![1]);
        assert_eq!(pick("2"), vec![1]);
        assert_eq!(pick("lg ultragear"), vec![1]);
        assert_eq!(pick("PRIMARY"), vec![0]);

        let subset = Bar { all_screens: false, screens: vec!["2".into(), "DISPLAY3".into()], ..Bar::default() };
        assert_eq!(subset.select_screens(&all), vec![1, 2]);
    }

    #[test]
    fn hotplug_fallback_preserves_saved_screens() {
        let all = sample_three();
        let mut laptop = all[2].clone();
        laptop.primary = true;
        let laptop_only = vec![laptop];
        let bar = Bar { all_screens: false, screens: vec![all[1].key.clone()], ..Bar::default() };

        // Undocked: external monitor is gone, so the laptop display gets the bar without erasing config.
        assert_eq!(bar.select_screens(&laptop_only), vec![0]);
        assert_eq!(bar.screens, vec![all[1].key.clone()]);

        // Reconnected: non-primary external monitor (index 1) gets the bar back automatically.
        assert_eq!(bar.select_screens(&all), vec![1]);
    }

    #[test]
    fn toggling_while_undocked_preserves_disconnected_monitors() {
        let a = ScreenInfo { key: "KEY_A".into(), device: r"\\.\DISPLAY1".into(), label: String::new(), primary: true, internal: true, w: 1920, h: 1200, ..Default::default() };
        let b = ScreenInfo { key: "KEY_B".into(), device: r"\\.\DISPLAY2".into(), label: "Desk Dell".into(), primary: false, internal: false, w: 2560, h: 1440, ..Default::default() };
        let c = ScreenInfo { key: "KEY_C".into(), device: r"\\.\DISPLAY2".into(), label: "Portable".into(), primary: false, internal: false, w: 1920, h: 1080, ..Default::default() };

        // At desk: select only B.
        let mut bar = Bar { all_screens: false, screens: vec![b.key.clone()], ..Bar::default() };
        assert_eq!(bar.select_screens(&[a.clone(), b.clone()]), vec![1]);

        // Undock B, connect portable C: fallback puts bar on A.
        let on_road = vec![a.clone(), c.clone()];
        assert_eq!(bar.select_screens(&on_road), vec![0]);

        // Enable C, then disable A while on the road.
        assert!(bar.toggle_screen(&on_road, 1));
        assert_eq!(bar.select_screens(&on_road), vec![0, 1]);
        assert!(bar.toggle_screen(&on_road, 0));
        assert_eq!(bar.select_screens(&on_road), vec![1]);
        assert!(bar.screens.contains(&"KEY_B".to_string()));

        // Return to desk (A + B connected, C unplugged): B is still remembered and selected!
        assert_eq!(bar.select_screens(&[a, b]), vec![1]);
    }

    #[test]
    fn toggle_never_leaves_zero_screens() {
        let all = sample_three();
        let mut bar = Bar { all_screens: false, screens: vec![], ..Bar::default() };
        assert_eq!(bar.select_screens(&all), vec![0]);

        // Sole active screen cannot be turned off.
        assert!(!bar.toggle_screen(&all, 0));
        assert_eq!(bar.select_screens(&all), vec![0]);
        assert!(bar.screens.is_empty());

        // Turn on second screen, then turn off first screen.
        assert!(bar.toggle_screen(&all, 1));
        assert!(!bar.all_screens);
        assert_eq!(bar.select_screens(&all), vec![0, 1]);
        assert_eq!(bar.screens, vec![all[0].key.clone(), all[1].key.clone()]);

        assert!(bar.toggle_screen(&all, 0));
        assert_eq!(bar.select_screens(&all), vec![1]);
        assert_eq!(bar.screens, vec![all[1].key.clone()]);

        // Now screen 1 is the sole active screen and refuses to turn off; out-of-range returns false.
        assert!(!bar.toggle_screen(&all, 1));
        assert!(!bar.toggle_screen(&all, 99));
        assert_eq!(bar.select_screens(&all), vec![1]);
    }

    #[test]
    fn disambiguates_identical_models_and_names_fallbacks() {
        let monitors = vec![
            ScreenInfo { key: "K1".into(), device: "DISPLAY1".into(), label: "DELL U2723QE".into(), primary: true, internal: false, w: 2560, h: 1440, ..Default::default() },
            ScreenInfo { key: "K2".into(), device: "DISPLAY2".into(), label: "DELL U2723QE".into(), primary: false, internal: false, w: 2560, h: 1440, ..Default::default() },
            ScreenInfo { key: "K3".into(), device: "DISPLAY3".into(), label: "  ".into(), primary: false, internal: true, w: 1920, h: 1200, ..Default::default() },
            ScreenInfo { key: "K4".into(), device: "DISPLAY4".into(), label: String::new(), primary: false, internal: false, w: 1920, h: 1080, ..Default::default() },
        ];
        assert_eq!(titles(&monitors, "Built-in display", "Display"), vec!["DELL U2723QE (1)", "DELL U2723QE (2)", "Built-in display", "Display 4"]);
        let second_dell = Bar { all_screens: false, screens: vec!["DELL U2723QE (2)".into()], ..Bar::default() };
        assert_eq!(second_dell.select_screens(&monitors), vec![1]);
        let mut both_dells = Bar { all_screens: false, screens: vec!["DELL U2723QE".into()], ..Bar::default() };
        assert_eq!(both_dells.select_screens(&monitors), vec![0, 1]);
        assert!(both_dells.toggle_screen(&monitors, 0));
        assert_eq!(both_dells.screens, vec!["K2"]);
        assert_eq!(both_dells.select_screens(&monitors), vec![1]);
    }

    #[test]
    fn extracts_hardware_keys_and_handles_duplicate_to_single_transition() {
        assert_eq!(hardware_key(r"\\?\DISPLAY#DEL4259#5&1a2b3c4d&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}", r"\\.\DISPLAY1"), "DISPLAY#DEL4259#5&1a2b3c4d&0&UID4352");
        assert_eq!(hardware_key(r"\??\DISPLAY#DEL4259#5&1a2b3c4d&0&UID4356#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}", r"\\.\DISPLAY2"), "DISPLAY#DEL4259#5&1a2b3c4d&0&UID4356");
        assert_eq!(hardware_key("", r"\\.\DISPLAY2"), "DISPLAY2");
        assert_eq!(hardware_key(r"\\?\#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}", r"\\.\DISPLAY3"), "DISPLAY3");
        assert_eq!(hardware_key(r"\\?\DISPLAY#ODD#{unclosed", r"\\.\DISPLAY1"), "DISPLAY#ODD#{unclosed");

        // Two virtual heads sharing the same hardware path get `#DISPLAYn` suffixes.
        let mut keys = vec!["DISPLAY#VDD#1".to_string(), "DISPLAY#VDD#1".to_string()];
        let devs = vec![r"\\.\DISPLAY1".to_string(), r"\\.\DISPLAY2".to_string()];
        ensure_unique_keys(&mut keys, &devs);
        assert_eq!(keys, vec!["DISPLAY#VDD#1#DISPLAY1", "DISPLAY#VDD#1#DISPLAY2"]);

        let two_virtual = vec![
            ScreenInfo { key: keys[0].clone(), device: devs[0].clone(), primary: true, w: 1920, h: 1080, ..Default::default() },
            ScreenInfo { key: keys[1].clone(), device: devs[1].clone(), primary: false, w: 1920, h: 1080, ..Default::default() },
        ];
        let bar = Bar { all_screens: false, screens: vec!["DISPLAY#VDD#1#DISPLAY2".into()], ..Bar::default() };
        assert_eq!(bar.select_screens(&two_virtual), vec![1]);

        // When `DISPLAY1` disconnects, surviving `DISPLAY2` reverts to unsuffixed `DISPLAY#VDD#1`
        // and still matches `DISPLAY#VDD#1#DISPLAY2`.
        let survivor_display2 = vec![
            ScreenInfo { key: "DISPLAY#LAPTOP#1".into(), device: r"\\.\DISPLAY3".into(), primary: true, internal: true, w: 1920, h: 1200, ..Default::default() },
            ScreenInfo { key: "DISPLAY#VDD#1".into(), device: r"\\.\DISPLAY2".into(), primary: false, w: 1920, h: 1080, ..Default::default() },
        ];
        assert_eq!(bar.select_screens(&survivor_display2), vec![1]);

        // Conversely, if `DISPLAY2` disconnected and `DISPLAY1` is the survivor, `DISPLAY#VDD#1#DISPLAY2`
        // must NOT match `DISPLAY1` (falls back to primary index 0 instead of wrongly selecting index 1).
        let survivor_display1 = vec![
            ScreenInfo { key: "DISPLAY#LAPTOP#1".into(), device: r"\\.\DISPLAY3".into(), primary: true, internal: true, w: 1920, h: 1200, ..Default::default() },
            ScreenInfo { key: "DISPLAY#VDD#1".into(), device: r"\\.\DISPLAY1".into(), primary: false, w: 1920, h: 1080, ..Default::default() },
        ];
        assert_eq!(bar.select_screens(&survivor_display1), vec![0]);
    }

    #[test]
    fn resolves_clone_targets_deterministically_and_prefers_available() {
        let targets = vec![
            RawTarget { gdi_device: r"\\.\DISPLAY1".into(), device_path: r"\\?\DISPLAY#OLD#1#{e6f07b5f-1111}".into(), friendly_name: "Stale".into(), internal: false, available: false },
            RawTarget { gdi_device: r"\\.\DISPLAY1".into(), device_path: r"\\?\DISPLAY#PRJ9#2#{e6f07b5f-2222}".into(), friendly_name: "Projector".into(), internal: false, available: true },
            RawTarget { gdi_device: r"\\.\DISPLAY1".into(), device_path: r"\\?\DISPLAY#BOE1#3#{e6f07b5f-3333}".into(), friendly_name: String::new(), internal: true, available: true },
        ];
        let mut reversed = targets.clone();
        reversed.reverse();

        let r1 = resolve_targets(r"\\.\DISPLAY1", &targets);
        let r2 = resolve_targets(r"\\.\DISPLAY1", &reversed);
        assert_eq!(r1, r2);
        assert_eq!(r1.key, "DISPLAY#BOE1#3");
        assert_eq!(r1.aliases, vec!["DISPLAY#PRJ9#2"]);
        assert_eq!(r1.label, "Projector");
        assert!(r1.internal);

        // Saved preference for either clone target matches the cloned logical screen.
        let cloned = vec![
            ScreenInfo { key: "DISPLAY#OTHER#0".into(), device: r"\\.\DISPLAY2".into(), primary: true, w: 1920, h: 1080, ..Default::default() },
            ScreenInfo { key: r1.key.clone(), aliases: r1.aliases.clone(), device: r"\\.\DISPLAY1".into(), label: r1.label.clone(), primary: false, internal: r1.internal, w: 1920, h: 1080 },
        ];
        let mut saved_projector = Bar { all_screens: false, screens: vec!["DISPLAY#PRJ9#2".into()], ..Bar::default() };
        assert_eq!(saved_projector.select_screens(&cloned), vec![1]);

        // Toggling an unrelated monitor `C` while laptop (`BOE1`) and projector (`PRJ9`) are cloned
        // preserves `"DISPLAY#PRJ9#2"` rather than overwriting it with canonical `"DISPLAY#BOE1#3"`,
        // so uncloning back into 3 separate displays selects Projector + C (NOT Laptop).
        let cloned_with_c = vec![
            ScreenInfo { key: r1.key.clone(), aliases: r1.aliases.clone(), device: r"\\.\DISPLAY1".into(), label: r1.label.clone(), primary: true, internal: r1.internal, w: 1920, h: 1080 },
            ScreenInfo { key: "DISPLAY#MONC#9".into(), device: r"\\.\DISPLAY2".into(), label: "Monitor C".into(), primary: false, w: 2560, h: 1440, ..Default::default() },
        ];
        assert!(saved_projector.toggle_screen(&cloned_with_c, 1));
        assert_eq!(saved_projector.screens, vec!["DISPLAY#PRJ9#2", "DISPLAY#MONC#9"]);

        let uncloned = vec![
            ScreenInfo { key: "DISPLAY#BOE1#3".into(), device: r"\\.\DISPLAY1".into(), primary: true, internal: true, w: 1920, h: 1200, ..Default::default() },
            ScreenInfo { key: "DISPLAY#PRJ9#2".into(), device: r"\\.\DISPLAY2".into(), label: "Projector".into(), primary: false, w: 1920, h: 1080, ..Default::default() },
            ScreenInfo { key: "DISPLAY#MONC#9".into(), device: r"\\.\DISPLAY3".into(), label: "Monitor C".into(), primary: false, w: 2560, h: 1440, ..Default::default() },
        ];
        assert_eq!(saved_projector.select_screens(&uncloned), vec![1, 2]);
    }

    #[test]
    fn run_bitmask_falls_back_when_out_of_range_and_guards_shift() {
        let all = sample_three();
        let bar = Bar::default();
        assert_eq!(select_for_run(&bar, &[], 0b10), Vec::<usize>::new());
        assert_eq!(select_for_run(&bar, &all, 0b010), vec![1]);
        assert_eq!(select_for_run(&bar, &all, 1 << 9), vec![0]);

        let many: Vec<ScreenInfo> = (0..35).map(|i| ScreenInfo { key: format!("K{i}"), device: format!("DISPLAY{}", i + 1), primary: i == 0, w: 1920, h: 1080, ..Default::default() }).collect();
        assert_eq!(select_for_run(&bar, &many, 1 << 31), vec![31]);
    }
}
