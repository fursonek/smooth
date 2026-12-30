//! Exercise both detached launches without running the shell or changing Explorer.
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};

#[test]
fn detached_watcher_waits_for_acceptance_and_exits_on_cancellation() {
    let mut launcher = Command::new(env!("CARGO_BIN_EXE_smooth"))
        .args(["--guard", &std::process::id().to_string()])
        .creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0)
        .env("SMOOTH_HOME", std::env::temp_dir().join(format!("smooth-guard-test-{}", std::process::id())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = launcher.stdout.take().unwrap();
    let input = launcher.stdin.take().unwrap();
    let (send, recv) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut byte = [0];
        send.send(output.read_exact(&mut byte).map(|_| byte)).unwrap();
        send.send(output.read_exact(&mut byte).map(|_| byte)).unwrap();
    });
    let limit = Duration::from_secs(30);
    assert_eq!(recv.recv_timeout(limit).unwrap().unwrap(), [1]);
    assert!(launcher.wait().unwrap().success());
    assert!(recv.try_recv().is_err());
    drop(input);
    assert_eq!(recv.recv_timeout(limit).unwrap().unwrap_err().kind(), std::io::ErrorKind::UnexpectedEof);
}

#[test]
fn a_missing_process_never_gets_a_ready_signal() {
    let output = Command::new(env!("CARGO_BIN_EXE_smooth")).args(["--watch", "0"]).stdin(Stdio::null()).output().unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
}
