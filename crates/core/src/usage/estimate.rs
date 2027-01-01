//! How much of a plan of Claude is used by now, when the last to tell it did so a while ago: the tokens Claude Code has written down since
//! then say the rest.
//!
//! How Anthropic counts a limit is not public, so none of this is certain. It is what shows from outside. If each token counts by its
//! list price, a per cent of a limit costs nearly the same from one session to the next. What it costs depends on the plan and on the
//! month, so it is learned from what was told before and stands nowhere in here. And a session begins with the first question, at the last
//! full ten minutes, and ends five hours later.
use super::{moment, num, secs, Plan, Window};
use crate::date::DAY;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

const MINUTE: i64 = 60;
const SESSION: i64 = 5 * 3600;
const WEEK: i64 = 7 * DAY;
/// A limit that went down by this much has started over. Less is a matter of rounding.
const FELL: f32 = 2.0;

/// What a million tokens cost by the price list, in dollars, and the part of it that is asked for those that were in the cache. The first
/// one that fits counts, and the last is for whatever comes next.
const PRICES: [(&str, f64, f64); 9] = [
    ("fable-5-2", 8.0, 0.025),
    ("fable", 10.0, 0.025),
    ("haiku-4", 1.0, 0.1),
    ("haiku", 0.1, 0.1),
    ("sonnet-5-", 2.0, 0.05),
    ("sonnet-5", 2.0, 0.1),
    ("sonnet", 3.0, 0.1),
    ("opus-5-", 4.0, 0.05),
    ("", 5.0, 0.1),
];
/// What an answer costs, in billionths of a dollar. Only how answers compare to each other matters.
fn cost(model: &str, usage: &Value) -> u64 {
    let (_, price, cached) = PRICES.into_iter().find(|p| model.contains(p.0)).unwrap_or(PRICES[8]);
    let n = |v: &Value, k: &str| num(v, &[k]).unwrap_or(0.0).clamp(0.0, 1e9);
    let kept = n(usage, "cache_creation_input_tokens");
    // To keep something for an hour costs more than for five minutes.
    let hour = usage.get("cache_creation").map_or(0.0, |c| n(c, "ephemeral_1h_input_tokens")).min(kept);
    let all = n(usage, "input_tokens") + 1.25 * (kept - hour) + 2.0 * hour + cached * n(usage, "cache_read_input_tokens") + 5.0 * n(usage, "output_tokens");
    (price * 1000.0 * all) as u64
}

/// What was told about a limit at some moment.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Mark {
    at: i64,
    used: f32,
    /// 0 when that was not told.
    resets_at: i64,
}

/// Of a line in a log only what is needed here. The words of a conversation are skipped, not kept.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Value,
    message: Option<Message>,
    request_id: Option<String>,
    session_id: Option<String>,
    quota_limits: Option<Value>,
}
#[derive(Deserialize)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Value>,
}

/// What a conversation has used, or all those of an account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Tokens {
    /// The account it belongs to, by the hash of its id. `None` if the Claude app does not have this conversation.
    owner: Option<u64>,
    /// What the answers of a minute cost.
    spent: BTreeMap<i64, u64>,
    /// When a limit was used up. That is written down, too.
    session: Vec<Mark>,
    week: Vec<Mark>,
}
impl Tokens {
    /// What was spent after one moment and until another. The minute of the first is over.
    fn spent(&self, after: i64, until: i64) -> u64 {
        let (from, to) = (after.div_euclid(MINUTE) + 1, until.div_euclid(MINUTE));
        if from > to {
            return 0;
        }
        self.spent.range(from..=to).map(|m| *m.1).sum()
    }
}

/// What the logs of Claude Code say about tokens. It is kept on the disk, so there is nothing but numbers in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    /// How far each log was read, by the hash of its path.
    read: HashMap<u64, u64>,
    /// The conversations, by the hash of their id.
    talks: HashMap<u64, Tokens>,
    /// The answers that were counted, by the hash of their id: in which conversation and minute, and for how much.
    seen: HashMap<u64, (u64, i64, u64)>,
    /// Which account Claude Code was signed in with, and since when.
    signed: Vec<(i64, u64)>,
    /// What each account was told last when Claude Code asked: about the session and the week, by their length.
    told: HashMap<u64, Vec<(i64, Mark)>>,
    /// Whose the conversations of the Claude app are.
    #[serde(skip)]
    owners: HashMap<u64, u64>,
}
/// The one of the standard library may be another in the next version, and these are kept.
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

impl Ledger {
    /// How long tokens matter: a week, and two days in which the week before still tells what a per cent costs.
    pub const KEPT: i64 = 9 * DAY;

