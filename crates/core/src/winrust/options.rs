//! The settings WinRust keeps in small files of its own, which its programs read again when they change. A value nobody here knows
//! belongs to a newer version: then the setting is not shown, and nothing is written over it.
use crate::color::{Color, Palette};
use std::collections::BTreeMap;

/// What its programs look like: the name in its file, and for people.
pub const STYLES: [(&str, &str); 15] = [
    ("normal", "Normal"),
    ("terminal", "Terminal"),
    ("dock", "Floating dock"),
    ("tiling", "Tiling"),
    ("road", "White road"),
    ("ruby", "Ruby"),
    ("win98", "Windows 98"),
    ("win7", "Windows 7"),
    ("win7-dark", "Windows 7 dark"),
    ("win11-light", "Windows 11 light"),
    ("win11-dark", "Windows 11 dark"),
    ("oxid", "Oxid"),
    ("sakura", "Sakura"),
    ("lagoon", "Lagoon"),
    ("caelestia", "Caelestia"),
];
/// The colours the normal style can have instead of its own.
pub const COLOURS: [&str; 6] = ["Its own", "Matrix", "Glacier", "Amber", "Iris", "Clay"];
/// Two looks, of which Windows chooses one as it is light or dark. Its own styles begin with a tab there.
const BOTH: &str = "light=\twin11-light\ndark=\twin11-dark\n";
const NEITHER: &str = "light=\ndark=\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Light or dark, like Windows.
    Windows,
    /// One of [`STYLES`].
    Fixed(usize),
}
/// What the normal style is drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Air {
    /// One of [`COLOURS`].
    pub colours: u16,
    pub scenery: bool,
    /// In percent.
    pub transparency: u16,
    pub grain: u16,
}
impl Default for Air {
    fn default() -> Air {
        Air { colours: 0, scenery: true, transparency: 0, grain: 25 }
    }
}
/// The settings of its task manager that are in its file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Task {
    /// Light, dark, like Windows.
    pub theme: Option<u16>,
    pub tray: Option<bool>,
    pub ask: Option<bool>,
    /// High, normal, low, paused.
    pub speed: Option<u16>,
}

/// Everything that can be changed here. What is `None` is not shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub style: Option<Style>,
    pub air: Option<Air>,
    /// As the style has them, round, square.
    pub corners: Option<u16>,
    /// One of three sets.
    pub icons: Option<u16>,
    pub task: Task,
    /// It writes its settings down again when it ends, so they cannot be changed meanwhile.
    pub task_runs: bool,
    /// What its search leaves out, as it stands in the file.
    pub left_out: Option<Vec<String>>,
    /// Its programs that are installed: their names and where they are.
    pub programs: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Style(Style),
    Colours(u16),
    Scenery(bool),
    Transparency(u16),
    Grain(u16),
    Corners(u16),
    Icons(u16),
    TaskTheme(u16),
    TaskTray(bool),
    TaskAsk(bool),
    TaskSpeed(u16),
    LeaveOut(String),
    /// Look there again.
    TakeBack(String),
}

/// Its files, by who they are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Style,
    Looks,
    Corners,
    Icons,
    Air,
    LeftOut,
    Task,
    Colours,
    Font,
}
impl File {
    /// Under `%ProgramData%\WinRust` if they are for all users, otherwise under `%APPDATA%`.
    pub fn place(self) -> (bool, &'static str) {
        match self {
            File::Style => (true, r"WinRust\style.txt"),
            File::Looks => (true, r"WinRust\windows-looks.txt"),
            File::Corners => (true, r"WinRust\corners.txt"),
            File::Icons => (true, r"WinRust\icons.txt"),
            File::Colours => (true, r"WinRust\colors.txt"),
            File::Font => (true, r"WinRust\ui-font.txt"),
            File::Air => (false, r"WinRust\atmosphere.txt"),
            File::LeftOut => (false, r"WinRust\search-exclude.txt"),
            File::Task => (false, r"rtaskmgr\settings.ini"),
        }
    }
}

/// The files as they were, by name; `None` for one that was not there.
pub type Before = BTreeMap<String, Option<String>>;
pub fn before(text: &str) -> Option<Before> {
    serde_json::from_str(text).ok()
}
pub fn before_text(b: &Before) -> String {
    serde_json::to_string(b).unwrap_or_default()
}

