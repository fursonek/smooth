//! Only the keys below travel, in either direction. In particular, app IDs may be paths,
//! account IDs may contain secret URLs, and enabling a source is a local decision.
use crate::config::Config;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

pub const MAX_SIZE: usize = 512 * 1024;
pub const INVALID: &str = "Invalid or incomplete settings file.";
pub const WRITE: &str = "Could not save settings. Check the folder and free space.";
pub const LOCAL_CHANGE: &str = "Local settings changed. Please try again.";
pub const BACKUP: &str = "config.previous.toml";
pub type Result<T> = std::result::Result<T, &'static str>;

const FIELDS: &[(&str, &[&str])] = &[
    ("general", &["language", "size", "win_key", "alt_tab", "media_keys", "clips_key", "clock", "week_starts_monday"]),
    ("look", &["theme", "glass", "tint", "accent", "style", "speed", "marquee", "album_colour"]),
    ("bar", &["edge", "order", "all_screens", "apps_on", "floating_panels", "hide", "reserve_space", "icon_size", "magnify", "middle_click_closes", "labels", "disk"]),
    ("home", &["media", "timer", "stash", "todo", "calendar", "focus_minutes"]),
    ("weather", &["units"]),
    ("search", &["engine", "all_apps"]),
    ("alerts", &["do_not_disturb", "seconds"]),
    ("games", &["step_aside"]),
    ("ai", &["number", "count", "detail", "warn"]),
];

#[derive(Debug, PartialEq)]
pub struct Snapshot(toml::Table);

impl Snapshot {
    pub fn of(cfg: &Config) -> Result<Self> {
        // Even the two textual preferences (language and accent) must come from
        // the settings grammar, never raw free text from an old file.
        let mut checked = cfg.clone();
        checked.repair();
        let mut table = toml::Table::try_from(&checked).map_err(|_| INVALID)?;
        table.retain(|name, _| FIELDS.iter().any(|(section, _)| *section == name));
        for &(section, keys) in FIELDS {
            let group = table.get_mut(section).and_then(|x| x.as_table_mut()).ok_or(INVALID)?;
            group.retain(|name, _| keys.contains(&name));
            if group.len() != keys.len() {
                return Err(INVALID);
            }
        }
        Ok(Self(table))
    }

    pub fn text(&self) -> Result<String> {
        let text = toml::to_string_pretty(&self.0).map_err(|_| INVALID)?;
        (text.len() <= MAX_SIZE).then_some(text).ok_or(INVALID)
    }

    /// A full config from before export existed may lack newer bar options.
    /// The normal loader repairs individual broken values. Imports must parse in full.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_SIZE {
            return Err(INVALID);
        }
        let raw = std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).map_err(|_| INVALID)?;
        let table: toml::Table = raw.parse().map_err(|_| INVALID)?;
        let legacy = table.get("feeds").and_then(|f| f.get("clipboard")).is_some();
        for &(section, keys) in FIELDS {
            let group = table.get(section).and_then(|g| g.as_table()).ok_or(INVALID)?;
            for &key in keys {
                if !group.contains_key(key) && !(legacy && section == "bar" && matches!(key, "apps_on" | "floating_panels" | "icon_size" | "middle_click_closes" | "disk")) {
                    return Err(INVALID);
                }
            }
        }
        let cfg: Config = table.try_into().map_err(|_| INVALID)?;
        Self::of(&cfg)
    }

    pub fn apply(self, local: &Config) -> Result<Config> {
        let mut table = toml::Table::try_from(local).map_err(|_| INVALID)?;
        for (section, values) in self.0 {
            table.get_mut(&section).and_then(|x| x.as_table_mut()).ok_or(INVALID)?.extend(values.as_table().ok_or(INVALID)?.clone());
        }
        table.try_into().map_err(|_| INVALID)
    }
}

