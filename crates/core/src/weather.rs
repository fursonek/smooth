//! Weather: what the forecast, the warnings and the archives say, and where the sun and the moon are.
//! What there is to show, the breakpoints of the European air index and the latitudes of the aurora follow
//! [Advanced Weather Widget](https://github.com/pnedyalkov91/advanced-weather-widget) by Petar Nedyalkov (GPL-2.0-or-later).
use crate::date::{Date, DAY};
use crate::toast::{end_of_tag, plain};
use crate::usage::moment;
use serde_json::Value;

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

/// Temperatures are in °C, speeds in km/h, amounts in mm. `None` is what the model for that place does not know,
/// which is not the same as nothing. All times are on the clock of the town.
#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    /// What to add to UTC for the clock there, in seconds.
    pub offset: i64,
    pub temp: f32,
    pub feels: Option<f32>,
    pub humidity: Option<f32>,
    pub dew: Option<f32>,
    pub wind: Option<f32>,
    pub gust: Option<f32>,
    /// Where the wind comes from, in degrees.
    pub from: Option<f32>,
    pub pressure: Option<f32>,
    /// In metres.
    pub visibility: Option<f32>,
    pub clouds: Option<f32>,
    pub uv: Option<f32>,
    pub sky: Sky,
    pub day: bool,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    pub at: i64,
    pub temp: f32,
    pub sky: Sky,
    pub day: bool,
    /// How likely rain is, 0–100, and how much of it.
    pub chance: Option<f32>,
    pub rain: Option<f32>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub date: Date,
    pub low: f32,
    pub high: f32,
    pub sky: Sky,
    pub chance: Option<f32>,
    pub rain: Option<f32>,
    /// In centimetres.
    pub snow: Option<f32>,
    pub wind: Option<f32>,
    pub gust: Option<f32>,
    pub uv: Option<f32>,
    pub sunrise: Option<i64>,
    pub sunset: Option<i64>,
}

/// `2026-12-24T11:15` as seconds.
fn local(v: &Value) -> Option<i64> {
    let s = v.as_str()?;
    let (h, m) = (s.get(11..13)?.parse::<i64>().ok()?, s.get(14..16)?.parse::<i64>().ok()?);
    (h < 24 && m < 60).then_some(Date::parse(s.get(..10)?)?.at(h * 60 + m))
}
fn num(v: &Value) -> Option<f32> {
    v.as_f64().map(|x| x as f32).filter(|x| x.is_finite())
}

pub fn weather(json: &str) -> Option<Weather> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?;
    let (h, d) = (&v["hourly"], &v["daily"]);
    let hour = |(i, t): (usize, &Value)| {
        Some(Hour {
            at: local(t)?,
            temp: num(&h["temperature_2m"][i])?,
            sky: sky(h["weather_code"][i].as_i64()?),
            day: h["is_day"][i].as_i64() != Some(0),
            chance: num(&h["precipitation_probability"][i]),
            rain: num(&h["precipitation"][i]),
        })
    };
    let day = |(i, t): (usize, &Value)| {
        let f = |k: &str| num(&d[k][i]);
        let date = Date::parse(t.as_str()?)?;
        // Beyond the polar circles there may be none, and the answer is a moment in 1970. A late sunset may be after midnight.
        let sun = |k: &str| local(&d[k][i]).filter(|s| (date.at(0)..date.add(2).at(0)).contains(s));
        Some(Day {
            date,
            low: f("temperature_2m_min")?,
            high: f("temperature_2m_max")?,
            sky: sky(d["weather_code"][i].as_i64()?),
            chance: f("precipitation_probability_max"),
            rain: f("precipitation_sum"),
            snow: f("snowfall_sum"),
            wind: f("wind_speed_10m_max"),
            gust: f("wind_gusts_10m_max"),
            uv: f("uv_index_max"),
            sunrise: sun("sunrise"),
            sunset: sun("sunset"),
        })
    };
    Some(Weather {
        offset: v["utc_offset_seconds"].as_i64().unwrap_or(0).clamp(-DAY, DAY),
        temp: num(&c["temperature_2m"])?,
        feels: num(&c["apparent_temperature"]),
        humidity: num(&c["relative_humidity_2m"]),
        dew: num(&c["dew_point_2m"]),
        wind: num(&c["wind_speed_10m"]),
        gust: num(&c["wind_gusts_10m"]),
        from: num(&c["wind_direction_10m"]),
        pressure: num(&c["pressure_msl"]),
        visibility: num(&c["visibility"]),
        clouds: num(&c["cloud_cover"]),
        uv: num(&c["uv_index"]),
        sky: sky(c["weather_code"].as_i64()?),
        day: c["is_day"].as_i64() != Some(0),
        hours: h["time"].as_array()?.iter().enumerate().filter_map(hour).collect(),
        days: d["time"].as_array()?.iter().enumerate().filter_map(day).collect(),
    })
}
impl Weather {
    /// The hour that has begun and those after it.
    pub fn ahead(&self, now: i64) -> &[Hour] {
        let from = self.hours.iter().position(|h| h.at + 3600 > now).unwrap_or(self.hours.len());
        &self.hours[from..]
    }
    pub fn on(&self, d: Date) -> &[Hour] {
        let from = self.hours.iter().position(|h| Date::of(h.at) >= d).unwrap_or(self.hours.len());
        let n = self.hours[from..].iter().take_while(|h| Date::of(h.at) == d).count();
        &self.hours[from..from + n]
    }
    /// The days that are not over there.
    pub fn coming(&self, now: i64) -> &[Day] {
        let from = self.days.iter().position(|d| d.date >= Date::of(now)).unwrap_or(self.days.len());
        &self.days[from..]
    }
}

