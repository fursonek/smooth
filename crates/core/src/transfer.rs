//! Transfer only typed Smooth preferences. Unknown TOML, calendar links, icon paths and
//! custom usage feeds must never get copied to GitHub or activate on another computer.
use crate::config::Config;

pub const MAX_SIZE: usize = 512 * 1024;

// Custom usage IDs embed the feed URL or file path, even for a deleted feed.
fn local_id(id: &str) -> bool {
    id.contains(['#', ':', '\\', '?'])
}
fn restore_private<T: Clone>(dst: &mut std::collections::BTreeMap<String, T>, src: &std::collections::BTreeMap<String, T>) {
    dst.extend(src.iter().filter(|(k, _)| local_id(k)).map(|(k, v)| (k.clone(), v.clone())));
}

impl Config {
    pub fn portable(&self) -> Self {
        let mut copy = self.clone();
        copy.feeds.calendars.clear();
        copy.ai.sources.clear();
        copy.ai.claude_code = false;
        copy.ai.accounts.retain(|key, _| !local_id(key));
        copy.ai.expires.retain(|key, _| !local_id(key));
        copy.ai.billing.retain(|key, _| !local_id(key));
        copy.bar.icons.clear();
        copy
    }

    pub fn portable_text(&self) -> Option<String> {
        let text = toml::to_string_pretty(&self.portable()).ok()?;
        (text.len() <= MAX_SIZE).then_some(text)
    }

