//! The words of the song that is playing: the LRC format, and asking lrclib.net for them.
use serde_json::Value;

/// One line of the lyrics and when it is sung: seconds from the start of the song.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: f64,
    pub text: String,
}

/// Timed lyrics, in the order they are sung.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
}

impl Lyrics {
    /// Read standard LRC text.
    ///
    /// `[mm:ss.xx]`, `[mm:ss.xxx]` and `[h:mm:ss.xx]` timestamps, several of them on one line,
    /// `[offset:±ms]` (a positive value makes every line later), the words of a line before
    /// their time tags (`<mm:ss.xx>`) and the usual `[ti:…]` headers are understood. Lines
    /// without a time, blank lines and times without words are left out, so an instrumental
    /// stretch is simply a time with no lines in it.
    pub fn parse(text: &str) -> Lyrics {
        let mut lines: Vec<Line> = vec![];
        let mut offset = 0.0f64;
        for raw in text.lines() {
            let mut rest = raw.trim();
            let mut times: Vec<f64> = vec![];
            while let Some(t) = rest.strip_prefix('[') {
                let Some(end) = t.find(']') else { break };
                let tag = &t[..end];
                if let Some(v) = offset_of(tag) {
                    offset = v;
                } else if let Some(sec) = stamp(tag) {
                    times.push(sec);
                } else if !is_meta(tag) {
                    break;
                }
                rest = &t[end + 1..];
            }
            if times.is_empty() {
                continue;
            }
            let text = word_tags(rest).trim().to_string();
            if text.is_empty() {
                continue;
            }
            for sec in times {
                lines.push(Line { at: sec, text: text.clone() });
            }
        }
        for l in &mut lines {
            l.at += offset;
        }
        lines.sort_by(|a, b| a.at.total_cmp(&b.at));
        lines.dedup_by(|a, b| (a.at - b.at).abs() < 1e-9 && a.text == b.text);
        Lyrics { lines }
    }

    /// The line that is being sung at `secs`: the last one whose time has come. `None` before
    /// the first line, and for lyrics without any.
    pub fn line_at(&self, secs: f64) -> Option<usize> {
        let i = self.lines.partition_point(|l| l.at <= secs + 1e-9);
        (i > 0).then(|| i - 1)
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// A time tag of an LRC line: `mm:ss`, `mm:ss.xx`, `mm:ss.xxx` or `hh:mm:ss.xx`.
fn stamp(tag: &str) -> Option<f64> {
    let mut p: Vec<&str> = tag.trim().split(':').collect();
    if !(2..=3).contains(&p.len()) {
        return None;
    }
    let sec: f64 = p.pop()?.trim().replace(',', ".").parse().ok()?;
    let min: f64 = p.pop()?.trim().parse().ok()?;
    let hour: f64 = match p.pop() {
        Some(h) => h.trim().parse().ok()?,
        None => 0.0,
    };
    (sec.is_finite() && min.is_finite() && hour.is_finite() && sec >= 0.0 && min >= 0.0 && hour >= 0.0).then_some(hour * 3600.0 + min * 60.0 + sec)
}

/// `offset:...` in milliseconds, in seconds.
fn offset_of(tag: &str) -> Option<f64> {
    let (k, v) = tag.split_once(':')?;
    k.trim().eq_ignore_ascii_case("offset").then(|| v.trim().parse::<f64>().ok().map(|ms| ms / 1000.0)).flatten()
}

/// The headers an LRC file may hold: `ti`, `ar`, `al`, `by`, `length`, …
fn is_meta(tag: &str) -> bool {
    tag.split_once(':').is_some_and(|(k, _)| k.trim().chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

/// Word-level time tags such as `<00:12.34>` are dropped; their line keeps its own time.
fn word_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// Text of an LRC file, whether it is UTF-8 or UTF-16 with a byte order mark. Bytes that fit
/// neither are read as UTF-8 with what does not fit replaced, never dropped.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(r) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(r).into_owned();
    }
    if let Some(r) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(r, false);
    }
    if let Some(r) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(r, true);
    }
    String::from_utf8_lossy(bytes).into_owned()
}
fn utf16(b: &[u8], big: bool) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| if big { u16::from_be_bytes(*c) } else { u16::from_le_bytes(*c) }).collect();
    char::decode_utf16(units).map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// One answer of lrclib.net: a recording, and its timed words if it has them.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: u64,
    pub track: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub synced: Option<String>,
}