/// Words that belong together are one text, so that a translator sees them side by side.
pub const COMPASS: &str = "N, NE, E, SE, S, SW, W, NW";
pub const UV: &str = "Low, Moderate, High, Very high, Extreme";
pub const EUROPE: &str = "Good, Fair, Medium, Poor, Very poor, Extremely poor";
pub const US: &str = "Good, Acceptable, Bad for sensitive people, Unhealthy, Very unhealthy, Hazardous";
pub const PHASES: &str = "New moon, Waxing crescent, First quarter, Waxing gibbous, Full moon, Waning gibbous, Last quarter, Waning crescent";
pub const PLANTS: &str = "Alder, Birch, Grass, Mugwort, Olive, Ragweed";
pub fn word(list: &'static str, i: usize) -> &'static str {
    crate::i18n::tr(list).split(", ").nth(i).unwrap_or("")
}

/// How strong the sun is, by the scale of the WHO.
pub fn uv_level(uv: f32) -> usize {
    [3.0, 6.0, 8.0, 11.0].iter().filter(|t| uv.round() >= **t).count()
}
/// Of eight, clockwise from north.
pub fn compass(degrees: f32) -> usize {
    (degrees.rem_euclid(360.0) / 45.0).round() as usize % 8
}

// Air.

#[derive(Clone, Debug, PartialEq)]
pub struct Air {
    pub europe: Option<f32>,
    pub us: Option<f32>,
    /// In µg/m³, by `POLLUTANTS`.
    pub parts: [Option<f32>; 6],
    /// Grains per m³, by `POLLEN`. Known for Europe, in season.
    pub pollen: [Option<f32>; 6],
}
/// What the answer calls them, how they are written, and where the bands of the European index end.
pub const POLLUTANTS: [(&str, &str, Option<[f32; 5]>); 6] = [
    ("pm2_5", "PM2.5", Some([5.0, 15.0, 50.0, 90.0, 140.0])),
    ("pm10", "PM10", Some([15.0, 45.0, 120.0, 195.0, 270.0])),
    ("nitrogen_dioxide", "NO₂", Some([10.0, 25.0, 60.0, 100.0, 150.0])),
    ("ozone", "O₃", Some([60.0, 100.0, 120.0, 160.0, 180.0])),
    ("sulphur_dioxide", "SO₂", Some([20.0, 40.0, 125.0, 190.0, 275.0])),
    ("carbon_monoxide", "CO", None),
];
pub const POLLEN: [&str; 6] = ["alder_pollen", "birch_pollen", "grass_pollen", "mugwort_pollen", "olive_pollen", "ragweed_pollen"];

pub fn air(json: &str) -> Option<Air> {
    let v: Value = serde_json::from_str(json).ok()?;
    let c = v.get("current")?.as_object()?;
    let f = |k: &str| c.get(k).and_then(num);
    Some(Air { europe: f("european_aqi"), us: f("us_aqi"), parts: POLLUTANTS.map(|p| f(p.0)), pollen: POLLEN.map(f) })
}
/// The band a value is in, 0 (good) to 5.
pub fn europe_level(v: f32) -> usize {
    [20.0, 40.0, 60.0, 80.0, 100.0].iter().filter(|t| v >= **t).count()
}
pub fn us_level(v: f32) -> usize {
    [50.0, 100.0, 150.0, 200.0, 300.0].iter().filter(|t| v > **t).count()
}
pub fn part_level(bands: &[f32; 5], v: f32) -> usize {
    bands.iter().filter(|t| v > **t).count()
}

// Where it is, for whoever has to know the country.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// Two letters.
    pub country: String,
    /// What it and the areas around it are called, folded.
    pub names: Vec<String>,
}
impl Place {
    /// Whether the European index is the usual one there.
    pub fn european(&self) -> bool {
        const MORE: [&str; 5] = ["IS", "LI", "NO", "GB", "CH"];
        const EU: &str = "AT BE BG HR CY CZ DK EE FI FR DE GR HU IE IT LV LT LU MT NL PL PT RO SK SI ES SE";
        MORE.contains(&self.country.as_str()) || (self.country.len() == 2 && EU.split(' ').any(|c| c == self.country))
    }
}
/// The town at these coordinates among all of its name.
pub fn place(json: &str, lat: f64, lon: f64) -> Option<Place> {
    let v: Value = serde_json::from_str(json).ok()?;
    let off = |t: &Value| Some((t["latitude"].as_f64()? - lat).abs() + (t["longitude"].as_f64()? - lon).abs());
    let (_, t) = v["results"].as_array()?.iter().filter_map(|t| Some((off(t)?, t))).filter(|x| x.0 < 0.1).min_by(|a, b| a.0.total_cmp(&b.0))?;
    let names = ["name", "admin1", "admin2", "admin3", "admin4"].iter().filter_map(|k| t[*k].as_str()).map(area).filter(|n| !n.is_empty()).collect();
    Some(Place { country: t["country_code"].as_str()?.to_uppercase(), names })
}
/// A name without accents, and without the words that only say what kind of area it is.
fn area(s: &str) -> String {
    const KIND: &str =
        " kreis landkreis stadt stadtkreis county province provincia provincie region regione departement department district okres powiat wojewodztwo voivodeship municipality comune gemeente concelho distrito kraj kreisfreie hansestadt judetul municipiul of de di do da e the city ";
    let plain: String = s.chars().map(crate::search::fold).map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    plain.split_whitespace().filter(|w| !KIND.contains(&format!(" {w} "))).collect::<Vec<_>>().join(" ")
}

