//! Installed apps, their icons, and what is pinned to the Windows taskbar.
use crate::image::{self, Pixels};
use crate::util::{reg_bytes, reg_keys, reg_text, reg_u32, take};
use smooth_core::removal::{self, Entries, Entry, Remove};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::{GetStagedPackageOrigin, PackageOrigin, PackageOrigin_Inbox};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The name Windows knows it by, valid under `shell:AppsFolder`; a `steam:` link for games.
    pub id: String,
    pub name: String,
    /// The program behind the shortcut, if there is one.
    pub target: String,
    /// The folder of a package or a game.
    pub place: String,
    pub remove: Remove,
}

fn prop(i: &IShellItem2, k: &PROPERTYKEY) -> String {
    unsafe { i.GetString(k).map(take).unwrap_or_default() }
}

/// Known to Windows by these names, but not to the bindings.
const fn package(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid }
}
const PACKAGE_PLACE: PROPERTYKEY = package(15);
const PACKAGE_NAME: PROPERTYKEY = package(21);

/// Shortcuts that hand something to a common program, such as a prepared command prompt, must
/// not claim every window of that program. The flag says whether the shortcut has arguments.
fn own_targets(v: Vec<(App, bool)>) -> Vec<App> {
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let plain: std::collections::HashSet<String> = v.iter().filter(|a| !a.1).map(|a| a.0.target.to_lowercase()).collect();
    v.into_iter()
        .map(|(mut a, args)| {
            let t = a.target.to_lowercase();
            if args && (t.starts_with(&windows) || plain.contains(&t)) {
                a.target.clear();
            }
            a
        })
        .collect()
}

/// Everything in the Start menu's app list.
pub fn installed() -> Vec<App> {
    let read = || -> Result<Vec<(App, bool)>> {
        unsafe {
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let list: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = vec![];
            loop {
                let mut one = [None];
                let mut n = 0;
                if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let Some(i) = one[0].take() else { break };
                let Ok(id) = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) else { continue };
                let Ok(name) = i.GetDisplayName(SIGDN_NORMALDISPLAY) else { continue };
                let i = i.cast::<IShellItem2>().ok();
                let get = |k| i.as_ref().map(|i| prop(i, k)).unwrap_or_default();
                let mut a = App { id: take(id), name: take(name), target: get(&PKEY_Link_TargetParsingPath), ..Default::default() };
                if a.id.contains('!') {
                    a.place = get(&PACKAGE_PLACE);
                    a.remove = removable(get(&PACKAGE_NAME));
                }
                out.push((a, !get(&PKEY_Link_Arguments).is_empty()));
            }
            Ok(out)
        }
    };
    let mut v = own_targets(read().unwrap_or_default());
    // Manuals and web links next to programs only get in the way.
    v.retain(|a| {
        let t = a.target.to_lowercase();
        !(t.starts_with("http") || a.id.starts_with("http") || [".url", ".chm", ".txt", ".pdf", ".html", ".htm", ".rtf"].iter().any(|e| t.ends_with(e)))
    });
    let entries = Entries::new(entries());
    let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase() + "\\";
    for a in v.iter_mut().filter(|a| !a.id.contains('!')) {
        // What only starts a part of Windows can still have been installed.
        let own = a.target.get(1..3) == Some(":\\") && !a.target.to_lowercase().starts_with(&windows);
        a.remove = match (a.id.strip_prefix(STEAM), entries.find(&a.name, if own { &a.target } else { "" })) {
            (Some(n), _) => Remove::Steam(n.into()),
            (_, Some(e)) => Remove::Entry(e.clone()),
            _ if own => Remove::List,
            _ => Remove::No,
        };
    }
    v
}
fn removable(full: String) -> Remove {
    // Windows says no to these, although they come from the Store.
    let needed = ["Microsoft.SecHealthUI_", "Microsoft.DesktopAppInstaller_"].iter().any(|n| full.starts_with(n));
    let mut from = PackageOrigin::default();
    let known = !full.is_empty() && unsafe { GetStagedPackageOrigin(&HSTRING::from(&full), &mut from) }.is_ok();
    if known && !needed && from != PackageOrigin_Inbox {
        Remove::Package(full)
    } else {
        Remove::No
    }
}

