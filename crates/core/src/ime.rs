//! input methods, and the signs that stand for them on the bar

/// numbers Windows knows an input method by
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Id {
    /// input processor (1) or plain keyboard (2)
    pub kind: u32,
    pub lang: u16,
    pub class: u128,
    pub profile: u128,
    /// handle of a plain keyboard, 0 for input processors
    pub layout: usize,
}
/// one way to type, as set up in Windows
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Method {
    pub id: Id,
    pub name: String,
    /// tag of its language (`ja-JP`)
    pub tag: String,
    /// its language, named in that language
    pub language: String,
}

/// input methods of the account and what the next key press writes
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub methods: Vec<Method>,
    /// position of the one in use
    pub current: Option<usize>,
    /// None: the program in front does not tell
    pub mode: Option<Mode>,
}
impl Input {
    pub fn method(&self) -> Option<&Method> {
        self.methods.get(self.current?)
    }
    /// method after this one, or before it (None: the one in use; the last and the first are neighbours)
    pub fn next(&self, from: Option<Id>, back: bool) -> Option<Id> {
        let last = self.methods.len().checked_sub(1)?;
        let at = from.and_then(|id| self.methods.iter().position(|m| m.id == id)).or(self.current);
        let to = match at {
            Some(i) if !back && i < last => i + 1,
            Some(i) if back && i > 0 => i - 1,
            _ if back => last,
            _ => 0,
        };
        Some(self.methods[to].id)
    }
    /// whether there is anything to choose or to tell apart
    pub fn matters(&self) -> bool {
        self.methods.len() > 1 || self.methods.iter().any(|m| has_modes(m.id.lang))
    }
    /// signs of the language and of the mode, those that tell something
    pub fn signs(&self) -> (Option<String>, Option<&'static str>) {
        let Some(m) = self.method() else { return (None, None) };
        let mode = self.mode.and_then(|x| mode(m.id.lang, x));
        let choice = self.methods.len() > 1 || mode.is_none();
        (choice.then(|| language(m.id.lang, &m.tag)), mode)
    }
    /// ways to write and which one is on: signs of the language, letters (None: there is only one)
    pub fn modes(&self) -> Option<[(&'static str, bool); 2]> {
        let lang = self.method()?.id.lang;
        let (own, letters) = match self.mode {
            Some(m) if m.native() => (Some(m), None),
            m => (None, m),
        };
        let usual = Mode { open: true, conversion: NATIVE | FULL_SHAPE };
        Some([(mode(lang, own.unwrap_or(usual))?, own.is_some()), (mode(lang, letters.unwrap_or_default())?, letters.is_some())])
    }
}

/// method in use: the active one, unless the window in front types in another language
pub fn current(methods: &[Method], active: Option<Id>, front: Option<u16>) -> Option<usize> {
    let active = methods.iter().position(|m| Some(m.id) == active);
    match active {
        Some(i) if front.is_none_or(|l| methods[i].id.lang == l) => Some(i),
        _ => methods.iter().position(|m| Some(m.id.lang) == front).or(active),
    }
}

/// where the registry keeps the name of a plain keyboard
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// under this number (`00000409`)
    Key(u16),
    /// under the number with this `Layout Id`
    Variant(u16),
}
pub fn keyboard(layout: usize) -> Keyboard {
    // The upper half of the handle: the number itself, or 0xf and a variant
    let device = (layout >> 16) as u16;
    if device >> 12 == 0xf {
        Keyboard::Variant(device & 0xfff)
    } else {
        Keyboard::Key(device)
    }
}

