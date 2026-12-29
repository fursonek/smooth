//! Filename search in Arke's saved per-drive indexes. See Koimsurai/Arke v0.15.2,
//! crates/core/src/index/{persist,storage}.rs and index_service/delta_log.rs.
//! Only the name pool, parent links, modification times and subsequent changes are needed.
use std::collections::HashMap;

const ROOT: u32 = 0x0fff_ffff;
const DIRECTORY: u32 = 1 << 28;

#[derive(Debug)]
pub struct Found {
    pub path: String,
    pub folder: bool,
    pub rank: (u8, u32),
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn length(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u64::from_le_bytes(*bytes.get(at..)?.first_chunk()?)).ok()
}

// Five bytes of character flags, followed by the UTF-8 byte length in one or three bytes.
fn text(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (&n, rest) = bytes.split_first()?;
    match n {
        0..=126 => rest.split_at_checked(n as usize),
        127 => rest.get(2..)?.split_at_checked(rest[0] as usize + 128 * rest[1] as usize),
        _ => None,
    }
}

struct Index<'a> {
    pool: &'a [u8],
    nodes: &'a [[u8; 8]],
    times: &'a [[u8; 4]],
    changes: HashMap<u32, Option<Entry<'a>>>,
}

#[derive(Clone, Copy)]
struct Entry<'a> {
    name: &'a str,
    parent: u32,
    folder: bool,
    modified: u32,
}

impl<'a> Index<'a> {
    fn open(drive: u8, data: &'a [u8], log: &'a [u8]) -> Option<Self> {
        // A single drive root and its journal cursor put the column lengths at byte 48.
        if !matches!(data.get(..8)?, b"ARKEIDX8" | b"ARKEIDX9") || number(data, 20)? != 1 || number(data, 24)? != 3 || data.get(28..31)? != [drive, b':', b'\\'] {
            return None;
        }
        let count = length(data, 56)?;
        if count == 0 || count > ROOT as usize {
            return None;
        }
        let bytes = data.get(96..)?;
        let pool = bytes.get(..u32::try_from(length(data, 48)?).ok()? as usize)?;
        if !pool.len().is_multiple_of(4) {
            return None;
        }
        let (nodes, rest) = bytes.get(pool.len().next_multiple_of(8)..)?.split_at_checked(count.checked_mul(8)?)?;
        // File sizes precede the modification times. All columns start on an 8-byte boundary.
        let times = rest.get((count * 4).next_multiple_of(8)..)?.get(..count * 4)?;
        let mut index = Self { pool, nodes: nodes.as_chunks().0, times: times.as_chunks().0, changes: HashMap::new() };
        let root = index.entry(0)?;
        if root.parent != ROOT || root.name.as_bytes() != &data[28..31] || !root.folder {
            return None;
        }
        if matches!(log.get(..8), Some(b"ARKEDLT2" | b"ARKEDLT3")) && log.get(8..16) == data.get(8..16) && number(log, 16) == Some(1) {
            index.replay(&log[20..]);
        }
        Some(index)
    }

    fn entry(&self, id: u32) -> Option<Entry<'a>> {
        if let Some(change) = self.changes.get(&id) {
            return *change;
        }
        let node = self.nodes.get(id as usize)?;
        let flags = number(node, 0)?;
        let name = text(self.pool.get(number(node, 4)? as usize..)?.get(5..)?)?.0;
        Some(Entry { name: std::str::from_utf8(name).ok()?, parent: flags & ROOT, folder: flags & DIRECTORY != 0, modified: u32::from_le_bytes(self.times[id as usize]) })
    }

    fn path(&self, mut id: u32) -> Option<String> {
        let mut parts = Vec::new();
        // Never follow a cycle, an absolute component or a path out of this drive.
        while id != 0 {
            let item = self.entry(id)?;
            if parts.len() >= 256 || !parts.is_empty() && !item.folder || matches!(item.name, "" | "." | "..") || item.name.contains(['\\', '/', ':', '\0']) {
                return None;
            }
            parts.push(item.name);
            id = item.parent;
        }
        parts.reverse();
        Some(format!("{}{}", self.entry(0)?.name, parts.join("\\")))
    }

    // The change log is appended while Arke runs. Only complete records for this build count.
    // New items get consecutive ids. A changed item also stands in for its old id in parent links.
    fn replay(&mut self, mut log: &'a [u8]) {
        let mut next = self.nodes.len() as u32;
        let mut names = HashMap::new();
        let mut copies = HashMap::new();
        while let Some(size) = number(log, 0) {
            let Some((body, tail)) = log[4..].split_at_checked(size as usize) else { break };
            if number(tail, 0) != Some(crc32fast::hash(body)) {
                break;
            }
            log = &tail[4..];
            let Some((&kind, p)) = body.split_first() else { break };
            let Some(first) = number(p, 0) else { continue };
            // A compacted log marks removed originals (7) separately from their
            // surviving copies. A live deletion (9) removes the current item.
            if matches!(kind, 7 | 9) {
                if first != 0 {
                    self.changes.insert(first, None);
                    if kind == 9 {
                        if let Some(&copy) = copies.get(&first) {
                            self.changes.insert(copy, None);
                        }
                    }
                }
                continue;
            }
            // 6 is an item in a compacted log, 8 an insertion or update, 10 a moved folder.
            let (time, start) = match kind {
                6 => (19, 23),
                8 | 10 => (18, 26),
                _ => continue,
            };
            let Some(len) = number(p, start) else { break };
            let Ok(name) = std::str::from_utf8(&p[start + 4..]) else { break };
            if name.len() != len as usize {
                break;
            }
            let Some(second) = number(p, 4) else { break };
            let (parent, old) = if kind == 10 { (second, first) } else { (first, second) };
            let key = (parent, name.to_lowercase());
            let prior = match kind {
                8 => names.get(&key).copied(),
                10 if old >= self.nodes.len() as u32 => Some(old),
                10 => copies.get(&old).copied(),
                _ => None,
            };
            let id = prior.unwrap_or_else(|| {
                next += 1;
                next - 1
            });
            if kind == 10 {
                if let Some(before) = self.entry(id) {
                    names.remove(&(before.parent, before.name.to_lowercase()));
                }
            }
            let Some(modified) = number(p, time) else { break };
            let item = Entry { name, parent, folder: p[8] & 1 != 0, modified };
            let value = (kind != 6 || p[9] == 0).then_some(item);
            names.insert(key, id);
            self.changes.insert(id, value);
            if old != 0 && old < self.nodes.len() as u32 {
                copies.insert(old, id);
            }
        }
        for (old, copy) in copies {
            self.changes.insert(old, self.changes[&copy]);
        }
    }
}

