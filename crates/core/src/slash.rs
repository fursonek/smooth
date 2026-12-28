//! Words after a slash in the search: `/w` shows the weather there, `/vol 40` sets the volume, and `/` alone lists them all.
//! The slash keeps them apart from the names of apps, so `/m` can be the music while `m` finds what begins with it.

/// What a word stands for. Those up to `Settings` show something in the search, the others do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Word {
    Music,
    Sound,
    Weather,
    Calendar,
    Todo,
    Timer,
    Notes,
    Clips,
    Limits,
    Agents,
    Github,
    ScreenTime,
    Quick,
    Wifi,
    Bluetooth,
    Power,
    Cpu,
    Memory,
    Disks,
    Network,
    Tray,
    Wallpaper,
    Settings,
    Play,
    Next,
    Previous,
    Mute,
    Add,
    Focus,
    Stop,
    Quiet,
    Clear,
    Code,
    Brightness,
    Dark,
    Light,
    Efficiency,
    Balanced,
    Performance,
}

/// Where a word stands in the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Sound,
    Day,
    Work,
    Computer,
}
impl Group {
    pub const ALL: [Group; 4] = [Group::Sound, Group::Day, Group::Work, Group::Computer];
    /// In English, for `tr`.
    pub fn name(self) -> &'static str {
        match self {
            Group::Sound => "Music and sound",
            Group::Day => "Your day",
            Group::Work => "Work",
            Group::Computer => "This computer",
        }
    }
}

pub struct Entry {
    pub is: Word,
    pub word: &'static str,
    /// Quicker to type; empty when the word is short enough.
    pub short: &'static str,
    /// What may follow, as an example.
    pub example: &'static str,
    /// In English, for `tr`.
    pub name: &'static str,
    pub group: Group,
}

const fn e(is: Word, group: Group, word: &'static str, short: &'static str, example: &'static str, name: &'static str) -> Entry {
    Entry { is, word, short, example, name, group }
}

pub static ALL: &[Entry] = &[
    e(Word::Music, Group::Sound, "music", "m", "", "Music"),
    e(Word::Play, Group::Sound, "play", "pp", "", "Play or pause"),
    e(Word::Next, Group::Sound, "next", "nx", "", "Next"),
    e(Word::Previous, Group::Sound, "prev", "pv", "", "Previous"),
    e(Word::Sound, Group::Sound, "vol", "v", "40", "Volume"),
    e(Word::Mute, Group::Sound, "mute", "mu", "", "Mute"),
    e(Word::Weather, Group::Day, "weather", "w", "", "Weather"),
    e(Word::Calendar, Group::Day, "calendar", "cal", "", "Calendar"),
    e(Word::Add, Group::Day, "add", "", "dentist 3pm tomorrow", "Add an appointment"),
    e(Word::Todo, Group::Day, "todo", "t", "buy milk", "To do"),
    e(Word::Timer, Group::Day, "timer", "tm", "10", "Timer"),
    e(Word::Stop, Group::Day, "stop", "", "", "Stop the timer"),
    e(Word::Focus, Group::Day, "focus", "f", "", "Focus"),
    e(Word::Notes, Group::Day, "notifications", "n", "", "Notifications"),
    e(Word::Quiet, Group::Day, "dnd", "", "", "Do not disturb"),
    e(Word::Clear, Group::Day, "clear", "", "", "Clear the notifications"),
    e(Word::Code, Group::Day, "code", "", "", "Copy the login code"),
    e(Word::Clips, Group::Work, "clipboard", "c", "words", "Clipboard"),
    e(Word::Limits, Group::Work, "limits", "l", "", "AI limits"),
    e(Word::Agents, Group::Work, "agents", "a", "", "Agents"),
    e(Word::Github, Group::Work, "github", "g", "", "GitHub"),
    e(Word::ScreenTime, Group::Work, "screentime", "st", "", "Screen time"),
    e(Word::Settings, Group::Work, "settings", "s", "", "Settings"),
    e(Word::Quick, Group::Computer, "quick", "q", "", "Quick settings"),
    e(Word::Wifi, Group::Computer, "wifi", "wf", "off", "Wi-Fi"),
    e(Word::Bluetooth, Group::Computer, "bluetooth", "bt", "off", "Bluetooth"),
    e(Word::Brightness, Group::Computer, "bright", "br", "60", "Brightness"),
    e(Word::Dark, Group::Computer, "dark", "", "", "Dark"),
    e(Word::Light, Group::Computer, "light", "", "", "Light"),
    e(Word::Power, Group::Computer, "power", "p", "", "Power"),
    e(Word::Efficiency, Group::Computer, "eco", "", "", "Efficiency"),
    e(Word::Balanced, Group::Computer, "balanced", "", "", "Balanced"),
    e(Word::Performance, Group::Computer, "fast", "", "", "Performance"),
    e(Word::Cpu, Group::Computer, "cpu", "", "", "Processor"),
    e(Word::Memory, Group::Computer, "memory", "ram", "", "Memory"),
    e(Word::Disks, Group::Computer, "disks", "d", "", "Disks"),
    e(Word::Network, Group::Computer, "network", "net", "", "Network"),
    e(Word::Tray, Group::Computer, "tray", "", "", "Apps in the background"),
    e(Word::Wallpaper, Group::Computer, "wallpaper", "wp", "", "Wallpaper"),
];