/// What makes its programs look like ours.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub palette: Palette,
    pub font: String,
}
impl Look {
    /// The files that hold how it looks. All of them are put back when it shall look like itself again.
    pub const FILES: [File; 6] = [File::Style, File::Looks, File::Air, File::Corners, File::Colours, File::Font];
    /// What is in one of them then, from what is in it now. Nothing shines through there, so what is faint here is mixed with
    /// what lies below.
    pub fn write(&self, f: File, now: &str) -> String {
        let p = &self.palette;
        let on = |c: Color| p.solid.mix(c.alpha(1.0), c.a).hex()[1..].to_uppercase();
        match f {
            // The one for light has white cards, and the other ones a little lighter than the ground.
            File::Style => if p.dark { "normal" } else { "win11-light" }.into(),
            File::Looks => if now.is_empty() { "" } else { NEITHER }.into(),
            File::Air => with(now, "theme", "0"),
            File::Corners => "round".into(),
            File::Font => self.font.clone(),
            File::Colours => {
                let all = [("bg", p.solid), ("line", p.line), ("hover", p.glow), ("active", p.track), ("accent", p.accent), ("text", p.text), ("dim", p.dim)];
                all.iter().map(|(k, c)| format!("{k}={}\n", on(*c))).collect()
            }
            _ => now.into(),
        }
    }
}

fn clean(t: &str) -> &str {
    t.trim_start_matches('\u{feff}')
}
/// The last value of that name counts, as it does for WinRust.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    clean(text).lines().filter_map(|l| l.trim().split_once('=')).rfind(|(k, _)| *k == key).map(|(_, v)| v)
}
/// The same text with another value. Everything else stays, also what nobody here understands.
fn with(text: &str, key: &str, to: &str) -> String {
    let (mut out, mut done) = (String::new(), false);
    for l in clean(text).lines() {
        if l.trim().split_once('=').is_some_and(|(k, _)| k == key) {
            if !std::mem::replace(&mut done, true) {
                out += &format!("{key}={to}\n");
            }
        } else {
            out += &format!("{l}\n");
        }
    }
    if !done {
        out += &format!("{key}={to}\n");
    }
    out
}

pub fn air(text: &str) -> Option<Air> {
    let of = |key: &str, usual: u16, most: u16| match value(text, key) {
        None => Some(usual),
        Some(v) => v.parse().ok().filter(|v| *v <= most),
    };
    let scenery = value(text, "scenery").map_or(Some(true), |v| v.parse().ok())?;
    Some(Air { colours: of("theme", 0, COLOURS.len() as u16 - 1)?, scenery, transparency: of("transparency", 0, 35)?, grain: of("grain", 25, 500)? })
}
/// `looks`: the pair for light and dark, which comes first if there is one.
pub fn style(text: &str, looks: &str) -> Option<Style> {
    let set = |k| value(looks, k).is_some_and(|v| !v.is_empty());
    if set("light") && set("dark") {
        // Another pair was put together in WinRust itself, and would be lost.
        return (["light", "dark"].map(|k| value(looks, k)) == ["light", "dark"].map(|k| value(BOTH, k))).then_some(Style::Windows);
    }
    let name = clean(text).trim();
    if name.is_empty() {
        return Some(Style::Fixed(0));
    }
    STYLES.iter().position(|s| s.0.eq_ignore_ascii_case(name)).map(Style::Fixed)
}
const CORNERS: [&str; 3] = ["", "round", "square"];
pub fn corners(text: &str) -> Option<u16> {
    CORNERS.iter().position(|c| *c == clean(text).trim()).map(|n| n as u16)
}
/// Without the file it is the last one.
const ICONS: [&str; 3] = ["a", "b", "c"];
pub fn icons(text: &str) -> Option<u16> {
    match clean(text).trim() {
        "" => Some(2),
        t => ICONS.iter().position(|c| *c == t).map(|n| n as u16),
    }
}
pub fn task(text: &str) -> Task {
    let number = |k, most| value(text, k)?.parse().ok().filter(|v: &u16| *v <= most);
    let yes = |k| number(k, 1).map(|v| v == 1);
    Task { theme: number("theme", 2), tray: yes("to_tray"), ask: yes("askend"), speed: number("speed", 3) }
}
/// The lines that leave something out, as they were written.
pub fn without(text: &str) -> Vec<String> {
    clean(text).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(String::from).collect()
}
/// What somebody typed or pasted, as a line for that file: a folder, or the name of one wherever it is. No wildcards, which it does not know.
pub fn folder(typed: &str) -> Option<String> {
    let t = typed.trim().trim_matches('"').trim().replace('/', "\\");
    let t = t.trim_end_matches('\\');
    let rest = match t.as_bytes() {
        [d, b':', ..] if d.is_ascii_alphabetic() => &t[2..],
        _ => t,
    };
    // A drive alone would hide all of it, which hardly anybody means.
    let fits = !rest.trim_matches('\\').is_empty() && !t.starts_with('#') && !rest.contains([':', '*', '?', '<', '>', '|', '"']) && !t.contains(char::is_control);
    fits.then(|| t.to_string())
}