// Arke stores seven bits per byte. Test required ASCII letters before decoding a name.
fn letters(words: &[String]) -> u32 {
    words.iter().flat_map(|w| w.bytes()).filter(u8::is_ascii_lowercase).fold(0, |mask, b| {
        let n = b - b'a';
        mask | (1 << (n + n / 7))
    })
}

fn score(words: &[String], name: &[u8]) -> u8 {
    let Ok(name) = std::str::from_utf8(name) else { return 0 };
    let name = name.to_lowercase();
    if !words.iter().all(|word| name.contains(word)) {
        return 0;
    }
    if words.len() == 1 && name == words[0] {
        3
    } else if name.starts_with(&words[0]) {
        2
    } else {
        1
    }
}

/// Search a drive, keeping the best names and then the newest. A missing or incompatible index
/// returns `None` so another provider can answer. `current` stops work when the query changes.
pub fn search(drive: u8, data: &[u8], log: &[u8], words: &[String], max: usize, current: impl Fn() -> bool, useful: impl Fn(&str) -> bool) -> Option<Vec<Found>> {
    let index = Index::open(drive, data, log)?;
    if words.is_empty() || max == 0 {
        return Some(vec![]);
    }
    let mask = letters(words);
    // Each distinct name occurs just once. The six-byte minimum and four-byte
    // alignment mean that no two entries start in the same eight bytes.
    let mut scores = Vec::new();
    let slots = index.pool.len().div_ceil(8);
    scores.try_reserve_exact(slots).ok()?;
    scores.resize(slots, 0u8);
    let mut pool = index.pool;
    let mut i = 0;
    while !pool.is_empty() {
        if i % 16384 == 0 && !current() {
            return None;
        }
        i += 1;
        let offset = index.pool.len() - pool.len();
        let (name, rest) = text(pool.get(5..)?)?;
        if number(pool, 0)? & mask == mask {
            scores[offset / 8] = score(words, name);
        }
        let spelled = pool[4] & 16 != 0;
        pool = rest;
        if spelled {
            let count = *pool.first()?;
            pool = pool.get(6..)?;
            for _ in 0..count {
                pool = text(pool)?.1;
            }
        }
        pool = pool.get(pool.len() % 4..)?;
    }
    let mut best: Vec<Found> = Vec::new();
    let mut offer = |id: u32, quality: u8, modified: u32| {
        let rank = (quality, modified);
        if quality == 0 || best.len() == max && best[max - 1].rank >= rank {
            return;
        }
        let Some(item) = index.entry(id) else { return };
        let Some(path) = index.path(id).filter(|p| useful(p)) else { return };
        let at = best.partition_point(|f| f.rank >= rank);
        best.insert(at, Found { path, rank, folder: item.folder });
        best.truncate(max);
    };
    for (&id, change) in &index.changes {
        if let Some(item) = change.filter(|_| id as usize >= index.nodes.len()) {
            offer(id, score(words, item.name.as_bytes()), item.modified);
        }
    }
    if scores.iter().all(|&s| s == 0) {
        return Some(best);
    }
    for (id, node) in index.nodes.iter().enumerate().skip(1) {
        if id % 32768 == 0 && !current() {
            return None;
        }
        let quality = *scores.get(number(node, 4)? as usize / 8)?;
        if quality != 0 && !index.changes.contains_key(&(id as u32)) {
            offer(id as u32, quality, u32::from_le_bytes(index.times[id]));
        }
    }
    Some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive() -> Vec<u8> {
        let mut data = vec![0; 96];
        data[..8].copy_from_slice(b"ARKEIDX9");
        data[20] = 1;
        data[24] = 3;
        data[28..31].copy_from_slice(b"D:\\");
        let mut nodes = vec![];
        for (parent, name) in [(ROOT | DIRECTORY, "D:\\"), (DIRECTORY, "Work"), (1, "Notes.txt"), (0, "My notes.txt"), (0, "été.txt")] {
            nodes.extend(parent.to_le_bytes());
            nodes.extend(((data.len() - 96) as u32).to_le_bytes());
            data.extend([127; 4]);
            data.extend([0, name.len() as u8]);
            data.extend(name.as_bytes());
            data.resize(data.len().next_multiple_of(4), 0);
        }
        data[48] = (data.len() - 96) as u8;
        data[56] = 5;
        data.resize(data.len().next_multiple_of(8), 0);
        data.extend(nodes);
        data.extend([0; 24]);
        for time in 0u32..5 {
            data.extend(time.to_le_bytes());
        }
        data
    }

    fn find(data: &[u8], log: &[u8], q: &str) -> Vec<String> {
        let words = q.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
        let hits = search(b'D', data, log, &words, 8, || true, |_| true).unwrap();
        hits.into_iter().map(|h| h.path).collect()
    }

    #[test]
    fn reads_names_across_folders_and_ranks_prefixes_first() {
        let data = drive();
        assert_eq!(find(&data, &[], "notes TXT"), [r"D:\Work\Notes.txt", r"D:\My notes.txt"]);
        assert_eq!(find(&data, &[], "ÉTÉ"), [r"D:\été.txt"]);
        let hits = search(b'D', &data, &[], &["work".into()], 1, || true, |_| true).unwrap();
        assert!(hits[0].folder);
        assert!(search(b'D', &data, &[], &["txt".into()], 8, || false, |_| true).is_none());
        assert!(search(b'D', &data, &[], &["txt".into()], 8, || true, |_| false).unwrap().is_empty());
    }

    #[test]
    fn rejects_bad_headers_and_truncation() {
        let mut data = drive();
        let open = |bytes: &[u8]| Index::open(b'D', bytes, &[]).is_some();
        for n in 0..data.len() {
            assert!(!open(&data[..n]));
        }
        data[7] = b'8';
        assert!(open(&data));
        data[7] = b'?';
        assert!(!open(&data));
        data[7] = b'9';
        data[28] = b'C';
        assert!(!open(&data));
    }

    fn append(log: &mut Vec<u8>, kind: u8, first: u32, second: u32, name: &str) {
        let mut record = vec![kind];
        record.extend(first.to_le_bytes());
        if !matches!(kind, 7 | 9) {
            record.extend(second.to_le_bytes());
            record.push((kind == 10) as u8);
            record.resize(if kind == 6 { 24 } else { 27 }, 0);
            record.extend((name.len() as u32).to_le_bytes());
            record.extend(name.as_bytes());
        }
        log.extend((record.len() as u32).to_le_bytes());
        log.extend(&record);
        log.extend(crc32fast::hash(&record).to_le_bytes());
    }

    #[test]
    fn a_compacted_log_keeps_the_replacement_and_ignores_corrupted_records() {
        let mut log = b"ARKEDLT3".to_vec();
        log.extend([0; 8]);
        log.extend(1u32.to_le_bytes());
        append(&mut log, 6, 1, 2, "Report.txt");
        append(&mut log, 7, 2, 0, "");
        append(&mut log, 9, 5, 0, "");
        *log.last_mut().unwrap() ^= 1;
        assert_eq!(find(&drive(), &log, "report"), [r"D:\Work\Report.txt"]);
        assert_eq!(find(&drive(), &log, "notes"), [r"D:\My notes.txt"]);
    }

    #[test]
    fn applies_changes_only_to_their_own_snapshot_until_the_first_incomplete_record() {
        let data = drive();
        let mut log = b"ARKEDLT3".to_vec();
        log.extend([0; 8]);
        log.extend(1u32.to_le_bytes());
        append(&mut log, 10, 1, 0, "Reports");
        append(&mut log, 8, 1, u32::MAX, "Plan.txt");
        append(&mut log, 9, 3, 0, "");
        assert_eq!(find(&data, &log, "notes"), [r"D:\Reports\Notes.txt"]);
        assert_eq!(find(&data, &log, "plan"), [r"D:\Reports\Plan.txt"]);
        append(&mut log, 9, 6, 0, "");
        assert!(find(&data, &log, "plan").is_empty());
        log.pop();
        assert_eq!(find(&data, &log, "plan").len(), 1);
        log[8] = 1;
        assert!(find(&data, &log, "plan").is_empty());
    }
}