pub fn read_config(path: &Path) -> Result<Snapshot> {
    if !path.is_file() {
        return Err("Could not open the settings file.");
    }
    let mut bytes = Vec::new();
    let mut reader = std::fs::File::open(path).map_err(|_| "Could not open the settings file.")?.take(MAX_SIZE as u64 + 1);
    reader.read_to_end(&mut bytes).map_err(|_| INVALID)?;
    Snapshot::parse(&bytes)
}
pub fn export_to(cfg: &Config, path: &Path, home: &Path) -> Result<()> {
    let Some(folder) = path.parent() else { return Err(WRITE) };
    if !path.extension().is_some_and(|s| s.eq_ignore_ascii_case("toml")) {
        return Err("Save a .toml file outside the Smooth data folder.");
    }
    // Never let Save As bypass the review/backup path or overwrite a live data file.
    let dest = folder.canonicalize().map_err(|_| WRITE)?;
    let root = home.canonicalize().map_err(|_| WRITE)?;
    if dest.ancestors().any(|p| p == root || p.to_string_lossy().to_lowercase() == root.to_string_lossy().to_lowercase()) {
        return Err("Save a .toml file outside the Smooth data folder.");
    }
    let text = Snapshot::of(cfg)?.text()?;
    let tmp = folder.join(format!(".smooth-{}-{}.tmp", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));
    let mut f = std::fs::File::create_new(&tmp).map_err(|_| WRITE)?;
    let written = f.write_all(text.as_bytes()).and_then(|_| f.sync_all());
    drop(f);
    if written.and_then(|_| std::fs::rename(&tmp, path)).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(WRITE);
    }
    Ok(())
}

/// Prepare both files off the UI thread. No live file is touched before commit.
pub struct Prepared {
    live: std::path::PathBuf,
    staged: std::path::PathBuf,
    rollback: std::path::PathBuf,
    stamp: Option<std::time::SystemTime>,
}
impl Drop for Prepared {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.staged);
        let _ = fs::remove_file(&self.rollback);
    }
}
const BACKUP_ERROR: &str = "Backup failed. Local settings were not replaced.";