// Warnings.

#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    /// Stays the same while it is only written anew.
    pub id: String,
    pub title: String,
    pub text: String,
    /// 1 yellow, 2 orange, 3 red.
    pub level: u8,
    /// UTC.
    pub from: i64,
    pub until: i64,
}

/// What MeteoAlarm calls the countries it has.
pub fn meteoalarm(country: &str) -> Option<&'static str> {
    const ALL: &str = "AD andorra AT austria BA bosnia-herzegovina BE belgium BG bulgaria CH switzerland CY cyprus CZ czechia DE germany DK denmark EE estonia ES spain FI finland FR france GB united-kingdom GR greece HR croatia HU hungary IE ireland IL israel IS iceland IT italy LT lithuania LU luxembourg LV latvia MD moldova ME montenegro MK republic-of-north-macedonia MT malta NL netherlands NO norway PL poland PT portugal RO romania RS serbia SE sweden SI slovenia SK slovakia UA ukraine";
    let mut w = ALL.split(' ');
    while let (Some(c), Some(name)) = (w.next(), w.next()) {
        if c == country {
            return Some(name);
        }
    }
    None
}

/// The language in which the feed of a country names its areas, next to English.
pub fn tongue(country: &str) -> &'static str {
    match country {
        "AT" | "CH" | "DE" | "LU" => "de",
        "BE" => "fr",
        "BA" => "bs",
        "CZ" => "cs",
        "DK" => "da",
        "EE" => "et",
        "ES" | "AD" => "es",
        "FI" => "fi",
        "FR" => "fr",
        "GR" | "CY" => "el",
        "HR" => "hr",
        "HU" => "hu",
        "IT" => "it",
        "LT" => "lt",
        "LV" => "lv",
        "NL" => "nl",
        "NO" => "no",
        "PL" => "pl",
        "PT" => "pt",
        "RO" | "MD" => "ro",
        "RS" => "sr",
        "SE" => "sv",
        "SI" => "sl",
        "SK" => "sk",
        _ => "en",
    }
}

/// What stands in the elements of this name, whatever their prefix. Not for elements inside their own kind.
fn elements<'a>(xml: &'a str, name: &'static str) -> impl Iterator<Item = &'a str> {
    let mut rest = xml;
    std::iter::from_fn(move || loop {
        rest = &rest[rest.find('<')? + 1..];
        let whole = &rest[..rest.find(|c: char| c == '>' || c == '/' || c.is_whitespace())?];
        if whole.rsplit(':').next() != Some(name) {
            continue;
        }
        let end = end_of_tag(rest)?;
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') {
            continue;
        }
        let n = after.find(&format!("</{whole}>"))?;
        rest = &after[n..];
        return Some(&after[..n]);
    })
}
fn written(xml: &str, name: &'static str) -> String {
    let t = elements(xml, name).next().unwrap_or("").trim();
    t.strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")).map_or_else(|| plain(t), str::to_string).trim().to_string()
}

