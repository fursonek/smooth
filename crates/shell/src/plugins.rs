//! Plugins: which there are, which of them run, and what they say.
use crate::app::{file, App, Tick};
use crate::jobs::Msg;
use crate::views::topic;
use smooth_core::config::{Config, Island};
use smooth_core::plugins::{self, Face, Id, Manifest, Member};
use smooth_platform::plugins::{snapshot, start, Event};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub fn dir() -> PathBuf {
    file("plugins")
}

pub struct Running {
    run: u32,
    process: smooth_platform::plugins::Plugin,
    visibility: Option<Cell<Option<bool>>>,
}

/// One process per folder, with separate selection, deadlines and faces for each island.
pub struct Group {
    run: u32,
    command: Vec<String>,
    process: Result<smooth_platform::plugins::Plugin, String>,
    members: Vec<(Id, Member)>,
    // Missing: hidden. None: visible and only interested in clicks.
    due: HashMap<Id, Option<Instant>>,
}

impl Group {
    fn select(&mut self, members: Vec<(Id, Member)>) {
        self.due.retain(|id, _| members.iter().any(|m| m.0 == *id && self.members.contains(m)));
        self.members = members;
    }

    fn update(&mut self, now: Instant, visible: impl Fn(Id) -> bool) -> Option<Instant> {
        let process = self.process.as_ref().ok()?;
        let mut ask = Vec::new();
        for (id, m) in &self.members {
            if !visible(*id) {
                self.due.remove(id);
                continue;
            }
            if self.due.get(id).is_none_or(|d| d.is_some_and(|t| t <= now)) {
                ask.push(m.id.as_str());
            }
        }
        if !ask.is_empty() {
            if !process.send(serde_json::json!({"update":ask}).to_string() + "\n") {
                return Some(now + Duration::from_secs(1));
            }
            for (id, m) in &self.members {
                if ask.contains(&m.id.as_str()) {
                    self.due.insert(*id, (m.every != 0).then(|| now + Duration::from_secs(m.every.into())));
                }
            }
        }
        self.due.values().flatten().copied().min()
    }

    fn click(&self, id: Id, what: &str) {
        if let (Ok(p), Some((_, m))) = (&self.process, self.members.iter().find(|m| m.0 == id)) {
            p.send(serde_json::json!({"island":m.id, "click":what}).to_string() + "\n");
        }
    }
}

/// The plugins in the folder, or what is wrong with them.
fn found() -> Vec<(Id, Result<Manifest, String>)> {
    let all = std::fs::read_dir(dir()).into_iter().flatten().flatten();
    let mut v: Vec<_> = all
        .filter_map(|f| {
            use std::io::Read;
            let file = std::fs::File::open(f.path().join("plugin.toml")).ok()?;
            let id = Id::new(&f.file_name().to_string_lossy())?;
            let mut data = String::new();
            let parsed = match file.take(65537).read_to_string(&mut data) {
                Ok(n) if n <= 65536 => plugins::manifest(id, &data),
                Ok(_) => Err("plugin.toml > 64 KiB".into()),
                Err(e) => Err(e.to_string()),
            };
            Some((id, parsed))
        })
        .flat_map(|(owner, parsed)| match parsed {
            Ok(m) => m.expand(owner).into_iter().map(|(id, m)| (id, Ok(m))).collect(),
            Err(e) => vec![(owner, Err(e))],
        })
        .collect();
    v.sort_by_key(|p| p.0.name());
    v
}

/// Those that are switched on, whatever their order.
pub fn on(c: &Config) -> Vec<Id> {
    let mut v: Vec<_> = c.bar.islands().filter_map(|i| if let Island::Plugin(id) = i { Some(id) } else { None }).collect();
    v.sort();
    v.dedup();
    v
}

