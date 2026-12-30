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
    let extra = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w) || BEGINNINGS.iter().any(|b| w.starts_with(b)));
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
/// Where to ask for a song; `None` for what is hardly one.
pub fn address(title: &str, artist: &str, duration: f64) -> Option<String> {
    let artist = artist.trim().trim_end_matches(" - Topic").trim_end_matches("VEVO").trim();
    if title.trim().is_empty() || artist.is_empty() || duration > 0.0 && !(40.0..1200.0).contains(&duration) {
        return None;
    }
    // Video sites put the artist in front, and some channels leave out the spaces of the name. This goes before
    // anything else is cut away: "Video Games" behind it is the song.
    let name = |s: &str| s.split_whitespace().collect::<String>().to_lowercase();
    let (artist, title) = title.split_once(" - ").filter(|(a, _)| name(a) == name(artist)).unwrap_or((artist, title));
    Some(format!("https://lrclib.net/api/search?track_name={}&artist_name={}", encode(&plain(title)), encode(artist.trim())))
}
/// Kanji can look like Chinese. Keep the whole recording intact when any line has kana or Hangul.
fn other_script(s: &str) -> bool {
    s.chars().any(|c| matches!(c, 'ぁ'..='ヿ' | 'ㇰ'..='ㇿ' | 'ｦ'..='ﾟ' | '가'..='힣' | 'ㄱ'..='ㆎ'))
}

pub fn search(title: &str, artist: &str, duration: f64, language: &str, mut fetch: impl FnMut(&str) -> Option<Vec<Song>>, convert: impl Fn(&str, &str) -> String) -> Option<Vec<Song>> {
    let Some(url) = address(title, artist, duration) else { return Some(vec![]) };
    let mut found = fetch(&url)?;
    if !matches!(language, "zh-cn" | "zh-tw") || other_script(title) || other_script(artist) {
        return Some(found);
    }
    // The catalogue can have either spelling, regardless of the language of the interface.
    let mut previous = None;
    for script in ["zh-cn", "zh-tw"] {
        if pick(&found, duration).is_some() {
            break;
        }
        let alternate = address(&convert(title, script), &convert(artist, script), duration);
        if let Some(next) = alternate.filter(|u| u != &url && Some(u) != previous.as_ref()) {
            found.extend(fetch(&next)?);
            previous = Some(next);
        }
    }
    for song in &mut found {
        if song.lines.iter().any(|line| other_script(&line.text)) {
            continue;
        }
        for line in Arc::make_mut(&mut song.lines) {
            line.text = convert(&line.text, language);
        }
    }
    Some(found)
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
/// The recording that is as long as what is playing. In another one the words would come at the wrong time.
pub fn pick(songs: &[Song], duration: f64) -> Option<&Song> {
    let off = |s: &Song| (s.duration - duration).abs();
    songs.iter().filter(|s| duration > 0.0 && off(s) <= 3.0).min_by(|a, b| off(a).total_cmp(&off(b)))
}
/// The line at `t`, unless the first one is still to come.
pub fn line_at(lines: &[Line], t: f64) -> Option<usize> {
    lines.partition_point(|l| l.at <= t).checked_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tries_another_spelling_only_when_the_length_does_not_match() {
        let convert = |s: &str, lang: &str| if lang == "zh-cn" { s.replace('風', "风") } else { s.replace('风', "風") };
        let lines: Arc<[Line]> = parse("[00:01.50]風 ABC\n[00:03.00]風").into();
        for (title, target) in [("风", "zh-cn"), ("風", "zh-tw")] {
            let other = if title == "风" { "風" } else { "风" };
            let mut urls = vec![];
            let fetch = |url: &str| {
                urls.push(url.to_owned());
                Some(vec![Song { duration: if urls.len() == 1 { 100.0 } else { 200.0 }, lines: lines.clone() }])
            };
            let found = search(title, "Band", 200.0, target, fetch, convert).unwrap();
            assert_eq!(urls, [title, other].map(|t| address(t, "Band", 200.0).unwrap()));
            let line = &pick(&found, 200.0).unwrap().lines[0];
            assert_eq!(line.text, format!("{title} ABC"));
            assert_eq!(line.at, 1.5);
        }
    }
    #[test]
    fn keeps_japanese_and_avoids_extra_requests() {
        let lines = parse("[00:01.00]風\n[00:03.00]かな");
        let song = Song { duration: 200.0, lines: lines.into() };
        for (title, language, duration) in [("風", "zh-cn", 200.0), ("風", "en", 100.0), ("風の歌", "zh-cn", 100.0)] {
            let mut calls = 0;
            let fetch = |_: &str| {
                calls += 1;
                Some(vec![song.clone()])
            };
            let found = search(title, "Band", duration, language, fetch, |_, _| panic!("unexpected conversion"));
            assert_eq!(found.unwrap().as_slice(), std::slice::from_ref(&song));
            assert_eq!(calls, 1);
        }
    }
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
        assert_eq!([199.0, 202.9, 210.0, 0.0].map(|d| pick(&s, d).map(|s| s.lines[0].text.as_str())), [Some("a"), Some("c"), None, None]);
        assert!(songs("<html>").is_empty());
    }
}