fn stamp(path: &Path) -> Result<Option<std::time::SystemTime>> {
    match fs::metadata(path) {
        Ok(info) => info.modified().map(Some).map_err(|_| LOCAL_CHANGE),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(LOCAL_CHANGE),
    }
}
impl Prepared {
    pub fn stage(home: &Path, now: &Config, next: &Config) -> Result<Self> {
        let live = home.join("config.toml");
        let stamp = stamp(&live)?;
        if stamp.is_some() {
            let raw = fs::read_to_string(&live).map_err(|_| LOCAL_CHANGE)?;
            let mut saved: Config = toml::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_| LOCAL_CHANGE)?;
            saved.repair();
            if saved != *now {
                return Err(LOCAL_CHANGE);
            }
        } else if *now != Config::default() {
            return Err(LOCAL_CHANGE);
        }
        let prepared = Self { live, stamp, staged: home.join("config.incoming.toml"), rollback: home.join("config.rollback.toml") };
        let undo = Snapshot::of(now)?.text()?;
        if Snapshot::parse(undo.as_bytes())?.apply(now)? != *now {
            return Err(BACKUP_ERROR);
        }
        next.save(&prepared.staged).map_err(|_| WRITE)?;
        crate::store::write_atomic(&prepared.rollback, undo.as_bytes()).map_err(|_| BACKUP_ERROR)?;
        Ok(prepared)
    }
    /// The caller has just checked the in-memory copy too. Keep the old rollback
    /// until the live file is in place, including if the editor has it locked.
    pub fn commit(self) -> Result<()> {
        if stamp(&self.live)? != self.stamp {
            return Err(LOCAL_CHANGE);
        }
        let backup = self.live.with_file_name(BACKUP);
        let older = self.live.with_file_name("config.older.toml");
        let existed = backup.try_exists().map_err(|_| BACKUP_ERROR)?;
        if existed {
            if !backup.is_file() {
                return Err(BACKUP_ERROR);
            }
            fs::rename(&backup, &older).map_err(|_| BACKUP_ERROR)?;
        }
        let result = fs::rename(&self.rollback, &backup).map_err(|_| BACKUP_ERROR).and_then(|()| fs::rename(&self.staged, &self.live).map_err(|_| WRITE));
        if result.is_err() {
            if existed {
                fs::rename(&older, &backup).map_err(|_| BACKUP_ERROR)?;
            } else {
                let _ = fs::remove_file(&backup);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Seat, Theme};
    use crate::feeds::Town;

    fn personal() -> Config {
        let mut c = Config::default();
        c.feeds.github = "private-user".into();
        c.general.name = "private-name".into();
        c.general.updates = false;
        c.general.replace_taskbar = false;
        c.general.welcomed = true;
        c.feeds.clipboard = false;
        c.home.notifications = false;
        c.alerts.codes = false;
        c.ai.t3 = false;
        c.ai.claude = false;
        c.ai.codex = false;
        c.feeds.calendars.push("https://example.invalid/private-calendar".into());
        c.ai.sources.push("https://example.invalid/private-feed".into());
        c.ai.accounts.insert("https://example.invalid/private-deleted#account".into(), Seat::Hidden);
        c.weather.town = Some(Town { name: "private-town".into(), region: "private-region".into(), lat: 51.7, lon: 19.4 });
        c.bar.icons.insert("mail".into(), "private-file".into());
        c.look.font = "private-font".into();
        c.games.exes.push("private-game".into());
        c.alerts.muted.push("private-chat".into());
        c.bar.pins = Some(vec![r"C:\private\tool.exe".into()]);
        c.bar.start_pins = Some(vec!["private-app".into()]);
        c.bar.hidden_apps.push("private-app".into());
        c.bar.toggle_tray_pin("private-tray");
        c
    }

    #[test]
    fn settings_travel_without_private_fields_or_activation_of_sources() {
        let mut source = personal();
        source.look.theme = Theme::Dark;
        source.general.language = "de".into();
        source.bar.icon_size = 30.0;
        source.general.win_key = false;
        let snapshot = Snapshot::of(&source).unwrap();
        let text = snapshot.text().unwrap();
        for key in ["private", "51.7", "accounts", "github", "clipboard", "updates", "claude", "pins", "sources", "notifications"] {
            assert!(!text.contains(key), "{key}");
        }
        let mut expected = Config::default();
        expected.look.theme = Theme::Dark;
        expected.general.language = "de".into();
        expected.bar.icon_size = 30.0;
        expected.bar.order.clone_from(&source.bar.order);
        expected.general.win_key = false;
        for raw in [text, toml::to_string_pretty(&source).unwrap()] {
            let parsed = Snapshot::parse(raw.as_bytes()).unwrap();
            assert_eq!(parsed, snapshot);
            assert_eq!(parsed.apply(&Config::default()).unwrap(), expected);
            assert_eq!(Snapshot::parse(raw.as_bytes()).unwrap().apply(&personal()).unwrap(), source);
        }
    }

    #[test]
    fn invalid_free_text_cannot_travel_as_a_language_or_colour() {
        let mut cfg = Config::default();
        cfg.general.language = "private".into();
        cfg.look.accent = "https://example.invalid/private".into();
        assert!(!Snapshot::of(&cfg).unwrap().text().unwrap().contains("private"));
    }
    #[test]
    fn accepts_complete_older_configs_and_drops_unknown_keys() {
        let c = Config::default();
        let raw = toml::to_string_pretty(&c).unwrap();
        let legacy = raw.lines().filter(|s| !s.starts_with("apps_on =") && !s.starts_with("icon_size =")).collect::<Vec<_>>().join("\n");
        let old = Snapshot::parse(format!("\u{feff}{legacy}\n[extra]\nsecret='private'").as_bytes()).unwrap();
        assert_eq!(old, Snapshot::of(&c).unwrap());
    }

    #[test]
    fn rejects_partial_invalid_or_oversized_snapshots() {
        for t in ["", "[general]", "[bar]\norder=[]", "[ai]\nnumber=]"] {
            assert_eq!(Snapshot::parse(t.as_bytes()), Err(INVALID));
        }
        let text = Snapshot::of(&Config::default()).unwrap().text().unwrap();
        for bad in [text.replace("media = true", "media = 5"), text.replace("media = true", ""), format!("{text}{}", " ".repeat(MAX_SIZE))] {
            assert_eq!(Snapshot::parse(bad.as_bytes()), Err(INVALID));
        }
    }
    fn restored(path: &Path) -> Result<Config> {
        read_config(path)?.apply(&Config::default())
    }
    fn replace(home: &Path, now: &Config, next: &Config) -> Result<()> {
        Prepared::stage(home, now, next)?.commit()
    }
    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "smooth-settings-{name}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn import_and_restore_can_be_undone() {
        let tmp = Temp::new("undo");
        let home = &tmp.0;
        let mut before = Config::default();
        before.general.name = "private".into();
        before.save(&home.join("config.toml")).unwrap();
        let mut next = before.clone();
        next.bar.icon_size = 30.;
        replace(home, &before, &next).unwrap();
        assert!(!fs::read_to_string(home.join(BACKUP)).unwrap().contains("private"));
        assert_eq!(read_config(&home.join(BACKUP)).unwrap().apply(&next).unwrap(), before);
        replace(home, &next, &before).unwrap();
        assert_eq!(read_config(&home.join(BACKUP)).unwrap().apply(&before).unwrap(), next);
        assert_eq!(Config::load(&home.join("config.toml")), before);
    }
    #[test]
    #[cfg(windows)]
    fn failed_live_write_keeps_the_existing_backup() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = Temp::new("lock");
        let home = &tmp.0;
        let current = Config::default();
        let mut old = current.clone();
        old.bar.icon_size = 21.;
        old.save(&home.join(BACKUP)).unwrap();
        current.save(&home.join("config.toml")).unwrap();
        let guard = fs::OpenOptions::new().read(true).share_mode(1).open(home.join("config.toml")).unwrap();
        assert_eq!(replace(home, &current, &old), Err(WRITE));
        drop(guard);
        assert_eq!(restored(&home.join(BACKUP)).unwrap(), old);
        assert_eq!(restored(&home.join("config.toml")).unwrap(), current);
    }
    #[test]
    fn external_edit_blocks_replacement() {
        let tmp = Temp::new("changed");
        let home = &tmp.0;
        let current = Config::default();
        let mut newer = current.clone();
        newer.bar.icon_size = 32.;
        newer.save(&home.join("config.toml")).unwrap();
        assert_eq!(replace(home, &current, &current), Err(LOCAL_CHANGE));
        assert_eq!(restored(&home.join("config.toml")).unwrap(), newer);
        assert!(!home.join(BACKUP).exists());
    }
    #[test]
    fn a_change_while_staging_stops_the_commit() {
        let tmp = Temp::new("raced");
        let home = &tmp.0;
        let current = Config::default();
        let mut newer = current.clone();
        newer.bar.icon_size = 32.;
        let staged = Prepared::stage(home, &current, &current).unwrap();
        newer.save(&home.join("config.toml")).unwrap();
        assert_eq!(staged.commit(), Err(LOCAL_CHANGE));
        assert_eq!(Config::load(&home.join("config.toml")), newer);
        assert!(!home.join(BACKUP).exists());
    }
    #[test]
    fn export_never_clobbers_live_preferences_or_adjacent_files() {
        let tmp = Temp::new("export");
        let home = tmp.0.join("data");
        fs::create_dir(&home).unwrap();
        let current = Config::default();
        assert!(export_to(&current, &home.join("config.toml"), &home).is_err());
        assert!(export_to(&current, &tmp.0.join("not-settings.exe"), &home).is_err());
        fs::write(tmp.0.join("my.tmp"), b"keep").unwrap();
        export_to(&current, &tmp.0.join("my.toml"), &home).unwrap();
        assert_eq!(fs::read(tmp.0.join("my.tmp")).unwrap(), b"keep");
        assert_eq!(restored(&tmp.0.join("my.toml")).unwrap(), current);
    }
}
