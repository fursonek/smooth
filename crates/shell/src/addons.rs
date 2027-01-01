//! Manifest discovery and snapshots from local programs. Never launch a manifest.
use crate::app::{file, App, Tick};
use crate::jobs::Msg;
use crate::views::topic;
use smooth_core::addons::{self, Calendar, Catalog, Manifest, Update};
use smooth_core::i18n::tr;
use smooth_core::{date::Date, ics, store};
use smooth_platform::web;
use smooth_platform::{credentials, files, util};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Runtime {
    watch: Option<files::Watch>,
    scanning: bool,
    again: bool,
    pub prompting: bool,
    dock: Option<(isize, String)>,
    status: BTreeMap<String, isize>,
    told: Option<Instant>,
}

fn sidecar(path: &Path) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".sha256");
    name.into()
}

fn bounded(path: &Path, max: u64) -> Option<Vec<u8>> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(max + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= max).then_some(data)
}

fn verified(path: &Path, max: u64) -> Option<(Vec<u8>, String)> {
    let expected = String::from_utf8(bounded(&sidecar(path), 80)?).ok()?;
    let data = bounded(path, max)?;
    let digest = util::sha256(&data);
    addons::valid_digest(expected.trim(), &digest).then_some((data, digest))
}

fn checked_text(path: &Path) -> Result<String, &'static str> {
    if path.symlink_metadata().is_ok_and(|m| m.len() > 16384) {
        return Err("> 16 KiB");
    }
    String::from_utf8(verified(path, 16384).ok_or("SHA-256")?.0).map_err(|_| "UTF-8")
}

pub(crate) fn read(path: &Path) -> Option<String> {
    checked_text(path).ok()
}

fn calendar(path: &Path, day: Date, cached: Option<&Arc<Calendar>>) -> Option<Arc<Calendar>> {
    let (data, digest) = verified(path, 2 << 20)?;
    if let Some(c) = cached.filter(|c| c.digest == digest && c.day == day) {
        return Some(c.clone());
    }
    let text = ics::decode_file(data)?;
    if !ics::whole(&text) {
        return None;
    }
    let events = ics::events(&text, day.add(-60), day.add(370), &util::to_local);
    Some(Arc::new(Calendar { digest, day, events }))
}

fn plain_folder(dir: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    dir.symlink_metadata().is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

/// Existing flat providers keep working until their files are moved together.
pub(crate) fn manifest_path(dir: &Path, id: &str) -> std::path::PathBuf {
    let folder = dir.join(id);
    if plain_folder(&folder) && folder.join("manifest.toml").is_file() {
        folder.join("manifest.toml")
    } else {
        dir.join(format!("{id}.toml"))
    }
}

fn modified(path: &Path) -> Option<i64> {
    let stamp = path.symlink_metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    (stamp <= util::now()).then_some(stamp)
}

// Do not attribute a stale report to an unrelated process that reused the PID.
fn listener_running(bin: &Path, pid: u32, at: i64) -> bool {
    if !plain_folder(bin) {
        return false;
    }
    let Some(exe) = util::process_path(pid) else { return false };
    let path = Path::new(&exe);
    path.parent() == Some(bin)
        && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && util::started(pid).and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|t| t.as_secs() as i64 <= at)
}

