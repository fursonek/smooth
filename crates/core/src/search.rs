//! Ranking for Start and Alt+Tab: accent-blind, pinyin-aware, forgiving, and fast enough to run on every key.
use pinyin::ToPinyinMulti;

pub fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' | 'ľ' | 'ĺ' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ő' => 'o',
        'ř' | 'ŕ' => 'r',
        'ś' | 'š' | 'ß' | 'ș' | 'ş' => 's',
        'ť' | 'ț' | 'ţ' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere.
pub fn score(query: &str, name: &str) -> Option<i32> {
    let name: Vec<char> = name.chars().collect();
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let units = pinyin_units(&name, &low, &start);
    let mut total = 0;
    let mut any = false;
    for word in query.split_whitespace() {
        any = true;
        let q: Vec<char> = word.chars().map(fold).collect();
        let direct = word_score(&q, &low, &start);
        let py = units.as_deref().and_then(|u| pinyin_word_score(&q, u));
        total += direct.max(py)?;
    }
    any.then_some(total - (low.len() as i32) / 4)
}

struct Unit {
    literal: char,
    readings: Vec<&'static str>,
    can_start: bool,
}

fn pinyin_units(name: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<Vec<Unit>> {
    if !name.iter().any(|c| c.to_pinyin_multi().is_some()) {
        return None;
    }
    let mut units = Vec::with_capacity(name.len());
    let mut prev_han = false;
    for i in 0..name.len() {
        if let Some(multi) = name[i].to_pinyin_multi() {
            let mut readings = Vec::new();
            for p in multi {
                let s = p.plain();
                if !s.is_empty() && !readings.contains(&s) {
                    readings.push(s);
                }
            }
            units.push(Unit { literal: low[i], readings, can_start: true });
            prev_han = true;
        } else if low[i].is_alphanumeric() {
            units.push(Unit { literal: low[i], readings: Vec::new(), can_start: units.is_empty() || prev_han || start(i) });
            prev_han = false;
        } else {
            prev_han = false;
        }
    }
    (!units.is_empty()).then_some(units)
}

#[inline]
fn py_eq(qc: char, pb: u8, idx: usize, py: &[u8]) -> bool {
    qc == pb as char || (idx == 1 && matches!(py[0], b'l' | b'n') && ((pb == b'u' && qc == 'v') || (pb == b'v' && qc == 'u')))
}

#[inline]
fn unit_matches_initial(u: &Unit, c: char) -> bool {
    u.literal == c || u.readings.iter().any(|py| py.as_bytes().first().is_some_and(|&b| b as char == c))
}

fn pinyin_word_score(q: &[char], units: &[Unit]) -> Option<i32> {
    let q_len = q.len();
    if q_len == 0 || units.is_empty() {
        return None;
    }
    let mut best: Option<i32> = None;
    let mut cur = vec![-1i16; q_len + 1];
    let mut next = vec![-1i16; q_len + 1];
    for start_idx in 0..units.len() {
        if !units[start_idx].can_start || (start_idx > 0 && q_len < 2) {
            continue;
        }
        cur.fill(-1);
        cur[0] = 0;
        for u in start_idx..units.len() {
            next.fill(-1);
            let unit = &units[u];
            let mut any_next = false;
            for qi in 0..q_len {
                let full = cur[qi];
                if full < 0 {
                    continue;
                }
                if q[qi] == unit.literal {
                    let cand = full + 1;
                    if cand > next[qi + 1] {
                        next[qi + 1] = cand;
                        any_next = true;
                    }
                }
                let rem = q_len - qi;
                for &py in &unit.readings {
                    let pb = py.as_bytes();
                    let mut m = 0;
                    while m < pb.len() && m < rem && py_eq(q[qi + m], pb[m], m, pb) {
                        m += 1;
                    }
                    if m == 0 {
                        continue;
                    }
                    if m == pb.len() {
                        let cand = full + 1;
                        if cand > next[qi + m] {
                            next[qi + m] = cand;
                            any_next = true;
                        }
                    } else if m == rem && full > next[q_len] {
                        next[q_len] = full;
                        any_next = true;
                    }
                    if pb.len() > 1 && full > next[qi + 1] {
                        next[qi + 1] = full;
                        any_next = true;
                    }
                    if m >= 2 && pb.len() > 2 && matches!(&pb[..2], b"zh" | b"ch" | b"sh") && full > next[qi + 2] {
                        next[qi + 2] = full;
                        any_next = true;
                    }
                }
            }
            if next[q_len] >= 0 {
                let end_idx = u + 1;
                let matched_units = (end_idx - start_idx) as i32;
                let full_count = next[q_len] as i32;
                let all_full = full_count == matched_units;
                let covers_start = start_idx == 0;
                let covers_all = covers_start && end_idx == units.len();
                let base = if covers_all && all_full {
                    900
                } else if covers_start && all_full {
                    750
                } else if covers_all {
                    600 + full_count * 20
                } else if covers_start {
                    500 + full_count * 20
                } else if all_full {
                    550 - start_idx.min(40) as i32 * 2
                } else {
                    400 - start_idx.min(40) as i32 * 2 + full_count * 15
                };
                best = best.max(Some(base + q_len as i32 * 4));
            }
            std::mem::swap(&mut cur, &mut next);
            if !any_next {
                break;
            }
        }
    }
    if best.is_some() || q_len < 3 {
        return best;
    }
    // Initials in order with small gaps (e.g. "txyy" -> "腾讯QQ音乐").
    (0..units.len())
        .filter(|&i| units[i].can_start && unit_matches_initial(&units[i], q[0]))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next_pos = units[at + 1..].iter().position(|u| unit_matches_initial(u, c))?;
                gaps += next_pos as i32;
                at += next_pos + 1;
            }
            (gaps <= q_len as i32).then_some(200 - gaps * 15)
        })
        .max()
}

