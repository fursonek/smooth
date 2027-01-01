extern crate self as smooth_compose;
extern crate self as smooth_platform;
mod background;
pub mod engine;
pub mod metrics;
mod platform;
#[path = "../../crates/compose/src/reading.rs"]
pub mod reading;
pub mod scene;
pub mod storage;
mod wave;
pub use platform::*;
pub mod painter;
pub use painter::*;
include!(concat!(env!("OUT_DIR"), "/modules.rs"));

use serde_json::{json, Value};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
};

enum Event {
    Input(io::Result<Value>),
    End,
    Done(String, u64, Box<background::ResultSet>),
}
const MAX_MESSAGE_BYTES: usize = 128 * 1024 * 1024;

fn peer_is_same_user(stream: &UnixStream) -> io::Result<bool> {
    use std::os::fd::AsRawFd;
    let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(cred.uid == unsafe { libc::getuid() })
}

fn run(input: impl io::Read + Send + 'static, mut out: impl Write) -> io::Result<()> {
    let mut engine = engine::Engine::new()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let requests = tx.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(input);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let read = (&mut reader).take((MAX_MESSAGE_BYTES + 1) as u64).read_until(b'\n', &mut bytes);
            match read {
                Ok(0) | Err(_) => break,
                Ok(n) if n > MAX_MESSAGE_BYTES && !bytes.ends_with(b"\n") => {
                    let _ = requests.send(Event::Input(Err(io::Error::new(io::ErrorKind::InvalidData, "IPC message exceeds limit"))));
                    break;
                }
                Ok(_) => {}
            }
            let request = serde_json::from_slice(&bytes).map_err(io::Error::from);
            if requests.send(Event::Input(request)).is_err() {
                return;
            }
        }
        let _ = requests.send(Event::End);
    });
    let mut active = std::collections::HashMap::new();
    let mut generation = 0;
    for event in rx {
        let (result, push) = match event {
            Event::End => break,
            Event::Input(v) => (v.and_then(|v| engine.handle(&v)), false),
            Event::Done(job, n, data) => {
                if active.get(&job) != Some(&n) {
                    continue;
                }
                active.remove(&job);
                background::apply(&mut engine.st, *data);
                (engine.handle(&Value::Null), true)
            }
        };
        let mut response = result.unwrap_or_else(|e| json!({"error":e.to_string()}));
        if push {
            response["push"] = json!(true)
        }
        serde_json::to_writer(&mut out, &response)?;
        out.write_all(b"\n")?;
        out.flush()?;
        for (job, query) in engine.jobs.drain(..) {
            let tx = tx.clone();
            let cfg = engine.st.cfg.clone();
            let lang = smooth_core::i18n::language_code();
            generation += 1;
            active.insert(job.clone(), generation);
            std::thread::spawn(move || {
                let result = background::fetch(&job, &cfg, &query, lang);
                let _ = tx.send(Event::Done(job, generation, Box::new(result)));
            });
        }
    }
    Ok(())
}
fn main() -> io::Result<()> {
    unsafe {
        libc::umask(0o077);
    }
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("--claude-line") => background::claude_line()?,
        Some("--claude") => background::setup_claude(args.next().as_deref() == Some("on"))?,
        Some("--wave") => wave::listen(args.next().ok_or(io::ErrorKind::InvalidInput)?)?,
        Some("--version") => println!("Smooth {}", env!("CARGO_PKG_VERSION")),
        Some("--stdio") => run(io::stdin(), io::BufWriter::new(io::stdout().lock()))?,
        Some("--connect") => {
            let conn = UnixStream::connect(args.next().ok_or(io::ErrorKind::InvalidInput)?)?;
            if !peer_is_same_user(&conn)? {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Refusing socket owned by another user"));
            }
            run(conn.try_clone()?, io::BufWriter::new(conn))?;
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "Use smooth to start the GNOME extension, or smoothd --stdio for the protocol.")),
    }
    Ok(())
}