    pub fn load(text: &str) -> Ledger {
        serde_json::from_str(text).unwrap_or_default()
    }
    pub fn save(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
    /// How far a log has been read.
    pub fn place(&mut self, log: &str) -> &mut u64 {
        self.read.entry(hash(log)).or_default()
    }
    /// When a line was written.
    pub fn when(line: &str) -> Option<i64> {
        #[derive(Deserialize)]
        struct Written {
            timestamp: Value,
        }
        serde_json::from_str::<Written>(line).ok().and_then(|w| moment(&w.timestamp))
    }
    /// What the Claude app keeps about one of its conversations, in the folder of an account.
    pub fn belongs(&mut self, conversation: &str, account: &str) {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Conversation {
            cli_session_id: Option<String>,
            /// It gets another log when it goes on after a break.
            prior_cli_session_ids: Option<Vec<String>>,
        }
        let Ok(c) = serde_json::from_str::<Conversation>(conversation) else { return };
        self.owners.extend(c.cli_session_id.iter().chain(c.prior_cli_session_ids.iter().flatten()).map(|id| (hash(id), hash(account))));
    }
    /// What Claude Code keeps about itself: which account it is signed in with, and what that was told about its limits. Nothing else is
    /// taken from there.
    pub fn signed_in(&mut self, settings: &str, now: i64) {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Settings {
            oauth_account: Account,
            cached_usage_utilization: Option<Value>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Account {
            account_uuid: String,
            organization_uuid: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Limits {
            account_uuid: String,
            fetched_at_ms: f64,
            utilization: Value,
        }
        let Ok(s) = serde_json::from_str::<Settings>(settings) else { return };
        let account = hash(&s.oauth_account.organization_uuid);
        if self.signed.last().is_none_or(|l| l.1 != account) {
            // Nobody knows who it was before the first look.
            self.signed.push((if self.signed.is_empty() { 0 } else { now }, account));
        }
        let limits = s.cached_usage_utilization.and_then(|l| serde_json::from_value::<Limits>(l).ok());
        let Some(l) = limits.filter(|l| l.account_uuid == s.oauth_account.account_uuid) else { return };
        let told = [("five_hour", SESSION), ("seven_day", WEEK)].into_iter().filter_map(|(k, length)| {
            let w = l.utilization.get(k)?;
            // It is a moment before the full minute.
            let resets_at = w.get("resets_at").and_then(moment).map_or(0, |t| (t + 30) / MINUTE * MINUTE);
            Some((length, Mark { at: secs(l.fetched_at_ms / 1000.0), used: num(w, &["utilization"])? as f32, resets_at }))
        });
        self.told.insert(account, told.collect());
    }
    /// All that belongs to an account, or whatever there is if nobody knows which one is meant.
    fn of(&self, account: Option<u64>) -> Tokens {
        let mut all = Tokens::default();
        for t in self.talks.values() {
            // In a terminal it was whoever was signed in at that time.
            let owner = |at: i64| t.owner.or_else(|| self.signed.iter().rev().find(|s| s.0 <= at).map(|s| s.1));
            let ours = |at: i64| account.is_none() || owner(at).is_none_or(|o| Some(o) == account);
            for (minute, cost) in t.spent.iter().filter(|m| ours(m.0 * MINUTE)) {
                *all.spent.entry(*minute).or_default() += cost;
            }
            all.session.extend(t.session.iter().filter(|m| ours(m.at)));
            all.week.extend(t.week.iter().filter(|m| ours(m.at)));
        }
        all
    }
    /// Forgets the logs that are gone, and what is older than `since`.
    pub fn tidy<'a>(&mut self, logs: impl Iterator<Item = &'a str>, since: i64) {
        let there: HashSet<u64> = logs.map(hash).collect();
        self.read.retain(|log, _| there.contains(log));
        self.seen.retain(|_, a| a.1 >= since / MINUTE);
        self.talks.retain(|id, t| {
            t.owner = self.owners.get(id).copied().or(t.owner);
            t.spent = t.spent.split_off(&(since / MINUTE));
            t.session.retain(|m| m.at >= since);
            t.week.retain(|m| m.at >= since);
            !(t.spent.is_empty() && t.session.is_empty() && t.week.is_empty())
        });
        while self.signed.get(1).is_some_and(|s| s.0 < since) {
            self.signed.remove(0);
        }
    }
    /// The next line of a log.
    pub fn read(&mut self, line: &str, since: i64) {
        // Most lines are something else, and some of those have megabytes.
        if !line.contains(r#""type":"assistant""#) {
            return;
        }
        let Ok(l) = serde_json::from_str::<Line>(line) else { return };
        let Some(at) = moment(&l.timestamp).filter(|t| l.kind == "assistant" && *t >= since) else { return };
        let talk = hash(&l.session_id.unwrap_or_default());
        if let Some(q) = &l.quota_limits {
            self.refused(talk, q, at);
        }
        let Some(m) = l.message else { return };
        // What Claude Code says itself has no id. Nor could it be told whether an answer without one was counted already.
        let (Some(id), Some(usage)) = (m.id.or(l.request_id), &m.usage) else { return };
        let model = m.model.unwrap_or_default();
        if model == "<synthetic>" {
            return;
        }
        // An answer is written down piece by piece, each time with what it has cost so far, and once more when its conversation goes on in
        // another log. So it counts once, for the most that was said.
        let cost = cost(&model, usage);
        let (talk, minute, counted) = self.seen.entry(hash(&id)).or_insert((talk, at / MINUTE, 0));
        if cost > *counted {
            *self.talks.entry(*talk).or_default().spent.entry(*minute).or_default() += cost - *counted;
            *counted = cost;
        }
    }
    /// Claude Code was told to wait. That is a reading like any other, and an exact one.
    fn refused(&mut self, talk: u64, q: &Value, at: i64) {
        let text = |k: &str| q.get(k).and_then(Value::as_str);
        let resets_at = q.get("resetsAt").and_then(moment).unwrap_or(0);
        if text("status") != Some("rejected") || resets_at <= at {
            return;
        }
        let marks = match text("rateLimitType") {
            Some("five_hour") => &mut self.talks.entry(talk).or_default().session,
            Some("seven_day") => &mut self.talks.entry(talk).or_default().week,
            _ => return,
        };
        // It gets the same answer to every question until then.
        if marks.iter().all(|m| m.resets_at != resets_at) {
            marks.push(Mark { at, used: 100.0, resets_at });
        }
    }
}

/// All that was told about an account, in the order of time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    session: Vec<Mark>,
    week: Vec<Mark>,
    /// Whose limits these are, by the hash of the id.
    account: Option<u64>,
}
impl Told {
    /// `history` is what the Claude app keeps, and `plans` is what others have said about the same account.
    pub fn new<'a>(history: &str, plans: impl Iterator<Item = &'a Plan>) -> Told {
        let v: Value = serde_json::from_str(history).unwrap_or_default();
        let sample = |s: &'_ Value| Some((secs(num(s, &["t"])? / 1000.0), s.get("org").cloned(), s.get("u")?.clone()));
        let mut samples: Vec<_> = v.get("samples").and_then(Value::as_array).into_iter().flatten().filter_map(sample).collect();
        samples.sort_by_key(|s| s.0);
        // The app writes down what it hears about whoever is signed in. The last one is the one that is shown.
        let account = samples.last().and_then(|s| s.1.clone());
        let mut t = Told { account: account.as_ref().and_then(Value::as_str).map(hash), ..Default::default() };
        for (at, _, u) in samples.iter().filter(|s| s.1 == account) {
            for (k, length) in [("fh", SESSION), ("sd", WEEK)] {
                if let Some(used) = num(u, &[k]) {
                    t.add(length, Mark { at: *at, used: used as f32, resets_at: 0 });
                }
            }
        }
        for p in plans {
            for w in p.windows.iter().filter(|w| w.label.is_empty()) {
                t.add(w.length, Mark { at: p.seen, used: w.used, resets_at: w.resets_at });
            }
        }
        t
    }
    fn add(&mut self, length: i64, m: Mark) {
        let marks = match length {
            SESSION => &mut self.session,
            WEEK => &mut self.week,
            _ => return,
        };
        let i = marks.partition_point(|x| x.at < m.at);
        // What is told about the same moment is the same reading.
        if marks.get(i).is_none_or(|x| x.at != m.at) {
            marks.insert(i, Mark { used: m.used.clamp(0.0, 100.0), ..m });
        }
    }
}

