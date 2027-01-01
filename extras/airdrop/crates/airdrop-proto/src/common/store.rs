// SPDX-License-Identifier: GPL-2.0-only
// Modified for Smooth AirDrop, 2027-01-01. See NOTICE.md for provenance.
//! Atomic non-clobbering file creation and NTFS Zone.Identifier tagging.

use super::names::{casefold, numbered, shortcut_name, split_ext, MAX_NAME_ATTEMPTS};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

pub fn open_new(dest: &Path, name: &str) -> io::Result<(String, File)> {
    open_new_from(dest, name, 0).map(|(name, file, _)| (name, file))
}

pub fn open_new_from(dest: &Path, name: &str, start: u32) -> io::Result<(String, File, u32)> {
    for i in start..MAX_NAME_ATTEMPTS {
        let cand = numbered(name, i);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest.join(&cand))
        {
            Ok(f) => return Ok((cand, f, i + 1)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, name.to_string()))
}

pub fn occupied_stems(dest: &Path) -> io::Result<HashSet<String>> {
    Ok(fs::read_dir(dest)?
        .filter_map(|e| e.ok())
        .map(|e| casefold(split_ext(&e.file_name().to_string_lossy()).0))
        .collect())
}

pub fn first_free(taken: &HashSet<String>, stem: &str) -> io::Result<u32> {
    let key = casefold(stem);
    if !taken.contains(&key) {
        return Ok(0);
    }
    (1..MAX_NAME_ATTEMPTS)
        .find(|n| !taken.contains(&format!("{key}-{n}")))
        .ok_or_else(|| io::Error::new(io::ErrorKind::AlreadyExists, stem.to_string()))
}

pub fn link_breaking(url: &str) -> bool {
    url.chars()
        .any(|c| (c as u32) <= 0x20 || (0x7f..=0x9f).contains(&(c as u32)))
}

pub fn store_link(url: &str, dest: &Path) -> io::Result<String> {
    let rest = url.split_once("://").map(|x| x.1).unwrap_or(url);
    let (netloc, path) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let path = path.split(['?', '#']).next().unwrap_or("");
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let stem: Vec<&str> = [netloc, last].into_iter().filter(|p| !p.is_empty()).collect();
    let wanted = shortcut_name(&stem.join("-"));
    let (name, mut f) = open_new(dest, &wanted)?;
    f.write_all(format!("[InternetShortcut]\r\nURL={url}\r\n").as_bytes())?;
    drop(f);
    mark_as_downloaded(&dest.join(&name));
    Ok(name)
}

pub fn mark_as_downloaded(path: &Path) {
    #[cfg(windows)]
    {
        let Ok(meta) = fs::symlink_metadata(path) else { return };
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        use std::os::windows::fs::MetadataExt;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 || meta.is_dir() {
            return;
        }
        let ads = format!("{}:Zone.Identifier", path.to_string_lossy());
        if let Ok(mut f) = OpenOptions::new().write(true).create(true).truncate(true).open(ads) {
            let _ = f.write_all(b"[ZoneTransfer]\r\nZoneId=3\r\n");
        }
    }
    #[cfg(not(windows))]
    let _ = path;
}
