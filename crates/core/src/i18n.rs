//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Locale {
    #[default]
    En = 0,
    Fr = 1,
    Es = 2,
    De = 3,
    Pt = 4,
    Tr = 5,
    It = 6,
    Pl = 7,
}

impl Locale {
    pub const NON_EN: [Locale; 7] = [Locale::Fr, Locale::Es, Locale::De, Locale::Pt, Locale::Tr, Locale::It, Locale::Pl];
    pub fn from_code(code: &str) -> Self {
        let c = code.trim().to_ascii_lowercase();
        let prefix = c.split(['-', '_']).next().unwrap_or("");
        match prefix {
            "fr" => Locale::Fr,
            "es" => Locale::Es,
            "de" => Locale::De,
            "pt" => Locale::Pt,
            "tr" => Locale::Tr,
            "it" => Locale::It,
            "pl" => Locale::Pl,
            _ => Locale::En,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Fr => "fr",
            Locale::Es => "es",
            Locale::De => "de",
            Locale::Pt => "pt",
            Locale::Tr => "tr",
            Locale::It => "it",
            Locale::Pl => "pl",
        }
    }
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Locale::Fr,
            2 => Locale::Es,
            3 => Locale::De,
            4 => Locale::Pt,
            5 => Locale::Tr,
            6 => Locale::It,
            7 => Locale::Pl,
            _ => Locale::En,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_locale(l: Locale) {
    CURRENT.store(l as u8, Ordering::Relaxed);
}
pub fn set_code(code: &str) {
    set_locale(Locale::from_code(code));
}
pub fn locale() -> Locale {
    Locale::from_u8(CURRENT.load(Ordering::Relaxed))
}
pub fn code() -> &'static str {
    locale().code()
}
pub fn decimal_comma() -> bool {
    locale() != Locale::En
}
#[allow(dead_code)]
pub fn set_polish(on: bool) {
    set_locale(if on { Locale::Pl } else { Locale::En });
}
#[allow(dead_code)]
pub fn polish() -> bool {
    locale() == Locale::Pl
}

fn parse(src: &'static str) -> HashMap<&'static str, &'static str> {
    src.lines().filter_map(|l| l.split_once(" = ")).collect()
}

fn table(l: Locale) -> &'static HashMap<&'static str, &'static str> {
    static FR: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static ES: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static DE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static PT: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static TR: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static IT: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static PL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    static EMPTY: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    match l {
        Locale::Fr => FR.get_or_init(|| parse(include_str!("fr.txt"))),
        Locale::Es => ES.get_or_init(|| parse(include_str!("es.txt"))),
        Locale::De => DE.get_or_init(|| parse(include_str!("de.txt"))),
        Locale::Pt => PT.get_or_init(|| parse(include_str!("pt.txt"))),
        Locale::Tr => TR.get_or_init(|| parse(include_str!("tr.txt"))),
        Locale::It => IT.get_or_init(|| parse(include_str!("it.txt"))),
        Locale::Pl => PL.get_or_init(|| parse(include_str!("pl.txt"))),
        Locale::En => EMPTY.get_or_init(HashMap::new),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    let l = locale();
    if l == Locale::En {
        en
    } else {
        table(l).get(en).copied().unwrap_or(en)
    }
}

pub fn known(en: &str) -> bool {
    missing_in(en).is_empty()
}

pub fn missing_in(en: &str) -> Vec<&'static str> {
    Locale::NON_EN.into_iter().filter(|l| !table(*l).contains_key(en)).map(Locale::code).collect()
}

/// `n` of something, with native plural rules for all supported languages.
pub fn plural(n: u64, one: &'static str, many: &'static str, pl: [&str; 3]) -> String {
    let l = locale();
    let word = match l {
        Locale::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
        // In Turkish, nouns stay singular after numerals (e.g. "2 dosya", "5 gün").
        Locale::Tr => tr(one),
        // In French, 0 and 1 take singular.
        Locale::Fr => {
            if n <= 1 {
                tr(one)
            } else {
                tr(many)
            }
        }
        _ => {
            if n == 1 {
                tr(one)
            } else {
                tr(many)
            }
        }
    };
    format!("{n} {word}")
}