/// how an input method writes at the moment
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mode {
    pub open: bool,
    /// bits of the conversion mode (`IME_CMODE_*`)
    pub conversion: u32,
}
const NATIVE: u32 = 1;
const KATAKANA: u32 = 2;
const FULL_SHAPE: u32 = 8;
impl Mode {
    /// whether it writes signs of the language, not letters
    pub fn native(self) -> bool {
        self.open && self.conversion & NATIVE != 0
    }
    /// conversion bits that write signs of the language again
    pub fn to_native(self, lang: u16) -> u32 {
        // Japanese without the full shape would be half-width katakana
        self.conversion | NATIVE | if script(lang) == Some(Script::Japanese) { FULL_SHAPE } else { 0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Japanese,
    Traditional,
    Simplified,
    Korean,
}
/// scripts that are typed through letters first, by the language number of Windows
fn script(lang: u16) -> Option<Script> {
    // The low ten bits are the language, the rest is the region
    match (lang & 0x3ff, lang >> 10) {
        (0x11, _) => Some(Script::Japanese),
        (0x12, _) => Some(Script::Korean),
        // Taiwan, Hong Kong, Macao, and Chinese in general as 0x7c04
        (0x04, 1 | 3 | 5 | 31) => Some(Script::Traditional),
        (0x04, _) => Some(Script::Simplified),
        _ => None,
    }
}

/// whether this language switches between its own signs and letters
pub fn has_modes(lang: u16) -> bool {
    script(lang).is_some()
}

/// short name of a language (`EN` for `en-US`)
pub fn language(lang: u16, tag: &str) -> String {
    match script(lang) {
        Some(Script::Japanese) => "日".into(),
        Some(Script::Traditional) => "繁".into(),
        Some(Script::Simplified) => "简".into(),
        Some(Script::Korean) => "한".into(),
        None => tag.split('-').next().unwrap_or_default().to_uppercase(),
    }
}

/// what the next key press writes: signs of the language or letters
pub fn mode(lang: u16, m: Mode) -> Option<&'static str> {
    let has = |bit| m.conversion & bit != 0;
    Some(match script(lang)? {
        Script::Japanese if m.native() && has(KATAKANA) => {
            if has(FULL_SHAPE) {
                "ア"
            } else {
                "ｱ"
            }
        }
        Script::Japanese if m.native() => "あ",
        Script::Japanese if m.open && has(FULL_SHAPE) => "Ａ",
        Script::Traditional | Script::Simplified if m.native() => "中",
        Script::Traditional | Script::Simplified => "英",
        Script::Korean if m.native() => "가",
        Script::Japanese | Script::Korean => "A",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const JAPAN: u16 = 0x0411;
    const TAIWAN: u16 = 0x0404;
    const CHINA: u16 = 0x0804;
    const KOREA: u16 = 0x0412;
    const US: u16 = 0x0409;
    const POLAND: u16 = 0x0415;

    fn on(conversion: u32) -> Mode {
        Mode { open: true, conversion }
    }
    fn method(lang: u16, profile: u128) -> Method {
        Method { id: Id { kind: 1, lang, class: 7, profile, layout: 0 }, ..Default::default() }
    }
    fn input(langs: &[u16], current: usize) -> Input {
        Input { methods: langs.iter().map(|l| method(*l, 0)).collect(), current: Some(current), mode: Some(on(9)) }
    }

    #[test]
    fn languages_have_a_short_name() {
        assert_eq!([JAPAN, TAIWAN, CHINA, KOREA].map(|l| language(l, "")), ["日", "繁", "简", "한"]);
        assert_eq!([0x0c04, 0x1404, 0x1004].map(|l| language(l, "")), ["繁", "繁", "简"], "Hong Kong, Macao, Singapore");
        assert_eq!([language(US, "en-US"), language(POLAND, "pl"), language(0x0464, "fil-PH")], ["EN", "PL", "FIL"]);
    }
    #[test]
    fn a_japanese_mode_is_shown_by_its_letters() {
        // Hiragana, katakana, half-width katakana, full-width letters, half-width letters
        assert_eq!([0x19, 0x1b, 0x13, 0x18, 0x10].map(|c| mode(JAPAN, on(c)).unwrap()), ["あ", "ア", "ｱ", "Ａ", "A"]);
        assert_eq!(mode(JAPAN, Mode { open: false, conversion: 0x19 }), Some("A"), "switched off, whatever it remembers");
    }
    #[test]
    fn chinese_and_korean_switch_between_two() {
        for lang in [TAIWAN, CHINA] {
            assert_eq!([on(0x401), on(0x400), Mode::default()].map(|m| mode(lang, m).unwrap()), ["中", "英", "英"]);
        }
        assert_eq!([on(1), on(0)].map(|m| mode(KOREA, m).unwrap()), ["가", "A"]);
    }
    #[test]
    fn plain_keyboards_have_no_mode() {
        assert_eq!(mode(US, on(1)), None);
        assert!(has_modes(JAPAN) && !has_modes(US));
    }
    #[test]
    fn letters_turn_back_into_signs_of_the_language() {
        for (lang, letters, sign) in [(JAPAN, 0x10, "あ"), (JAPAN, 0, "あ"), (TAIWAN, 0x400, "中"), (CHINA, 0, "中"), (KOREA, 0, "가")] {
            assert!(!on(letters).native());
            assert_eq!(mode(lang, on(on(letters).to_native(lang))), Some(sign), "{lang:x} from {letters:x}");
        }
        assert_eq!(on(0x1b).to_native(JAPAN), 0x1b, "katakana stays katakana");
    }

    #[test]
    fn a_sign_is_shown_where_it_tells_something() {
        assert!(!Input::default().matters());
        assert!(!input(&[US], 0).matters(), "one plain keyboard");
        assert!(input(&[JAPAN], 0).matters(), "one with modes");
        assert!(input(&[US, POLAND], 0).matters(), "two to choose from");
    }
    #[test]
    fn the_language_is_only_told_with_a_choice() {
        let one = input(&[JAPAN], 0);
        assert_eq!(one.signs(), (None, Some("あ")));
        let two = input(&[JAPAN, TAIWAN], 1);
        assert_eq!(two.signs(), (Some("繁".into()), Some("中")));
        let mut plain = input(&[JAPAN, US], 1);
        plain.methods[1].tag = "en-US".into();
        assert_eq!(plain.signs(), (Some("EN".into()), None));
    }
    #[test]
    fn a_silent_program_leaves_the_language() {
        for langs in [&[JAPAN, TAIWAN][..], &[JAPAN]] {
            let i = Input { mode: None, ..input(langs, 0) };
            assert_eq!(i.signs(), (Some("日".into()), None));
            assert_eq!(i.modes(), Some([("あ", false), ("A", false)]), "neither is known to be on");
        }
    }
    #[test]
    fn both_ways_to_write_are_offered() {
        let modes = |lang, m| Input { mode: Some(m), ..input(&[lang], 0) }.modes();
        assert_eq!(modes(JAPAN, on(0x19)), Some([("あ", true), ("A", false)]));
        assert_eq!(modes(JAPAN, on(0x1b)), Some([("ア", true), ("A", false)]), "katakana is on, not hiragana");
        assert_eq!(modes(JAPAN, on(0x18)), Some([("あ", false), ("Ａ", true)]), "full-width letters");
        assert_eq!(modes(TAIWAN, Mode::default()), Some([("中", false), ("英", true)]));
        assert_eq!(modes(KOREA, on(1)), Some([("가", true), ("A", false)]));
        assert_eq!(modes(US, on(1)), None, "a plain keyboard has no choice");
    }
    #[test]
    fn the_window_in_front_decides_the_method() {
        let all = [method(JAPAN, 1), method(TAIWAN, 1), method(TAIWAN, 2)];
        let find = |active: usize, front| current(&all, Some(all[active].id), front);
        assert_eq!(find(2, Some(TAIWAN)), Some(2), "the second one of a language");
        assert_eq!(find(2, Some(JAPAN)), Some(0), "every window with its own language");
        assert_eq!(find(2, None), Some(2), "a console does not tell its language");
        assert_eq!(find(2, Some(US)), Some(2), "a language without a method");
        assert_eq!(current(&all, None, Some(TAIWAN)), Some(1), "none active: the first one of the language");
        assert_eq!(current(&all, None, None), None);
    }
    #[test]
    fn the_next_method_goes_around() {
        let all = input(&[JAPAN, TAIWAN, US], 1);
        let lang = |from: Option<usize>, back| all.next(from.map(|i| all.methods[i].id), back).unwrap().lang;
        assert_eq!([lang(None, false), lang(None, true)], [US, JAPAN], "from the one in use");
        assert_eq!([lang(Some(0), false), lang(Some(2), false)], [TAIWAN, JAPAN]);
        assert_eq!([lang(Some(2), true), lang(Some(0), true)], [TAIWAN, US]);
        let gone = Some(method(KOREA, 0).id);
        assert_eq!(all.next(gone, false).unwrap().lang, US, "one that is no longer there");
        let unknown = Input { current: None, ..all.clone() };
        assert_eq!([false, true].map(|back| unknown.next(None, back).unwrap().lang), [JAPAN, US], "none in use");
        assert_eq!(Input::default().next(None, false), None);
    }
    #[test]
    fn keyboards_are_named_by_number_or_variant() {
        assert_eq!(keyboard(0x0409_0409), Keyboard::Key(0x0409));
        assert_eq!(keyboard(0x0407_0409), Keyboard::Key(0x0407), "a German keyboard for English");
        assert_eq!(keyboard(0xf002_0409), Keyboard::Variant(2), "Dvorak");
        assert_eq!(keyboard(0xffff_ffff_f002_0409), Keyboard::Variant(2), "handles keep their sign on 64 bits");
    }
}
