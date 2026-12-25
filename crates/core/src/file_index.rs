//! A file name index. Keep the parent path once per directory and only build paths for the winners.
use crate::search::fold;
use std::collections::{BTreeMap, BinaryHeap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub name: String,
    pub path: String,
    pub folder: bool,
}

#[derive(Default)]
pub struct Index(BTreeMap<PathBuf, Directory>);

#[derive(Default)]
pub struct Directory {
    names: String,
    entries: Vec<Entry>,
}

// One allocation for the names in a directory. Only names changed by folding need a second spelling.
struct Entry {
    pairs: u32,
    start: u32,
    len: u16,
    folded: u16,
    folder: bool,
}

// A missing pair rules out the name. Collisions only cost a substring check.
fn pairs(s: &str) -> u32 {
    s.as_bytes().windows(2).fold(0, |bits, w| bits | (1 << ((w[0].wrapping_mul(13) ^ w[1]) & 31)))
}

impl Directory {
    pub fn add(&mut self, name: &str, folder: bool) {
        let start = self.names.len();
        if start > u32::MAX as usize || name.len() > u16::MAX as usize / 4 {
            return;
        }
        self.names.push_str(name);
        let end = self.names.len();
        self.names.extend(name.chars().map(fold));
        if self.names[start..end] == self.names[end..] {
            self.names.truncate(end);
        }
        let folded = self.names.len() - end;
        let key = if folded == 0 { &self.names[start..end] } else { &self.names[end..] };
        self.entries.push(Entry { pairs: pairs(key), start: start as u32, len: name.len() as u16, folded: folded as u16, folder });
    }

    fn name(&self, e: &Entry) -> &str {
        let start = e.start as usize;
        &self.names[start..start + e.len as usize]
    }

    fn children(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter(|e| e.folder).map(|e| self.name(e))
    }
}

impl Index {
    pub fn contains(&self, dir: &Path) -> bool {
        self.0.contains_key(dir)
    }

    /// Relist one directory. Forget entire vanished trees, and walk only newly arrived folders.
    pub fn replace(&mut self, dir: PathBuf, mut listing: Directory) -> Vec<PathBuf> {
        listing.names.shrink_to_fit();
        listing.entries.shrink_to_fit();
        let old = self.0.remove(&dir);
        if let Some(old) = &old {
            let present: HashSet<_> = listing.children().collect();
            for gone in old.children().filter(|n| !present.contains(n)) {
                let path = dir.join(gone);
                let keys: Vec<_> = self.0.range(path.clone()..).take_while(|(k, _)| k.starts_with(&path)).map(|(k, _)| k.clone()).collect();
                for k in keys {
                    self.0.remove(&k);
                }
            }
        }
        let new = listing.children().map(|n| dir.join(n)).filter(|p| !self.contains(p)).collect();
        self.0.insert(dir, listing);
        new
    }

    /// Best names across all directories, with bounded storage even for a very common word.
    pub fn search(&self, query: &str, max: usize, current: impl Fn() -> bool) -> Vec<Hit> {
        let q: String = query.trim().chars().map(fold).collect();
        let suffix = extension(&q);
        let words: Vec<_> = q.split_whitespace().map(|w| w.trim_matches(['"', '*'])).filter(|w| !w.is_empty()).collect();
        if words.is_empty() || max == 0 {
            return vec![];
        }
        let mask = words.iter().fold(0, |m, w| m | pairs(w));
        // The worst match is on top. Replacing it costs log(max) even deep into a long list.
        let mut best = BinaryHeap::new();
        let mut order = 0usize;
        for (dir, d) in &self.0 {
            if !current() {
                return vec![];
            }
            for (i, e) in d.entries.iter().enumerate() {
                if i % 4096 == 4095 && !current() {
                    return vec![];
                }
                if e.pairs & mask != mask {
                    continue;
                }
                let name = d.name(e);
                let start = e.start as usize + e.len as usize;
                let key = if e.folded == 0 { name } else { &d.names[start..start + e.folded as usize] };
                let rank = if let Some(ext) = suffix {
                    if !key.ends_with(ext) {
                        continue;
                    }
                    0
                } else if key == q {
                    0
                } else if key.strip_prefix(&q).is_some_and(|s| s.starts_with('.')) {
                    1
                } else if key.starts_with(&q) {
                    2
                } else if words.iter().all(|w| key.contains(w)) {
                    3
                } else {
                    continue;
                };
                // Keep discovery order for ties, so a larger request starts with the same rows.
                order += 1;
                let entry = ((rank, name.len(), order), dir, name, e.folder);
                if best.len() < max {
                    best.push(entry);
                } else if entry.0 < best.peek().unwrap().0 {
                    *best.peek_mut().unwrap() = entry;
                }
            }
        }
        best.into_sorted_vec().into_iter().map(|(_, dir, name, folder)| Hit { name: name.into(), path: dir.join(name).to_string_lossy().into_owned(), folder }).collect()
    }
}

