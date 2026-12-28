//! Organizing installed apps for Start: hiding system/shortcut clutter, removing exact
//! duplicate tiles, and sorting apps into clean categories. Pure logic, no OS code.
use crate::removal::Remove;
use std::collections::HashMap;

/// Categories shown as filter pills and section headers in Start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Category {
    #[default]
    All,
    Creative,
    Browsers,
    Social,
    Dev,
    Work,
    Games,
    Tools,
    Other,
}

impl Category {
    /// Every concrete category in display order (excluding `All`).
    pub const GROUPS: [Category; 8] = [Category::Creative, Category::Browsers, Category::Social, Category::Dev, Category::Work, Category::Games, Category::Tools, Category::Other];

    /// The English translation key for this category.
    pub fn key(self) -> &'static str {
        match self {
            Category::All => "All",
            Category::Creative => "Creative",
            Category::Browsers => "Browsers",
            Category::Social => "Social",
            Category::Dev => "Dev",
            Category::Work => "Work",
            Category::Games => "Games",
            Category::Tools => "Tools",
            Category::Other => "Other",
        }
    }
}

/// Minimal description of a discovered app for filtering and grouping.
#[derive(Clone, Copy, Debug)]
pub struct AppInfo<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub target: &'a str,
    pub remove: &'a Remove,
}

/// Everyday Windows apps worth keeping visible even though Windows marks them non-removable.
const KEEP_SYSTEM_NAMES: &[&str] = &[
    "settings",
    "file explorer",
    "explorer",
    "notepad",
    "calculator",
    "paint",
    "terminal",
    "windows terminal",
    "snipping tool",
    "photos",
    "clock",
    "sticky notes",
    "camera",
    "media player",
    "microsoft store",
    "microsoft edge",
    "task manager",
    "weather",
    "sound recorder",
    "phone link",
    "calendar",
    "mail",
    "maps",
    "clipchamp",
    "whiteboard",
    "microsoft journal",
    "windows security",
    "copilot",
];

/// Exact lowercase names of Windows system/admin utilities kept out of the main Apps grid
/// (shown in the dedicated `System` tab instead).
const SYSTEM_UTILITY_EXACT: &[&str] = &[
    "wsl",
    "wsl settings",
    "run",
    "command prompt",
    "services",
    "quick assist",
    "voice access",
    "live captions",
    "narrator",
    "magnifier",
    "on-screen keyboard",
    "steps recorder",
    "character map",
    "disk cleanup",
    "event viewer",
    "computer management",
    "component services",
    "resource monitor",
    "performance monitor",
    "task scheduler",
    "system configuration",
    "system information",
    "registry editor",
    "recovery drive",
    "print management",
    "local security policy",
    "windows tools",
    "windows backup",
    "windows sandbox",
    "windows memory diagnostic",
    "windows media player legacy",
    "windows powershell",
    "windows powershell ise",
    "windows defender firewall with advanced security",
    "defragment and optimize drives",
    "iscsi initiator",
    "odbc data sources (64-bit)",
    "control panel",
    "remote desktop connection",
    "wordpad",
];

/// Exact lowercase names that are always junk (excluded from both Apps and System).
const JUNK_EXACT: &[&str] = &[
    "uninstall",
    "tips",
    "get help",
    "get started",
    "feedback hub",
    "windows powershell (x86)",
    "windows powershell ise (x86)",
    "odbc data sources (32-bit)",
    "cortana",
    "mixed reality portal",
    "samples",
    "examples",
];

/// Prefixes that almost always belong to uninstallers, manuals, or configuration helpers.
const JUNK_PREFIX: &[&str] = &[
    "uninstall ",
    "remove ",
    "repair ",
    "about ",
    "configure ",
    "check for update",
    "readme",
    "read me",
    "manual",
    "documentation",
    "release notes",
    "license",
    "getting started",
    "visit ",
    "browse ",
    "help ",
    "vs20",
    "developer command prompt",
    "developer powershell",
    "x64 native tools",
    "x86 native tools",
    "x64_x86 cross tools",
    "x86_x64 cross tools",
    "arm64 ",
    "windows app certification",
    "windows software development kit",
    "windows sdk",
    "windows bootable",
    "systemproperties",
    "idle (python",
];