/// Brings an account up to date with what was spent since somebody last told about it. What cannot be known stays as it was told.
pub fn estimate(p: &mut Plan, mut told: Told, tokens: &Ledger, now: i64) {
    let since = now - Ledger::KEPT;
    // When the week starts over does not change, so that is good to know from however long ago.
    let asked = told.account.and_then(|a| tokens.told.get(&a)).into_iter().flatten().filter(|t| t.0 == WEEK || t.1.at >= since);
    asked.for_each(|(length, m)| told.add(*length, *m));
    let tokens = &tokens.of(told.account);
    tokens.session.iter().for_each(|m| told.add(SESSION, *m));
    tokens.week.iter().for_each(|m| told.add(WEEK, *m));
    for marks in [&mut told.session, &mut told.week] {
        marks.retain(|m| m.at <= now);
    }
    for w in p.windows.iter_mut().filter(|w| w.label.is_empty()) {
        match w.length {
            SESSION => session(w, &told.session, tokens, since, now),
            WEEK => week(w, &told.week, tokens, since, now),
            _ => {}
        }
    }
}

/// What a per cent costs, by how far a limit went up from `begin` to the last of these. With less than `least` the rounding would tell more
/// than the tokens. A limit that is used up may have been so for long.
fn price(tokens: &Tokens, begin: Mark, marks: &[Mark], least: f32) -> Option<f64> {
    let last = marks.iter().rev().find(|m| m.used < 100.0)?;
    let up = last.used - begin.used;
    (up >= least).then(|| tokens.spent(begin.at, last.at) as f64 / up as f64).filter(|p| *p > 0.0)
}
/// Sets a limit to what was told last, if that was in this stretch of it, and what was spent since. `ends` is when it starts over and
/// whether that was told.
fn settle(w: &mut Window, last: Option<&Mark>, spent: u64, price: Option<f64>, ends: Option<(i64, bool)>, now: i64) {
    let more = if spent == 0 { Some(0.0) } else { price.map(|p| (spent as f64 / p).round().min(100.0) as f32) };
    (w.used, w.guessed) = match (last, more) {
        (Some(m), Some(more)) if more >= 1.0 => ((m.used + more).min(100.0), Some(more)),
        (Some(m), _) => (m.used, None),
        (None, Some(more)) => (more, Some(more)),
        // It has started over, but how much was used since is anybody's guess.
        (None, None) => return,
    };
    if w.resets_at <= now {
        (w.resets_at, w.resets_guessed) = ends.map_or((0, false), |(at, told)| (at, !told));
    }
}

