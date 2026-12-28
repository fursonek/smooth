//! Print group names and tile counts from a Start11 backup.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("Pass the backup path")?;
    let bytes = std::fs::read(path)?;
    let groups = smooth_core::start11::parse(&bytes)?;
    for group in &groups {
        println!("{}: {}", group.name, group.targets.len());
    }
    println!("{} groups, {} tiles", groups.len(), groups.iter().map(|g| g.targets.len()).sum::<usize>());
    Ok(())
}
