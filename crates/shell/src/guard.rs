//! A second, tiny process that waits for the first one to end. However that happens, the
//! Windows taskbar comes back.
use crate::recovery::{self, Marker, Restart};
use smooth_platform::{taskbar, util};
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

/// What a program that has panicked ends with.
pub const PANIC: u32 = 101;

const READY: u8 = 1;
const ACCEPT: u8 = 2;

#[derive(Clone, Copy, Default)]
pub enum State {
    #[default]
    Off,
    Waiting(Instant),
    Watching,
}

impl State {
    pub fn watching(self) -> bool {
        matches!(self, Self::Watching)
    }

    /// Timeout and EOF can both arrive for one launch. Relinquish control once.
    pub fn disconnect(&mut self) -> bool {
        !matches!(std::mem::take(self), Self::Off)
    }

    /// A late watcher must never turn a trial session into a normal one.
    pub fn accept(&mut self, mut reply: impl Write, now: Instant) -> bool {
        if matches!(self, Self::Waiting(until) if now < *until) && reply.write_all(&[ACCEPT]).is_ok() {
            *self = Self::Watching;
            return true;
        }
        false
    }
}

fn command(how: &str, pid: u32, retried: bool) -> io::Result<Command> {
    let mut c = Command::new(std::env::current_exe()?);
    c.args([how, &pid.to_string()]).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0);
    if retried {
        c.arg("retry");
    }
    Ok(c)
}

/// Private pipes belong to this launch alone. Only the final watcher writes READY.
/// After that its output stays open, so a blocking read tells us if we lose it.
pub fn start(link: crate::jobs::Link, retried: bool) {
    use crate::jobs::Msg;
    util::thread("guard", move || {
        let _ = monitor(retried, |reply| link.send(Msg::GuardReady(reply)));
        link.send(Msg::GuardLost);
    });
}

fn monitor(retried: bool, ready: impl FnOnce(ChildStdin)) -> io::Result<()> {
    let mut launcher = command("--guard", std::process::id(), retried)?.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let reply = launcher.stdin.take().unwrap();
    let mut pipe = launcher.stdout.take().unwrap();
    // The intermediate process must already be gone before we take control.
    if !launcher.wait()?.success() {
        return Err(io::Error::other("guard launcher failed"));
    }
    drop(launcher);
    let mut byte = [0];
    pipe.read_exact(&mut byte)?;
    if byte == [READY] {
        ready(reply);
        pipe.read_exact(&mut byte)?;
    }
    Ok(())
}

/// The guard is started by a process that ends at once. That way it belongs to nobody, and
/// "End process tree" in Task Manager does not reach it.
pub fn detach(pid: u32, retried: bool) {
    if let Ok(mut c) = command("--watch", pid, retried) {
        let _ = c.stdin(Stdio::inherit()).stdout(Stdio::inherit()).spawn();
    }
}

fn handshake(mut input: impl Read, mut output: impl Write) -> bool {
    let mut byte = [0];
    output.write_all(&[READY]).is_ok() && output.flush().is_ok() && input.read_exact(&mut byte).is_ok() && byte == [ACCEPT]
}

fn timeout_ms(time: Duration) -> u32 {
    u32::try_from(time.as_millis()).unwrap_or(INFINITE - 1)
}
fn crashed(code: u32) -> bool {
    code == PANIC || code >= 0xC000_0000
}

/// The guard itself.
pub fn watch(pid: u32, retried: bool) {
    // SAFETY: the process handle is kept open throughout the wait and closed on both paths.
    let exit = unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            // A timed-out launch stays beside Explorer. It must not be restarted.
            if !handshake(io::stdin(), io::stdout()) {
                let _ = CloseHandle(p);
                return;
            }
            let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            let started = Instant::now();
            WaitForSingleObject(p, INFINITE);
            let mut code = 0;
            let _ = GetExitCodeProcess(p, &mut code);
            let _ = CloseHandle(p);
            Some((code, started.elapsed()))
        } else {
            // The main process may already be gone. Keep the full Explorer recovery path.
            None
        }
    };
    // The next copy may be there already. It looks after the taskbar itself.
    if !running() {
        taskbar::restore();
    }
    let second = Duration::from_secs(1);
    std::thread::sleep(second * 2);
    if !running() {
        taskbar::settle();
        let restart = exit.map_or(Restart::Stop, |(code, lived)| recovery::after_exit(crashed(code), lived, retried));
        if restart != Restart::Stop {
            let marker = Marker::current();
            let safe = restart == Restart::Safe || marker.armed();
            if safe {
                let _ = marker.arm();
            }
            if let Ok(exe) = std::env::current_exe() {
                let _ = Command::new(exe).arg(if safe { "--recover-safe" } else { "--recover" }).spawn();
            }
        }
    }
    // Explorer itself may be down, or just starting. Wait until there is a taskbar to give back,
    // unless another copy has taken over.
    for _ in 0..600 {
        if !taskbar::hidden() || running() {
            break;
        }
        std::thread::sleep(second);
        if running() {
            break;
        }
        taskbar::restore();
        if !taskbar::hidden() {
            std::thread::sleep(second * 2);
            if !running() {
                taskbar::settle();
            }
        }
    }
}