impl Word {
    /// Whether it shows something in the search, instead of doing something.
    pub fn shows(self) -> bool {
        self as usize <= Word::Settings as usize
    }
    pub fn entry(self) -> &'static Entry {
        ALL.iter().find(|e| e.is == self).expect("every word is in the list")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed<'a> {
    /// A word that is complete, and what follows it.
    Word(Word, &'a str),
    /// The beginning of one, or its name in the user's language; empty after the slash alone.
    Part(&'a str),
}

/// What stands after a leading slash, or the wide one of Chinese and Japanese keyboards. `None`: this is an ordinary search.
pub fn typed(query: &str) -> Option<Typed<'_>> {
    let rest = query.trim_start().strip_prefix(['/', '／'])?;
    let (head, arg) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let same = |w: &str| !w.is_empty() && w.eq_ignore_ascii_case(head);
    Some(ALL.iter().find(|e| same(e.word) || same(e.short)).map_or(Typed::Part(rest.trim()), |e| Typed::Word(e.is, arg.trim())))
}

/// `40`, `40%`, `+10` or `-10`: a level from 0 to 1, given where it stands now.
pub fn level(arg: &str, now: f32) -> Option<f32> {
    let n = arg.trim().trim_end_matches('%').trim_end();
    let by = n.starts_with(['+', '-']);
    let digits = n.trim_start_matches(['+', '-']);
    let v = digits.parse::<u16>().ok().filter(|_| digits.len() <= 3 && n.len() - digits.len() <= 1)? as f32 / 100.0;
    Some(if by { now + if n.starts_with('-') { -v } else { v } } else { v }.clamp(0.0, 1.0))
}

/// `on` or `off`.
pub fn switch(arg: &str) -> Option<bool> {
    let is = |w: &str| arg.trim().eq_ignore_ascii_case(w);
    if is("on") {
        Some(true)
    } else {
        is("off").then_some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn every_word_is_there_once() {
        let mut said = HashSet::new();
        for e in ALL {
            assert!(said.insert(e.word) && (e.short.is_empty() || said.insert(e.short)), "{} is used twice", e.word);
            assert!(e.word.chars().chain(e.short.chars()).all(|c| c.is_ascii_lowercase()) && e.short.len() < e.word.len(), "{}", e.word);
            assert!(std::ptr::eq(e.is.entry(), e));
        }
        assert_eq!(ALL.len(), Word::Performance as usize + 1);
        assert_eq!(ALL.iter().map(|e| e.is).collect::<HashSet<_>>().len(), ALL.len());
    }
    #[test]
    fn a_word_is_known_when_it_is_complete() {
        assert_eq!(typed("/w"), Some(Typed::Word(Word::Weather, "")));
        assert_eq!(typed(" /VOL  40 "), Some(Typed::Word(Word::Sound, "40")));
        assert_eq!(typed("／todo buy  milk"), Some(Typed::Word(Word::Todo, "buy  milk")));
        assert_eq!(typed("/t"), Some(Typed::Word(Word::Todo, "")));
        assert_eq!((typed("/"), typed("/we"), typed("/музыка")), (Some(Typed::Part("")), Some(Typed::Part("we")), Some(Typed::Part("музыка"))));
        assert_eq!((typed(""), typed("w"), typed("a/b"), typed("weather")), (None, None, None, None));
    }
    #[test]
    fn levels_are_set_or_changed() {
        for (arg, want) in [("40", 0.4), ("40%", 0.4), ("100", 1.0), ("250", 1.0), ("0", 0.0), ("+10", 0.6), ("-10", 0.4), ("-90", 0.0), ("+90 %", 1.0)] {
            assert!((level(arg, 0.5).unwrap() - want).abs() < 1e-4, "{arg}");
        }
        for arg in ["", "%", "+", "a", "4 0", "--10", "+-1", "1000", "1.5", "-", "٤"] {
            assert_eq!(level(arg, 0.5), None, "{arg}");
        }
        assert_eq!((switch("on"), switch(" OFF "), switch(""), switch("one")), (Some(true), Some(false), None, None));
    }
}
