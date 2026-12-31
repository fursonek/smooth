#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod ask;
mod clips;
mod drop;
mod guard;
mod icons;
mod input;
mod install;
mod jobs;
mod layout;
mod overlay;
mod pick;
mod render;
mod search;
mod start;
mod state;
mod surface;
mod take;
mod ui;
mod uia;
mod update;
mod views;
mod win;

use smooth_platform::{taskbar, util};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "smooth [option]
  (nothing)     start, or open the settings of the running copy
  --try         start beside the Windows taskbar: nothing is hidden, no keys are taken
  --quit        end the running copy
  --restore     bring the Windows taskbar back
  --install     copy to your programs, with a shortcut
  --uninstall   remove that copy
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_language(util::system_look().language);
    match first {
        "" | "--try" => run(first == "--try"),
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => guard::give_back(),
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        "--version" => println!("{} {}", smooth_core::APP, env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // One that is about to end no longer answers. Then this one takes its place.
        if win::call(win::Call::Show).is_some() || since.elapsed() > Duration::from_secs(5) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("SMOOTH_SCREEN").map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("SMOOTH_TEST").is_some(), screens };
    if !trial {
        // A copy that did not end properly may have left the taskbar hidden.
        taskbar::give_back(PATIENCE);
        guard::start();
        if !how.hands_off {
            install::mend_autostart();
        }
    }
    static PANICKING: AtomicBool = AtomicBool::new(false);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let current = std::thread::current();
        let name = current.name();
        let fatal = is_fatal_thread(name);
        if fatal && PANICKING.swap(true, Ordering::SeqCst) {
            // A second fatal panic (e.g. inside `taskbar-restore`) exits at once so `guard.exe` takes over
            // without overwriting the first `crash.txt` or waiting out `PATIENCE`.
            util::end_process(guard::PANIC);
        }
        if fatal || !PANICKING.load(Ordering::SeqCst) {
            let text = format!("{} {}\n{p}\n{}\n", smooth_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
            let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        }
        before(p);
        if !fatal {
            // Our own worker threads have names and each does one job; that one stops, the shell keeps running.
            util::end_thread();
        }
        panicked(name)
    }));
    if let Err(e) = app::start(how) {
        taskbar::give_back(PATIENCE);
        install::failed(&e);
        std::process::exit(1);
    }
}

/// Whether a panic on this thread must terminate the process so the guard restores the taskbar.
fn is_fatal_thread(name: Option<&str>) -> bool {
    matches!(name, None | Some("main" | "taskbar" | "taskbar-restore" | "writer"))
}

/// Whether fatal panic cleanup should flush pending writes to the `"writer"` thread.
/// If `"writer"` itself panicked, sending `Job::Done` to itself would block for the full 10s timeout.
fn should_finish_writing(name: Option<&str>) -> bool {
    name != Some("writer")
}

/// Ends what cannot go on, without going back up the stack: the code for that would be a third of the program.
fn panicked(name: Option<&str>) -> ! {
    taskbar::give_back_now(PATIENCE);
    if should_finish_writing(name) {
        smooth_core::store::finish_writing();
    }
    util::end_process(guard::PANIC)
}

#[cfg(test)]
mod tests {
    use super::{is_fatal_thread, should_finish_writing};

    #[test]
    fn fatal_threads_include_critical_workers_and_skip_writer_self_flush() {
        assert!(is_fatal_thread(None));
        assert!(is_fatal_thread(Some("main")));
        assert!(is_fatal_thread(Some("taskbar")));
        assert!(is_fatal_thread(Some("taskbar-restore")));
        assert!(is_fatal_thread(Some("writer")));
        assert!(!is_fatal_thread(Some("weather")));
        assert!(!is_fatal_thread(Some("icons")));

        assert!(!should_finish_writing(Some("writer")));
        assert!(should_finish_writing(None));
        assert!(should_finish_writing(Some("main")));
        assert!(should_finish_writing(Some("taskbar")));
        assert!(should_finish_writing(Some("taskbar-restore")));
    }
}
