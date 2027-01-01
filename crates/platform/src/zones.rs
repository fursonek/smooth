//! The time zones Windows knows, and how late it is there.
use crate::util::{local_of, reg_bytes, reg_keys, reg_text, reg_u32, text};
use windows::core::*;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Time::DYNAMIC_TIME_ZONE_INFORMATION;

const ZONES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Time Zones";

#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    /// Such as `Tokyo Standard Time`, in every language of Windows.
    pub id: String,
    /// Such as `(UTC+09:00) Osaka, Sapporo, Tokyo`, in the language of Windows.
    pub name: String,
}
/// A clock for another time zone.
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    /// Of its zone.
    pub id: String,
    /// Only the places.
    pub name: String,
    /// So many seconds ahead of the clock of the computer.
    pub ahead: i64,
}

/// All of them from west to east, the way Windows lists them.
pub fn all() -> Vec<Zone> {
    let gone = |id: &str| reg_u32(HKEY_LOCAL_MACHINE, &format!(r"{ZONES}\{id}"), "IsObsolete") == Some(1);
    let mut all: Vec<_> = reg_keys(HKEY_LOCAL_MACHINE, ZONES).into_iter().filter(|id| !gone(id)).filter_map(|id| Some((rules(&id)?.Bias, Zone { name: name(&id)?, id }))).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    all.into_iter().map(|z| z.1).collect()
}
/// The clocks for these zones at a moment in UTC. One that Windows does not know is left out.
pub fn clocks(ids: &[String], utc: i64) -> Vec<Clock> {
    let here = crate::util::to_local(utc);
    ids.iter().filter_map(|id| Some(Clock { id: id.clone(), name: places(&name(id)?).into(), ahead: local_of(Some(&rules(id)?), utc)? - here })).collect()
}
/// The name without the difference to UTC in front of it, which is not right in summer.
pub fn places(name: &str) -> &str {
    name.strip_prefix('(').and_then(|n| n.split_once(')')).map(|n| n.1.trim()).filter(|n| !n.is_empty()).unwrap_or(name)
}

fn name(id: &str) -> Option<String> {
    let path = format!(r"{ZONES}\{id}");
    let mut b = [0u16; 256];
    let translated = unsafe {
        let mut k = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(&path), None, KEY_READ, &mut k).ok().ok()?;
        let r = RegLoadMUIStringW(k, w!("MUI_Display"), Some(PWSTR(b.as_mut_ptr())), size_of_val(&b) as u32, None, 0, None);
        let _ = RegCloseKey(k);
        r.is_ok()
    };
    if translated { Some(text(&b)) } else { reg_text(HKEY_LOCAL_MACHINE, &path, "Display") }.filter(|n| !n.is_empty())
}
/// What `TZI` holds: three numbers and two dates. By the key Windows finds the rules of other years.
fn rules(id: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    // One more zero has to stay behind the name.
    let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
    let key: Vec<u16> = id.encode_utf16().collect();
    z.TimeZoneKeyName.get_mut(..key.len()).filter(|k| !k.is_empty() && k.len() < 128)?.copy_from_slice(&key);
    let b = reg_bytes(HKEY_LOCAL_MACHINE, &format!(r"{ZONES}\{id}"), "TZI").filter(|b| b.len() == 44)?;
    let number = |at: usize| i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let date = |at: usize| {
        let n = |i: usize| u16::from_le_bytes([b[at + i * 2], b[at + i * 2 + 1]]);
        SYSTEMTIME { wYear: n(0), wMonth: n(1), wDayOfWeek: n(2), wDay: n(3), wHour: n(4), wMinute: n(5), wSecond: n(6), wMilliseconds: n(7) }
    };
    (z.Bias, z.StandardBias, z.DaylightBias, z.StandardDate, z.DaylightDate) = (number(0), number(4), number(8), date(12), date(28));
    Some(z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::date::Date;

    /// Hours ahead of UTC.
    fn hours(id: &str, day: Date) -> Option<f64> {
        let utc = day.at(12 * 60);
        Some((local_of(Some(&rules(id)?), utc)? - utc) as f64 / 3600.0)
    }
    #[test]
    fn summer_time_counts_where_there_is_any() {
        let (winter, summer) = (Date::new(2026, 1, 15), Date::new(2026, 7, 15));
        for (id, a, b) in [
            ("Tokyo Standard Time", 9.0, 9.0),
            ("India Standard Time", 5.5, 5.5),
            ("Eastern Standard Time", -5.0, -4.0),
            ("W. Europe Standard Time", 1.0, 2.0),
            ("AUS Eastern Standard Time", 11.0, 10.0),
        ] {
            assert_eq!((hours(id, winter), hours(id, summer)), (Some(a), Some(b)), "{id}");
        }
        // In America it began in April until 2006.
        assert_eq!(hours("Eastern Standard Time", Date::new(2006, 3, 20)), Some(-5.0));
        assert_eq!(hours("Eastern Standard Time", Date::new(2026, 3, 20)), Some(-4.0));
    }
    #[test]
    fn unknown_zones_are_left_out() {
        let ids = ["Nowhere", "", r"..\Time Zones", "Tokyo Standard Time"].map(String::from);
        let found = clocks(&ids, 1_800_000_000);
        assert_eq!(found.len(), 1);
        assert!(!found[0].name.is_empty() && !found[0].name.starts_with('('));
    }
    #[test]
    fn the_list_goes_from_west_to_east() {
        let all = all();
        let at = |id: &str| all.iter().position(|z| z.id == id).unwrap();
        assert!(all.len() > 100 && all.iter().all(|z| !z.name.is_empty()));
        assert!(at("Hawaiian Standard Time") < at("UTC") && at("UTC") < at("Tokyo Standard Time"));
    }
    #[test]
    fn places_go_without_the_difference() {
        assert_eq!(places("(UTC+09:00) Osaka, Sapporo, Tokyo"), "Osaka, Sapporo, Tokyo");
        assert_eq!(places("(UTC-05:00) Eastern Time (US & Canada)"), "Eastern Time (US & Canada)");
        assert_eq!((places("(UTC)"), places("Tokyo")), ("(UTC)", "Tokyo"));
    }
}