/// A stretch of five hours with a limit of its own.
#[derive(Debug, PartialEq)]
struct Span {
    from: i64,
    to: i64,
    /// Whether that was told, and otherwise whether it is at least known when it began.
    told: bool,
    known: bool,
}
/// The sessions one after the other, by when something was asked and by what was told.
fn sessions(asked: impl Iterator<Item = i64>, marks: &[Mark]) -> Vec<Span> {
    let mut asked: Vec<(i64, bool)> = asked.map(|t| (t, true)).collect();
    let mut fell = vec![];
    for (i, m) in marks.iter().enumerate() {
        let before = i.checked_sub(1).map(|i| marks[i]);
        let after = before.map_or(m.at - SESSION, |b| b.at);
        if before.is_some_and(|b| b.used - m.used >= FELL) {
            fell.push((after, m.at));
        }
        // More was used, but not here: in a chat, or on another computer. All that is known is when it showed.
        let here = |asked: &[(i64, bool)]| asked[asked.partition_point(|a| a.0 <= after - MINUTE)..].first().is_some_and(|a| a.0 <= m.at);
        if m.used > 0.0 && before.is_none_or(|b| b.used != m.used) && !here(&asked) {
            asked.insert(asked.partition_point(|a| a.0 <= m.at), (m.at, m.at - after <= 20 * MINUTE));
        }
    }
    let mut all: Vec<Span> = vec![];
    for (t, known) in asked {
        let last = all.last_mut();
        // What was told last counts if a limit has started over before its time.
        let told = marks.iter().rev().map(|m| m.resets_at).find(|end| (end - SESSION..*end).contains(&t));
        if let Some(to) = told {
            match last {
                Some(l) if l.told && l.to == to => continue,
                Some(l) => l.to = l.to.min(to - SESSION).max(l.from),
                None => {}
            }
            all.push(Span { from: to - SESSION, to, told: true, known: true });
        } else if last.is_none_or(|l| t >= l.to) {
            let from = t - t.rem_euclid(10 * MINUTE);
            let early = fell.iter().find(|f| f.0 >= from && f.1 < from + SESSION);
            all.push(Span { from, to: early.map_or(from + SESSION, |f| full(f.0, f.1)), told: false, known });
        }
    }
    all
}
/// The last full hour between two moments, or else the last full ten minutes: that is when limits start over.
fn full(after: i64, until: i64) -> i64 {
    [60 * MINUTE, 10 * MINUTE].into_iter().map(|step| until - until.rem_euclid(step)).find(|t| *t > after).unwrap_or(until)
}
fn session(w: &mut Window, marks: &[Mark], tokens: &Tokens, since: i64, now: i64) {
    let asked = tokens.spent.range(since.div_euclid(MINUTE)..=now.div_euclid(MINUTE)).map(|m| m.0 * MINUTE);
    let all = sessions(asked, marks);
    let Some(s) = all.last() else { return };
    if s.to <= now {
        // It is over, and nothing was asked since.
        if w.resets_at <= now && marks.last().is_some_and(|m| m.at < s.to) {
            (w.used, w.guessed, w.resets_at) = (0.0, Some(0.0), 0);
        }
        return;
    }
    let of = |s: &Span| {
        let within = |t: i64| marks.partition_point(|m| m.at < t);
        price(tokens, Mark { at: s.from - MINUTE, used: 0.0, resets_at: 0 }, &marks[within(s.from)..within(s.to)], 15.0)
    };
    // The middle one of the last three. A single one could have been spent in chats for the most part, of which no log knows, and with more it
    // would take longer to notice that limits were raised or lowered.
    let mut prices: Vec<f64> = all.iter().rev().filter_map(of).take(3).collect();
    prices.sort_by(f64::total_cmp);
    let price = prices.get(prices.len() / 2).copied().filter(|_| prices.len() > 1);
    let last = marks.last().filter(|m| m.at >= s.from);
    let spent = tokens.spent(last.map_or(s.from - MINUTE, |m| m.at), now);
    settle(w, last, spent, price, s.known.then_some((s.to, s.told)), now);
}

