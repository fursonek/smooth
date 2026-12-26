//! Attribute helper processes to their app before ranking resource usage.
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
}

pub struct Sample {
    pub pid: u32,
    pub parent: u32,
    /// Process creation time; zero means unknown.
    pub started: u64,
    pub window: bool,
    pub process: Process,
}

/// Shared launchers start independent apps; their children do not belong to them.
fn launcher(exe: &str) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or(exe).to_ascii_lowercase();
    matches!(
        name.as_str(),
        "explorer.exe"
            | "services.exe"
            | "svchost.exe"
            | "wininit.exe"
            | "winlogon.exe"
            | "userinit.exe"
            | "smss.exe"
            | "csrss.exe"
            | "sihost.exe"
            | "runtimebroker.exe"
            | "dllhost.exe"
            | "taskhostw.exe"
    )
}

fn owner<'a>(sample: &'a Sample, all: &HashMap<u32, &'a Sample>) -> &'a Sample {
    let mut current = sample;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current.pid) {
            return sample;
        }
        // A separate app window is a boundary, even when a launcher such as Steam started it.
        if current.window || launcher(&current.process.exe) {
            return current;
        }
        let Some(parent) = all.get(&current.parent) else { return current };
        // An exited parent's PID may now belong to an unrelated, newer process.
        if current.started == 0 || parent.started == 0 || parent.started > current.started || launcher(&parent.process.exe) {
            return current;
        }
        current = parent;
    }
}

/// Count each process once, under its parent app, then combine instances of the same app.
pub fn top(samples: &[Sample], n: usize, by_memory: bool) -> Vec<Process> {
    let all: HashMap<_, _> = samples.iter().map(|s| (s.pid, s)).collect();
    let mut grouped: HashMap<String, Process> = HashMap::new();
    for sample in samples {
        let exe = &owner(sample, &all).process.exe;
        let app = grouped.entry(exe.to_lowercase()).or_insert_with(|| Process { exe: exe.clone(), cpu: 0.0, memory: 0 });
        app.cpu += sample.process.cpu;
        app.memory += sample.process.memory;
    }
    let mut out: Vec<_> = grouped.into_values().collect();
    out.sort_by(|a, b| {
        let order = if by_memory { b.memory.cmp(&a.memory).then(b.cpu.total_cmp(&a.cpu)) } else { b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)) };
        order.then_with(|| a.exe.cmp(&b.exe))
    });
    out.truncate(n);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(pid: u32, parent: u32, exe: &str, cpu: f32, memory: u64) -> Sample {
        Sample { pid, parent, started: pid as u64, window: false, process: Process { exe: exe.into(), cpu, memory } }
    }

    #[test]
    fn busy_helpers_show_the_parent_and_are_combined_before_ranking() {
        // Deliberately put the grandchild before its parents, as snapshots need not be ordered.
        let samples = [
            sample(30, 20, "renderer.exe", 0.25, 30),
            sample(10, 0, "app.exe", 0.0, 10),
            sample(20, 10, "helper.exe", 0.125, 20),
            sample(40, 10, "worker.exe", 0.125, 40),
            sample(50, 0, "other.exe", 0.375, 90),
        ];
        assert_eq!(top(&samples, 1, false), vec![Process { exe: "app.exe".into(), cpu: 0.5, memory: 100 }]);
        assert_eq!(top(&samples, 1, true), vec![Process { exe: "app.exe".into(), cpu: 0.5, memory: 100 }]);
    }

    #[test]
    fn shared_launchers_keep_apps_separate() {
        for launcher in [r"C:\Windows\Explorer.EXE", r"C:\Windows\System32\svchost.exe", "RuntimeBroker.exe"] {
            let samples = [sample(10, 0, launcher, 0.0, 10), sample(20, 10, "app.exe", 0.5, 20), sample(30, 20, "helper.exe", 0.25, 30), sample(40, 10, "other.exe", 0.125, 40)];
            let out = top(&samples, 6, false);
            assert_eq!(out.len(), 3);
            assert_eq!(out[0], Process { exe: "app.exe".into(), cpu: 0.75, memory: 50 });
            assert_eq!(out[1].exe, "other.exe");
        }
    }

    #[test]
    fn a_headless_shell_and_its_workers_belong_to_the_app_that_started_them() {
        let mut app = sample(10, 0, "editor.exe", 0.0, 10);
        app.window = true;
        let samples = [app, sample(20, 10, "cmd.exe", 0.125, 20), sample(30, 20, "node.exe", 0.5, 30)];
        assert_eq!(top(&samples, 6, false), vec![Process { exe: "editor.exe".into(), cpu: 0.625, memory: 60 }]);
    }

    #[test]
    fn a_separate_app_window_stops_attribution_to_its_launcher() {
        let mut game = sample(20, 10, "game.exe", 0.5, 20);
        game.window = true;
        let samples = [sample(10, 0, "steam.exe", 0.125, 10), game, sample(30, 20, "helper.exe", 0.25, 30)];
        let out = top(&samples, 6, false);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], Process { exe: "game.exe".into(), cpu: 0.75, memory: 50 });
        assert_eq!(out[1].exe, "steam.exe");
    }

    #[test]
    fn identical_helpers_belong_to_their_respective_parents() {
        let samples = [sample(10, 0, "first.exe", 0.0, 10), sample(20, 0, "second.exe", 0.0, 20), sample(30, 10, "helper.exe", 0.5, 30), sample(40, 20, "helper.exe", 0.25, 40)];
        assert_eq!(top(&samples, 6, false), vec![Process { exe: "first.exe".into(), cpu: 0.5, memory: 40 }, Process { exe: "second.exe".into(), cpu: 0.25, memory: 60 }]);
    }

    #[test]
    fn missing_or_reused_parent_pid_keeps_the_child() {
        let samples = [sample(10, 99, "orphan.exe", 0.5, 10), sample(20, 30, "child.exe", 0.25, 20), sample(30, 0, "unrelated.exe", 0.0, 30)];
        assert_eq!(top(&samples, 6, false).iter().map(|p| p.exe.as_str()).collect::<Vec<_>>(), ["orphan.exe", "child.exe", "unrelated.exe"]);
    }

    #[test]
    fn unknown_creation_time_does_not_guess_at_parentage() {
        let mut parent = sample(10, 0, "parent.exe", 0.0, 10);
        parent.started = 0;
        assert_eq!(top(&[parent, sample(20, 10, "child.exe", 0.5, 20)], 6, false).len(), 2);
    }

    #[test]
    fn cycles_terminate_without_losing_usage() {
        let mut samples = [sample(10, 20, "first.exe", 0.5, 10), sample(20, 10, "second.exe", 0.25, 20), sample(30, 30, "self.exe", 0.125, 30)];
        for sample in &mut samples {
            sample.started = 1;
        }
        let out = top(&samples, 6, false);
        assert_eq!(out.len(), 3);
        assert_eq!(out.iter().map(|p| p.cpu).sum::<f32>(), 0.875);
        assert_eq!(out.iter().map(|p| p.memory).sum::<u64>(), 60);
    }

    #[test]
    fn app_instances_are_combined_case_insensitively() {
        let samples = [sample(10, 0, r"C:\App\app.exe", 0.5, 10), sample(20, 0, r"c:\app\APP.EXE", 0.25, 20)];
        assert_eq!(top(&samples, 6, false), vec![Process { exe: r"C:\App\app.exe".into(), cpu: 0.75, memory: 30 }]);
        assert!(top(&samples, 0, false).is_empty());
    }
}
