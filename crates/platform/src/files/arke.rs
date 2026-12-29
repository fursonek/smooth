//! Arke's --search opens the full search window. For results while typing, read the
//! same drive indexes without starting another program or building a second index.
use super::{of_use, words, Hit};
use crate::{apps::App, stats, util};
use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
use windows::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READONLY};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

/// Run alongside the Start menu scan. The installer lets the user choose any drive
/// and omit the shortcut. A leftover index alone does not mean Arke is installed.
pub fn program(apps: &[App]) -> Option<String> {
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{3593FF9D-559F-4CAF-98F5-21A310C846D4}_is1";
    let installed = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().filter_map(|root| util::reg_text(root, UNINSTALL, "InstallLocation")).map(|dir| PathBuf::from(dir).join("arke.exe"));
    let shortcuts = apps.iter().map(|app| PathBuf::from(&app.target)).filter(|path| path.file_name().is_some_and(|f| f.eq_ignore_ascii_case("arke.exe")));
    installed.chain(shortcuts).find(|path| path.is_absolute() && path.is_file()).map(|path| path.to_string_lossy().into_owned())
}

struct View(MEMORY_MAPPED_VIEW_ADDRESS);
impl Drop for View {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.0);
        }
    }
}

fn read(path: &Path, drive: u8, log: &[u8], terms: &[String], max: usize, current: &impl Fn() -> bool) -> Option<Vec<smooth_core::arke::Found>> {
    // Arke swaps whole files. Allow replacement but exclude writers to this file while
    // we borrow its contents. Drop the view as soon as this drive has answered.
    let file = File::options().read(true).share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0).open(path).ok()?;
    let size = usize::try_from(file.metadata().ok()?.len()).ok()?;
    if size < 96 || size > isize::MAX as usize {
        return None;
    }
    unsafe {
        let map = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, None).ok()?;
        let addr = MapViewOfFile(map, FILE_MAP_READ, 0, 0, size);
        let _ = CloseHandle(map);
        if addr.Value.is_null() {
            return None;
        }
        let view = View(addr);
        let data = std::slice::from_raw_parts(view.0.Value.cast::<u8>(), size);
        smooth_core::arke::search(drive, data, log, terms, max, current, of_use)
    }
}

pub fn search(query: &str, max: usize, current: impl Fn() -> bool + Sync) -> Option<Vec<Hit>> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Arke");
    let terms: Vec<_> = words(query).map(|w| w.to_lowercase()).collect();
    if terms.is_empty() || max == 0 {
        return Some(vec![]);
    }
    let drive = |letter: char| {
        if !current() {
            return None;
        }
        let base = dir.join(format!("index-drive-{}", letter.to_ascii_lowercase()));
        let mut files = [base.with_extension("bin"), base.with_extension("alt.bin")];
        files.sort_by_cached_key(|path| std::cmp::Reverse(path.metadata().and_then(|m| m.modified()).ok()));
        let mut log = vec![];
        if let Ok(file) = File::open(base.with_extension("delta")) {
            let _ = file.take(16 * 1024 * 1024).read_to_end(&mut log);
        }
        files.iter().find_map(|path| read(path, letter as u8, &log, &terms, max, &current))
    };
    // The indexes are independent. Bound the number of views and score tables alive at once.
    let drives: Vec<_> = stats::letters().into_iter().filter(|(_, kind)| matches!(*kind, 2 | stats::FIXED)).map(|(letter, _)| letter).collect();
    let mut found = vec![];
    let mut available = false;
    for batch in drives.chunks(4) {
        std::thread::scope(|scope| {
            let workers: Vec<_> = batch[1..].iter().map(|&letter| scope.spawn(move || drive(letter))).collect();
            for hits in std::iter::once(drive(batch[0])).chain(workers.into_iter().map(|w| w.join().ok().flatten())).flatten() {
                available = true;
                found.extend(hits);
            }
        });
    }
    if !available || !current() {
        return None;
    }
    found.sort_by_key(|h| std::cmp::Reverse(h.rank));
    Some(
        found
            .into_iter()
            .filter_map(|h| {
                let name = h.path.rsplit_once('\\')?.1.to_owned();
                Some(Hit { name, path: h.path, folder: h.folder })
            })
            .take(max)
            .collect(),
    )
}