/// Where the warnings are that a country has for this place. The short feed names only their areas. `None`: that was no answer at all.
pub fn europe_links(feed: &str, lat: f64, lon: f64, place: &Place, now: i64) -> Option<Vec<String>> {
    const HOME: &str = "https://feeds.meteoalarm.org/api/v1/warnings/";
    if !feed.contains("<feed") {
        return None;
    }
    let mut out: Vec<String> = vec![];
    for e in elements(feed, "entry") {
        if written(e, "status") != "Actual" || written(e, "message_type") == "Cancel" || !when(e, "expires").is_some_and(|t| t > now) {
            continue;
        }
        let Some(link) = e.find(HOME).map(|i| &e[i..]).and_then(|l| l.get(..l.find(['"', '?', '<'])?)) else { continue };
        if !out.iter().any(|o| o == link) && covers(e, lat, lon, place) {
            out.push(link.to_string());
        }
    }
    Some(out)
}
fn when(xml: &str, name: &'static str) -> Option<i64> {
    moment(&Value::String(written(xml, name))).filter(|t| *t > 0)
}
/// One warning in full, in this language if it has it. `None` if there is nothing to beware of.
pub fn europe_warning(cap: &str, language: &str, now: i64) -> Option<Warning> {
    let infos: Vec<&str> = elements(cap, "info").collect();
    // Some fields may stand in one of the languages only. `2; yellow; Moderate`
    let level = infos.iter().flat_map(|i| elements(i, "parameter")).find(|p| written(p, "valueName") == "awareness_level").map(|p| written(p, "value"))?;
    let level = level.split(';').next()?.trim().parse::<u8>().ok()?;
    if level < 2 || infos.iter().any(|i| elements(i, "responseType").any(|r| r.trim() == "AllClear")) {
        return None;
    }
    let speaks = |i: &&&str, l: &str| written(i, "language").get(..2).is_some_and(|x| x.eq_ignore_ascii_case(l));
    let i = infos.iter().find(|i| speaks(i, language.get(..2).unwrap_or("en"))).or_else(|| infos.iter().find(|i| speaks(i, "en"))).or(infos.first())?;
    let fields = ["event", "headline", "description", "instruction", "onset", "effective", "expires"];
    let i = Value::Object(fields.into_iter().map(|k| (k.to_string(), Value::String(written(i, k)))).collect());
    warning(&i, level - 1, now, Some(&written(cap, "identifier")))
}
/// Those of the National Weather Service for one point.
pub fn us_warnings(json: &str, now: i64) -> Option<Vec<Warning>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let one = |f: &Value| {
        let p = &f["properties"];
        if p["status"].as_str().is_some_and(|s| s != "Actual") {
            return None;
        }
        let level = match p["severity"].as_str()? {
            "Extreme" | "Severe" => 3,
            "Moderate" => 2,
            "Minor" => 1,
            _ => return None,
        };
        warning(p, level, now, p["id"].as_str())
    };
    Some(tidy(v["features"].as_array()?.iter().filter_map(one).collect()))
}
fn warning(i: &Value, level: u8, now: i64, id: Option<&str>) -> Option<Warning> {
    let s = |k: &str| i[k].as_str().unwrap_or("").trim();
    let time = |k: &str| moment(&i[k]).filter(|t| *t > 0);
    let until = time("ends").or_else(|| time("expires"))?;
    let title = [s("event"), s("headline")].into_iter().find(|t| !t.is_empty())?.to_string();
    let text = [s("description"), s("instruction")].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    let from = time("onset").or_else(|| time("effective"));
    let id = format!("{title} {}", from.map_or(id.unwrap_or("").to_string(), |f| f.to_string()));
    (until > now).then(|| Warning { id, title, text, level: level.min(3), from: from.unwrap_or(now), until })
}
/// The worst first, each once.
pub fn tidy(mut v: Vec<Warning>) -> Vec<Warning> {
    v.sort_by(|a, b| (b.level, a.from, &a.id).cmp(&(a.level, b.from, &b.id)));
    v.dedup_by(|a, b| a.id == b.id);
    v
}
/// By its outline if it has one, by its name otherwise.
fn covers(entry: &str, lat: f64, lon: f64, place: &Place) -> bool {
    let shapes: Vec<_> = elements(entry, "polygon").map(outline).filter(|p| p.len() > 2).collect();
    if !shapes.is_empty() {
        return shapes.iter().any(|p| inside(p, lat, lon));
    }
    elements(entry, "areaDesc").flat_map(|a| areas(&plain(a))).any(|n| !n.is_empty() && place.names.contains(&n))
}
fn areas(name: &str) -> Vec<String> {
    // Poland: `Małopolskie Province Tatrzański County`. Czechia: `Zlínský kraj (Vsetín, Zlín)` is not all of it.
    let part = name.split_once(" Province ").map(|p| p.1).or_else(|| name.split_once(" kraj (").map(|p| p.1)).unwrap_or(name);
    part.split([',', ';', '/', '|']).flat_map(|p| p.split(" und ")).map(area).collect()
}
fn outline(s: &str) -> Vec<(f64, f64)> {
    s.split_whitespace().filter_map(|p| p.split_once(',')).filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).collect()
}
fn inside(p: &[(f64, f64)], lat: f64, lon: f64) -> bool {
    let mut odd = false;
    for (i, a) in p.iter().enumerate() {
        let b = p[(i + p.len() - 1) % p.len()];
        if (a.0 > lat) != (b.0 > lat) && lon < (b.1 - a.1) * (lat - a.0) / (b.0 - a.0) + a.1 {
            odd = !odd;
        }
    }
    odd
}

