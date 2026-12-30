//! Pure model for the built-in focus-free touch keyboard: QWERTY, AZERTY and QWERTZ layouts,
//! number/symbol layers, shift/caps state machine, and multilingual long-press accents.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyMap {
    #[default]
    Qwerty,
    Azerty,
    Qwertz,
}

impl KeyMap {
    /// Choose a sensible default layout from the active Windows keyboard language code (e.g. `"fr"`, `"de"`).
    pub fn for_language(lang: &str) -> Self {
        match lang.to_ascii_lowercase().as_str() {
            "fr" => Self::Azerty,
            "de" => Self::Qwertz,
            _ => Self::Qwerty,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Qwerty => Self::Azerty,
            Self::Azerty => Self::Qwertz,
            Self::Qwertz => Self::Qwerty,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Qwerty => "QWERTY",
            Self::Azerty => "AZERTY",
            Self::Qwertz => "QWERTZ",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyLayer {
    #[default]
    Letters,
    Numbers,
    Symbols,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShiftState {
    #[default]
    Off,
    Once,
    Locked,
}

impl ShiftState {
    pub fn upper(self) -> bool {
        !matches!(self, Self::Off)
    }

    pub fn tap(self) -> Self {
        match self {
            Self::Off => Self::Once,
            Self::Once => Self::Locked,
            Self::Locked => Self::Off,
        }
    }

    pub fn after_char(self) -> Self {
        match self {
            Self::Once => Self::Off,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Char(char),
    Space,
    Backspace,
    Enter,
    Shift,
    Layer(KeyLayer),
    Globe,
    Undo,
    Ctrl,
    Clips,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeySpec {
    pub action: KeyAction,
    /// Relative flex weight inside its row (standard letter = 1.0).
    pub weight: f32,
}

const fn ch(c: char) -> KeySpec {
    KeySpec { action: KeyAction::Char(c), weight: 1.0 }
}

const fn sp(action: KeyAction, weight: f32) -> KeySpec {
    KeySpec { action, weight }
}

const QWERTY_R0: &[KeySpec] = &[ch('q'), ch('w'), ch('e'), ch('r'), ch('t'), ch('y'), ch('u'), ch('i'), ch('o'), ch('p')];
const QWERTY_R1: &[KeySpec] = &[ch('a'), ch('s'), ch('d'), ch('f'), ch('g'), ch('h'), ch('j'), ch('k'), ch('l')];
const QWERTY_R2: &[KeySpec] = &[sp(KeyAction::Shift, 1.45), ch('z'), ch('x'), ch('c'), ch('v'), ch('b'), ch('n'), ch('m'), sp(KeyAction::Backspace, 1.45)];

const AZERTY_R0: &[KeySpec] = &[ch('a'), ch('z'), ch('e'), ch('r'), ch('t'), ch('y'), ch('u'), ch('i'), ch('o'), ch('p')];
const AZERTY_R1: &[KeySpec] = &[ch('q'), ch('s'), ch('d'), ch('f'), ch('g'), ch('h'), ch('j'), ch('k'), ch('l'), ch('m')];
const AZERTY_R2: &[KeySpec] = &[sp(KeyAction::Shift, 1.35), ch('w'), ch('x'), ch('c'), ch('v'), ch('b'), ch('n'), ch('\''), sp(KeyAction::Backspace, 1.65)];

const QWERTZ_R0: &[KeySpec] = &[ch('q'), ch('w'), ch('e'), ch('r'), ch('t'), ch('z'), ch('u'), ch('i'), ch('o'), ch('p')];
const QWERTZ_R1: &[KeySpec] = &[ch('a'), ch('s'), ch('d'), ch('f'), ch('g'), ch('h'), ch('j'), ch('k'), ch('l')];
const QWERTZ_R2: &[KeySpec] = &[sp(KeyAction::Shift, 1.45), ch('y'), ch('x'), ch('c'), ch('v'), ch('b'), ch('n'), ch('m'), sp(KeyAction::Backspace, 1.45)];

const LETTERS_R3_QWERTY: &[KeySpec] = &[sp(KeyAction::Layer(KeyLayer::Numbers), 1.35), sp(KeyAction::Globe, 1.05), sp(KeyAction::Space, 4.9), ch('.'), sp(KeyAction::Enter, 1.7)];

const LETTERS_R3_AZERTY: &[KeySpec] = &[sp(KeyAction::Layer(KeyLayer::Numbers), 1.35), sp(KeyAction::Globe, 1.05), ch('é'), sp(KeyAction::Space, 4.2), sp(KeyAction::Enter, 1.8)];

const LETTERS_R3_QWERTZ: &[KeySpec] = &[sp(KeyAction::Layer(KeyLayer::Numbers), 1.35), sp(KeyAction::Globe, 1.05), sp(KeyAction::Space, 4.9), ch('.'), sp(KeyAction::Enter, 1.7)];

const NUMBERS_R0: &[KeySpec] = &[ch('1'), ch('2'), ch('3'), ch('4'), ch('5'), ch('6'), ch('7'), ch('8'), ch('9'), ch('0')];
const NUMBERS_R1: &[KeySpec] = &[ch('-'), ch('/'), ch(':'), ch(';'), ch('('), ch(')'), ch('€'), ch('&'), ch('@'), ch('"')];
const NUMBERS_R2: &[KeySpec] = &[sp(KeyAction::Layer(KeyLayer::Symbols), 1.4), ch('.'), ch(','), ch('?'), ch('!'), ch('\''), ch('_'), sp(KeyAction::Backspace, 1.6)];
const NUMBERS_R3: &[KeySpec] = &[sp(KeyAction::Layer(KeyLayer::Letters), 1.35), sp(KeyAction::Globe, 1.05), sp(KeyAction::Space, 4.9), sp(KeyAction::Clips, 1.0), sp(KeyAction::Enter, 1.7)];

const SYMBOLS_R0: &[KeySpec] = &[ch('['), ch(']'), ch('{'), ch('}'), ch('#'), ch('%'), ch('^'), ch('*'), ch('+'), ch('=')];
const SYMBOLS_R1: &[KeySpec] = &[ch('_'), ch('\\'), ch('|'), ch('~'), ch('<'), ch('>'), ch('$'), ch('£'), ch('¥'), ch('•')];
const SYMBOLS_R2: &[KeySpec] = &[sp(KeyAction::Layer(KeyLayer::Numbers), 1.4), ch('.'), ch(','), ch('?'), ch('!'), ch('`'), ch('°'), sp(KeyAction::Backspace, 1.6)];
const SYMBOLS_R3: &[KeySpec] = NUMBERS_R3;

pub fn rows(map: KeyMap, layer: KeyLayer) -> [&'static [KeySpec]; 4] {
    match layer {
        KeyLayer::Letters => match map {
            KeyMap::Qwerty => [QWERTY_R0, QWERTY_R1, QWERTY_R2, LETTERS_R3_QWERTY],
            KeyMap::Azerty => [AZERTY_R0, AZERTY_R1, AZERTY_R2, LETTERS_R3_AZERTY],
            KeyMap::Qwertz => [QWERTZ_R0, QWERTZ_R1, QWERTZ_R2, LETTERS_R3_QWERTZ],
        },
        KeyLayer::Numbers => [NUMBERS_R0, NUMBERS_R1, NUMBERS_R2, NUMBERS_R3],
        KeyLayer::Symbols => [SYMBOLS_R0, SYMBOLS_R1, SYMBOLS_R2, SYMBOLS_R3],
    }
}

/// Multilingual diacritic variants offered on long-press of a base letter.
pub fn accents_for(c: char) -> Option<&'static [char]> {
    match c.to_ascii_lowercase() {
        'a' => Some(&['à', 'á', 'â', 'ä', 'ã', 'å', 'ą', 'æ']),
        'e' | 'é' => Some(&['é', 'è', 'ê', 'ë', 'ę', 'ě', '€']),
        'i' => Some(&['î', 'ï', 'í', 'ì', 'ı']),
        'o' => Some(&['ô', 'ö', 'ó', 'ò', 'õ', 'ø', 'œ']),
        'u' => Some(&['ù', 'û', 'ü', 'ú', 'ů']),
        'c' => Some(&['ç', 'ć', 'č']),
        'n' => Some(&['ñ', 'ń', 'ň']),
        's' => Some(&['ß', 'ś', 'š', 'ş']),
        'z' => Some(&['ź', 'ż', 'ž']),
        'l' => Some(&['ł']),
        'y' => Some(&['ÿ', 'ý']),
        '.' => Some(&['.', ',', '?', '!', ':', ';']),
        _ => None,
    }
}

/// Apply uppercase mapping (including accented characters) when Shift/Caps is active.
pub fn apply_case(c: char, upper: bool) -> char {
    if !upper {
        return c;
    }
    match c {
        'é' => 'É',
        'è' => 'È',
        'ê' => 'Ê',
        'ë' => 'Ë',
        'à' => 'À',
        'á' => 'Á',
        'â' => 'Â',
        'ä' => 'Ä',
        'ù' => 'Ù',
        'û' => 'Û',
        'ü' => 'Ü',
        'ô' => 'Ô',
        'ö' => 'Ö',
        'î' => 'Î',
        'ï' => 'Ï',
        'ç' => 'Ç',
        'ñ' => 'Ñ',
        'œ' => 'Œ',
        'æ' => 'Æ',
        _ => c.to_uppercase().next().unwrap_or(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_windows_languages_to_keyboard_layouts() {
        assert_eq!(KeyMap::for_language("fr"), KeyMap::Azerty);
        assert_eq!(KeyMap::for_language("FR"), KeyMap::Azerty);
        assert_eq!(KeyMap::for_language("de"), KeyMap::Qwertz);
        assert_eq!(KeyMap::for_language("en"), KeyMap::Qwerty);
        assert_eq!(KeyMap::for_language("pl"), KeyMap::Qwerty);
    }

    #[test]
    fn layout_rows_have_expected_first_keys() {
        assert_eq!(rows(KeyMap::Qwerty, KeyLayer::Letters)[0][0].action, KeyAction::Char('q'));
        assert_eq!(rows(KeyMap::Azerty, KeyLayer::Letters)[0][0].action, KeyAction::Char('a'));
        assert_eq!(rows(KeyMap::Qwertz, KeyLayer::Letters)[0][5].action, KeyAction::Char('z'));
        assert_eq!(rows(KeyMap::Qwerty, KeyLayer::Numbers)[0].len(), 10);
        assert_eq!(rows(KeyMap::Qwerty, KeyLayer::Symbols)[0].len(), 10);
    }

    #[test]
    fn shift_cycles_and_resets_after_single_char() {
        let s = ShiftState::Off.tap();
        assert_eq!(s, ShiftState::Once);
        assert!(s.upper());
        assert_eq!(s.after_char(), ShiftState::Off);

        let locked = s.tap();
        assert_eq!(locked, ShiftState::Locked);
        assert_eq!(locked.after_char(), ShiftState::Locked);
        assert_eq!(locked.tap(), ShiftState::Off);
    }

    #[test]
    fn accents_and_case_cover_latin_diacritics() {
        assert!(accents_for('e').unwrap().contains(&'é'));
        assert!(accents_for('a').unwrap().contains(&'ä'));
        assert!(accents_for('n').unwrap().contains(&'ñ'));
        assert!(accents_for('s').unwrap().contains(&'ß'));
        assert_eq!(apply_case('é', true), 'É');
        assert_eq!(apply_case('ü', true), 'Ü');
        assert_eq!(apply_case('a', false), 'a');
    }
}
