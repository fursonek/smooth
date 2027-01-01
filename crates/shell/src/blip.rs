use crate::jobs::Msg;
use smooth_platform::blip::{self, Control, Row, Status};
use smooth_platform::clipboard::Clip;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

pub struct Picker {
    pub title: String,
    pub names: Vec<String>,
    pub loading: bool,
    pub page: usize,
    pub reply: Sender<usize>,
}
pub struct Transfer {
    pub row: Row,
    pub end: Option<Instant>,
    pub shown: f32,
}
impl Transfer {
    pub fn fraction(&self) -> f32 {
        match self.row.status {
            Status::Sending(n, total) if total > 0 => (n as f32 / total as f32).clamp(0., 1.),
            Status::Sent => 1.,
            _ => 0.,
        }
    }
    pub fn label(&self) -> String {
        if self.row.invite {
            return "Incoming".into();
        }
        match self.row.status {
            Status::Waiting => "Waiting".into(),
            Status::Sending(_, total) if total > 0 => format!("{}%", (self.fraction() * 100.).min(99.) as u32),
            Status::Sending(..) => if self.row.incoming { "Receiving" } else { "Sending" }.into(),
            Status::Paused => "Paused".into(),
            Status::Cancelled => "Cancelled".into(),
            Status::Sent => if self.row.incoming { "Received" } else { "Sent" }.into(),
            Status::Failed => "Check Blip".into(),
        }
    }
    pub fn detail(&self) -> String {
        let mut text = format!("{} · {}", self.row.name, self.label());
        if let Status::Sending(n, total) = self.row.status {
            let speed = self.row.rate;
            if speed > 0 {
                text += &format!(" · {}/s", crate::ui::bytes(speed));
                if total > n && n >= 0 {
                    let sec = ((total - n) as u64).div_ceil(speed);
                    text += &format!(" · {}:{:02} left", sec / 60, sec % 60);
                }
            }
        }
        text
    }
}
#[derive(Default)]
pub struct Feed {
    pub pasted: std::collections::HashMap<String, std::path::PathBuf>,
    pub rows: Vec<Transfer>,
    pub history: Vec<Transfer>,
    pub file_index: std::collections::HashMap<String, usize>,
    pub alert: Option<String>,
    pub arrival: Option<String>,
    pub page: usize,
    pub last: u64,
    pub busy: bool,
    pub error: Option<&'static str>,
    pub pending: Vec<String>,
    incoming: Option<std::collections::HashMap<String, (bool, bool)>>,
}
impl Feed {
    pub fn cleanup(&mut self, id: &str) {
        if let Some(path) = self.pasted.remove(id) {
            let _ = std::fs::remove_file(&path);
            if let Some(dir) = path.parent() {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
    // A small file can finish between snapshots. The first snapshot also contains the entire history.
    pub fn incoming_windows(&mut self, rows: &[Row], visible: bool) -> Vec<String> {
        self.arrival = None;
        let mut dismiss = Vec::new();
        let mut current = std::collections::HashMap::new();
        for row in rows.iter().filter(|r| r.incoming) {
            let previous = self.incoming.as_ref().and_then(|m| m.get(&row.id));
            let fresh = self.incoming.is_some() && previous.is_none();
            if fresh && visible && !matches!(row.status, Status::Cancelled | Status::Failed) {
                self.arrival = Some(row.id.clone());
            }
            if fresh && !row.active() && !self.rows.iter().any(|t| t.row.id == row.id) {
                self.pending.push(row.id.clone());
            }
            let phase = (row.active(), row.dismissed);
            let finished = previous.is_some_and(|(active, _)| *active) && !row.active();
            if visible && row.managed && !row.dismissed && (row.active() || fresh || finished) && previous != Some(&phase) {
                dismiss.push(row.id.clone());
            }
            current.insert(row.id.clone(), phase);
        }
        self.incoming = Some(current);
        dismiss
    }
    pub fn merge(&mut self, rows: Vec<Row>, now: Instant) {
        for t in &mut self.rows {
            if t.row.active() && !rows.iter().any(|r| r.id == t.row.id) {
                t.row.status = Status::Failed;
                t.row.invite = false;
                t.end = Some(now + Duration::from_secs(5));
            }
        }
        self.history.clear();
        for row in rows {
            if !row.active() {
                self.cleanup(&row.id);
            }
            let known = self.pending.contains(&row.id);
            if known {
                self.pending.retain(|id| id != &row.id);
            }
            let end = (!row.active()).then_some(now + Duration::from_secs(5));
            if let Some(t) = self.rows.iter_mut().find(|t| t.row.id == row.id) {
                if t.row.active() || row.active() {
                    t.end = end;
                    t.row = row;
                }
            } else if row.active() || known {
                self.rows.push(Transfer { row, end, shown: 0. });
            } else {
                self.history.push(Transfer { row, end: None, shown: 1. });
            }
        }
        self.rows.sort_by_key(|t| (!t.row.invite, !t.row.active(), std::cmp::Reverse(t.row.updated)));
        self.sort_history();
    }
    fn sort_history(&mut self) {
        self.history.sort_by(|a, b| b.row.updated.cmp(&a.row.updated).then_with(|| a.row.id.cmp(&b.row.id)));
    }
    pub fn all(&self) -> impl Iterator<Item = &Transfer> {
        self.rows.iter().chain(&self.history)
    }
    pub fn cards(&self) -> impl Iterator<Item = &Transfer> {
        let popup = self.popup();
        popup.into_iter().chain(self.all().skip(self.page * 3).take(if popup.is_some() { 0 } else { 3 }))
    }
    pub fn count(&self) -> usize {
        self.rows.len() + self.history.len()
    }
    pub fn popup(&self) -> Option<&Transfer> {
        let id = self.alert.as_ref()?;
        self.all().find(|t| &t.row.id == id)
    }
    pub fn frame(&mut self, now: Instant) -> bool {
        let before = self.history.len();
        let mut i = 0;
        while i < self.rows.len() {
            if self.rows[i].end.is_some_and(|e| e <= now) {
                self.history.push(self.rows.remove(i));
            } else {
                i += 1;
            }
        }
        if self.history.len() != before {
            self.sort_history();
        }
        self.page = self.page.min(self.count().saturating_sub(1) / 3);
        let mut moving = false;
        for t in &mut self.rows {
            let delta = t.fraction() - t.shown;
            if delta.abs() > 0.005 {
                t.shown += delta * 0.3;
                moving = true
            } else {
                t.shown = t.fraction()
            }
        }
        moving
    }
}
pub fn problem(e: std::io::Error) -> &'static str {
    use std::io::ErrorKind::*;
    match e.kind() {
        InvalidData => "Unsupported Blip version",
        PermissionDenied => "Sign in to Blip",
        _ => "Open Blip to reconnect",
    }
}
pub fn command(link: crate::jobs::Link, id: String, c: Control) {
    if blip::control(id, c).is_err() {
        link.send(Msg::NotOpened("Blip".into()))
    }
}
pub fn title(c: &Clip) -> String {
    match c {
        Clip::Files(files) if files.len() == 1 => std::path::Path::new(&files[0]).file_name().unwrap_or_default().to_string_lossy().into_owned(),
        Clip::Files(files) => format!("{} items", files.len()),
        Clip::Text(_) => "Clipboard.txt".into(),
        _ => "Clipboard.png".into(),
    }
}
// Materialize only after a recipient is chosen. Blip reads the source asynchronously.
fn source(c: Clip, key: &str) -> Option<(Vec<String>, Option<std::path::PathBuf>)> {
    let name = title(&c);
    let bytes = match c {
        Clip::Files(files) => return (!files.is_empty()).then_some((files, None)),
        Clip::Text(t) => t.into_bytes(),
        Clip::Image(p) => smooth_platform::image::png(&p).ok()?,
        Clip::Png(b) => b,
    };
    if bytes.is_empty() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("Smooth-Blip-{key}"));
    std::fs::create_dir(&dir).ok()?;
    let p = dir.join(name);
    if std::fs::write(&p, bytes).is_err() {
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_dir(dir);
        return None;
    }
    Some((vec![p.to_string_lossy().into_owned()], Some(p)))
}
pub fn run(clip: Clip, id: u64, link: crate::jobs::Link, rx: std::sync::mpsc::Receiver<usize>) {
    let list = match blip::devices() {
        Ok(v) => v,
        Err(e) => {
            link.send(Msg::BlipChoices(id, vec![], Some(problem(e))));
            return;
        }
    };
    link.send(Msg::BlipChoices(id, list.iter().map(|d| d.name.clone()).collect(), None));
    let Some(d) = rx.recv().ok().and_then(|i| list.get(i)) else { return };
    let Ok(guid) = windows::core::GUID::new() else {
        link.send(Msg::NotOpened("Blip".into()));
        return;
    };
    let key = format!("{guid:?}");
    let Some((files, path)) = source(clip, &key) else {
        link.send(Msg::NotOpened("Blip".into()));
        return;
    };
    link.send(Msg::BlipStarted(key.clone(), path));
    if blip::send(d, files, key.clone()).is_err() {
        link.send(Msg::BlipFailed(key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, status: Status) -> Row {
        Row { paths: vec![], managed: true, updated: (0, 0), id: id.into(), name: "Phone".into(), title: "Test".into(), dismissed: false, incoming: false, invite: false, status, rate: 100 }
    }
    #[test]
    fn paste_uses_original_files_and_cleans_up_generated_sources() {
        let files = vec!["first".into(), "second".into()];
        assert_eq!(source(Clip::Files(files.clone()), "unused"), Some((files, None)));
        for (clip, expected) in [(Clip::Text("hello".into()), b"hello".to_vec()), (Clip::Png(vec![1, 2]), vec![1, 2])] {
            let key = format!("{:?}", windows::core::GUID::new().unwrap());
            let (_, path) = source(clip, &key).unwrap();
            let p = path.unwrap();
            let mut feed = Feed::default();
            feed.pasted.insert(key.clone(), p.clone());
            feed.merge(vec![row(&key, Status::Paused)], Instant::now());
            assert_eq!(std::fs::read(&p).unwrap(), expected);
            feed.merge(vec![row(&key, Status::Sent)], Instant::now());
            assert!(!p.exists());
        }
    }
    #[test]
    fn incoming_windows_skip_history_and_preserve_invites() {
        let mut feed = Feed::default();
        let mut incoming = row("phone", Status::Waiting);
        incoming.incoming = true;
        incoming.invite = true;
        let mut old = row("history", Status::Sent);
        old.incoming = true;
        let outgoing = row("other", Status::Waiting);
        let list = [old, outgoing, incoming];
        assert_eq!(feed.incoming_windows(&list, true), ["phone"]);
        assert!(feed.incoming_windows(&list, true).is_empty());
        assert!(list[2].allows(Control::Accept) && list[2].allows(Control::Decline));
        let mut hidden = list.clone();
        hidden[2].dismissed = true;
        assert!(feed.incoming_windows(&hidden, true).is_empty());
        assert!(Feed::default().incoming_windows(&list, false).is_empty());
    }
    #[test]
    fn fast_incoming_completion_is_shown_once() {
        let mut feed = Feed::default();
        feed.incoming_windows(&[], true);
        let mut done = row("tiny", Status::Sent);
        done.incoming = true;
        assert_eq!(feed.incoming_windows(std::slice::from_ref(&done), true), ["tiny"]);
        feed.merge(vec![done.clone()], Instant::now());
        assert_eq!(feed.rows[0].label(), "Received");
        assert!(feed.incoming_windows(&[done], true).is_empty());
    }
    #[test]
    fn alert_survives_fast_completion_and_history_does_not_expire() {
        let mut f = Feed::default();
        let now = Instant::now();
        let mut old = row("old", Status::Sent);
        old.incoming = true;
        f.incoming_windows(std::slice::from_ref(&old), true);
        assert!(f.arrival.is_none());
        let mut new = row("new", Status::Sent);
        new.incoming = true;
        new.updated = (42, 0);
        let rows = vec![old, new];
        f.incoming_windows(&rows, true);
        f.alert = f.arrival.take();
        f.merge(rows.clone(), now);
        f.frame(now + Duration::from_secs(6));
        assert!(f.rows.is_empty());
        assert_eq!(f.popup().unwrap().row.id, "new");
        assert_eq!(f.all().map(|t| t.row.id.as_str()).collect::<Vec<_>>(), ["new", "old"]);
        f.incoming_windows(&rows, true);
        assert!(f.arrival.is_none());
    }
    #[test]
    fn independent_transfers_expire_without_replaying_history() {
        let mut f = Feed::default();
        let now = Instant::now();
        let active = row("a", Status::Sending(500, 1000));
        let done = row("b", Status::Sent);
        f.merge(vec![active.clone(), done.clone()], now);
        assert_eq!(f.rows.len(), 1);
        assert!(f.frame(now));
        assert!(f.rows[0].shown > 0. && f.rows[0].shown < 0.5);
        assert!(f.rows[0].detail().ends_with("0:05 left"));
        f.merge(vec![active.clone(), row("b", Status::Paused)], now);
        assert_eq!(f.rows.len(), 2);
        f.merge(vec![active.clone(), done.clone()], now);
        f.frame(now + Duration::from_secs(6));
        assert_eq!(f.rows.len(), 1);
        assert_eq!(f.rows[0].row.id, "a");
        f.merge(vec![active, done], now);
        assert_eq!(f.rows.len(), 1);
    }
    #[test]
    fn no_speed_means_no_estimate() {
        let mut t = Transfer { row: row("a", Status::Sending(20, 20)), end: None, shown: 0. };
        t.row.rate = 0;
        assert_eq!(t.label(), "99%");
        assert!(!t.detail().contains("left"));
    }
    #[test]
    fn clear_recovery_messages() {
        assert_eq!(problem(std::io::ErrorKind::InvalidData.into()), "Unsupported Blip version");
        assert_eq!(problem(std::io::ErrorKind::PermissionDenied.into()), "Sign in to Blip");
        assert_eq!(problem(std::io::ErrorKind::NotFound.into()), "Open Blip to reconnect");
    }
}
