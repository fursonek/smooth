//! Parsers for the few things that come from the network, and for Steam's own files.
use crate::date::Date;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Town {
    pub name: String,
    pub region: String,
    pub lat: f64,
    pub lon: f64,
}

/// Open-Meteo's geocoding answer: every town of that name, so the user can pick.
pub fn towns(json: &str) -> Vec<Town> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let region = [s(t, "admin1"), s(t, "country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
            Some(Town { name: s(t, "name"), region, lat: t["latitude"].as_f64()?, lon: t["longitude"].as_f64()? })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Partly,
    Cloudy,
    Fog,
    Rain,
    Snow,
    Storm,
}

pub fn sky(code: i64) -> Sky {
    match code {
        0 | 1 => Sky::Clear,
        2 => Sky::Partly,
        45 | 48 => Sky::Fog,
        51..=67 | 80..=82 => Sky::Rain,
        71..=77 | 85 | 86 => Sky::Snow,
        95.. => Sky::Storm,
        _ => Sky::Cloudy,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    pub temp: f32,
    pub feels: f32,
    pub wind: f32,
    pub humidity: f32,
    pub sky: Sky,
    pub day: bool,
    /// Local hour, temperature, sky, chance of rain.
    pub hours: Vec<(u8, f32, Sky, f32)>,
    /// Date, low, high, sky.
    pub days: Vec<(Date, f32, f32, Sky)>,
}

pub fn weather(json: &str) -> Option<Weather> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?;
    let f = |x: &Value| x.as_f64().unwrap_or(0.0) as f32;
    let now = c["time"].as_str()?;
    let h = &v["hourly"];
    let hours = h["time"]
        .as_array()?
        .iter()
        .enumerate()
        .filter(|(_, t)| t.as_str().is_some_and(|t| t >= now.get(..13).unwrap_or(now)))
        .take(24)
        .filter_map(|(i, t)| Some((t.as_str()?.get(11..13)?.parse().ok()?, f(&h["temperature_2m"][i]), sky(h["weather_code"][i].as_i64()?), f(&h["precipitation_probability"][i]))))
        .collect();
    let d = &v["daily"];
    let days = d["time"]
        .as_array()?
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((Date::parse(t.as_str()?)?, f(&d["temperature_2m_min"][i]), f(&d["temperature_2m_max"][i]), sky(d["weather_code"][i].as_i64()?))))
        .collect();
    Some(Weather {
        temp: f(&c["temperature_2m"]),
        feels: f(&c["apparent_temperature"]),
        wind: f(&c["wind_speed_10m"]),
        humidity: f(&c["relative_humidity_2m"]),
        sky: sky(c["weather_code"].as_i64()?),
        day: c["is_day"].as_i64() != Some(0),
        hours,
        days,
    })
}

/// The public contributions calendar of a GitHub profile: `(date, level 0-4, count)`, oldest first.
pub fn contributions(html: &str) -> Vec<(Date, u8, u32)> {
    let attr = |tag: &str, k: &str| -> Option<String> {
        let s = tag.find(&format!("{k}=\""))? + k.len() + 2;
        Some(tag[s..].split('"').next()?.to_string())
    };
    let mut counts = std::collections::HashMap::new();
    for t in html.split("<tool-tip").skip(1) {
        let (Some(id), Some(text)) = (attr(t.split('>').next().unwrap_or(""), "for"), t.split('>').nth(1)) else { continue };
        let n = text.trim_start().split(' ').next().unwrap_or("").replace(',', "").parse::<u32>().unwrap_or(0);
        counts.insert(id, n);
    }
    let mut out: Vec<_> = html
        .split("<td")
        .skip(1)
        .filter_map(|t| {
            let tag = t.split('>').next()?;
            let date = Date::parse(&attr(tag, "data-date")?)?;
            let n = attr(tag, "id").and_then(|id| counts.get(&id).copied()).unwrap_or(0);
            Some((date, attr(tag, "data-level")?.parse().ok()?, n))
        })
        .collect();
    out.sort();
    out
}

/// Parses `contributionDays` from a GitHub GraphQL `contributionsCollection.contributionCalendar` JSON response.
pub fn graphql_contributions(json: &str) -> Vec<(Date, u8, u32)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let Some(weeks) = v.pointer("/data/user/contributionsCollection/contributionCalendar/weeks").and_then(|w| w.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for week in weeks {
        let Some(days) = week.get("contributionDays").and_then(|d| d.as_array()) else { continue };
        for day in days {
            let Some(date) = day.get("date").and_then(|d| d.as_str()).and_then(Date::parse) else { continue };
            let count = day.get("contributionCount").and_then(|c| c.as_u64()).unwrap_or(0) as u32;
            let level = match day.get("contributionLevel").and_then(|l| l.as_str()).unwrap_or("") {
                "FIRST_QUARTILE" => 1,
                "SECOND_QUARTILE" => 2,
                "THIRD_QUARTILE" => 3,
                "FOURTH_QUARTILE" => 4,
                _ => 0,
            };
            out.push((date, level, count));
        }
    }
    out.sort();
    out
}

/// Counts public contributions on a local `day` from a GitHub user's Atom feed (`https://github.com/{user}.atom`).
/// Used when local midnight has passed before GitHub's UTC contributions calendar rolls over.
pub fn atom_contributions(xml: &str, to_local: impl Fn(i64) -> i64, day: Date) -> u32 {
    fn tag_val<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let start = s.find(&open)? + open.len();
        let end = s[start..].find(&close)?;
        Some(s[start..start + end].trim())
    }
    let mut count = 0u32;
    for entry in xml.split("<entry>").skip(1) {
        let Some(id) = tag_val(entry, "id") else { continue };
        let is_contrib =
            id.contains("pr_created/") || id.contains("issue_created/") || id.contains("push/") || id.contains("PullRequestEvent/") || id.contains("IssuesEvent/") || id.contains("PushEvent/");
        if !is_contrib {
            continue;
        }
        let Some(pub_str) = tag_val(entry, "published") else { continue };
        if let Some(utc) = parse_atom_time(pub_str) {
            let local_day = Date::from_days(to_local(utc).div_euclid(crate::date::DAY));
            if local_day == day {
                count += 1;
            }
        }
    }
    count
}

