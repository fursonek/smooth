//! One integration test process so changing the UI language cannot affect unrelated tests.
use smooth_core::config::Lang;
use smooth_core::date::{exact, Date};
use smooth_core::i18n::{capital, long_date, month, plural, set_language, tr, weekday, weekday_short};

#[test]
fn languages_plurals_and_dates() {
    let day = Date::new(2026, 12, 24);
    let f = |n| plural(n, "window", "windows");
    assert_eq!((f(1), f(2)), ("1 window".into(), "2 windows".into()));
    set_language(Lang::Pl);
    assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
    assert_eq!([f(1), f(3), f(5), f(12), f(21), f(22)], ["1 okno", "3 okna", "5 okien", "12 okien", "21 okien", "22 okna"].map(String::from));
    assert_eq!(long_date(day), "czwartek, 24 grudnia");
    set_language(Lang::Ru);
    assert_eq!(tr("Start with Windows"), "Запускать вместе с Windows");
    assert_eq!(tr("Unknown key"), "Unknown key");
    assert_eq!(long_date(day), "четверг, 24 декабря");
    assert_eq!((month(12), weekday_short(3)), ("Декабрь", "чт"));
    assert_eq!(exact(90), "1м 30с");
    assert_eq!([f(0), f(1), f(3), f(5), f(11), f(14)], ["0 окон", "1 окно", "3 окна", "5 окон", "11 окон", "14 окон"].map(String::from));
    assert_eq!([f(21), f(22), f(111), f(113), f(121)], ["21 окно", "22 окна", "111 окон", "113 окон", "121 окно"].map(String::from));
    set_language(Lang::En);
    assert_eq!(long_date(day), "Thursday, December 24");
    assert_eq!(tr("Start"), "Start");
}
