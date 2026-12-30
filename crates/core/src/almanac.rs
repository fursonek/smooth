//! What a Vietnamese almanac says about a day. It is written as at home, whatever the language of the program: other languages
//! have no words for most of it.
use crate::calendars::{lunar, sector};
use crate::date::Date;

/// The clock of Hanoi.
const HOURS: f64 = 7.0;
/// The Julian day number of 1970-01-01.
const EPOCH: i64 = 2_440_588;

const STEMS: [&str; 10] = ["Giáp", "Ất", "Bính", "Đinh", "Mậu", "Kỷ", "Canh", "Tân", "Nhâm", "Quý"];
const BRANCHES: [&str; 12] = ["Tý", "Sửu", "Dần", "Mão", "Thìn", "Tỵ", "Ngọ", "Mùi", "Thân", "Dậu", "Tuất", "Hợi"];

/// From the spring equinox on, one for every 15° of the way of the sun.
const TERMS: [&str; 24] = [
    "Xuân phân",
    "Thanh minh",
    "Cốc vũ",
    "Lập hạ",
    "Tiểu mãn",
    "Mang chủng",
    "Hạ chí",
    "Tiểu thử",
    "Đại thử",
    "Lập thu",
    "Xử thử",
    "Bạch lộ",
    "Thu phân",
    "Hàn lộ",
    "Sương giáng",
    "Lập đông",
    "Tiểu tuyết",
    "Đại tuyết",
    "Đông chí",
    "Tiểu hàn",
    "Đại hàn",
    "Lập xuân",
    "Vũ thủy",
    "Kinh trập",
];
const OFFICERS: [&str; 12] = ["Kiến", "Trừ", "Mãn", "Bình", "Định", "Chấp", "Phá", "Nguy", "Thành", "Thu", "Khai", "Bế"];
const STARS: [&str; 28] = [
    "Giác", "Cang", "Đê", "Phòng", "Tâm", "Vĩ", "Cơ", "Đẩu", "Ngưu", "Nữ", "Hư", "Nguy", "Thất", "Bích", "Khuê", "Lâu", "Vị", "Mão", "Tất", "Chủy", "Sâm", "Tỉnh", "Quỷ", "Liễu", "Tinh", "Trương",
    "Dực", "Chẩn",
];
/// Two days in a row share one.
const ELEMENTS: [&str; 30] = [
    "Hải Trung Kim",
    "Lư Trung Hỏa",
    "Đại Lâm Mộc",
    "Lộ Bàng Thổ",
    "Kiếm Phong Kim",
    "Sơn Đầu Hỏa",
    "Giản Hạ Thủy",
    "Thành Đầu Thổ",
    "Bạch Lạp Kim",
    "Dương Liễu Mộc",
    "Tuyền Trung Thủy",
    "Ốc Thượng Thổ",
    "Tích Lịch Hỏa",
    "Tùng Bách Mộc",
    "Trường Lưu Thủy",
    "Sa Trung Kim",
    "Sơn Hạ Hỏa",
    "Bình Địa Mộc",
    "Bích Thượng Thổ",
    "Kim Bạch Kim",
    "Phú Đăng Hỏa",
    "Thiên Hà Thủy",
    "Đại Trạch Thổ",
    "Thoa Xuyến Kim",
    "Tang Đố Mộc",
    "Đại Khê Thủy",
    "Sa Trung Thổ",
    "Thiên Thượng Hỏa",
    "Thạch Lựu Mộc",
    "Đại Hải Thủy",
];
/// The twelve spirits that take turns over days and hours, and whether they are kind.
const SPIRITS: [(&str, bool); 12] = [
    ("Thanh Long", true),
    ("Minh Đường", true),
    ("Thiên Hình", false),
    ("Chu Tước", false),
    ("Kim Quỹ", true),
    ("Bảo Quang", true),
    ("Bạch Hổ", false),
    ("Ngọc Đường", true),
    ("Thiên Lao", false),
    ("Nguyên Vũ", false),
    ("Tư Mệnh", true),
    ("Câu Trận", false),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Almanac {
    /// The day and the month of the lunar calendar.
    pub lunar: (i64, i64),
    pub leap: bool,
    /// The names of the day, the month and the year in the cycle of sixty.
    pub day: String,
    pub month: String,
    pub year: String,
    pub term: &'static str,
    pub element: &'static str,
    pub officer: &'static str,
    pub star: &'static str,
    /// The sign that does not get along with the day.
    pub clash: &'static str,
    pub spirit: &'static str,
    pub good: bool,
    /// The kind hours: their sign, and when each begins and ends.
    pub hours: Vec<(&'static str, u8, u8)>,
    /// Feasts, and days on which people start nothing important.
    pub notes: Vec<&'static str>,
}

impl Almanac {
    pub fn of(date: Date) -> Self {
        let jd = date.days() + EPOCH;
        let l = lunar(date.days(), HOURS);
        let (d, m) = (date.days() - l.first + 1, l.number);
        // The last months reach into the next year of the other calendar.
        let y = date.y as i64 - (m > 10 && date.m < 3) as i64;
        let (stem, branch) = ((jd + 9).rem_euclid(10), (jd + 1).rem_euclid(12));
        // The term that begins in the course of the day counts for all of it.
        let term = sector(date.days() + 1, HOURS, 24);
        // Officers follow the months of the sun, of which the first begins with Lập xuân.
        let sun_month = 2 + (term + 3) % 24 / 2;
        let spirit = |first: i64, at: i64| SPIRITS[(at - first).rem_euclid(12) as usize];
        let today = spirit(2 * (m - 1), branch);
        let hours = (0..12).filter(|h| spirit(8 + 2 * branch, *h).1).map(|h| (BRANCHES[h as usize], ((h * 2 + 23) % 24) as u8, (h * 2 + 1) as u8)).collect();
        Self {
            lunar: (d, m),
            leap: l.leap,
            day: name(stem, branch),
            month: name(y * 12 + m + 3, m + 1),
            year: name(y + 6, y + 8),
            term: TERMS[term as usize],
            element: ELEMENTS[((6 * stem - 5 * branch).rem_euclid(60) / 2) as usize],
            officer: OFFICERS[(branch - sun_month).rem_euclid(12) as usize],
            star: STARS[(jd + 11).rem_euclid(28) as usize],
            clash: BRANCHES[((branch + 6) % 12) as usize],
            spirit: today.0,
            good: today.1,
            hours,
            notes: notes(date, (d, m), l.leap),
        }
    }
}

/// One of the sixty names made of a stem and a branch, each counted from its first.
fn name(stem: i64, branch: i64) -> String {
    format!("{} {}", STEMS[stem.rem_euclid(10) as usize], BRANCHES[branch.rem_euclid(12) as usize])
}

fn notes(date: Date, (d, m): (i64, i64), leap: bool) -> Vec<&'static str> {
    let mut all = vec![];
    all.extend(match (date.d, date.m) {
        (1, 1) => Some("Tết Dương lịch"),
        (30, 4) => Some("Ngày Giải phóng miền Nam"),
        (1, 5) => Some("Quốc tế Lao động"),
        (2, 9) => Some("Quốc khánh"),
        _ => None,
    });
    // A feast is not kept a second time in a leap month.
    all.extend(match (d, m) {
        _ if leap => None,
        (1..=3, 1) => Some("Tết Nguyên Đán"),
        (15, 1) => Some("Tết Nguyên Tiêu"),
        (3, 3) => Some("Tết Hàn thực"),
        (10, 3) => Some("Giỗ Tổ Hùng Vương"),
        (15, 4) => Some("Lễ Phật Đản"),
        (5, 5) => Some("Tết Đoan Ngọ"),
        (15, 7) => Some("Lễ Vu Lan"),
        (15, 8) => Some("Tết Trung Thu"),
        (23, 12) => Some("Ông Công Ông Táo"),
        (29 | 30, 12) if lunar(date.days() + 1, HOURS).first == date.days() + 1 => Some("Giao thừa"),
        _ => None,
    });
    match d {
        5 | 14 | 23 => all.push("Nguyệt kỵ"),
        3 | 7 | 13 | 18 | 22 | 27 => all.push("Tam nương"),
        _ => {}
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(y: i32, m: u8, d: u8) -> Almanac {
        Almanac::of(Date::new(y, m, d))
    }
    /// Compared with what baohatinh.vn prints for these days.
    #[test]
    fn like_a_printed_one() {
        let a = of(2026, 12, 30);
        assert_eq!((a.lunar, a.leap, a.day.as_str(), a.month.as_str(), a.year.as_str()), ((22, 11), false, "Mậu Dần", "Canh Tý", "Bính Ngọ"));
        assert_eq!((a.term, a.element, a.officer, a.star, a.good), ("Đông chí", "Thành Đầu Thổ", "Mãn", "Sâm", false));
        assert_eq!(a.hours, [("Tý", 23, 1), ("Sửu", 1, 3), ("Thìn", 7, 9), ("Tỵ", 9, 11), ("Mùi", 13, 15), ("Tuất", 19, 21)]);
        let a = of(2026, 2, 17);
        assert_eq!((a.day.as_str(), a.month.as_str(), a.element, a.officer, a.star), ("Nhâm Tuất", "Canh Dần", "Đại Hải Thủy", "Thành", "Thất"));
        assert_eq!(a.hours.iter().map(|h| h.0).collect::<Vec<_>>(), ["Dần", "Thìn", "Tỵ", "Thân", "Dậu", "Hợi"]);
    }
    #[test]
    fn years_begin_with_the_first_month() {
        for (y, m, d, year) in [(2026, 1, 1, "Ất Tỵ"), (2026, 2, 16, "Ất Tỵ"), (2026, 2, 17, "Bính Ngọ"), (2026, 12, 31, "Bính Ngọ"), (2024, 2, 10, "Giáp Thìn"), (2033, 12, 31, "Quý Sửu")]
        {
            assert_eq!(of(y, m, d).year, year, "{y}-{m}-{d}");
        }
        assert!(of(2025, 7, 25).leap && !of(2025, 7, 24).leap);
    }
    #[test]
    fn feasts() {
        assert_eq!(of(2026, 2, 16).notes, ["Giao thừa"]);
        assert_eq!(of(2026, 2, 17).notes, ["Tết Nguyên Đán"]);
        assert_eq!(of(2026, 9, 25).notes, ["Tết Trung Thu"]);
        assert_eq!(of(2026, 12, 30).notes, ["Tam nương"]);
    }
    #[test]
    fn every_day_has_six_good_hours() {
        let first = Date::new(2020, 1, 1);
        for n in 0..4000 {
            let a = Almanac::of(first.add(n));
            assert_eq!(a.hours.len(), 6);
        }
    }
}
