//! Built-in native Rust Task Manager & Security Monitor panel.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::security::{can_trust, classify_process, dedup_network_alerts, process_risk, startup_risk, EvaluatedSocket, ProcGroup, ProcessFinding, Risk, Scope, StartupItem, StartupScope};
use smooth_core::stats::{By, Child};
use smooth_core::{rect, Rect};
use smooth_platform::stats::Process;

const W: f32 = 960.0;
const H: f32 = 640.0;
const PAD: f32 = 20.0;
const HEAD: f32 = 38.0;
const TABS: f32 = 36.0;
const CARDS: f32 = 84.0;
const NET_CARDS: f32 = 62.0;
const TOOLS: f32 = 36.0;
const COLS_H: f32 = 28.0;
const ROW: f32 = 44.0;
const CHILD_ROW: f32 = 36.0;

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if st.task_max {
        ((ctx.w - 16.0).max(600.0), (ctx.h - 24.0).max(400.0))
    } else {
        (W.min(ctx.w - 24.0), H.min(ctx.h - 48.0))
    }
}

fn windows_dir() -> &'static str {
    static WIN_DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    WIN_DIR.get_or_init(|| smooth_platform::util::explorer().trim_end_matches("explorer.exe").to_string())
}

fn group_key(p: &Process) -> String {
    p.exe.to_ascii_lowercase()
}

fn filtered_procs(st: &State) -> Vec<&Process> {
    let q = st.draft(Field::TaskFilter).trim().to_ascii_lowercase();
    let win_dir = windows_dir();
    let mut list: Vec<&Process> = st
        .top
        .iter()
        .filter(|p| {
            let grp = classify_process(&p.exe, p.window, win_dir);
            let cat_ok = match st.proc_filter {
                ProcFilter::All => true,
                ProcFilter::Apps => grp == ProcGroup::Apps,
                ProcFilter::Background => grp == ProcGroup::Background,
                ProcFilter::System => grp == ProcGroup::System,
            };
            if !cat_ok {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            let name = st.app_name(&p.exe).to_ascii_lowercase();
            let pid_hit = p.all.iter().any(|i| i.pid.to_string().contains(&q));
            let child_hit = p.children.iter().any(|ch| ch.exe.to_ascii_lowercase().contains(&q));
            name.contains(&q) || p.exe.to_ascii_lowercase().contains(&q) || pid_hit || child_hit
        })
        .collect();

    list.sort_by(|a, b| {
        let ord = match st.task_col {
            TaskCol::Name => st.app_name(&a.exe).to_ascii_lowercase().cmp(&st.app_name(&b.exe).to_ascii_lowercase()),
            TaskCol::Pid => a.all.first().map_or(0, |i| i.pid).cmp(&b.all.first().map_or(0, |i| i.pid)),
            TaskCol::Threads => a.threads.cmp(&b.threads),
            TaskCol::Cpu => a.cpu.total_cmp(&b.cpu),
            TaskCol::Memory => a.memory.cmp(&b.memory),
            TaskCol::Gpu => a.gpu.total_cmp(&b.gpu),
        };
        let ord = if st.task_asc { ord } else { ord.reverse() };
        ord.then_with(|| b.memory.cmp(&a.memory))
    });
    list
}

fn filtered_sockets(st: &State) -> Vec<&EvaluatedSocket> {
    let q = st.draft(Field::TaskFilter).trim().to_ascii_lowercase();
    st.sockets
        .iter()
        .filter(|s| {
            let f_ok = match st.net_filter {
                NetFilter::All => true,
                NetFilter::Listening => s.entry.listening,
                NetFilter::External => !s.entry.listening && s.scope == Scope::External,
                NetFilter::Alerts => s.risk >= Risk::Medium || s.suspicious_path || s.masquerading,
            };
            if !f_ok {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            let name = st.app_name(&s.entry.exe).to_ascii_lowercase();
            name.contains(&q)
                || s.entry.exe.to_ascii_lowercase().contains(&q)
                || s.entry.pid.to_string().contains(&q)
                || s.entry.local_port.to_string().contains(&q)
                || s.entry.remote_port.to_string().contains(&q)
                || s.entry.local_ip.to_ascii_lowercase().contains(&q)
                || s.entry.remote_ip.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

fn filtered_startup(st: &State) -> Vec<&StartupItem> {
    let q = st.draft(Field::TaskFilter).trim().to_ascii_lowercase();
    st.startup
        .iter()
        .filter(|item| {
            if q.is_empty() {
                return true;
            }
            item.name.to_ascii_lowercase().contains(&q) || item.path.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

fn proc_alerts(st: &State) -> &[ProcessFinding] {
    &st.proc_findings
}

fn net_alerts(st: &State) -> Vec<(&EvaluatedSocket, usize)> {
    dedup_network_alerts(&st.sockets)
}

fn alert_count(st: &State) -> usize {
    proc_alerts(st).len() + st.cmdlines.len() + net_alerts(st).len() + st.persistence.len() + st.posture.len()
}

fn spot_icon_button(ui: &mut Ui, r: Rect, glyph: char, label: &str, act: Act, vis: bool) {
    if vis {
        ui.p.icon(glyph, r, 15.0, ui.c.dim);
    }
    let s = ui.spot(r, label, r.h / 2.0, act);
    s.tip = Some(label.into());
}

fn spot_button(ui: &mut Ui, r: Rect, label: &str, kind: Kind, act: Act, vis: bool) {
    if vis {
        ui.button(r, None, label, kind, act);
    } else {
        ui.spot(r, label, (r.h / 2.0).min(14.0), act);
    }
}

fn draw_tag(ui: &mut Ui, r: &mut Rect, text: &str, col: smooth_core::color::Color) {
    let w = ui.p.measure(text, 9.5, 600) + 10.0;
    if r.w < w + 4.0 {
        return;
    }
    let pill = r.cut_right(w).center(w, 18.0);
    ui.p.fill(pill, 6.0, col.alpha(0.18));
    ui.center(text, pill, 9.5, 600, col);
    r.cut_right(4.0);
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);

    // Header (empty area is draggable via Grab::Sheet)
    let mut head = a.cut_top(HEAD);
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::CLOSE, tr("Close"), Act::Close);
    head.cut_right(4.0);
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), if st.task_max { g::RESTORE } else { g::FULLSCREEN }, if st.task_max { tr("Restore") } else { tr("Maximize") }, Act::TaskMaximize);
    head.cut_right(4.0);
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::TaskManager)));
    head.cut_right(4.0);
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::WINDOW, "taskmgr.exe", Act::Url(smooth_platform::util::system("taskmgr.exe")));
    head.cut_right(4.0);
    let pause_r = head.cut_right(32.0).center(28.0, 28.0);
    if st.task_paused {
        ui.p.fill(pause_r, 14.0, c.accent.alpha(0.22));
        ui.p.icon(g::PLAY, pause_r, 13.0, c.accent);
        ui.spot(pause_r, tr("Resume"), 14.0, Act::TaskPause);
    } else {
        ui.icon_button(pause_r, g::PAUSE, tr("Pause"), Act::TaskPause);
    }
    head.cut_right(8.0);
    let alerts = alert_count(st);
    if alerts > 0 {
        let label = format!("{} ({alerts})", tr("Alerts"));
        let aw = ui.p.measure(&label, 11.5, 600) + 20.0;
        let pill = head.cut_right(aw).center(aw, 24.0);
        ui.p.fill(pill, 12.0, c.bad.alpha(0.18));
        ui.p.stroke(pill, 12.0, 1.2, c.bad.alpha(0.75));
        ui.center(&label, pill, 11.5, 600, c.bad);
        ui.spot(pill, &label, 12.0, Act::TaskTab(TaskTab::Security));
        head.cut_right(8.0);
    }
    ui.p.icon(g::SPEED, head.cut_left(24.0).center(20.0, 20.0), 17.0, c.accent);
    head.cut_left(8.0);
    let tw = ui.p.measure(tr("Task Manager"), 17.5, 600) + 12.0;
    ui.text(tr("Task Manager"), head.cut_left(tw), 17.5, 600, c.text);
    let up = smooth_core::i18n::span(st.stats.uptime);
    let total_procs: usize = st.top.iter().map(|p| p.all.len().max(1)).sum();
    let up_text = format!("{} · {}", tr("Up for {}").replace("{}", &up), total_procs);
    ui.text(&up_text, head, 12.0, 400, c.faint);
    a.cut_top(8.0);

    // 5-tab navigation bar
    let nav = a.cut_top(TABS);
    let sec_lbl = if alerts > 0 { format!("{} ({alerts})", tr("Security")) } else { tr("Security").into() };
    ui.segments(
        nav,
        &[
            (tr("Processes").into(), st.task_tab == TaskTab::Processes, Act::TaskTab(TaskTab::Processes)),
            (tr("Network").into(), st.task_tab == TaskTab::Network, Act::TaskTab(TaskTab::Network)),
            (tr("Performance").into(), st.task_tab == TaskTab::Performance, Act::TaskTab(TaskTab::Performance)),
            (tr("Startup").into(), st.task_tab == TaskTab::Startup, Act::TaskTab(TaskTab::Startup)),
            (sec_lbl, st.task_tab == TaskTab::Security, Act::TaskTab(TaskTab::Security)),
        ],
    );
    a.cut_top(12.0);

    match st.task_tab {
        TaskTab::Processes => draw_processes_chrome(ui, a),
        TaskTab::Network => draw_network_chrome(ui, a),
        TaskTab::Performance => draw_perf_chrome(ui, a),
        TaskTab::Startup => draw_startup_chrome(ui, a),
        TaskTab::Security => draw_security_chrome(ui, a),
    }
}

