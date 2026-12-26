//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// 0 = English, 1 = Polish, 2 = Hungarian, 3 = German, 4 = Spanish, 5 = French,
/// 6 = Portuguese, 7 = Italian, 8 = Russian, 9 = Chinese, 10 = Japanese, 11 = Korean.
static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(lang: u8) {
    LANG.store(lang, Ordering::Relaxed);
}
pub fn lang() -> u8 {
    LANG.load(Ordering::Relaxed)
}
pub fn set_polish(on: bool) {
    set_lang(if on { 1 } else { 0 });
}
pub fn polish() -> bool {
    lang() == 1
}
pub fn hungarian() -> bool {
    lang() == 2
}
/// The language code for services that localise, like the town search.
pub fn code() -> &'static str {
    ["en", "pl", "hu", "de", "es", "fr", "pt", "it", "ru", "zh", "ja", "ko"][lang() as usize % 12]
}
/// Languages that write decimals with a comma: 1,5 instead of 1.5.
pub fn decimal_comma() -> bool {
    matches!(lang(), 1..=8)
}

macro_rules! table {
    ($name:ident, $file:literal) => {
        fn $name() -> &'static HashMap<&'static str, &'static str> {
            static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
            T.get_or_init(|| include_str!($file).lines().filter_map(|l| l.split_once(" = ")).collect())
        }
    };
}
table!(table_pl, "pl.txt");
table!(table_hu, "hu.txt");
table!(table_de, "de.txt");
table!(table_es, "es.txt");
table!(table_fr, "fr.txt");
table!(table_pt, "pt.txt");
table!(table_it, "it.txt");
table!(table_ru, "ru.txt");
table!(table_zh, "zh.txt");
table!(table_ja, "ja.txt");
table!(table_ko, "ko.txt");

fn table() -> Option<&'static HashMap<&'static str, &'static str>> {
    Some(match lang() {
        1 => table_pl(),
        2 => table_hu(),
        3 => table_de(),
        4 => table_es(),
        5 => table_fr(),
        6 => table_pt(),
        7 => table_it(),
        8 => table_ru(),
        9 => table_zh(),
        10 => table_ja(),
        11 => table_ko(),
        _ => return None,
    })
}

