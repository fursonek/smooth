//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Tongue {
    #[default]
    En,
    Pl,
    Es,
}
impl Tongue {
    /// Those that have a table.
    pub const TRANSLATED: [Tongue; 2] = [Tongue::Pl, Tongue::Es];
    /// From the name of a locale: `es-MX`, `pl`.
    pub fn of(locale: &str) -> Tongue {
        match locale.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase().as_str() {
            "pl" => Tongue::Pl,
            "es" => Tongue::Es,
            _ => Tongue::En,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Tongue::En => "en",
            Tongue::Pl => "pl",
            Tongue::Es => "es",
        }
    }
}

static NOW: AtomicU8 = AtomicU8::new(0);

pub fn speak(t: Tongue) {
    NOW.store(t as u8, Ordering::Relaxed);
}
pub fn tongue() -> Tongue {
    match NOW.load(Ordering::Relaxed) {
        1 => Tongue::Pl,
        2 => Tongue::Es,
        _ => Tongue::En,
    }
}

type Table = HashMap<&'static str, &'static str>;
fn table(t: Tongue) -> Option<&'static Table> {
    static PL: OnceLock<Table> = OnceLock::new();
    static ES: OnceLock<Table> = OnceLock::new();
    let read = |s: &'static str| s.lines().filter_map(|l| l.split_once(" = ")).collect();
    match t {
        Tongue::En => None,
        Tongue::Pl => Some(PL.get_or_init(|| read(include_str!("pl.txt")))),
        Tongue::Es => Some(ES.get_or_init(|| read(include_str!("es.txt")))),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    table(tongue()).and_then(|t| t.get(en).copied()).unwrap_or(en)
}
/// Is there a translation of it into that language?
pub fn known(t: Tongue, en: &str) -> bool {
    table(t).is_none_or(|t| t.contains_key(en))
}
/// A number as it is written here: `1.5` or `1,5`.
pub fn decimal(s: String) -> String {
    if tongue() == Tongue::En {
        s
    } else {
        s.replace('.', ",")
    }
}

/// `n` of something. English and Spanish have two forms, Polish three:
/// `plural(5, ["app", "apps"], ["aplikacja", "aplikacje", "aplikacji"], ["aplicación", "aplicaciones"])`.
pub fn plural(n: u64, en: [&str; 2], pl: [&str; 3], es: [&str; 2]) -> String {
    let many = (n != 1) as usize;
    let word = match tongue() {
        Tongue::En => en[many],
        Tongue::Es => es[many],
        Tongue::Pl => match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        },
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_ES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
const MONTHS_ES_NOM: [&str; 12] = ["Enero", "Febrero", "Marzo", "Abril", "Mayo", "Junio", "Julio", "Agosto", "Septiembre", "Octubre", "Noviembre", "Diciembre"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const DAYS_ES: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const SHORT_ES: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];

pub fn weekday(w: usize) -> &'static str {
    match tongue() {
        Tongue::En => DAYS[w % 7],
        Tongue::Pl => DAYS_PL[w % 7],
        Tongue::Es => DAYS_ES[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match tongue() {
        Tongue::En => &DAYS[w % 7][..3],
        Tongue::Pl => SHORT_PL[w % 7],
        Tongue::Es => SHORT_ES[w % 7],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match tongue() {
        Tongue::En => MONTHS[i],
        Tongue::Pl => MONTHS_PL_NOM[i],
        Tongue::Es => MONTHS_ES_NOM[i],
    }
}
/// Polish and Spanish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `jueves, 24 de diciembre`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match tongue() {
        Tongue::En => format!("{day}, {} {}", MONTHS[i], d.d),
        Tongue::Pl => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Tongue::Es => format!("{day}, {} de {}", d.d, MONTHS_ES[i]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let f = |n| plural(n, ["file", "files"], ["plik", "pliki", "plików"], ["archivo", "archivos"]);
        let d = crate::date::Date::new(2026, 12, 24);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        speak(Tongue::Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(d), "czwartek, 24 grudnia");
        speak(Tongue::Es);
        assert_eq!([f(0), f(1), f(21)], ["0 archivos", "1 archivo", "21 archivos"].map(String::from));
        assert_eq!((long_date(d).as_str(), decimal("1.5".into()).as_str(), tr("Copied")), ("jueves, 24 de diciembre", "1,5", "Copiado"));
        speak(Tongue::En);
        assert_eq!(long_date(d), "Thursday, December 24");
    }
    #[test]
    fn tables_are_whole() {
        assert_eq!(["es-MX", "es_ES", "pl", "en-GB", "", "est"].map(Tongue::of), [Tongue::Es, Tongue::Es, Tongue::Pl, Tongue::En, Tongue::En, Tongue::En]);
        let [a, b] = Tongue::TRANSLATED.map(|t| table(t).unwrap());
        for (one, other) in [(a, b), (b, a)] {
            assert_eq!(one.keys().filter(|k| !other.contains_key(*k)).collect::<Vec<_>>(), Vec::<&&str>::new());
        }
        // A name or a number that goes into a text has its place in every language.
        for t in [a, b] {
            assert!(t.iter().all(|(k, v)| k.matches("{}").count() == v.matches("{}").count()));
        }
    }
}