fn col_header(ui: &mut Ui, r: Rect, label: &str, col: TaskCol, right_align: bool) {
    let (st, c) = (ui.st, ui.c);
    let active = st.task_col == col;
    let text = if active { format!("{label} {}", if st.task_asc { "▲" } else { "▼" }) } else { label.to_string() };
    let color = if active { c.accent } else { c.faint };
    if right_align {
        ui.right(&text, r, 11.5, 600, color);
    } else {
        ui.text(&text, r, 11.5, 600, color);
    }
    ui.spot(r, label, 6.0, Act::TaskCol(col));
}

fn draw_processes_chrome(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let cards = a.cut_top(CARDS).columns(3, 10.0);
    let cpu = st.stats.cpu.clamp(0.0, 1.0);
    let mem = if st.stats.mem_total > 0 { (st.stats.mem_used as f32 / st.stats.mem_total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let gpu = st.stats.gpus.first().map_or(0.0, |g| g.load.clamp(0.0, 1.0));
    let has_gpu = !st.stats.gpus.is_empty();

    metric_card(ui, cards[0], tr("Processor"), &super::bar::percent(cpu), "", cpu, By::Cpu, st.task_col == TaskCol::Cpu, Some(&st.cpu));
    let mem_sub = format!("{} / {}", bytes(st.stats.mem_used), bytes(st.stats.mem_total));
    metric_card(ui, cards[1], tr("Memory"), &super::bar::percent(mem), &mem_sub, mem, By::Memory, st.task_col == TaskCol::Memory, None);
    if has_gpu {
        let g0 = &st.stats.gpus[0];
        let gsub = if g0.total > 0 { format!("{} / {}", bytes(g0.used), bytes(g0.total)) } else { String::new() };
        metric_card(ui, cards[2], tr("Graphics"), &super::bar::percent(gpu), &gsub, gpu, By::Gpu, st.task_col == TaskCol::Gpu, Some(st.gpu.of(g0.id)));
    } else {
        let down = super::bar::speed(&st.cfg.bar, st.stats.down);
        let up_s = super::bar::speed(&st.cfg.bar, st.stats.up);
        ui.card(cards[2]);
        let mut r = cards[2].inset(14.0, 10.0);
        ui.text(tr("Network"), r.cut_top(18.0), 12.0, 600, c.dim);
        ui.text(&format!("↓ {down}"), r.cut_top(24.0), 15.0, 600, c.text);
        ui.text(&format!("↑ {up_s}"), r.cut_top(18.0), 12.0, 400, c.faint);
    }
    a.cut_top(10.0);

    // Search + Category + Sort
    let mut tools = a.cut_top(TOOLS);
    let cat_r = tools.cut_right(300.0);
    tools.cut_right(10.0);
    ui.field(tools, Field::TaskFilter, tr("Filter processes"), Some(g::SEARCH), 13.0);
    ui.segments(
        cat_r,
        &[
            (tr("All").into(), st.proc_filter == ProcFilter::All, Act::ProcFilter(ProcFilter::All)),
            (tr("Apps").into(), st.proc_filter == ProcFilter::Apps, Act::ProcFilter(ProcFilter::Apps)),
            (tr("Background").into(), st.proc_filter == ProcFilter::Background, Act::ProcFilter(ProcFilter::Background)),
            (tr("System").into(), st.proc_filter == ProcFilter::System, Act::ProcFilter(ProcFilter::System)),
        ],
    );
    a.cut_top(6.0);

    // Clickable sortable column header
    let mut ch = a.cut_top(COLS_H).inset(12.0, 0.0);
    ch.cut_right(34.0);
    if has_gpu {
        col_header(ui, ch.cut_right(66.0), tr("GPU"), TaskCol::Gpu, true);
    }
    col_header(ui, ch.cut_right(90.0), tr("Memory"), TaskCol::Memory, true);
    col_header(ui, ch.cut_right(68.0), tr("CPU"), TaskCol::Cpu, true);
    col_header(ui, ch.cut_right(64.0), tr("Threads"), TaskCol::Threads, true);
    col_header(ui, ch.cut_right(68.0), "PID", TaskCol::Pid, true);
    col_header(ui, ch, tr("Name"), TaskCol::Name, false);
    ui.p.fill(rect(a.x, a.y, a.w, 1.0), 0.0, c.line);
    a.cut_top(4.0);

    let list = filtered_procs(st);
    let total_h: f32 = list
        .iter()
        .map(|p| {
            let expanded = p.children.len() > 1 && st.task_expanded.contains(&group_key(p));
            ROW + if expanded { p.children.len() as f32 * CHILD_ROW } else { 0.0 }
        })
        .sum();
    ui.out.body = Some((a, total_h.max(ROW)));
}

fn draw_network_chrome(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let total = st.sockets.len();
    let listening = st.sockets.iter().filter(|s| s.entry.listening).count();
    let external = st.sockets.iter().filter(|s| !s.entry.listening && s.scope == Scope::External).count();
    let alerts = net_alerts(st).len();

    let cards = a.cut_top(NET_CARDS).columns(4, 10.0);
    summary_card(ui, cards[0], tr("Ports"), &total.to_string(), c.text, st.net_filter == NetFilter::All, Act::NetFilter(NetFilter::All));
    summary_card(ui, cards[1], tr("Listening"), &listening.to_string(), c.accent, st.net_filter == NetFilter::Listening, Act::NetFilter(NetFilter::Listening));
    summary_card(ui, cards[2], tr("External"), &external.to_string(), c.text, st.net_filter == NetFilter::External, Act::NetFilter(NetFilter::External));
    summary_card(ui, cards[3], tr("Alerts"), &alerts.to_string(), if alerts > 0 { c.bad } else { c.dim }, st.net_filter == NetFilter::Alerts, Act::NetFilter(NetFilter::Alerts));
    a.cut_top(10.0);

    let tools = a.cut_top(TOOLS);
    ui.field(tools, Field::TaskFilter, tr("Filter ports"), Some(g::SEARCH), 13.0);
    a.cut_top(6.0);

    let mut ch = a.cut_top(COLS_H).inset(12.0, 0.0);
    ch.cut_right(64.0);
    ui.right(tr("Scope"), ch.cut_right(112.0), 11.5, 600, c.faint);
    ui.text(tr("Remote"), ch.cut_right(166.0), 11.5, 600, c.faint);
    ui.text(tr("Local"), ch.cut_right(128.0), 11.5, 600, c.faint);
    ui.right("PID", ch.cut_right(62.0), 11.5, 600, c.faint);
    ui.text(tr("Process"), ch, 11.5, 600, c.faint);
    ui.p.fill(rect(a.x, a.y, a.w, 1.0), 0.0, c.line);
    a.cut_top(4.0);

    let list = filtered_sockets(st);
    ui.out.body = Some((a, (list.len() as f32 * ROW).max(ROW)));
}

fn draw_perf_chrome(ui: &mut Ui, a: Rect) {
    let st = ui.st;
    let gpus = st.stats.gpus.len();
    let disks = st.stats.disks.len();
    let h = 216.0 + 12.0 + if gpus > 0 { gpus as f32 * 142.0 } else { 0.0 } + 172.0 + if disks > 0 { 42.0 + disks as f32 * 44.0 } else { 0.0 };
    ui.out.body = Some((a, h.max(a.h)));
}

fn draw_security_chrome(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let pa = proc_alerts(st).len() + st.cmdlines.len();
    let na = net_alerts(st).len();
    let fa = st.persistence.len();
    let po = st.posture.len();
    let ev = st.sec_events.len();
    let total = pa + na + fa + po;

    let cards = a.cut_top(NET_CARDS).columns(6, 8.0);
    summary_card(ui, cards[0], tr("All"), &total.to_string(), if total > 0 { c.bad } else { c.accent }, st.sec_filter == SecFilter::All, Act::SecFilter(SecFilter::All));
    summary_card(ui, cards[1], tr("Processes"), &pa.to_string(), if pa > 0 { c.bad } else { c.dim }, st.sec_filter == SecFilter::Processes, Act::SecFilter(SecFilter::Processes));
    summary_card(ui, cards[2], tr("Network"), &na.to_string(), if na > 0 { c.warn } else { c.dim }, st.sec_filter == SecFilter::Network, Act::SecFilter(SecFilter::Network));
    summary_card(ui, cards[3], tr("Persistence"), &fa.to_string(), if fa > 0 { c.bad } else { c.dim }, st.sec_filter == SecFilter::Persistence, Act::SecFilter(SecFilter::Persistence));
    summary_card(ui, cards[4], tr("Posture"), &po.to_string(), if po > 0 { c.bad } else { c.dim }, st.sec_filter == SecFilter::Posture, Act::SecFilter(SecFilter::Posture));
    summary_card(ui, cards[5], tr("Timeline"), &ev.to_string(), if ev > 0 { c.accent } else { c.dim }, st.sec_filter == SecFilter::Timeline, Act::SecFilter(SecFilter::Timeline));
    a.cut_top(10.0);

    let visible_rows = match st.sec_filter {
        SecFilter::All => total,
        SecFilter::Processes => pa,
        SecFilter::Network => na,
        SecFilter::Persistence => fa,
        SecFilter::Posture => po,
        SecFilter::Timeline => ev,
    };
    ui.out.body = Some((a, (visible_rows as f32 * 52.0).max(a.h)));
}

fn draw_startup_chrome(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut tools = a.cut_top(TOOLS);
    let count = format!("{}", filtered_startup(st).len());
    ui.right(&count, tools.cut_right(54.0), 12.5, 600, c.dim);
    ui.field(tools, Field::TaskFilter, tr("Filter startup"), Some(g::SEARCH), 13.0);
    a.cut_top(6.0);

    let mut ch = a.cut_top(COLS_H).inset(12.0, 0.0);
    ch.cut_right(112.0);
    ui.right(tr("Scope"), ch.cut_right(78.0), 11.5, 600, c.faint);
    ui.text(tr("Name"), ch, 11.5, 600, c.faint);
    ui.p.fill(rect(a.x, a.y, a.w, 1.0), 0.0, c.line);
    a.cut_top(4.0);

    let list = filtered_startup(st);
    ui.out.body = Some((a, (list.len() as f32 * 48.0).max(48.0)));
}

fn summary_card(ui: &mut Ui, r: Rect, label: &str, value: &str, color: smooth_core::color::Color, active: bool, act: Act) {
    let c = ui.c;
    ui.card(r);
    if active {
        ui.p.stroke(r, 14.0, 1.6, c.accent.alpha(0.85));
    }
    ui.spot(r, label, 14.0, act).role = Role::Radio(active);
    let mut q = r.inset(14.0, 8.0);
    ui.text(label, q.cut_top(18.0), 11.5, 600, c.dim);
    ui.text(value, q, 20.0, 600, color);
}

#[allow(clippy::too_many_arguments)]
fn metric_card(ui: &mut Ui, r: Rect, label: &str, value: &str, sub: &str, load: f32, by: By, active: bool, history: Option<&std::collections::VecDeque<f32>>) {
    let c = ui.c;
    let col = super::bar::load_color(&c, load);
    ui.card(r);
    if active {
        ui.p.stroke(r, 14.0, 1.6, col.alpha(0.85));
    }
    ui.spot(r, label, 14.0, Act::TaskSort(by)).role = Role::Radio(active);
    let mut q = r.inset(14.0, 9.0);
    let mut top = q.cut_top(18.0);
    ui.text(label, top.cut_left(110.0), 12.0, 600, if active { col } else { c.dim });
    if !sub.is_empty() {
        ui.right(sub, top, 11.0, 400, c.faint);
    }
    let bottom = q.cut_top(44.0);
    let vw = ui.p.measure(value, 22.0, 600) + 10.0;
    ui.text(value, rect(bottom.x, bottom.y + 8.0, vw, 28.0), 22.0, 600, c.text);
    let plot = rect(bottom.x + vw + 6.0, bottom.y + 6.0, (bottom.w - vw - 6.0).max(20.0), bottom.h - 10.0);
    if let Some(pts) = history.filter(|p| p.len() >= 2) {
        super::bar::curve(ui, plot, pts, 60, 1.8);
    } else {
        let bar = rect(plot.x, plot.cy() - 4.0, plot.w, 8.0);
        ui.p.fill(bar, 4.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * load).max(if load > 0.01 { 6.0 } else { 0.0 }), bar.h), 4.0, col);
    }
}