const LISTS: [(HKEY, &str); 3] = [
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
];
/// What "Installed apps" in the settings of Windows lists, except packages.
fn entries() -> Vec<Entry> {
    let mut out = vec![];
    for (n, (root, list)) in LISTS.into_iter().enumerate() {
        for k in reg_keys(root, list) {
            let at = format!("{list}\\{k}");
            let text = |v| reg_text(root, &at, v).unwrap_or_default();
            let on = |v| reg_u32(root, &at, v) == Some(1);
            let name = text("DisplayName");
            if name.is_empty() || on("SystemComponent") || on("NoRemove") || !text("ParentKeyName").is_empty() {
                continue;
            }
            let mut command = removal::msi(&text("UninstallString"));
            if command.is_empty() && on("WindowsInstaller") {
                command = format!("MsiExec.exe /X{k}");
            }
            if !command.is_empty() {
                out.push(Entry { key: format!("{n}{k}"), name, place: text("InstallLocation"), icon: text("DisplayIcon"), command });
            }
        }
    }
    out
}
/// Whether an entry is still in the list.
pub fn listed(e: &Entry) -> bool {
    let list = e.key.get(..1).and_then(|n| LISTS.get(n.parse::<usize>().ok()?));
    list.is_some_and(|(root, list)| reg_text(*root, &format!("{list}\\{}", &e.key[1..]), "DisplayName").is_some())
}

/// Start whatever removes an app. `Ok(false)`: somebody has thought better of it.
/// A package is gone when this returns; everything else asks its own questions and takes its time.
pub fn uninstall(r: &Remove) -> std::result::Result<bool, String> {
    let (program, args) = match r {
        Remove::No | Remove::List => return Ok(false),
        Remove::Package(full) => {
            use windows::Management::Deployment::PackageManager;
            let gone = PackageManager::new().and_then(|m| m.RemovePackageAsync(&HSTRING::from(full))).and_then(|o| o.join());
            let error = gone.and_then(|d| Ok((d.ExtendedErrorCode()?, d.ErrorText()?))).map_err(|e| e.message())?;
            return if error.0.is_ok() { Ok(true) } else { Err(Error::from(error.0).message()) };
        }
        Remove::Steam(n) => (format!("steam://uninstall/{n}"), String::new()),
        Remove::Entry(e) => removal::split(&e.command, |p| Path::new(p).is_file()),
    };
    if crate::util::run(&program, &args, false) {
        return Ok(true);
    }
    let e = Error::from_thread();
    if e.code() == ERROR_CANCELLED.to_hresult() {
        Ok(false)
    } else {
        Err(e.message())
    }
}

const STEAM: &str = "steam://rungameid/";
/// Installed Steam games.
pub fn steam() -> Vec<App> {
    use smooth_core::feeds::vdf;
    let Some(root) = reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return vec![] };
    let mut libs = vec![PathBuf::from(&root)];
    if let Ok(t) = std::fs::read_to_string(PathBuf::from(&root).join("steamapps/libraryfolders.vdf")) {
        libs.extend(vdf(&t, "path").into_iter().map(|p| PathBuf::from(p.replace("\\\\", "\\"))));
    }
    let mut out: Vec<App> = vec![];
    for l in libs {
        for f in std::fs::read_dir(l.join("steamapps")).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(f.path()) else { continue };
            if let (Some(id), Some(name)) = (vdf(&t, "appid").first(), vdf(&t, "name").first()) {
                let place = vdf(&t, "installdir").first().map(|d| l.join("steamapps/common").join(d).to_string_lossy().replace('/', "\\")).unwrap_or_default();
                let remove = Remove::Steam(id.to_string());
                let id = format!("{STEAM}{id}");
                if !name.starts_with("Steamworks") && !out.iter().any(|a| a.id == id) {
                    out.push(App { id, name: name.to_string(), place, remove, ..Default::default() });
                }
            }
        }
    }
    out
}

fn item(id: &str) -> Result<IShellItem> {
    unsafe {
        let direct = id.contains(":\\") || id.starts_with("\\\\") || id.starts_with("::");
        let p = if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") };
        SHCreateItemFromParsingName(&HSTRING::from(p), None)
    }
}

