//! Print what the modules see. `cargo run -p smooth-platform --example probe -- wins apps`
use smooth_platform::*;
use std::time::Instant;
fn show<T: std::fmt::Debug>(what: &'static str) -> Post<T> {
    std::sync::Arc::new(move |v| println!("{what}: {v:?}"))
}
fn wait(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}
/// Whether a file is what the filters ask for, by its metadata.
fn fits(q: &smooth_core::query::Query, path: &str) -> bool {
    let Ok(m) = std::fs::metadata(path) else { return false };
    let day = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| smooth_core::date::Date::of(util::to_local(t.as_secs() as i64)));
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase());
    (q.exts.is_empty() || ext.is_some_and(|e| q.exts.contains(&e)))
        && q.size.0.is_none_or(|n| m.len() >= n)
        && q.size.1.is_none_or(|n| m.len() <= n)
        && q.changed.0.is_none_or(|d| day >= Some(d))
        && q.changed.1.is_none_or(|d| day <= Some(d))
}
fn main() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    for a in std::env::args().skip(1) {
        let t = Instant::now();
        println!("== {a}");
        match a.as_str() {
            "sys" => {
                println!("{:?}", util::system_look());
                for m in util::monitors() {
                    println!("{m:?}");
                }
                println!("local-utc {} idle {} name set: {}", util::local_now() - util::now(), util::idle_seconds(), !util::user_name().is_empty());
            }
            "wins" => {
                let l = wins::Lister::default();
                for w in l.list() {
                    println!("{} [{}] {} min={} full={:?}", w.title.chars().take(24).collect::<String>(), w.aumid, w.exe, w.minimized, wins::fullscreen(w.hwnd));
                }
                let t = Instant::now();
                l.list();
                println!("second listing {:?}", t.elapsed());
            }
            "apps" => {
                let v = apps::installed();
                println!("{} apps, {:?}", v.len(), t.elapsed());
                for a in v.iter().step_by((v.len() / 12).max(1)) {
                    println!("{a:?}");
                }
                for a in v.iter().filter(|a| std::env::args().skip(2).any(|n| a.name.to_lowercase().contains(&n.to_lowercase()) || a.target.to_lowercase().contains(&n.to_lowercase()))) {
                    println!("asked for {a:?}");
                }
                println!("games: {:?}", apps::steam().iter().map(|a| &a.name).collect::<Vec<_>>());
                println!("pins: {:#?}", apps::taskbar_pins());
                println!("recent: {}", apps::recent(8).len());
            }
            "icons" => {
                for id in
                    apps::taskbar_pins().into_iter().map(|p| p.id).chain(apps::installed().into_iter().rev().take(std::env::var("ICONS").ok().and_then(|n| n.parse().ok()).unwrap_or(24)).map(|a| a.id))
                {
                    let t = Instant::now();
                    println!("{id}: {:?} {:?}", apps::icon(&id, 64), t.elapsed());
                }
            }
            "audio" => {
                let tx = audio::start(show("sound"));
                let _ = tx.send(audio::Cmd::Watch(true));
                audio::listen(String::new(), show("levels"));
                wait(700);
                audio::stop_listening();
            }
            "media" => {
                let _tx = media::start(show("track"), show("players"));
                wait(900);
            }
            "net" => {
                let tx = net::start(show("net"));
                let _ = tx.send(net::Cmd::Scan);
                let _ = tx.send(net::Cmd::Devices);
                wait(4000);
            }
            "power" => {
                println!("{:?} {:?}", power::battery(), power::mode());
                println!("{:?}", power::plans());
                let tx = power::brightness(show("screens"));
                let _ = tx.send(power::Cmd::Refresh);
                wait(2500);
            }
            "stats" => {
                let mut s = stats::Sampler::default();
                s.sample(true, true);
                s.top(5, false);
                wait(500);
                let t = Instant::now();
                println!("{:?} in {:?}", s.sample(true, true), t.elapsed());
                let t = Instant::now();
                println!("{:#?} in {:?}", s.top(4, false), t.elapsed());
            }
            // What is in there is nobody's business.
            "bookmarks" => println!("{} in {:?}", bookmarks::read().len(), t.elapsed()),
            "clip" => println!(
                "{}",
                match clipboard::read(0) {
                    Some(clipboard::Clip::Text(t)) => format!("text, {} characters", t.chars().count()),
                    Some(clipboard::Clip::Files(f)) => format!("{} files", f.len()),
                    Some(clipboard::Clip::Image(p)) => format!("{p:?}"),
                    Some(clipboard::Clip::Png(b)) => format!("PNG, {} bytes", b.len()),
                    None => "nothing".into(),
                }
            ),
            "notes" => {
                let _tx = notify::start(std::sync::Arc::new(|e| match e {
                    notify::Event::Denied => println!("denied"),
                    notify::Event::All(v, new) => println!("{} notes from {:?}, new {new:?}", v.len(), v.iter().map(|n| &n.app).collect::<Vec<_>>()),
                }));
                wait(2500);
            }
            // With `SMOOTH_HOME` somewhere else, so that it does not get into the way of a Smooth that is running.
            "index" => {
                println!("changed: {} in {:?}, {:?}", index::update(), t.elapsed(), index::state());
                for round in ["first", "again"] {
                    for q in ["smooth", "invoice", "launcher.rs", "cargo.toml", "pdf", "slash", "ext:rs", "size:>1gb", "dm:today", "e"] {
                        let t = Instant::now();
                        let hits = index::search(q, 40, &|| true).unwrap_or_default();
                        println!("{round} {q}: {} in {:?}", hits.len(), t.elapsed());
                    }
                }
                let t = Instant::now();
                println!("changed: {} in {:?}", index::update(), t.elapsed());
                let t = Instant::now();
                index::save();
                println!("saved in {:?}", t.elapsed());
            }
            "files" => {
                // What follows is searched for, and what is found is compared with what the disk says. No names are shown.
                let asked: Vec<String> = std::env::args().skip_while(|a| a != "files").skip(1).collect();
                for q in &asked {
                    let t = Instant::now();
                    let eight = files::search(q, 8).map(|v| v.len());
                    let took = t.elapsed();
                    let hits = files::search(q, 400);
                    let parsed = smooth_core::query::parse(q, smooth_core::date::Date::of(util::local_now()));
                    let fit = hits.iter().flatten().filter(|h| fits(&parsed, &h.path)).count();
                    println!("{q}: {:?} found, {fit} fit, the first eight: {eight:?} in {took:?}", hits.as_ref().map(|v| v.len()));
                }
                if !asked.is_empty() {
                    return;
                }
                for q in ["smooth", "zdj", "pdf"] {
                    let t = Instant::now();
                    let r = files::search(q, 8);
                    println!("{q}: {:?} in {:?}", r.map(|v| v.len()), t.elapsed());
                    let t = Instant::now();
                    println!("  elsewhere: {} in {:?}", files::elsewhere(q, 8).len(), t.elapsed());
                }
            }
            "tidy" => util::give_back(),
            // Time to look at the process from outside.
            "pause" => wait(4000),
            "tray" => {
                let (tx, rx) = std::sync::mpsc::channel();
                tray::start(std::sync::Arc::new(move |e| {
                    let _ = tx.send(e);
                }));
                wait(3000);
                tray::stop();
                let last = rx.try_iter().filter_map(|e| if let tray::Event::Icons(v) = e { Some(v) } else { None }).last().unwrap_or_default();
                for i in last {
                    let exe = util::process_path(tray::owner_pid(&i)).unwrap_or_default();
                    println!("{} uid={} hidden={} of windows={} picture={}", exe.rsplit('\\').next().unwrap_or(""), i.uid, i.hidden, i.of_windows(), i.image.is_some());
                }
            }
            "wall" => {
                let p = wallpaper::current(100, 100);
                if let wallpaper::Picture::File(f) = &p {
                    println!("{f}");
                }
                let mut x = wallpaper::pixels(&p, 320, 180);
                println!("accent {:?}", smooth_core::color::accent(&x.rgba()).map(|c| c.hex()));
                x.blur(8);
                println!("{} choices", wallpaper::choices(60).len());
            }
            "web" => println!("{:?}", web::get("https://api.open-meteo.com/v1/forecast?latitude=52&longitude=21&current=temperature_2m").map(|t| t.len())),
            "privacy" => {
                privacy::watch(show("in use"));
                wait(200);
            }
            _ => println!("unknown"),
        }
        println!("   {:?}", t.elapsed());
    }
}
