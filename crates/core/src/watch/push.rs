//! GitHub activity events, kept separate from star and PR notifications.
use super::{timestamp, valid};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Push {
    pub id: String,
    pub repository: String,
    pub at: i64,
    pub git_ref: String,
    pub before: String,
    pub head: String,
    #[serde(default)]
    pub title: String,
}

fn sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn zero(s: &str) -> bool {
    s.bytes().all(|c| c == b'0')
}

impl Push {
    pub fn repo(&self) -> Option<(&str, &str)> {
        let (owner, repo) = self.repository.split_once('/')?;
        (valid(owner) && valid(repo)).then_some((owner, repo))
    }
    pub fn branch(&self) -> &str {
        self.git_ref.strip_prefix("refs/heads/").or_else(|| self.git_ref.strip_prefix("refs/tags/")).unwrap_or(&self.git_ref)
    }
    pub fn deleted(&self) -> bool {
        zero(&self.head)
    }
    pub fn short(&self) -> &str {
        let tip = if self.deleted() { &self.before } else { &self.head };
        tip.get(..7).unwrap_or_default()
    }
    pub fn url(&self) -> Option<String> {
        self.repo()?;
        if !sha(&self.head) || !sha(&self.before) {
            return None;
        }
        let base = format!("https://github.com/{}", self.repository);
        if self.deleted() {
            return Some(base);
        }
        if zero(&self.before) || self.before == self.head {
            return Some(format!("{base}/commit/{}", self.head));
        }
        Some(format!("{base}/compare/{}...{}", self.before, self.head))
    }
    pub fn set_title(&mut self, message: &str) {
        self.title = message.lines().next().unwrap_or_default().trim().chars().filter(|c| !c.is_control()).take(160).collect();
    }
    fn read(event: &Value) -> Option<Self> {
        let payload = &event["payload"];
        let mut push = Self {
            id: event["id"].as_str()?.into(),
            repository: event["repo"]["name"].as_str()?.into(),
            at: timestamp(event["created_at"].as_str()?)?,
            git_ref: payload["ref"].as_str()?.into(),
            before: payload["before"].as_str()?.into(),
            head: payload["head"].as_str()?.into(),
            title: String::new(),
        };
        if push.id.is_empty() || !push.id.bytes().all(|b| b.is_ascii_digit()) || push.git_ref.len() > 1024 || push.branch().is_empty() || push.git_ref.chars().any(char::is_control) {
            return None;
        }
        push.url()?;
        if let Some(commit) = payload["commits"].as_array().and_then(|cs| cs.iter().find(|c| c["sha"] == push.head)) {
            if let Some(message) = commit["message"].as_str() {
                push.set_title(message);
            }
        }
        Some(push)
    }
}

pub(super) fn rows(login: &str, data: &Value) -> Option<Vec<Push>> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for e in data.as_array()?.iter().take(100) {
        if e["type"] != "PushEvent" || e["public"] != true || !e["actor"]["login"].as_str()?.eq_ignore_ascii_case(login) {
            continue;
        }
        if let Some(push) = Push::read(e) {
            if seen.insert(push.id.clone()) {
                rows.push(push);
            }
        }
    }
    rows.sort_by_key(|p| std::cmp::Reverse(p.at));
    Some(rows)
}