fn word_score(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n > low.len() {
        return None;
    }
    let mut best: Option<i32> = None;
    for i in 0..=low.len() - n {
        if low[i..i + n] == *q {
            let s = if i == 0 && n == low.len() {
                1000
            } else if i == 0 {
                800
            } else if start(i) {
                600
            } else {
                300 - i.min(40) as i32
            };
            best = best.max(Some(s + n as i32 * 4));
        }
    }
    if best.is_some() {
        return best;
    }
    // Initials: "vsc" finds Visual Studio Code.
    let initials: Vec<char> = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]).collect();
    if n >= 2 && initials.starts_with(q) {
        return Some(500 + n as i32 * 4);
    }
    // Letters in order, starting at a word, without big holes.
    if n < 3 {
        return None;
    }
    (0..low.len())
        .filter(|&i| low[i] == q[0] && start(i))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next = low[at + 1..].iter().position(|&x| x == c)?;
                gaps += next as i32;
                at += next + 1;
            }
            (gaps <= n as i32).then_some(200 - gaps * 15)
        })
        .max()
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => ("Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `example.com/x` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    if ["https://", "http://"].iter().any(|s| q.get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s))) {
        return (q.len() > 10).then(|| q.to_string());
    }
    let host = q.split(['/', '?', '#']).next()?;
    let (host, port) = host.split_once(':').unwrap_or((host, "443"));
    let tld = host.rsplit('.').next()?.to_ascii_lowercase();
    let known = ["com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs"];
    (host.contains('.') && !host.starts_with('.') && !host.contains('@') && port.parse::<u16>().is_ok() && known.contains(&tld.as_str())).then(|| format!("https://{q}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn ranks() {
        let apps = ["Visual Studio Code", "Discord", "Disk Cleanup", "Microsoft Edge", "Settings", "Źródło", "Paint 3D", "Notepad++", "Steam"];
        assert_eq!(best("disc", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("zrodlo", &apps), Some("Źródło"));
        assert_eq!(best("edge mic", &apps), Some("Microsoft Edge"));
        assert_eq!(best("dscrd", &apps), Some("Discord"));
        assert_eq!(best("qqq", &apps), None);
        assert_eq!(best("", &apps), None);
        assert!(score("steam", "Steam") > score("steam", "Steam Support Center"));
    }
    #[test]
    fn accents_need_not_be_typed() {
        for (typed, name) in
            [("priklad", "Příklad"), ("tazky", "Ťažký"), ("dabel", "Ďábel"), ("lubica", "Ľubica"), ("erzsebet furdo", "Erzsébet Fürdő"), ("stiri tari", "Știri Țări"), ("dorde", "Đorđe")]
        {
            assert!(score(typed, name).is_some(), "{typed}");
            assert_eq!(score(typed, name), score(name, name), "{typed}");
        }
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        assert_eq!(as_url("hello world.com"), None);
        for q in ["GITHUB.COM", "example.com:8443/x", "example.com?q=a.b", "example.com#top"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        assert_eq!(as_url("HTTPS://Example.com").as_deref(), Some("HTTPS://Example.com"));
        for q in ["ola@example.com", "example.com:x", "example.com:", "example.com:99999", "notes.txt?a.com", ".com:80", "https://"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
    }
    #[test]
    fn pinyin_fuzzy() {
        let apps = ["网易云音乐", "微信", "企业微信", "微信输入法", "QQ音乐", "百度网盘", "剪映专业版", "腾讯QQ音乐", "绿色软件", "重启", "Visual Studio Code"];
        // Initials (首字母)
        assert_eq!(best("wyy", &apps), Some("网易云音乐"));
        assert_eq!(best("wyyyy", &apps), Some("网易云音乐"));
        assert_eq!(best("wx", &apps), Some("微信"));
        assert_eq!(best("qywx", &apps), Some("企业微信"));
        assert_eq!(best("bdwp", &apps), Some("百度网盘"));
        // Full pinyin (全拼)
        assert_eq!(best("weixin", &apps), Some("微信"));
        assert_eq!(best("wangyiyunyinyue", &apps), Some("网易云音乐"));
        assert_eq!(best("wangyiyun", &apps), Some("网易云音乐"));
        assert_eq!(best("qqyinyue", &apps), Some("QQ音乐"));
        assert_eq!(best("qqyy", &apps), Some("QQ音乐"));
        // Mixed full + initials / partial prefix (简拼 + 全拼混合)
        assert_eq!(best("weix", &apps), Some("微信"));
        assert_eq!(best("wxin", &apps), Some("微信"));
        assert_eq!(best("wangyy", &apps), Some("网易云音乐"));
        assert_eq!(best("yinyue", &apps), Some("QQ音乐"));
        assert!(score("yinyue", "网易云音乐").is_some());
        // Polyphone (多音字): 乐(yue/le), 重(chong/zhong)
        assert_eq!(best("chongqi", &apps), Some("重启"));
        assert_eq!(best("cq", &apps), Some("重启"));
        // ü -> v/u tolerance
        assert_eq!(best("lvse", &apps), Some("绿色软件"));
        assert_eq!(best("luse", &apps), Some("绿色软件"));
        // Multi-word pinyin & mixed Chinese+pinyin
        assert_eq!(best("wangyi yinyue", &apps), Some("网易云音乐"));
        assert_eq!(best("网易yy", &apps), Some("网易云音乐"));
        // Subsequence fallback with gaps
        assert_eq!(best("txyy", &apps), Some("腾讯QQ音乐"));
        // Ranking order: exact full pinyin > prefix > mid-match
        assert!(score("weixin", "微信") > score("weixin", "微信输入法"));
        assert!(score("weixin", "微信输入法") > score("weixin", "企业微信"));
        assert!(score("wx", "微信") > score("wx", "微信输入法"));
        assert!(score("wx", "微信输入法") > score("wx", "企业微信"));
        // Non-matching
        assert_eq!(score("zzz", "微信"), None);
        assert_eq!(score("abc", "网易云音乐"), None);
    }
}