/// A settings import may arrange existing plugins, but cannot opt the user into new programs.
pub fn keep_local(local: &Config, imported: &mut Config) {
    for id in on(imported) {
        let i = Island::Plugin(id);
        if local.bar.zone(i).is_none() {
            imported.bar.put(i, None);
        }
    }
    for id in on(local) {
        let i = Island::Plugin(id);
        if imported.bar.zone(i).is_none() {
            imported.bar.put(i, local.bar.zone(i));
        }
    }
}

fn earliest(dates: &HashMap<Id, Instant>, busy: bool, visible: impl Fn(Id) -> bool) -> Option<(Id, Instant)> {
    if busy {
        return None;
    }
    dates.iter().filter_map(|(&id, &due)| visible(id).then_some((id, due))).min_by_key(|p| p.1)
}

impl App {
    /// Look what is there, start what is on the bar and end the rest.
    pub fn plugins(&mut self) {
        let old = std::mem::replace(&mut self.st.plugins, found());
        let wanted = on(&self.st.cfg);
        let removed: Vec<_> = self
            .st
            .faces
            .keys()
            .copied()
            .filter(|id| !wanted.contains(id) || self.st.plugin(*id).is_none() || old.iter().find(|p| p.0 == *id).and_then(|p| p.1.as_ref().ok()) != self.st.plugin(*id))
            .collect();
        for id in removed {
            self.stop_plugin(id);
        }
        self.sync_groups(&wanted);
        for id in wanted {
            // One that has ended stays that way until it is asked for again.
            if self.st.faces.contains_key(&id) {
                continue;
            }
            self.st.changed_plugins.push(id);
            let Some(m) = self.st.plugin(id) else { continue };
            if m.shared.is_some() {
                continue;
            }
            if m.refresh_seconds.is_some() {
                self.snapshots.insert(id, Instant::now());
                self.st.faces.insert(id, Ok(Face::default()));
                continue;
            }
            let command = m.command.clone();
            self.runs = self.runs.wrapping_add(1);
            let (run, link) = (self.runs, self.link.clone());
            let face = match start(dir().join(id.name()), command, move |e| link.send(Msg::Plugin(id, run, e))) {
                Ok(process) => {
                    let visibility = m.visibility.then(|| Cell::new(None));
                    self.running.insert(id, Running { run, process, visibility });
                    Ok(Face::default())
                }
                Err(e) => Err(e.to_string()),
            };
            self.st.faces.insert(id, face);
        }
        self.dirty |= topic::PLUGINS | topic::VIEW;
    }

    fn sync_groups(&mut self, wanted: &[Id]) {
        let mut selected: HashMap<Id, Vec<(Id, Member)>> = HashMap::new();
        for &id in wanted {
            if let Some((owner, member)) = self.st.plugin(id).and_then(|m| m.shared.as_ref()) {
                selected.entry(*owner).or_default().push((id, member.clone()));
            }
        }
        self.groups.retain(|owner, g| selected.get(owner).is_some_and(|v| self.st.plugin(v[0].0).is_some_and(|m| m.command == g.command)));
        for (owner, members) in selected {
            let g = self.groups.entry(owner).or_insert_with(|| {
                self.runs = self.runs.wrapping_add(1);
                let (run, link) = (self.runs, self.link.clone());
                let command = self.st.plugin(members[0].0).unwrap().command.clone();
                let process = start(dir().join(owner.name()), command.clone(), move |e| link.send(Msg::Plugin(owner, run, e))).map_err(|e| e.to_string());
                Group { run, process, command, members: vec![], due: HashMap::new() }
            });
            for (id, _) in &members {
                if !g.members.iter().any(|m| m.0 == *id) || !self.st.faces.contains_key(id) {
                    self.st.faces.insert(*id, g.process.as_ref().map(|_| Face::default()).map_err(Clone::clone));
                    self.st.changed_plugins.push(*id);
                    g.due.remove(id);
                }
            }
            g.select(members);
        }
        if self.groups.is_empty() {
            self.cancel(Tick::SharedUpdate);
        }
    }