/// The simple extension filter used by both search providers, including compound extensions.
pub fn extension(query: &str) -> Option<&str> {
    query.strip_prefix('*').filter(|s| s.starts_with('.') && s.len() > 1 && !s.contains(['*', ' ']))
}

/// Keep results from the fast search first when Windows finds some of the same paths.
pub fn combine<'a>(local: &'a [Hit], windows: &'a [Hit], max: usize) -> Vec<&'a Hit> {
    let mut seen = HashSet::new();
    local.iter().chain(windows).filter(|h| seen.insert(h.path.to_ascii_lowercase())).take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(names: &[&str]) -> Directory {
        let mut d = Directory::default();
        for name in names {
            d.add(name.trim_end_matches('/'), name.ends_with('/'));
        }
        d
    }
    fn names(index: &Index, query: &str, max: usize) -> Vec<String> {
        index.search(query, max, || true).into_iter().map(|h| h.name).collect()
    }

    #[test]
    fn best_match_can_be_in_the_last_directory() {
        let mut idx = Index::default();
        idx.replace("a".into(), list(&["xyzreport", "REPORT 2025.txt", "report backup"]));
        idx.replace("z".into(), list(&["Report.pdf", "Report/"]));
        assert_eq!(names(&idx, "report", 3), ["Report", "Report.pdf", "report backup"]);
        let hit = &idx.search("REPORT", 1, || true)[0];
        assert!(hit.folder);
        assert_eq!(Path::new(&hit.path), Path::new("z").join("Report"));
        assert!(idx.search("report", 5, || false).is_empty());
        assert!(names(&idx, "report", 0).is_empty());
    }
    #[test]
    fn accents_words_and_extensions() {
        let mut idx = Index::default();
        idx.replace("home".into(), list(&["Źródło 2026.PDF", "2026.txt", "Źródło.pdf.old", "caffè.txt", "冬天.png", "work.tar.gz"]));
        assert_eq!(names(&idx, " 2026 zrodlo ", 8), ["Źródło 2026.PDF"]);
        assert_eq!(names(&idx, "*.pdf", 8), ["Źródło 2026.PDF"]);
        assert_eq!(names(&idx, "*.tar.gz", 8), ["work.tar.gz"]);
        assert_eq!(names(&idx, "CAFFE", 8), ["caffè.txt"]);
        assert_eq!(names(&idx, "冬天", 8), ["冬天.png"]);
        assert!(names(&idx, "  ** ", 8).is_empty());
    }
    #[test]
    fn refresh_removes_descendants_without_touching_siblings() {
        let mut idx = Index::default();
        let home = Path::new("home");
        assert_eq!(idx.replace(home.into(), list(&["a/", "ab/"])), [home.join("a"), home.join("ab")]);
        idx.replace(home.join("a"), list(&["old/"]));
        idx.replace(home.join("a/old"), list(&["gone.txt"]));
        idx.replace(home.join("ab"), list(&["kept.txt"]));
        assert_eq!(idx.replace(home.into(), list(&["ab/", "new/", "new.txt"])), [home.join("new")]);
        assert_eq!(names(&idx, "*.txt", 5), ["new.txt", "kept.txt"]);
    }
    #[test]
    fn scrolling_keeps_the_prefix_even_with_ties_and_better_matches_at_the_end() {
        let mut idx = Index::default();
        for dir in 0..10 {
            let mut list = Directory::default();
            for i in (0..100).rev() {
                list.add(&format!("{i:02} report.txt"), false);
            }
            idx.replace(format!("dir-{dir}").into(), list);
        }
        idx.replace("last".into(), list(&["Report.pdf", "report/"]));
        let all = idx.search("report", 1200, || true);
        assert_eq!(all.len(), 1002);
        assert_eq!(all[0].name, "report");
        assert_eq!(all[1].name, "Report.pdf");
        assert_eq!(all[2].name, "99 report.txt");
        for n in [7, 8, 64, 65, 129, 257, 513] {
            assert_eq!(idx.search("report", n, || true), all[..n]);
        }
        let mixed = combine(&all[..513], &all[400..], 1200);
        assert!(mixed.into_iter().eq(all.iter()));
    }

    #[test]
    fn two_sources_share_one_limit_and_one_hit_per_path() {
        let hit = |p: &str| Hit { name: "file".into(), path: p.into(), folder: false };
        let (a, b) = ([hit("A/file")], [hit("a/FILE"), hit("b/file"), hit("c/file")]);
        assert_eq!(combine(&a, &b, 2), [&a[0], &b[1]]);
    }
}