/// When a week began, as far as it shows, and whether that was told.
fn week_start(marks: &[Mark]) -> Option<(i64, bool)> {
    let mut start: Option<(i64, bool)> = None;
    for (i, m) in marks.iter().enumerate() {
        if m.resets_at > 0 {
            start = Some((m.resets_at - WEEK, true));
        } else if let Some(b) = i.checked_sub(1).map(|i| marks[i]).filter(|b| b.used - m.used >= FELL) {
            // A moment that is known already and lies between the two is better than what they say. If they are far apart they say nothing.
            let same = start.filter(|s| m.at - (m.at - s.0).rem_euclid(WEEK) > b.at);
            start = same.or_else(|| (m.at - b.at <= 3 * 60 * MINUTE).then(|| (full(b.at, m.at), false)));
        }
    }
    start
}
fn week(w: &mut Window, marks: &[Mark], tokens: &Tokens, since: i64, now: i64) {
    let start = week_start(marks);
    // Counted from the one that is known.
    let number = |t: i64| start.map_or(0, |s| (t - s.0).div_euclid(WEEK));
    let begins = |number: i64| start.map(|s| s.0 + number * WEEK);
    let weeks: Vec<&[Mark]> = marks.chunk_by(|a, b| a.used - b.used < FELL && number(a.at) == number(b.at)).collect();
    let of = |marks: &&[Mark]| {
        let first = begins(number(marks[0].at)).map(|at| Mark { at: at - MINUTE, used: 0.0, resets_at: 0 });
        let begin = first.filter(|m| m.at >= since).or_else(|| marks.iter().find(|m| m.at >= since).copied())?;
        price(tokens, begin, marks, 5.0)
    };
    let price = weeks.iter().rev().take(2).find_map(of);
    let last = marks.last().filter(|m| number(m.at) == number(now) && m.at > now - WEEK);
    let begin = begins(number(now));
    // Without either there is nothing to count from.
    let Some(from) = last.map(|m| m.at).or(begin.map(|t| t - MINUTE)) else { return };
    let ends = begin.map(|t| (t + WEEK, number(now) == 0 && start.is_some_and(|s| s.1)));
    settle(w, last, tokens.spent(from.max(since), now), price, ends, now);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Some full hour.
    const T: i64 = 495_080 * 3600;
    const HOUR: i64 = 3600;

    fn iso(at: i64) -> String {
        let s = at.rem_euclid(DAY);
        format!("{}T{:02}:{:02}:{:02}.123Z", crate::date::Date::of(at).key(), s / 3600, s / 60 % 60, s % 60)
    }
    /// An answer of so many tokens, the way Claude Code writes it down.
    fn answer(id: &str, at: i64, tokens: i64) -> String {
        format!(
            r#"{{"parentUuid":null,"isSidechain":false,"message":{{"model":"claude-opus-5-6","id":"{id}","content":[{{"type":"text","text":"\"usage\":{{\"output_tokens\":7}}"}}],"usage":{{"input_tokens":0,"output_tokens":{tokens}}}}},"type":"assistant","timestamp":"{}"}}"#,
            iso(at)
        )
    }
    fn ledger(answers: &[(i64, i64)]) -> Ledger {
        let mut l = Ledger::default();
        answers.iter().enumerate().for_each(|(i, (at, tokens))| l.read(&answer(&i.to_string(), *at, *tokens), 0));
        l
    }
    /// What the Claude app keeps: the moment, the session and the week.
    fn history(samples: &[(i64, i64, i64)]) -> String {
        let all: Vec<_> = samples.iter().map(|(at, fh, sd)| format!(r#"{{"t":{},"org":"a","u":{{"fh":{fh},"sd":{sd}}}}}"#, at * 1000)).collect();
        format!(r#"{{"version":2,"samples":[{}]}}"#, all.join(","))
    }
    /// The session and the week by now.
    fn now(history: &str, l: &Ledger, now: i64) -> [Window; 2] {
        with(history, &[], l, now)
    }
    fn with(history: &str, others: &[Plan], l: &Ledger, now: i64) -> [Window; 2] {
        let all: Vec<Plan> = super::super::claude_app(history, now).into_iter().chain(others.iter().cloned()).collect();
        let mut p = super::super::merge(all.clone()).remove(0);
        estimate(&mut p, Told::new(history, all.iter()), l, now);
        p.windows.try_into().unwrap()
    }
    fn is(w: &Window) -> (f32, Option<f32>) {
        (w.used, w.guessed)
    }
    /// Two sessions in which a per cent cost ten tokens, and one of the week forty. The third began at `T`.
    const BEFORE: [(i64, i64); 2] = [(T - 20 * HOUR, 400), (T - 10 * HOUR, 200)];
    const TOLD: [(i64, i64, i64); 3] = [(T - 19 * HOUR, 40, 10), (T - 9 * HOUR, 20, 15), (T + HOUR, 30, 23)];
    fn usual(then: &[(i64, i64)]) -> Ledger {
        ledger(&[&BEFORE[..], &[(T + 60, 300)], then].concat())
    }

    #[test]
    fn every_kind_of_token_has_its_price() {
        let of = |model: &str, usage: &str| cost(model, &serde_json::from_str(usage).unwrap());
        let all = r#"{"input_tokens":10,"cache_creation_input_tokens":140,"cache_read_input_tokens":1000,"output_tokens":20,"cache_creation":{"ephemeral_5m_input_tokens":40,"ephemeral_1h_input_tokens":100}}"#;
        // 10 + 1.25 · 40 + 2 · 100 + 0.05 · 1000 + 5 · 20
        assert_eq!((of("claude-opus-5-6", all), of("claude-sonnet-5-6", all)), (410 * 4000, 410 * 2000));
        assert_eq!(of("claude-opus-5", r#"{"cache_read_input_tokens":1000}"#), 100 * 5000, "older ones ask more for the cache");
        assert_eq!(of("something-new", r#"{"input_tokens":1}"#), 5000);
        assert_eq!(of("claude-opus-5-6", r#"{"cache_creation_input_tokens":100}"#), 125 * 4000, "without a word about how long");
        for odd in ["{}", "[]", "null", r#"{"input_tokens":-5,"output_tokens":null,"cache_creation":7}"#, r#"{"input_tokens":{}}"#] {
            assert_eq!(of("claude-opus-5-6", odd), 0, "{odd}");
        }
    }
    #[test]
    fn an_answer_counts_once() {
        let mut l = Ledger::default();
        let mut spent = |lines: &[String]| {
            lines.iter().for_each(|t| l.read(t, 0));
            l.of(None).spent(0, T + DAY) / 20_000
        };
        assert_eq!(spent(&[answer("a", T, 3), answer("a", T, 3)]), 3, "it is written down again for each part");
        assert_eq!(spent(&[answer("a", T + 90, 50)]), 50, "and may have grown until then");
        assert_eq!(spent(&[answer("a", T + 200, 20), answer("b", T, 1)]), 51, "a copy in another log");
        assert_eq!(l.of(None).spent.len(), 1, "all of it belongs to the minute it began");
    }
    #[test]
    fn whatever_is_no_answer_is_left_out() {
        let fine = answer("a", T, 5);
        let mut l = Ledger::default();
        for t in [
            "",
            "nope \"type\":\"assistant\"",
            &fine[..fine.len() - 9],
            &fine.replace("assistant", "user"),
            &fine.replace("claude-opus-5-6", "<synthetic>"),
            &fine.replace(r#""id":"a","#, ""),
            &fine.replace("\"usage\":{\"input", "\"used\":{\"input"),
            &fine.replace(&iso(T), "soon"),
            &answer("old", T - 1, 5),
            r#"{"type":"assistant","message":"text","timestamp":1}"#,
        ] {
            l.read(t, T);
        }
        assert_eq!(l, Ledger::default());
        l.read(&fine.replace(r#""id":"a","#, "").replace(r#""type":"assistant""#, r#""requestId":"r","type":"assistant""#), T);
        assert_eq!(l.of(None).spent(0, T), 100_000);
        assert!(!l.save().contains("claude") && !l.save().contains("text"), "only numbers are kept: {}", l.save());
    }
    #[test]
    fn it_can_be_put_away_and_goes_on() {
        let mut l = usual(&[]);
        *l.place("a.jsonl") = 70;
        *l.place("gone.jsonl") = 80;
        l = Ledger::load(&l.save());
        assert_eq!((l.of(None).spent(0, T + HOUR) / 20_000, *l.place("a.jsonl")), (900, 70));
        l.read(&answer("0", BEFORE[0].0, 400), 0);
        assert_eq!(l.of(None).spent(0, T + HOUR) / 20_000, 900, "still knows what it has counted");
        l.tidy(["a.jsonl"].into_iter(), T - 12 * HOUR);
        assert_eq!((l.of(None).spent(0, T + HOUR) / 20_000, l.seen.len(), *l.place("a.jsonl"), *l.place("gone.jsonl")), (500, 2, 70, 0));
        assert_eq!((Ledger::load(""), Ledger::load("{\"talks\":7}")), (Ledger::default(), Ledger::default()));
    }

    #[test]
    fn adds_what_was_spent_since() {
        let h = history(&TOLD);
        let [s, w] = now(&h, &usual(&[]), T + 2 * HOUR);
        assert_eq!((is(&s), is(&w)), ((30.0, None), (23.0, None)), "nothing was asked, so it is as it was told");
        // That is what the last three sessions say about a per cent, and the week.
        let [s, w] = now(&h, &usual(&[(T + 2 * HOUR, 100)]), T + 2 * HOUR);
        assert_eq!(is(&s), (40.0, Some(10.0)));
        assert_eq!(is(&w), (26.0, Some(3.0)));
        assert_eq!((s.resets_at, s.resets_guessed), (T + SESSION, true), "since the first question");
        let [s, _] = now(&h, &usual(&[(T + 2 * HOUR, 4)]), T + 2 * HOUR);
        assert_eq!(is(&s), (30.0, None), "less than would show");
        let [s, _] = now(&h, &usual(&[(T + 2 * HOUR, 5000)]), T + 2 * HOUR);
        assert_eq!(s.used, 100.0, "there is no more than all");
    }
    #[test]
    fn a_new_reading_corrects_it() {
        let l = usual(&[(T + 2 * HOUR, 100), (T + 4 * HOUR, 50)]);
        let later = history(&[&TOLD[..], &[(T + 3 * HOUR, 37, 25)]].concat());
        assert_eq!(is(&now(&later, &l, T + 3 * HOUR)[0]), (37.0, None));
        assert_eq!(is(&now(&later, &l, T + 4 * HOUR)[0]), (42.0, Some(5.0)));
    }
    #[test]
    fn says_nothing_without_enough_to_go_by() {
        let told = |t: &[(i64, i64, i64)], l: &Ledger| now(&history(t), l, T + 2 * HOUR).map(|w| is(&w));
        let l = usual(&[(T + 2 * HOUR, 100)]);
        assert_eq!(told(&TOLD, &Ledger::default()), [(30.0, None), (23.0, None)], "no logs");
        assert_eq!(told(&TOLD[2..], &l), [(30.0, None), (23.0, None)], "a single session says too little");
        let few = [(T - 19 * HOUR, 4, 1), (T - 9 * HOUR, 2, 2), (T + HOUR, 3, 3)];
        assert_eq!(told(&few, &l), [(3.0, None), (3.0, None)], "per cents are whole numbers");
        let mut p = Plan::default();
        estimate(&mut p, Told::default(), &l, T);
        assert_eq!(p, Plan::default());
    }
    #[test]
    fn a_plan_can_have_only_a_week() {
        // Some have no limit on five hours, and then nobody says a word about it.
        let h = TOLD.iter().fold(history(&TOLD), |h, t| h.replacen(&format!(r#""fh":{},"#, t.1), "", 1));
        let mut p = super::super::claude_app(&h, T + 2 * HOUR).unwrap();
        estimate(&mut p, Told::new(&h, [].iter()), &usual(&[(T + 2 * HOUR, 100)]), T + 2 * HOUR);
        assert_eq!(p.windows.iter().map(|w| (w.length, is(w))).collect::<Vec<_>>(), [(WEEK, (26.0, Some(3.0)))]);
    }
    #[test]
    fn a_per_cent_can_change_its_price() {
        // Three sessions at ten tokens, and two since limits were doubled.
        let l = ledger(&[(T - 30 * HOUR, 300), (T - 20 * HOUR, 400), (T - 10 * HOUR, 200), (T, 400), (T + 10 * HOUR, 400), (T + 12 * HOUR, 100)]);
        let h = history(&[(T - 29 * HOUR, 30, 1), (T - 19 * HOUR, 40, 2), (T - 9 * HOUR, 20, 3), (T + HOUR, 20, 4), (T + 11 * HOUR, 20, 5)]);
        assert_eq!(is(&now(&h, &l, T + 12 * HOUR)[0]), (25.0, Some(5.0)));
    }
    #[test]
    fn limits_on_something_else_are_left_alone() {
        let model = Window { label: "Opus".into(), used: 7.0, length: WEEK, ..Default::default() };
        let month = Window { used: 8.0, length: 30 * DAY, ..Default::default() };
        let mut p = Plan { windows: vec![model, month], ..Default::default() };
        let was = p.clone();
        estimate(&mut p, Told::new(&history(&TOLD), [].iter()), &usual(&[(T + 2 * HOUR, 100)]), T + 2 * HOUR);
        assert_eq!(p, was);
    }

    #[test]
    fn a_session_begins_with_the_first_question() {
        let of = |asked: &[i64], marks: &[Mark]| sessions(asked.iter().map(|m| m * MINUTE), marks).iter().map(|s| (s.from / MINUTE, s.to / MINUTE, s.told, s.known)).collect::<Vec<_>>();
        let mark = |at: i64, used, resets: i64| Mark { at: at * MINUTE, used, resets_at: resets * MINUTE };
        assert_eq!(of(&[104, 250, 399, 405], &[]), [(100, 400, false, true), (400, 700, false, true)]);
        assert_eq!(of(&[], &[]), []);
        assert_eq!(of(&[100, 250, 352], &[mark(330, 60.0, 0), mark(345, 0.0, 0)]), [(100, 340, false, true), (350, 650, false, true)], "it started over early");
        assert_eq!(of(&[100, 250], &[mark(250, 90.0, 390)]), [(90, 390, true, true)], "somebody knew when it ends");
        assert_eq!(of(&[100, 420], &[mark(110, 5.0, 390)]), [(90, 390, true, true), (420, 720, false, true)]);
        // Used in a chat, of which no log knows.
        assert_eq!(of(&[], &[mark(700, 0.0, 0), mark(715, 8.0, 0)]), [(710, 1010, false, true)]);
        assert_eq!(of(&[], &[mark(100, 0.0, 0), mark(715, 8.0, 0)]), [(710, 1010, false, false)], "it may have been long before that");
    }
    #[test]
    fn a_session_that_is_over_starts_with_nothing() {
        let (h, l) = (history(&TOLD), usual(&[(T + 6 * HOUR, 100)]));
        let [s, _] = now(&h, &l, T + SESSION + 60);
        assert_eq!((is(&s), s.resets_at), ((0.0, Some(0.0)), 0));
        let [s, _] = now(&h, &l, T + 7 * HOUR);
        assert_eq!((is(&s), s.resets_at, s.resets_guessed), ((10.0, Some(10.0)), T + 11 * HOUR, true), "and the next one goes on from there");
    }
    #[test]
    fn what_was_told_about_the_reset_counts() {
        let line = |used: i64, resets: i64, seen| super::super::claude(&format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{used},"resets_at":{resets}}}}}}}"#), seen).unwrap();
        let (h, l) = (history(&TOLD), usual(&[(T + 2 * HOUR, 100)]));
        let [s, _] = with(&h, &[line(25, T + SESSION - 600, T + 1800)], &l, T + 2 * HOUR);
        assert_eq!((is(&s), s.resets_at, s.resets_guessed), ((40.0, Some(10.0)), T + SESSION - 600, false));
        // Claude Code may not be signed in any more. What it said yesterday does no harm.
        let [s, _] = with(&h, &[line(25, T - DAY + HOUR, T - DAY)], &l, T + 2 * HOUR);
        assert_eq!((s.resets_at, s.resets_guessed), (T + SESSION, true));
    }
    #[test]
    fn being_told_to_wait_is_a_reading() {
        let no = |kind: &str, at: i64, resets: i64| {
            format!(
                r#"{{"message":{{"model":"<synthetic>","id":"x","usage":{{"output_tokens":0}}}},"type":"assistant","timestamp":"{}","quotaLimits":{{"status":"rejected","rateLimitType":"{kind}","resetsAt":{resets}}}}}"#,
                iso(at)
            )
        };
        let mut l = usual(&[(T + 2 * HOUR, 100)]);
        for at in [T + 3 * HOUR, T + 3 * HOUR + 60] {
            l.read(&no("five_hour", at, T + SESSION), 0);
            l.read(&no("seven_day_opus", at, T + DAY), 0);
        }
        assert_eq!((l.of(None).session.len(), l.of(None).week.len()), (1, 0));
        let [s, w] = now(&history(&TOLD), &l, T + 4 * HOUR);
        assert_eq!((is(&s), s.resets_at, s.resets_guessed), ((100.0, None), T + SESSION, false));
        assert_eq!(is(&w), (26.0, Some(3.0)));
        l.read(&no("seven_day", T + 3 * HOUR, T + DAY), 0);
        let [_, w] = now(&history(&TOLD), &l, T + 4 * HOUR);
        assert_eq!((is(&w), w.resets_at, w.resets_guessed), ((100.0, None), T + DAY, false));
    }

    #[test]
    fn a_week_starts_over_where_it_fell() {
        let of = |marks: &[(i64, f32, i64)]| week_start(&marks.iter().map(|(at, used, resets_at)| Mark { at: *at, used: *used, resets_at: *resets_at }).collect::<Vec<_>>());
        assert_eq!(of(&[(T - 300, 70.0, 0), (T + 600, 0.0, 0)]), Some((T, false)));
        assert_eq!(of(&[(T + 300, 70.0, 0), (T + 1500, 1.0, 0)]), Some((T + 1200, false)));
        assert_eq!(of(&[(T, 70.0, 0), (T + 600, 69.0, 0)]), None, "that was rounding");
        assert_eq!(of(&[(T, 70.0, 0), (T + 9 * HOUR, 1.0, 0)]), None, "it could have been at any time in between");
        assert_eq!(of(&[(T - 3 * DAY, 50.0, T + 7), (T, 70.0, 0), (T + 9 * HOUR, 1.0, 0)]), Some((T + 7 - WEEK, true)), "unless somebody knew it");
    }
    #[test]
    fn a_new_week_goes_by_the_last_one() {
        // Forty tokens for a per cent until it started over at `T`, and since then it is not a per cent yet.
        let l = ledger(&[(T - 30 * HOUR, 800), (T - 20 * HOUR, 1200), (T + 2 * HOUR, 200)]);
        let h = history(&[(T - 40 * HOUR, 0, 20), (T - 300, 0, 50), (T + 600, 0, 0)]);
        let [_, w] = now(&h, &l, T + 3 * HOUR);
        assert_eq!((is(&w), w.resets_at, w.resets_guessed), ((5.0, Some(5.0)), T + WEEK, true));
        // A week later nobody has told anything more.
        let mut p = Plan { windows: vec![Window { used: 20.0, length: WEEK, ..Default::default() }], ..Default::default() };
        estimate(&mut p, Told::new(&h, [].iter()), &l, T + WEEK + HOUR);
        assert_eq!((is(&p.windows[0]), p.windows[0].resets_at), ((0.0, Some(0.0)), T + 2 * WEEK));
    }
    /// The same answer in a conversation of its own.
    fn within(talk: &str, answer: String) -> String {
        answer.replacen('{', &format!(r#"{{"sessionId":"{talk}","#), 1)
    }
    fn settings(account: &str, limits: &str) -> String {
        format!(r#"{{"numStartups":7,"oauthAccount":{{"accountUuid":"person","organizationUuid":"{account}","emailAddress":"me@example.com"}},"projects":{{}}{limits}}}"#)
    }
    #[test]
    fn tokens_of_another_account_do_not_count() {
        let mut l = usual(&[(T + 2 * HOUR, 100)]);
        l.read(&within("theirs", answer("x", T + 2 * HOUR, 200)), 0);
        l.read(&within("before a break", answer("y", T + 2 * HOUR, 200)), 0);
        l.read(&within("ours", answer("z", T + 2 * HOUR, 50)), 0);
        let used = |l: &Ledger| now(&history(&TOLD), l, T + 2 * HOUR)[0].used;
        assert_eq!(used(&l), 85.0, "as long as nobody says whose they are");
        l.belongs(r#"{"cliSessionId":"theirs","priorCliSessionIds":["before a break"],"title":"Secret"}"#, "b");
        l.belongs(r#"{"cliSessionId":"ours"}"#, "a");
        l.belongs("{", "a");
        l.tidy([].into_iter(), 0);
        assert_eq!(used(&l), 45.0);
        assert_eq!(used(&Ledger::load(&l.save())), 45.0, "also when the app has forgotten the conversation");
        assert!(!l.save().contains("ours") && !l.save().contains("Secret"));
    }
    #[test]
    fn in_a_terminal_it_is_whoever_was_signed_in() {
        let mut l = usual(&[(T + 2 * HOUR, 100), (T + 3 * HOUR, 70)]);
        let used = |l: &Ledger| now(&history(&TOLD), l, T + 4 * HOUR)[0].used;
        l.signed_in(&settings("a", ""), T);
        l.signed_in(&settings("a", ""), T + HOUR);
        assert_eq!((used(&l), l.signed.len()), (47.0, 1));
        l.signed_in(&settings("b", ""), T + 2 * HOUR + 1800);
        assert_eq!(used(&l), 40.0, "what came later was somebody else");
        for odd in ["", "{}", r#"{"oauthAccount":null}"#, r#"{"oauthAccount":{"accountUuid":7}}"#] {
            l.signed_in(odd, T + 3 * HOUR);
        }
        assert_eq!(l.signed.len(), 2);
        l.tidy([].into_iter(), T + 3 * HOUR);
        assert_eq!(l.signed.len(), 1, "who it was before does not matter any more");
        assert!(!l.save().contains("me@") && !l.save().contains("person"));
    }
    #[test]
    fn readings_of_another_account_do_not_count() {
        let h = history(&TOLD).replacen(r#""org":"a""#, r#""org":"b""#, 2);
        let t = Told::new(&h, [].iter());
        assert_eq!((t.account, t.session.len(), t.week.len()), (Some(hash("a")), 1, 1));
        assert_eq!(now(&h, &usual(&[(T + 2 * HOUR, 100)]), T + 2 * HOUR).map(|w| is(&w)), [(30.0, None), (23.0, None)]);
    }
    #[test]
    fn an_old_answer_still_tells_when_the_week_starts_over() {
        // Claude Code asked a month ago, and nobody has seen a week start over since.
        let asked = T - 30 * DAY;
        let limits = |who: &str| {
            let end = iso(asked + 5 * DAY - 1);
            format!(
                r#","cachedUsageUtilization":{{"fetchedAtMs":{},"accountUuid":"{who}","utilization":{{"five_hour":{{"utilization":80,"resets_at":"{end}"}},"seven_day":{{"utilization":51,"resets_at":"{end}"}},"seven_day_opus":null}}}}"#,
                asked * 1000
            )
        };
        let week = |who: &str| {
            let mut l = usual(&[(T + 2 * HOUR, 100)]);
            l.signed_in(&settings("a", &limits(who)), T);
            let [s, w] = now(&history(&TOLD), &l, T + 2 * HOUR);
            assert_eq!((is(&s), is(&w)), ((40.0, Some(10.0)), (26.0, Some(3.0))), "what it said about the use is long over");
            (w.resets_at, w.resets_guessed)
        };
        assert_eq!(week("person"), (T + 3 * DAY, true), "nobody said so of this week, though");
        assert_eq!(week("somebody else"), (0, false));
    }
    #[test]
    fn odd_histories_are_no_trouble() {
        let l = usual(&[(T + 2 * HOUR, 100)]);
        for h in ["", "[]", "{}", r#"{"samples":7}"#, r#"{"samples":[{"t":1,"u":{}},{"t":"x"},{"u":{"fh":1}}]}"#] {
            assert_eq!(Told::new(h, [].iter()), Told::default(), "{h}");
        }
        // From the future, by a clock that was wrong.
        let h = history(&[&TOLD[..], &[(T + DAY, 90, 90)]].concat());
        let mut p = super::super::claude_app(&history(&TOLD), T + 2 * HOUR).unwrap();
        estimate(&mut p, Told::new(&h, [].iter()), &l, T + 2 * HOUR);
        assert_eq!(p.windows[0].used, 40.0);
    }
}