/// Substrings that identify helper shortcuts, secondary reset/safe-mode launchers, or SDK clutter.
const JUNK_CONTAINS: &[&str] = &[
    "reset preferences",
    "skinned",
    "(safe mode)",
    "safe mode",
    "module docs",
    " manuals",
    "documentation",
    "user guide",
    "reference manual",
    "native tools",
    "cross tools",
    "visual profiler",
    "nsight ",
    "wslview",
    "software development kit",
    "app certification kit",
    "example scripts",
    " samples",
    " examples",
    " folder",
];

/// Raw executable/script extensions shown in a shortcut's display name (e.g. `wget.exe`).
const JUNK_EXT: &[&str] = &[".exe", ".bat", ".cmd", ".msc", ".cpl", ".ps1", ".vbs", ".msi", ".inf"];

/// Target executables that are uninstallers/help viewers/script runners rather than apps.
const JUNK_TARGET_EXE: &[&str] =
    &["conhost.exe", "msiexec.exe", "hh.exe", "wscript.exe", "cscript.exe", "rundll32.exe", "uninstall.exe", "unins000.exe", "unins001.exe", "uninst.exe", "uninstaller.exe"];

/// Target executables that belong specifically to Windows system/admin tools.
const SYSTEM_TARGET_EXE: &[&str] = &["cmd.exe", "powershell.exe", "mmc.exe", "control.exe", "regedit.exe", "mstsc.exe", "mdsched.exe"];

fn target_filename(target: &str) -> &str {
    target.rsplit(['\\', '/']).next().unwrap_or("")
}

fn is_system_keep(name: &str, id: &str) -> bool {
    KEEP_SYSTEM_NAMES.contains(&name)
        || id.eq_ignore_ascii_case("Microsoft.Windows.Explorer")
        || id.eq_ignore_ascii_case("MSEdge")
        || id.to_ascii_lowercase().starts_with("windows.immersivecontrolpanel_")
}

/// Whether this shortcut is genuine junk (uninstallers, docs, SDK prompts, folders, scripts)
/// that should stay out of both `Apps` and `System`.
pub fn is_junk(a: AppInfo<'_>) -> bool {
    let name = a.name.trim().to_ascii_lowercase();
    if name.is_empty() {
        return true;
    }
    if JUNK_EXT.iter().any(|e| name.ends_with(e)) {
        return true;
    }
    if JUNK_EXACT.contains(&name.as_str()) {
        return true;
    }
    if JUNK_PREFIX.iter().any(|p| name.starts_with(p)) {
        return true;
    }
    if JUNK_CONTAINS.iter().any(|s| name.contains(s)) {
        return true;
    }
    let exe = target_filename(a.target).to_ascii_lowercase();
    if !exe.is_empty() && (!exe.contains('.') || JUNK_TARGET_EXE.contains(&exe.as_str()) || [".bat", ".cmd", ".vbs", ".ps1", ".msc", ".cpl"].iter().any(|e| exe.ends_with(e))) {
        return true;
    }
    false
}

/// Whether this Start Menu item is unwanted clutter for the main `Apps` grid
/// (junk + Windows system/admin utilities that live under the `System` tab).
pub fn is_clutter(a: AppInfo<'_>) -> bool {
    if is_junk(a) {
        return true;
    }
    let name = a.name.trim().to_ascii_lowercase();
    if SYSTEM_UTILITY_EXACT.contains(&name.as_str()) {
        return true;
    }
    let exe = target_filename(a.target).to_ascii_lowercase();
    if !exe.is_empty() && SYSTEM_TARGET_EXE.contains(&exe.as_str()) {
        return true;
    }
    // Non-removable Windows/system items are kept out of Apps unless they are everyday apps users launch.
    if matches!(a.remove, Remove::No) && !is_system_keep(&name, a.id) {
        return true;
    }
    false
}

/// Whether this item belongs in the dedicated `System` tab (Windows built-in apps & admin tools).
pub fn is_system_app(a: AppInfo<'_>) -> bool {
    if is_junk(a) {
        return false;
    }
    let name = a.name.trim().to_ascii_lowercase();
    let exe = target_filename(a.target).to_ascii_lowercase();
    let id = a.id.to_ascii_lowercase();
    matches!(a.remove, Remove::No)
        || is_system_keep(&name, a.id)
        || SYSTEM_UTILITY_EXACT.contains(&name.as_str())
        || (!exe.is_empty() && SYSTEM_TARGET_EXE.contains(&exe.as_str()))
        || id.starts_with("microsoft.windows")
        || id.starts_with("windows.immersivecontrolpanel_")
}