/// The icon of an app id or of any file. `px` is the wanted size in pixels.
pub fn icon(id: &str, px: i32) -> Option<Pixels> {
    if let Some(app) = id.strip_prefix(STEAM) {
        return steam_icon(app, px);
    }
    let id = if id.contains(":\\") && !Path::new(id).exists() { find_live_shortcut(id).unwrap_or_else(|| id.to_string()) } else { id.to_string() };
    let id = id.as_str();
    unsafe {
        let it = item(id).ok()?;
        if let Some(p) = drawn(&it, px) {
            return Some(image::trim(p));
        }
        let f: IShellItemImageFactory = it.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p.map(image::trim)
    }
}
/// The icon straight from the file it is in. The usual way leaves every icon it has touched in a
/// list of the shell's, at 256×256 and for as long as the process lives: 48 MB for all apps here.
fn drawn(it: &IShellItem, px: i32) -> Option<Pixels> {
    unsafe {
        let x: IExtractIconW = it.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let (mut path, mut index, mut flags) = ([0u16; 1024], 0, 0);
        x.GetIconLocation(GIL_FORSHELL, &mut path, &mut index, &mut flags).ok()?;
        let mut h = HICON::default();
        if flags & GIL_NOTFILENAME == 0 {
            SHDefExtractIconW(PCWSTR(path.as_ptr()), index, 0, Some(&mut h), None, px as u32).ok().ok()?;
        } else {
            x.Extract(PCWSTR(path.as_ptr()), index as u32, Some(&mut h), None, px as u32).ok()?;
        }
        let p = image::from_hicon(h);
        let _ = DestroyIcon(h);
        p
    }
}
/// A small preview of a file: the picture itself, a page, a video frame, or else its icon.
pub fn preview(path: &str, px: i32) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = item(path).ok()?.cast().ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_RESIZETOFIT).ok()?;
        let p = image::from_hbitmap(b);
        let _ = DeleteObject(b.into());
        p
    }
}
/// Open a picture where it can be drawn on: in the Snipping Tool, or in whatever edits pictures here.
pub fn draw_on(path: &str) -> bool {
    unsafe {
        let snip = || -> Result<u32> {
            let m: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_ALL)?;
            let one: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item(path)?)?;
            m.ActivateForFile(w!("Microsoft.ScreenSketch_8wekyb3d8bbwe!App"), &one, w!("open"))
        };
        snip().is_ok() || crate::util::edit(path)
    }
}
/// The picture a program registered for its notifications, when it is no app Windows knows.
pub fn sender_icon(id: &str) -> Option<Pixels> {
    let key = format!(r"Software\Classes\AppUserModelId\{id}");
    let path = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| reg_text(root, &key, "IconUri"))?;
    image::load(&path, 128).ok()
}
fn steam_shortcut_icon(app: &str) -> Option<PathBuf> {
    let want = format!("{STEAM}{app}");
    let appdata = PathBuf::from(std::env::var_os("APPDATA")?);
    let root = appdata.join(r"Microsoft\Windows\Start Menu\Programs");
    let mut dirs = vec![(root, 0u8)];
    while let Some((dir, depth)) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.is_dir() && depth < 2 {
                dirs.push((p, depth + 1));
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("url")) {
                let Ok(text) = std::fs::read_to_string(&p) else { continue };
                if smooth_core::tasks::url_target(&text).is_some_and(|u| u.eq_ignore_ascii_case(&want)) {
                    if let Some(ico) = smooth_core::tasks::url_icon_file(&text).map(PathBuf::from).filter(|f| f.is_file()) {
                        return Some(ico);
                    }
                }
            }
        }
    }
    None
}
fn steam_icon(app: &str, px: i32) -> Option<Pixels> {
    if let Some(ico) = steam_shortcut_icon(app) {
        if let Ok(p) = image::load(&ico.to_string_lossy(), px as u32) {
            return Some(p);
        }
    }
    let root = PathBuf::from(reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")?);
    let dir = root.join("appcache/librarycache").join(app);
    // Newer Steam keeps the square icon under a hashed name.
    let hashed = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "jpg") && p.file_stem().is_some_and(|s| s.len() == 40));
    let old = root.join(format!("appcache/librarycache/{app}_icon.jpg"));
    let file = hashed.or(old.exists().then_some(old));
    match file {
        Some(f) => image::load(&f.to_string_lossy(), px as u32).ok(),
        None => icon(&root.join("steam.exe").to_string_lossy().replace('/', "\\"), px),
    }
}

