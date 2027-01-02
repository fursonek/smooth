//! The way from the browser and from Windows to our downloads: an extension that is put into a folder, and what tells the browsers and
//! Windows which program to call.
use serde_json::{json, Value};
use smooth_platform::{hand, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::Duration;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS};

const HOST: &str = "app.smooth.downloads";
/// Follows from the key in the manifest, whose other half nobody has.
const EXTENSION: &str = "ahlcpaokilikaoehdmmejabfchcgepcg";
const FILES: [(&str, &[u8]); 3] =
    [("manifest.json", include_bytes!("../res/browser/manifest.json")), ("background.js", include_bytes!("../res/browser/background.js")), ("icon.png", include_bytes!("../res/browser/icon.png"))];
/// Where each of them looks for such programs, its file, and its page for extensions.
const BROWSERS: [(&str, &str, &str, &str); 5] = [
    ("Brave", r"Software\BraveSoftware\Brave-Browser", "brave.exe", "brave://extensions"),
    ("Chrome", r"Software\Google\Chrome", "chrome.exe", "chrome://extensions"),
    ("Edge", r"Software\Microsoft\Edge", "msedge.exe", "edge://extensions"),
    ("Vivaldi", r"Software\Vivaldi", "vivaldi.exe", "vivaldi://extensions"),
    ("Chromium", r"Software\Chromium", "chromium.exe", "chrome://extensions"),
];

pub fn folder() -> PathBuf {
    util::data_dir().join("browser")
}
/// Puts the extension into its folder, and tells the browsers whom it may call.
pub fn set_up() -> Result<(), String> {
    let to = folder();
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    for (name, b) in FILES {
        std::fs::write(to.join(name), b).map_err(|e| e.to_string())?;
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let at = util::data_dir().join("browser-host.json");
    let host = json!({ "name": HOST, "description": "Uni Launcher downloads", "path": exe, "type": "stdio", "allowed_origins": [format!("chrome-extension://{EXTENSION}/")] });
    std::fs::write(&at, serde_json::to_vec_pretty(&host).unwrap_or_default()).map_err(|e| e.to_string())?;
    for b in BROWSERS {
        util::reg_set_text(HKEY_CURRENT_USER, &format!(r"{}\NativeMessagingHosts\{HOST}", b.1), "", &at.to_string_lossy()).map_err(|e| e.message())?;
    }
    Ok(())
}
/// Whoever set it up once has a newer version of the program now, or has it elsewhere.
pub fn renew() {
    if util::data_dir().join("browser-host.json").exists() {
        let _ = set_up();
    }
    if util::reg_text(HKEY_CURRENT_USER, &format!(r"{SOFTWARE}\Classes\{TORRENT}\{RUN}"), "").is_some() {
        let _ = offer_torrents();
    }
}
fn place(exe: &str) -> Option<String> {
    let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|r| util::reg_text(r, &key, "")).map(|p| p.trim_matches('"').to_string()).filter(|p| std::path::Path::new(p).is_file())
}
/// The browsers on this computer that take the extension.
pub fn there() -> Vec<&'static str> {
    BROWSERS.iter().filter(|b| place(b.2).is_some()).map(|b| b.0).collect()
}
/// Opens the page on which it is added.
pub fn open_page(name: &str) -> bool {
    let Some((b, exe)) = BROWSERS.iter().find(|b| b.0 == name).and_then(|b| Some((b, place(b.2)?))) else { return false };
    util::run(&exe, b.3, false)
}

/// Where all of this is in the registry. The tests have a place of their own.
const SOFTWARE: &str = "Software";
const TORRENT: &str = "Smooth.Torrent";
const MAGNET: &str = "Smooth.Magnet";
/// What Windows itself calls them.
const LINK: &str = "magnet";
const FILE: &str = ".torrent";
const RUN: &str = r"shell\open\command";