const MONTHS_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const MONTHS_FR_NOM: [&str; 12] = ["Janvier", "Février", "Mars", "Avril", "Mai", "Juin", "Juillet", "Août", "Septembre", "Octobre", "Novembre", "Décembre"];
const MONTHS_ES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
const MONTHS_ES_NOM: [&str; 12] = ["Enero", "Febrero", "Marzo", "Abril", "Mayo", "Junio", "Julio", "Agosto", "Septiembre", "Octubre", "Noviembre", "Diciembre"];
const MONTHS_DE: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const MONTHS_PT: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
const MONTHS_PT_NOM: [&str; 12] = ["Janeiro", "Fevereiro", "Março", "Abril", "Maio", "Junho", "Julho", "Agosto", "Setembro", "Outubro", "Novembro", "Dezembro"];
const MONTHS_TR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
const MONTHS_IT: [&str; 12] = ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"];
const MONTHS_IT_NOM: [&str; 12] = ["Gennaio", "Febbraio", "Marzo", "Aprile", "Maggio", "Giugno", "Luglio", "Agosto", "Settembre", "Ottobre", "Novembre", "Dicembre"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];

const DAYS_EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const DAYS_ES: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const DAYS_DE: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const DAYS_PT: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
const DAYS_TR: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];
const DAYS_IT: [&str; 7] = ["lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato", "domenica"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];

const SHORT_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const SHORT_FR: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];
const SHORT_ES: [&str; 7] = ["lun.", "mar.", "mié.", "jue.", "vie.", "sáb.", "dom."];
const SHORT_DE: [&str; 7] = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
const SHORT_PT: [&str; 7] = ["seg.", "ter.", "qua.", "qui.", "sex.", "sáb.", "dom."];
const SHORT_TR: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];
const SHORT_IT: [&str; 7] = ["lun", "mar", "mer", "gio", "ven", "sab", "dom"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

pub fn weekday(w: usize) -> &'static str {
    let i = w % 7;
    match locale() {
        Locale::En => DAYS_EN[i],
        Locale::Fr => DAYS_FR[i],
        Locale::Es => DAYS_ES[i],
        Locale::De => DAYS_DE[i],
        Locale::Pt => DAYS_PT[i],
        Locale::Tr => DAYS_TR[i],
        Locale::It => DAYS_IT[i],
        Locale::Pl => DAYS_PL[i],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    let i = w % 7;
    match locale() {
        Locale::En => SHORT_EN[i],
        Locale::Fr => SHORT_FR[i],
        Locale::Es => SHORT_ES[i],
        Locale::De => SHORT_DE[i],
        Locale::Pt => SHORT_PT[i],
        Locale::Tr => SHORT_TR[i],
        Locale::It => SHORT_IT[i],
        Locale::Pl => SHORT_PL[i],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match locale() {
        Locale::En => MONTHS_EN[i],
        Locale::Fr => MONTHS_FR_NOM[i],
        Locale::Es => MONTHS_ES_NOM[i],
        Locale::De => MONTHS_DE[i],
        Locale::Pt => MONTHS_PT_NOM[i],
        Locale::Tr => MONTHS_TR[i],
        Locale::It => MONTHS_IT_NOM[i],
        Locale::Pl => MONTHS_PL_NOM[i],
    }
}
/// Lowercase weekday names are capitalized when starting a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// Native long date formatting for each supported language.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let w = weekday(d.weekday());
    match locale() {
        Locale::En => format!("{w}, {} {}", MONTHS_EN[i], d.d),
        Locale::Fr => format!("{w} {} {}", d.d, MONTHS_FR[i]),
        Locale::Es => format!("{w}, {} de {}", d.d, MONTHS_ES[i]),
        Locale::De => format!("{w}, {}. {}", d.d, MONTHS_DE[i]),
        Locale::Pt => format!("{w}, {} de {}", d.d, MONTHS_PT[i]),
        Locale::Tr => format!("{} {} {w}", d.d, MONTHS_TR[i]),
        Locale::It => format!("{w} {} {}", d.d, MONTHS_IT[i]),
        Locale::Pl => format!("{w}, {} {}", d.d, MONTHS_PL[i]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        set_locale(Locale::En);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");

        set_locale(Locale::Fr);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "jeudi 24 décembre");
        set_locale(Locale::Es);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "jueves, 24 de diciembre");
        set_locale(Locale::De);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Donnerstag, 24. Dezember");
        set_locale(Locale::Pt);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "quinta-feira, 24 de dezembro");
        set_locale(Locale::Tr);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "24 Aralık Perşembe");
        set_locale(Locale::It);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "giovedì 24 dicembre");

        set_locale(Locale::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");

        set_locale(Locale::En);
    }
}