// Space.

/// The planetary K index as NOAA estimates it now, 0–9.
pub fn kp(json: &str) -> Option<f32> {
    let v: Value = serde_json::from_str(json).ok()?;
    v.as_array()?.iter().rev().find_map(|x| num(&x["estimated_kp"])).filter(|k| (0.0..=9.0).contains(k))
}
/// NOAA's scale of geomagnetic storms, 0–5. Thirds are rounded there, so 4.67 is a five.
pub fn storm(kp: f32) -> u8 {
    [4.66, 5.66, 6.66, 7.66, 8.99].iter().filter(|t| kp > **t).count() as u8
}
/// A guess at how likely an aurora can be seen on a clear night, 0–95. From the latitude where it stands overhead.
pub fn aurora(kp: f32, lat: f64) -> f32 {
    const EDGE: [f32; 10] = [66.5, 64.5, 62.4, 60.4, 58.3, 56.3, 54.2, 52.2, 50.1, 48.1];
    let k = kp.clamp(0.0, 9.0);
    let i = (k as usize).min(8);
    let far = lat.abs() as f32 - (EDGE[i] + (EDGE[i + 1] - EDGE[i]) * (k - i as f32));
    if far >= 0.0 {
        (70.0 + far * 5.0).min(95.0)
    } else {
        70.0 * (far / 4.0).exp()
    }
}

// The past.

#[derive(Clone, Debug, PartialEq)]
pub struct Gone {
    pub date: Date,
    pub low: f32,
    pub high: f32,
    pub mean: f32,
    pub rain: Option<f32>,
    pub gust: Option<f32>,
    /// Sunshine, in seconds.
    pub sun: Option<f32>,
}
/// The archive is a few days behind; those are left out.
pub fn past(json: &str) -> Option<Vec<Gone>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let d = &v["daily"];
    let one = |(i, t): (usize, &Value)| {
        let f = |k: &str| num(&d[k][i]);
        let (low, high) = (f("temperature_2m_min")?, f("temperature_2m_max")?);
        Some(Gone {
            date: Date::parse(t.as_str()?)?,
            low,
            high,
            mean: f("temperature_2m_mean").unwrap_or((low + high) / 2.0),
            rain: f("precipitation_sum"),
            gust: f("wind_gusts_10m_max"),
            sun: f("sunshine_duration"),
        })
    };
    Some(d["time"].as_array()?.iter().enumerate().filter_map(one).collect())
}
/// The day with the most of something.
pub fn most(days: &[Gone], of: impl Fn(&Gone) -> Option<f32>) -> Option<(Date, f32)> {
    days.iter().filter_map(|d| Some((d.date, of(d)?))).max_by(|a, b| a.1.total_cmp(&b.1))
}
/// No more than `n` values, each the average of its share.
pub fn thin(v: &[f32], n: usize) -> Vec<f32> {
    if v.len() <= n || n == 0 {
        return v.to_vec();
    }
    (0..n).map(|i| &v[i * v.len() / n..(i + 1) * v.len() / n]).map(|p| p.iter().sum::<f32>() / p.len().max(1) as f32).collect()
}
/// `n` values for each step from one value to the next, along a line that bends softly and never leaves the values.
pub fn fine(v: &[f32], n: usize) -> Vec<f32> {
    let step = |i: usize| v[i + 1] - v[i];
    // How steep it is at each value: level at a peak, between its neighbours elsewhere.
    let steep = |i: usize| {
        if i == 0 || i + 1 == v.len() {
            return step(i.min(v.len() - 2));
        }
        let (a, b) = (step(i - 1), step(i));
        if a * b > 0.0 {
            2.0 * a * b / (a + b)
        } else {
            0.0
        }
    };
    let part = |i: usize, t: f32| {
        let (a, b) = (steep(i), steep(i + 1));
        let d = step(i);
        v[i] + t * (a + t * (3.0 * d - 2.0 * a - b + t * (a + b - 2.0 * d)))
    };
    let steps = v.len().saturating_sub(1);
    (0..steps).flat_map(|i| (0..n).map(move |k| (i, k as f32 / n as f32))).map(|(i, t)| part(i, t)).chain(v.last().copied()).collect()
}

// The moon. Good to a few minutes, by the short formulas of the Astronomical Almanac.

