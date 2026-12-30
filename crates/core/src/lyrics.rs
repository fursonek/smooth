//! The words of a song and when each line of them is sung.
use crate::search::encode;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds from the start.
    pub at: f64,
    /// Empty while nobody sings.
    pub text: String,
}
/// One recording of a song.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub duration: f64,
    pub lines: Arc<[Line]>,
}

/// Seconds in `mm:ss`, `mm:ss.xx` or `mm:ss:xx`.
fn time(s: &str) -> Option<f64> {
    let (m, rest) = s.split_once(':')?;
    let m: u32 = m.trim().parse().ok()?;
    let s: f64 = rest.trim().replacen(':', ".", 1).parse().ok()?;
    (s.is_finite() && (0.0..60.0).contains(&s)).then_some(m as f64 * 60.0 + s)
}
/// Lines like `[01:02.50] words`, with several times in front if they are sung again.
pub fn parse(lrc: &str) -> Vec<Line> {
    let (mut out, mut offset) = (vec![], 0.0);
    for l in lrc.lines() {
        let (mut rest, mut times) = (l.trim(), vec![]);
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            if let Some(t) = time(tag) {
                times.push(t);
            } else if let Some(ms) = tag.strip_prefix("offset:").and_then(|o| o.trim().parse::<i32>().ok()) {
                offset = ms as f64 / 1000.0;
            } else {
                break;
            }
            rest = after.trim_start();
        }
        out.extend(times.into_iter().map(|at| Line { at, text: rest.trim().to_string() }));
    }
    // A positive offset means the words come sooner.
    out.iter_mut().for_each(|l| l.at = (l.at - offset).max(0.0));
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// The title without what shops and video sites add to it.
fn plain(title: &str) -> String {
    const WORDS: [&str; 8] = ["feat", "featuring", "ft", "audio", "áudio", "explicit", "4k", "hd"];
    const BEGINNINGS: [&str; 7] = ["official", "video", "vídeo", "clipe", "lyric", "remaster", "visuali"];
    let quoted_from = |s: &str| {
        let trimmed = s.trim_start_matches(['(', '[', ' ']);
        let rest = trimmed.get(..5).filter(|p| p.eq_ignore_ascii_case("from ")).map(|_| trimmed[5..].trim_start())?;
        let (open, close) = match rest.chars().next()? {
            '"' => ('"', '"'),
            '\'' => ('\'', '\''),
            '“' => ('“', '”'),
            '‘' => ('‘', '’'),
            _ => return None,
        };
        let after = rest[open.len_utf8()..].trim_end_matches([')', ']', ' ']);
        (after.len() > close.len_utf8() && after.ends_with(close)).then_some(())
    };
    let extra = |s: &str| quoted_from(s).is_some() || s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w) || BEGINNINGS.iter().any(|b| w.starts_with(b)));
    let mut t = title.trim().to_string();
    while let Some(open) = t.char_indices().filter(|c| matches!(c.1, '(' | '[')).map(|c| c.0).find(|i| extra(t[*i..].split([')', ']']).next().unwrap_or(""))) {
        let end = t[open..].find([')', ']']).map_or(t.len(), |e| open + e + 1);
        t.replace_range(open..end, "");
    }
    if let Some((song, more)) = t.rsplit_once(" - ") {
        if extra(more) {
            t = song.to_string();
        }
    }
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        title.trim().to_string()
    } else {
        t
    }
}
/// Split multi-artist credits joined by `,`, `;`, `&`, `feat.`, `ft.`, `featuring`, or `x`.
fn split_artists(artist: &str) -> Vec<&str> {
    let mut parts = vec![artist];
    for sep in [",", ";", " & ", " feat. ", " ft. ", " featuring ", " x "] {
        let mut next = Vec::new();
        for p in parts {
            let lower = p.to_ascii_lowercase();
            let mut start = 0;
            while let Some(rel) = lower[start..].find(sep) {
                let idx = start + rel;
                next.push(&p[start..idx]);
                start = idx + sep.len();
            }
            next.push(&p[start..]);
        }
        parts = next;
    }
    parts.into_iter().map(str::trim).filter(|s| !s.is_empty()).collect()
}
/// Addresses to try in order for a song: first the full artist string, then up to the first two
/// individual artists when players join multiple credits (e.g. Spotify).
pub fn addresses(title: &str, artist: &str, duration: f64) -> Vec<String> {
    let artist = artist.trim().trim_end_matches(" - Topic").trim_end_matches("VEVO").trim();
    if title.trim().is_empty() || artist.is_empty() || duration > 0.0 && !(40.0..1200.0).contains(&duration) {
        return vec![];
    }
    // Video sites put the artist in front, and some channels leave out the spaces of the name. This goes before
    // anything else is cut away: "Video Games" behind it is the song.
    let name = |s: &str| s.split_whitespace().collect::<String>().to_lowercase();
    let (artist, title) = title.split_once(" - ").filter(|(a, _)| name(a) == name(artist)).unwrap_or((artist, title));
    let clean_title = plain(title);
    let mut out = Vec::new();
    let mut push_unique = |a: &str| {
        let u = format!("https://lrclib.net/api/search?track_name={}&artist_name={}", encode(&clean_title), encode(a));
        if !out.contains(&u) {
            out.push(u);
        }
    };
    push_unique(artist.trim());
    for a in split_artists(artist).into_iter().take(2) {
        push_unique(a);
    }
    out
}
/// Where to ask for a song; `None` for what is hardly one.
pub fn address(title: &str, artist: &str, duration: f64) -> Option<String> {
    addresses(title, artist, duration).into_iter().next()
}
/// The recordings in an answer that say when each line is sung.
pub fn songs(json: &str) -> Vec<Song> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let song = |x: &Value| {
        let lines = parse(x["syncedLyrics"].as_str()?);
        (lines.len() > 1).then_some(Song { duration: x["duration"].as_f64()?, lines: lines.into() })
    };
    v.as_array().into_iter().flatten().filter_map(song).collect()
}
/// Whether a UI language code uses Latin script (so Latin/romanised lyrics are preferred when both exist).
pub fn ui_is_latin(lang: &str) -> bool {
    let base = lang.split('-').next().unwrap_or(lang).to_lowercase();
    !matches!(base.as_str(), "ar" | "bg" | "bn" | "el" | "fa" | "hi" | "ja" | "kk" | "ko" | "ru" | "th" | "uk" | "zh")
}
/// Whether most of the letters in `lines` are Latin (English, Hinglish, and other romanised lyrics).
fn is_latin(lines: &[Line]) -> bool {
    let (mut latin, mut total) = (0usize, 0usize);
    for c in lines.iter().flat_map(|l| l.text.chars()).filter(|c| c.is_alphabetic()) {
        total += 1;
        if c.is_ascii_alphabetic() || matches!(c, '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}') {
            latin += 1;
        }
    }
    total > 0 && latin * 2 > total
}
/// The recording that is as long as what is playing, preferring Latin-script lyrics when `prefer_latin` is set.
/// In a recording of another length the words would come at the wrong time.
pub fn pick(songs: &[Song], duration: f64, prefer_latin: bool) -> Option<&Song> {
    let off = |s: &Song| (s.duration - duration).abs();
    songs.iter().filter(|s| duration > 0.0 && off(s) <= 3.0).min_by(|a, b| {
        let script = if prefer_latin { (!is_latin(&a.lines)).cmp(&!is_latin(&b.lines)) } else { std::cmp::Ordering::Equal };
        script.then_with(|| off(a).total_cmp(&off(b)))
    })
}
/// The line at `t`, unless the first one is still to come.
pub fn line_at(lines: &[Line], t: f64) -> Option<usize> {
    lines.partition_point(|l| l.at <= t).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_lines_in_order() {
        let l = parse("[ar:Somebody]\n[00:12.50] First\n[01:02.00][00:30:25] Again \n[00:20.00]\nno time\n[99] [00:61.0] odd\n[00:01.5");
        let want = [(12.5, "First"), (20.0, ""), (30.25, "Again"), (62.0, "Again")];
        assert_eq!(l, want.map(|(at, text)| Line { at, text: text.into() }));
        assert_eq!(parse("[offset:500]\n[00:02.00]a\n[00:00.10]b").iter().map(|l| l.at).collect::<Vec<_>>(), [0.0, 1.5]);
        assert_eq!([0.0, 12.5, 29.0, 500.0].map(|t| line_at(&l, t)), [None, Some(0), Some(1), Some(3)]);
    }
    #[test]
    fn asks_for_the_song_itself() {
        for (title, want) in [
            ("Song (feat. Other) [Official Video]", "Song"),
            ("Song - 2011 Remaster", "Song"),
            ("Song (Part 2)", "Song (Part 2)"),
            ("Song - Live", "Song - Live"),
            ("Canção (Clipe Oficial", "Canção"),
            ("(Official Video)", "(Official Video)"),
            ("Song (Defeated)", "Song (Defeated)"),
            ("Song (Remastered 2009) [HD]", "Song"),
            ("Kesariya (From \"Brahmastra\")", "Kesariya"),
            ("Uljhe Hue - From \"Uljhe Hue\"", "Uljhe Hue"),
            ("Laufey - From The Start", "Laufey - From The Start"),
            ("Song - From Now On", "Song - From Now On"),
            ("Song (From The Vault)", "Song (From The Vault)"),
            ("Song - From '95 Till Now", "Song - From '95 Till Now"),
            ("Song - From '95 to '99", "Song - From '95 to '99"),
            ("Song - From '90s Kids' Club", "Song - From '90s Kids' Club"),
            ("Song - From '95 Till Now (Don't Stop)", "Song - From '95 Till Now (Don't Stop)"),
        ] {
            assert_eq!(plain(title), want);
        }
        assert_eq!(address("Band - A Song (Official Audio)", "Band - Topic", 200.0).unwrap(), "https://lrclib.net/api/search?track_name=A%20Song&artist_name=Band");
        // The words that are cut away can also be a part of the song.
        assert_eq!(address("A Band - Video Games (Official Video)", "A Band", 200.0).unwrap(), "https://lrclib.net/api/search?track_name=Video%20Games&artist_name=A%20Band");
        // Such channels are written without spaces.
        assert_eq!(address("A Band - Song", "ABandVEVO", 200.0).unwrap(), "https://lrclib.net/api/search?track_name=Song&artist_name=A%20Band");
        assert_eq!((address("Talk", "", 200.0), address("Talk", "Channel", 5000.0), address(" ", "x", 200.0)), (None, None, None));
    }
    #[test]
    fn takes_the_recording_of_the_same_length() {
        let s = songs(
            r#"[{"duration":200.0,"syncedLyrics":"[00:01.00]a\n[00:02.00]b"},{"duration":203.4,"syncedLyrics":"[00:03.00]c\n[00:04.00]d"},{"duration":201,"syncedLyrics":null},{"duration":201,"syncedLyrics":""}]"#,
        );
        assert_eq!(s.len(), 2);
        assert_eq!([199.0, 202.9, 210.0, 0.0].map(|d| pick(&s, d, true).map(|s| s.lines[0].text.as_str())), [Some("a"), Some("c"), None, None]);
        assert!(songs("<html>").is_empty());
    }
    #[test]
    fn prefers_latin_lyrics_when_ui_is_latin() {
        let s = songs(
            r#"[
                {"duration":200.0,"syncedLyrics":"[00:01.00]तुम ही हो\n[00:05.00]अब तुम ही हो"},
                {"duration":201.5,"syncedLyrics":"[00:01.00]Tum hi ho\n[00:05.00]Ab tum hi ho"}
            ]"#,
        );
        assert_eq!(s.len(), 2);
        // Latin UI prefers Hinglish/Latin within 3.0s even if Devanagari is closer in duration.
        assert_eq!(pick(&s, 200.0, true).map(|s| s.lines[0].text.as_str()), Some("Tum hi ho"));
        // Non-Latin UI keeps the closest duration recording regardless of script.
        assert_eq!(pick(&s, 200.0, false).map(|s| s.lines[0].text.as_str()), Some("तुम ही हो"));
        // When only Devanagari is within 3.0s, Latin UI still falls back to it.
        assert_eq!(pick(&s[..1], 200.0, true).map(|s| s.lines[0].text.as_str()), Some("तुम ही हो"));
        assert!(!is_latin(&s[0].lines));
        assert!(is_latin(&s[1].lines));
        assert!(ui_is_latin("en"));
        assert!(ui_is_latin("de"));
        assert!(!ui_is_latin("hi"));
        assert!(!ui_is_latin("ja"));
        assert!(!ui_is_latin("zh-CN"));
    }
    #[test]
    fn falls_back_to_first_two_artists_for_multiple_credits() {
        let urls = addresses("Aao Milo Chalo", "Pritam, Shaan, Ustad Sultan Khan, Irshad Kamil", 326.0);
        assert_eq!(
            urls,
            vec![
                "https://lrclib.net/api/search?track_name=Aao%20Milo%20Chalo&artist_name=Pritam%2C%20Shaan%2C%20Ustad%20Sultan%20Khan%2C%20Irshad%20Kamil",
                "https://lrclib.net/api/search?track_name=Aao%20Milo%20Chalo&artist_name=Pritam",
                "https://lrclib.net/api/search?track_name=Aao%20Milo%20Chalo&artist_name=Shaan",
            ]
        );
        assert_eq!(
            addresses("Song", "Artist A FEAT. Artist B", 200.0),
            vec![
                "https://lrclib.net/api/search?track_name=Song&artist_name=Artist%20A%20FEAT.%20Artist%20B",
                "https://lrclib.net/api/search?track_name=Song&artist_name=Artist%20A",
                "https://lrclib.net/api/search?track_name=Song&artist_name=Artist%20B",
            ]
        );
        assert_eq!(addresses("Song", "Solo Artist", 200.0), vec!["https://lrclib.net/api/search?track_name=Song&artist_name=Solo%20Artist"]);
        // Non-ASCII artists whose Unicode lowercase changes byte length (e.g. Turkish 'İ') must split safely.
        assert_eq!(split_artists("İlhan İrem, Şebnem Ferah"), vec!["İlhan İrem", "Şebnem Ferah"]);
        assert_eq!(split_artists("İlhan İrem & Şebnem Ferah"), vec!["İlhan İrem", "Şebnem Ferah"]);
        assert_eq!(split_artists("DJ İpek,Çelik"), vec!["DJ İpek", "Çelik"]);
        assert!(addresses("Talk", "", 200.0).is_empty());
    }
}