/// Assigns an app to a clean Start category based on its name, id, and target path.
pub fn categorize(a: AppInfo<'_>) -> Category {
    if a.id.starts_with("steam:") || matches!(a.remove, Remove::Steam(_)) {
        return Category::Games;
    }
    let name = a.name.trim().to_ascii_lowercase();
    let id = a.id.to_ascii_lowercase();
    let target = a.target.to_ascii_lowercase();
    let hay = |words: &[&str]| words.iter().any(|w| name.contains(w) || id.contains(w) || target.contains(w));
    let by_name = |words: &[&str]| words.iter().any(|w| name.contains(w));

    // Games & launchers first so game studios/clients don't fall into Tools.
    if by_name(&[
        "steam",
        "valorant",
        "riot client",
        "epic games",
        "battle.net",
        "ea app",
        "ubisoft",
        "gog galaxy",
        "xbox",
        "minecraft",
        "roblox",
        "playnite",
        "retroarch",
        "prism launcher",
        "geforce",
        "nvidia app",
        "league of legends",
        "counter-strike",
        "dota",
        "fortnite",
        "genshin",
        "overwatch",
        "curseforge",
        "modrinth",
        "osu!",
        "itch",
    ]) || hay(&["\\steamapps\\", "\\epic games\\", "\\riot games\\"])
    {
        return Category::Games;
    }

    // Browsers
    if by_name(&["chrome", "microsoft edge", "firefox", "brave", "opera", "vivaldi", "comet", "zen browser", "tor browser", "waterfox", "librewolf", "floorp", "chromium"])
        || id == "msedge"
        || name == "arc"
        || name == "edge"
    {
        return Category::Browsers;
    }

    // Social & Communication
    if by_name(&[
        "discord",
        "telegram",
        "whatsapp",
        "slack",
        "microsoft teams",
        "zoom",
        "signal",
        "skype",
        "thunderbird",
        "outlook",
        "phone link",
        "messenger",
        "viber",
        "wechat",
        "line",
        "element",
        "guilded",
        "beeper",
        "webex",
    ]) || name == "mail"
        || name == "teams"
    {
        return Category::Social;
    }

    // Creative (Design, Photo, Video, Audio, Media, AI image/voice creation)
    if by_name(&[
        "photoshop",
        "premiere",
        "after effects",
        "illustrator",
        "indesign",
        "lightroom",
        "media encoder",
        "creative cloud",
        "adobe animate",
        "adobe audition",
        "adobe bridge",
        "adobe xd",
        "adobe express",
        "blender",
        "figma",
        "gimp",
        "inkscape",
        "krita",
        "affinity",
        "davinci",
        "obs studio",
        "streamlabs",
        "capcut",
        "wondershare",
        "filmora",
        "comfy",
        "voicestudio",
        "audacity",
        "ableton",
        "fl studio",
        "reaper",
        "vlc",
        "spotify",
        "apple music",
        "tidal",
        "foobar",
        "musicbee",
        "mpv",
        "potplayer",
        "kodi",
        "plex",
        "handbrake",
        "clipchamp",
        "paint",
        "photos",
        "snipping tool",
        "camera",
        "media player",
        "sound recorder",
        "shutdacut",
        "liftdaframe",
        "recordme",
        "canva",
        "pureref",
        "aseprite",
        "cinema 4d",
        "zbrush",
        "substance",
    ]) {
        return Category::Creative;
    }

    // Dev & AI coding tools
    if by_name(&[
        "visual studio",
        "vs code",
        "antigravity",
        "cursor",
        "windsurf",
        "zed",
        "intellij",
        "pycharm",
        "webstorm",
        "rustrover",
        "clion",
        "goland",
        "rider",
        "datagrip",
        "android studio",
        "sublime",
        "notepad++",
        "neovim",
        "terminal",
        "wezterm",
        "alacritty",
        "warp",
        "github",
        "git ",
        "gitkraken",
        "sourcetree",
        "fork",
        "docker",
        "postman",
        "insomnia",
        "bruno",
        "dbeaver",
        "wireshark",
        "fiddler",
        "claude",
        "chatgpt",
        "codex",
        "qwen",
        "deepseek",
        "perplexity",
        "ollama",
        "lm studio",
        "t3 code",
        "jan",
        "copilot",
        "python",
        "anaconda",
        "unity",
        "unreal",
        "godot",
        "filezilla",
        "winscp",
        "putty",
        "mobaxterm",
    ]) || name == "git"
    {
        return Category::Dev;
    }

    // Work & Productivity
    if by_name(&[
        "acrobat",
        "microsoft word",
        "microsoft excel",
        "microsoft powerpoint",
        "onenote",
        "microsoft 365",
        "libreoffice",
        "wps ",
        "onlyoffice",
        "notion",
        "obsidian",
        "logseq",
        "anytype",
        "evernote",
        "todoist",
        "ticktick",
        "linear",
        "trello",
        "sticky notes",
        "notepad",
        "calculator",
        "calendar",
        "clock",
        "whiteboard",
        "journal",
        "anki",
        "zotero",
        "calibre",
        "sumatrapdf",
        "foxit",
        "pdf",
        "grammarly",
    ]) || matches!(name.as_str(), "word" | "excel" | "powerpoint" | "notes" | "access" | "publisher")
    {
        return Category::Work;
    }

    // Tools & Utilities
    if by_name(&[
        "7-zip",
        "winrar",
        "nanazip",
        "peazip",
        "windirstat",
        "wiztree",
        "everything",
        "powertoys",
        "iobit",
        "revo",
        "winmaid",
        "3utools",
        "windscribe",
        "proton vpn",
        "nordvpn",
        "mullvad",
        "tailscale",
        "wireguard",
        "cloudflare warp",
        "1password",
        "bitwarden",
        "keepass",
        "sharex",
        "greenshot",
        "flameshot",
        "rufus",
        "balenaetcher",
        "ventoy",
        "cpu-z",
        "gpu-z",
        "hwinfo",
        "afterburner",
        "crystaldisk",
        "fan control",
        "autohotkey",
        "rainmeter",
        "translucenttb",
        "explorer",
        "settings",
        "task manager",
        "microsoft store",
        "weather",
        "maps",
        "acer ",
        "asus ",
        "lenovo ",
        "dell ",
        "hp ",
        "logi ",
        "razer ",
        "corsair ",
        "steelseries",
        "elgato",
        "realtek",
        "dolby",
        "slicering",
        "owlio",
        "qbittorrent",
        "jdownloader",
        "internet download",
        "free download",
        "localsend",
        "syncthing",
        "google drive",
        "dropbox",
        "onedrive",
        "icloud",
    ]) || hay(&["acerincorporated", "nvidia", "realtek", "dolby"])
    {
        return Category::Tools;
    }

    Category::Other
}

