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
pub fn contains_han(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF))
}
/// The queries worth sending for a Chinese place name: the input itself, then its last administrative part
/// (`甲省乙市丙县` → `丙县`), or what follows the last such part (`乙市丙` → `丙`).
pub fn place_queries(q: &str) -> Vec<String> {
    let q = q.trim();
    let mut out = vec![q.to_string()];
    if !contains_han(q) {
        return out;
    }
    let compact: String = q.chars().filter(|c| !c.is_whitespace()).collect();
    let mut start = 0;
    let mut last: Option<String> = None;
    for (i, c) in compact.char_indices() {
        if matches!(c, '省' | '市' | '县' | '区' | '州' | '盟' | '旗' | '镇' | '乡') {
            // `甲市乙市` ends with one city's name, not a separate `市`.
            if c == '州' && compact[i + c.len_utf8()..].starts_with('市') {
                continue;
            }
            let end = i + c.len_utf8();
            last = Some(compact[start..end].to_string());
            start = end;
        }
    }
    let mut push = |x: &str| {
        let x = x.trim();
        if !x.is_empty() && !out.iter().any(|y| y == x) {
            out.push(x.to_string());
        }
    };
    if start > 0 && compact.len() - start >= 4 {
        push(&compact[start..]);
    }
    if let Some(x) = last {
        push(&x);
    }
    if start == 0 && compact != q {
        push(&compact);
    }
    out
}
/// Photon's (OpenStreetMap) answer for a town search, with places first and the same place once.
pub fn photon_towns(json: &str) -> Vec<Town> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut rows: Vec<(u8, String, Town)> = v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let p = &f["properties"];
            let name = s(p, "name");
            if name.is_empty() {
                return None;
            }
            let lat = f.pointer("/geometry/coordinates/1").and_then(Value::as_f64)?;
            let lon = f.pointer("/geometry/coordinates/0").and_then(Value::as_f64)?;
            let state = s(p, "state");
            let mut parts: Vec<String> = Vec::new();
            for key in ["state", "county", "city"] {
                let x = s(p, key);
                if !x.is_empty() && x != name && !parts.contains(&x) {
                    parts.push(x);
                }
            }
            let rank = match s(p, "osm_value").as_str() {
                "city" | "municipality" => 0,
                "town" | "borough" => 1,
                "county" | "district" => 2,
                "region" | "state" | "province" => 3,
                "village" | "hamlet" | "locality" => 4,
                _ => 5,
            };
            Some((rank, state, Town { name, region: parts.join(", "), lat, lon }))
        })
        .collect();
    rows.sort_by_key(|r| r.0);
    let mut seen = std::collections::HashSet::new();
    rows.into_iter().filter_map(|(_, state, t)| seen.insert((t.name.clone(), state)).then_some(t)).collect()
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
    fn picks_chinese_places() {
        assert_eq!(place_queries("甲省乙市丙县"), ["甲省乙市丙县", "丙县"]);
        assert_eq!(place_queries("乙市丙"), ["乙市丙", "丙", "乙市"]);
        assert_eq!(place_queries("Example"), ["Example"]);
        let t = photon_towns(
            r#"{"features":[
              {"properties":{"name":"丙县","state":"甲省","osm_value":"county"},"geometry":{"coordinates":[10.0,20.0]}},
              {"properties":{"name":"丙县","state":"甲省","osm_value":"city"},"geometry":{"coordinates":[10.5,20.5]}},
              {"properties":{"name":"丙","state":"丁自治区","city":"戊市","osm_value":"village"},"geometry":{"coordinates":[30.0,40.0]}}
            ]}"#,
        );
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].name.as_str(), t[0].region.as_str(), t[0].lat, t[0].lon), ("丙县", "甲省", 20.5, 10.5));
        assert_eq!(t[1].region, "丁自治区, 戊市");
        assert!(photon_towns("{}").is_empty());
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
    fn reads_steam() {
        assert_eq!(vdf("\"AppState\"\n{\n\t\"appid\"\t\t\"322170\"\n\t\"name\"\t\t\"Geometry Dash\"\n}", "name"), ["Geometry Dash"]);
    }
}