/// The address of the search for a title and artist. `album` is only a hint, and is left out
/// when it is not known.
pub fn search_url(title: &str, artist: &str, album: &str) -> String {
    let mut url = format!("https://lrclib.net/api/search?track_name={}", crate::search::encode(title.trim()));
    if !artist.trim().is_empty() {
        url += "&artist_name=";
        url += &crate::search::encode(artist.trim());
    }
    if !album.trim().is_empty() {
        url += "&album_name=";
        url += &crate::search::encode(album.trim());
    }
    url
}

/// What lrclib.net answered to a search: its JSON list. Anything else is no answer at all.
pub fn search_results(json: &str) -> Vec<Found> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let text = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|o| {
                    let synced = o.get("syncedLyrics").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
                    Some(Found {
                        id: o.get("id").and_then(Value::as_u64)?,
                        track: text(o, "trackName"),
                        artist: text(o, "artistName"),
                        album: text(o, "albumName"),
                        duration: o.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
                        synced,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn norm(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// How well one answer fits the song that is playing. `None`: it is not this song.
fn fits(c: &Found, title: &str, artist: &str, duration: f64) -> Option<i32> {
    if c.synced.as_deref().is_none_or(|s| s.trim().is_empty()) {
        return None;
    }
    let (t, ct) = (norm(title), norm(&c.track));
    let mut score = if t.is_empty() || ct.is_empty() {
        return None;
    } else if ct == t {
        100
    } else if ct.contains(&t) || t.contains(&ct) {
        40
    } else {
        return None;
    };
    if !artist.trim().is_empty() {
        let (a, ca) = (norm(artist), norm(&c.artist));
        score += if !ca.is_empty() && a == ca {
            60
        } else if !ca.is_empty() && (ca.contains(&a) || a.contains(&ca)) {
            20
        } else {
            -50
        };
    }
    if duration > 0.0 && c.duration > 0.0 {
        let d = (duration - c.duration).abs();
        if d <= 3.0 {
            score += 60;
        } else if d <= 8.0 {
            score -= 20;
        } else {
            return None;
        }
    }
    Some(score)
}

/// The answer to show: the closest fitting recording with timed words. `None` when nothing
/// fits well enough — the panel then says there are no lyrics rather than showing others'.
pub fn choose<'a>(found: &'a [Found], title: &str, artist: &str, duration: f64) -> Option<&'a Found> {
    let mut best: Option<(i32, f64, &Found)> = None;
    for c in found {
        let Some(s) = fits(c, title, artist, duration) else { continue };
        if s < 60 {
            continue;
        }
        let gap = if duration > 0.0 && c.duration > 0.0 { (duration - c.duration).abs() } else { 0.0 };
        if best.is_none_or(|(bs, bg, _)| s > bs || (s == bs && gap < bg)) {
            best = Some((s, gap, c));
        }
    }
    best.map(|b| b.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times_in_every_writing() {
        let l = Lyrics::parse("[00:12.34]a\n[00:12.345]b\n[1:02.5]c\n[01:02:03.25]d\n[00:13]e\n");
        let at: Vec<f64> = l.lines.iter().map(|x| x.at).collect();
        assert_eq!(at, [12.34, 12.345, 13.0, 62.5, 3723.25]);
        assert_eq!(l.lines[4].text, "d");
    }

    #[test]
    fn several_times_belong_to_one_line_and_meta_lines_are_not_lyrics() {
        let l = Lyrics::parse("[ti:Lemon]\n[ar:Kenshi Yonezu]\n[00:01.00][01:01.00]same\n[00:02.00]\n\n[00:03.00]  \n[00:04.00]中文 <00:04.20>歌词 & symbols!\n");
        assert_eq!(l.lines.len(), 3);
        assert_eq!(l.lines.iter().filter(|x| x.text == "same").map(|x| x.at).collect::<Vec<_>>(), [1.0, 61.0]);
        assert!(l.lines.iter().all(|x| !x.text.contains("ti:") && !x.text.trim().is_empty()));
        let chinese = l.lines.iter().find(|x| x.text.contains("中文")).unwrap();
        assert_eq!((chinese.at, chinese.text.as_str()), (4.0, "中文 歌词 & symbols!"));
    }

    #[test]
    fn the_offset_shifts_every_line_and_the_words_follow_the_time() {
        let l = Lyrics::parse("[offset:+500]\n[00:10.00]a\n[00:20.00]b\n");
        assert_eq!((l.lines[0].at, l.lines[1].at), (10.5, 20.5));
        let late = Lyrics::parse("[00:10.00]a\n[00:20.00]b\n[offset:-250]");
        assert_eq!((late.lines[0].at, late.lines[1].at), (9.75, 19.75));
    }

    #[test]
    fn the_line_follows_the_second_that_is_sung() {
        let l = Lyrics::parse("[00:05.00]one\n[00:10.00]two\n[00:10.00]two again\n[00:20.00]three\n");
        assert_eq!(l.line_at(0.0), None);
        assert_eq!(l.line_at(4.99), None);
        assert_eq!(l.line_at(5.0), Some(0));
        assert_eq!(l.line_at(9.99), Some(0));
        assert_eq!(l.line_at(10.0), Some(2), "several lines at one moment: the last of them is the one sung");
        assert_eq!(l.line_at(19.5), Some(2));
        assert_eq!(l.line_at(999.0), Some(3));
        assert_eq!(Lyrics::default().line_at(1.0), None);
    }

    #[test]
    fn text_that_is_not_utf8_is_still_read() {
        let utf16le: Vec<u8> = [0xFF, 0xFE].iter().copied().chain("你好".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&utf16le), "你好");
        let be: Vec<u8> = [0xFE, 0xFF].iter().copied().chain("abc".encode_utf16().flat_map(|u| u.to_be_bytes())).collect();
        assert_eq!(decode(&be), "abc");
        assert_eq!(decode(b"\xEF\xBB\xBFhi"), "hi");
        assert_eq!(decode("é".as_bytes()), "é");
        assert!(!decode(&[0xFF, 0xFF, 0xFF]).is_empty());
    }

    #[test]
    fn an_answer_of_lrclib_is_read_and_the_right_one_is_chosen() {
        let json = r#"[
            {"id":1,"trackName":"Song","artistName":"Artist","albumName":"A","duration":100.0,"syncedLyrics":"[00:01.00]hi"},
            {"id":2,"trackName":"Song","artistName":"Artist","albumName":"A","duration":300.0,"syncedLyrics":"[00:01.00]other"},
            {"id":3,"trackName":"Another","artistName":"Artist","albumName":"A","duration":100.0,"syncedLyrics":"[00:01.00]no"},
            {"id":4,"trackName":"Song","artistName":"Other","albumName":"A","duration":100.0,"syncedLyrics":null}
        ]"#;
        let got = search_results(json);
        assert_eq!(got.len(), 4);
        assert_eq!(got[0].id, 1);
        assert_eq!(choose(&got, "Song", "Artist", 100.0).map(|c| c.id), Some(1));
        assert_eq!(choose(&got, "Song", "Artist", 100.0).and_then(|c| c.synced.as_deref()), Some("[00:01.00]hi"));
        // A cover as long as the original is not the song 200 seconds away.
        assert_eq!(choose(&got, "Song", "Artist", 298.0).map(|c| c.id), Some(2));
        assert_eq!(choose(&got, "Song", "Artist", 290.0), None);
        // Nothing that fits: no lyrics is better than somebody else's.
        assert_eq!(choose(&got, "Song", "Artist", 1000.0), None);
        assert_eq!(choose(&got, "Unrelated", "Artist", 100.0), None);
        assert!(search_results("not json").is_empty());
    }

    #[test]
    fn the_search_address_escapes_what_the_singer_wrote() {
        let u = search_url("Lemon & \"Tea\"", "米津玄師", "");
        assert!(u.starts_with("https://lrclib.net/api/search?track_name="));
        assert!(u.contains("%26") && u.contains("%22") && u.contains("%E7%B1%B3%E6%B4%A5"));
        assert!(!u.contains("album_name"));
        let u = search_url("a", "", "b c");
        assert!(u.contains("album_name=b%20c") && !u.contains("artist_name"));
    }
}
