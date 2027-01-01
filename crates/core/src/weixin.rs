//! Enriching flash alerts of `Weixin.exe` from the rows of its session list.
use std::collections::HashMap;

/// Maximum preview length in Unicode scalar values before truncation.
const MAX_PREVIEW: usize = 100;

/// Whether an executable path is `Weixin.exe`.
pub fn is_weixin_exe(path: &str) -> bool {
    path.rsplit(['\\', '/']).next().is_some_and(|name| name.eq_ignore_ascii_case("weixin.exe"))
}

/// One parsed row of Weixin's `session_list`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub sender: String,
    pub count: u32,
    /// Whether the unread badge was capped (e.g. `[99+条]`).
    pub capped: bool,
    pub preview: String,
}

/// A chat whose unread state advanced since the last snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delta {
    pub sender: String,
    pub count: u32,
    pub delta: u32,
    pub preview: String,
}

/// Enriched alert text ready for the existing notification UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub body: String,
}

/// Parses a leading Weixin unread badge such as `[3条] ` or `[99+条] `.
fn parse_badge(part: &str) -> Option<(u32, bool, &str)> {
    let rest = part.strip_prefix('[')?;
    let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if !(1..=6).contains(&digits_len) {
        return None;
    }
    let count: u32 = rest[..digits_len].parse().ok()?;
    let after_digits = &rest[digits_len..];
    let (capped, after_plus) = match after_digits.strip_prefix('+') {
        Some(r) => (true, r),
        None => (false, after_digits),
    };
    let tail = after_plus.strip_prefix("条]")?;
    Some((count, capped, tail.trim_start()))
}

impl Session {
    /// Parses the UI Automation `Name` of one `ListItem` in `session_list`.
    /// Returns `None` for malformed rows and muted chats (`消息免打扰`).
    pub fn parse(row: &str) -> Option<Self> {
        let trimmed = row.trim_end_matches(['\r', '\n']);
        let parts: Vec<&str> = trimmed.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
        if parts.len() < 3 {
            return None;
        }
        let sender = parts[0].trim();
        if sender.is_empty() {
            return None;
        }
        let mut body = Vec::new();
        let (mut count, mut capped) = (0u32, false);
        for (i, raw) in parts.iter().enumerate().skip(1) {
            let mut part = raw.trim();
            if part == "消息免打扰" {
                return None;
            }
            if i == 1 && part.ends_with("置顶") && part.chars().count() < 6 {
                continue;
            }
            if let Some((n, is_capped, rest)) = parse_badge(part) {
                count = n;
                capped = is_capped;
                part = rest;
            }
            if !part.is_empty() {
                body.push(part);
            }
        }
        // The last line in a Weixin session row is the timestamp.
        body.pop();
        let mut preview = body.join(" ");
        if preview.chars().count() > MAX_PREVIEW {
            let end = preview.char_indices().nth(MAX_PREVIEW).map_or(preview.len(), |(idx, _)| idx);
            preview.truncate(end);
            let trimmed_len = preview.trim_end().len();
            preview.truncate(trimmed_len);
            preview.push('…');
        }
        Some(Self { sender: sender.to_string(), count, capped, preview })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    count: u32,
    preview: u64,
}

// A capped badge can stay at 99+. Remember whether the text changed, without retaining it.
fn fingerprint(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Tracks the baseline of Weixin's session list and reports only new unread deltas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tracker {
    ready: bool,
    baseline: HashMap<String, Entry>,
}

impl Tracker {
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// Records the current session list as the baseline without emitting alerts.
    pub fn seed(&mut self, rows: &[String]) {
        self.baseline = snapshot(rows).into_iter().map(|s| (s.sender, Entry { count: s.count, preview: fingerprint(&s.preview) })).collect();
        self.ready = true;
    }

    /// None means that only the app can be named. An empty list is a repeated blink or a muted chat.
    pub fn flash(&mut self, rows: &[String]) -> Option<Vec<Delta>> {
        let first = !self.ready;
        let changes = self.update(rows);
        if changes.is_empty() {
            if rows.iter().all(|r| Session::parse(r).is_none() && !r.lines().any(|line| line.trim() == "消息免打扰")) {
                return None;
            }
        } else if first && (changes.len() != 1 || changes[0].count != 1) {
            // There may already have been unread messages when Smooth started.
            return None;
        }
        Some(changes)
    }