pub fn launch(id: &str, admin: bool) -> bool {
    if id.starts_with("steam:") {
        return crate::util::open(id);
    }
    let direct = id.contains(":\\");
    if direct && !Path::new(id).exists() {
        if let Some(live) = find_live_shortcut(id) {
            return crate::util::run(&live, "", admin);
        }
    }
    if admin && !direct {
        // Only a real program can be started as administrator.
        let target = item(id).ok().and_then(|i| i.cast::<IShellItem2>().ok()).map(|i| prop(&i, &PKEY_Link_TargetParsingPath)).unwrap_or_default();
        if !target.is_empty() {
            return crate::util::run(&target, "", true);
        }
        return crate::util::run(&format!("shell:AppsFolder\\{id}"), "", true);
    }
    crate::util::run(&if direct { id.to_string() } else { format!("shell:AppsFolder\\{id}") }, "", admin)
}

/// What is pinned in the Windows Start menu (apps and folders), in display order.
/// Reads `start2.bin` directly first (preserves folders); falls back to `Export-StartLayout` if needed.
pub fn start_pins(apps: &[App]) -> Vec<smooth_core::start2::StartItem> {
    if let Some(items) = read_start2(apps) {
        if !items.is_empty() {
            return items;
        }
    }
    export_start_layout(apps).into_iter().map(smooth_core::start2::StartItem::app).collect()
}

fn read_start2(apps: &[App]) -> Option<Vec<smooth_core::start2::StartItem>> {
    use smooth_core::start2::{self, StartItem};
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let path = local.join(r"Packages\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\LocalState\start2.bin");
    let buf = std::fs::read(path).ok()?;
    let p = start2::unpack(&buf)?;
    let plain = decrypt_aes_cbc(p.ciphertext, &p.key, &p.iv)?;
    let json = std::str::from_utf8(&plain).ok()?;
    let raw = start2::parse_layout(json);
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        match item {
            StartItem::App { id } => {
                let id = resolve_start2_id(&id, apps);
                if !id.is_empty() {
                    out.push(StartItem::app(id));
                }
            }
            StartItem::Folder { id, name, items } => {
                let mut resolved: Vec<String> = Vec::with_capacity(items.len());
                for child in items {
                    let child = resolve_start2_id(&child, apps);
                    if !child.is_empty() && !resolved.iter().any(|x| x.eq_ignore_ascii_case(&child)) {
                        resolved.push(child);
                    }
                }
                if !resolved.is_empty() {
                    out.push(StartItem::Folder { id, name, items: resolved });
                }
            }
        }
    }
    Some(out)
}

fn resolve_start2_id(raw: &str, apps: &[App]) -> String {
    if let Some(a) = apps.iter().find(|a| a.id.eq_ignore_ascii_case(raw)) {
        return a.id.clone();
    }
    if raw.contains(":\\") {
        if let Some(a) = apps.iter().find(|a| !a.target.is_empty() && a.target.eq_ignore_ascii_case(raw)) {
            return a.id.clone();
        }
        // If a game/app moved drives (e.g. Steam library moved from E: to D:),
        // match by its parent folder name (e.g. "Half-Life") against installed apps,
        // or find a live Start menu `.lnk` pointing to the moved executable.
        if !Path::new(raw).exists() {
            if let Some(live) = find_live_shortcut(raw) {
                if let Some(a) = apps.iter().find(|a| !a.target.is_empty() && a.target.eq_ignore_ascii_case(&live)) {
                    return a.id.clone();
                }
                return live;
            }
            let p = Path::new(raw);
            if let Some(dir) = p.parent().and_then(|d| d.file_name()).and_then(|s| s.to_str()) {
                let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect::<String>();
                let want = norm(dir);
                if want.len() >= 3 {
                    if let Some(a) = apps.iter().find(|a| norm(&a.name) == want) {
                        return a.id.clone();
                    }
                }
            }
        }
    }
    raw.to_string()
}