fn parse_atom_time(s: &str) -> Option<i64> {
    // Handles "YYYY-MM-DD HH:MM:SS UTC", "YYYY-MM-DD HH:MM:SS -0800", and "YYYY-MM-DDTHH:MM:SSZ"
    if s.len() < 19 {
        return None;
    }
    let date = Date::parse(&s[..10])?;
    let h: i64 = s[11..13].parse().ok()?;
    let m: i64 = s[14..16].parse().ok()?;
    let sec: i64 = s[17..19].parse().ok()?;
    let mut secs = date.days() * crate::date::DAY + h * 3600 + m * 60 + sec;
    let rest = s[19..].trim();
    if let Some(sign) = rest.chars().next().filter(|&c| c == '+' || c == '-') {
        let digits: String = rest[1..].chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 4 {
            let oh: i64 = digits[0..2].parse().ok()?;
            let om: i64 = digits[2..4].parse().ok()?;
            let off = (oh * 60 + om) * 60;
            if sign == '+' {
                secs -= off;
            } else {
                secs += off;
            }
        }
    }
    Some(secs)
}

/// `"key" "value"` pairs anywhere in a Valve KeyValues file.
pub fn vdf<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    text.lines()
        .filter_map(|l| {
            let mut q = l.split('"');
            q.next()?;
            let k = q.next()?;
            q.next()?;
            let v = q.next()?;
            k.eq_ignore_ascii_case(key).then_some(v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_a_london() {
        let t = towns(
            r#"{"results":[{"name":"London","admin1":"England","country":"United Kingdom","latitude":51.5,"longitude":-0.1},{"name":"London","admin1":"Ontario","country":"Canada","latitude":42.9,"longitude":-81.2}]}"#,
        );
        assert_eq!(t[1].region, "Ontario, Canada");
        assert!(towns("{}").is_empty() && towns("x").is_empty());
    }
    #[test]
    fn reads_weather() {
        let w = weather(
            r#"{"current":{"time":"2026-12-24T11:15","temperature_2m":5.1,"apparent_temperature":2.0,"wind_speed_10m":9,"relative_humidity_2m":80,"weather_code":61,"is_day":1},
          "hourly":{"time":["2026-12-24T10:00","2026-12-24T11:00","2026-12-24T12:00"],"temperature_2m":[4,5,6],"weather_code":[3,61,0],"precipitation_probability":[1,2,3]},
          "daily":{"time":["2026-12-24"],"temperature_2m_min":[1],"temperature_2m_max":[7],"weather_code":[95]}}"#,
        )
        .unwrap();
        assert_eq!((w.sky, w.hours.len(), w.hours[0].0, w.days[0].3), (Sky::Rain, 2, 11, Sky::Storm));
        assert!(weather("{}").is_none());
    }
    #[test]
    fn reads_contributions() {
        let h = r#"<td data-date="2026-12-24" id="d-0-1" data-level="3" role="x"></td><td data-date="2026-12-23" id="d-0-0" data-level="0"></td>
          <tool-tip id="t1" for="d-0-1" x>13 contributions on December 24th.</tool-tip><tool-tip for="d-0-0">No contributions on December 23rd.</tool-tip>"#;
        assert_eq!(contributions(h), [(Date::new(2026, 12, 23), 0, 0), (Date::new(2026, 12, 24), 3, 13)]);
    }
    #[test]
    fn reads_graphql_contributions() {
        let j = r#"{"data":{"user":{"contributionsCollection":{"contributionCalendar":{"weeks":[{"contributionDays":[{"date":"2026-12-27","contributionCount":6,"contributionLevel":"SECOND_QUARTILE"},{"date":"2026-12-28","contributionCount":9,"contributionLevel":"THIRD_QUARTILE"}]}]}}}}}"#;
        assert_eq!(graphql_contributions(j), [(Date::new(2026, 12, 27), 2, 6), (Date::new(2026, 12, 28), 3, 9)]);
    }
    #[test]
    fn reads_atom_contributions() {
        let xml = r#"<feed>
            <entry><id>tag:github.com,2008:pr_created/1</id><published>2026-12-27 08:41:05 -0800</published></entry>
            <entry><id>tag:github.com,2008:pr_created/2</id><published>2026-12-27 08:32:01 -0800</published></entry>
            <entry><id>tag:github.com,2008:ForkEvent/3</id><published>2026-12-27 08:30:00 -0800</published></entry>
            <entry><id>tag:github.com,2008:push/4</id><published>2026-12-27 15:59:59 UTC</published></entry>
        </feed>"#;
        // UTC+8: 08:41 -0800 = 16:41 UTC = 00:41+08 on 2026-12-28 (counts); 15:59 UTC = 23:59+08 on 2026-12-27 (previous day)
        assert_eq!(atom_contributions(xml, |u| u + 8 * 3600, Date::new(2026, 12, 28)), 2);
    }
    #[test]
    fn reads_steam() {
        assert_eq!(vdf("\"AppState\"\n{\n\t\"appid\"\t\t\"322170\"\n\t\"name\"\t\t\"Geometry Dash\"\n}", "name"), ["Geometry Dash"]);
    }
}