pub fn tr(en: &'static str) -> &'static str {
    table().and_then(|t| t.get(en)).copied().unwrap_or(en)
}
pub fn known(en: &str) -> bool {
    table_pl().contains_key(en)
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
/// The other languages know their own words for the few things counted this way.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    // (singular, plural) for German, Spanish, French, Portuguese and Italian;
    // Hungarian, Chinese, Japanese and Korean keep one form after a number.
    let forms: Option<(&str, &str)> = match (lang(), many) {
        (2, "windows") => Some(("ablak", "ablak")),
        (2, "agents wait for you") => Some(("ügynök vár rád", "ügynök vár rád")),
        (2, "agents at work") => Some(("ügynök dolgozik", "ügynök dolgozik")),
        (2, "items") => Some(("elem", "elem")),
        (2, "characters") => Some(("karakter", "karakter")),
        (2, "days") => Some(("nap", "nap")),
        (2, "accounts with limits") => Some(("korlátos fiók", "korlátos fiók")),
        (2, "resets left to use") => Some(("felhasználható visszaállítás", "felhasználható visszaállítás")),
        (3, "windows") => Some(("Fenster", "Fenster")),
        (3, "agents wait for you") => Some(("Agent wartet auf dich", "Agenten warten auf dich")),
        (3, "agents at work") => Some(("Agent arbeitet", "Agenten arbeiten")),
        (3, "items") => Some(("Element", "Elemente")),
        (3, "characters") => Some(("Zeichen", "Zeichen")),
        (3, "days") => Some(("Tag", "Tage")),
        (3, "accounts with limits") => Some(("Konto mit Limits", "Konten mit Limits")),
        (3, "resets left to use") => Some(("verfügbare Zurücksetzung", "verfügbare Zurücksetzungen")),
        (4, "windows") => Some(("ventana", "ventanas")),
        (4, "agents wait for you") => Some(("agente te espera", "agentes te esperan")),
        (4, "agents at work") => Some(("agente trabajando", "agentes trabajando")),
        (4, "items") => Some(("elemento", "elementos")),
        (4, "characters") => Some(("carácter", "caracteres")),
        (4, "days") => Some(("día", "días")),
        (4, "accounts with limits") => Some(("cuenta con límites", "cuentas con límites")),
        (4, "resets left to use") => Some(("reinicio disponible", "reinicios disponibles")),
        (5, "windows") => Some(("fenêtre", "fenêtres")),
        (5, "agents wait for you") => Some(("agent t'attend", "agents t'attendent")),
        (5, "agents at work") => Some(("agent au travail", "agents au travail")),
        (5, "items") => Some(("élément", "éléments")),
        (5, "characters") => Some(("caractère", "caractères")),
        (5, "days") => Some(("jour", "jours")),
        (5, "accounts with limits") => Some(("compte avec limites", "comptes avec limites")),
        (5, "resets left to use") => Some(("réinitialisation disponible", "réinitialisations disponibles")),
        (6, "windows") => Some(("janela", "janelas")),
        (6, "agents wait for you") => Some(("agente à tua espera", "agentes à tua espera")),
        (6, "agents at work") => Some(("agente a trabalhar", "agentes a trabalhar")),
        (6, "items") => Some(("item", "itens")),
        (6, "characters") => Some(("caráter", "carateres")),
        (6, "days") => Some(("dia", "dias")),
        (6, "accounts with limits") => Some(("conta com limites", "contas com limites")),
        (6, "resets left to use") => Some(("reposição disponível", "reposições disponíveis")),
        (7, "windows") => Some(("finestra", "finestre")),
        (7, "agents wait for you") => Some(("agente ti aspetta", "agenti ti aspettano")),
        (7, "agents at work") => Some(("agente al lavoro", "agenti al lavoro")),
        (7, "items") => Some(("elemento", "elementi")),
        (7, "characters") => Some(("carattere", "caratteri")),
        (7, "days") => Some(("giorno", "giorni")),
        (7, "accounts with limits") => Some(("account con limiti", "account con limiti")),
        (7, "resets left to use") => Some(("ripristino disponibile", "ripristini disponibili")),
        (9, "windows") => Some(("窗口", "窗口")),
        (9, "agents wait for you") => Some(("智能体在等你", "智能体在等你")),
        (9, "agents at work") => Some(("智能体工作中", "智能体工作中")),
        (9, "items") => Some(("项目", "项目")),
        (9, "characters") => Some(("字符", "字符")),
        (9, "days") => Some(("天", "天")),
        (9, "accounts with limits") => Some(("有限额的账户", "有限额的账户")),
        (9, "resets left to use") => Some(("可用重置", "可用重置")),
        (10, "windows") => Some(("ウィンドウ", "ウィンドウ")),
        (10, "agents wait for you") => Some(("エージェントが待っています", "エージェントが待っています")),
        (10, "agents at work") => Some(("エージェントが作業中", "エージェントが作業中")),
        (10, "items") => Some(("アイテム", "アイテム")),
        (10, "characters") => Some(("文字", "文字")),
        (10, "days") => Some(("日", "日")),
        (10, "accounts with limits") => Some(("制限のあるアカウント", "制限のあるアカウント")),
        (10, "resets left to use") => Some(("利用可能なリセット", "利用可能なリセット")),
        (11, "windows") => Some(("창", "창")),
        (11, "agents wait for you") => Some(("에이전트가 기다리는 중", "에이전트가 기다리는 중")),
        (11, "agents at work") => Some(("에이전트 작업 중", "에이전트 작업 중")),
        (11, "items") => Some(("항목", "항목")),
        (11, "characters") => Some(("문자", "문자")),
        (11, "days") => Some(("일", "일")),
        (11, "accounts with limits") => Some(("제한이 있는 계정", "제한이 있는 계정")),
        (11, "resets left to use") => Some(("사용 가능한 재설정", "사용 가능한 재설정")),
        _ => None,
    };
    let word = if let Some((one_form, many_form)) = forms {
        if n == 1 { one_form } else { many_form }
    } else if lang() == 8 {
        // Russian has three forms, like Polish.
        let ru: [&str; 3] = match many {
            "windows" => ["окно", "окна", "окон"],
            "agents wait for you" => ["агент ждёт тебя", "агента ждут тебя", "агентов ждут тебя"],
            "agents at work" => ["агент работает", "агента работают", "агентов работают"],
            "items" => ["элемент", "элемента", "элементов"],
            "characters" => ["символ", "символа", "символов"],
            "days" => ["день", "дня", "дней"],
            "accounts with limits" => ["аккаунт с лимитами", "аккаунта с лимитами", "аккаунтов с лимитами"],
            "resets left to use" => ["доступный сброс", "доступных сброса", "доступных сбросов"],
            _ => [one, many, many],
        };
        match (n, n % 10, n % 100) {
            (1, ..) => ru[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => ru[1],
            _ => ru[2],
        }
    } else if polish() {
        match (n, n % 10, n % 100) {
            (1, ..) => pl[0],
            (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
            _ => pl[2],
        }
    } else if n == 1 {
        one
    } else {
        many
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];
const MONTHS_HU: [&str; 12] = ["január", "február", "március", "április", "május", "június", "július", "augusztus", "szeptember", "október", "november", "december"];
const DAYS_HU: [&str; 7] = ["hétfő", "kedd", "szerda", "csütörtök", "péntek", "szombat", "vasárnap"];
const SHORT_HU: [&str; 7] = ["H", "K", "Sze", "Cs", "P", "Szo", "V"];
const MONTHS_DE: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const DAYS_DE: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const SHORT_DE: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
const MONTHS_ES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
const DAYS_ES: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
const SHORT_ES: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const DAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const SHORT_FR: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];
const MONTHS_PT: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];
const DAYS_PT: [&str; 7] = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
const SHORT_PT: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
const MONTHS_IT: [&str; 12] = ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"];
const DAYS_IT: [&str; 7] = ["lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato", "domenica"];
const SHORT_IT: [&str; 7] = ["lun", "mar", "mer", "gio", "ven", "sab", "dom"];
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const MONTHS_JA: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const DAYS_JA: [&str; 7] = ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"];
const SHORT_JA: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];
const MONTHS_KO: [&str; 12] = ["1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월"];
const DAYS_KO: [&str; 7] = ["월요일", "화요일", "수요일", "목요일", "금요일", "토요일", "일요일"];
const SHORT_KO: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

fn days() -> &'static [&'static str; 7] {
    match lang() {
        1 => &DAYS_PL,
        2 => &DAYS_HU,
        3 => &DAYS_DE,
        4 => &DAYS_ES,
        5 => &DAYS_FR,
        6 => &DAYS_PT,
        7 => &DAYS_IT,
        8 => &DAYS_RU,
        9 => &DAYS_ZH,
        10 => &DAYS_JA,
        11 => &DAYS_KO,
        _ => &DAYS,
    }
}
pub fn weekday(w: usize) -> &'static str {
    days()[w % 7]
}
pub fn weekday_short(w: usize) -> &'static str {
    let short: &[&str; 7] = match lang() {
        1 => &SHORT_PL,
        2 => &SHORT_HU,
        3 => &SHORT_DE,
        4 => &SHORT_ES,
        5 => &SHORT_FR,
        6 => &SHORT_PT,
        7 => &SHORT_IT,
        8 => &SHORT_RU,
        9 => &SHORT_ZH,
        10 => &SHORT_JA,
        11 => &SHORT_KO,
        _ => return &DAYS[w % 7][..3],
    };
    short[w % 7]
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match lang() {
        1 => MONTHS_PL_NOM[i],
        2 => MONTHS_HU[i],
        3 => MONTHS_DE[i],
        4 => MONTHS_ES[i],
        5 => MONTHS_FR[i],
        6 => MONTHS_PT[i],
        7 => MONTHS_IT[i],
        8 => MONTHS_RU_NOM[i],
        9 => MONTHS_ZH[i],
        10 => MONTHS_JA[i],
        11 => MONTHS_KO[i],
        _ => MONTHS[i],
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia` / `2026. december 24., csütörtök`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match lang() {
        1 => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        2 => format!("{}. {} {}., {day}", d.y, MONTHS_HU[i], d.d),
        3 => format!("{day}, {}. {}", d.d, MONTHS_DE[i]),
        4 => format!("{day}, {} de {}", d.d, MONTHS_ES[i]),
        5 => format!("{day} {} {}", d.d, MONTHS_FR[i]),
        6 => format!("{day}, {} de {}", d.d, MONTHS_PT[i]),
        7 => format!("{day} {} {}", d.d, MONTHS_IT[i]),
        8 => format!("{day}, {} {}", d.d, MONTHS_RU[i]),
        9 => format!("{}{}日{day}", MONTHS_ZH[i], d.d),
        10 => format!("{}{}日{day}", MONTHS_JA[i], d.d),
        11 => format!("{} {}일 {day}", MONTHS_KO[i], d.d),
        _ => format!("{day}, {} {}", MONTHS[i], d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set_polish(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set_polish(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
        set_lang(2);
        assert_eq!(tr("Quick settings"), "Gyorsbeállítások");
        assert_eq!(plural(3, "window", "windows", ["okno", "okna", "okien"]), "3 ablak");
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "2026. december 24., csütörtök");
        set_lang(3);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Donnerstag, 24. Dezember");
        assert_eq!(plural(2, "day", "days", ["dzień", "dni", "dni"]), "2 Tage");
        set_lang(8);
        assert_eq!(plural(5, "day", "days", ["dzień", "dni", "dni"]), "5 дней");
        set_lang(9);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "12月24日星期四");
        set_lang(0);
    }
}
