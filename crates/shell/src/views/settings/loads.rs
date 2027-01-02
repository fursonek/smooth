//! Downloads: where they come from, where they go, and how.
use super::windows::Thing;
use super::*;
use crate::loads::{folder, Do};

pub fn page(l: &mut List) {
    let st = l.ui.st;
    let (cfg, loads) = (&st.cfg.downloads, &st.loads);
    let set = |f: fn(&mut Config, u32), n: u32| Act::Set(Rc::new(move |c| f(c, n)));
    l.section("From your browser");
    l.toggle("Take over downloads from the browser", "They go on when it is closed. What does not work here stays with the browser", cfg.browser, |c| c.downloads.browser ^= true);
    match loads.browser {
        Some(_) => l.thing(Thing { lit: true, ..Thing::new(g::CHECK, "Your browser is connected", "Its downloads come here") }, &[]),
        None => {
            let b: Vec<(&str, Kind, Act)> = loads.browsers.iter().take(2).map(|n| (*n, Kind::Normal, Act::Load(Do::Browser(n)))).collect();
            l.thing(
                Thing::new(g::GLOBE, "Add Uni Launcher to your browser", if b.is_empty() { "Works with Brave, Chrome, Edge and Vivaldi" } else { "Needed once. Opens its page for extensions" }),
                &b,
            );
            l.button("The folder it asks for", &crate::browser::folder().to_string_lossy(), tr("Copy"), Act::Copy(crate::browser::folder().to_string_lossy().into_owned()));
            l.note("On that page: switch on “Developer mode”, choose “Load unpacked”, paste the folder there and confirm. The browser will say that it can read all websites: it needs that to send along your sign-in for the website a file comes from. It gives this only to Uni Launcher on this computer, and only for downloads.");
        }
    }
    l.section("How they are fetched");
    let own = folder(&st.cfg);
    l.button("Folder", &own, tr("Choose"), Act::Load(Do::Folder(false)));
    if !cfg.folder.is_empty() {
        l.button("Use the folder of Windows again", "", tr("Reset"), Act::Load(Do::Folder(true)));
    }
    let n = |list: &[u32], now: u32, f: fn(&mut Config, u32)| list.iter().map(|n| (n.to_string(), now == *n, set(f, *n))).collect::<Vec<_>>();
    l.choose("Connections for one file", "More can be faster; some websites allow only one", &n(&[1, 4, 8, 16], cfg.connections, |c, n| c.downloads.connections = n));
    l.choose("Files at the same time", "The others wait for their turn", &n(&[1, 3, 5, 10], cfg.at_once, |c, n| c.downloads.at_once = n));
    l.toggle("Show in Start", "What is under way, and what came today", cfg.in_start, |c| c.downloads.in_start ^= true);
    l.section("Torrents");
    l.button("Open torrents and magnet links here", "If another program has them, choose Uni Launcher on the page of Windows that opens", tr("Open"), Act::Load(Do::Torrents));
    l.toggle("Give to others while it downloads", "Off: nothing is uploaded, and some torrents come slower", cfg.share, |c| c.downloads.share ^= true);
    l.note("Each piece is checked, and nothing is started by itself. Others who have the same torrent can see the address of your connection, unless a VPN hides it. Whether a file is harmless nobody can promise: Windows scans it, and only take what you trust.");
}
