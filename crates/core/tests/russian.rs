use smooth_core::config::Lang;
use smooth_core::date::{exact, span, Date};
use smooth_core::i18n::*;

#[test]
fn russian_interface() {
    set_language(Lang::Ru);
    assert_eq!(tr("Night light"), "Ночной свет");
    assert_eq!(smooth_core::calc::eval("25% от 200"), Some(50.0));
    assert!(smooth_core::search::score("учетная", "Учётная запись").is_some());
    assert_eq!(smooth_core::config::Config::parse("[general]\nlanguage = \"ru\"").general.language, Lang::Ru);
    assert_eq!(month(3), "Март");
    assert_eq!(long_date(Date::new(2026, 12, 24)), "четверг, 24 декабря");
    assert_eq!(weekday_short(6), "вс");
    assert_eq!(span(5400), "1 ч 30 мин");
    assert_eq!(exact(90), "1 мин 30 с");
    let windows = |n| plural(n, "window", "windows", ["okno", "okna", "okien"]);
    assert_eq!([0, 1, 2, 5, 11, 14, 21, 22, 111].map(windows), ["0 окон", "1 окно", "2 окна", "5 окон", "11 окон", "14 окон", "21 окно", "22 окна", "111 окон"]);
    set_language(Lang::En);
    assert_eq!(tr("Night light"), "Night light");
}

#[test]
fn complete_catalogue() {
    let mut keys = std::collections::HashSet::new();
    for line in include_str!("../src/ru.txt").lines() {
        let (key, value) = line.split_once(" = ").unwrap();
        assert!(keys.insert(key) && !value.trim().is_empty() && known(key), "{key}");
        assert_eq!(key.matches("{}").count(), value.matches("{}").count(), "{key}");
    }
    assert_eq!(keys.len(), include_str!("../src/pl.txt").lines().count());
}