    pub fn update_groups(&mut self) {
        if self.groups.is_empty() {
            return;
        }
        self.cancel(Tick::SharedUpdate);
        let now = Instant::now();
        let mut groups = std::mem::take(&mut self.groups);
        let next = groups.values_mut().filter_map(|g| g.update(now, |id| self.plugin_visible(id))).min();
        self.groups = groups;
        if let Some(due) = next {
            self.at(Tick::SharedUpdate, due);
        }
    }

    fn stop_plugin(&mut self, id: Id) {
        if let Some(p) = self.running.remove(&id) {
            self.cancel(Tick::PluginTimeout(id, p.run));
        }
        self.snapshots.remove(&id);
        self.st.faces.remove(&id);
    }

    pub fn plugin_visibility(&self) {
        for (&id, p) in &self.running {
            let Some(last) = &p.visibility else { continue };
            let visible = self.plugin_visible(id);
            if last.get() != Some(visible) && p.process.send(format!("{{\"visible\":{visible}}}\n")) {
                last.set(Some(visible));
            }
        }
    }

    // Keep only the next wake-up. Stagger automatic runs to avoid starting a whole
    // group of Python interpreters at login. Hidden islands keep their due date.
    fn next_plugin(&self) -> Option<(Id, Instant)> {
        if self.snapshots.is_empty() {
            return None;
        }
        let busy = self.running.keys().any(|id| self.st.plugin(*id).is_some_and(|m| m.refresh_seconds.is_some()));
        earliest(&self.snapshots, busy, |id| self.plugin_visible(id))
    }

    pub fn schedule_plugins(&mut self) {
        if self.snapshots.is_empty() && !self.waiting(Tick::PluginUpdate) {
            return;
        }
        self.cancel(Tick::PluginUpdate);
        if let Some((_, due)) = self.next_plugin() {
            self.at(Tick::PluginUpdate, due);
        }
    }

    pub fn update_plugin(&mut self) {
        if let Some((id, due)) = self.next_plugin() {
            if due <= Instant::now() {
                self.request_snapshot(id, "{}\n".into());
            }
        }
        self.schedule_plugins();
    }

    fn request_snapshot(&mut self, id: Id, request: String) {
        if self.running.contains_key(&id) || !self.st.faces.contains_key(&id) {
            return;
        }
        let Some(m) = self.st.plugin(id) else { return };
        self.snapshots.remove(&id);
        self.runs = self.runs.wrapping_add(1);
        let (run, link) = (self.runs, self.link.clone());
        match snapshot(dir().join(id.name()), m.command.clone(), request, move |e| link.send(Msg::Plugin(id, run, e))) {
            Ok(process) => {
                self.running.insert(id, Running { run, process, visibility: None });
                self.after(Tick::PluginTimeout(id, run), 15_000);
            }
            Err(e) => {
                self.st.faces.insert(id, Err(e.to_string()));
                self.st.changed_plugins.push(id);
                self.dirty |= topic::PLUGINS;
            }
        }
    }

