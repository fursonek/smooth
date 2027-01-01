//! Sources are read off the rendering thread. No session log, API response,
//! calendar address or status-line input is passed to the compositor.
use crate::{
    jobs::Found,
    notify::Note,
    state::{Stage, State, To, Toast},
    storage,
    util::*,
    views,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use smooth_core::{
    agents::{self, Agent, Row},
    config::Config,
    date::Date,
    feeds::{self, Town, Weather},
    ics::{self, Event},
    release,
    usage::{self, Plan},
};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub enum ResultSet {
    Weather(Option<Weather>),
    Towns(String, Vec<Town>),
    Calendar(Vec<Event>),
    Github(Vec<(Date, u8, u32)>),
    Limits(Vec<Plan>, Found, bool),
    Agents(Option<Vec<Agent>>),
    Update(Option<release::Release>),
    Games(Vec<(String, String)>),
}
fn http(url: &str) -> Option<String> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_control() || matches!(c, '"' | '\\')) {
        return None;
    }
    // Private feed URLs never appear on the command line or in diagnostics.
    let mut p = Command::new("curl")
        .args([
            "-q",
            "--silent",
            "--fail",
            "--globoff",
            "--location",
            "--max-redirs",
            "4",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "5",
            "--max-time",
            "18",
            "--max-filesize",
            "16777216",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    writeln!(p.stdin.take()?, "url = \"{url}\"").ok()?;
    let out = p.wait_with_output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
fn source(s: &str) -> Option<String> {
    if s.starts_with("https://") {
        http(s)
    } else {
        use std::os::unix::fs::OpenOptionsExt;
        // Open non-blocking so a FIFO path can never stall a worker thread.
        let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(s).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut buf = String::new();
        file.take(16 << 20).read_to_string(&mut buf).ok()?;
        Some(buf)
    }
}
fn calendars(sources: &[String]) -> Vec<Event> {
    let today = Date::of(local_now());
    let mut all = vec![];
    for address in sources {
        let hash = address.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let file = data_dir().join("calendars").join(format!("{hash:016x}.ics"));
        let text = match source(address).filter(|s| s.contains("BEGIN:VCALENDAR")) {
            Some(text) => {
                let _ = storage::atomic(&file, text.as_bytes());
                text
            }
            None => fs::read_to_string(&file).unwrap_or_default(),
        };
        all.extend(ics::events(&text, today.add(-60), today.add(370), &local));
    }
    all.sort_by_key(|e| e.start);
    all
}
fn age(p: &Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
fn children(d: &Path) -> Vec<PathBuf> {
    fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect()
}
fn t3() -> PathBuf {
    xdg("T3CODE_HOME", ".t3")
}
pub fn agent_url(thread: &str) -> Option<String> {
    let id = fs::read_to_string(t3().join("userdata/environment-id")).ok()?;
    let enc = smooth_core::search::encode;
    Some(format!("t3code://threads/{}/{}", enc(id.trim()), enc(thread)))
}
fn agents() -> Option<Vec<Agent>> {
    let db = Connection::open_with_flags(t3().join("userdata/statev2.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    db.busy_timeout(Duration::from_millis(200)).ok()?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;").ok()?;
    let mut q = db.prepare(include_str!("agents.sql")).ok()?;
    let rows = q
        .query_map([2], |r| {
            let col = |i: usize| r.get::<_, String>(i).unwrap_or_default();
            Ok(Row { id: col(0), title: col(1), project: col(2), parent: col(3), run: col(4), status: col(5), queued: r.get::<_, i64>(6)? != 0, request: col(7), background: col(8) })
        })
        .ok()?
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some(agents::agents(&rows, agents::Maker::T3))
}
fn codex(root: PathBuf, since: Option<i64>) -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(5);
    usage::newest_codex(&files, since, |f| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        Some(b)
    })
}
fn limits(cfg: &Config) -> ResultSet {
    let mut all = vec![];
    let mut found = Found::default();
    if cfg.ai.claude {
        let file = data_dir().join("claude.json");
        if let Ok(s) = fs::read_to_string(&file) {
            all.extend(usage::claude(&s, age(&file).unwrap_or(0)))
        }
        let app = xdg("XDG_CONFIG_HOME", ".config").join("Claude/plan-usage-history.json");
        found.claude = app.exists();
        if let Ok(s) = fs::read_to_string(app) {
            all.extend(usage::claude_app(&s, now()))
        }
    }
    if cfg.ai.codex {
        let dir = xdg("CODEX_HOME", ".codex");
        found.codex_since = age(&dir.join("auth.json"));
        all.extend(codex(dir.join("sessions"), found.codex_since));
    }
    let dir = t3().join("caches");
    if cfg.ai.t3 && dir.is_dir() {
        let mut v: Vec<_> = children(&dir).into_iter().filter(|f| f.extension().is_some_and(|e| e == "json")).filter_map(|f| usage::t3(&fs::read_to_string(f).ok()?)).collect();
        let newest = v.iter().map(|p| p.seen).max().unwrap_or(0);
        v.retain(|p| p.seen > newest.saturating_sub(86400));
        found.t3 = Some(v.len());
        all.extend(v);
    }
    for s in &cfg.ai.sources {
        let own = source(s).map(|v| usage::own(&v, s, age(Path::new(s)).unwrap_or_else(now))).unwrap_or_default();
        found.own.push(own.len());
        all.extend(own);
    }
    let mut all = usage::merge(all);
    all.sort_by_key(|p| {
        (
            match p.id.as_str() {
                "claude" => 0,
                "codex" => 1,
                _ => 2,
            },
            p.maker.clone(),
        )
    });
    ResultSet::Limits(all, found, claude_present())
}
fn status_file() -> PathBuf {
    xdg("CLAUDE_CONFIG_DIR", ".claude").join("settings.json")
}
fn claude_present() -> bool {
    fs::read_to_string(status_file())
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["statusLine"]["command"].as_str().map(|s| s.ends_with(" --claude-line")))
        .unwrap_or(false)
}
pub fn setup_claude(enable: bool) -> io::Result<()> {
    if !enable && !claude_present() {
        return Ok(());
    }
    let path = status_file();
    let mut cfg: Value = match fs::read(&path) {
        Ok(b) => serde_json::from_slice(&b)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e),
    };
    let m = cfg.as_object_mut().ok_or(io::ErrorKind::InvalidData)?;
    let backup = data_dir().join("previous-statusline.json");
    let path_str = env::current_exe()?.to_string_lossy().replace('\'', "'\"'\"'");
    let cmd = format!("'{path_str}' --claude-line");
    if enable {
        if claude_present() {
            return Ok(());
        }
        storage::atomic(&backup, &serde_json::to_vec(&m.get("statusLine"))?)?;
        m.insert("statusLine".into(), json!({"type":"command","command":cmd}));
    } else if m.get("statusLine").is_some_and(|s| s["command"] == cmd) {
        let prev: Value = serde_json::from_slice(&fs::read(&backup)?)?;
        if prev.is_null() {
            m.remove("statusLine");
        } else {
            m.insert("statusLine".into(), prev);
        }
    } else {
        return Ok(());
    }
    storage::atomic(&path, &serde_json::to_vec_pretty(&cfg)?)
}
pub fn claude_line() -> io::Result<()> {
    let mut text = String::new();
    io::stdin().take(2 << 20).read_to_string(&mut text)?;
    let parsed: Value = serde_json::from_str(&text)?;
    if usage::claude(&text, now()).is_some() {
        storage::atomic(&data_dir().join("claude.json"), &serde_json::to_vec(&json!({"rate_limits":parsed["rate_limits"]}))?)?;
    }
    let before: Value = serde_json::from_slice(&fs::read(data_dir().join("previous-statusline.json")).unwrap_or_default()).unwrap_or_default();
    if let Some(line) = before["command"].as_str() {
        let mut p = Command::new("/bin/sh").arg("-c").arg(line).stdin(Stdio::piped()).spawn()?;
        if let Some(mut input) = p.stdin.take() {
            input.write_all(text.as_bytes())?
        }
        p.wait()?;
    } else if let Some(plan) = usage::claude(&text, now()) {
        println!("Claude  {}", plan.windows.iter().map(|w| format!("{:.0}% left", 100. - w.used)).collect::<Vec<_>>().join(" · "));
    }
    Ok(())
}
fn games() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = vec![];
    for root in [
        home().join(".steam/steam"),
        xdg("XDG_DATA_HOME", ".local/share").join("Steam"),
        home().join(".var/app/com.valvesoftware.Steam/data/Steam"),
        home().join("snap/steam/common/.local/share/Steam"),
    ] {
        let file = root.join("steamapps/libraryfolders.vdf");
        let paths = fs::read_to_string(file).unwrap_or_default();
        for dir in std::iter::once(root).chain(feeds::vdf(&paths, "path").into_iter().map(PathBuf::from)) {
            for f in children(&dir.join("steamapps")).into_iter().filter(|p| p.extension().is_some_and(|s| s == "acf")) {
                let Ok(s) = fs::read_to_string(f) else { continue };
                let (Some(id), Some(title)) = (feeds::vdf(&s, "appid").into_iter().next(), feeds::vdf(&s, "name").into_iter().next()) else { continue };
                if id.parse::<u64>().is_ok() && !v.iter().any(|(i, _)| i == &id) {
                    v.push((id.to_owned(), title.to_owned()))
                }
            }
        }
    }
    v
}
pub fn fetch(task: &str, cfg: &Config, text: &str, lang: &str) -> ResultSet {
    match task{
        "weather"=>ResultSet::Weather(cfg.weather.town.as_ref().and_then(|t|{
            let url=format!("https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max,sunrise,sunset&timezone=auto&forecast_days=7",t.lat,t.lon);
            let mut weather = feeds::weather(&http(&url)?)?;
            if cfg.weather.air {
                let endpoint=format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.3}&longitude={:.3}&current=european_aqi,us_aqi",t.lat,t.lon);
                weather.air=http(&endpoint).and_then(|body|feeds::air(&body));
            }
            Some(weather)
        })),
        "towns"=>ResultSet::Towns(text.to_owned(),http(&format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language={}&name={}",lang.split('-').next().unwrap_or("en"),smooth_core::search::encode(text))).map(|s|feeds::towns(&s,text)).unwrap_or_default()),
        "calendar"=>ResultSet::Calendar(calendars(&cfg.feeds.calendars)),
        "github"=>{
            let name=&cfg.feeds.github;
            ResultSet::Github(if !name.is_empty()&&name.chars().all(|c|c.is_ascii_alphanumeric()||c=='-'){
                http(&format!("https://github.com/users/{name}/contributions")).map(|s|feeds::contributions(&s)).unwrap_or_default()
            }else{vec![]})
        }
        "limits"=>limits(cfg),
        "agents"=>ResultSet::Agents(agents()),
        "games"=>ResultSet::Games(games()),
        _=>ResultSet::Update(http(&format!("https://api.github.com/repos/{}/releases/latest",release::REPO)).and_then(|t|release::read(&t))),
    }
}
pub fn apply(st: &mut State, reply: ResultSet) {
    let quiet = st.cfg.alerts.do_not_disturb || st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none()) || !st.cfg.alerts.in_pill;
    let toast = |app: &str, title: String, body: String, to: To| Toast {
        note: Note { app: app.into(), title, body, at: now(), ..Default::default() },
        to,
        until: Instant::now() + Duration::from_secs(st.cfg.alerts.seconds as u64),
    };
    match reply {
        ResultSet::Weather(v) => {
            if v.is_some() || st.cfg.weather.town.is_none() {
                st.weather = v
            }
        }
        ResultSet::Towns(text, v) => {
            if st.draft(crate::state::Field::Town) == text {
                st.towns = v
            }
        }
        ResultSet::Calendar(v) => st.events = v,
        ResultSet::Github(v) => st.github = v,
        ResultSet::Limits(v, f, ready) => {
            st.accounts = v;
            st.found = f;
            st.claude_ready = ready
        }
        ResultSet::Agents(v) => {
            let before = std::mem::replace(&mut st.agents, v);
            if let (Some(old), Some(current)) = (before, &st.agents) {
                if let Some(a) = agents::news(&old, current).into_iter().filter(|a| a.phase.wanted(st.cfg.alerts.agents)).max_by_key(|a| a.phase.waits()) {
                    if !quiet && st.t3().is_none_or(|app| st.owner.get(&st.active) != Some(&app.id)) {
                        st.toast = Some(toast("T3 Code", a.title.clone(), format!("{} · {}", views::bar::doing(a.phase), a.project), To::Thread(a.id.clone())));
                    }
                }
            }
        }
        ResultSet::Update(v) => {
            st.update.stage = if v.is_some() { Stage::Rest } else { Stage::Failed("GitHub".into()) };
            if v.is_some() {
                st.update.release = v;
                st.update.looked = Some(local_now());
            }
            if let Some(r) = st.update.newer().filter(|_| !quiet) {
                st.toast = Some(toast("Smooth", smooth_core::i18n::tr("Update").into(), format!("{}.{}.{}", r.version.0, r.version.1, r.version.2), To::Update))
            }
        }
        ResultSet::Games(v) => {
            for (id, title) in v {
                let uri = format!("steam://rungameid/{id}");
                if !st.apps.iter().any(|a| a.id == uri || a.id == format!("steam-{id}.desktop") || a.name.eq_ignore_ascii_case(&title)) {
                    st.apps.push(crate::apps::App { name: title, id: uri, remove: smooth_core::removal::Remove::Steam(id), ..Default::default() })
                }
            }
        }
    }
}