pub fn body(ui: &mut Ui) {
    match ui.st.task_tab {
        TaskTab::Processes => body_processes(ui),
        TaskTab::Network => body_network(ui),
        TaskTab::Performance => body_perf(ui),
        TaskTab::Startup => body_startup(ui),
        TaskTab::Security => body_security(ui),
    }
}

fn child_process(ch: &Child) -> Process {
    Process {
        exe: ch.exe.clone(),
        cpu: ch.cpu,
        memory: ch.memory,
        gpu: 0.0,
        threads: ch.threads,
        all: vec![ch.id],
        children: vec![],
        window: ch.window,
        elevated: ch.elevated,
        suspicious_chain: ch.suspicious_chain,
    }
}

fn body_processes(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let list = filtered_procs(st);
    let has_gpu = !st.stats.gpus.is_empty();
    let win_dir = windows_dir();
    if list.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::TaskFilter));
        return;
    }
    for (idx, p) in list.into_iter().enumerate() {
        let key = group_key(p);
        let multi = p.children.len() > 1;
        let expanded = multi && st.task_expanded.contains(&key);
        let r = a.cut_top(ROW);
        let vis = ui.p.sees(r);
        let q = r.inset(2.0, 1.5);
        let name = st.app_name(&p.exe);
        let row_label = if multi { format!("{name} ({})", p.children.len()) } else { name.clone() };
        let click = if multi { Act::TaskExpand(key.clone()) } else { Act::Open(What::Menu(Menu::Program(p.clone()))) };

        let mut inner = q.inset(10.0, 0.0);
        let end_r = inner.cut_right(32.0).center(26.0, 26.0);
        let can_end = smooth_platform::stats::may_end(p) || (smooth_core::security::is_suspicious_path(&p.exe) && !p.all.is_empty());
        let proc_assessment = vis.then(|| process_risk(&p.exe, win_dir, smooth_platform::ports::is_signed_cached(&p.exe), p.suspicious_chain, &st.cfg.taskmgr.trusted));

        if let Some((risk, _)) = proc_assessment {
            if risk == Risk::High {
                ui.p.fill(q, 10.0, c.bad.alpha(0.14));
            } else if risk == Risk::Medium {
                ui.p.fill(q, 10.0, c.warn.alpha(0.12));
            } else if expanded {
                ui.p.fill(q, 10.0, c.accent.alpha(0.08));
            } else if idx % 2 == 1 {
                ui.p.fill(q, 10.0, c.well.alpha(0.35));
            }
        }
        // Always register hit spots even outside the current vertical strip so `out.spots` stays complete.
        let s = ui.spot(q, &row_label, 10.0, click);
        s.alt = Act::Open(What::Menu(Menu::Program(p.clone())));
        if can_end {
            spot_icon_button(ui, end_r, g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(p.clone()))), vis);
        }

        if let Some((risk, risk_tag)) = proc_assessment {
            if has_gpu {
                let gt = if p.gpu >= 0.001 { super::bar::percent(p.gpu) } else { "—".into() };
                let gc = if p.gpu > 0.5 { super::bar::load_color(&c, p.gpu) } else { c.dim };
                ui.right(&gt, inner.cut_right(66.0), 12.0, 400, gc);
            }
            ui.right(&bytes(p.memory), inner.cut_right(90.0), 12.5, 600, c.text);
            let cc = if p.cpu > 0.5 { super::bar::load_color(&c, p.cpu) } else { c.dim };
            ui.right(&super::bar::percent(p.cpu), inner.cut_right(68.0), 12.0, 400, cc);
            ui.right(&p.threads.to_string(), inner.cut_right(64.0), 11.5, 400, c.faint);
            let pid_str = p.all.first().map_or_else(|| "—".into(), |i| i.pid.to_string());
            ui.right(&pid_str, inner.cut_right(68.0), 11.5, 400, c.faint);

            if let Some(tag) = risk_tag {
                let col = match risk {
                    Risk::High => c.bad,
                    Risk::Medium => c.warn,
                    _ => c.dim,
                };
                draw_tag(ui, &mut inner, tag, col);
            }
            if p.elevated {
                draw_tag(ui, &mut inner, "ADMIN", c.accent);
            }
            if p.all.iter().any(|i| st.suspended_procs.contains(i)) {
                draw_tag(ui, &mut inner, "FROZEN", c.warn);
            }

            let chev_r = inner.cut_left(20.0).center(16.0, 16.0);
            if multi {
                ui.p.icon(if expanded { g::DOWN } else { g::RIGHT }, chev_r, 10.0, if expanded { c.accent } else { c.dim });
            }
            let icon_r = inner.cut_left(26.0).center(22.0, 22.0);
            if risk >= Risk::Medium {
                ui.p.icon(g::SHIELD, icon_r, 15.0, if risk == Risk::High { c.bad } else { c.warn });
            } else {
                ui.picture(&IconRef::App(p.exe.clone()), icon_r);
            }
            inner.cut_left(8.0);
            ui.text(&row_label, inner, 13.0, if p.window || risk >= Risk::Medium { 600 } else { 400 }, c.text);
        }

        if expanded {
            for ch in &p.children {
                let cr = a.cut_top(CHILD_ROW);
                let cvis = ui.p.sees(cr);
                let cq = rect(cr.x + 28.0, cr.y + 1.0, cr.w - 30.0, cr.h - 2.0);
                let cp = child_process(ch);
                let win_title = st.wins.iter().find(|w| w.pid == ch.id.pid && !w.title.is_empty()).map(|w| w.title.as_str());
                let base_name = ch.exe.rsplit(['\\', '/']).next().unwrap_or(&ch.exe);
                let label = match win_title {
                    Some(t) => format!("{base_name} — {t}"),
                    None => base_name.to_string(),
                };
                let mut inner = cq.inset(10.0, 0.0);
                let end_r = inner.cut_right(32.0).center(24.0, 24.0);
                let can_end_child = smooth_platform::ports::may_end_pid(ch.id.pid, &ch.exe);

                if cvis {
                    // Vertical tree guide line
                    ui.p.fill(rect(cr.x + 19.0, cr.y, 1.5, cr.h), 0.0, c.line);
                    ui.p.fill(cq, 8.0, c.well.alpha(0.45));
                }
                let cs = ui.spot(cq, &label, 8.0, Act::Open(What::Menu(Menu::Program(cp.clone()))));
                cs.alt = Act::Open(What::Menu(Menu::Program(cp.clone())));
                if can_end_child {
                    spot_icon_button(ui, end_r, g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(cp))), cvis);
                }

                if cvis {
                    if has_gpu {
                        inner.cut_right(66.0);
                    }
                    ui.right(&bytes(ch.memory), inner.cut_right(90.0), 11.5, 600, c.dim);
                    let cc = if ch.cpu > 0.5 { super::bar::load_color(&c, ch.cpu) } else { c.faint };
                    ui.right(&super::bar::percent(ch.cpu), inner.cut_right(68.0), 11.5, 400, cc);
                    ui.right(&ch.threads.to_string(), inner.cut_right(64.0), 11.0, 400, c.faint);
                    ui.right(&ch.id.pid.to_string(), inner.cut_right(68.0), 11.0, 400, c.faint);
                    if ch.elevated {
                        draw_tag(ui, &mut inner, "ADMIN", c.accent);
                    }
                    if ch.window {
                        ui.p.circle(inner.cut_left(14.0).cx(), inner.cy(), 3.0, c.accent);
                    } else {
                        inner.cut_left(14.0);
                    }
                    ui.text(&label, inner, 12.0, if ch.window { 600 } else { 400 }, if ch.window { c.text } else { c.dim });
                }
            }
        }
    }
}