impl Change {
    /// The file this is in.
    pub fn file(&self) -> File {
        match self {
            Change::Style(Style::Windows) => File::Looks,
            Change::Style(_) => File::Style,
            Change::Colours(_) | Change::Scenery(_) | Change::Transparency(_) | Change::Grain(_) => File::Air,
            Change::Corners(_) => File::Corners,
            Change::Icons(_) => File::Icons,
            Change::TaskTheme(_) | Change::TaskTray(_) | Change::TaskAsk(_) | Change::TaskSpeed(_) => File::Task,
            Change::LeaveOut(_) | Change::TakeBack(_) => File::LeftOut,
        }
    }
    /// What is in that file afterwards. `None` if what it says is from a version nobody here knows.
    pub fn write(&self, text: &str) -> Option<String> {
        let paint = |k, v: &dyn std::fmt::Display| air(text).map(|_| with(text, k, &v.to_string()));
        // Only what it has written itself: another version may mean something else by it, or have no such thing.
        let change = |known: bool, k, v: u16| known.then(|| with(text, k, &v.to_string()));
        let now = task(text);
        Some(match self {
            Change::Style(Style::Windows) => BOTH.into(),
            Change::Style(Style::Fixed(n)) => STYLES.get(*n)?.0.into(),
            Change::Colours(v) => paint("theme", v)?,
            Change::Scenery(v) => paint("scenery", v)?,
            Change::Transparency(v) => paint("transparency", v)?,
            Change::Grain(v) => paint("grain", v)?,
            Change::Corners(v) => corners(text).and(CORNERS.get(*v as usize))?.to_string(),
            Change::Icons(v) => icons(text).and(ICONS.get(*v as usize))?.to_string(),
            Change::TaskTheme(v) => change(now.theme.is_some(), "theme", *v)?,
            // Otherwise it would ask what closing means the first time.
            Change::TaskTray(v) => with(&change(now.tray.is_some(), "to_tray", *v as u16)?, "tray_asked", "1"),
            Change::TaskAsk(v) => change(now.ask.is_some(), "askend", *v as u16)?,
            Change::TaskSpeed(v) => change(now.speed.is_some(), "speed", *v)?,
            Change::LeaveOut(f) => {
                let gap = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
                let has = without(text).iter().any(|l| l.eq_ignore_ascii_case(f));
                if has {
                    text.into()
                } else {
                    format!("{text}{gap}{f}\n")
                }
            }
            Change::TakeBack(f) => text.split_inclusive('\n').filter(|l| clean(l).trim() != f).collect(),
        })
    }
    /// A style of its own only counts without the pair for light and dark.
    pub fn also(&self) -> Option<(File, &'static str)> {
        matches!(self, Change::Style(Style::Fixed(_))).then_some((File::Looks, NEITHER))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_can_look_like_us() {
        let l = |dark| Look { palette: Palette::new(dark, crate::color::rgb(0x7aa2f7), 0.7), font: "Segoe UI Variable Text".into() };
        let (dark, light) = (l(true), l(false));
        assert_eq!((dark.write(File::Style, "ruby"), light.write(File::Style, "")), ("normal".into(), "win11-light".into()));
        assert_eq!((style("normal", &dark.write(File::Looks, BOTH)), dark.write(File::Looks, "")), (Some(Style::Fixed(0)), String::new()));
        assert_eq!(air(&dark.write(File::Air, "theme=3\ngrain=100\n")), Some(Air { colours: 0, grain: 100, ..Default::default() }));
        for l in [dark, light] {
            let text = l.write(File::Colours, "");
            let of = |k| crate::color::Color::parse(value(&text, k).unwrap()).unwrap();
            assert_eq!(text.lines().count(), 7);
            assert!(of("text").contrast(of("bg")) > 7.0 && of("dim").contrast(of("bg")) > 4.5 && of("line") != of("bg"), "{text}");
        }
    }
    const TASK: &str = "view=3\nx=-8\nto_tray=0\ntray_asked=0\ntheme=2\naskend=1\nspeed=1\nrule=a.exe|5|3|lower|0\ncolw=10:320,342,0\n";

    #[test]
    fn reads_what_winrust_writes() {
        assert_eq!(air("theme=2\nscenery=true\ntransparency=0\ngrain=25\n"), Some(Air { colours: 2, ..Default::default() }));
        assert_eq!((air(""), air("\u{feff}grain=500\r\n")), (Some(Air::default()), Some(Air { grain: 500, ..Default::default() })));
        assert_eq!(task(TASK), Task { theme: Some(2), tray: Some(false), ask: Some(true), speed: Some(1) });
        assert_eq!((style("normal", ""), style("", NEITHER), style(" WIN7-dark\r\n", "")), (Some(Style::Fixed(0)), Some(Style::Fixed(0)), Some(Style::Fixed(8))));
        assert_eq!((style("ruby", BOTH), style("ruby", "light=\twin7\ndark=Mine\n")), (Some(Style::Windows), None));
        assert_eq!((corners(""), corners("square\n"), icons(""), icons("a")), (Some(0), Some(2), Some(2), Some(0)));
    }
    #[test]
    fn leaves_alone_what_it_does_not_know() {
        for t in ["theme=6", "transparency=36", "grain=501", "grain=x", "scenery=1"] {
            assert_eq!((air(t), Change::Grain(0).write(t)), (None, None), "{t}");
        }
        assert_eq!((style("neon", ""), corners("oval"), icons("d")), (None, None, None));
        assert_eq!((Change::Corners(1).write("oval"), Change::Icons(1).write("d")), (None, None));
        // Its task manager has not been started yet, or calls it something else now.
        for t in ["", "look=2\n", "theme=9\n"] {
            assert_eq!(Change::TaskTheme(1).write(t), None, "{t}");
        }
    }
    #[test]
    fn changes_one_value_and_keeps_the_rest() {
        assert_eq!(Change::TaskSpeed(2).write(TASK).unwrap(), TASK.replace("speed=1", "speed=2"));
        assert_eq!(Change::TaskTray(true).write(TASK).unwrap(), TASK.replace("to_tray=0", "to_tray=1").replace("tray_asked=0", "tray_asked=1"));
        assert_eq!(Change::Transparency(20).write("theme=2\r\nnew=1\r\n").unwrap(), "theme=2\nnew=1\ntransparency=20\n");
        assert_eq!(Change::Scenery(false).write("").unwrap(), "scenery=false\n");
    }
    #[test]
    fn what_was_changed_is_what_is_read() {
        for n in 0..COLOURS.len() as u16 {
            assert_eq!(air(&Change::Colours(n).write("").unwrap()).unwrap().colours, n);
        }
        for n in 0..STYLES.len() {
            let c = Change::Style(Style::Fixed(n));
            assert_eq!(style(&c.write("ruby").unwrap(), c.also().unwrap().1), Some(Style::Fixed(n)));
        }
        let c = Change::Style(Style::Windows);
        assert_eq!((c.file(), style("ruby", &c.write("").unwrap()), c.also()), (File::Looks, Some(Style::Windows), None));
        for n in 0..3 {
            assert_eq!((corners(&Change::Corners(n).write("").unwrap()), icons(&Change::Icons(n).write("").unwrap())), (Some(n), Some(n)));
        }
    }
    #[test]
    fn folders_to_leave_out() {
        let file = "# mine\nnode_modules\r\nD:\\Builds";
        assert_eq!(without(file), ["node_modules", "D:\\Builds"]);
        let more = Change::LeaveOut("E:\\Old".into()).write(file).unwrap();
        assert_eq!(more, format!("{file}\nE:\\Old\n"));
        assert_eq!(Change::LeaveOut("d:\\builds".into()).write(file).unwrap(), file, "it is there already");
        assert_eq!(Change::TakeBack("node_modules".into()).write(file).unwrap(), "# mine\nD:\\Builds");
        assert_eq!(folder(" \"D:/Work/old/\" ").as_deref(), Some("D:\\Work\\old"));
        assert_eq!(folder("node_modules").as_deref(), Some("node_modules"));
        for no in ["", "  ", "\\", "D:", "D:\\", "#x", "*.txt", "a\nb", "https://x.y"] {
            assert_eq!(folder(no), None, "{no}");
        }
    }
}
