//! Public project counts and pull requests. The stargazer list requires
//! collaborator access. Never request it or infer the identity of a visitor.
use crate::date::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

mod push;
pub use push::Push;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// The external count is in [count, count + 1] if the owner's own
    /// star could be outside our page. A gain is a confirmed net change.
    Star {
        count: usize,
        uncertain: bool,
        gain: usize,
    },
    Open,
    Merged,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub repo_id: u64,
    pub key: String,
    pub repository: String,
    pub who: String,
    pub bot: bool,
    pub at: i64,
    pub kind: Kind,
    pub number: u64,
    pub title: String,
    pub unread: bool,
}

fn valid(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}
impl Event {
    pub fn url(&self, owner: &str) -> Option<String> {
        if !valid(owner) || !valid(&self.repository) {
            return None;
        }
        let repo = format!("https://github.com/{owner}/{}", self.repository);
        Some(if matches!(self.kind, Kind::Star { .. }) { repo } else { format!("{repo}/pull/{}", self.number) })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    pub account: String,
    pub checked: i64,
    since: i64,
    /// Includes repositories with zero stars. No alert for an existing
    /// project that just entered the page for the first time.
    sampled: HashSet<u64>,
    pub events: Vec<Event>,
    pub pushes: Vec<Push>,
    pub limited: bool,
}
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub stars: usize,
    pub open: usize,
    pub bots: usize,
    pub unread: usize,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Stars,
    Pulls,
    Bots,
    Pushes,
}
impl Filter {
    pub fn accepts(self, e: &Event) -> bool {
        match self {
            Self::All => true,
            Self::Stars => matches!(e.kind, Kind::Star { .. }),
            Self::Pulls => !matches!(e.kind, Kind::Star { .. }) && !e.bot,
            Self::Bots => !matches!(e.kind, Kind::Star { .. }) && e.bot,
            Self::Pushes => false,
        }
    }
}
fn timestamp(t: &str) -> Option<i64> {
    if t.len() != 20 || !t.is_ascii() || !t.ends_with('Z') || &t[10..11] != "T" || &t[13..14] != ":" || &t[16..17] != ":" {
        return None;
    }
    let hh = t.get(11..13)?.parse::<i64>().ok()?;
    let mm = t.get(14..16)?.parse::<i64>().ok()?;
    let ss = t.get(17..19)?.parse::<i64>().ok()?;
    if !(0..24).contains(&hh) || !(0..60).contains(&mm) || !(0..60).contains(&ss) {
        return None;
    }
    Some(Date::parse(t)?.at(hh * 60 + mm) + ss)
}
impl Inbox {
    /// A partial sample must not masquerade as a complete count.
    pub fn star_label(&self, count: usize) -> String {
        if self.checked == 0 {
            "–".into()
        } else if self.limited {
            format!("≥{count}")
        } else {
            let unknown = self.events.iter().filter(|e| matches!(e.kind, Kind::Star { uncertain: true, .. })).count();
            if unknown == 0 {
                count.to_string()
            } else {
                format!("{count}–{}", count.saturating_add(unknown))
            }
        }
    }
    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for e in &self.events {
            c.unread += usize::from(e.unread);
            match e.kind {
                Kind::Star { count, .. } => c.stars = c.stars.saturating_add(count),
                Kind::Open if e.bot => c.bots += 1,
                Kind::Open => c.open += 1,
                _ => {}
            }
        }
        c
    }
    pub fn mark_read(&mut self, key: Option<&str>) {
        for e in &mut self.events {
            if key.is_none_or(|k| e.key == k) {
                e.unread = false;
            }
        }
        self.sort();
    }
    fn sort(&mut self) {
        self.events.sort_by(|a, b| b.unread.cmp(&a.unread).then(b.at.cmp(&a.at)).then(a.key.cmp(&b.key)));
    }

    /// A username change must also invalidate unread state and cached links.
    pub fn for_user(self, login: &str) -> Self {
        if self.account.eq_ignore_ascii_case(login) && login_ok(login) {
            self
        } else {
            Self::default()
        }
    }

    /// Reconcile on delivery, as the user may have read something during a refresh.
    /// The first observation of each repository sets a quiet baseline.
    pub fn reconcile(&mut self, previous: &Self) -> usize {
        let same = self.account.eq_ignore_ascii_case(&previous.account) && previous.checked > 0;
        let by_key: HashMap<&str, &Event> = previous.events.iter().map(|e| (e.key.as_str(), e)).collect();
        let mut arrivals = 0;
        for event in &mut self.events {
            let old = by_key.get(event.key.as_str()).copied().filter(|_| same);
            if let Kind::Star { count, uncertain, gain } = &mut event.kind {
                if !same || !previous.sampled.contains(&event.repo_id) {
                    continue;
                }
                let mut upper = 0;
                if let Some(e) = old {
                    if let Kind::Star { count: last, uncertain: was, gain: delta } = e.kind {
                        if *count == last && *uncertain == was {
                            *gain = delta;
                            event.at = e.at;
                            event.unread = e.unread;
                            continue;
                        }
                        upper = last.saturating_add(usize::from(was));
                    }
                }
                // Learning that the owner had not starred a repository is
                // not a new star. Only alert above the old upper bound.
                *gain = count.saturating_sub(upper);
                if *gain > 0 {
                    event.at = self.checked;
                    event.unread = true;
                    arrivals += 1;
                }
            } else if let Some(e) = old {
                event.unread = e.unread;
            } else if same && event.at > previous.since {
                event.unread = true;
                arrivals += 1;
            }
        }
        self.sort();
        self.events.truncate(300);
        arrivals
    }
}
fn login_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 39 && !s.starts_with('-') && !s.ends_with('-') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
/// GitHub's primary quota resets at a Unix time. Retry-After gives a
/// duration in seconds. A 403 can also be a permission error.
pub fn retry_at(now: i64, code: u32, remaining: Option<u32>, reset: Option<u32>, after: Option<u32>) -> Option<i64> {
    if !matches!(code, 403 | 429) || (code == 403 && remaining != Some(0) && after.is_none()) {
        return None;
    }
    let reset = reset.filter(|_| remaining == Some(0)).map(i64::from).filter(|&t| t > now);
    let retry = after.map(|s| now + i64::from(s.max(60)));
    // A request near the end of a second must not arrive early.
    Some(reset.max(retry).unwrap_or(now + 300) + 1)
}
struct Project {
    id: u64,
    name: String,
    stars: usize,
}
fn projects(login: &str, list: &Value) -> Option<Vec<Project>> {
    let mut all = Vec::new();
    let mut ids = HashSet::new();
    for repo in list.as_array()?.iter().take(100) {
        if repo["private"].as_bool()? || !repo["owner"]["login"].as_str()?.eq_ignore_ascii_case(login) {
            continue;
        }
        let name = repo["name"].as_str()?;
        let id = repo["id"].as_u64()?;
        if valid(name) && ids.insert(id) {
            all.push(Project { id, name: name.into(), stars: repo["stargazers_count"].as_u64()?.try_into().ok()? });
        }
    }
    Some(all)
}
fn pulls(login: &str, data: &Value) -> Option<Vec<Event>> {
    if data["incomplete_results"].as_bool()? {
        return None;
    }
    let mut rows = Vec::new();
    for item in data["items"].as_array()?.iter().take(100) {
        let Some((owner, repo)) = item["repository_url"].as_str()?.strip_prefix("https://api.github.com/repos/")?.split_once('/') else { continue };
        let user = &item["user"];
        let Some(who) = user["login"].as_str() else { continue };
        if who.eq_ignore_ascii_case(login) || !owner.eq_ignore_ascii_case(login) || !valid(repo) || !item["pull_request"].is_object() {
            continue;
        }
        let kind = match item["state"].as_str()? {
            "open" => Kind::Open,
            "closed" if item["pull_request"]["merged_at"].is_string() => Kind::Merged,
            "closed" => Kind::Closed,
            _ => continue,
        };
        let id = item["id"].as_u64()?;
        rows.push(Event {
            key: format!("pr:{id}"),
            repo_id: 0,
            repository: repo.into(),
            who: who.into(),
            bot: user["type"] == "Bot" || who.ends_with("[bot]"),
            at: timestamp(item["created_at"].as_str()?)?,
            number: item["number"].as_u64()?,
            title: item["title"].as_str()?.chars().filter(|c| !c.is_control()).take(160).collect(),
            kind,
            unread: false,
        });
    }
    Some(rows)
}
/// Read only repository IDs from the owner's own public bookmarks. A full
/// page may have a successor, so absence from that page proves nothing.
fn counts(repos: Vec<Project>, starred: &Value, inbox: &mut Inbox) -> Option<()> {
    let page = starred.as_array()?;
    let own: HashSet<u64> = page.iter().take(100).map(|r| r["id"].as_u64()).collect::<Option<_>>()?;
    inbox.limited = repos.len() == 100;
    for r in repos {
        inbox.sampled.insert(r.id);
        if r.stars == 0 {
            continue;
        }
        let mine = own.contains(&r.id);
        let uncertain = !mine && page.len() >= 100;
        let count = r.stars - usize::from(mine || uncertain);
        if count == 0 && !uncertain {
            continue;
        }
        inbox.events.push(Event {
            key: format!("star:{}", r.id),
            repo_id: r.id,
            repository: r.name,
            who: String::new(),
            bot: false,
            // Only a confirmed increase has an observation time.
            at: 0,
            number: 0,
            title: String::new(),
            kind: Kind::Star { count, uncertain, gain: 0 },
            unread: false,
        });
    }
    Some(())
}