fn body_network(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let list = filtered_sockets(st);
    if list.is_empty() {
        ui.empty(a, g::GLOBE, tr("Nothing found"), st.draft(Field::TaskFilter));
        return;
    }
    for (idx, s) in list.into_iter().enumerate() {
        let r = a.cut_top(ROW);
        let vis = ui.p.sees(r);
        let q = r.inset(2.0, 1.5);
        if vis {
            let tint = match s.risk {
                Risk::High => Some(c.bad.alpha(0.14)),
                Risk::Medium => Some(c.warn.alpha(0.12)),
                _ if idx % 2 == 1 => Some(c.well.alpha(0.35)),
                _ => None,
            };
            if let Some(bg) = tint {
                ui.p.fill(q, 10.0, bg);
            }
        }
        let mut inner = q.inset(10.0, 0.0);
        let end_r = inner.cut_right(30.0).center(26.0, 26.0);
        if smooth_platform::ports::may_end_pid(s.entry.pid, &s.entry.exe) {
            let proc = Process {
                exe: s.entry.exe.clone(),
                cpu: 0.0,
                memory: 0,
                gpu: 0.0,
                threads: 0,
                all: vec![smooth_core::stats::Instance { pid: s.entry.pid, started: s.entry.started }],
                children: vec![],
                window: false,
                elevated: s.entry.elevated,
                suspicious_chain: false,
            };
            spot_icon_button(ui, end_r, g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(proc))), vis);
        }
        let dir_r = inner.cut_right(30.0).center(26.0, 26.0);
        if !s.entry.exe.is_empty() && s.entry.exe != "System" && s.entry.exe != "Idle" {
            spot_icon_button(ui, dir_r, g::FOLDER, tr("Show in folder"), Act::Reveal(s.entry.exe.clone()), vis);
        }
        if !vis {
            continue;
        }

        // Scope + security badges
        let scope_r = inner.cut_right(112.0);
        let (sc_label, sc_col) = match s.scope {
            Scope::Local => (tr("Local"), c.dim),
            Scope::Private => (tr("Private"), c.dim),
            Scope::Exposed => (tr("Exposed"), c.warn),
            Scope::External => (tr("External"), c.accent),
        };
        let badge_col = match s.risk {
            Risk::High => c.bad,
            Risk::Medium => c.warn,
            _ => sc_col,
        };
        let tag = match s.badge() {
            Some(b) => format!("{b} · {sc_label}"),
            None => sc_label.to_string(),
        };
        ui.right(&tag, scope_r, 11.0, 600, badge_col);

        let remote_str = if s.entry.listening { s.entry.state.to_string() } else { format!("{}:{}", s.entry.remote_ip, s.entry.remote_port) };
        ui.text(&remote_str, inner.cut_right(166.0), 11.5, 400, c.dim);

        let local_str = format!("{} :{}", s.entry.proto.as_str(), s.entry.local_port);
        ui.text(&local_str, inner.cut_right(128.0), 12.0, 600, c.text);

        ui.right(&s.entry.pid.to_string(), inner.cut_right(62.0), 11.5, 400, c.faint);

        if s.entry.elevated {
            draw_tag(ui, &mut inner, "ADMIN", c.accent);
        }
        let icon_r = inner.cut_left(24.0).center(20.0, 20.0);
        if s.risk >= Risk::Medium {
            ui.p.icon(g::SHIELD, icon_r, 15.0, if s.risk == Risk::High { c.bad } else { c.warn });
        } else {
            ui.picture(&IconRef::App(s.entry.exe.clone()), icon_r);
        }
        inner.cut_left(8.0);
        let name = if s.entry.exe.is_empty() { format!("PID {}", s.entry.pid) } else { st.app_name(&s.entry.exe) };
        ui.text(&name, inner, 12.5, if s.risk >= Risk::Medium { 600 } else { 400 }, c.text);
    }
}