/// Its longitude and latitude, and the longitude of the sun, in degrees.
fn moon_at(utc: i64) -> (f64, f64, f64) {
    let d = (utc - 946_728_000) as f64 / DAY as f64;
    let sin = |x: f64| x.to_radians().sin();
    let m = 134.963 + 13.064993 * d;
    let f = 93.272 + 13.229350 * d;
    let s = 357.529 + 0.98560028 * d;
    let up = 297.850 + 12.190749 * d;
    let l = 218.316 + 13.176396 * d + 6.289 * sin(m) - 1.274 * sin(m - 2.0 * up) + 0.658 * sin(2.0 * up) + 0.214 * sin(2.0 * m) - 0.186 * sin(s);
    let sun = 280.459 + 0.98564736 * d + 1.915 * sin(s) + 0.020 * sin(2.0 * s);
    (l, 5.128 * sin(f), sun)
}
/// How far through its phases: 0 new, 0.5 full, below 1.
pub fn moon(utc: i64) -> f64 {
    let (l, _, sun) = moon_at(utc);
    (l - sun).rem_euclid(360.0) / 360.0
}
/// Of eight: new, waxing crescent, first quarter, … The four moments last about a day and a half.
pub fn moon_phase(p: f64) -> usize {
    let q = (p * 4.0).round();
    if (p * 4.0 - q).abs() < 0.1 {
        q as usize % 4 * 2
    } else {
        (p * 4.0) as usize % 4 * 2 + 1
    }
}
fn moon_height(utc: i64, lat: f64, lon: f64) -> f64 {
    let (l, b, _) = moon_at(utc);
    let (l, b, e) = (l.to_radians(), b.to_radians(), 23.439f64.to_radians());
    let ra = (l.sin() * e.cos() - b.tan() * e.sin()).atan2(l.cos());
    let dec = (b.sin() * e.cos() + b.cos() * e.sin() * l.sin()).asin();
    let turn = (280.461 + 360.98564737 * (utc - 946_728_000) as f64 / DAY as f64 + lon).to_radians();
    let lat = lat.to_radians();
    (lat.sin() * dec.sin() + lat.cos() * dec.cos() * (turn - ra).cos()).asin().to_degrees()
}
/// When it rises and sets within the 24 hours from `start`, both UTC. On some days one of them does not happen.
pub fn moon_times(start: i64, lat: f64, lon: f64) -> (Option<i64>, Option<i64>) {
    const STEP: i64 = 600;
    // The moon is close enough that being on the ground, not in the middle of the earth, counts.
    let h = |t| moon_height(t, lat, lon) - 0.125;
    let (mut rise, mut set) = (None, None);
    let mut was = h(start);
    for t in (start + STEP..=start + DAY).step_by(STEP as usize) {
        let is = h(t);
        if (was < 0.0) != (is < 0.0) {
            let at = t - STEP + (STEP as f64 * was / (was - is)) as i64;
            if is >= 0.0 { &mut rise } else { &mut set }.get_or_insert(at);
        }
        was = is;
    }
    (rise, set)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"{"utc_offset_seconds":3600,"current":{"time":"2026-12-24T11:15","temperature_2m":5.1,"apparent_temperature":2.0,"wind_speed_10m":9,"relative_humidity_2m":80,"weather_code":61,"is_day":1,"uv_index":null},
      "hourly":{"time":["2026-12-24T10:00","2026-12-24T11:00","2026-12-24T12:00","2026-12-25T00:00"],"temperature_2m":[4,5,6,1],"weather_code":[3,61,0,0],"precipitation_probability":[1,2,null,4],"is_day":[1,1,1,0]},
      "daily":{"time":["2026-12-24","2026-12-25","2026-12-26"],"temperature_2m_min":[1,2,null],"temperature_2m_max":[7,8,null],"weather_code":[95,0,null],"sunrise":["2026-12-24T07:40","2026-12-25T07:40",null],"sunset":["2026-12-24T15:40","1970-01-01T00:00",null]}}"#;
    #[test]
    fn reads_weather() {
        let w = weather(ANSWER).unwrap();
        assert_eq!((w.sky, w.offset, w.uv, w.wind), (Sky::Rain, 3600, None, Some(9.0)));
        let d = Date::new(2026, 12, 24);
        let now = d.at(11 * 60 + 15);
        assert_eq!(w.ahead(now).iter().map(|h| h.temp).collect::<Vec<_>>(), [5.0, 6.0, 1.0]);
        assert_eq!((w.on(d).len(), w.on(d.add(1)).len(), w.on(d.add(5)).len()), (3, 1, 0));
        // What the model does not reach is left out, not shown as zero degrees.
        assert_eq!((w.days.len(), w.days[0].sky, w.hours[2].chance), (2, Sky::Storm, None));
        assert_eq!((w.days[0].sunset, w.days[1].sunset), (Some(d.at(15 * 60 + 40)), None));
        assert_eq!(w.coming(now + DAY).len(), 1);
        assert!(w.ahead(now + 9 * DAY).is_empty());
        assert!(weather("{}").is_none());
    }
    #[test]
    fn reads_air() {
        let a = air(r#"{"current":{"european_aqi":41,"us_aqi":50,"pm2_5":15.1,"grass_pollen":null,"birch_pollen":3}}"#).unwrap();
        assert_eq!((europe_level(a.europe.unwrap()), us_level(a.us.unwrap())), (2, 0));
        assert_eq!((part_level(&POLLUTANTS[0].2.unwrap(), a.parts[0].unwrap()), a.pollen[1], a.pollen[2]), (2, Some(3.0), None));
    }
    #[test]
    fn scales() {
        assert_eq!([0.0, 2.4, 2.5, 5.0, 7.6, 10.9, 14.0].map(uv_level), [0, 0, 1, 1, 3, 4, 4]);
        assert_eq!([0.0, 22.0, 23.0, 180.0, 359.0].map(compass), [0, 0, 1, 4, 0]);
        assert_eq!([4.0, 4.67, 5.33, 6.0, 9.0].map(storm), [0, 1, 1, 2, 5]);
        assert_eq!(kp(r#"[{"estimated_kp":2.33},{"estimated_kp":5.0},{"estimated_kp":null}]"#), Some(5.0));
        assert!(aurora(2.0, 69.6) > 90.0 && aurora(2.0, 48.8) < 5.0 && aurora(9.0, 48.8) > 70.0);
    }
    #[test]
    fn lists_are_whole_in_every_language() {
        for l in crate::i18n::locales() {
            for list in [COMPASS, UV, EUROPE, US, PHASES, PLANTS] {
                let line = l.text(list);
                assert_eq!(line.split(", ").filter(|w| !w.trim().is_empty()).count(), list.split(", ").count(), "{}: {line}", l.name());
            }
        }
    }
    #[test]
    fn finds_the_place() {
        let json = r#"{"results":[{"name":"Lyon","latitude":10.0,"longitude":4.8,"country_code":"US"},
          {"name":"Lyon","latitude":45.75,"longitude":4.85,"country_code":"FR","admin1":"Auvergne-Rhône-Alpes","admin2":"Rhône"}]}"#;
        let p = place(json, 45.748, 4.847).unwrap();
        assert_eq!((p.country.as_str(), p.names.clone(), p.european()), ("FR", vec!["lyon".into(), "auvergne rhone alpes".into(), "rhone".into()], true));
        assert!(place(json, 0.0, 0.0).is_none());
        assert_eq!((meteoalarm("FR"), meteoalarm("US"), meteoalarm("")), (Some("france"), None, None));
        assert!(!Place::default().european());
    }
    fn entry(area: &str, more: &str) -> String {
        format!(
            r#"<entry><cap:geocode><value>x</value></cap:geocode>{area}<cap:expires>2026-12-25T00:00:00+01:00</cap:expires><cap:status>Actual</cap:status>{more}<link type="application/cap+xml" href="https://feeds.meteoalarm.org/api/v1/warnings/feeds-france/{}"/></entry>"#,
            area.len()
        )
    }
    #[test]
    fn finds_the_warnings_of_a_place() {
        let p = Place { country: "FR".into(), names: vec!["rhone".into(), "tatrzanski".into(), "munchen".into(), "vsetin".into()] };
        let now = Date::new(2026, 12, 24).at(600);
        let read = |all: &[String]| europe_links(&format!("<?xml version='1.0'?><feed>{}</feed>", all.join("")), 45.75, 4.85, &p, now).unwrap().len();
        let named = |n: &str| entry(&format!("<cap:areaDesc>{n}</cap:areaDesc>"), "");
        for n in ["Rhône", "Ain, Rhône", "Małopolskie Province Tatrzański County", "Kreis und Stadt München", "Zlínský kraj (Rožnov, Vsetín)"] {
            assert_eq!(read(&[named(n), named(n)]), 1, "{n}");
        }
        for n in ["Bouches-du-Rhône", "", "Rhône Province Ain County"] {
            assert_eq!(read(&[named(n)]), 0, "{n}");
        }
        // An outline counts more than a name.
        let near = "<cap:polygon>45,4 46,4 46,5 45,5 45,4</cap:polygon><cap:areaDesc>x</cap:areaDesc>";
        let far = "<cap:polygon>55,4 56,4 56,5 55,4</cap:polygon><cap:areaDesc>Rhône</cap:areaDesc>";
        assert_eq!((read(&[entry(near, "")]), read(&[entry(far, "")]), read(&[entry(near, "<cap:message_type>Cancel</cap:message_type>")])), (1, 0, 0));
        assert_eq!(europe_links(&format!("<feed>{}</feed>", named("Rhône")), 0.0, 0.0, &p, now + DAY), Some(vec![]));
        assert!(europe_links("<html>", 0.0, 0.0, &p, now).is_none());
    }
    #[test]
    fn reads_warnings() {
        let now = Date::new(2026, 12, 24).at(600);
        let info = |l: &str, e: &str, level: &str| {
            format!(
                "<info><language>{l}</language><event>{e}</event><responseType>Prepare</responseType><onset>2026-12-24T10:00:00+01:00</onset><expires>2026-12-25T00:00:00+01:00</expires><description>a &amp; b</description><parameter><valueName>x</valueName><value>9</value></parameter><parameter><valueName>awareness_level</valueName><value>{level}</value></parameter></info>"
            )
        };
        let read = |level: &str, lang| europe_warning(&format!("<alert><identifier>x</identifier>{}{}</alert>", info("en-GB", "Wind", level), info("fr-FR", "Vent", level)), lang, now);
        let w = read("2; yellow; Moderate", "fr").unwrap();
        assert_eq!((w.title.as_str(), w.text.as_str(), w.level, w.until), ("Vent", "a & b", 1, Date::new(2026, 12, 24).at(23 * 60)));
        assert_eq!(read("4; red; Extreme", "de").map(|w| (w.title, w.level)), Some(("Wind".into(), 3)));
        assert_eq!(read("1; green; Minor", "en"), None);
        let clear = info("en", "Wind", "3; orange; Severe").replace("Prepare", "AllClear");
        assert_eq!(europe_warning(&clear, "en", now), None);
        let us = r#"{"features":[{"properties":{"id":"a","event":"Flood Watch","severity":"Severe","expires":"2026-12-24T12:00:00-05:00","ends":null}},{"properties":{"id":"b","event":"Old","severity":"Severe","expires":"2026-12-23T12:00:00-05:00"}},{"properties":{"id":"c","status":"Test","event":"Test","severity":"Severe","expires":"2026-12-24T12:00:00-05:00"}}]}"#;
        assert_eq!(us_warnings(us, now).unwrap().iter().map(|w| (w.title.as_str(), w.level)).collect::<Vec<_>>(), [("Flood Watch", 3)]);
    }
    #[test]
    fn reads_the_past() {
        let g = past(r#"{"daily":{"time":["2026-12-20","2026-12-21","2026-12-22"],"temperature_2m_min":[1,-3,null],"temperature_2m_max":[5,3,null],"precipitation_sum":[0,2.5,null]}}"#).unwrap();
        assert_eq!((g.len(), g[0].mean, most(&g, |d| d.rain)), (2, 3.0, Some((Date::new(2026, 12, 21), 2.5))));
        assert_eq!((most(&g, |d| Some(-d.low)).unwrap().0.d, most(&g, |d| d.sun)), (21, None));
        assert_eq!((thin(&[1.0, 3.0, 5.0, 7.0], 2), thin(&[1.0], 5), thin(&[], 3)), (vec![2.0, 6.0], vec![1.0], vec![]));
        assert_eq!((fine(&[], 4), fine(&[2.0], 4), fine(&[0.0, 1.0, 2.0], 2)), (vec![], vec![2.0], vec![0.0, 0.5, 1.0, 1.5, 2.0]));
        let bent = fine(&[0.0, 1.0, 5.0, 5.0, 2.0], 8);
        assert_eq!((bent.len(), bent[8], bent[16]), (33, 1.0, 5.0));
        assert!(bent[..17].windows(2).all(|w| w[0] <= w[1]) && bent.iter().all(|v| (0.0..=5.0).contains(v)));
    }
    #[test]
    fn the_moon() {
        // An eclipse of the sun on 12 August 2026 at 17:46 UTC, one of the moon on 28 August at 4:13.
        let new = moon(Date::new(2026, 8, 12).at(17 * 60 + 46));
        assert!(!(0.004..=0.996).contains(&new), "{new}");
        assert!((moon(Date::new(2026, 8, 28).at(4 * 60 + 13)) - 0.5).abs() < 0.004);
        assert_eq!([0.0, 0.12, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9, 0.999].map(moon_phase), [0, 1, 2, 3, 4, 5, 6, 7, 0]);
        // A full moon rises about when the sun sets and the other way round.
        let (rise, set) = moon_times(Date::new(2026, 3, 3).at(0), 51.5, -0.1);
        let hour = |t: Option<i64>| (t.unwrap() - Date::new(2026, 3, 3).at(0)) as f64 / 3600.0;
        assert!((17.0..18.7).contains(&hour(rise)) && (6.0..7.5).contains(&hour(set)), "{} {}", hour(rise), hour(set));
        // Every day has at most one of each, and they are on the day.
        for d in 0..60 {
            let start = Date::new(2026, 1, 1).add(d).at(0);
            for t in <[_; 2]>::from(moon_times(start, 48.8, 2.3)).into_iter().flatten() {
                assert!((start..=start + DAY).contains(&t));
            }
        }
    }
}
