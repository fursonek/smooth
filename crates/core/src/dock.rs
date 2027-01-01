//! MyDockFinder, by the name of its program. Smooth and it both want the edge of the screen:
//! the taskbar's place and the work area, which makes full-screen apps flicker. So Smooth asks
//! before starting, and again while it runs — and leaves it alone: only whether it is running
//! is decided here, and asking Windows is in `platform`.

/// The program itself, in any of its spellings.
pub const PRIMARY: [&str; 3] = ["Dock_64.exe", "dock.exe", "Mydock.exe"];
/// What it starts around itself. Named in the dialog when running, never touched.
pub const AUXILIARY: [&str; 7] = ["Dockmod.exe", "Dockmod64.exe", "Dockmod64arm.exe", "ScreenRound.exe", "Temperature.exe", "Trayico.exe", "UiAccess.exe"];

fn file_name(exe: &str) -> &str {
    exe.rsplit(['\\', '/']).next().unwrap_or(exe)
}

/// Is this the program itself, by its file name, wherever it lives?
pub fn is_primary(exe: &str) -> bool {
    let name = file_name(exe);
    PRIMARY.iter().any(|n| name.eq_ignore_ascii_case(n))
}

/// Is the program itself among these file names?
pub fn primary_running<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    names.into_iter().any(is_primary)
}
/// Is this one of the programs around it?
pub fn is_auxiliary(exe: &str) -> bool {
    let name = file_name(exe);
    AUXILIARY.iter().any(|n| name.eq_ignore_ascii_case(n))
}
/// The names of it and of what is around it that are running: each once, as seen, in order.
pub fn detected(procs: &[(u32, String)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, exe) in procs {
        let name = file_name(exe);
        if (is_primary(name) || is_auxiliary(name)) && !out.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            out.push(name.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_names_in_any_case_and_place() {
        for exe in ["Dock_64.exe", r"C:\Program Files\MyDockFinder\Dock_64.exe", "DOCK.EXE", r"d:\Dock\dock.exe", "mydock.exe", "MyDock.Exe"] {
            assert!(is_primary(exe), "{exe}");
        }
        for exe in ["Dockmod64.exe", "Smooth.exe", "explorer.exe", "Dock_64.exe.mui", "xDock_64.exe"] {
            assert!(!is_primary(exe), "{exe}");
        }
    }
    #[test]
    fn detected_names_each_once_as_seen() {
        let procs: Vec<(u32, String)> =
            [(10, "explorer.exe"), (20, "Dockmod64.exe"), (30, "dock_64.EXE"), (40, "smooth.exe"), (50, "DOCK_64.exe"), (60, "MyDock.exe")].iter().map(|(p, n)| (*p, n.to_string())).collect();
        assert_eq!(detected(&procs), ["Dockmod64.exe", "dock_64.EXE", "MyDock.exe"]);
        assert!(detected(&[(1, "smooth.exe".into())]).is_empty());
    }
    #[test]
    fn only_it_counts() {
        let names = ["explorer.exe", "Dockmod64.exe", "smooth.exe"];
        assert!(!primary_running(names.iter().copied()), "its helpers alone are not it");
        assert!(primary_running(names.iter().copied().chain(["dock_64.EXE"])));
        assert!(!primary_running(std::iter::empty()));
    }
}
