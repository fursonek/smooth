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

/// What to ask for a town, until there is an answer: as it was typed, and then with the comma that has to stand before
/// a state or a country. `Auburn Washington` alone finds nothing, and `New York` must not be taken apart.
pub fn town_names(typed: &str) -> Vec<String> {
    let words: Vec<&str> = typed.split_whitespace().collect();
    let apart = if typed.contains(',') { 0 } else { words.len().saturating_sub(1).min(3) };
    let with_comma = (1..=apart).map(|n| words.split_at(words.len() - n)).map(|(town, region)| format!("{}, {}", town.join(" "), region.join(" ")));
    std::iter::once(words.join(" ")).chain(with_comma).collect()
}

/// Open-Meteo's geocoding answer: every town of that name, so the user can pick. Its order puts any county seat before
/// a larger town, and dams and hills are in it as well. Here real places come first, those with just this name, by size.
pub fn towns(json: &str, typed: &str) -> Vec<Town> {
    use crate::search::plain;
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let name = plain(typed.split(',').next().unwrap_or_default().trim());
    let mut all: Vec<_> = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let region = [s(t, "admin1"), s(t, "country")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
            let town = Town { name: s(t, "name"), region, lat: t["latitude"].as_f64()?, lon: t["longitude"].as_f64()? };
            let kind = s(t, "feature_code");
            let place = kind.is_empty() || kind.starts_with("PPL");
            Some(((!place, plain(&town.name) != name, std::cmp::Reverse(t["population"].as_u64().unwrap_or(0))), town))
        })
        .collect();
    all.sort_by_key(|t| t.0);
    all.into_iter().map(|t| t.1).collect()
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
        temp: c["temperature_2m"].as_f64()? as f32,
        feels: c["apparent_temperature"].as_f64()? as f32,
        wind: c["wind_speed_10m"].as_f64()? as f32,
        humidity: c["relative_humidity_2m"].as_f64()? as f32,
        sky: sky(c["weather_code"].as_i64()?),
        day: c["is_day"].as_i64() != Some(0),
        hours,
        days,
    })
}

/// The address to fetch a calendar from. `webcal` is what links call it that are meant for a calendar program.
pub fn calendar(typed: &str) -> Option<String> {
    let (scheme, rest) = typed.trim().split_once("://")?;
    let secure = ["https", "webcal", "webcals"].iter().any(|s| scheme.eq_ignore_ascii_case(s));
    (secure && !rest.is_empty()).then(|| format!("https://{rest}"))
}