fn stat_pair(ui: &mut Ui, r: Rect, label: &str, value: &str) {
    let c = ui.c;
    let mut b = r;
    ui.text(label, b.cut_top(14.0), 10.5, 600, c.faint);
    ui.text(value, b, 12.5, 600, c.text);
}

fn body_perf(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let d = &st.perf_details;
    let mut a = ui.p.area();

    // Row 1: Detailed Processor & Memory side-by-side
    let row1 = a.cut_top(216.0).columns(2, 12.0);
    a.cut_top(12.0);
    {
        ui.card(row1[0]);
        let mut r = row1[0].inset(16.0, 14.0);
        let mut h = r.cut_top(22.0);
        ui.text(tr("Processor"), h.cut_left(100.0), 14.0, 600, c.text);
        let model = if d.cpu_name.is_empty() { smooth_core::i18n::span(st.stats.uptime) } else { d.cpu_name.clone() };
        ui.right(&model, h, 11.0, 400, c.dim);
        let mut top = r.cut_top(34.0);
        let cpu = st.stats.cpu.clamp(0.0, 1.0);
        ui.text(&super::bar::percent(cpu), top.cut_left(86.0), 24.0, 600, super::bar::load_color(&c, cpu));
        let spec = if d.logical_cores > 0 && d.cpu_mhz > 0 {
            format!("{} {} · {:.2} GHz", d.logical_cores, tr("Cores"), d.cpu_mhz as f32 / 1000.0)
        } else if d.logical_cores > 0 {
            format!("{} {}", d.logical_cores, tr("Cores"))
        } else {
            String::new()
        };
        ui.right(&spec, top, 11.5, 400, c.faint);
        let graph = r.cut_top(76.0);
        super::bar::curve(ui, graph, &st.cpu, 60, 2.0);
        r.cut_top(10.0);
        ui.p.fill(rect(r.x, r.y, r.w, 1.0), 0.0, c.line);
        r.cut_top(8.0);
        let cols = r.columns(4, 8.0);
        let up = smooth_core::i18n::span(st.stats.uptime);
        stat_pair(ui, cols[0], tr("Processes"), &d.processes.to_string());
        stat_pair(ui, cols[1], tr("Threads"), &d.threads.to_string());
        stat_pair(ui, cols[2], tr("Handles"), &d.handles.to_string());
        stat_pair(ui, cols[3], tr("Uptime"), &up);
    }
    {
        ui.card(row1[1]);
        let mut r = row1[1].inset(16.0, 14.0);
        let mut h = r.cut_top(22.0);
        ui.text(tr("Memory"), h.cut_left(100.0), 14.0, 600, c.text);
        let used = format!("{} / {}", bytes(st.stats.mem_used), bytes(st.stats.mem_total));
        ui.right(&used, h, 11.5, 400, c.dim);
        let mut top = r.cut_top(34.0);
        let mem = if st.stats.mem_total > 0 { (st.stats.mem_used as f32 / st.stats.mem_total as f32).clamp(0.0, 1.0) } else { 0.0 };
        let col = super::bar::load_color(&c, mem);
        ui.text(&super::bar::percent(mem), top.cut_left(86.0), 24.0, 600, col);
        let avail = bytes(st.stats.mem_total.saturating_sub(st.stats.mem_used));
        ui.right(&format!("{} {}", avail, tr("Available")), top, 11.5, 400, c.faint);
        let graph = r.cut_top(76.0);
        if st.mem_hist.len() >= 2 {
            super::bar::curve(ui, graph, &st.mem_hist, 60, 2.0);
        } else {
            let bar = rect(graph.x, graph.cy() - 5.0, graph.w, 10.0);
            ui.p.fill(bar, 5.0, c.track);
            ui.p.fill(rect(bar.x, bar.y, (bar.w * mem).max(8.0), bar.h), 5.0, col);
        }
        r.cut_top(10.0);
        ui.p.fill(rect(r.x, r.y, r.w, 1.0), 0.0, c.line);
        r.cut_top(8.0);
        let cols = r.columns(4, 8.0);
        stat_pair(ui, cols[0], tr("Committed"), &bytes(d.commit_used));
        stat_pair(ui, cols[1], tr("Limit"), &bytes(d.commit_limit));
        stat_pair(ui, cols[2], tr("Cached"), &bytes(d.cached));
        stat_pair(ui, cols[3], tr("Pool"), &bytes(d.kernel_paged.saturating_add(d.kernel_nonpaged)));
    }

    // GPUs
    for g in &st.stats.gpus {
        let card = a.cut_top(124.0);
        a.cut_top(12.0);
        ui.card(card);
        let mut r = card.inset(16.0, 14.0);
        let mut h = r.cut_top(24.0);
        ui.text(&g.name, h.cut_left(360.0), 13.5, 600, c.text);
        let mut meta = Vec::new();
        if g.total > 0 {
            meta.push(format!("{} / {}", bytes(g.used), bytes(g.total)));
        }
        if let Some(t) = g.celsius {
            meta.push(format!("{t}°C"));
        }
        ui.right(&meta.join(" · "), h, 12.0, 400, c.dim);
        let load = g.load.clamp(0.0, 1.0);
        let mut body_r = r;
        let vw = ui.p.measure(&super::bar::percent(load), 24.0, 600) + 16.0;
        ui.text(&super::bar::percent(load), body_r.cut_left(vw), 24.0, 600, super::bar::load_color(&c, load));
        super::bar::curve(ui, body_r, st.gpu.of(g.id), 60, 2.0);
    }

    // Network summary card with live throughput sparkline
    let net_card = a.cut_top(160.0);
    a.cut_top(12.0);
    ui.card(net_card);
    let mut nr = net_card.inset(16.0, 14.0);
    let mut nh = nr.cut_top(22.0);
    ui.text(tr("Network"), nh.cut_left(140.0), 14.0, 600, c.text);
    ui.right(&st.stats.adapter, nh, 11.5, 400, c.faint);
    let cols = nr.cut_top(44.0).columns(4, 12.0);
    let down = super::bar::speed(&st.cfg.bar, st.stats.down);
    let up_s = super::bar::speed(&st.cfg.bar, st.stats.up);
    let open_ports = st.sockets.iter().filter(|s| s.entry.listening).count();
    let ext = st.sockets.iter().filter(|s| !s.entry.listening && s.scope == Scope::External).count();
    for (box_r, (lbl, val)) in cols.into_iter().zip([("↓", down), ("↑", up_s), (tr("Listening"), open_ports.to_string()), (tr("External"), ext.to_string())]) {
        let mut b = box_r;
        ui.text(lbl, b.cut_top(16.0), 11.5, 600, c.faint);
        ui.text(&val, b, 15.0, 600, c.text);
    }
    nr.cut_top(6.0);
    if st.traffic.len() >= 2 {
        let peak = st.traffic.iter().map(|(d, u)| d + u).fold(1024.0f32, f32::max);
        let pts: std::collections::VecDeque<f32> = st.traffic.iter().map(|(d, u)| ((d + u) / peak).clamp(0.0, 1.0)).collect();
        super::bar::curve(ui, nr, &pts, 60, 1.8);
    }

    // Disks
    if !st.stats.disks.is_empty() {
        let disk_h = 38.0 + st.stats.disks.len() as f32 * 44.0;
        let dc = a.cut_top(disk_h);
        ui.card(dc);
        let mut dr = dc.inset(16.0, 12.0);
        ui.text(tr("Disks"), dr.cut_top(24.0), 14.0, 600, c.text);
        for d in &st.stats.disks {
            let mut row = dr.cut_top(42.0);
            let used = d.total.saturating_sub(d.free);
            let ratio = if d.total > 0 { (used as f32 / d.total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let mut top = row.cut_top(22.0);
            ui.text(&d.name(), top.cut_left(220.0), 12.5, 600, c.text);
            ui.right(&format!("{} / {} · {}", bytes(used), bytes(d.total), super::bar::percent(d.busy)), top, 11.5, 400, c.dim);
            let bar = row.cut_top(8.0);
            ui.p.fill(bar, 4.0, c.track);
            ui.p.fill(rect(bar.x, bar.y, (bar.w * ratio).max(4.0), bar.h), 4.0, super::bar::load_color(&c, ratio));
        }
    }
}

fn body_startup(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let list = filtered_startup(st);
    if list.is_empty() {
        ui.empty(a, g::APPS, tr("Nothing found"), st.draft(Field::TaskFilter));
        return;
    }
    for (idx, item) in list.into_iter().enumerate() {
        let r = a.cut_top(48.0);
        let vis = ui.p.sees(r);
        let q = r.inset(2.0, 2.0);
        let (risk, risk_tag) = startup_risk(item);
        if vis {
            if risk == Risk::High {
                ui.p.fill(q, 10.0, c.bad.alpha(0.14));
            } else if risk == Risk::Medium {
                ui.p.fill(q, 10.0, c.warn.alpha(0.12));
            } else if idx % 2 == 1 {
                ui.p.fill(q, 10.0, c.well.alpha(0.35));
            }
        }
        let mut inner = q.inset(10.0, 0.0);
        let toggle_r = inner.cut_right(76.0);
        if item.scope == StartupScope::User {
            let lbl = if item.enabled { tr("On") } else { tr("Off") };
            spot_button(ui, toggle_r.center(68.0, 28.0), lbl, if item.enabled { Kind::Primary } else { Kind::Normal }, Act::ToggleStartup(item.name.clone(), !item.enabled), vis);
        } else if vis {
            let lbl = if item.enabled { tr("On") } else { tr("Off") };
            ui.right(lbl, toggle_r, 12.0, 400, c.faint);
        }
        let dir_r = inner.cut_right(32.0).center(26.0, 26.0);
        if !item.path.is_empty() {
            spot_icon_button(ui, dir_r, g::FOLDER, tr("Show in folder"), Act::Reveal(item.path.clone()), vis);
        }
        if !vis {
            continue;
        }
        let scope_lbl = match item.scope {
            StartupScope::User => tr("User"),
            StartupScope::Machine => tr("System"),
        };
        ui.right(scope_lbl, inner.cut_right(78.0), 11.5, 400, c.dim);
        if let Some(tag) = risk_tag {
            draw_tag(ui, &mut inner, tag, if risk == Risk::High { c.bad } else { c.warn });
        }
        let icon_r = inner.cut_left(26.0).center(22.0, 22.0);
        if risk >= Risk::Medium {
            ui.p.icon(g::SHIELD, icon_r, 15.0, if risk == Risk::High { c.bad } else { c.warn });
        } else {
            ui.picture(&IconRef::App(item.path.clone()), icon_r);
        }
        inner.cut_left(10.0);
        ui.text(&item.name, rect(inner.x, inner.y + 6.0, inner.w, 19.0), 13.0, 600, if item.enabled { c.text } else { c.dim });
        ui.text(&item.path, rect(inner.x, inner.y + 25.0, inner.w, 16.0), 11.0, 400, c.faint);
    }
}

fn draw_alert_card(ui: &mut Ui, q: Rect, risk: Risk) {
    let c = ui.c;
    if risk == Risk::High {
        ui.p.fill(q, 10.0, c.bad.alpha(0.15));
        ui.p.stroke(q, 10.0, 1.4, c.bad.alpha(0.75));
    } else {
        ui.p.fill(q, 10.0, c.warn.alpha(0.11));
        ui.p.stroke(q, 10.0, 1.0, c.warn.alpha(0.45));
    }
}

fn body_security(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    let f = st.sec_filter;

    if f == SecFilter::Timeline {
        if st.sec_events.is_empty() {
            ui.empty(a, g::CLOCK, tr("No security alerts"), "");
            return;
        }
        for ev in &st.sec_events {
            let r = a.cut_top(52.0);
            if !ui.p.sees(r) {
                continue;
            }
            let q = r.inset(2.0, 2.5);
            draw_alert_card(ui, q, ev.risk);
            let mut inner = q.inset(10.0, 0.0);
            ui.right(&ev.time, inner.cut_right(64.0), 11.0, 600, c.faint);
            draw_tag(ui, &mut inner, ev.tag, if ev.risk == Risk::High { c.bad } else { c.warn });
            ui.p.icon(g::CLOCK, inner.cut_left(24.0).center(18.0, 18.0), 14.0, if ev.risk == Risk::High { c.bad } else { c.warn });
            inner.cut_left(8.0);
            ui.text(&ev.title, rect(inner.x, inner.y + 6.0, inner.w, 19.0), 13.0, 600, c.text);
            let detail = if st.privacy { tr("Hidden") } else { ev.detail.as_str() };
            ui.text(detail, rect(inner.x, inner.y + 25.0, inner.w, 16.0), 11.0, 400, c.faint);
        }
        return;
    }

    let show_proc = matches!(f, SecFilter::All | SecFilter::Processes);
    let show_net = matches!(f, SecFilter::All | SecFilter::Network);
    let show_pers = matches!(f, SecFilter::All | SecFilter::Persistence);
    let show_post = matches!(f, SecFilter::All | SecFilter::Posture);

    let pa = if show_proc { proc_alerts(st) } else { &[] };
    let cmds = if show_proc { st.cmdlines.as_slice() } else { &[] };
    let na = if show_net { net_alerts(st) } else { vec![] };
    let pers = if show_pers { st.persistence.as_slice() } else { &[] };
    let post = if show_post { st.posture.as_slice() } else { &[] };

    if pa.is_empty() && cmds.is_empty() && na.is_empty() && pers.is_empty() && post.is_empty() {
        ui.empty(a, g::SHIELD, tr("No security alerts"), "");
        return;
    }

    // Unified two-pass rendering: ALL Risk::High findings across every category appear before ALL Risk::Medium findings.
    for target_high in [true, false] {
        let want = |r: Risk| (r >= Risk::High) == target_high;

        if target_high {
            for cm in cmds {
                let r = a.cut_top(52.0);
                let vis = ui.p.sees(r);
                let q = r.inset(2.0, 2.5);
                if vis {
                    draw_alert_card(ui, q, Risk::High);
                }
                let mut inner = q.inset(10.0, 0.0);
                let inst = smooth_core::stats::Instance { pid: cm.pid, started: cm.started };
                let can_act = cm.started != 0 && smooth_platform::ports::may_end_pid(cm.pid, &cm.exe);
                let end_r = inner.cut_right(30.0).center(26.0, 26.0);
                if can_act {
                    let proc = Process { exe: cm.exe.clone(), all: vec![inst], ..Default::default() };
                    spot_icon_button(ui, end_r, g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(proc))), vis);
                }
                let freeze_r = inner.cut_right(30.0).center(26.0, 26.0);
                if can_act {
                    let frozen = st.suspended_procs.contains(&inst);
                    spot_icon_button(ui, freeze_r, if frozen { g::PLAY } else { g::PAUSE }, if frozen { tr("Resume") } else { tr("Freeze") }, Act::SuspendPid(cm.pid, cm.started, !frozen), vis);
                }
                let trust_r = inner.cut_right(30.0).center(26.0, 26.0);
                if can_trust(&cm.exe) {
                    spot_icon_button(ui, trust_r, g::CHECK, tr("Trust"), Act::TrustExe(cm.exe.clone()), vis);
                }
                if !vis {
                    continue;
                }
                draw_tag(ui, &mut inner, cm.tag, c.bad);
                draw_tag(ui, &mut inner, cm.mitre, c.dim);
                if st.suspended_procs.contains(&inst) {
                    draw_tag(ui, &mut inner, "FROZEN", c.warn);
                }
                ui.p.icon(g::SHIELD, inner.cut_left(26.0).center(20.0, 20.0), 15.0, c.bad);
                inner.cut_left(8.0);
                ui.text(&format!("{} (PID {})", st.app_name(&cm.exe), cm.pid), rect(inner.x, inner.y + 6.0, inner.w, 19.0), 13.0, 600, c.text);
                let line = if st.privacy { tr("Hidden") } else { cm.cmdline.as_str() };
                ui.text(line, rect(inner.x, inner.y + 25.0, inner.w, 16.0), 11.0, 400, c.faint);
            }
        }

        for f in pers.iter().filter(|f| want(f.risk)) {
            let r = a.cut_top(52.0);
            let vis = ui.p.sees(r);
            let q = r.inset(2.0, 2.5);
            if vis {
                draw_alert_card(ui, q, f.risk);
            }
            let mut inner = q.inset(10.0, 0.0);
            let exe = smooth_core::security::extract_exe_path(&f.target);
            let trust_r = inner.cut_right(30.0).center(26.0, 26.0);
            if can_trust(&exe) {
                spot_icon_button(ui, trust_r, g::CHECK, tr("Trust"), Act::TrustExe(exe.clone()), vis);
            }
            let dir_r = inner.cut_right(30.0).center(26.0, 26.0);
            if exe.contains(['\\', '/']) {
                spot_icon_button(ui, dir_r, g::FOLDER, tr("Show in folder"), Act::Reveal(exe), vis);
            }
            if !vis {
                continue;
            }
            draw_tag(ui, &mut inner, f.tag, if f.risk == Risk::High { c.bad } else { c.warn });
            draw_tag(ui, &mut inner, f.mitre, c.dim);
            ui.p.icon(g::SHIELD, inner.cut_left(26.0).center(20.0, 20.0), 15.0, if f.risk == Risk::High { c.bad } else { c.warn });
            inner.cut_left(8.0);
            ui.text(&f.name, rect(inner.x, inner.y + 6.0, inner.w, 19.0), 13.0, 600, c.text);
            ui.text(&f.target, rect(inner.x, inner.y + 25.0, inner.w, 16.0), 11.0, 400, c.faint);
        }

        for issue in post.iter().filter(|i| want(i.risk)) {
            let r = a.cut_top(52.0);
            let vis = ui.p.sees(r);
            let q = r.inset(2.0, 2.5);
            if !vis {
                continue;
            }
            draw_alert_card(ui, q, issue.risk);
            let mut inner = q.inset(10.0, 0.0);
            draw_tag(ui, &mut inner, issue.tag, if issue.risk == Risk::High { c.bad } else { c.warn });
            draw_tag(ui, &mut inner, issue.mitre, c.dim);
            ui.p.icon(g::SHIELD, inner.cut_left(26.0).center(20.0, 20.0), 15.0, if issue.risk == Risk::High { c.bad } else { c.warn });
            inner.cut_left(8.0);
            ui.text(&issue.title, rect(inner.x, inner.y + 6.0, inner.w, 19.0), 13.0, 600, c.text);
            ui.text(&issue.detail, rect(inner.x, inner.y + 25.0, inner.w, 16.0), 11.0, 400, c.faint);
        }

        for pf in pa.iter().filter(|pf| want(pf.risk)) {
            let r = a.cut_top(52.0);
            let vis = ui.p.sees(r);
            let q = r.inset(2.0, 2.5);
            if vis {
                draw_alert_card(ui, q, pf.risk);
            }
            let mut inner = q.inset(10.0, 0.0);
            let inst = smooth_core::stats::Instance { pid: pf.pid, started: pf.started };
            let can_act = pf.started != 0 && smooth_platform::ports::may_end_pid(pf.pid, &pf.exe);
            let end_r = inner.cut_right(30.0).center(26.0, 26.0);
            if can_act {
                let proc = Process { exe: pf.exe.clone(), all: vec![inst], ..Default::default() };
                spot_icon_button(ui, end_r, g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(proc))), vis);
            }
            let freeze_r = inner.cut_right(30.0).center(26.0, 26.0);
            if can_act {
                let frozen = st.suspended_procs.contains(&inst);
                spot_icon_button(ui, freeze_r, if frozen { g::PLAY } else { g::PAUSE }, if frozen { tr("Resume") } else { tr("Freeze") }, Act::SuspendPid(pf.pid, pf.started, !frozen), vis);
            }
            let trust_r = inner.cut_right(30.0).center(26.0, 26.0);
            if can_trust(&pf.exe) {
                spot_icon_button(ui, trust_r, g::CHECK, tr("Trust"), Act::TrustExe(pf.exe.clone()), vis);
            }
            let dir_r = inner.cut_right(30.0).center(26.0, 26.0);
            if pf.exe.contains(['\\', '/']) {
                spot_icon_button(ui, dir_r, g::FOLDER, tr("Show in folder"), Act::Reveal(pf.exe.clone()), vis);
            }
            if !vis {
                continue;
            }
            draw_tag(ui, &mut inner, pf.tag, if pf.risk == Risk::High { c.bad } else { c.warn });
            draw_tag(ui, &mut inner, pf.mitre, c.dim);
            if st.suspended_procs.contains(&inst) {
                draw_tag(ui, &mut inner, "FROZEN", c.warn);
            }
            ui.p.icon(g::SHIELD, inner.cut_left(26.0).center(20.0, 20.0), 15.0, if pf.risk == Risk::High { c.bad } else { c.warn });
            inner.cut_left(8.0);
            ui.text(&format!("{} (PID {})", st.app_name(&pf.exe), pf.pid), rect(inner.x, inner.y + 6.0, inner.w, 19.0), 13.0, 600, c.text);
            ui.text(&pf.exe, rect(inner.x, inner.y + 25.0, inner.w, 16.0), 11.0, 400, c.faint);
        }

        for &(s, count) in na.iter().filter(|(s, _)| want(s.risk)) {
            let r = a.cut_top(52.0);
            let vis = ui.p.sees(r);
            let q = r.inset(2.0, 2.5);
            if vis {
                draw_alert_card(ui, q, s.risk);
            }
            let mut inner = q.inset(10.0, 0.0);
            let inst = smooth_core::stats::Instance { pid: s.entry.pid, started: s.entry.started };
            let can_end = s.entry.started != 0 && smooth_platform::ports::may_end_pid(s.entry.pid, &s.entry.exe);
            let end_r = inner.cut_right(30.0).center(26.0, 26.0);
            if can_end {
                let proc = Process { exe: s.entry.exe.clone(), all: vec![inst], elevated: s.entry.elevated, ..Default::default() };
                spot_icon_button(ui, end_r, g::STOP, tr("End task"), Act::Open(What::Menu(Menu::End(proc))), vis);
            }
            let fw_r = inner.cut_right(30.0).center(26.0, 26.0);
            if s.entry.exe.contains(['\\', '/']) {
                spot_icon_button(ui, fw_r, g::SHIELD, tr("Block in Firewall"), Act::BlockFirewall(s.entry.exe.clone()), vis);
            }
            let trust_r = inner.cut_right(30.0).center(26.0, 26.0);
            if can_trust(&s.entry.exe) {
                spot_icon_button(ui, trust_r, g::CHECK, tr("Trust"), Act::TrustExe(s.entry.exe.clone()), vis);
            }
            let dir_r = inner.cut_right(30.0).center(26.0, 26.0);
            if s.entry.exe.contains(['\\', '/']) {
                spot_icon_button(ui, dir_r, g::FOLDER, tr("Show in folder"), Act::Reveal(s.entry.exe.clone()), vis);
            }
            if !vis {
                continue;
            }
            if let Some(tag) = s.badge() {
                draw_tag(ui, &mut inner, tag, if s.risk == Risk::High { c.bad } else { c.warn });
            }
            if count > 1 {
                draw_tag(ui, &mut inner, &format!("×{count}"), c.dim);
            }
            ui.p.icon(g::GLOBE, inner.cut_left(26.0).center(20.0, 20.0), 15.0, if s.risk == Risk::High { c.bad } else { c.warn });
            inner.cut_left(8.0);
            let name = if s.entry.exe.is_empty() { format!("PID {}", s.entry.pid) } else { st.app_name(&s.entry.exe) };
            let endpoint = if s.entry.listening {
                format!("{} {}:{}", s.entry.proto.as_str(), s.entry.local_ip, s.entry.local_port)
            } else {
                format!("{} :{} → {}:{}", s.entry.proto.as_str(), s.entry.local_port, s.entry.remote_ip, s.entry.remote_port)
            };
            ui.text(&name, rect(inner.x, inner.y + 6.0, inner.w, 19.0), 13.0, 600, c.text);
            ui.text(&endpoint, rect(inner.x, inner.y + 25.0, inner.w, 16.0), 11.0, 400, c.faint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::security::{Proto, SocketEntry};

    #[test]
    fn alert_count_is_independent_of_ui_top_list() {
        let mut st = State::new(smooth_core::config::Config::default(), smooth_platform::util::system_look());
        st.proc_findings.push(ProcessFinding { pid: 999, started: 42, exe: r"C:\Users\Public\svchost.exe".into(), risk: Risk::High, tag: "FAKE", mitre: "T1036.005" });
        // Even with empty `st.top` (e.g. GPU-filtered UI), Security still reports the process finding.
        assert_eq!(alert_count(&st), 1);
    }

    #[test]
    fn net_alerts_filter_matches_dedup_and_excludes_trusted_safe_sockets() {
        let mut st = State::new(smooth_core::config::Config::default(), smooth_platform::util::system_look());
        let safe_trusted = SocketEntry {
            proto: Proto::Tcp,
            local_ip: "127.0.0.1".into(),
            local_port: 8080,
            remote_ip: "1.1.1.1".into(),
            remote_port: 443,
            listening: false,
            state: "ESTAB",
            pid: 55,
            started: 10,
            exe: r"C:\Tools\xray.exe".into(),
            signed: Some(false),
            elevated: false,
        };
        let eval = smooth_core::security::evaluate(vec![safe_trusted], Some(&std::collections::HashSet::new()), r"C:\Windows", true, &[r"c:\tools\xray.exe".into()]);
        st.sockets = eval;
        st.net_filter = NetFilter::Alerts;
        assert!(filtered_sockets(&st).is_empty());
        assert!(net_alerts(&st).is_empty());
    }
}
