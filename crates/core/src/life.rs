//! Personal Life Status: daily hydration, meals, meds, vitamins, movement, streaks, projects, tasks, and follow-ups.
//! Stored in `%LOCALAPPDATA%\Smooth\life.json` so Smooth and external tools (T3 Code / coding agents via `smooth-life`)
//! share one live, atomic source of truth.
use crate::config::LifeCfg;
use crate::date::{minutes, Date, DAY};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Retention window for historical daily logs.
const KEEP_DAYS: i64 = 120;
/// Minimum daily completion ratio (0..=1) that counts as a solid day toward the overall streak.
pub const STREAK_THRESHOLD: f32 = 0.70;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HabitGroup {
    #[default]
    Body,
    Move,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HabitDef {
    pub id: String,
    pub name: String,
    pub group: HabitGroup,
    /// Daily target count. `1` means a single check-off; `> 1` means a counter (e.g. 8 glasses of water, 3 meals).
    pub target: u16,
    /// Optional unit label for counter habits (e.g. `"glasses"`, `"meals"`).
    pub unit: String,
    /// Icon hint (`"water"`, `"meal"`, `"meds"`, `"vitamins"`, `"workout"`, `"outside"`, `"walk"`, or custom).
    pub icon: String,
    pub enabled: bool,
}

impl Default for HabitDef {
    fn default() -> Self {
        Self { id: String::new(), name: String::new(), group: HabitGroup::Body, target: 1, unit: String::new(), icon: String::new(), enabled: true }
    }
}

impl HabitDef {
    pub fn is_counter(&self) -> bool {
        self.target > 1
    }
}

/// Default daily routine tailored for hydration, meals, meds, vitamins, and daily movement.
pub fn default_habits() -> Vec<HabitDef> {
    let item = |id: &str, name: &str, group: HabitGroup, target: u16, unit: &str, icon: &str| HabitDef {
        id: id.into(),
        name: name.into(),
        group,
        target,
        unit: unit.into(),
        icon: icon.into(),
        enabled: true,
    };
    vec![
        item("water", "Water", HabitGroup::Body, 8, "glasses", "water"),
        item("meals", "Meals", HabitGroup::Body, 3, "meals", "meal"),
        item("meds", "Meds", HabitGroup::Body, 1, "", "meds"),
        item("vitamins", "Vitamins", HabitGroup::Body, 1, "", "vitamins"),
        item("workout", "Workout", HabitGroup::Move, 1, "", "workout"),
        item("outside", "Go outside", HabitGroup::Move, 1, "", "outside"),
        item("walk", "Go for a walk", HabitGroup::Move, 1, "", "walk"),
    ]
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DayLog {
    /// Habit id -> count logged on this day.
    pub counts: BTreeMap<String, u16>,
    /// Habit id -> last local unix timestamp when it was logged.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub logged_at: BTreeMap<String, i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectStatus {
    #[default]
    Active,
    Waiting,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    Web,
    Editor,
    Folder,
    App,
}

/// Validates a launchable URL, custom app URI (`vscode://`, `cursor://`, `obsidian://`, `t3code://`, `mailto:`, etc.),
/// or absolute local Windows path (`C:\...`, `T:/...`, `\\server\...`).
pub fn classify_link(raw: &str) -> Option<(&str, LinkKind)> {
    let s = raw.trim();
    if s.is_empty() || s.chars().any(char::is_control) {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/') {
        return Some((s, LinkKind::Folder));
    }
    if s.starts_with(r"\\") && s.len() > 2 {
        return Some((s, LinkKind::Folder));
    }
    let (scheme, rest) = s.split_once(':')?;
    if scheme.len() < 2 || !scheme.as_bytes()[0].is_ascii_alphabetic() || !scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
        return None;
    }
    let low = scheme.to_ascii_lowercase();
    if let Some(after) = rest.strip_prefix("//") {
        if after.trim().is_empty() {
            return None;
        }
        let kind = match low.as_str() {
            "http" | "https" => LinkKind::Web,
            "vscode" | "vscode-insiders" | "cursor" | "windsurf" | "antigravity" | "zed" => LinkKind::Editor,
            "file" => LinkKind::Folder,
            _ => LinkKind::App,
        };
        return Some((s, kind));
    }
    if (low == "mailto" && !rest.trim().is_empty()) || low == "ms-settings" {
        return Some((s, LinkKind::App));
    }
    None
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ProjectPatch<'a> {
    pub name: Option<&'a str>,
    pub next_step: Option<&'a str>,
    pub t3_thread_id: Option<Option<&'a str>>,
    pub link: Option<Option<&'a str>>,
    pub status: Option<ProjectStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub status: ProjectStatus,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub next_step: String,
    /// Optional T3 Code thread id so clicking opens that thread directly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t3_thread_id: Option<String>,
    /// Optional generic URL, app URI (`vscode://`, `cursor://`, `obsidian://`, `https://`), or local path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    pub updated_at: i64,
}

impl Project {
    pub fn link_target(&self) -> Option<(&str, LinkKind)> {
        self.link.as_deref().and_then(classify_link)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Priority {
    #[default]
    Normal,
    High,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LifeTask {
    pub id: String,
    pub text: String,
    pub done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Optional ISO date `"YYYY-MM-DD"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub priority: Priority,
    /// Origin label (`""` for user, `"agent"` / `"t3"` when added by an agent).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DueState {
    Overdue,
    Today,
    Upcoming,
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FollowUp {
    pub id: String,
    pub who: String,
    pub subject: String,
    /// Optional email address or URL (e.g. `alex@example.com` or `https://mail.google.com/...`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub contact: String,
    /// Optional ISO date `"YYYY-MM-DD"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub done: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<i64>,
}

impl FollowUp {
    pub fn due_state(&self, today: Date) -> DueState {
        if self.done {
            return DueState::None;
        }
        let Some(d) = self.due.as_deref().and_then(Date::parse) else {
            return DueState::None;
        };
        if d < today {
            DueState::Overdue
        } else if d == today {
            DueState::Today
        } else {
            DueState::Upcoming
        }
    }

    /// Launchable URI for 1-click follow-up: any valid URL/app URI as-is, or `mailto:` for a bare email address.
    pub fn contact_uri(&self) -> Option<String> {
        let c = self.contact.trim();
        if c.is_empty() {
            return None;
        }
        if let Some((uri, _)) = classify_link(c) {
            return Some(uri.to_string());
        }
        if c.contains('@') && !c.chars().any(char::is_whitespace) {
            let subj = if self.subject.trim().is_empty() { String::new() } else { format!("?subject={}", percent_encode(&format!("Re: {}", self.subject.trim()))) };
            return Some(format!("mailto:{c}{subj}"));
        }
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DayScore {
    /// Weighted completion across enabled habits (0.0..=1.0).
    pub ratio: f32,
    /// Enabled habits that have met or exceeded their target.
    pub done: usize,
    /// Total enabled habits.
    pub total: usize,
    /// Water count and target (if enabled).
    pub water: (u16, u16),
    /// Meals count and target (if enabled).
    pub meals: (u16, u16),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LifeData {
    pub version: u32,
    pub habits: Vec<HabitDef>,
    pub days: BTreeMap<String, DayLog>,
    pub projects: Vec<Project>,
    pub tasks: Vec<LifeTask>,
    pub followups: Vec<FollowUp>,
}

impl Default for LifeData {
    fn default() -> Self {
        Self { version: 1, habits: default_habits(), days: BTreeMap::new(), projects: vec![], tasks: vec![], followups: vec![] }
    }
}

impl LifeData {
    pub fn ensure_defaults(&mut self) {
        if self.version == 0 {
            self.version = 1;
        }
        if self.habits.is_empty() {
            self.habits = default_habits();
        }
        for h in &mut self.habits {
            if h.target == 0 {
                h.target = 1;
            }
        }
    }

    pub fn load(path: &Path) -> Self {
        let mut data: Self = crate::store::load(path);
        data.ensure_defaults();
        data
    }

    pub fn enabled_habits(&self) -> impl Iterator<Item = &HabitDef> {
        self.habits.iter().filter(|h| h.enabled)
    }

    pub fn habit(&self, id: &str) -> Option<&HabitDef> {
        self.habits.iter().find(|h| h.id.eq_ignore_ascii_case(id))
    }

    pub fn count(&self, day: Date, id: &str) -> u16 {
        self.days.get(&day.key()).and_then(|d| d.counts.get(id)).copied().unwrap_or(0)
    }

    pub fn last_logged(&self, day: Date, id: &str) -> Option<i64> {
        self.days.get(&day.key()).and_then(|d| d.logged_at.get(id)).copied()
    }

    pub fn step_habit(&mut self, day: Date, id: &str, delta: i16, now: i64) -> Option<(u16, u16)> {
        let (canonical, target) = {
            let h = self.habit(id)?;
            (h.id.clone(), h.target.max(1))
        };
        let cap = if target == 1 { 1 } else { target.saturating_add(16) };
        let entry = self.days.entry(day.key()).or_default();
        let cur = entry.counts.get(&canonical).copied().unwrap_or(0);
        let next = (cur as i32 + delta as i32).clamp(0, cap as i32) as u16;
        if next == 0 {
            entry.counts.remove(&canonical);
            entry.logged_at.remove(&canonical);
        } else {
            entry.counts.insert(canonical.clone(), next);
            if next > cur {
                entry.logged_at.insert(canonical, now);
            }
        }
        self.prune(day);
        Some((next, target))
    }

    pub fn toggle_habit(&mut self, day: Date, id: &str, now: i64) -> Option<bool> {
        let (canonical, target) = {
            let h = self.habit(id)?;
            (h.id.clone(), h.target.max(1))
        };
        let cur = self.count(day, &canonical);
        let next = if cur >= target { 0 } else { target };
        self.set_habit(day, &canonical, next, now)?;
        Some(next >= target)
    }

    pub fn set_habit(&mut self, day: Date, id: &str, value: u16, now: i64) -> Option<(u16, u16)> {
        let (canonical, target) = {
            let h = self.habit(id)?;
            (h.id.clone(), h.target.max(1))
        };
        let cap = if target == 1 { 1 } else { target.saturating_add(16) };
        let next = value.min(cap);
        let entry = self.days.entry(day.key()).or_default();
        if next == 0 {
            entry.counts.remove(&canonical);
            entry.logged_at.remove(&canonical);
        } else {
            entry.counts.insert(canonical.clone(), next);
            entry.logged_at.insert(canonical, now);
        }
        self.prune(day);
        Some((next, target))
    }

    fn prune(&mut self, reference: Date) {
        let oldest = reference.add(-KEEP_DAYS).key();
        self.days.retain(|k, v| *k >= oldest && (!v.counts.is_empty() || !v.note.is_empty()));
    }

    pub fn day_score(&self, day: Date) -> DayScore {
        let mut sum = 0.0f32;
        let mut done = 0usize;
        let mut total = 0usize;
        let mut water = (0u16, 0u16);
        let mut meals = (0u16, 0u16);
        let log = self.days.get(&day.key());
        for h in self.enabled_habits() {
            let target = h.target.max(1);
            let count = log.and_then(|d| d.counts.get(&h.id)).copied().unwrap_or(0);
            sum += (count.min(target) as f32) / (target as f32);
            if count >= target {
                done += 1;
            }
            total += 1;
            if h.id == "water" {
                water = (count, target);
            } else if h.id == "meals" {
                meals = (count, target);
            }
        }
        let ratio = if total == 0 { 0.0 } else { (sum / total as f32).clamp(0.0, 1.0) };
        DayScore { ratio, done, total, water, meals }
    }

    /// Consecutive days meeting `STREAK_THRESHOLD`. Today does not break the streak until the day ends.
    pub fn streak(&self, today: Date) -> u32 {
        let solid = |d: Date| {
            let s = self.day_score(d);
            s.total > 0 && s.ratio + 1e-4 >= STREAK_THRESHOLD
        };
        let start = if solid(today) { 0 } else { 1 };
        (start..KEEP_DAYS).take_while(|i| solid(today.add(-*i))).count() as u32
    }

    /// Consecutive days an individual habit met its daily target.
    pub fn habit_streak(&self, today: Date, id: &str) -> u32 {
        let Some(target) = self.habit(id).map(|h| h.target.max(1)) else {
            return 0;
        };
        let hit = |d: Date| self.count(d, id) >= target;
        let start = if hit(today) { 0 } else { 1 };
        (start..KEEP_DAYS).take_while(|i| hit(today.add(-*i))).count() as u32
    }

    /// Last `len` days ending at `today`, ordered oldest -> newest.
    pub fn history(&self, today: Date, len: usize) -> Vec<(Date, DayScore)> {
        let n = len as i64;
        (0..n).map(|i| today.add(i - (n - 1))).map(|d| (d, self.day_score(d))).collect()
    }

    // Projects, tasks, and follow-ups.

    pub fn add_project(&mut self, name: &str, next_step: &str, t3_thread_id: Option<String>, link: Option<String>, now: i64) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let id = next_id("p", self.projects.iter().map(|p| p.id.as_str()));
        self.projects.push(Project {
            id: id.clone(),
            name: name.into(),
            status: ProjectStatus::Active,
            next_step: next_step.trim().into(),
            t3_thread_id: t3_thread_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            link: link.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            updated_at: now,
        });
        Some(id)
    }

    pub fn toggle_project(&mut self, id: &str, now: i64) -> Option<ProjectStatus> {
        let p = self.projects.iter_mut().find(|p| p.id.eq_ignore_ascii_case(id))?;
        p.status = match p.status {
            ProjectStatus::Done => ProjectStatus::Active,
            ProjectStatus::Active | ProjectStatus::Waiting => ProjectStatus::Done,
        };
        p.updated_at = now;
        Some(p.status)
    }

    pub fn set_project_status(&mut self, id: &str, status: ProjectStatus, now: i64) -> bool {
        let Some(p) = self.projects.iter_mut().find(|p| p.id.eq_ignore_ascii_case(id)) else {
            return false;
        };
        p.status = status;
        p.updated_at = now;
        true
    }

    pub fn update_project(&mut self, id: &str, patch: ProjectPatch<'_>, now: i64) -> bool {
        let Some(p) = self.projects.iter_mut().find(|p| p.id.eq_ignore_ascii_case(id)) else {
            return false;
        };
        if let Some(n) = patch.name.map(str::trim).filter(|s| !s.is_empty()) {
            p.name = n.into();
        }
        if let Some(next) = patch.next_step {
            p.next_step = next.trim().into();
        }
        if let Some(thread) = patch.t3_thread_id {
            p.t3_thread_id = thread.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(url) = patch.link {
            p.link = url.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(st) = patch.status {
            p.status = st;
        }
        p.updated_at = now;
        true
    }

    pub fn delete_project(&mut self, id: &str) -> bool {
        let before = self.projects.len();
        self.projects.retain(|p| !p.id.eq_ignore_ascii_case(id));
        self.projects.len() != before
    }

    pub fn project_tasks(&self, project_id: &str) -> (usize, usize) {
        let name = self.projects.iter().find(|p| p.id.eq_ignore_ascii_case(project_id)).map(|p| p.name.as_str()).unwrap_or("");
        let matches = |t: &&LifeTask| t.project.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(project_id) || (!name.is_empty() && p.eq_ignore_ascii_case(name)));
        let total = self.tasks.iter().filter(matches).count();
        let done = self.tasks.iter().filter(|t| matches(t) && t.done).count();
        (done, total)
    }

    pub fn active_projects(&self) -> usize {
        self.projects.iter().filter(|p| p.status != ProjectStatus::Done).count()
    }

    /// Parses quick inline task/project input:
    /// - `p: Project name` creates a project and returns its id.
    /// - `f: Who - subject (email)` creates a follow-up and returns its id.
    /// - Otherwise creates a task; `!` marks high priority, `#slug` links a project, `@YYYY-MM-DD|@today|@tomorrow` sets due date.
    pub fn quick_add(&mut self, raw: &str, today: Date, now: i64, source: &str) -> Option<Added> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(rest) = trimmed.strip_prefix("p:").or_else(|| trimmed.strip_prefix("P:")) {
            let (clean, link) = extract_project_link(rest);
            let (name, next) = clean.split_once(" - ").unwrap_or((clean.as_str(), ""));
            return self.add_project(name, next, None, link, now).map(Added::Project);
        }
        if let Some(rest) = trimmed.strip_prefix("f:").or_else(|| trimmed.strip_prefix("F:")) {
            return self.add_followup(rest, today, now, source).map(Added::FollowUp);
        }
        self.add_task(trimmed, today, now, source).map(Added::Task)
    }

    pub fn add_task(&mut self, raw: &str, today: Date, now: i64, source: &str) -> Option<String> {
        let (text, priority, project, due) = parse_task(raw, today, &self.projects);
        if text.is_empty() {
            return None;
        }
        let id = next_id("t", self.tasks.iter().map(|t| t.id.as_str()));
        self.tasks.push(LifeTask { id: id.clone(), text, done: false, project, due, priority, source: source.into(), created_at: now, completed_at: None });
        Some(id)
    }

    pub fn add_task_parts(&mut self, text: &str, project: Option<String>, due: Option<String>, priority: Priority, now: i64, source: &str) -> Option<String> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let id = next_id("t", self.tasks.iter().map(|t| t.id.as_str()));
        self.tasks.push(LifeTask {
            id: id.clone(),
            text: text.into(),
            done: false,
            project: project.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
            due: due.and_then(|d| normalize_due(&d, Date::of(now))),
            priority,
            source: source.into(),
            created_at: now,
            completed_at: None,
        });
        Some(id)
    }

    pub fn toggle_task(&mut self, id: &str, now: i64) -> Option<bool> {
        let t = self.tasks.iter_mut().find(|t| t.id.eq_ignore_ascii_case(id))?;
        t.done = !t.done;
        t.completed_at = t.done.then_some(now);
        Some(t.done)
    }

    pub fn update_task(&mut self, id: &str, text: Option<&str>, project: Option<Option<&str>>, due: Option<Option<&str>>, priority: Option<Priority>, today: Date) -> bool {
        let Some(t) = self.tasks.iter_mut().find(|t| t.id.eq_ignore_ascii_case(id)) else {
            return false;
        };
        if let Some(s) = text.map(str::trim).filter(|s| !s.is_empty()) {
            t.text = s.into();
        }
        if let Some(p) = project {
            t.project = p.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        }
        if let Some(d) = due {
            t.due = d.and_then(|raw| normalize_due(raw, today));
        }
        if let Some(pri) = priority {
            t.priority = pri;
        }
        true
    }

    pub fn delete_task(&mut self, id: &str) -> bool {
        let before = self.tasks.len();
        self.tasks.retain(|t| !t.id.eq_ignore_ascii_case(id));
        self.tasks.len() != before
    }

    pub fn clear_done_tasks(&mut self) -> usize {
        let before = self.tasks.len();
        self.tasks.retain(|t| !t.done);
        before - self.tasks.len()
    }

    pub fn open_tasks(&self) -> usize {
        self.tasks.iter().filter(|t| !t.done).count()
    }

    /// Open tasks sorted by priority (high first), due date (soonest first), then newest; done tasks last.
    pub fn sorted_tasks(&self) -> Vec<&LifeTask> {
        let mut out: Vec<&LifeTask> = self.tasks.iter().collect();
        out.sort_by(|a, b| {
            a.done
                .cmp(&b.done)
                .then(b.priority.cmp(&a.priority))
                .then_with(|| match (&a.due, &b.due) {
                    (Some(x), Some(y)) => x.cmp(y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                })
                .then(b.created_at.cmp(&a.created_at))
        });
        out
    }

    pub fn add_followup(&mut self, raw: &str, today: Date, now: i64, source: &str) -> Option<String> {
        let (who, subject, contact, due) = parse_followup(raw, today);
        if who.is_empty() && subject.is_empty() {
            return None;
        }
        self.add_followup_parts(&who, &subject, &contact, due.or_else(|| Some(today.key())), now, source)
    }

    pub fn add_followup_parts(&mut self, who: &str, subject: &str, contact: &str, due: Option<String>, now: i64, source: &str) -> Option<String> {
        let who = who.trim();
        let subject = subject.trim();
        if who.is_empty() && subject.is_empty() {
            return None;
        }
        let id = next_id("f", self.followups.iter().map(|f| f.id.as_str()));
        self.followups.push(FollowUp {
            id: id.clone(),
            who: if who.is_empty() { subject.into() } else { who.into() },
            subject: if who.is_empty() { String::new() } else { subject.into() },
            contact: contact.trim().into(),
            due: due.and_then(|d| normalize_due(&d, Date::of(now))),
            done: false,
            source: source.into(),
            created_at: now,
            completed_at: None,
        });
        Some(id)
    }

    pub fn toggle_followup(&mut self, id: &str, now: i64) -> Option<bool> {
        let f = self.followups.iter_mut().find(|f| f.id.eq_ignore_ascii_case(id))?;
        f.done = !f.done;
        f.completed_at = f.done.then_some(now);
        Some(f.done)
    }

    pub fn update_followup(&mut self, id: &str, who: Option<&str>, subject: Option<&str>, contact: Option<&str>, due: Option<Option<&str>>, today: Date) -> bool {
        let Some(f) = self.followups.iter_mut().find(|f| f.id.eq_ignore_ascii_case(id)) else {
            return false;
        };
        if let Some(w) = who.map(str::trim).filter(|s| !s.is_empty()) {
            f.who = w.into();
        }
        if let Some(s) = subject {
            f.subject = s.trim().into();
        }
        if let Some(c) = contact {
            f.contact = c.trim().into();
        }
        if let Some(d) = due {
            f.due = d.and_then(|raw| normalize_due(raw, today));
        }
        true
    }

    pub fn snooze_followup(&mut self, id: &str, days: i64, today: Date) -> Option<String> {
        let f = self.followups.iter_mut().find(|f| f.id.eq_ignore_ascii_case(id))?;
        let base = f.due.as_deref().and_then(Date::parse).map_or(today, |d| d.max(today));
        let next = base.add(days.max(1)).key();
        f.due = Some(next.clone());
        f.done = false;
        Some(next)
    }

    pub fn delete_followup(&mut self, id: &str) -> bool {
        let before = self.followups.len();
        self.followups.retain(|f| !f.id.eq_ignore_ascii_case(id));
        self.followups.len() != before
    }

    pub fn clear_done_followups(&mut self) -> usize {
        let before = self.followups.len();
        self.followups.retain(|f| !f.done);
        before - self.followups.len()
    }

    pub fn open_followups(&self) -> usize {
        self.followups.iter().filter(|f| !f.done).count()
    }

    pub fn due_followups(&self, today: Date) -> usize {
        self.followups.iter().filter(|f| matches!(f.due_state(today), DueState::Overdue | DueState::Today)).count()
    }

    pub fn sorted_followups(&self, today: Date) -> Vec<&FollowUp> {
        let mut out: Vec<&FollowUp> = self.followups.iter().collect();
        out.sort_by(|a, b| a.done.cmp(&b.done).then(a.due_state(today).cmp(&b.due_state(today))).then_with(|| a.due.cmp(&b.due)).then(b.created_at.cmp(&a.created_at)));
        out
    }

    /// Evaluates whether a gentle reminder should appear in the pill at `now` (local unix seconds).
    /// Returns at most one reminder per tick and updates `nudges` so Smooth never spams.
    pub fn next_reminder(&self, cfg: &LifeCfg, now: i64, nudges: &mut NudgeState) -> Option<LifeReminder> {
        if !cfg.reminders {
            return None;
        }
        let today = Date::of(now);
        let mins = minutes(now);
        let wake = (cfg.wake_hour as i64) * 60;
        let sleep = (cfg.sleep_hour as i64) * 60;
        if mins < wake || mins >= sleep {
            return None;
        }
        if nudges.day != Some(today) {
            *nudges = NudgeState { day: Some(today), ..Default::default() };
        }
        // Space any two different gentle reminders at least 15 minutes apart.
        if nudges.last_any.is_some_and(|t| now - t < 15 * 60) {
            return None;
        }

        // 1. Meds / Vitamins morning check-in (once per day after meds_hour).
        let meds_mins = (cfg.meds_hour as i64) * 60;
        if !nudges.meds_sent && mins >= meds_mins {
            let mut missing: Vec<(&str, &str)> = vec![];
            for id in ["meds", "vitamins"] {
                if let Some(h) = self.habit(id).filter(|h| h.enabled) {
                    if self.count(today, &h.id) < h.target.max(1) {
                        missing.push((h.id.as_str(), h.name.as_str()));
                    }
                }
            }
            if !missing.is_empty() {
                nudges.meds_sent = true;
                nudges.last_any = Some(now);
                return Some(LifeReminder::Meds { first_id: missing[0].0.into(), missing: missing.into_iter().map(|(_, n)| n.into()).collect() });
            }
        }

        // 2. Hydration reminder every `water_interval_minutes` while behind on water.
        if cfg.water_interval_minutes > 0 {
            if let Some(h) = self.habit("water").filter(|h| h.enabled) {
                let target = h.target.max(1);
                let count = self.count(today, &h.id);
                if count < target {
                    let interval = (cfg.water_interval_minutes as i64) * 60;
                    let anchor = [today.at(wake), self.last_logged(today, &h.id).unwrap_or(0), nudges.water_at.unwrap_or(0)].into_iter().max().unwrap_or(0);
                    if now - anchor >= interval {
                        nudges.water_at = Some(now);
                        nudges.last_any = Some(now);
                        return Some(LifeReminder::Water { count, target });
                    }
                }
            }
        }

        // 3. Afternoon movement / get outside check (once per day after move_hour).
        let move_mins = (cfg.move_hour as i64) * 60;
        if !nudges.move_sent && mins >= move_mins {
            let move_habits: Vec<&HabitDef> = self.enabled_habits().filter(|h| h.group == HabitGroup::Move).collect();
            let any_done = move_habits.iter().any(|h| self.count(today, &h.id) >= h.target.max(1));
            if !move_habits.is_empty() && !any_done {
                nudges.move_sent = true;
                nudges.last_any = Some(now);
                let first_id = move_habits.iter().find(|h| h.id == "outside").or(move_habits.first()).map(|h| h.id.clone()).unwrap_or_else(|| "outside".into());
                return Some(LifeReminder::Move { first_id });
            }
        }

        // 4. Due / overdue follow-ups digest (once per day an hour after wake).
        if !nudges.followups_sent && mins >= wake + 60 {
            let due: Vec<&FollowUp> = self.sorted_followups(today).into_iter().filter(|f| matches!(f.due_state(today), DueState::Overdue | DueState::Today)).collect();
            if let Some(first) = due.first() {
                nudges.followups_sent = true;
                nudges.last_any = Some(now);
                return Some(LifeReminder::FollowUps { count: due.len(), who: first.who.clone(), subject: first.subject.clone() });
            }
        }

        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Added {
    Task(String),
    Project(String),
    FollowUp(String),
}

/// In-memory cooldown state so gentle reminders never spam.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NudgeState {
    pub day: Option<Date>,
    pub water_at: Option<i64>,
    pub meds_sent: bool,
    pub move_sent: bool,
    pub followups_sent: bool,
    pub last_any: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LifeReminder {
    Water { count: u16, target: u16 },
    Meds { first_id: String, missing: Vec<String> },
    Move { first_id: String },
    FollowUps { count: usize, who: String, subject: String },
}

fn next_id<'a>(prefix: &str, existing: impl Iterator<Item = &'a str>) -> String {
    let max = existing.filter_map(|id| id.strip_prefix(prefix)?.parse::<u64>().ok()).max().unwrap_or(0);
    format!("{prefix}{}", max + 1)
}

pub fn normalize_due(raw: &str, today: Date) -> Option<String> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    match s.as_str() {
        "today" => Some(today.key()),
        "tomorrow" | "tmr" => Some(today.add(1).key()),
        _ => {
            if let Some(days) = s.strip_prefix('+').and_then(|r| r.trim_end_matches('d').parse::<i64>().ok()) {
                return Some(today.add(days.max(0)).key());
            }
            Date::parse(&s).map(|d| d.key())
        }
    }
}

fn parse_task(raw: &str, today: Date, projects: &[Project]) -> (String, Priority, Option<String>, Option<String>) {
    let mut priority = Priority::Normal;
    let mut project = None;
    let mut due = None;
    let mut words = vec![];
    for tok in raw.split_whitespace() {
        if tok == "!" {
            priority = Priority::High;
            continue;
        }
        if let Some(rest) = tok.strip_prefix('!').filter(|r| !r.is_empty()) {
            priority = Priority::High;
            words.push(rest);
            continue;
        }
        if let Some(tag) = tok.strip_prefix('#').filter(|t| !t.is_empty()) {
            let matched = projects.iter().find(|p| p.id.eq_ignore_ascii_case(tag) || p.name.eq_ignore_ascii_case(tag)).map(|p| p.id.clone());
            // Keep issue/PR numbers like `#46` inside the task text unless a project explicitly matches.
            if project.is_none() && (matched.is_some() || tag.chars().next().is_some_and(|c| c.is_ascii_alphabetic())) {
                project = Some(matched.unwrap_or_else(|| tag.to_string()));
                continue;
            }
        }
        if let Some(date_tok) = tok.strip_prefix('@').filter(|d| !d.is_empty()) {
            if let Some(norm) = normalize_due(date_tok, today) {
                due = Some(norm);
                continue;
            }
        }
        words.push(tok);
    }
    let mut text = words.join(" ");
    if let Some(stripped) = text.strip_suffix('!').filter(|_| priority == Priority::Normal) {
        if stripped.ends_with(' ') {
            priority = Priority::High;
            text = stripped.trim_end().to_string();
        }
    }
    (text.trim().to_string(), priority, project, due)
}

fn parse_followup(raw: &str, today: Date) -> (String, String, String, Option<String>) {
    let mut s = raw.trim().to_string();
    let mut contact = String::new();
    let mut due = None;

    // Extract `(contact)` if it looks like an email or URL.
    if let (Some(open), Some(close)) = (s.rfind('('), s.rfind(')')) {
        if close > open {
            let inside = s[open + 1..close].trim();
            if inside.contains('@') || inside.starts_with("http://") || inside.starts_with("https://") || inside.starts_with("mailto:") {
                contact = inside.to_string();
                s = format!("{} {}", s[..open].trim_end(), s[close + 1..].trim_start()).trim().to_string();
            }
        }
    }

    // Extract optional trailing `@date` or bare email/URL token.
    let mut kept = vec![];
    for tok in s.split_whitespace() {
        if due.is_none() {
            if let Some(d) = tok.strip_prefix('@').and_then(|x| normalize_due(x, today)) {
                due = Some(d);
                continue;
            }
        }
        if contact.is_empty() && (tok.starts_with("http://") || tok.starts_with("https://") || tok.starts_with("mailto:") || (tok.contains('@') && tok.contains('.'))) {
            contact = tok.trim_matches(&[',', ';', '<', '>'][..]).to_string();
            continue;
        }
        kept.push(tok);
    }
    let clean = kept.join(" ");
    let (who, subject) = if let Some((a, b)) = clean.split_once(" - ") {
        (a.trim().to_string(), b.trim().to_string())
    } else if let Some((a, b)) = clean.split_once(": ") {
        (a.trim().to_string(), b.trim().to_string())
    } else {
        (clean, String::new())
    };
    (who, subject, contact, due)
}

/// Extracts an optional `(uri)` or bare `scheme://...` link from `p:` quick-add text.
fn extract_project_link(raw: &str) -> (String, Option<String>) {
    let mut s = raw.trim().to_string();
    if let (Some(a), Some(b)) = (s.rfind('('), s.rfind(')')) {
        if b > a {
            let inside = s[a + 1..b].trim();
            if classify_link(inside).is_some() {
                let link = inside.to_string();
                let clean = format!("{} {}", s[..a].trim(), s[b + 1..].trim()).trim().to_string();
                return (clean, Some(link));
            }
        }
    }
    let mut link = None;
    let mut kept = vec![];
    for tok in s.split_whitespace() {
        let stripped = tok.trim_matches(&[',', ';', '<', '>'][..]);
        if link.is_none() && stripped.contains("://") && classify_link(stripped).is_some() {
            link = Some(stripped.to_string());
            continue;
        }
        kept.push(tok);
    }
    s = kept.join(" ");
    (s, link)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Helper to read `DAY` in tests or callers.
pub fn day_seconds() -> i64 {
    DAY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_habits_score_and_streaks() {
        let mut life = LifeData::default();
        let today = Date::new(2026, 12, 29);
        assert_eq!(life.day_score(today).total, 7);
        assert_eq!(life.day_score(today).ratio, 0.0);

        // Log 3 solid days including yesterday, leaving today partial (streak still holds!).
        for offset in 1..=3 {
            let d = today.add(-offset);
            let ts = d.at(12 * 60);
            life.set_habit(d, "water", 8, ts);
            life.set_habit(d, "meals", 3, ts);
            life.toggle_habit(d, "meds", ts);
            life.toggle_habit(d, "vitamins", ts);
            life.toggle_habit(d, "walk", ts);
        }
        assert_eq!(life.streak(today), 3);
        assert_eq!(life.habit_streak(today, "water"), 3);

        // Hit 5/7 today (71.4% >= 70%) -> streak becomes 4!
        let now = today.at(14 * 60);
        for _ in 0..8 {
            life.step_habit(today, "water", 1, now);
        }
        life.set_habit(today, "meals", 3, now);
        life.toggle_habit(today, "meds", now);
        life.toggle_habit(today, "vitamins", now);
        life.toggle_habit(today, "outside", now);
        let score = life.day_score(today);
        assert_eq!(score.done, 5);
        assert_eq!(score.water, (8, 8));
        assert!(score.ratio >= STREAK_THRESHOLD);
        assert_eq!(life.streak(today), 4);
        assert_eq!(life.habit_streak(today, "water"), 4);

        let hist = life.history(today, 7);
        assert_eq!(hist.len(), 7);
        assert_eq!(hist.last().unwrap().0, today);
        assert_eq!(hist.last().unwrap().1.done, 5);
    }

    #[test]
    fn quick_add_parses_tasks_projects_and_followups() {
        let mut life = LifeData::default();
        let today = Date::new(2026, 12, 29);
        let now = today.at(10 * 60);

        let p = life.quick_add("p: Smooth Life Widget - Ship v1", today, now, "agent");
        assert_eq!(p, Some(Added::Project("p1".into())));
        assert_eq!(life.projects[0].name, "Smooth Life Widget");
        assert_eq!(life.projects[0].next_step, "Ship v1");

        let t = life.quick_add("!Finish tests #p1 @tomorrow", today, now, "agent");
        assert_eq!(t, Some(Added::Task("t1".into())));
        assert_eq!(life.tasks[0].text, "Finish tests");
        assert_eq!(life.tasks[0].priority, Priority::High);
        assert_eq!(life.tasks[0].project.as_deref(), Some("p1"));
        assert_eq!(life.tasks[0].due.as_deref(), Some("2026-12-30"));
        assert_eq!(life.project_tasks("p1"), (0, 1));
        life.toggle_task("t1", now);
        assert_eq!(life.project_tasks("p1"), (1, 1));

        // Numeric PR/issue references like `#46` stay in the task text instead of stealing the project tag.
        let t2 = life.quick_add("Review PR #46 notes #p1", today, now, "t3");
        assert_eq!(t2, Some(Added::Task("t2".into())));
        assert_eq!(life.tasks[1].text, "Review PR #46 notes");
        assert_eq!(life.tasks[1].project.as_deref(), Some("p1"));

        let f = life.quick_add("f: Intel Support - RMA check (support@intel.com) @today", today, now, "user");
        assert_eq!(f, Some(Added::FollowUp("f1".into())));
        assert_eq!(life.followups[0].who, "Intel Support");
        assert_eq!(life.followups[0].subject, "RMA check");
        assert_eq!(life.followups[0].contact, "support@intel.com");
        assert_eq!(life.followups[0].contact_uri().as_deref(), Some("mailto:support@intel.com?subject=Re%3A%20RMA%20check"));
        assert_eq!(life.due_followups(today), 1);

        assert_eq!(life.snooze_followup("f1", 1, today).as_deref(), Some("2026-12-30"));
        assert_eq!(life.due_followups(today), 0);
    }

    #[test]
    fn gentle_reminders_respect_hours_cooldown_and_completion() {
        let mut life = LifeData::default();
        let cfg = LifeCfg::default();
        let today = Date::new(2026, 12, 29);
        let mut nudges = NudgeState::default();

        // Before wake_hour (8:00): quiet.
        assert_eq!(life.next_reminder(&cfg, today.at(7 * 60), &mut nudges), None);

        // 09:30 -> 90m since wake_hour (8:00), hydration nudge fires.
        assert_eq!(life.next_reminder(&cfg, today.at(9 * 60 + 30), &mut nudges), Some(LifeReminder::Water { count: 0, target: 8 }));
        // 5 minutes later -> cooldown suppresses any nudge.
        assert_eq!(life.next_reminder(&cfg, today.at(9 * 60 + 35), &mut nudges), None);

        // 10:00 -> morning meds/vitamins check-in fires once.
        assert!(matches!(life.next_reminder(&cfg, today.at(10 * 60), &mut nudges), Some(LifeReminder::Meds { .. })));
        // 10:20 -> meds already sent; water not yet 90m since 9:30.
        assert_eq!(life.next_reminder(&cfg, today.at(10 * 60 + 20), &mut nudges), None);

        // 15:00 -> movement nudge if no workout/outside/walk done.
        life.set_habit(today, "water", 8, today.at(14 * 60));
        assert!(matches!(life.next_reminder(&cfg, today.at(15 * 60), &mut nudges), Some(LifeReminder::Move { .. })));
        // After sleep_hour (22:00): quiet.
        assert_eq!(life.next_reminder(&cfg, today.at(22 * 60 + 5), &mut nudges), None);
    }

    #[test]
    fn json_roundtrip_preserves_custom_habits_and_recovers_empty() {
        let mut life = LifeData::default();
        let today = Date::new(2026, 12, 29);
        life.step_habit(today, "water", 3, today.at(11 * 60));
        let json = serde_json::to_string_pretty(&life).unwrap();
        let parsed: LifeData = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, life);

        let mut empty: LifeData = serde_json::from_str("{}").unwrap();
        empty.ensure_defaults();
        assert_eq!(empty.habits.len(), 7);
    }

    #[test]
    fn updates_projects_tasks_and_followups_in_place() {
        let mut life = LifeData::default();
        let today = Date::new(2026, 12, 29);
        let now = today.at(12 * 60);
        let pid = life.add_project("Atlas", "Initial", None, None, now).unwrap();
        assert!(life.update_project(
            &pid,
            ProjectPatch {
                name: Some("Atlas Video Studio"),
                next_step: Some("Ship PR #46"),
                t3_thread_id: Some(Some("thr-1")),
                link: Some(Some("vscode://file/T:/Projects/git/atlas")),
                status: Some(ProjectStatus::Waiting),
            },
            now + 60,
        ));
        assert_eq!(life.projects[0].name, "Atlas Video Studio");
        assert_eq!(life.projects[0].next_step, "Ship PR #46");
        assert_eq!(life.projects[0].t3_thread_id.as_deref(), Some("thr-1"));
        assert_eq!(life.projects[0].link_target(), Some(("vscode://file/T:/Projects/git/atlas", LinkKind::Editor)));
        assert_eq!(life.projects[0].status, ProjectStatus::Waiting);

        let p_quick = life.quick_add("p: FirstMile - Test checkout (https://github.com/org/firstmile/pull/12)", today, now, "user");
        assert_eq!(p_quick, Some(Added::Project("p2".into())));
        assert_eq!(life.projects[1].name, "FirstMile");
        assert_eq!(life.projects[1].next_step, "Test checkout");
        assert_eq!(life.projects[1].link_target(), Some(("https://github.com/org/firstmile/pull/12", LinkKind::Web)));

        assert_eq!(classify_link(r"T:\Projects\git\Atlas Video Studio"), Some((r"T:\Projects\git\Atlas Video Studio", LinkKind::Folder)));
        assert_eq!(classify_link("obsidian://open?vault=Notes"), Some(("obsidian://open?vault=Notes", LinkKind::App)));
        assert_eq!(classify_link("not a link: just text"), None);

        let tid = life.add_task_parts("Check build", Some(pid.clone()), Some("today".into()), Priority::Normal, now, "t3").unwrap();
        assert!(life.update_task(&tid, Some("Review export modal"), Some(Some(&pid)), Some(Some("tomorrow")), Some(Priority::High), today));
        assert_eq!(life.tasks[0].text, "Review export modal");
        assert_eq!(life.tasks[0].due.as_deref(), Some("2026-12-30"));
        assert_eq!(life.tasks[0].priority, Priority::High);

        let fid = life.add_followup_parts("Support", "Ticket", "", Some("today".into()), now, "t3").unwrap();
        assert!(life.update_followup(&fid, None, Some("RMA status"), Some("t3code://threads/env/thr-1"), Some(Some("+2d")), today));
        assert_eq!(life.followups[0].subject, "RMA status");
        assert_eq!(life.followups[0].due.as_deref(), Some("2026-12-31"));
        assert_eq!(life.followups[0].contact_uri().as_deref(), Some("t3code://threads/env/thr-1"));
    }
}