/// A username, @mention or pasted GitHub profile address.
pub fn github_user(text: &str) -> &str {
    let path = text.split_once(['?', '#']).map_or(text, |(path, _)| path);
    path.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("")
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

/// `"key" "value"` pairs anywhere in a Valve KeyValues file. Quotes and backslashes in them come with a backslash.
pub fn vdf(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut rest = l.chars();
            // The next thing in quotes, as it was meant.
            let mut quoted = || {
                rest.find(|c| *c == '"')?;
                let mut s = String::new();
                loop {
                    match rest.next()? {
                        '"' => return Some(s),
                        '\\' => match rest.next()? {
                            c @ ('"' | '\\') => s.push(c),
                            c => s.extend(['\\', c]),
                        },
                        c => s.push(c),
                    }
                }
            };
            let k = quoted()?;
            let v = quoted()?;
            k.eq_ignore_ascii_case(key).then_some(v)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_addresses() {
        for t in ["https://a.example/B.ics?k=C", "webcal://a.example/B.ics?k=C", "webcals://a.example/B.ics?k=C", "Webcal://a.example/B.ics?k=C", " HTTPS://a.example/B.ics?k=C "] {
            assert_eq!(calendar(t).as_deref(), Some("https://a.example/B.ics?k=C"), "{t}");
        }
        assert_eq!(calendar("https://a.example/?next=webcal://b").as_deref(), Some("https://a.example/?next=webcal://b"));
        for t in ["", "http://a.example/b.ics", "a.example/b.ics", "https://", "webcal:// ", "ftp://a.example"] {
            assert_eq!(calendar(t), None, "{t}");
        }
    }
    #[test]
    fn picks_a_london() {
        let t = towns(
            r#"{"results":[{"name":"London","admin1":"England","country":"United Kingdom","latitude":51.5,"longitude":-0.1},{"name":"London","admin1":"Ontario","country":"Canada","latitude":42.9,"longitude":-81.2}]}"#,
            "London",
        );
        assert_eq!(t[1].region, "Ontario, Canada");
        assert!(towns("{}", "").is_empty() && towns("x", "").is_empty());
    }
    #[test]
    fn a_larger_town_comes_before_a_county_seat() {
        let town = |name: &str, state: &str, kind: &str, n: u32| format!(r#"{{"name":"{name}","admin1":"{state}","feature_code":"{kind}","population":{n},"latitude":1.0,"longitude":1.0}}"#);
        let all = [town("Auburn Dam", "California", "DAM", 0), town("Auburn", "Nebraska", "PPLA2", 3500), town("New Auburn", "Ohio", "PPL", 90000), town("Auburn", "Washington", "PPL", 87000)];
        let json = format!(r#"{{"results":[{}]}}"#, all.join(","));
        let found: Vec<_> = towns(&json, "auburn, us").into_iter().map(|t| t.region).collect();
        assert_eq!(found, ["Washington", "Nebraska", "Ohio", "California"]);
    }
    #[test]
    fn a_state_gets_its_comma() {
        assert_eq!(town_names(" Auburn  Washington "), ["Auburn Washington", "Auburn, Washington"]);
        assert_eq!(town_names("Boston New Hampshire"), ["Boston New Hampshire", "Boston New, Hampshire", "Boston, New Hampshire"]);
        assert_eq!(town_names("Auburn, WA"), ["Auburn, WA"]);
        assert_eq!(town_names("London"), ["London"]);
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
    fn a_missing_observation_is_not_a_zero_reading() {
        let mut data = serde_json::json!({
            "current": {"time": "2026-12-24T11:15", "weather_code": 0, "temperature_2m": 0, "apparent_temperature": 0, "wind_speed_10m": 0, "relative_humidity_2m": 80},
            "hourly": {"time": []},
            "daily": {"time": []}
        });
        assert_eq!(weather(&data.to_string()).unwrap().temp, 0.0);
        for field in ["temperature_2m", "apparent_temperature", "wind_speed_10m", "relative_humidity_2m"] {
            let old = data["current"][field].take();
            assert!(weather(&data.to_string()).is_none(), "{field}");
            data["current"][field] = old;
        }
    }
    #[test]
    fn reads_github_user() {
        for input in ["ada", "@ada", "https://github.com/ada/", "https://github.com/ada?tab=repositories", "https://github.com/ada/#readme", "https://github.com/ada?tab=repositories&q=org/repo"] {
            assert_eq!(github_user(input), "ada", "{input}");
        }
    }
    #[test]
    fn reads_contributions() {
        let h = r#"<td data-date="2026-12-24" id="d-0-1" data-level="3" role="x"></td><td data-date="2026-12-23" id="d-0-0" data-level="0"></td>
          <tool-tip id="t1" for="d-0-1" x>13 contributions on December 24th.</tool-tip><tool-tip for="d-0-0">No contributions on December 23rd.</tool-tip>"#;
        assert_eq!(contributions(h), [(Date::new(2026, 12, 23), 0, 0), (Date::new(2026, 12, 24), 3, 13)]);
    }
    #[test]
    fn steam_names_may_have_quotes() {
        assert_eq!(vdf(r#""name" "The \"Best\" Game""#, "name"), [r#"The "Best" Game"#]);
        assert_eq!(vdf(r#""path" "D:\\Games""#, "path"), [r"D:\Games"]);
    }
    #[test]
    fn reads_steam() {
        assert_eq!(vdf("\"AppState\"\n{\n\t\"appid\"\t\t\"322170\"\n\t\"name\"\t\t\"Geometry Dash\"\n}", "name"), ["Geometry Dash"]);
    }
}
