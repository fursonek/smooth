//! Which of the open programs are games.
use crate::video::BROWSERS;

/// Where shops and launchers put games.
const SHELVES: [&str; 8] = [r"\steamapps\common\", r"\xboxgames\", r"\epic games\", r"\riot games\", r"\gog galaxy\games\", r"\gog games\", r"\ea games\", r"\hoyoplay\games\"];
/// What lies there, or is sold there, and is no game.
const TOOLS: [&str; 11] = [
    r"\epic games\launcher\",
    r"\riot games\riot client\",
    r"\common\wallpaper_engine\",
    r"\common\aseprite\",
    r"\common\blender\",
    r"\common\obs studio\",
    r"\common\steamvr\",
    r"\common\soundpad\",
    r"\common\lossless scaling\",
    r"\common\borderless gaming\",
    r"\common\rpg maker",
];

/// Whether somebody has said of this program that it is one.
pub fn said(exe: &str, own: &[String]) -> bool {
    let exe = exe.to_lowercase();
    !exe.is_empty() && own.iter().any(|o| !o.is_empty() && exe.ends_with(&o.to_lowercase()))
}
/// `exe`: the full path. `listed`: whether Windows has it in its list of games. That alone is not enough, as it takes a browser for
/// one once a film has filled the screen.
pub fn is_game(exe: &str, listed: bool, own: &[String]) -> bool {
    if said(exe, own) {
        return true;
    }
    let exe = exe.to_lowercase().replace('/', "\\");
    let name = exe.rsplit('\\').next().unwrap_or_default();
    let name = name.strip_suffix(".exe").unwrap_or(name);
    if BROWSERS.contains(&name) || name.ends_with("launcher") || TOOLS.iter().any(|t| exe.contains(t)) {
        return false;
    }
    listed || SHELVES.iter().any(|s| exe.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn games_are_told_from_other_programs() {
        for (exe, listed) in [
            (r"D:\Steam\steamapps\common\Balatro\Balatro.exe", false),
            (r"D:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe", false),
            (r"D:\Epic Games\Games\f1\Phoenix\HogwartsLegacy.exe", false),
            (r"D:\My games\Duckov.exe", true),
            (r"C:\Java\bin\javaw.exe", true),
        ] {
            assert!(is_game(exe, listed, &[]), "{exe}");
        }
        for (exe, listed) in [
            ("", false),
            (r"C:\Program Files\WinRust\rtaskmgr-win32.exe", false),
            (r"D:\My games\Duckov.exe", false),
            // Windows lists them all the same.
            (r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe", true),
            (r"D:\Steam\steamapps\common\Delta Force\Launcher\df_launcher.exe", true),
            (r"D:\Steam\steamapps\common\Aseprite\Aseprite.exe", true),
            (r"D:\Steam\steamapps\common\wallpaper_engine\wallpaper64.exe", false),
            (r"C:\Program Files\Epic Games\Launcher\Portal\EpicGamesLauncher.exe", false),
        ] {
            assert!(!is_game(exe, listed, &[]), "{exe}");
        }
    }
    #[test]
    fn what_somebody_says_counts_more() {
        let own = [r"d:\tools\Odd.exe".to_string(), String::new()];
        assert!(is_game(r"D:\Tools\odd.exe", false, &own));
        assert!(!is_game(r"D:\Tools\other.exe", false, &own) && !said("", &own));
        assert!(is_game(r"C:\Brave\brave.exe", false, &["brave.exe".into()]));
    }
}
