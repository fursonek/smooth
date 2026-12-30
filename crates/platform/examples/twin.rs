//! Can two outputs play the same? `cargo run --release -p smooth-platform --example twin -- "first name" "second name" 30`
//! Plays a soft tune on the first and copies it to the second. Without names it lists the outputs.
use smooth_platform::twin;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
fn main() {
    let com = || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    };
    com();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let all = twin::outputs().expect("no outputs");
    for (_, name) in &all {
        println!("output: {name}");
    }
    let [a, b, rest @ ..] = &args[..] else { return };
    // Those for calls sound like a telephone.
    let find = |n: &str| all.iter().find(|o| o.1.to_lowercase().contains(&n.to_lowercase()) && !o.1.contains("Hands-Free"));
    let (Some(a), Some(b)) = (find(a), find(b)) else { return println!("one of them is not connected") };
    let seconds: f32 = rest.first().and_then(|s| s.parse().ok()).unwrap_or(30.0);
    println!("from {} to {}, {seconds} s", a.1, b.1);
    let stop = Arc::new(AtomicBool::new(false));
    let (from, to, end) = (a.0.clone(), b.0.clone(), stop.clone());
    let copy = std::thread::spawn(move || {
        com();
        twin::copy(&from, &to, &Default::default(), &end)
    });
    println!("tune: {:?}", twin::tune(&a.0, seconds));
    stop.store(true, Relaxed);
    println!("{:#?}", copy.join().unwrap());
}