    /// Compares a new session list snapshot against the baseline, advances the baseline,
    /// and returns chats with new unread messages in list order.
    pub fn update(&mut self, rows: &[String]) -> Vec<Delta> {
        let current = snapshot(rows);
        let mut deltas = Vec::new();
        for s in &current {
            let prev = self.baseline.get(&s.sender);
            let prev_count = prev.map_or(0, |e| e.count);
            let is_new = s.count > prev_count || (s.capped && s.count > 0 && s.count == prev_count && !s.preview.is_empty() && prev.is_some_and(|e| e.preview != fingerprint(&s.preview)));
            if is_new {
                let delta = if s.count > prev_count { s.count - prev_count } else { 1 };
                deltas.push(Delta { sender: s.sender.clone(), count: s.count, delta, preview: s.preview.clone() });
            }
        }
        self.baseline = current.into_iter().map(|s| (s.sender, Entry { count: s.count, preview: fingerprint(&s.preview) })).collect();
        self.ready = true;
        deltas
    }
}

/// Parses rows into unique sessions, keeping list order and preferring higher unread counts on duplicate names.
fn snapshot(rows: &[String]) -> Vec<Session> {
    let mut out: Vec<Session> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let Some(s) = Session::parse(row) else { continue };
        if let Some(&pos) = index.get(&s.sender) {
            if s.count > out[pos].count {
                out[pos] = s;
            }
        } else {
            index.insert(s.sender.clone(), out.len());
            out.push(s);
        }
    }
    out
}