/// Whether nobody opens what this stands for: a kind of link or file.
fn is_free(soft: &str, class: &str) -> bool {
    let has = |key: &str| [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().any(|r| util::reg_text(r, key, "").is_some_and(|t| !t.is_empty()));
    let class = format!(r"{soft}\Classes\{class}");
    !has(&class) && !has(&format!(r"{class}\{RUN}"))
}
/// Whether this is what `offer` has written there.
fn is_ours(soft: &str, class: &str) -> bool {
    let of = |key: &str| util::reg_text(HKEY_CURRENT_USER, &format!(r"{soft}\Classes\{key}"), "").filter(|t| !t.is_empty());
    of(class).is_some_and(|t| t == TORRENT) || of(&format!(r"{class}\{RUN}")).is_some_and(|t| Some(t) == of(&format!(r"{MAGNET}\{RUN}")))
}
/// Tells Windows that torrents can be opened with this. If no other program does, that is enough; otherwise it is for the user to say, in
/// its settings.
pub fn offer_torrents() -> Result<(), String> {
    offer(SOFTWARE)
}
fn offer(soft: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe.display();
    let set = |path: &str, name: &str, v: &str| util::reg_set_text(HKEY_CURRENT_USER, &format!(r"{soft}\{path}"), name, v).map_err(|e| e.message());
    // Before anything is written, as that is what ours is known by.
    let link = is_free(soft, LINK) || is_ours(soft, LINK);
    for (class, title) in [(TORRENT, "Torrent"), (MAGNET, "URL:Magnet link")] {
        set(&format!(r"Classes\{class}"), "", title)?;
        set(&format!(r"Classes\{class}\DefaultIcon"), "", &format!("\"{exe}\",0"))?;
        set(&format!(r"Classes\{class}\{RUN}"), "", &format!("\"{exe}\" \"%1\""))?;
    }
    set(&format!(r"Classes\{MAGNET}"), "URL Protocol", "")?;
    // Windows sends people to its store when a kind of link has nothing of its own, no matter who has offered.
    if link {
        set(&format!(r"Classes\{LINK}"), "", "URL:Magnet link")?;
        set(&format!(r"Classes\{LINK}"), "URL Protocol", "")?;
        set(&format!(r"Classes\{LINK}\{RUN}"), "", &format!("\"{exe}\" \"%1\""))?;
    }
    if is_free(soft, FILE) {
        set(&format!(r"Classes\{FILE}"), "", TORRENT)?;
    }
    set(&format!(r"Classes\{FILE}\OpenWithProgids"), TORRENT, "")?;
    set(r"Smooth\Capabilities", "ApplicationName", smooth_core::TITLE)?;
    set(r"Smooth\Capabilities", "ApplicationDescription", "Downloads and torrents")?;
    set(r"Smooth\Capabilities\FileAssociations", FILE, TORRENT)?;
    set(r"Smooth\Capabilities\UrlAssociations", LINK, MAGNET)?;
    set("RegisteredApplications", smooth_core::APP, &format!(r"{soft}\Smooth\Capabilities"))
}
/// The opposite. What belongs to another program stays.
fn take_back(soft: &str) {
    // First, as the other two say what is ours.
    if is_ours(soft, LINK) {
        util::reg_delete_tree(HKEY_CURRENT_USER, &format!(r"{soft}\Classes\{LINK}"));
    }
    if is_ours(soft, FILE) {
        util::reg_delete(HKEY_CURRENT_USER, &format!(r"{soft}\Classes\{FILE}"), "");
    }
    for class in [TORRENT, MAGNET] {
        util::reg_delete_tree(HKEY_CURRENT_USER, &format!(r"{soft}\Classes\{class}"));
    }
    util::reg_delete(HKEY_CURRENT_USER, &format!(r"{soft}\Classes\{FILE}\OpenWithProgids"), TORRENT);
    util::reg_delete(HKEY_CURRENT_USER, &format!(r"{soft}\RegisteredApplications"), smooth_core::APP);
    util::reg_delete_tree(HKEY_CURRENT_USER, &format!(r"{soft}\Smooth"));
}

/// Everything above goes.
pub fn leave() {
    for b in BROWSERS {
        util::reg_delete_tree(HKEY_CURRENT_USER, &format!(r"{}\NativeMessagingHosts\{HOST}", b.1));
    }
    take_back(SOFTWARE);
    let _ = std::fs::remove_file(util::data_dir().join("browser-host.json"));
    for (name, _) in FILES {
        let _ = std::fs::remove_file(folder().join(name));
    }
    let _ = std::fs::remove_dir(folder());
}

/// Started by a browser: hands on what the extension says, once.
pub fn relay() {
    let Some(line) = read(&mut std::io::stdin().lock()) else { return };
    let answer = hand::ask(&line).and_then(|a| serde_json::from_str::<Value>(&a).ok()).unwrap_or_else(|| json!({ "ok": false }));
    let _ = write(&mut std::io::stdout().lock(), &answer.to_string());
}
/// A message of a browser: how long it is, and then that.
fn read(r: &mut impl Read) -> Option<String> {
    let mut n = [0; 4];
    r.read_exact(&mut n).ok()?;
    let mut b = vec![0; Some(u32::from_le_bytes(n) as usize).filter(|n| *n <= 1 << 20)?];
    r.read_exact(&mut b).ok()?;
    // It becomes one line.
    serde_json::from_slice::<Value>(&b).ok().map(|v| v.to_string())
}
fn write(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    w.write_all(&(s.len() as u32).to_le_bytes())?;
    w.write_all(s.as_bytes())?;
    w.flush()
}

/// Whether this is what Windows starts us with to open a torrent.
pub fn is_torrent(arg: &str) -> bool {
    arg.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("magnet:?")) || arg.to_lowercase().ends_with(".torrent") && !arg.starts_with('-')
}
/// Hands it to the copy that runs, or starts one first.
pub fn open_torrent(arg: &str) {
    let v = if is_link(arg) { json!({ "kind": "torrent", "url": arg }) } else { json!({ "kind": "file", "path": std::path::absolute(arg).unwrap_or_default() }) };
    let line = v.to_string();
    if hand::ask(&line).is_some() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).creation_flags(DETACHED_PROCESS.0 | CREATE_BREAKAWAY_FROM_JOB.0).spawn();
    }
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(250));
        if hand::ask(&line).is_some() {
            return;
        }
    }
}
fn is_link(arg: &str) -> bool {
    arg.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_message_of_the_browser_is_one_line() {
        let mut b = vec![];
        write(&mut b, "{\"a\": \"x\\ny\"}").unwrap();
        assert_eq!(read(&mut b.as_slice()).as_deref(), Some("{\"a\":\"x\\ny\"}"));
        assert_eq!(read(&mut [255u8, 255, 255, 255, 1].as_slice()), None);
        assert_eq!(read(&mut [2u8, 0, 0, 0, b'{'].as_slice()), None);
    }
    #[test]
    fn magnet_links_are_taken_and_given_back() {
        let soft = format!(r"Software\SmoothTest{}", std::process::id());
        let link = format!(r"{soft}\Classes\{LINK}\{RUN}");
        offer(&soft).unwrap();
        assert!(is_ours(&soft, LINK) && is_ours(&soft, FILE));
        offer(&soft).unwrap();
        take_back(&soft);
        assert!(is_free(&soft, LINK) && is_free(&soft, FILE));
        // Another program has them.
        util::reg_set_text(HKEY_CURRENT_USER, &link, "", "other.exe").unwrap();
        util::reg_set_text(HKEY_CURRENT_USER, &format!(r"{soft}\Classes\{FILE}"), "", "Other").unwrap();
        offer(&soft).unwrap();
        take_back(&soft);
        assert_eq!(util::reg_text(HKEY_CURRENT_USER, &link, "").as_deref(), Some("other.exe"));
        assert!(!is_free(&soft, FILE) && !is_ours(&soft, FILE));
        util::reg_delete_tree(HKEY_CURRENT_USER, &soft);
    }
    #[test]
    fn what_opens_as_a_torrent() {
        assert!(is_torrent("magnet:?xt=urn:btih:a") && is_torrent(r"C:\a b\x.Torrent"));
        assert!(!is_torrent("") && !is_torrent("--try") && !is_torrent("--x.torrent") && !is_torrent("chrome-extension://a/"));
    }
    #[test]
    fn the_extension_has_the_number_browsers_are_told() {
        let m: Value = serde_json::from_slice(FILES[0].1).unwrap();
        let key = m["key"].as_str().unwrap();
        // Base64 by hand, as nothing else here needs it.
        let d = |c: u8| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|x| *x == c).unwrap_or(0) as u32;
        let mut raw: Vec<u8> = key
            .as_bytes()
            .chunks(4)
            .flat_map(|q| {
                let n = q.iter().fold(0, |n, c| n << 6 | d(*c));
                [(n >> 16) as u8, (n >> 8) as u8, n as u8]
            })
            .collect();
        raw.truncate(raw.len() - key.bytes().filter(|c| *c == b'=').count());
        let id: String = util::sha256(&raw)[..32].chars().map(|c| (b'a' + c.to_digit(16).unwrap() as u8) as char).collect();
        assert_eq!(id, EXTENSION);
        let js = std::str::from_utf8(FILES[1].1).unwrap();
        assert!(js.contains(HOST) && !js.contains("fetch(") && !js.contains("http://"), "it talks to nobody but us");
    }
}
