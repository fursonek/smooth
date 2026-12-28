//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use smooth_core::looks::Looks;
use smooth_core::toast::{face, lines, link, Face};
use std::collections::HashSet;
use std::ffi::CStr;
use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
    /// The answer to `Cmd::Clear`: how many notifications Windows still lists. `None` when the
    /// list could not be read at all.
    Cleared(Option<usize>),
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
}

/// The list that Windows itself keeps.
fn database() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
type Stamp = (u64, SystemTime);
/// Changes whenever a notification comes or goes, and costs next to nothing to ask for. The time in the
/// folder lags behind, only an open file tells the real one.
fn stamp() -> Option<(Stamp, Option<Stamp>)> {
    let of = |p: PathBuf| {
        let m = File::open(p).ok()?.metadata().ok()?;
        Some((m.len(), m.modified().ok()?))
    };
    let db = database()?;
    // New entries go to a second file first, which is not always there.
    Some((of(db.clone())?, of(db.with_extension("db-wal"))))
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = Db::open(&database()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
    })
}

/// Removing a notification through the listener does not always take: Windows keeps handing
/// the same ones back, so they would reappear. We remember the ids the user got rid of and leave them out
/// until Windows drops them for good. `present` are the ids it lists now.
fn still_gone(gone: &mut HashSet<u32>, present: &[u32]) {
    // Once Windows forgets one, so do we, so a later notification may reuse its id.
    gone.retain(|id| present.contains(id));
}

/// Take every notification out of the centre.
///
/// `ClearNotifications` is the call for that, but from a program that is not installed as a package
/// Windows 11 answers 0x80070490 ("element not found") and leaves all of them in place. Then the
/// ones it lists are removed one at a time, which does work. Returns the ids there were and the
/// ones it still lists afterwards; `None` when the list could not be read.
fn clear_all(l: &UserNotificationListener) -> Option<(Vec<u32>, Vec<u32>)> {
    let listed = |l: &UserNotificationListener| -> Option<Vec<u32>> {
        let list = l.GetNotificationsAsync(NotificationKinds::Toast).ok()?.join().ok()?;
        Some((&list).into_iter().filter_map(|n| n.Id().ok()).collect())
    };
    let before = listed(l)?;
    if before.is_empty() {
        return Some((before, vec![]));
    }
    if l.ClearNotifications().is_ok() && listed(l).is_some_and(|v| v.is_empty()) {
        return Some((before, vec![]));
    }
    for id in &before {
        let _ = l.RemoveNotification(*id);
    }
    let mut after = listed(l)?;
    if !after.is_empty() {
        // Windows can take a moment to stop listing what it has let go of.
        std::thread::sleep(Duration::from_millis(30));
        after = listed(l)?;
    }
    Some((before, after))
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        // The ones the user removed or cleared, kept out until Windows stops listing them.
        let mut gone: HashSet<u32> = HashSet::new();
        // A look was asked for even if nothing that Windows lists has changed.
        let mut forced = false;
        let mut looks = Looks::default();
        loop {
            // The change event only works for packaged apps, so look every now and then. Every notification
            // there is costs several calls into another process, so ask first whether anything was written.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Remove(id)) => {
                    let _ = l.RemoveNotification(id);
                    gone.insert(id);
                    forced = true;
                    looks.again();
                }
                Ok(Cmd::Clear) => {
                    match clear_all(&l) {
                        Some((before, after)) => {
                            // Hold back what Windows still lists for a moment after letting it go.
                            gone.extend(before.iter().filter(|id| !after.contains(id)).copied());
                            if after.is_empty() {
                                gone.extend(before);
                            }
                            post(Event::Cleared(Some(after.len())));
                        }
                        None => post(Event::Cleared(None)),
                    }
                    forced = true;
                    looks.again();
                }
                Ok(Cmd::Look) => looks.again(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            // Before the look: what is written during it counts for the next one.
            if !looks.due(stamp()) {
                continue;
            }
            if !allowed(l.GetAccessStatus()) {
                looks.again();
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
                looks.again();
                continue;
            };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            still_gone(&mut gone, &ids);
            if !forced && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                continue;
            }
            let mut now = match read(&ids, &last) {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    looks.again();
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            looked = if late == 0 {
                ids
            } else {
                looks.again();
                vec![]
            };
            forced = false;
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            // Leave out the ones the user got rid of, so a closed panel stays cleared.
            now.retain(|n| !gone.contains(&n.id));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleared_notifications_stay_gone_until_windows_drops_them() {
        let mut gone = HashSet::new();
        // The user clears while 1, 2 and 3 are listed: all are remembered.
        gone.extend([1, 2, 3]);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows keeps handing the same ones back: still left out, so the reopened panel is empty.
        still_gone(&mut gone, &[3, 2, 1]);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows finally drops 2: forgotten, the other two stay out.
        still_gone(&mut gone, &[1, 3]);
        assert_eq!(gone, HashSet::from([1, 3]));
        // A genuinely new notification is not held back.
        still_gone(&mut gone, &[1, 3, 4]);
        assert!(!gone.contains(&4));
        // Once they all leave, nothing is remembered and an id may be reused.
        still_gone(&mut gone, &[]);
        assert!(gone.is_empty());
    }

    #[test]
    fn one_removed_notification_does_not_come_back() {
        // The user dismissed 7 while 7 and 8 were listed.
        let mut gone = HashSet::from([7]);
        still_gone(&mut gone, &[7, 8]);
        assert!(gone.contains(&7), "held back while Windows still lists it");
        still_gone(&mut gone, &[8]);
        assert!(gone.is_empty(), "forgotten once Windows drops it");
    }
}
