//! Run with: cargo test --release -p smooth-core --test file_search -- --ignored --nocapture
use smooth_core::file_index::{Directory, Index};
use std::hint::black_box;
use std::time::Instant;

#[test]
#[ignore = "synthetic lookup benchmark; no disk or Windows calls"]
fn one_million_names() {
    let mut index = Index::default();
    let start = Instant::now();
    for dir in 0..10_000 {
        let mut d = Directory::default();
        for n in 0..100 {
            let topic = ["Report", "Meeting", "Notes", "Invoice", "Sample", "Cargo", "Summer", "Screenshot"][(n + dir) % 8];
            let ext = ["pdf", "txt", "docx", "png", "jpg", "xlsx", "rs"][(n + 3 * dir) % 7];
            d.add(&format!("{topic}-{:06}.{ext}", dir * 100 + n), false);
        }
        index.replace(format!("data/project-{dir}").into(), d);
    }
    println!("Built 1,000,000 synthetic names in {:?}", start.elapsed());
    for query in ["invoice", "report 12", "notes-123456", "*.pdf", "no", "nothing-matches"] {
        let run = || black_box(index.search(black_box(query), 8, || true));
        let hits = run().len();
        let mut samples: Vec<_> = (0..31)
            .map(|_| {
                let before = Instant::now();
                run();
                before.elapsed()
            })
            .collect();
        samples.sort_unstable();
        println!("{query:?}: {hits} results, median {:?}, p95 {:?}", samples[15], samples[29]);
    }
}
