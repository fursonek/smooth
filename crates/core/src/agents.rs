//! What the agents of T3 Code and OpenChamber are doing, worked out from their own records.
use crate::config::Agents;
use serde_json::Value;

/// The program whose agents these are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    T3,
    OpenChamber,
}
impl Source {
    pub fn app(self) -> &'static str {
        match self {
            Source::T3 => "T3 Code",
            Source::OpenChamber => "OpenChamber",
        }
    }
}

/// One thread the way T3 Code keeps it. What does not apply is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub project: String,
    /// The thread that started this one to do a part of its work.
    pub parent: String,
    /// The last run that has begun, and how it is going.
    pub run: String,
    pub status: String,
    /// Another message is waiting for its turn.
    pub queued: bool,
    /// What kind of answer it asks for.
    pub request: String,
    /// Work that goes on after the run, as JSON.
    pub background: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Stopped by the user, or never started.
    Idle,
    Working,
    /// It has asked something.
    Question,
    /// It wants to do something it may not do by itself.
    Approval,
    Done,
    Failed,
}
impl Phase {
    /// Nothing happens until the user does something.
    pub fn waits(self) -> bool {
        matches!(self, Phase::Question | Phase::Approval)
    }
    pub fn wanted(self, by: Agents) -> bool {
        match by {
            Agents::Off => false,
            Agents::Needed => self.waits() || self == Phase::Failed,
            Agents::All => self.waits() || matches!(self, Phase::Failed | Phase::Done),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub source: Source,
    pub id: String,
    pub title: String,
    pub project: String,
    pub run: String,
    pub phase: Phase,
    /// Kept at work only by a helper of this thread, so a finish needs one more look.
    pub helper: bool,
}

/// The same rules T3 Code itself goes by.
fn phase(r: &Row) -> Phase {
    match r.request.as_str() {
        "user_input" => return Phase::Question,
        "" | "auth_refresh" => {}
        _ => return Phase::Approval,
    }
    let tasks = serde_json::from_str::<Value>(&r.background).ok();
    let tasks = tasks.as_ref().and_then(Value::as_array).map_or(&[][..], |a| a);
    let is = |t: &Value, k: &str| t[k].as_bool() == Some(true);
    if tasks.iter().any(|t| is(t, "needsUserAction")) {
        return Phase::Question;
    }
    // A command left running does not keep a thread from being done, a helper does.
    let more = r.queued || tasks.iter().any(|t| is(t, "awaited") || matches!(t["kind"].as_str(), Some("subagent" | "background_task")));
    match r.status.as_str() {
        "preparing" | "starting" | "running" | "waiting" => Phase::Working,
        "completed" if more => Phase::Working,
        "completed" => Phase::Done,
        "failed" => Phase::Failed,
        _ => Phase::Idle,
    }
}

/// The threads the user has started. When a helper of one of them waits, the thread does.
pub fn agents(rows: &[Row]) -> Vec<Agent> {
    build(rows, Source::T3)
}
fn build(rows: &[Row], source: Source) -> Vec<Agent> {
    let mut out: Vec<Agent> = rows
        .iter()
        .filter(|r| r.parent.is_empty())
        .map(|r| Agent { source, id: r.id.clone(), title: r.title.trim().into(), project: r.project.clone(), run: r.run.clone(), phase: phase(r), helper: false })
        .collect();
    for r in rows.iter().filter(|r| !r.parent.is_empty()) {
        let asks = phase(r);
        if !asks.waits() {
            continue;
        }
        let mut top = r;
        // Helpers can have helpers. Not more often than there are rows, whatever is written there.
        for _ in 0..rows.len() {
            match rows.iter().find(|p| p.id == top.parent) {
                Some(p) => top = p,
                None => break,
            }
        }
        if let Some(a) = out.iter_mut().find(|a| {
            a.id == top.id
                && match source {
                    Source::T3 => a.phase == Phase::Working,
                    // OpenChamber can mark a parent interrupted or failed while its helper still waits.
                    Source::OpenChamber => !a.phase.waits() || a.phase == Phase::Approval && asks == Phase::Question,
                }
        }) {
            a.phase = asks;
        }
    }
    out
}

/// The port OpenChamber Desktop listens on, from its settings file.
pub fn openchamber_port(settings: &str) -> Option<u16> {
    let v: Value = serde_json::from_str(settings).ok()?;
    u16::try_from(v.get("desktopLocalPort")?.as_u64()?).ok().filter(|p| *p > 0)
}

/// OpenChamber sessions and their live statuses from its local API.
/// `status` is `/api/sessions/status`; `sessions` is `{"data":[...]}` from `/api/session/<id>`.
pub fn openchamber(status: &str, sessions: &str) -> Option<Vec<Agent>> {
    let status: Value = serde_json::from_str(status).ok()?;
    let sessions: Value = serde_json::from_str(sessions).ok()?;
    let list = sessions.get("data")?.as_array()?;
    let states = status.get("sessions").and_then(Value::as_object);
    let pending = status.get("pending").and_then(Value::as_object);
    let mut rows = Vec::with_capacity(list.len());
    for s in list {
        let Some(id) = s.get("id").and_then(Value::as_str) else { continue };
        let state = states.and_then(|m| m.get(id));
        let asking = pending.and_then(|m| m.get(id));
        let has = |k: &str| asking.and_then(|v| v.get(k)).and_then(Value::as_array).is_some_and(|a| !a.is_empty());
        let question = has("forms") || has("pages");
        let approval = has("permissions");
        let outcome = s.get("outcome").and_then(Value::as_str).unwrap_or("");
        let busy_ms = s.pointer("/time/busy").and_then(Value::as_u64).unwrap_or(0);
        let idle_ms = s.pointer("/time/idle").and_then(Value::as_u64).unwrap_or(0);
        let state_status = state.and_then(|v| v.get("status")).and_then(Value::as_str).unwrap_or("");
        let turn_started = state.and_then(|v| v.get("turnStartedAt")).and_then(Value::as_u64).unwrap_or(0);
        // The outcome can still be from the previous turn while a new one is running.
        let busy = matches!(state_status, "busy" | "retry") || busy_ms > 0 && (idle_ms == 0 || busy_ms > idle_ms);
        let (request, row_status) = if question {
            ("user_input", "running")
        } else if approval {
            ("command", "running")
        } else if busy {
            ("", "running")
        } else {
            (
                "",
                match outcome {
                    "succeeded" => "completed",
                    "failed" => "failed",
                    _ => "interrupted",
                },
            )
        };
        let title = s.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let dir = s.pointer("/location/directory").and_then(Value::as_str).unwrap_or("");
        let project = dir.rsplit(['\\', '/']).find(|p| !p.is_empty()).unwrap_or("").to_string();
        let parent = s
            .get("parentID")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .or_else(|| s.pointer("/metadata/openchamber/parentID").and_then(Value::as_str).filter(|p| !p.is_empty()))
            .unwrap_or("")
            .to_string();
        let goal = s.pointer("/metadata/openchamber/goal/status").and_then(Value::as_str) == Some("active");
        let run = if busy_ms > 0 { busy_ms } else { turn_started };
        rows.push(Row { id: id.to_string(), title, project, parent, run: run.to_string(), status: row_status.to_string(), queued: goal, request: request.to_string(), background: String::new() });
    }
    // A busy or waiting helper keeps its thread from being done, and hands its question to the top.
    let direct: Vec<Phase> = rows.iter().map(phase).collect();
    let mut active: Vec<bool> = direct.iter().map(|p| *p == Phase::Working || p.waits()).collect();
    let mut kept_by_helper = std::collections::HashSet::new();
    for _ in 0..rows.len() {
        let mut changed = false;
        for i in 0..rows.len() {
            if !active[i] || rows[i].parent.is_empty() {
                continue;
            }
            let parent = rows[i].parent.clone();
            if let Some(p) = rows.iter().position(|r| r.id == parent) {
                if matches!(direct[p], Phase::Done | Phase::Idle | Phase::Failed) {
                    kept_by_helper.insert(rows[p].id.clone());
                }
                rows[p].queued = true;
                if !active[p] {
                    active[p] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let mut out = build(&rows, Source::OpenChamber);
    for a in &mut out {
        if kept_by_helper.contains(&a.id) {
            a.helper = true;
        }
    }
    Some(out)
}

/// What the user may want to hear about since the last look. A thread seen for the first time is no news:
/// it has only been renamed or opened again.
pub fn news<'a>(was: &[Agent], now: &'a [Agent]) -> Vec<&'a Agent> {
    now.iter()
        .filter(|a| {
            let before = was.iter().find(|b| b.source == a.source && b.id == a.id);
            match a.phase {
                Phase::Idle | Phase::Working => false,
                Phase::Question | Phase::Approval => before.is_none_or(|b| b.phase != a.phase),
                Phase::Done | Phase::Failed => before.is_some_and(|b| b.run != a.run || b.phase == Phase::Working || b.phase.waits()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, status: &str) -> Row {
        Row { id: id.into(), title: format!("{id} "), run: "1".into(), status: status.into(), ..Default::default() }
    }
    fn one(r: Row) -> Phase {
        agents(&[r])[0].phase
    }
    #[test]
    fn each_state_has_its_meaning() {
        for (s, p) in [("running", Phase::Working), ("waiting", Phase::Working), ("completed", Phase::Done), ("failed", Phase::Failed), ("interrupted", Phase::Idle), ("", Phase::Idle)] {
            assert_eq!(one(row("a", s)), p, "{s}");
        }
        assert_eq!(one(Row { request: "user_input".into(), ..row("a", "running") }), Phase::Question);
        assert_eq!(one(Row { request: "command".into(), ..row("a", "running") }), Phase::Approval);
        assert_eq!(one(Row { request: "auth_refresh".into(), ..row("a", "running") }), Phase::Working);
    }
    #[test]
    fn it_is_not_done_while_something_goes_on() {
        let with = |b: &str| one(Row { background: b.into(), ..row("a", "completed") });
        assert_eq!(one(Row { queued: true, ..row("a", "completed") }), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"subagent"}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","awaited":true}]"#), Phase::Working);
        assert_eq!(with(r#"[{"taskId":"x","kind":"command","needsUserAction":true}]"#), Phase::Question);
        for quiet in [r#"[{"taskId":"x","kind":"command"}]"#, "[]", "null", "", "{", r#"{"kind":"subagent"}"#] {
            assert_eq!(with(quiet), Phase::Done, "{quiet}");
        }
    }
    #[test]
    fn a_helper_speaks_through_its_thread() {
        let asks = Row { parent: "b".into(), request: "command".into(), ..row("c", "running") };
        let v = agents(&[row("a", "running"), Row { parent: "a".into(), ..row("b", "running") }, asks.clone()]);
        assert_eq!((v.len(), v[0].phase, v[0].title.as_str()), (1, Phase::Approval, "a"));
        // One that goes in circles.
        assert!(agents(&[Row { parent: "c".into(), ..row("b", "running") }, asks]).is_empty());
    }
    #[test]
    fn only_changes_are_news() {
        let v = |s: &str, run: &str| agents(&[Row { run: run.into(), ..row("a", s) }]);
        let phases = |was: &[Agent], now: &[Agent]| news(was, now).iter().map(|a| a.phase).collect::<Vec<_>>();
        assert_eq!(phases(&v("running", "1"), &v("completed", "1")), [Phase::Done]);
        assert_eq!(phases(&v("completed", "1"), &v("completed", "2")), [Phase::Done], "it was over before the next look");
        assert_eq!(phases(&v("completed", "1"), &v("completed", "1")), []);
        assert_eq!(phases(&[], &v("completed", "1")), []);
        assert_eq!(phases(&v("running", "1"), &v("interrupted", "1")), []);
        let asks = agents(&[Row { request: "user_input".into(), ..row("a", "running") }]);
        assert_eq!(phases(&v("running", "1"), &asks), [Phase::Question]);
        assert_eq!(phases(&asks, &asks), []);
        assert!(!Phase::Done.wanted(Agents::Needed) && Phase::Done.wanted(Agents::All) && !Phase::Question.wanted(Agents::Off));
    }
    #[test]
    fn openchamber_sessions_match_the_same_rules() {
        let status = r#"{"complete":true,"serverTime":1000,"sessions":{
            "a":{"status":"idle","lastUpdateAt":900},
            "b":{"status":"idle","lastUpdateAt":900},
            "c":{"status":"idle","lastUpdateAt":900},
            "d":{"status":"idle","lastUpdateAt":900},
            "parent":{"status":"idle","lastUpdateAt":900},
            "child":{"status":"idle","lastUpdateAt":900},
            "goal":{"status":"idle","lastUpdateAt":900},
            "q":{"status":"idle","lastUpdateAt":900},
            "p":{"status":"idle","lastUpdateAt":900}
        },"pending":{
            "q":{"permissions":[],"forms":[{"id":"f"}],"pages":[]},
            "p":{"permissions":[{"id":"p"}],"forms":[],"pages":[]}
        }}"#;
        let session = |id: &str, title: &str, extra: &str| format!(r#"{{"id":"{id}","title":"{title}","location":{{"directory":"E:\\Project\\smooth"}}{extra}}}"#);
        let data = [
            // A new turn still reports last turn's outcome, but its busy time is newer than its idle time.
            session("a", "Feature", r#","outcome":"succeeded","time":{"busy":200,"idle":100}"#),
            session("b", "Done", r#","outcome":"succeeded","time":{"busy":100,"idle":200}"#),
            session("c", "Failed", r#","outcome":"failed","time":{"busy":100,"idle":200}"#),
            session("d", "Stopped", r#","outcome":"interrupted","time":{"busy":100,"idle":200}"#),
            session("q", "Question", r#","outcome":"succeeded","time":{"busy":100,"idle":200}"#),
            session("p", "Permission", r#","outcome":"succeeded","time":{"busy":100,"idle":200}"#),
            session("parent", "Parent", r#","outcome":"succeeded","time":{"busy":100,"idle":200}"#),
            session("child", "Child", r#","parentID":"parent","outcome":"succeeded","time":{"busy":300,"idle":200}"#),
            session("goal", "Goal", r#","outcome":"succeeded","time":{"busy":100,"idle":200},"metadata":{"openchamber":{"goal":{"status":"active"}}}"#),
        ];
        let sessions = format!(r#"{{"data":[{}]}}"#, data.join(","));
        let got = openchamber(status, &sessions).unwrap();
        let phase = |id: &str| got.iter().find(|a| a.id == id).map(|a| (a.phase, a.source, a.project.as_str(), a.run.as_str()));
        assert_eq!(phase("a"), Some((Phase::Working, Source::OpenChamber, "smooth", "200")));
        assert_eq!(phase("b").map(|x| x.0), Some(Phase::Done));
        assert_eq!(phase("c").map(|x| x.0), Some(Phase::Failed));
        assert_eq!(phase("d").map(|x| x.0), Some(Phase::Idle));
        assert_eq!(phase("q").map(|x| x.0), Some(Phase::Question));
        assert_eq!(phase("p").map(|x| x.0), Some(Phase::Approval));
        assert_eq!(phase("goal").map(|x| x.0), Some(Phase::Working));
        // A busy helper keeps its thread from ending, and does not show as a thread of its own.
        assert_eq!(phase("parent").map(|x| x.0), Some(Phase::Working));
        assert_eq!(phase("child"), None);
    }
    #[test]
    fn openchamber_waits_through_a_helper_and_reads_its_port() {
        let status = r#"{"sessions":{"parent":{"status":"idle"},"child":{"status":"idle"}},"pending":{"child":{"permissions":[{"id":"p"}],"forms":[],"pages":[]}}}"#;
        let sessions = r#"{"data":[
            {"id":"parent","title":"Parent","outcome":"succeeded","time":{"busy":100,"idle":200}},
            {"id":"child","title":"Child","parentID":"parent","outcome":"succeeded","time":{"busy":100,"idle":200}}
        ]}"#;
        let got = openchamber(status, sessions).unwrap();
        assert_eq!((got.len(), got[0].phase, got[0].helper), (1, Phase::Approval, true));
        // A parent that failed or was interrupted still takes its helper's question.
        for outcome in ["failed", "interrupted"] {
            let status = r#"{"sessions":{},"pending":{"child":{"permissions":[{"id":"p"}],"forms":[],"pages":[]}}}"#;
            let sessions = format!(
                r#"{{"data":[
                    {{"id":"parent","title":"Parent","outcome":"{outcome}","time":{{"busy":100,"idle":200}}}},
                    {{"id":"child","title":"Child","parentID":"parent","outcome":"succeeded","time":{{"busy":100,"idle":200}}}}
                ]}}"#
            );
            let got = openchamber(status, &sessions).unwrap();
            assert_eq!((got.len(), got[0].phase), (1, Phase::Approval), "{outcome}");
        }
        assert_eq!(openchamber_port(r#"{"desktopLocalPort":57123}"#), Some(57123));
        assert_eq!(openchamber_port(r#"{"desktopLocalPort":0}"#), None);
        assert_eq!(openchamber_port("not json"), None);
    }
}