/// Formats unread deltas into title/body text for the existing toast UI.
/// When `show_preview` is false, message content is omitted.
pub fn format(deltas: &[Delta], show_preview: bool) -> Option<Alert> {
    match deltas {
        [] => None,
        [one] => {
            let title = if one.count > 1 { format!("{} ({})", one.sender, one.count) } else { one.sender.clone() };
            let body = if show_preview && !one.preview.is_empty() { one.preview.clone() } else { String::new() };
            Some(Alert { title, body })
        }
        many => {
            let title = if many.len() <= 3 { many.iter().map(|d| d.sender.as_str()).collect::<Vec<_>>().join(", ") } else { format!("{}, {} +{}", many[0].sender, many[1].sender, many.len() - 2) };
            let body = if show_preview { many.iter().filter(|d| !d.preview.is_empty()).take(3).map(|d| format!("{}: {}", d.sender, d.preview)).collect::<Vec<_>>().join("\n") } else { String::new() };
            Some(Alert { title, body })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn first_flash_and_repeated_blinks() {
        let mut t = Tracker::default();
        let first = rows(&["小明\n[1条] 你好\n10:01"]);
        assert_eq!(t.flash(&first).unwrap().len(), 1);
        assert_eq!(t.flash(&first), Some(vec![]));
        assert_eq!(t.flash(&rows(&["群聊\n消息免打扰\n[2条] 秘密\n10:02"])), Some(vec![]));
        assert_eq!(t.flash(&rows(&["unknown"])), None);
        assert_eq!(Tracker::default().flash(&rows(&["群聊\n[8条] 旧消息\n10:02"])), None);
    }

    #[test]
    fn matches_only_weixin_exe() {
        assert!(is_weixin_exe(r"C:\Program Files\Tencent\Weixin\Weixin.exe"));
        assert!(is_weixin_exe(r"D:/Apps/weixin.exe"));
        assert!(is_weixin_exe("WEIXIN.EXE"));
        assert!(!is_weixin_exe(r"C:\Program Files\Tencent\WeChat\WeChat.exe"));
        assert!(!is_weixin_exe(r"C:\Windows\explorer.exe"));
        assert!(!is_weixin_exe(""));
    }

    #[test]
    fn parses_normal_pinned_and_capped_rows() {
        let s = Session::parse("Alice\n[3条] 晚上一起吃饭吗\n14:23\n").unwrap();
        assert_eq!(s, Session { sender: "Alice".into(), count: 3, capped: false, preview: "晚上一起吃饭吗".into() });

        let pinned = Session::parse("工作群\r\n已置顶\r\n[99+条] Bob: 方案发你了\r\n15:01\r\n").unwrap();
        assert_eq!(pinned, Session { sender: "工作群".into(), count: 99, capped: true, preview: "Bob: 方案发你了".into() });

        let read = Session::parse("Charlie\n好的\n昨天\n").unwrap();
        assert_eq!(read, Session { sender: "Charlie".into(), count: 0, capped: false, preview: "好的".into() });
    }

    #[test]
    fn skips_muted_and_malformed_rows() {
        assert!(Session::parse("广告群\n[12条] 优惠券\n消息免打扰\n14:20").is_none());
        assert!(Session::parse("静音群\n消息免打扰\n[5条] hello\n14:20").is_none());
        assert!(Session::parse("OnlyTwoLines\n14:20").is_none());
        assert!(Session::parse("   \n[1条] hi\n14:20").is_none());
    }

    #[test]
    fn truncates_long_preview_on_char_boundary() {
        let long = "你".repeat(120);
        let row = format!("Alice\n[1条] {long}\n10:00");
        let s = Session::parse(&row).unwrap();
        assert_eq!(s.preview.chars().count(), MAX_PREVIEW + 1);
        assert!(s.preview.ends_with('…'));
    }

    #[test]
    fn baseline_deltas_skip_duplicates_and_muted() {
        let mut t = Tracker::default();
        assert!(!t.is_ready());
        t.seed(&rows(&["Bob\n[5条] old msg\n10:00", "Muted\n[10条] noise\n消息免打扰\n10:01", "Alice\nseen\n09:00"]));
        assert!(t.is_ready());

        // Same snapshot -> duplicate flash, no deltas.
        assert!(t.update(&rows(&["Bob\n[5条] old msg\n10:00", "Muted\n[11条] more noise\n消息免打扰\n10:02", "Alice\nseen\n09:00",])).is_empty());

        // Alice sends 1 message -> delta for Alice only.
        let d = t.update(&rows(&["Alice\n[1条] hi there\n10:03", "Bob\n[5条] old msg\n10:00", "Muted\n[12条] noise\n消息免打扰\n10:03"]));
        assert_eq!(d, vec![Delta { sender: "Alice".into(), count: 1, delta: 1, preview: "hi there".into() }]);

        // Repeated flash for the same unread state -> skipped.
        assert!(t.update(&rows(&["Alice\n[1条] hi there\n10:03", "Bob\n[5条] old msg\n10:00",])).is_empty());

        // Alice sends a second message -> count increases 1 -> 2.
        let d = t.update(&rows(&["Alice\n[2条] are you free?\n10:04", "Bob\n[5条] old msg\n10:00"]));
        assert_eq!(d, vec![Delta { sender: "Alice".into(), count: 2, delta: 1, preview: "are you free?".into() }]);

        // User reads Alice's chat -> unread drops to 0, no alert, baseline updated.
        assert!(t.update(&rows(&["Alice\nare you free?\n10:04", "Bob\n[5条] old msg\n10:00",])).is_empty());

        // Alice messages again after being read -> 0 -> 1 triggers again.
        let d = t.update(&rows(&["Alice\n[1条] ping\n10:05", "Bob\n[5条] old msg\n10:00"]));
        assert_eq!(d, vec![Delta { sender: "Alice".into(), count: 1, delta: 1, preview: "ping".into() }]);
    }

    #[test]
    fn capped_badge_detects_new_preview_only() {
        let mut t = Tracker::default();
        t.seed(&rows(&["大群\n[99+条] A: first\n10:00"]));
        assert!(t.update(&rows(&["大群\n[99+条] A: first\n10:00"])).is_empty());
        let d = t.update(&rows(&["大群\n[99+条] B: second\n10:01"]));
        assert_eq!(d, vec![Delta { sender: "大群".into(), count: 99, delta: 1, preview: "B: second".into() }]);
    }

    #[test]
    fn formats_single_and_multiple_chats_with_optional_preview() {
        let one = vec![Delta { sender: "Alice".into(), count: 1, delta: 1, preview: "hello".into() }];
        assert_eq!(format(&one, false), Some(Alert { title: "Alice".into(), body: String::new() }));
        assert_eq!(format(&one, true), Some(Alert { title: "Alice".into(), body: "hello".into() }));

        let one_multi = vec![Delta { sender: "Alice".into(), count: 3, delta: 2, preview: "msg".into() }];
        assert_eq!(format(&one_multi, false), Some(Alert { title: "Alice (3)".into(), body: String::new() }));

        let two = vec![Delta { sender: "Alice".into(), count: 1, delta: 1, preview: "hi".into() }, Delta { sender: "Bob".into(), count: 2, delta: 2, preview: "ok".into() }];
        assert_eq!(format(&two, false), Some(Alert { title: "Alice, Bob".into(), body: String::new() }));
        assert_eq!(format(&two, true), Some(Alert { title: "Alice, Bob".into(), body: "Alice: hi\nBob: ok".into() }));

        let four = vec![
            Delta { sender: "Alice".into(), count: 1, delta: 1, preview: "1".into() },
            Delta { sender: "Bob".into(), count: 1, delta: 1, preview: "2".into() },
            Delta { sender: "Carol".into(), count: 1, delta: 1, preview: "3".into() },
            Delta { sender: "Dave".into(), count: 1, delta: 1, preview: "4".into() },
        ];
        assert_eq!(format(&four, false), Some(Alert { title: "Alice, Bob +2".into(), body: String::new() }));
        assert_eq!(format(&four, true), Some(Alert { title: "Alice, Bob +2".into(), body: "Alice: 1\nBob: 2\nCarol: 3".into() }));

        assert_eq!(format(&[], true), None);
    }
}
