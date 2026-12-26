//! Read Studio's visible credit counter in an isolated Ego page. Never import browser credentials.
use crate::jobs::{Link, Msg};
use smooth_core::date::{clock, minutes, Date};
use smooth_core::i18n::tr;
use smooth_core::store;
use smooth_platform::util;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const INTERVAL: i64 = 3600;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    NoBrowser,
    Unavailable,
    NoBalance,
}

#[derive(Default)]
pub struct Studio {
    pub reading: Option<(u32, i64)>,
    pub busy: bool,
    pub error: Option<Failure>,
}

impl Studio {
    pub fn load(&mut self) {
        let now = util::now();
        self.reading = store::load::<Option<(u32, i64)>>(&crate::app::file("tripo-cn.json")).filter(|&(value, t)| value < 1_000_000_000 && (1..=now + 60).contains(&t));
    }

    pub fn finish(&mut self, result: Result<u32, Failure>, now: i64) {
        self.busy = false;
        self.error = result.err();
        if let Ok(value) = result {
            self.reading = Some((value, now));
        }
    }

    pub fn balance(&self) -> String {
        self.reading.map(|(n, _)| n.to_string()).unwrap_or_else(|| if self.busy { "…" } else { "—" }.into())
    }

    pub fn points(&self) -> String {
        tr("{} credits").replace("{}", &self.balance())
    }

    pub fn status(&self, local_now: i64) -> String {
        if self.busy {
            return tr("Refreshing…").into();
        }
        match self.error {
            Some(Failure::NoBrowser) => return tr("Ego browser not found").into(),
            Some(Failure::Unavailable) => return tr("Refresh failed. Try again.").into(),
            Some(Failure::NoBalance) => return tr("Check your Tripo login in Ego").into(),
            None => {}
        }
        let Some((_, at)) = self.reading else { return tr("Refresh to read Studio credits").into() };
        let local = util::to_local(at);
        let day = Date::of(local);
        let time = clock(minutes(local), true);
        let stamp = if day == Date::of(local_now) { time } else { format!("{}/{} {time}", day.m, day.d) };
        tr("Updated {}").replace("{}", &stamp)
    }

    pub fn stale(&self, now: i64) -> bool {
        self.error.is_some() || self.reading.is_some_and(|(_, t)| now - t > 2 * INTERVAL)
    }
}

fn browser() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("USERPROFILE")?).join(r".local\share\ego\active_version_dir\ego-browser.exe");
    (path.is_absolute() && path.is_file()).then_some(path)
}

fn run(program: &Path, script: &str, timeout: u64) -> Option<String> {
    let mut child = Command::new(program).args(["nodejs", "-e", script]).creation_flags(0x08000000).stdin(Stdio::null()).stderr(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if start.elapsed() < Duration::from_secs(timeout) => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    // Some Ego releases route console.log to stderr. Only accept the explicit numeric marker.
    let result = child.wait_with_output().ok()?;
    Some(format!("{}\n{}", String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr)))
}

fn parse(output: &str) -> Option<u32> {
    let mut rows = output.lines().filter_map(|line| line.strip_prefix("SMOOTH_STUDIO="));
    let value = rows.next()?;
    if rows.next().is_some() || value.len() > 9 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn query() -> Result<u32, Failure> {
    let program = browser().ok_or(Failure::NoBrowser)?;
    let init = format!("const space='Smooth Tripo {}-{}';\n", std::process::id(), util::now());
    let output = run(&program, &(init.clone() + include_str!("tripo.js")), 40);
    // Close this check's own space in a separate round. Never reclaim a tab the user took over.
    let close = r#"const own=(await listTaskSpaces()).find(s=>s.name===space);
        if(own?.ownership==='agent'){const task=await useTaskSpace(space);await task.finish({keep:[]});}"#;
    let _ = run(&program, &(init + close), 10);
    parse(&output.ok_or(Failure::Unavailable)?).ok_or(Failure::NoBalance)
}

pub fn refresh(link: &Link) {
    let link = link.clone();
    util::thread("tripo", move || link.send(Msg::Tripo(query())));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires a signed-in Tripo China session in Ego"]
    fn read_live_studio_balance() {
        let credits = query().expect("Read the China Studio credit counter");
        println!("Studio credits: {credits}");
    }
    #[test]
    fn accepts_only_one_explicit_integer() {
        assert_eq!(parse("news: 777\nSMOOTH_STUDIO=1810\n[18 pages]"), Some(1810));
        assert_eq!(parse("SMOOTH_STUDIO=0\n"), Some(0));
        for text in ["180", "SMOOTH_STUDIO=-1", "SMOOTH_STUDIO=1.3", "SMOOTH_STUDIO=1234567890", "SMOOTH_STUDIO=1\nSMOOTH_STUDIO=2"] {
            assert_eq!(parse(text), None);
        }
    }
    #[test]
    fn failed_checks_never_spend_or_restore_points() {
        let mut st = Studio::default();
        st.finish(Err(Failure::NoBalance), 10);
        assert_eq!(st.balance(), "—");
        st.finish(Ok(120), 15);
        st.finish(Err(Failure::Unavailable), 30);
        assert_eq!(st.reading, Some((120, 15)));
        assert!(st.stale(30));
        st.finish(Ok(0), 40);
        assert_eq!(st.balance(), "0");
        assert!(!st.stale(40));
    }
}