    pub fn plugin_said(&mut self, id: Id, run: u32, e: Event) {
        if let Some(g) = self.groups.get_mut(&id).filter(|g| g.run == run) {
            match e {
                Event::Line(line) => {
                    for (member, face) in plugins::replies(&line, &g.members) {
                        self.publish_plugin(member, Ok(face));
                    }
                }
                Event::End(why) => {
                    g.process = Err(why.clone());
                    let ids: Vec<_> = g.members.iter().map(|m| m.0).collect();
                    for member in ids {
                        self.publish_plugin(member, Err(why.clone()));
                    }
                }
                Event::Snapshot(_) => {}
            }
            return;
        }
        // The last words of a copy that was switched off already.
        if self.running.get(&id).is_none_or(|p| p.run != run) {
            return;
        }
        let face = match e {
            Event::Snapshot(result) => {
                self.cancel(Tick::PluginTimeout(id, run));
                self.running.remove(&id);
                let face = result.and_then(|s| plugins::face(&s).ok_or_else(|| "Invalid JSON".into()));
                if let (Ok(_), Some(seconds)) = (&face, self.st.plugin(id).and_then(|m| m.refresh_seconds).filter(|&s| s != 0)) {
                    self.snapshots.insert(id, Instant::now() + Duration::from_secs(seconds.into()));
                }
                self.schedule_plugins();
                face
            }
            Event::Line(l) => match plugins::face(&l) {
                Some(f) => Ok(f),
                None => return,
            },
            Event::End(why) => {
                self.running.remove(&id);
                Err(why)
            }
        };
        self.publish_plugin(id, face);
    }
    fn publish_plugin(&mut self, id: Id, face: Result<Face, String>) {
        if self.st.faces.get(&id) != Some(&face) {
            self.st.faces.insert(id, face);
            if !self.st.changed_plugins.contains(&id) {
                self.st.changed_plugins.push(id);
            }
            self.dirty |= topic::PLUGINS;
        }
    }
    pub fn click_plugin(&mut self, id: Id, what: &str) {
        if let Some((owner, _)) = self.st.plugin(id).and_then(|m| m.shared.as_ref()) {
            if let Some(g) = self.groups.get(owner) {
                g.click(id, what);
            }
        } else if self.st.plugin(id).is_some_and(|m| m.refresh_seconds.is_some()) {
            self.request_snapshot(id, plugins::click(what));
        } else if let Some(p) = self.running.get(&id) {
            p.process.send(plugins::click(what));
        }
    }
    pub fn restart_plugin(&mut self, id: Id) {
        if let Some((owner, _)) = self.st.plugin(id).and_then(|m| m.shared.as_ref()) {
            self.groups.remove(owner);
        }
        self.stop_plugin(id);
        self.plugins();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Zone;

    #[test]
    fn group_members_keep_independent_positions_after_reload() {
        let owner = Id::new("mygroup").unwrap();
        let a = Island::Plugin(owner.member("clock").unwrap());
        let b = Island::Plugin(owner.member("counter").unwrap());
        let mut cfg = Config::default();
        cfg.bar.put(a, Some(Zone::Left));
        cfg.bar.put(b, Some(Zone::Right));
        let mut loaded = Config::parse(&cfg.text().unwrap());
        assert_eq!(loaded.bar.zone(a), Some(Zone::Left));
        assert_eq!(loaded.bar.zone(b), Some(Zone::Right));
        assert_eq!(on(&loaded).len(), 2);
        loaded.bar.put(a, None);
        assert_eq!(on(&loaded), [owner.member("counter").unwrap()]);
    }

    #[test]
    #[ignore = "requires python.exe on PATH"]
    fn shared_python_round_trip() {
        let owner = Id::new("sample").unwrap();
        let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python");
        let dir = std::env::temp_dir().join(format!("smooth-group-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The editable tutorial may have a different set of islands on each machine.
        std::fs::copy(src.join("smooth_plugin.py"), dir.join("smooth_plugin.py")).unwrap();
        std::fs::write(
            dir.join("main.py"),
            r#"from smooth_plugin import Group, Island
app = Group()
count = 0
@app.island("Clock", every=1)
def clock(click):
    return Island("12:00")
@app.island("Counter")
def counter(click):
    global count
    if click == "plus":
        count += 1
    return Island(str(count))
app.run()
"#,
        )
        .unwrap();
        let output = std::process::Command::new("python.exe").args(["-B", "-S", "main.py", "--manifest"]).current_dir(&dir).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let m = plugins::manifest(owner, &String::from_utf8(output.stdout).unwrap()).unwrap();
        let command = m.command.clone();
        let members: Vec<_> = m.expand(owner).into_iter().map(|(id, m)| (id, m.shared.unwrap().1)).collect();
        let clock = owner.member("clock").unwrap();
        let counter = owner.member("counter").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let p = start(dir.clone(), command.clone(), move |e| drop(tx.send(e))).unwrap();
        let mut g = Group { run: 1, process: Ok(p), command, members: members.clone(), due: HashMap::new() };
        let receive = || {
            let Event::Line(line) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("unexpected exit") };
            plugins::replies(&line, &members)
        };
        let now = Instant::now();
        assert_eq!(g.update(now, |_| false), None);
        assert_eq!(g.update(now, |_| true), Some(now + Duration::from_secs(1)));
        assert_eq!(receive().into_iter().map(|p| p.0).collect::<Vec<_>>(), [clock, counter]);
        g.click(counter, "plus");
        let reply = receive();
        assert_eq!((reply[0].0, reply[0].1.text.as_str()), (counter, "1"));
        g.update(now + Duration::from_secs(1), |_| true);
        let reply = receive();
        assert_eq!((reply.len(), reply[0].0), (1, clock));
        g.select(vec![members[0].clone()]);
        g.click(counter, "plus");
        g.select(members.clone());
        assert_eq!(g.update(now + Duration::from_secs(2), |id| id == counter), None);
        assert_eq!(receive()[0].1.text, "1");
        drop(g);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Event::End(_))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn imports_do_not_enable_programs() {
        let local = Config::parse("[bar]\nleft = ['plugin:local']");
        let mut imported = Config::parse("[bar]\nright = ['plugin:foreign']");
        keep_local(&local, &mut imported);
        assert_eq!(on(&imported), [Id::new("local").unwrap()]);
        assert_eq!(imported.bar.left, local.bar.left);
    }

    #[test]
    fn hidden_and_busy_snapshots_wait_without_a_periodic_wakeup() {
        let [a, b] = ["sooner", "later"].map(|s| Id::new(s).unwrap());
        let now = Instant::now();
        let later = now + Duration::from_secs(60);
        let dates = HashMap::from([(a, now), (b, later)]);
        assert_eq!(earliest(&dates, false, |_| false), None);
        assert_eq!(earliest(&dates, true, |_| true), None);
        assert_eq!(earliest(&dates, false, |id| id == b), Some((b, later)));
        assert_eq!(earliest(&dates, false, |_| true), Some((a, now)));
    }

    #[test]
    #[ignore = "requires python.exe on PATH"]
    fn python_snapshot_round_trip() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python");
        let program = "from smooth_plugin import Island, snapshot; snapshot(lambda click: Island('Ready' if click is None else click))";
        for (request, expected) in [("{}\n".into(), "Ready"), (plugins::click("Привет"), "Привет"), (plugins::click(""), "")] {
            let command = ["python.exe", "-B", "-S", "-c", program].map(String::from).to_vec();
            let (tx, rx) = std::sync::mpsc::channel();
            let _job = snapshot(dir.clone(), command, request, move |event| drop(tx.send(event))).unwrap();
            let Ok(Event::Snapshot(Ok(line))) = rx.recv_timeout(Duration::from_secs(10)) else { panic!("expected one reply followed by a successful process exit") };
            assert_eq!(plugins::face(&line).unwrap().text, expected);
        }
    }

    #[test]
    fn plugins_follow_all_three_zones_and_are_off_by_default() {
        let mut cfg = Config::default();
        let id = Id::new("test").unwrap();
        assert!(on(&cfg).is_empty());
        for zone in [Zone::Left, Zone::Middle, Zone::Right] {
            cfg.bar.put(Island::Plugin(id), Some(zone));
            assert_eq!(on(&cfg), [id]);
            assert_eq!(on(&Config::parse(&cfg.text().unwrap())), [id]);
        }
        cfg.bar.put(Island::Plugin(id), None);
        assert!(on(&cfg).is_empty());
    }
}