/// Each data folder has its own instance.
fn name() -> HSTRING {
    let id = util::data_dir().to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\SmoothShell-{id:016x}"))
}
fn running() -> bool {
    // SAFETY: `OpenMutexW` returns a valid handle only on `Ok`, which is closed immediately.
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name()).map(|m| CloseHandle(m)).is_ok() }
}
/// `true` when this is the only instance using this data folder.
pub fn alone() -> bool {
    // SAFETY: the handle is kept open until process exit if we created it, or closed immediately otherwise.
    unsafe {
        let Ok(m) = CreateMutexW(None, false, &name()) else { return false };
        // Kept open until the process ends, but not if it belongs to somebody else: it would outlive them.
        let ours = GetLastError() != ERROR_ALREADY_EXISTS;
        if !ours {
            let _ = CloseHandle(m);
        }
        ours
    }
}
/// Wait for a process to end, but not for longer than that.
pub fn ended(pid: u32, time: Duration) -> bool {
    // SAFETY: `p` is valid for the duration of `WaitForSingleObject` and closed right after.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let gone = WaitForSingleObject(p, timeout_ms(time)) == WAIT_OBJECT_0;
        let _ = CloseHandle(p);
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_attached_watcher_can_be_accepted_before_the_deadline() {
        let now = Instant::now();
        let mut state = State::Waiting(now + Duration::from_secs(5));
        assert!(!state.watching());
        let mut reply = Vec::new();
        assert!(state.accept(&mut reply, now));
        let mut ready = Vec::new();
        assert!(handshake(reply.as_slice(), &mut ready));
        assert_eq!(ready, [READY]);
        assert!(state.watching());
    }

    #[test]
    fn trial_timeout_and_loss_never_accept_a_late_watcher() {
        let now = Instant::now();
        for mut state in [State::Off, State::Waiting(now), State::Waiting(now - Duration::from_millis(1))] {
            let mut reply = Vec::new();
            assert!(!state.accept(&mut reply, now));
            assert!(reply.is_empty());
            assert!(!state.watching());
        }
    }

    #[test]
    fn losing_the_watcher_is_final_and_idempotent() {
        let now = Instant::now();
        for mut state in [State::Waiting(now + Duration::from_secs(5)), State::Watching] {
            assert!(state.disconnect());
            assert!(!state.watching());
            assert!(!state.accept(io::sink(), now));
            assert!(!state.disconnect());
        }
    }

    #[test]
    fn broken_pipes_or_missing_acceptance_fail_closed() {
        let now = Instant::now();
        let mut state = State::Waiting(now + Duration::from_secs(5));
        assert!(!state.accept(&mut [][..], now));
        assert!(!state.watching());
        assert!(!handshake(io::empty(), io::sink()));
        assert!(!handshake(&[READY][..], io::sink()));
        assert!(!handshake(&[ACCEPT][..], &mut [][..]));
    }

    #[test]
    fn timeout_saturates_instead_of_wrapping() {
        assert_eq!(timeout_ms(Duration::ZERO), 0);
        assert_eq!(timeout_ms(Duration::from_millis(1500)), 1500);
        assert_eq!(timeout_ms(Duration::from_secs(u64::MAX)), INFINITE - 1);
    }

    #[test]
    fn classifies_panics_and_windows_exceptions_as_crashes() {
        assert!(crashed(PANIC));
        assert!(crashed(0xC000_0005));
        assert!(!crashed(0));
        assert!(!crashed(1));
    }
}
