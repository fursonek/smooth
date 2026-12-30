//! Isolated benchmark for the plugin host, without desktop integration.
//! Run from python/idle.ps1 in a scratch directory.
use smooth_platform::plugins::{start, Event};
use std::io::{self, Write};
use std::sync::mpsc::channel;
use std::time::Duration;

fn main() {
    let mut args = std::env::args().skip(1);
    let count = args.next().unwrap().parse::<usize>().unwrap();
    let command: Vec<_> = args.collect();
    let mut children = Vec::new();
    for i in 0..count {
        let dir = std::env::current_dir().unwrap().join(i.to_string());
        std::fs::create_dir(&dir).unwrap();
        let (tx, rx) = channel();
        children.push(start(dir, command.clone(), move |e| drop(tx.send(e))).unwrap());
        let Event::Line(line) = rx.recv_timeout(Duration::from_secs(10)).unwrap() else { panic!("missing reply") };
        let f = smooth_core::plugins::face(&line).unwrap();
        println!("{}", f.text.parse::<u32>().unwrap());
    }
    println!("ready");
    io::stdout().flush().unwrap();
    io::stdin().read_line(&mut String::new()).unwrap();
    drop(children);
}