/// At most three ordinary public GETs and one search per refresh.
/// A missing or invalid response leaves the previous inbox intact.
pub fn refresh(login: &str, old: &Inbox, now: i64, mut get: impl FnMut(&str) -> Option<String>) -> Option<Inbox> {
    if !login_ok(login) {
        return None;
    }
    let mut read = |path: &str| serde_json::from_str::<Value>(&get(path)?).ok();
    let repos = projects(login, &read(&format!("users/{login}/repos?type=owner&sort=updated&per_page=100"))?)?;
    let events = pulls(login, &read(&format!("search/issues?q=is%3Apr+is%3Apublic+user%3A{login}+-author%3A{login}&sort=created&order=desc&per_page=100"))?)?;
    let pushes = push::rows(login, &read(&format!("users/{login}/events/public?per_page=100"))?)?;
    let starred = if repos.iter().any(|r| r.stars > 0) { read(&format!("users/{login}/starred?sort=created&direction=desc&per_page=100"))? } else { Value::Array(Vec::new()) };
    let same = old.account.eq_ignore_ascii_case(login) && old.checked > 0;
    let mut inbox = Inbox { account: login.into(), checked: now, since: if same { old.since } else { now }, events, pushes, ..Default::default() };
    counts(repos, &starred, &mut inbox)?;
    let mut seen = HashSet::new();
    inbox.events.retain(|e| seen.insert(e.key.clone()));
    Some(inbox)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wait_for_the_later_of_the_two_github_limits() {
        let now = 1000;
        assert_eq!(retry_at(now, 403, Some(0), Some(1800), None), Some(1801));
        assert_eq!(retry_at(now, 403, Some(0), Some(1800), Some(950)), Some(1951));
        assert_eq!(retry_at(now, 429, Some(36), Some(8000), Some(90)), Some(1091));
        assert_eq!(retry_at(now, 429, None, None, None), Some(1301));
        assert_eq!(retry_at(now, 403, Some(56), Some(1800), None), None);
        assert_eq!(retry_at(now, 200, Some(0), Some(1800), None), None);
    }

    fn repo(id: u64, stars: u64) -> Value {
        json!({"id":id,"owner":{"login":"Ada"},"name":format!("repo-{id}"),"private":false,"stargazers_count":stars})
    }
    fn pull(id: u64, user: &str) -> Value {
        json!({"id":id,"repository_url":"https://api.github.com/repos/Ada/repo-2","number":id,"created_at":"2025-01-01T00:01:00Z",
            "user":{"login":user,"type":"User"},"pull_request":{"merged_at":null},"state":"open","title":"Review this"})
    }
    fn snapshot(old: &Inbox, now: i64, repos: Value, pulls: Value, stars: Value) -> Inbox {
        refresh("ada", old, now, |path| {
            let data = if path.starts_with("users/ada/repos?") {
                &repos
            } else if path.starts_with("search/issues?") {
                assert!(path.contains("is%3Apublic"));
                &json!({"incomplete_results":false,"items":pulls})
            } else if path.starts_with("users/ada/events/public?") {
                &json!([])
            } else {
                assert!(path.starts_with("users/ada/starred?"));
                &stars
            };
            Some(data.to_string())
        })
        .unwrap()
    }
    #[test]
    fn first_snapshot_is_quiet_and_ignores_own_activity() {
        let old = Inbox::default();
        let mut other = repo(10, 12);
        other["owner"]["login"] = json!("other");
        let mut private = repo(11, 12);
        private["private"] = json!(true);
        let mut merged = pull(7, "Lin");
        merged["state"] = json!("closed");
        merged["pull_request"]["merged_at"] = json!("2025-01-02T00:00:00Z");
        let mut data = snapshot(&old, 10, json!([repo(2, 2), other, private]), json!([pull(1, "ADA"), pull(2, "Max"), pull(2, "Max"), pull(3, "kit[bot]"), merged]), json!([{"id":2}]));
        assert_eq!(data.reconcile(&old), 0);
        assert_eq!(data.counts(), Counts { stars: 1, open: 1, bots: 1, unread: 0 });
        assert_eq!(data.events.len(), 4);
        assert!(data.events.iter().any(|e| e.kind == Kind::Merged));
        assert_eq!(data.events.iter().filter(|e| Filter::Bots.accepts(e)).count(), 1);
        assert_eq!(data.events.iter().filter(|e| Filter::Pulls.accepts(e)).count(), 2);
        assert_eq!(data.sampled.len(), 1);
        assert_eq!(data.clone().for_user("elsewhere"), Inbox::default());
        let json = serde_json::to_string(&data).unwrap();
        assert_eq!(serde_json::from_str::<Inbox>(&json).unwrap().for_user("ADA"), data);
    }
    #[test]
    fn new_stars_and_prs_are_reported_once_and_a_read_during_refresh_wins() {
        let now = Date::new(2025, 1, 1).at(0);
        let mut start = snapshot(&Inbox::default(), now, json!([repo(1, 0)]), json!([]), json!([]));
        start.reconcile(&Inbox::default());
        let mut next = snapshot(&start, now + 300, json!([repo(1, 1)]), json!([pull(2, "Jo")]), json!([]));
        assert_eq!(next.reconcile(&start), 2);
        assert_eq!(next.counts().unread, 2);
        let mut arriving = snapshot(&next, now + 600, json!([repo(1, 1)]), json!([pull(2, "Jo")]), json!([]));
        next.mark_read(Some("pr:2"));
        assert_eq!(arriving.reconcile(&next), 0);
        assert_eq!(arriving.counts().unread, 1);
        arriving.mark_read(None);
        assert_eq!(arriving.counts().unread, 0);
        let gone = snapshot(&arriving, now + 900, json!([repo(1, 0)]), json!([]), json!([]));
        assert_eq!(gone.counts().stars, 0);
    }
    #[test]
    fn a_first_observation_and_own_stars_do_not_trigger_notifications() {
        let mut data = snapshot(&Inbox::default(), 100, json!([repo(1, 0)]), json!([]), json!([]));
        data.reconcile(&Inbox::default());
        let mut own = snapshot(&data, 400, json!([repo(1, 1), repo(2, 4)]), json!([]), json!([{"id":1}]));
        assert_eq!(own.reconcile(&data), 0);
        assert_eq!(own.counts().stars, 4);
        assert_eq!(own.events[0].at, 0);
        let mut up = snapshot(&own, 700, json!([repo(1, 3), repo(2, 5)]), json!([]), json!([{"id":1},{"id":2}]));
        assert_eq!(up.reconcile(&own), 1);
        assert_eq!(up.counts().stars, 6);
        assert_eq!(up.events[0].kind, Kind::Star { count: 2, uncertain: false, gain: 2 });
        assert_eq!(up.events[0].at, 700);
        assert!(up.events[0].who.is_empty());
        assert_eq!(up.events[0].url("Ada").unwrap(), "https://github.com/Ada/repo-1");
        let mut same = snapshot(&up, 1000, json!([repo(1, 3)]), json!([]), json!([{"id":1}]));
        up.mark_read(Some("star:1"));
        assert_eq!(same.reconcile(&up), 0);
        assert_eq!(same.events[0], up.events[0]);
        let mut down = snapshot(&same, 1300, json!([repo(1, 2)]), json!([]), json!([{"id":1}]));
        assert_eq!(down.reconcile(&same), 0);
        assert_eq!(down.counts().stars, 1);
        let mut back = snapshot(&down, 1600, json!([repo(1, 3)]), json!([]), json!([{"id":1}]));
        assert_eq!(back.reconcile(&down), 1);
    }
    #[test]
    fn an_incomplete_owner_page_never_invents_a_new_star() {
        let full = Value::Array((10..110).map(|id| json!({"id":id})).collect());
        let start = snapshot(&Inbox::default(), 100, json!([repo(1, 1), repo(2, 5), repo(10, 2)]), json!([]), full.clone());
        assert_eq!(start.star_label(start.counts().stars), "5–7");
        let mut known = snapshot(&start, 400, json!([repo(1, 1), repo(2, 5), repo(10, 2)]), json!([]), json!([{"id":10}]));
        assert_eq!(known.reconcile(&start), 0);
        assert_eq!(known.counts().stars, 7);
        assert_eq!(known.star_label(7), "7");
        let mut raised = snapshot(&known, 700, json!([repo(1, 2), repo(2, 7)]), json!([]), full);
        assert_eq!(raised.reconcile(&known), 1);
        assert_eq!(raised.star_label(raised.counts().stars), "7–9");
        let all = Value::Array((1..=100).map(|i| repo(i, 3)).collect());
        let limited = snapshot(&start, 1000, all, json!([]), json!([]));
        assert_eq!(limited.star_label(limited.counts().stars), "≥300");
        assert_eq!(Inbox::default().star_label(0), "–");
    }
    #[test]
    fn a_failed_owner_page_does_not_replace_the_previous_counts() {
        let old = snapshot(&Inbox::default(), 100, json!([repo(1, 2)]), json!([]), json!([]));
        for response in [None, Some("{}".to_owned()), Some("[{}]".to_owned())] {
            let mut paths = Vec::new();
            let result = refresh("ada", &old, 400, |path| {
                paths.push(path.to_owned());
                if path.starts_with("users/ada/starred?") {
                    return response.clone();
                }
                Some(
                    if path.starts_with("users/ada/repos?") {
                        json!([repo(1, 2)])
                    } else if path.starts_with("search/") {
                        json!({"incomplete_results":false,"items":[]})
                    } else {
                        json!([])
                    }
                    .to_string(),
                )
            });
            assert!(result.is_none());
            assert_eq!(paths.len(), 4);
            assert!(!paths.iter().any(|p| p.contains("stargazers")));
        }
    }
    #[test]
    fn invalid_or_incomplete_responses_never_become_a_baseline() {
        let old = Inbox::default();
        for account in ["", "?login", "../x", "name/other", " a", "-name"] {
            assert!(refresh(account, &old, 10, |_| panic!("unexpected request")).is_none());
        }
        assert!(refresh("ada", &old, 10, |_| None).is_none());
        assert!(refresh("ada", &old, 10, |_| Some("not JSON".into())).is_none());
        assert!(refresh("ada", &old, 10, |path| Some(if path.starts_with("search/") { r#"{"incomplete_results":true,"items":[]}"# } else { "[]" }.into())).is_none());
        assert!(timestamp("2025-01-01T12x00x00Z").is_none());
    }
    #[test]
    fn public_pushes_are_separate_from_notifications_and_links_are_built_locally() {
        let push = json!({"type":"PushEvent","public":true,"id":"16","actor":{"login":"Ada"},"repo":{"name":"team/notes"},
            "created_at":"2025-01-01T12:34:56Z","payload":{"ref":"refs/heads/fix/line","head":"a".repeat(40),"before":"b".repeat(40)}});
        let mut private = push.clone();
        private["id"] = json!("17");
        private["public"] = json!(false);
        let mut other = push.clone();
        other["id"] = json!("18");
        other["actor"]["login"] = json!("other");
        let mut invalid = push.clone();
        invalid["id"] = json!("19");
        invalid["repo"]["name"] = json!("team/../x");
        let rows = push::rows("ada", &json!([private, other, invalid, push, push])).unwrap();
        assert_eq!(rows.len(), 1);
        let mut p = rows[0].clone();
        assert_eq!(p.branch(), "fix/line");
        assert_eq!(p.short(), "aaaaaaa");
        assert!(p.url().unwrap().starts_with("https://github.com/team/notes/compare/"));
        p.before = "0".repeat(40);
        assert!(p.url().unwrap().contains("/commit/"));
        p.head = "a?b".into();
        assert!(p.url().is_none());
    }
}