    /// The regular loader tolerates damaged sections to keep the desktop working.
    /// Import instead rejects incomplete snapshots, including valid but unrelated TOML.
    pub fn from_snapshot(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_SIZE {
            return None;
        }
        let raw = std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).ok()?;
        let table: toml::Table = raw.parse().ok()?;
        for (section, key) in [
            ("general", "language"),
            ("look", "theme"),
            ("bar", "order"),
            ("home", "media"),
            ("weather", "units"),
            ("search", "engine"),
            ("alerts", "seconds"),
            ("games", "step_aside"),
            ("feeds", "clipboard"),
            ("ai", "detail"),
        ] {
            table.get(section)?.as_table()?.get(key)?;
        }
        let mut cfg: Config = table.try_into().ok()?;
        if cfg.weather.town.as_ref().is_some_and(|t| !(-90.0..=90.0).contains(&t.lat) || !(-180.0..=180.0).contains(&t.lon)) {
            return None;
        }
        cfg.repair();
        Some(cfg.portable())
    }

    pub fn keep_local(&mut self, old: &Config) {
        self.feeds.calendars.clone_from(&old.feeds.calendars);
        self.ai.sources.clone_from(&old.ai.sources);
        // A portable snapshot cannot enable a status-line command on another PC.
        self.ai.claude_code = self.ai.claude && old.ai.claude && old.ai.claude_code;
        restore_private(&mut self.ai.accounts, &old.ai.accounts);
        restore_private(&mut self.ai.expires, &old.ai.expires);
        restore_private(&mut self.ai.billing, &old.ai.billing);
        self.bar.icons.clone_from(&old.bar.icons);
        self.general.welcomed = old.general.welcomed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Seat;
    use crate::subscription::{Cycle, Expiry, TRIPO};

    #[test]
    fn transfers_layout_and_dates_but_keeps_local_sources() {
        let mut a = Config::default();
        a.general.language = "zh-cn".into();
        a.bar.floating_panels = true;
        a.bar.icon_size = 30.0;
        a.bar.toggle_tray_pin("music");
        a.ai.tripo = Seat::Bar;
        a.ai.magpie = true;
        a.ai.antigravity = true;
        a.ai.set_cycle(TRIPO, Cycle::Monthly);
        a.ai.save_subscription(TRIPO, Expiry::parse("2028-01-31"));
        a.feeds.calendars.push("https://example.invalid/private-calendar".into());
        a.ai.sources.push("https://example.invalid/private-feed".into());
        a.bar.icons.insert("mail".into(), "private-file".into());
        let text = a.portable_text().unwrap();
        assert!(!text.contains("private-"));
        let mut b = Config::from_snapshot(text.as_bytes()).unwrap();
        assert_eq!(b, a.portable());
        let mut local = Config::default();
        local.feeds.calendars.push("local calendar".into());
        local.ai.sources.push("local feeds".into());
        local.bar.icons.insert("app".into(), "local path".into());
        b.keep_local(&local);
        assert_eq!(b.ai.sources, local.ai.sources);
        assert_eq!(b.feeds.calendars, local.feeds.calendars);
        assert_eq!(b.bar.icons, local.bar.icons);
        assert_eq!(b.ai.billing, a.ai.billing);
        assert_eq!(b.ai.expires, a.ai.expires);
    }

    #[test]
    fn importing_preferences_cannot_authorize_claude_code() {
        let mut sender = Config::default();
        sender.ai.claude = true;
        sender.ai.claude_code = true;
        let mut received = Config::from_snapshot(sender.portable_text().unwrap().as_bytes()).unwrap();
        received.keep_local(&Config::default());
        assert!(received.ai.claude && !received.ai.claude_code);
        received.ai.claude = false;
        received.keep_local(&sender);
        assert!(!received.ai.claude_code);
    }

    #[test]
    fn legacy_chinese_snapshot_retains_the_bar_and_accounts() {
        let mut a = Config::default();
        a.general.language = "zh".into();
        a.ai.magpie = true;
        a.ai.antigravity = true;
        a.ai.tripo = Seat::Bar;
        a.ai.tripo_auto = true;
        a.ai.set_cycle(TRIPO, Cycle::Yearly);
        a.ai.save_subscription(TRIPO, Expiry::parse("2028-02-29"));
        let raw = a.portable_text().unwrap().lines().filter(|s| !s.starts_with("claude =") && !s.starts_with("claude_code =")).collect::<Vec<_>>().join("\n");
        let loaded = Config::parse(&raw);
        assert_eq!(loaded.general.language, "zh-cn");
        assert!(!loaded.ai.claude);
        assert_eq!(loaded.ai, a.ai);
        assert_eq!(loaded.bar, a.bar);
        assert_eq!(Config::from_snapshot(raw.as_bytes()).unwrap(), loaded);
        assert_eq!(Config::parse(&loaded.portable_text().unwrap()), loaded);
    }

    #[test]
    fn imports_old_files_without_activating_external_sources() {
        let mut cfg = Config::default();
        cfg.feeds.calendars.push("https://example.invalid/secret".into());
        cfg.ai.sources.push("some-private-path".into());
        let raw = toml::to_string_pretty(&cfg).unwrap();
        let legacy = raw.lines().filter(|s| !s.starts_with("apps_on =") && !s.starts_with("icon_size =")).collect::<Vec<_>>().join("\n");
        assert_eq!(Config::from_snapshot(format!("\u{feff}{legacy}").as_bytes()), Some(cfg.portable()));
    }

    #[test]
    fn custom_source_ids_are_local_even_after_removing_the_feed() {
        let mut local = Config::default();
        for key in ["https://example.invalid/private?token=fake-secret#Private", r"D:\private\usage.json#Private"] {
            local.ai.accounts.insert(key.to_owned(), Seat::Bar);
            local.ai.set_cycle(key, Cycle::Monthly);
            local.ai.save_subscription(key, Expiry::parse("2028-01-31"));
        }
        let text = local.portable_text().unwrap();
        assert!(!text.contains("private") && !text.contains("fake-secret"));
        let mut from_other = Config::from_snapshot(toml::to_string_pretty(&local).unwrap().as_bytes()).unwrap();
        assert!(from_other.ai.accounts.is_empty() && from_other.ai.billing.is_empty() && from_other.ai.expires.is_empty());
        from_other.keep_local(&local);
        assert_eq!(from_other, local);
    }
    #[test]
    fn rejects_invalid_partial_or_oversized_input() {
        for t in ["", "[general]", "[bar]\norder=[]", "[ai]\ntripo=]"] {
            assert!(Config::from_snapshot(t.as_bytes()).is_none());
        }
        let text = Config::default().portable_text().unwrap();
        assert!(Config::from_snapshot(text.replace("media = true", "media = 5").as_bytes()).is_none());
        assert!(Config::from_snapshot(format!("{text}{}", " ".repeat(MAX_SIZE)).as_bytes()).is_none());
    }
}