/// Finds a live Start menu `.lnk` target for an executable path that moved drives.
fn find_live_shortcut(dead: &str) -> Option<String> {
    let p = Path::new(dead);
    let file_name = p.file_name()?.to_string_lossy().to_lowercase();
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect::<String>();
    let parent_norm = p.parent().and_then(|d| d.file_name()).map(|s| norm(&s.to_string_lossy())).unwrap_or_default();
    let mut dirs = vec![];
    for var in ["APPDATA", "ProgramData"] {
        if let Some(base) = std::env::var_os(var) {
            dirs.push((PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"), 0u8));
        }
    }
    let mut fallback = None;
    while let Some((dir, depth)) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() && depth < 2 {
                dirs.push((path, depth + 1));
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                let Some(target) = link_target(&path.to_string_lossy()) else { continue };
                if !Path::new(&target).exists() {
                    continue;
                }
                let tname = Path::new(&target).file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
                if tname == file_name {
                    return Some(target);
                }
                if fallback.is_none() && parent_norm.len() >= 4 {
                    let stem = path.file_stem().map(|s| norm(&s.to_string_lossy())).unwrap_or_default();
                    if stem == parent_norm || stem.starts_with(&parent_norm) {
                        fallback = Some(target);
                    }
                }
            }
        }
    }
    fallback
}

fn decrypt_aes_cbc(ct: &[u8], key: &[u8; 32], iv: &[u8; 16]) -> Option<Vec<u8>> {
    use windows::Win32::Security::Cryptography::*;
    unsafe {
        let mut alg = BCRYPT_ALG_HANDLE::default();
        BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_AES_ALGORITHM, None, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).ok().ok()?;
        let res = (|| -> Option<Vec<u8>> {
            let mode: Vec<u16> = BCRYPT_CHAIN_MODE_CBC.as_wide().iter().copied().chain([0]).collect();
            let mode_bytes = std::slice::from_raw_parts(mode.as_ptr() as *const u8, mode.len() * 2);
            BCryptSetProperty(alg.into(), BCRYPT_CHAINING_MODE, mode_bytes, 0).ok().ok()?;
            let mut hkey = BCRYPT_KEY_HANDLE::default();
            BCryptGenerateSymmetricKey(alg, &mut hkey, None, key, 0).ok().ok()?;
            let dec = (|| -> Option<Vec<u8>> {
                let mut iv_buf = *iv;
                let mut out = vec![0u8; ct.len()];
                let mut written = 0u32;
                BCryptDecrypt(hkey, Some(ct), None, Some(&mut iv_buf), Some(&mut out), &mut written, BCRYPT_BLOCK_PADDING).ok().ok()?;
                out.truncate(written as usize);
                Some(out)
            })();
            let _ = BCryptDestroyKey(hkey);
            dec
        })();
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        res
    }
}

/// Fallback using `Export-StartLayout` (flat list, no folders).
fn export_start_layout(apps: &[App]) -> Vec<String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    let tmp = std::env::temp_dir().join(format!("smooth-start-layout-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let escaped = tmp.to_string_lossy().replace('\'', "''");
    let ok = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("Export-StartLayout -Path '{escaped}'")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .is_ok_and(|s| s.success());
    let json = if ok { std::fs::read_to_string(&tmp).unwrap_or_default() } else { String::new() };
    let _ = std::fs::remove_file(&tmp);
    if json.is_empty() {
        return vec![];
    }
    let refs: Vec<(&str, &str, &str)> = apps.iter().map(|a| (a.id.as_str(), a.name.as_str(), a.target.as_str())).collect();
    let mut out: Vec<String> = vec![];
    for pin in smooth_core::tasks::parse_start_pins(&json) {
        let id = match pin {
            smooth_core::tasks::StartPin::Packaged(id) => apps.iter().find(|a| a.id.eq_ignore_ascii_case(&id)).map_or(id, |a| a.id.clone()),
            smooth_core::tasks::StartPin::Link(raw) => {
                let path = smooth_core::tasks::expand_env(&raw, |k| std::env::var(k).ok());
                match resolve_start_link(&path, apps, &refs) {
                    Some(id) => id,
                    None => continue,
                }
            }
        };
        if !id.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&id)) {
            out.push(id);
        }
    }
    out
}
fn resolve_start_link(path: &str, apps: &[App], refs: &[(&str, &str, &str)]) -> Option<String> {
    let p = Path::new(path);
    if !p.exists() {
        return None;
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == "url" {
        let text = std::fs::read_to_string(p).ok()?;
        let url = smooth_core::tasks::url_target(&text)?;
        if url.to_lowercase().starts_with(STEAM) {
            return Some(apps.iter().find(|a| a.id.eq_ignore_ascii_case(&url)).map_or(url, |a| a.id.clone()));
        }
        return Some(path.to_string());
    }
    if ext == "lnk" {
        if let Ok(i) = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(path), None) } {
            let aumid = prop(&i, &PKEY_AppUserModel_ID);
            let target = prop(&i, &PKEY_Link_TargetParsingPath);
            let args = !prop(&i, &PKEY_Link_Arguments).is_empty();
            let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if let Some(idx) = smooth_core::tasks::match_start_pin(&aumid, &name, &target, args, refs) {
                return Some(apps[idx].id.clone());
            }
            if !aumid.is_empty() {
                return Some(aumid);
            }
            if !args && !target.is_empty() {
                return Some(target);
            }
        }
    }
    Some(path.to_string())
}