/// Ranking used when two shortcuts share the exact same display name.
fn quality(a: AppInfo<'_>) -> u8 {
    let rem = match a.remove {
        Remove::Entry(_) | Remove::Package(_) | Remove::Steam(_) => 4,
        Remove::List => 2,
        Remove::No => 0,
    };
    let has_target = (!a.target.is_empty()) as u8;
    rem + has_target
}

/// Filters and deduplicates apps for Start, returning indices into `apps` sorted by name.
pub fn visible(apps: &[AppInfo<'_>], installed_only: bool, hidden: &[String]) -> Vec<usize> {
    let mut best: HashMap<String, (usize, u8)> = HashMap::new();
    let mut order: Vec<usize> = Vec::with_capacity(apps.len());

    for (idx, &a) in apps.iter().enumerate() {
        if hidden.iter().any(|h| h == a.id) {
            continue;
        }
        if installed_only && is_clutter(a) {
            continue;
        }
        if installed_only {
            let key = a.name.trim().to_ascii_lowercase();
            let q = quality(a);
            match best.get_mut(&key) {
                Some(slot) => {
                    if q > slot.1 {
                        *slot = (idx, q);
                    }
                }
                None => {
                    best.insert(key, (idx, q));
                }
            }
        } else {
            order.push(idx);
        }
    }

    if installed_only {
        order = best.into_values().map(|(i, _)| i).collect();
    }
    order.sort_by(|&a, &b| apps[a].name.to_ascii_lowercase().cmp(&apps[b].name.to_ascii_lowercase()).then_with(|| apps[a].id.cmp(apps[b].id)));
    order
}

/// Deduplicated, sorted indices into `apps` for the dedicated `System` tab.
pub fn system_apps(apps: &[AppInfo<'_>], hidden: &[String]) -> Vec<usize> {
    let mut best: HashMap<String, (usize, u8)> = HashMap::new();
    for (idx, &a) in apps.iter().enumerate() {
        if hidden.iter().any(|h| h == a.id) || !is_system_app(a) {
            continue;
        }
        let key = a.name.trim().to_ascii_lowercase();
        let q = quality(a);
        match best.get_mut(&key) {
            Some(slot) if q > slot.1 => *slot = (idx, q),
            None => {
                best.insert(key, (idx, q));
            }
            _ => {}
        }
    }
    let mut order: Vec<usize> = best.into_values().map(|(i, _)| i).collect();
    order.sort_by(|&a, &b| apps[a].name.to_ascii_lowercase().cmp(&apps[b].name.to_ascii_lowercase()).then_with(|| apps[a].id.cmp(apps[b].id)));
    order
}

/// Groups visible app indices by `Category` in display order, omitting empty categories.
pub fn grouped(apps: &[AppInfo<'_>], indices: &[usize]) -> Vec<(Category, Vec<usize>)> {
    let mut buckets: [Vec<usize>; 8] = Default::default();
    for &idx in indices {
        let cat = categorize(apps[idx]);
        if let Some(pos) = Category::GROUPS.iter().position(|&c| c == cat) {
            buckets[pos].push(idx);
        }
    }
    Category::GROUPS.into_iter().zip(buckets).filter(|(_, list)| !list.is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::removal::Entry;

    fn entry() -> Remove {
        Remove::Entry(Entry::default())
    }
    fn info<'a>(id: &'a str, name: &'a str, target: &'a str, remove: &'a Remove) -> AppInfo<'a> {
        AppInfo { id, name, target, remove }
    }

    #[test]
    fn hides_uninstallers_docs_prompts_and_system_clutter() {
        let e = entry();
        let l = Remove::List;
        let no = Remove::No;
        let junk = [
            info("u1", "Uninstall Telegram", r"C:\Users\u\Telegram\unins000.exe", &e),
            info("u2", "Uninstall sox-14.4.2", r"C:\sox\uninstall.exe", &l),
            info("j1", "About Java", r"C:\Program Files\Java\javacpl.exe", &e),
            info("v1", "VLC media player - reset preferences and cache files", r"C:\VLC\vlc.exe", &e),
            info("v2", "VLC media player skinned", r"C:\VLC\vlc.exe", &e),
            info("vs1", "VS2015 x64 Native Tools Command Prompt", "", &no),
            info("vs2", "VS2015 x86 ARM Cross Tools Command Prompt", "", &no),
            info("w1", "wget.exe", r"C:\Tools\wget.exe", &l),
            info("w2", "Voice access", "", &no),
            info("w3", "Windows Backup", "", &no),
            info("w4", "Windows PowerShell (x86)", r"C:\Windows\SysWOW64\WindowsPowerShell\v1.0\powershell.exe", &no),
            info("w5", "Windows Sandbox", "", &no),
            info("w6", "Windows Tools", "", &no),
            info("w7", "WSL", "", &no),
            info("w8", "WSL Settings", "", &no),
            info("w9", "WSLView (NVIDIA)", "", &no),
            info("w10", "Visual Profiler", r"C:\CUDA\nvvp.bat", &l),
            info("w11", "SystemPropertiesAdvanced.exe", r"C:\Windows\System32\SystemPropertiesAdvanced.exe", &no),
            info("f1", "Browse NVIDIA Tools Extension", r"C:\Program Files\NVIDIA Corporation\NvToolsExt", &l),
            info("f2", "Inno Setup Example Scripts", r"C:\Users\u\AppData\Local\Inno Setup 6\Examples", &l),
            info("f3", "Samples", r"C:\Program Files (x86)\MSI Afterburner\SDK\Samples", &l),
        ];
        for item in junk {
            assert!(is_clutter(item), "should be filtered as clutter: {}", item.name);
        }
    }

    #[test]
    fn keeps_real_installed_and_essential_apps() {
        let e = entry();
        let l = Remove::List;
        let no = Remove::No;
        let steam = Remove::Steam("730".into());
        let pkg = Remove::Package("WhatsApp".into());
        let good = [
            info("io", "IObit Uninstaller", r"C:\Program Files\IObit\IObitUninstaler.exe", &e),
            info("vlc", "VLC media player", r"C:\Program Files\VideoLAN\VLC\vlc.exe", &e),
            info("ps", "Adobe Photoshop 2025", r"C:\Program Files\Adobe\Photoshop.exe", &e),
            info("wm", "WinMaid", r"D:\Tools\WinMaid.exe", &l),
            info("val", "VALORANT", r"C:\Riot Games\VALORANT\live\VALORANT.exe", &e),
            info("steam://rungameid/730", "Counter-Strike 2", "", &steam),
            info("WhatsApp_x!App", "WhatsApp", "", &pkg),
            info("Microsoft.Windows.Explorer", "File Explorer", "", &no),
            info("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", "", &no),
            info("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", "", &no),
            info("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", "", &no),
        ];
        for item in good {
            assert!(!is_clutter(item), "should be kept: {}", item.name);
        }
    }

    #[test]
    fn deduplicates_identical_names_and_respects_hidden_list() {
        let e = entry();
        let no = Remove::No;
        let apps = [
            info("a1", "Adobe Acrobat", "", &no),
            info("a2", "Adobe Acrobat", r"C:\Program Files\Adobe\Acrobat.exe", &e),
            info("d1", "Discord", r"C:\Users\u\Discord\Discord.exe", &e),
            info("j1", "About Java", r"C:\Java\javacpl.exe", &e),
        ];
        let hidden = vec!["d1".to_string()];
        let vis = visible(&apps, true, &hidden);
        assert_eq!(vis, vec![1]);
    }

    #[test]
    fn categorizes_apps_cleanly() {
        let e = entry();
        let steam = Remove::Steam("10".into());
        assert_eq!(categorize(info("ps", "Adobe Photoshop", "", &e)), Category::Creative);
        assert_eq!(categorize(info("vlc", "VLC media player", "", &e)), Category::Creative);
        assert_eq!(categorize(info("ch", "Google Chrome", "", &e)), Category::Browsers);
        assert_eq!(categorize(info("co", "Comet", "", &e)), Category::Browsers);
        assert_eq!(categorize(info("dc", "Discord", "", &e)), Category::Social);
        assert_eq!(categorize(info("ag", "Antigravity", "", &e)), Category::Dev);
        assert_eq!(categorize(info("vsc", "Visual Studio Code", "", &e)), Category::Dev);
        assert_eq!(categorize(info("wd", "Word", "", &e)), Category::Work);
        assert_eq!(categorize(info("ac", "Adobe Acrobat", "", &e)), Category::Work);
        assert_eq!(categorize(info("val", "VALORANT", "", &e)), Category::Games);
        assert_eq!(categorize(info("steam://rungameid/10", "Hades", "", &steam)), Category::Games);
        assert_eq!(categorize(info("wr", "WinRAR", "", &e)), Category::Tools);
        assert_eq!(categorize(info("wm", "WinMaid", "", &e)), Category::Tools);
        assert_eq!(categorize(info("x", "My Custom Utility App", "", &e)), Category::Other);
    }

    #[test]
    fn system_tab_keeps_real_windows_tools_and_excludes_junk() {
        let e = entry();
        let l = Remove::List;
        let no = Remove::No;
        let apps = [
            info("cp", "Control Panel", r"C:\Windows\System32\control.exe", &no),
            info("ps", "Windows PowerShell", r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", &no),
            info("ps86", "Windows PowerShell (x86)", r"C:\Windows\SysWOW64\WindowsPowerShell\v1.0\powershell.exe", &no),
            info("ev", "Event Viewer", "", &no),
            info("u1", "Uninstall Telegram", r"C:\Telegram\unins000.exe", &e),
            info("vs1", "VS2015 x64 Native Tools Command Prompt", "", &no),
            info("dc", "Discord", r"C:\Discord\Discord.exe", &e),
            info("f1", "Samples", r"C:\SDK\Samples", &l),
        ];
        let sys = system_apps(&apps, &[]);
        let names: Vec<_> = sys.iter().map(|&i| apps[i].name).collect();
        assert_eq!(names, vec!["Control Panel", "Event Viewer", "Windows PowerShell"]);
    }
}
