//! Exercise the real TURZX worker for a few seconds and print its connection state.
//!
//! Close Smooth first: the port belongs to one process at a time. `cargo run -p smooth-turzx --example turzx_probe`
use smooth_core::config::Config;
use smooth_turzx::{State, Worker};
use std::time::{Duration, Instant};

fn main() {
    let worker = Worker::new(&Config::default());
    let start = Instant::now();
    let mut previous = None;
    while start.elapsed() < Duration::from_secs(9) {
        let now = worker.status();
        if previous.as_ref() != Some(&now) {
            println!("{:?} port={:?} detail={:?}", now.state, now.port, now.detail);
            previous = Some(now.clone());
        }
        if now.state == State::Error {
            std::process::exit(1);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    worker.stop();
    let last = worker.status();
    println!("finished with {:?}", last.state);
}
