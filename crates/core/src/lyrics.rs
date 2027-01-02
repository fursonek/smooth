//! The words of a song and when each line of them is sung.
use crate::search::encode;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub until: f64,
    pub words: Vec<Word>,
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
    // Some LRC text starts with the UTF-8 signature. It is not part of the first tag.
    for l in lrc.strip_prefix('\u{feff}').unwrap_or(lrc).lines() {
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
        out.extend(times.into_iter().map(|at| Line { until: 0.0, words: vec![], at, text: rest.trim().to_string() }));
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
/// Apple Music for Windows reports “artist — album” as the artist in its media session.
pub fn lookup_artist<'a>(app: &str, artist: &'a str) -> &'a str {
    if !app.eq_ignore_ascii_case("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App") {
        return artist;
    }
    match artist.split_once(" — ") {
        Some((name, album)) if !name.trim().is_empty() && !album.trim().is_empty() => name.trim(),
        _ => artist,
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
/// The recordings in an answer that say when each line is sung.
pub fn songs(json: &str) -> Vec<Song> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let song = |x: &Value| {
        let lines = decode(x["syncedLyrics"].as_str()?);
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

/// Use a single filename component even when media metadata contains path separators.
pub fn local_names(title: &str, artist: &str) -> [String; 2] {
    let clean = |s: &str| s.trim().replace(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c), "_");
    let (title, artist) = (clean(title), clean(artist));
    [format!("{artist} - {title}.lrc"), format!("{title}.lrc")]
}

#[test]
fn local_names_stay_in_the_lyrics_folder() {
    assert_eq!(local_names("歌:曲", "甲/乙"), ["甲_乙 - 歌_曲.lrc", "歌_曲.lrc"]);
    assert_eq!(local_names("../x", "a")[1], ".._x.lrc");
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub at: f64,
    pub end: f64,
    pub start: usize,
    pub stop: usize,
}

impl Line {
    pub fn active(&self, now: f64) -> Option<&Word> {
        self.words.iter().rev().find(|w| w.at <= now && now < w.end)
    }
}

fn millis(s: &str) -> Option<f64> {
    Some(s.trim().parse::<u32>().ok()? as f64 / 1000.0)
}
fn pair(s: &str) -> Option<(f64, f64)> {
    let mut parts = s.split(',');
    let at = millis(parts.next()?)?;
    let len = millis(parts.next()?)?;
    Some((at, at + len))
}

// A YRC timestamp precedes a syllable, a QRC timestamp follows it.
fn timed(row: &str) -> Option<Line> {
    let (header, mut tail) = row.trim().strip_prefix('[')?.split_once(']')?;
    let (at, until) = pair(header)?;
    let before = tail.starts_with('(');
    let mut line = Line { until, at, text: String::new(), words: vec![] };
    while !tail.is_empty() {
        let (prefix, tagged) = tail.split_once('(')?;
        let (stamp, rest) = tagged.split_once(')')?;
        let (start, end) = pair(stamp)?;
        let token = if before {
            let i = rest.find('(').unwrap_or(rest.len());
            tail = &rest[i..];
            &rest[..i]
        } else {
            tail = rest;
            prefix
        };
        let pos = line.text.len();
        line.text.push_str(token);
        if !token.is_empty() && end > start {
            line.words.push(Word { at: start, end, start: pos, stop: line.text.len() });
        }
    }
    (!line.words.is_empty()).then_some(line)
}

fn enhanced(line: &mut Line, offset: f64) {
    let mut rest = line.text.as_str();
    let mut text = String::new();
    let mut stamps = vec![];
    while let Some((prefix, after)) = rest.split_once('<') {
        let Some((tag, tail)) = after.split_once('>') else { return };
        let Some(t) = time(tag) else { return };
        text.push_str(prefix);
        stamps.push(((t - offset).max(0.0), text.len()));
        rest = tail;
    }
    if stamps.is_empty() {
        return;
    }
    text.push_str(rest);
    for tags in stamps.windows(2) {
        let [(at, start), (end, stop)] = [tags[0], tags[1]];
        if end > at && stop > start {
            line.words.push(Word { at, end, start, stop });
        }
    }
    if let Some(&(at, start)) = stamps.last() {
        if start == text.len() {
            line.until = at;
        } else {
            // A final opening tag without a closing tag ends at the next line.
            line.words.push(Word { at, end: f64::INFINITY, start, stop: text.len() });
        }
    }
    line.text = text;
}

pub fn decode(input: &str) -> Vec<Line> {
    let input = input.trim_start_matches('\u{feff}');
    let mut rows: Vec<_> = input.lines().filter_map(timed).collect();
    if rows.is_empty() {
        rows = parse(input);
        let shift = input.lines().filter_map(|s| s.trim().strip_prefix("[offset:")?.strip_suffix(']')?.trim().parse::<i32>().ok()).next_back().unwrap_or(0);
        for line in &mut rows {
            enhanced(line, shift as f64 / 1000.0);
        }
    }
    rows.sort_by(|a, b| a.at.total_cmp(&b.at));
    rows
}

#[test]
fn lyrics_real_timing() {
    for raw in ["[1000,900]甲(1000,400)乙(1400,500)", "[1000,900](1000,400,0)甲(1400,500,0)乙", "[00:01]<00:01>甲<00:01.4>乙<00:01.9>"] {
        let l = &decode(raw)[0];
        assert_eq!(l.text, "甲乙");
        assert_eq!(l.active(1.5).unwrap().start, 3);
        assert!(l.active(2.0).is_none());
        assert_eq!(l.active(1.1).unwrap().stop, 3);
    }
    assert!(decode("[00:01]普通文本")[0].words.is_empty());
    assert!(decode("[1000,900](x,1)坏").is_empty());
}

/// One continuous sweep across the measured width of a line. No guessed word timings.
pub fn fill_line_timings(song: &mut Song) {
    let mut next = song.duration;
    for row in Arc::make_mut(&mut song.lines).iter_mut().rev() {
        let end = if row.until > row.at { row.until.min(next) } else { next };
        row.until = end.max(row.at);
        next = row.at;
        // Some plain QRC files count milliseconds from the line rather than the track.
        if row.words.first().is_some_and(|w| w.at < row.at && w.at < row.until - row.at) && row.words.iter().all(|w| w.end <= row.until - row.at + 0.001) {
            for word in &mut row.words {
                word.at += row.at;
                word.end += row.at;
            }
        }
        if row.words.windows(2).any(|p| p[0].at >= p[1].at) || row.words.iter().any(|w| w.at < row.at - 0.001 || w.at >= row.until) {
            row.words.clear();
        }
        if let Some(last) = row.words.last_mut() {
            last.end = last.end.min(row.until);
        }
    }
}

impl Line {
    /// Locate the sweep edge between measured text boundaries. A gap between
    /// timed words holds the completed text, even after seeking backwards.
    pub fn sweep_width(&self, now: f64, width: f32, measure: impl Fn(&str) -> f32) -> f32 {
        if now < self.at || self.until <= self.at {
            return 0.0;
        }
        if now >= self.until {
            return width;
        }
        if self.words.is_empty() {
            return width * self.progress(now);
        }
        let n = self.words.partition_point(|w| w.at <= now);
        if n == 0 {
            return 0.0;
        }
        let w = &self.words[n - 1];
        let edge = |pos| {
            if pos == 0 {
                0.0
            } else if pos == self.text.len() {
                width
            } else {
                measure(&self.text[..pos]).clamp(0.0, width)
            }
        };
        let left = edge(w.start);
        let right = edge(w.stop).max(left);
        let end = self.words.get(n).map_or(self.until, |next| next.at).min(w.end);
        if now >= end {
            return right;
        }
        left + (right - left) * ((now - w.at) / (end - w.at)) as f32
    }

    pub fn progress(&self, now: f64) -> f32 {
        if self.until <= self.at || now <= self.at {
            return 0.0;
        }
        ((now - self.at) / (self.until - self.at)).clamp(0.0, 1.0) as f32
    }
}

#[test]
fn lyrics_duration_is_linear_even_for_mixed_text_and_seeks() {
    let mut song = Song { duration: 20.0, lines: decode("[00:02]甲，AB乙\n[00:10]丙\n[00:12]\n[00:14]丁").into() };
    fill_line_timings(&mut song);
    let a = &song.lines[0];
    assert_eq!(a.progress(1.0), 0.0);
    assert_eq!(a.progress(6.0), 0.5);
    assert_eq!(a.progress(8.0), 0.75);
    assert_eq!(a.progress(4.0), 0.25);
    assert_eq!(a.progress(11.0), 1.0);
    assert_eq!(song.lines[1].progress(11.0), 0.5);
    assert_eq!(song.lines[3].progress(17.0), 0.5);
    let mut timed = Song { duration: 20.0, lines: decode("[1000,4000](1000,300,0)甲(4000,1000,0)乙").into() };
    fill_line_timings(&mut timed);
    assert_eq!(timed.lines[0].progress(3.0), 0.5);
    assert_eq!(timed.lines[0].progress(6.0), 1.0);
}

/// Position of the incoming row in units of line height. Playback time also handles seeks.
pub fn roll(elapsed: f64, span: f64) -> f32 {
    let seconds = (span * 0.35).clamp(0.01, 0.36);
    let t = (elapsed / seconds).clamp(0.0, 1.0);
    (1.0 - t * t * (3.0 - 2.0 * t)) as f32
}

#[test]
fn lyrics_roll_settles_without_overlapping_fast_lines() {
    assert_eq!(roll(0.0, 4.0), 1.0);
    assert_eq!(roll(0.18, 4.0), 0.5);
    assert_eq!(roll(0.36, 4.0), 0.0);
    assert_eq!(roll(0.09, 0.2), 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_lines_in_order() {
        let l = parse("[ar:Somebody]\n[00:12.50] First\n[01:02.00][00:30:25] Again \n[00:20.00]\nno time\n[99] [00:61.0] odd\n[00:01.5");
        let want = [(12.5, "First"), (20.0, ""), (30.25, "Again"), (62.0, "Again")];
        assert_eq!(l, want.map(|(at, text)| Line { until: 0.0, words: vec![], at, text: text.into() }));
        assert_eq!(parse("[offset:500]\n[00:02.00]a\n[00:00.10]b").iter().map(|l| l.at).collect::<Vec<_>>(), [0.0, 1.5]);
        assert_eq!([0.0, 12.5, 29.0, 500.0].map(|t| line_at(&l, t)), [None, Some(0), Some(1), Some(3)]);
    }
    #[test]
    fn a_utf8_bom_does_not_hide_the_first_lyric_or_offset() {
        let lines = "[00:01.00]first\r\n[00:02.00]second";
        assert_eq!(parse(&format!("\u{feff}{lines}")), parse(lines));
        let with_offset = format!("[offset:500]\r\n{lines}");
        assert_eq!(parse(&format!("\u{feff}{with_offset}")), parse(&with_offset));
        let answer = serde_json::json!([{"duration": 80.0, "syncedLyrics": format!("\u{feff}{lines}")}]);
        let recordings = songs(&answer.to_string());
        let recording = pick(&recordings, 80.0).expect("a two-line recording with a BOM is still synchronized");
        assert_eq!(&*recording.lines, parse(lines));
        assert_eq!(line_at(&recording.lines, 1.5), Some(0));
        assert_eq!(parse("[00:01.00]text\u{feff}here")[0].text, "text\u{feff}here", "only a leading BOM is removed");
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
    fn apple_music_puts_the_album_in_the_artist_field() {
        let app = "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App";
        let artist = "Taylor Swift — evermore (deluxe version)";
        assert_eq!(address("champagne problems", lookup_artist(app, artist), 244.0), address("champagne problems", "Taylor Swift", 244.0));
        assert_eq!(lookup_artist(app, "Taylor Swift"), "Taylor Swift");
        assert_eq!(lookup_artist(app, "Artist — "), "Artist — ");
        assert_eq!(lookup_artist("OtherPlayer", artist), artist);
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

#[test]
fn lyrics_follow_real_word_boundaries_and_resume_after_gaps() {
    for raw in ["[10000,4000](10000,500,0)甲(12000,2000,0)乙", "[10000,4000]甲(0,500)乙(2000,2000)", "[00:10]<00:10>甲<00:10.5><00:12>乙<00:14>"] {
        let mut song = Song { duration: 18.0, lines: decode(raw).into() };
        fill_line_timings(&mut song);
        let at = |now| song.lines[0].sweep_width(now, 100.0, |_| 30.0);
        assert_eq!(at(10.25), 15.0);
        assert_eq!(at(11.5), 30.0);
        assert_eq!(at(13.0), 65.0);
        assert_eq!(at(10.0), 0.0);
        assert_eq!(at(14.0), 100.0);
    }
}

#[test]
fn lyrics_open_final_tag_and_bad_timing_fallback() {
    let mut song = Song { duration: 15.0, lines: decode("[offset:500]\n[00:10.5]<00:10.5>甲<00:11.5>乙\n[00:14.5]下一行").into() };
    fill_line_timings(&mut song);
    assert_eq!(song.lines[0].sweep_width(12.5, 100.0, |_| 50.0), 75.0);
    let mut bad = Song { duration: 8.0, lines: decode("[1000,4000](3000,1000,0)甲(2000,800,0)乙").into() };
    fill_line_timings(&mut bad);
    assert_eq!(bad.lines[0].sweep_width(2.0, 100.0, |_| 50.0), 25.0);
}
