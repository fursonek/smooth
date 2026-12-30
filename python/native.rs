//! Minimal stream for the resource comparison. Clicks repeat the same reply.
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let mut request = String::new();
    loop {
        println!(r#"{{"text":"{}","panel":[{{"title":"Example","chart":[0.2,0.7,0.5],"id":"row"}}]}}"#, std::process::id());
        io::stdout().flush()?;
        request.clear();
        if io::stdin().read_line(&mut request)? == 0 {
            return Ok(());
        }
    }
}
