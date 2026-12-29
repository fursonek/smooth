//! Pure folder-routing policy. No launching, Windows calls or config I/O.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderSource {
    WinE,
    ExplorerTile,
    SearchFolder,
    Reveal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderRequest {
    pub source: FolderSource,
    pub folder: PathBuf,
    pub select: Option<PathBuf>,
    pub supported: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routing {
    pub setting: bool,
    pub full_mode: bool,
    pub configured_manager: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Smooth { folder: PathBuf, select: Option<PathBuf> },
    Original,
}

impl Destination {
    pub fn select(&self) -> Option<&Path> {
        match self {
            Destination::Smooth { select, .. } => select.as_deref(),
            Destination::Original => None,
        }
    }
}

pub fn route(rules: Routing, request: FolderRequest) -> Destination {
    if !request.supported || rules.configured_manager || !(rules.setting && rules.full_mode) {
        return Destination::Original;
    }
    let select = (request.source == FolderSource::Reveal).then_some(request.select).flatten();
    Destination::Smooth { folder: request.folder, select }
}

/// True only for the stock shell executable under the Windows directory, with no
/// quotes, arguments or alternate directory.
pub fn is_system_explorer(target: &str, windows_dir: &Path) -> bool {
    let trimmed = target.trim();
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return false;
    }
    let expected_path = windows_dir.join("explorer.exe");
    let Some(expected) = expected_path.to_str() else {
        return false;
    };
    trimmed.eq_ignore_ascii_case(expected)
}

pub fn explorer_tile_eligible(target: &str, windows_dir: &Path, has_existing_windows: bool) -> bool {
    !has_existing_windows && is_system_explorer(target, windows_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    #[test]
    fn route_is_opt_in_and_respects_configured_manager() {
        let req = FolderRequest { source: FolderSource::WinE, folder: PathBuf::from(r"C:\Users\rohan"), select: None, supported: true };
        assert_eq!(route(Routing { setting: false, full_mode: true, configured_manager: false }, req.clone()), Destination::Original);
        assert_eq!(route(Routing { setting: true, full_mode: false, configured_manager: false }, req.clone()), Destination::Original);
        assert_eq!(route(Routing { setting: true, full_mode: true, configured_manager: true }, req.clone()), Destination::Original);
        assert_eq!(route(Routing { setting: true, full_mode: true, configured_manager: false }, req.clone()), Destination::Smooth { folder: req.folder.clone(), select: None });
        let unsupported = FolderRequest { supported: false, ..req.clone() };
        assert_eq!(route(Routing { setting: true, full_mode: true, configured_manager: false }, unsupported), Destination::Original);
    }

    #[test]
    fn route_preserves_select_only_for_reveal() {
        let select = Some(PathBuf::from(r"C:\Users\rohan\নোট.txt"));
        let reveal = FolderRequest { source: FolderSource::Reveal, folder: PathBuf::from(r"C:\Users\rohan"), select: select.clone(), supported: true };
        assert_eq!(route(Routing { setting: true, full_mode: true, configured_manager: false }, reveal), Destination::Smooth { folder: PathBuf::from(r"C:\Users\rohan"), select: select.clone() });
        for source in [FolderSource::WinE, FolderSource::ExplorerTile, FolderSource::SearchFolder] {
            let folder = PathBuf::from(r"C:\Users\rohan");
            let req = FolderRequest { source, folder: folder.clone(), select: select.clone(), supported: true };
            assert_eq!(route(Routing { setting: true, full_mode: true, configured_manager: false }, req), Destination::Smooth { folder, select: None });
        }
    }

    #[test]
    fn only_system_explorer_new_window_is_eligible() {
        let win = Path::new(r"C:\Windows");
        assert!(is_system_explorer(r"C:\Windows\explorer.exe", win));
        assert!(is_system_explorer(r"c:\windows\EXPLORER.EXE", win));
        for bad in [r"explorer.exe", r"C:\Tools\explorer.exe", r"C:\Windows\explorer.exe --new-window", r"C:\Windows\explorer.exe.bak", ""] {
            assert!(!is_system_explorer(bad, win));
        }
        assert!(explorer_tile_eligible(r"C:\Windows\explorer.exe", win, false));
        assert!(!explorer_tile_eligible(r"C:\Windows\explorer.exe", win, true));
    }
}