fn scan(dir: &Path, enabled: &BTreeSet<String>, cached: &BTreeMap<String, Arc<Calendar>>) -> Catalog {
    let day = Date::of(util::local_now());
    let mut catalog = Catalog::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        catalog.invalid.push("addons".into());
        return catalog;
    };
    let mut entries: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().is_some_and(|x| x == "toml") {
                let id = path.file_stem()?.to_str()?.to_owned();
                return Some((id, path.clone(), path));
            }
            let id = e.file_name().to_str()?.to_owned();
            if !plain_folder(&path) || !path.join("manifest.toml").exists() {
                return None;
            }
            let data = path.join("data");
            if data.symlink_metadata().is_ok() && !plain_folder(&data) {
                catalog.invalid.push(format!("{id}/data"));
                return None;
            }
            Some((id.clone(), path.join("manifest.toml"), data.join(id)))
        })
        .take(65)
        .collect();
    if entries.len() > 64 {
        catalog.invalid.push("addons > 64".into());
    }
    entries.sort_by_key(|(id, _, _)| (!enabled.contains(id), id.clone()));
    for (id, manifest, path) in entries.into_iter().take(64) {
        let id = id.as_str();
        let parsed = addons::valid_id(id).then_some(()).ok_or("ID").and_then(|_| checked_text(&manifest)).and_then(|t| addons::parse_manifest(&t));
        let m = match parsed {
            Ok(m) => m,
            Err(reason) => {
                catalog.invalid.push(format!("{id} · {reason}"));
                continue;
            }
        };
        if let Some(other) = catalog.conflict(id, &m) {
            catalog.conflicts.push((id.into(), other.into()));
            continue;
        }
        if let Some((_, version)) = previous(&manifest, &m) {
            catalog.previous.insert(id.into(), version);
        }
        let invalid = catalog.invalid.len();
        let widget = if enabled.contains(id) && m.provides_card() && !m.inbox {
            if m.needs_endpoint() {
                let meta = path.with_extension("collections.json");
                if let Some(data) = verified(&meta, 512 << 10).and_then(|(bytes, _)| addons::collections(&bytes)) {
                    catalog.collections.insert(id.into(), data);
                } else if meta.exists() {
                    catalog.invalid.push(format!("{id}.collections.json"));
                }
            }
            if m.caldav {
                let report = path.with_extension("sync.json");
                if let Some(status) = verified(&report, 128 << 10).and_then(|(bytes, _)| addons::reports(&bytes)) {
                    for key in status.keys() {
                        let entry = format!("{id}:{key}");
                        let ics = path.with_extension(format!("{key}.ics"));
                        if let Some(c) = calendar(&ics, day, cached.get(&entry)) {
                            catalog.calendars.insert(entry, c);
                        } else if ics.exists() {
                            catalog.invalid.push(format!("{id}.{key}.ics"));
                        }
                    }
                    catalog.sync.insert(id.into(), status);
                } else if report.exists() {
                    catalog.invalid.push(format!("{id}.sync.json"));
                }
            } else if m.calendar {
                if let Some(c) = calendar(&path.with_extension("ics"), day, cached.get(id)) {
                    catalog.calendars.insert(id.into(), c);
                } else if path.with_extension("ics").exists() {
                    catalog.invalid.push(format!("{id}.ics"));
                }
            }
            let json = path.with_extension("json");
            if json.exists() {
                match checked_text(&json).and_then(|s| addons::widget(&s).ok_or("JSON")) {
                    Ok(w) if !w.rows.is_empty() && m.panel.is_none() => {
                        catalog.invalid.push(format!("{id}.json · rows / panel"));
                        None
                    }
                    Ok(w) => Some(w),
                    Err(reason) => {
                        catalog.invalid.push(format!("{id}.json · {reason}"));
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        if enabled.contains(id) {
            use addons::{Activity, Connection, Heartbeat, Problem};
            let mut info = Activity::default();
            if widget.is_some() {
                info.data = modified(&path.with_extension("json"));
            } else if let Some(sync) = catalog.sync.get(id) {
                info.data = modified(&path.with_extension("sync.json"));
                if sync.values().any(|s| matches!(s.state.as_str(), "auth" | "network" | "error")) {
                    info.problem = Some(Problem::Sync);
                }
            } else if catalog.calendars.contains_key(id) {
                info.data = modified(&path.with_extension("ics"));
            }
            let status = path.with_extension("status.json");
            if status.exists() {
                info.heartbeat = verified(&status, 1024).and_then(|(bytes, _)| {
                    let report: Heartbeat = serde_json::from_slice(&bytes).ok()?;
                    let at = modified(&status)?;
                    info.running = report.pid.map(|pid| listener_running(&dir.join(id).join("bin"), pid, at));
                    Some((at, report.state))
                });
                match info.heartbeat {
                    None => catalog.invalid.push(format!("{id}.status.json")),
                    Some(_) if info.running == Some(true) && info.connection(util::now()).is_none() => info.problem = Some(Problem::Unresponsive),
                    Some((_, Connection::Error)) if info.connection(util::now()).is_some() => info.problem = Some(Problem::Connection),
                    _ => {}
                }
            }
            if catalog.invalid.len() != invalid {
                info.problem = Some(Problem::Data);
            }
            catalog.activity.insert(id.into(), info);
        }
        catalog.items.insert(id.into(), (m, widget));
    }
    catalog
}

fn backup(path: &Path) -> std::path::PathBuf {
    path.with_extension("toml.previous")
}

fn previous(path: &Path, current: &Manifest) -> Option<(String, String)> {
    let candidate = read(&backup(path))?;
    let old = addons::manifest(&candidate)?;
    let installed = read(path)?;
    if &addons::manifest(&installed)? != current || !addons::replacement(&old, smooth_core::release::Version::parse(&current.version)?, installed.as_bytes()) {
        return None;
    }
    Some((candidate, old.version))
}

fn replace_pair(path: &Path, before: &str, bytes: &[u8]) -> Option<()> {
    if read(path)?.as_str() != before {
        return None;
    }
    let sum = util::sha256(bytes);
    store::write_atomic(path, bytes).ok()?;
    if store::write_atomic(&sidecar(path), sum.as_bytes()).is_ok() && verified(path, 16384).is_some_and(|(_, digest)| digest == sum) {
        return Some(());
    }
    store::write_atomic(path, before.as_bytes()).ok()?;
    store::write_atomic(&sidecar(path), util::sha256(before.as_bytes()).as_bytes()).ok()?;
    None
}

fn rollback(path: &Path, current: &Manifest, expected: &str) -> Option<()> {
    let before = read(path)?;
    let (candidate, version) = previous(path, current)?;
    if version != expected || &addons::manifest(&before)? != current {
        return None;
    }
    replace_pair(path, &before, candidate.as_bytes())
}

fn install(path: &Path, old: &Manifest, r: &smooth_core::release::Release, bytes: &[u8]) -> Option<()> {
    let before = read(path)?;
    if bytes.len() as u64 != r.size || !addons::valid_digest(&r.sum, &util::sha256(bytes)) || !addons::replacement(old, r.version, bytes) || &addons::manifest(&before)? != old {
        return None;
    }
    let saved = backup(path);
    if saved.symlink_metadata().is_ok() || sidecar(&saved).symlink_metadata().is_ok() {
        let prior = read(&saved)?;
        if addons::manifest(&prior)?.repository != old.repository {
            return None;
        }
        replace_pair(&saved, &prior, before.as_bytes())?;
    } else {
        create(&saved, before.as_bytes()).ok()?;
        if create(&sidecar(&saved), util::sha256(before.as_bytes()).as_bytes()).is_err() {
            let _ = std::fs::remove_file(&saved);
            return None;
        }
    }
    if read(&saved)? != before {
        return None;
    }
    replace_pair(path, &before, bytes)
}

#[derive(Default)]
pub enum Install {
    #[default]
    Idle,
    Reading,
    Preview(Box<Package>),
    Saving,
    Failed,
    Conflict(String),
}

pub struct Package {
    pub id: String,
    pub manifest: Manifest,
    bytes: Vec<u8>,
    digest: String,
}

fn latest(repo: &str) -> Option<String> {
    web::get_up_to(&format!("https://api.github.com/repos/{repo}/releases/latest"), 512 << 10).ok()
}

fn package(repo: &str, json: &str, fetch: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<Package> {
    let (id, r) = addons::release(repo, json)?;
    let bytes = fetch(&r.url)?;
    if bytes.len() as u64 != r.size || !addons::valid_digest(&r.sum, &util::sha256(&bytes)) {
        return None;
    }
    let manifest = addons::manifest(std::str::from_utf8(&bytes).ok()?)?;
    (manifest.repository == repo && manifest.version == r.version.to_string()).then_some(Package { id, manifest, bytes, digest: r.sum })
}

fn create(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create_new(path)?;
    if let Err(e) = f.write_all(bytes).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

fn add(dir: &Path, p: &Package) -> Option<()> {
    let catalog = scan(dir, &BTreeSet::new(), &BTreeMap::new());
    let path = dir.join(format!("{}.toml", p.id));
    if catalog.conflict(&p.id, &p.manifest).is_some()
        || catalog.items.len() + catalog.invalid.len() + catalog.conflicts.len() >= 64
        || ["toml", "json", "ics"].iter().any(|ext| {
            let other = path.with_extension(ext);
            other.symlink_metadata().is_ok() || sidecar(&other).symlink_metadata().is_ok()
        })
        || !addons::valid_digest(&p.digest, &util::sha256(&p.bytes))
    {
        return None;
    }
    if !addons::valid_id(&p.id) {
        return None;
    }
    let folder = dir.join(&p.id);
    std::fs::create_dir(&folder).ok()?;
    let path = folder.join("manifest.toml");
    let sum = sidecar(&path);
    let dirs = ["bin", "data", "locales"];
    let result = (|| {
        for sub in dirs {
            std::fs::create_dir(folder.join(sub))?;
        }
        create(&sum, p.digest.as_bytes())?;
        if let Err(e) = create(&path, &p.bytes) {
            let _ = std::fs::remove_file(&sum);
            return Err(e);
        }
        Ok(())
    })();
    if result.is_err() {
        for sub in dirs {
            let _ = std::fs::remove_dir(folder.join(sub));
        }
        let _ = std::fs::remove_dir(folder);
    }
    result.ok()
}

// Resolve the add-on from the running executable, never from an ID supplied in a message.
fn owner(h: isize) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(util::hwnd(h), Some(&mut pid));
    }
    let path = util::process_path(pid)?;
    let dir = Path::new(&path).parent()?.strip_prefix(file("addons")).ok()?;
    let id = dir.parent()?.to_str()?;
    (dir.file_name()? == "bin" && addons::valid_id(id)).then(|| id.to_owned())
}
fn status_icon(h: isize, host: isize) -> Option<char> {
    use windows::{core::w, Win32::UI::WindowsAndMessaging::GetPropW};
    let hwnd = util::hwnd(h);
    unsafe {
        if GetPropW(hwnd, w!("SmoothStatusHost")).0 as isize != host {
            return None;
        }
        let icon = GetPropW(hwnd, w!("SmoothStatusIcon")).0 as usize;
        (0xe000..=0xf8ff).contains(&icon).then(|| char::from_u32(icon as u32))?
    }
}
fn status_message(h: isize, host: isize, action: isize) {
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{PostMessageW, WM_APP},
    };
    unsafe {
        let _ = PostMessageW(Some(util::hwnd(h)), WM_APP + 5, WPARAM(host as usize), LPARAM(action));
    }
}
impl App {
    fn standalone(&self, id: &str) -> bool {
        self.st.addons.items.get(id).is_some_and(|p| p.enabled) && self.st.catalog.items.get(id).is_some_and(|(m, _)| m.standalone)
    }
    pub fn register_status(&mut self, h: isize) {
        // Registration can arrive before the first asynchronous catalog scan.
        if let Some(id) = owner(h).filter(|_| status_icon(h, self.link_host()).is_some()) {
            self.st.status_buttons.remove(&id);
            if let Some(old) = self.addons.status.insert(id, h).filter(|old| *old != h) {
                if status_icon(old, self.link_host()).is_some() {
                    status_message(old, self.link_host(), 0);
                }
            }
        }
        self.dirty |= topic::KEYBOARD;
    }
    pub fn sync_status(&mut self) -> bool {
        use smooth_core::config::{Island, Symbol};
        if self.addons.status.is_empty() && self.st.status_buttons.is_empty() {
            return false;
        }
        let host = self.link_host();
        let visible = self.st.cfg.status.shows(Symbol::Clock) && self.screens.iter().any(|s| s.m.primary && self.st.islands_on(s.m.id).any(|i| i == Island::Status));
        let mut changed = false;
        self.addons.status.retain(|id, h| {
            let icon = status_icon(*h, host);
            let show = visible && self.st.addons.items.get(id).is_some_and(|p| p.enabled) && self.st.catalog.items.get(id).is_some_and(|(m, _)| m.standalone);
            if let Some(icon) = icon.filter(|_| show) {
                if self.st.status_buttons.get(id) != Some(&icon) {
                    self.st.status_buttons.insert(id.clone(), icon);
                    status_message(*h, host, 1);
                    changed = true;
                }
            } else if self.st.status_buttons.remove(id).is_some() {
                if icon.is_some() {
                    status_message(*h, host, 0);
                }
                changed = true;
            }
            icon.is_some()
        });
        changed
    }
    pub fn toggle_status(&self, id: &str) {
        if let Some(&h) = self.addons.status.get(id) {
            let host = self.link_host();
            if self.st.status_buttons.contains_key(id) && self.standalone(id) && status_icon(h, host).is_some() {
                status_message(h, host, 2);
            }
        }
    }
    pub fn addon_dock(&mut self, h: isize) {
        if self.addons.dock.as_ref().is_none_or(|(old, _)| *old != h) {
            let Some(id) = owner(h).filter(|id| self.standalone(id)) else { return };
            self.addons.dock = Some((h, id));
        }
        self.dirty |= topic::VIEW;
    }
    pub fn dock_bounds(&mut self) -> Option<windows::Win32::Foundation::RECT> {
        use windows::{core::w, Win32::UI::WindowsAndMessaging::*};
        let (handle, id) = self.addons.dock.as_ref()?;
        let h = util::hwnd(*handle);
        let mut r = Default::default();
        if self.standalone(id) && unsafe { IsWindowVisible(h).as_bool() && GetPropW(h, w!("SmoothDockHost")).0 as isize == self.link_host() && GetWindowRect(h, &mut r).is_ok() } {
            return Some(r);
        }
        self.addons.dock = None;
        None
    }

    pub fn preview_addon(&mut self, url: &str) {
        if matches!(self.st.install_addon, Install::Reading | Install::Saving) {
            return;
        }
        self.dirty |= topic::VIEW;
        let Some(repo) = addons::github(url).map(str::to_owned) else {
            self.st.install_addon = Install::Failed;
            return;
        };
        self.st.install_addon = Install::Reading;
        let link = self.link.clone();
        util::thread("addon-preview", move || {
            let p = latest(&repo).and_then(|json| package(&repo, &json, |url| web::fetch(url, 16384, |_| {}).ok()));
            link.send(Msg::AddonPreview(p.map(Box::new)));
        });
    }

    pub fn install_addon(&mut self) {
        let Install::Preview(p) = &self.st.install_addon else { return };
        if addons::github(self.st.draft(crate::state::Field::AddonRepo)) != Some(p.manifest.repository.as_str()) {
            return;
        }
        let Install::Preview(p) = std::mem::replace(&mut self.st.install_addon, Install::Saving) else { return };
        self.dirty |= topic::VIEW;
        let link = self.link.clone();
        util::thread("addon-install", move || {
            let ok = add(&file("addons"), &p).is_some();
            link.send(Msg::AddonInstalled(p.id, ok));
        });
    }

    pub fn scan_addons(&mut self) {
        if self.addons.scanning {
            self.addons.again = true;
            return;
        }
        self.addons.scanning = true;
        let dir = file("addons");
        if self.addons.watch.is_none() && std::fs::create_dir_all(&dir).is_ok() {
            let link = self.link.clone();
            self.addons.watch = files::watch_tree(&dir, move || link.send(Msg::AddonsChanged));
        }
        let link = self.link.clone();
        let enabled = self.st.addons.items.iter().filter(|(_, p)| p.enabled).map(|(id, _)| id.clone()).collect();
        let cached = self.st.catalog.calendars.clone();
        util::thread("addons", move || link.send(Msg::Addons(scan(&dir, &enabled, &cached))));
    }

    pub fn update_addons(&mut self, catalog: Catalog) {
        self.addons.scanning = false;
        if std::mem::take(&mut self.addons.again) {
            self.after(Tick::Addons, 250);
        }
        // The file watcher cannot notify us when a listener stops writing.
        if catalog.activity.values().any(|a| a.running == Some(true)) {
            self.after(Tick::Addons, 30_000);
        }
        if catalog == self.st.catalog {
            return;
        }
        if catalog.acknowledge(&mut self.st.addons) {
            self.unsaved.addons = true;
        }
        if catalog.record_errors(&self.st.catalog, &mut self.st.addons, util::now()) {
            self.unsaved.addons = true;
        }
        if let Some((id, text)) = catalog.notice(&self.st.catalog, &self.st.addons) {
            if self.st.cfg.alerts.in_pill && self.addons.told.is_none_or(|t| t.elapsed() >= Duration::from_secs(5)) && !self.quiet() && self.st.toast.as_ref().is_none_or(|t| t.until <= Instant::now())
            {
                self.say(&format!("{} · {id}", tr("Add-ons")), text);
                self.addons.told = Some(Instant::now());
            }
        }
        if catalog.calendars != self.st.catalog.calendars {
            self.dirty |= topic::AGENDA;
        }
        self.st.addon_updates.retain(|id, _| self.st.catalog.items.get(id).map(|i| &i.0) == catalog.items.get(id).map(|i| &i.0));
        if self.st.expanded_addon.as_ref().is_some_and(|id| !catalog.items.contains_key(id)) {
            self.st.expand_addon(None);
        }
        for (id, accounts) in &catalog.collections {
            if self.st.catalog.collections.get(id) == Some(accounts) {
                continue;
            }
            let Some(prefs) = self.st.addons.items.get_mut(id) else { continue };
            for a in &mut prefs.accounts {
                if let Some(rows) = accounts.get(&a.key) {
                    if a.calendars.is_empty() {
                        self.st.expanded_accounts.insert(a.key.clone());
                    }
                    a.refresh(rows.clone());
                    self.unsaved.addons = true;
                    self.dirty |= topic::AGENDA;
                }
            }
        }
        if self.unsaved.addons {
            self.after(Tick::Save, 400);
        }
        self.st.catalog = catalog;
        self.dirty |= topic::VIEW | topic::PILL;
    }

    pub fn update_addon(&mut self, id: String, restore: Option<String>) {
        let Some((m, _)) = self.st.catalog.items.get(&id) else { return };
        if restore.is_none() && !self.st.addons.items.get(&id).is_some_and(|p| p.enabled) {
            return;
        }
        let (repo, version) = (m.repository.clone(), m.version.clone());
        let release = match self.st.addon_updates.get(&id) {
            Some(Update::Checking | Update::Installing) => return,
            Some(Update::Available(r)) => Some(r.clone()),
            _ => None,
        };
        self.st.addon_updates.insert(id.clone(), if release.is_some() || restore.is_some() { Update::Installing } else { Update::Checking });
        self.dirty |= topic::VIEW;
        let link = self.link.clone();
        util::thread("addon-update", move || {
            let path = manifest_path(&file("addons"), &id);
            let run = || {
                let old = addons::manifest(&read(&path)?)?;
                if old.repository != repo || old.version != version {
                    return None;
                }
                if let Some(target) = restore {
                    rollback(&path, &old, &target)?;
                    link.send(Msg::AddonsChanged);
                    Some(Update::Current)
                } else if let Some(r) = release {
                    let bytes = web::fetch(&r.url, 16384, |_| {}).ok()?;
                    install(&path, &old, &r, &bytes)?;
                    link.send(Msg::AddonsChanged);
                    Some(Update::Current)
                } else {
                    let response = latest(&repo)?;
                    addons::check(&id, &old, &response)
                }
            };
            let result = run().unwrap_or(Update::Failed);
            link.send(Msg::AddonUpdate(id, repo, version, result));
        });
    }

    pub fn addon_credential(&mut self, id: String, key: Option<String>, url: Option<String>) {
        let Some((m, _)) = self.st.catalog.items.get(&id) else { return };
        let Some(prefs) = self.st.addons.items.get(&id) else { return };
        if self.addons.prompting || !prefs.enabled || !m.credentials || m.needs_endpoint() != key.is_some() {
            return;
        }
        let existing = prefs.accounts.iter().find(|a| Some(&a.key) == key.as_ref());
        let address = url.as_deref().or_else(|| existing.map(|a| a.url.as_str()));
        if key.is_some() && !address.is_some_and(addons::valid_endpoint) {
            return;
        }
        self.st.addon_connection = None;
        self.addons.prompting = true;
        let link = self.link.clone();
        let title = format!("{} · {}", m.name(), address.unwrap_or(tr("Credential Manager")));
        let address = address.map(str::to_owned);
        util::thread("credential", move || {
            let mut failed = None;
            let mut calendars = Vec::new();
            let result = credentials::prompt(&id, key.as_deref(), &title, |user, password| {
                let Some(url) = &address else { return Ok(()) };
                link.send(Msg::CheckingCredential(id.clone()));
                web::dav::discover(url, user, password).map(|list| calendars = list).inspect_err(|e| {
                    let reason = match web::http_status(e) {
                        Some(code @ (401 | 403)) => format!("Login / {} · HTTP {code}", tr("Password")),
                        Some(code @ 500..=599) => format!("HTTP {code} · {}", tr("Try again")),
                        Some(code) => format!("URL · HTTP {code}"),
                        None => "HTTPS · CalDAV · URL".into(),
                    };
                    failed = Some(format!("{} · {reason}", tr("Could not connect")));
                })
            })
            .map_err(|_| failed.unwrap_or_else(|| tr("That did not work").into()));
            let new_account = key.zip(address).map(|(key, url)| (id, addons::Account { key, url, paused: false, request: String::new(), options: Default::default(), calendars }));
            link.send(Msg::Credential(result, new_account));
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::State;
    use smooth_core::release::{Release, Version};

    #[test]
    #[ignore = "set SMOOTH_TEST_MANIFEST to a local manifest, optionally SMOOTH_TEST_RELEASE=1 to compare the live release"]
    fn check_external_addon() {
        let path = std::path::PathBuf::from(std::env::var_os("SMOOTH_TEST_MANIFEST").unwrap());
        let bytes = read(&path).expect("file and sha256");
        let manifest = addons::manifest(&bytes).expect("valid manifest");
        if std::env::var_os("SMOOTH_TEST_RELEASE").is_some() {
            let repo = &manifest.repository;
            let response = match std::env::var_os("SMOOTH_TEST_RELEASE_JSON") {
                Some(path) => std::fs::read_to_string(path).expect("release metadata from gh api"),
                None => latest(repo).expect("GitHub latest release"),
            };
            let remote = package(repo, &response, |url| Some(web::fetch(url, 16384, |_| {}).expect("download"))).expect("verified manifest");
            assert_eq!(remote.id, path.file_stem().unwrap().to_str().unwrap());
            assert_eq!(remote.bytes, bytes.as_bytes());
            let dir = std::env::temp_dir().join(format!("smooth-live-{}-{}", std::process::id(), util::local_now()));
            std::fs::create_dir(&dir).unwrap();
            add(&dir, &remote).expect("install");
            let catalog = scan(&dir, &BTreeSet::new(), &BTreeMap::new());
            assert!(catalog.items[&remote.id].0 == manifest);
            assert!(matches!(addons::check(&remote.id, &manifest, &response), Some(Update::Current)));
            assert!(dir.join(&remote.id).join("manifest.toml").is_file());
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn diagnostics_require_a_live_listener_in_the_expected_directory() {
        let exe = std::env::current_exe().unwrap();
        let bin = exe.parent().unwrap();
        let pid = std::process::id();
        assert!(listener_running(bin, pid, util::now()));
        assert!(!listener_running(bin, pid, 0));
        assert!(!listener_running(bin.parent().unwrap(), pid, util::now()));
        let mut a = addons::Activity { heartbeat: Some((10, addons::Connection::Offline)), running: Some(true), ..Default::default() };
        assert!(a.connection(130) == Some(addons::Connection::Offline));
        assert!(a.connection(131).is_none());
        a.running = Some(false);
        assert!(a.connection(20).is_none());
    }

    #[test]
    fn connection_reports_require_a_verified_recent_heartbeat_and_an_enabled_provider() {
        use addons::{Connection, Problem};
        let dir = std::env::temp_dir().join(format!("smooth-heartbeat-{}", windows::core::GUID::new().unwrap().to_u128()));
        std::fs::create_dir(&dir).unwrap();
        let save = |name: &str, text: &str| {
            let path = dir.join(name);
            create(&path, text.as_bytes()).unwrap();
            create(&sidecar(&path), util::sha256(text.as_bytes()).as_bytes()).unwrap();
        };
        save("test.toml", "name='Test'\nrepository='demo/test'\nversion='1.0.0'");
        save("test.json", r#"{"summary":"file"}"#);
        let scan_test = || scan(&dir, &BTreeSet::from(["test".into()]), &BTreeMap::new());
        assert!(scan_test().activity["test"].heartbeat.is_none());
        save("test.status.json", r#"{"state":"connected"}"#);
        let c = scan_test();
        let a = &c.activity["test"];
        let at = a.heartbeat.unwrap().0;
        assert!(a.data.is_some() && a.connection(at + 120) == Some(Connection::Connected));
        assert!(a.connection(at + 121).is_none());
        assert!(scan(&dir, &BTreeSet::new(), &BTreeMap::new()).activity.is_empty());
        std::fs::write(dir.join("test.status.json"), r#"{"state":"offline"}"#).unwrap();
        let c = scan_test();
        assert!(c.activity["test"].problem == Some(Problem::Data));
        assert!(c.activity["test"].heartbeat.is_none() && c.items["test"].1.is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn diagnosis_distinguishes_hash_schema_and_version() {
        let dir = std::env::temp_dir().join(format!("smooth-check-{}", windows::core::GUID::new().unwrap().to_u128()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("work.toml");
        let text = "repository='demo/work'\nversion='1.0.0'\nname='Calendar'\napi=42";
        let errors = || scan(&dir, &BTreeSet::new(), &BTreeMap::new()).invalid;
        std::fs::write(&path, text).unwrap();
        assert_eq!(errors(), ["work · SHA-256"]);
        std::fs::write(sidecar(&path), util::sha256(text.as_bytes())).unwrap();
        assert_eq!(errors(), ["work · API"]);
        std::fs::write(&path, "bad").unwrap();
        std::fs::write(sidecar(&path), util::sha256(b"bad")).unwrap();
        assert_eq!(errors(), ["work · TOML"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bundled_examples_match_their_checksums() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/addons");
        let c = scan(&dir, &BTreeSet::from(["agenda".into(), "transfer".into(), "queue".into()]), &BTreeMap::new());
        assert!(c.invalid.is_empty() && c.conflicts.is_empty());
        assert_eq!(c.items["queue"].1.as_ref().unwrap().rows.len(), 2);
        assert_eq!(c.items["transfer"].1.as_ref().unwrap().percent, Some(72));
        assert!(c.calendars["agenda"].events.iter().any(|e| e.title == "Plan tygodnia"));
    }

    #[test]
    fn preview_checks_github_digest_and_install_never_overwrites() {
        let text = "repository='demo/work'\nversion='1.0.0'\nname='Calendar'";
        let json = serde_json::json!({
            "tag_name":"v1.0.0","html_url":"https://github.com/demo/work/releases/tag/v1.0.0",
            "assets":[{"name":"work.toml","digest":format!("sha256:{}",util::sha256(text.as_bytes())),"size":text.len(),
            "browser_download_url":"https://github.com/demo/work/releases/download/v1.0.0/work.toml"}]
        })
        .to_string();
        let load = |s: &str| package("demo/work", &json, |_| Some(s.as_bytes().to_vec()));
        assert!(load(&text.replace("1.0.0", "1.0.1")).is_none());
        let p = load(text).unwrap();
        let dir = std::env::temp_dir().join(format!("smooth-install-{}-{}", std::process::id(), util::local_now()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("work.toml");
        std::fs::write(&path, "old").unwrap();
        assert!(add(&dir, &p).is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert!(!sidecar(&path).exists());
        std::fs::remove_file(&path).unwrap();
        let folder = dir.join("work");
        std::fs::create_dir(&folder).unwrap();
        assert!(add(&dir, &p).is_none());
        std::fs::remove_dir(&folder).unwrap();
        add(&dir, &p).unwrap();
        assert!(add(&dir, &p).is_none());
        let path = folder.join("manifest.toml");
        assert_eq!(manifest_path(&dir, "work"), path);
        for sub in ["data", "bin", "locales"] {
            assert!(folder.join(sub).is_dir());
        }
        assert_eq!(read(&path).unwrap(), text);
        let other = dir.join("other.toml");
        std::fs::copy(&path, &other).unwrap();
        std::fs::copy(sidecar(&path), sidecar(&other)).unwrap();
        let c = scan(&dir, &BTreeSet::from(["work".into()]), &BTreeMap::new());
        assert_eq!(c.conflicts, [("other".to_string(), "work".to_string())]);
        assert_eq!(c.items.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn account_snapshot_uses_only_selected_calendars_and_tracks_color_overrides() {
        let dir = std::env::temp_dir().join(format!("smooth-dav-{}", windows::core::GUID::new().unwrap().to_u128()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir_all(dir.join("work/data")).unwrap();
        let write = |suffix: &str, data: &str| {
            let path = if suffix == "toml" { dir.join("work/manifest.toml") } else { dir.join("work/data").join(format!("work.{suffix}")) };
            std::fs::write(&path, data).unwrap();
            std::fs::write(sidecar(&path), util::sha256(data.as_bytes())).unwrap();
        };
        write("toml", "repository='demo/work'\nversion='1.2.0'\nname='Calendar'\ncalendar=true\ncredentials=true\ncaldav=true");
        let account = "a".repeat(32);
        let source = "b".repeat(32);
        write("sync.json", &format!(r#"{{"{account}":{{"request":"1","success":"2026-12-01 09:00:00","attempt":"2026-12-01 09:10:00","state":"network","events":1}}}}"#));
        let day = Date::of(util::local_now());
        write(
            &format!("{account}.ics"),
            &format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART;VALUE=DATE:{}\nSUMMARY:Lunch\nX-SMOOTH-SOURCE:{source}\nEND:VEVENT\nEND:VCALENDAR", day.key().replace('-', "")),
        );
        let mut st = State::new(Default::default(), util::SystemLook { dark: true, transparency: true, animations: false, h24: true, language: "en", accent: None });
        st.catalog = scan(&dir, &BTreeSet::from(["work".into()]), &BTreeMap::new());
        assert_eq!(st.catalog.sync["work"][&account].state, "network");
        let p = st.addons.items.entry("work".into()).or_default();
        p.enabled = true;
        let mut a: addons::Account = serde_json::from_value(serde_json::json!({"key":account,"url":"https://example.test/"})).unwrap();
        let mut calendar = addons::Collection { id: source, url: "https://example.test/work/".into(), name: "Work".into(), enabled: false, color: "#7aa2f7".into(), local_color: String::new() };
        a.calendars.push(calendar.clone());
        p.accounts.push(a);
        assert!(st.agenda(day).is_empty());
        let a = &mut st.addons.items.get_mut("work").unwrap().accounts[0];
        a.calendars[0].enabled = true;
        a.calendars[0].local_color = "#f472b6".into();
        calendar.color = "#fb923c".into();
        a.refresh(vec![calendar]);
        assert_eq!(st.agenda(day)[0].6, smooth_core::color::Color::parse("#f472b6"));
        st.addons.items.get_mut("work").unwrap().accounts[0].calendars[0].local_color.clear();
        assert_eq!(st.agenda(day)[0].6, smooth_core::color::Color::parse("#fb923c"));
        st.addons.items.get_mut("work").unwrap().accounts[0].paused = true;
        assert!(st.agenda(day).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn calendar_is_visible_only_while_enabled_and_failed_updates_preserve_the_old_manifest() {
        let dir = std::env::temp_dir().join(format!("smooth-addons-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("work.toml");
        let text = "repository='example/work'\nversion='1.0.0'\nname='Calendar'\ncalendar=true";
        let day = Date::of(util::local_now());
        let today = format!("{:04}{:02}{:02}", day.y, day.m, day.d);
        let event = format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Lunch\nDTSTART:{today}T120000\nDTEND:{today}T130000\nEND:VEVENT\nEND:VCALENDAR");
        std::fs::write(&path, text).unwrap();
        assert!(read(&path).is_none());
        std::fs::write(sidecar(&path), util::sha256(text.as_bytes())).unwrap();
        let ics = dir.join("work.ics");
        std::fs::write(&ics, &event).unwrap();
        std::fs::write(sidecar(&ics), util::sha256(event.as_bytes())).unwrap();
        let mut st = State::new(Default::default(), util::SystemLook { dark: true, transparency: true, animations: false, h24: true, language: "en", accent: None });
        st.catalog = scan(&dir, &BTreeSet::from(["work".into()]), &BTreeMap::new());
        assert_eq!(st.count(day, 1), 0);
        st.addons.items.entry("work".into()).or_default().enabled = true;
        assert_eq!(st.agenda(day)[0].2, "Lunch");
        std::fs::write(&ics, event.replace("Lunch", "Other")).unwrap();
        let changed = scan(&dir, &BTreeSet::from(["work".into()]), &st.catalog.calendars);
        assert!(changed.calendars.is_empty());
        assert_eq!(changed.invalid, ["work.ics"]);
        st.addons.items.get_mut("work").unwrap().enabled = false;
        assert!(st.agenda(day).is_empty());
        let old = &st.catalog.items["work"].0;
        let next = text.replace("1.0.0", "1.1.0");
        let mut r = Release { version: Version(1, 1, 0), notes: vec![], url: String::new(), page: String::new(), sum: "0".repeat(64), size: next.len() as u64 };
        assert!(install(&path, old, &r, next.as_bytes()).is_none());
        assert_eq!(read(&path).unwrap(), text);
        r.sum = util::sha256(next.as_bytes());
        install(&path, old, &r, next.as_bytes()).unwrap();
        assert_eq!(read(&path).unwrap(), next);
        assert!(install(&path, old, &r, next.as_bytes()).is_none());
        let current = addons::manifest(&next).unwrap();
        assert_eq!(scan(&dir, &BTreeSet::new(), &BTreeMap::new()).previous["work"], "1.0.0");
        assert!(rollback(&path, &current, "0.9.0").is_none());
        let saved = backup(&path);
        std::fs::write(&saved, "corrupt").unwrap();
        assert!(rollback(&path, &current, "1.0.0").is_none());
        assert_eq!(read(&path).unwrap(), next);
        std::fs::write(&saved, text).unwrap();
        rollback(&path, &current, "1.0.0").unwrap();
        assert_eq!(read(&path).unwrap(), text);
        assert!(previous(&path, old).is_none());
        assert_eq!(std::fs::read_to_string(&ics).unwrap(), event.replace("Lunch", "Other"));
        install(&path, old, &r, next.as_bytes()).unwrap();
        std::fs::remove_file(sidecar(&saved)).unwrap();
        std::fs::remove_file(saved).unwrap();
        std::fs::write(&path, text).unwrap();
        assert!(read(&path).is_none());
        std::fs::remove_file(sidecar(&path)).unwrap();
        std::fs::remove_file(sidecar(&ics)).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(dir.join("work.ics")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