/// Ids of what is pinned to the Windows taskbar, in its order.
pub fn taskbar_pins() -> Vec<String> {
    let blob = reg_bytes(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband", "Favorites").unwrap_or_default();
    let mut out: Vec<String> = vec![];
    let mut at = 0;
    // Records of: one byte, a length, an item id list. 0xFF ends them.
    while at + 5 <= blob.len() && blob[at] != 0xFF {
        let n = u32::from_le_bytes(blob[at + 1..at + 5].try_into().unwrap()) as usize;
        let Some(list) = blob.get(at + 5..at + 5 + n) else { break };
        if let Some(id) = pin_id(list) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        at += 5 + n;
    }
    out
}
fn pin_id(list: &[u8]) -> Option<String> {
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    // Check the chain of lengths before letting the shell walk it.
    let mut at = 0;
    loop {
        let n = u16::from_le_bytes(list.get(at..at + 2)?.try_into().ok()?) as usize;
        if n == 0 {
            break;
        }
        if n < 2 {
            return None;
        }
        at += n;
    }
    unsafe {
        let i: IShellItem2 = SHCreateItemFromIDList(list.as_ptr() as *const ITEMIDLIST).ok()?;
        let id = prop(&i, &PKEY_AppUserModel_ID);
        if !id.is_empty() {
            return Some(id);
        }
        let t = prop(&i, &PKEY_Link_TargetParsingPath);
        if !t.is_empty() {
            return Some(t);
        }
        i.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take)
    }
}

/// Recently used documents, newest first: name and full path.
pub fn recent(max: usize) -> Vec<(String, String)> {
    let Some(dir) = std::env::var_os("APPDATA") else { return vec![] };
    let dir = PathBuf::from(dir).join(r"Microsoft\Windows\Recent");
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "lnk"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut out: Vec<(String, String)> = vec![];
    for (_, p) in v.into_iter().take(max * 4) {
        if let Some(t) = link_target(&p.to_string_lossy()) {
            let path = Path::new(&t);
            // Do not wake a sleeping network share just to list it.
            if !t.starts_with("\\\\") && path.is_file() && !out.iter().any(|o| o.1 == t) {
                out.push((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), t));
            }
        }
        if out.len() == max {
            break;
        }
    }
    out
}
fn link_target(lnk: &str) -> Option<String> {
    unsafe {
        let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(lnk), None).ok()?;
        Some(prop(&i, &PKEY_Link_TargetParsingPath)).filter(|t| !t.is_empty())
    }
}

/// Put a shortcut to a program in a folder.
pub fn write_link(at: &Path, exe: &str, args: &str, about: &str) -> Result<()> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetArguments(&HSTRING::from(args))?;
        l.SetDescription(&HSTRING::from(about))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_shortcut_with_arguments_does_not_own_the_program() {
        let a = |n: &str, t: &str| App { id: n.into(), name: n.into(), target: t.into(), ..Default::default() };
        let cmd = format!("{}\\system32\\cmd.exe", std::env::var("SystemRoot").unwrap());
        let v = own_targets(vec![(a("Build prompt", &cmd), true), (a("Mail", r"C:\B\brave.exe"), true), (a("Brave", r"C:\B\brave.exe"), false), (a("Discord", r"C:\D\Update.exe"), true)]);
        assert_eq!(v.iter().map(|a| a.target.is_empty()).collect::<Vec<_>>(), [true, true, false, false]);
    }
}
