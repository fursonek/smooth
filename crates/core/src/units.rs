//! Units inside search: `10 km in miles`, `70 F to C`, `5 ft 11 in cm`. All of it stands in the table below, so nothing is asked online.
use crate::calc;

/// What can be turned into one another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Length,
    Area,
    Volume,
    Mass,
    Speed,
    Time,
    Data,
    Pressure,
    Energy,
    Power,
    Heat,
}
use Kind::*;

/// How it is written in a result, what it measures, how much it is of the first one of its kind, and its names in small letters.
type Unit = (&'static str, Kind, f64, &'static [&'static str]);
const UNITS: &[Unit] = &[
    ("m", Length, 1.0, &["m", "meter", "meters", "metre", "metres"]),
    ("nm", Length, 1e-9, &["nm", "nanometer", "nanometers", "nanometre", "nanometres"]),
    ("µm", Length, 1e-6, &["µm", "μm", "um", "micron", "microns", "micrometer", "micrometers", "micrometre", "micrometres"]),
    ("mm", Length, 1e-3, &["mm", "millimeter", "millimeters", "millimetre", "millimetres"]),
    ("cm", Length, 0.01, &["cm", "centimeter", "centimeters", "centimetre", "centimetres"]),
    ("dm", Length, 0.1, &["dm", "decimeter", "decimeters", "decimetre", "decimetres"]),
    ("km", Length, 1e3, &["km", "kilometer", "kilometers", "kilometre", "kilometres"]),
    ("in", Length, 0.0254, &["in", "inch", "inches", "\"", "″"]),
    ("ft", Length, 0.3048, &["ft", "foot", "feet", "'", "′"]),
    ("yd", Length, 0.9144, &["yd", "yard", "yards"]),
    ("mi", Length, 1609.344, &["mi", "mile", "miles"]),
    ("nmi", Length, 1852.0, &["nmi", "nautical mile", "nautical miles"]),
    ("m²", Area, 1.0, &["m²", "m2", "m^2", "sq m", "sqm", "square meter", "square meters", "square metre", "square metres"]),
    ("cm²", Area, 1e-4, &["cm²", "cm2", "cm^2", "sq cm", "square centimeter", "square centimeters", "square centimetre", "square centimetres"]),
    ("km²", Area, 1e6, &["km²", "km2", "km^2", "sq km", "square kilometer", "square kilometers", "square kilometre", "square kilometres"]),
    ("ha", Area, 1e4, &["ha", "hectare", "hectares"]),
    ("in²", Area, 0.0254 * 0.0254, &["in²", "in2", "in^2", "sq in", "square inch", "square inches"]),
    ("ft²", Area, 0.3048 * 0.3048, &["ft²", "ft2", "ft^2", "sq ft", "sqft", "square foot", "square feet"]),
    ("yd²", Area, 0.9144 * 0.9144, &["yd²", "yd2", "yd^2", "sq yd", "square yard", "square yards"]),
    ("mi²", Area, 1609.344 * 1609.344, &["mi²", "mi2", "mi^2", "sq mi", "square mile", "square miles"]),
    ("ac", Area, 4046.8564224, &["ac", "acre", "acres"]),
    ("l", Volume, 1.0, &["l", "liter", "liters", "litre", "litres"]),
    ("ml", Volume, 1e-3, &["ml", "milliliter", "milliliters", "millilitre", "millilitres", "cm³", "cm3", "cm^3", "cc"]),
    ("cl", Volume, 0.01, &["cl", "centiliter", "centiliters", "centilitre", "centilitres"]),
    ("dl", Volume, 0.1, &["dl", "deciliter", "deciliters", "decilitre", "decilitres"]),
    ("m³", Volume, 1e3, &["m³", "m3", "m^3", "cubic meter", "cubic meters", "cubic metre", "cubic metres"]),
    ("US tsp", Volume, GALLON / 768.0, &["tsp", "teaspoon", "teaspoons"]),
    ("US tbsp", Volume, GALLON / 256.0, &["tbsp", "tablespoon", "tablespoons"]),
    ("US fl oz", Volume, GALLON / 128.0, &["fl oz", "floz", "fluid ounce", "fluid ounces"]),
    ("US cups", Volume, GALLON / 16.0, &["cup", "cups"]),
    ("US pt", Volume, GALLON / 8.0, &["pt", "pint", "pints"]),
    ("US qt", Volume, GALLON / 4.0, &["qt", "quart", "quarts"]),
    ("US gal", Volume, GALLON, &["gal", "gallon", "gallons", "us gal", "us gallon", "us gallons"]),
    ("UK gal", Volume, 4.54609, &["uk gal", "uk gallon", "uk gallons", "imperial gallon", "imperial gallons"]),
    ("UK pt", Volume, 4.54609 / 8.0, &["uk pt", "uk pint", "uk pints", "imperial pint", "imperial pints"]),
    ("ft³", Volume, 28.316846592, &["ft³", "ft3", "ft^3", "cubic foot", "cubic feet"]),
    ("kg", Mass, 1.0, &["kg", "kilo", "kilos", "kilogram", "kilograms"]),
    ("mg", Mass, 1e-6, &["mg", "milligram", "milligrams"]),
    ("g", Mass, 1e-3, &["g", "gram", "grams"]),
    ("dag", Mass, 0.01, &["dag", "dkg", "decagram", "decagrams"]),
    ("t", Mass, 1e3, &["t", "tonne", "tonnes", "metric ton", "metric tons"]),
    ("oz", Mass, POUND / 16.0, &["oz", "ounce", "ounces"]),
    ("lb", Mass, POUND, &["lb", "lbs", "pound", "pounds"]),
    ("st", Mass, POUND * 14.0, &["st", "stone", "stones"]),
    ("m/s", Speed, 1.0, &["m/s", "mps", "meters per second", "metres per second"]),
    ("km/h", Speed, 1.0 / 3.6, &["km/h", "kmh", "kph", "kmph", "kilometers per hour", "kilometres per hour"]),
    ("mph", Speed, 0.44704, &["mph", "mi/h", "miles per hour"]),
    ("ft/s", Speed, 0.3048, &["ft/s", "fps", "feet per second"]),
    ("kn", Speed, 1852.0 / 3600.0, &["kn", "kt", "kts", "knot", "knots"]),
    ("s", Time, 1.0, &["s", "sec", "secs", "second", "seconds"]),
    ("ms", Time, 1e-3, &["ms", "millisecond", "milliseconds"]),
    ("min", Time, 60.0, &["min", "mins", "minute", "minutes"]),
    ("h", Time, 3600.0, &["h", "hr", "hrs", "hour", "hours"]),
    ("d", Time, 86400.0, &["d", "day", "days"]),
    ("wk", Time, 604800.0, &["wk", "week", "weeks"]),
    ("B", Data, 1.0, &["b", "byte", "bytes"]),
    ("kB", Data, 1e3, &["kb", "kilobyte", "kilobytes"]),
    ("MB", Data, 1e6, &["mb", "megabyte", "megabytes"]),
    ("GB", Data, 1e9, &["gb", "gigabyte", "gigabytes"]),
    ("TB", Data, 1e12, &["tb", "terabyte", "terabytes"]),
    ("KiB", Data, 1024.0, &["kib", "kibibyte", "kibibytes"]),
    ("MiB", Data, 1048576.0, &["mib", "mebibyte", "mebibytes"]),
    ("GiB", Data, 1073741824.0, &["gib", "gibibyte", "gibibytes"]),
    ("TiB", Data, 1099511627776.0, &["tib", "tebibyte", "tebibytes"]),
    ("bit", Data, 0.125, &["bit", "bits"]),
    ("kbit", Data, 125.0, &["kbit", "kilobit", "kilobits"]),
    ("Mbit", Data, 125e3, &["mbit", "megabit", "megabits"]),
    ("Gbit", Data, 125e6, &["gbit", "gigabit", "gigabits"]),
    ("Pa", Pressure, 1.0, &["pa", "pascal", "pascals"]),
    ("hPa", Pressure, 100.0, &["hpa", "mbar", "millibar", "millibars"]),
    ("kPa", Pressure, 1e3, &["kpa"]),
    ("bar", Pressure, 1e5, &["bar", "bars"]),
    ("atm", Pressure, 101325.0, &["atm", "atmosphere", "atmospheres"]),
    ("psi", Pressure, 6894.757293168, &["psi"]),
    ("mmHg", Pressure, 133.322387415, &["mmhg"]),
    ("J", Energy, 1.0, &["j", "joule", "joules"]),
    ("kJ", Energy, 1e3, &["kj", "kilojoule", "kilojoules"]),
    ("cal", Energy, 4.184, &["cal"]),
    ("kcal", Energy, 4184.0, &["kcal", "calorie", "calories", "kilocalorie", "kilocalories"]),
    ("Wh", Energy, 3600.0, &["wh"]),
    ("kWh", Energy, 3.6e6, &["kwh"]),
    ("W", Power, 1.0, &["w", "watt", "watts"]),
    ("kW", Power, 1e3, &["kw", "kilowatt", "kilowatts"]),
    ("hp", Power, 745.6998715822702, &["hp", "horsepower"]),
    ("PS", Power, 735.49875, &["ps"]),
    // Their beginnings differ too, see `kelvin`.
    ("K", Heat, 1.0, &["k", "kelvin"]),
    ("°C", Heat, 1.0, &["°c", "c", "celsius", "degrees celsius"]),
    ("°F", Heat, 5.0 / 9.0, &["°f", "f", "fahrenheit", "degrees fahrenheit"]),
];
/// In litres and kilograms.
const GALLON: f64 = 3.785411784;
const POUND: f64 = 0.45359237;

/// What stands between the two in the languages where it is one short word, and signs for it.
const INTO: &[&str] = &["in", "to", "into", "as", "na", "do", "v", "en", "em", "a", "till", "til", "naar", "в", "на", "у", "=", "->", "→", "=>"];

fn unit(name: &str) -> Option<&'static Unit> {
    // The only ones whose meaning hangs on a capital: a megabit and a megabyte, both of them written a lot.
    match name {
        "Kb" => return unit("kbit"),
        "Mb" => return unit("mbit"),
        "Gb" => return unit("gbit"),
        _ => {}
    }
    let low = name.to_lowercase();
    UNITS.iter().find(|u| u.3.contains(&low.as_str()))
}
/// Where the scale of a temperature begins.
fn kelvin(u: &Unit) -> f64 {
    match u.0 {
        "°C" => 273.15,
        "°F" => 459.67 * 5.0 / 9.0,
        _ => 0.0,
    }
}

/// The number and the unit it is in, as in `calc::show`. `comma` and `points` are those of `calc::eval`.
pub fn convert(text: &str, comma: bool, points: bool) -> Option<(f64, &'static str)> {
    // Nothing that long is a question of this kind.
    if text.len() > 200 {
        return None;
    }
    let text = crate::quickadd::narrow(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    // From the right, because `in` is also a unit: `5 in in cm`, `10 cm in in`.
    (2..words.len()).rev().filter(|i| INTO.contains(&words[*i - 1].to_lowercase().as_str())).find_map(|i| {
        let to = unit(&words[i..].join(" "))?;
        let (base, kind) = amount(&words[..i - 1].join(" "), comma, points)?;
        let v = round((base - kelvin(to)) / to.2);
        (kind == to.1 && v.is_finite()).then_some((v, to.0))
    })
}
/// `5 ft 11 in` in the first unit of its kind.
fn amount(text: &str, comma: bool, points: bool) -> Option<(f64, Kind)> {
    let mut all: Option<(f64, Kind)> = None;
    let mut rest = text;
    while !rest.is_empty() {
        let (number, behind) = rest.split_at(rest.find(|c: char| c.is_alphabetic() || "°'\"′″".contains(c))?);
        // A digit right behind a letter belongs to the unit, as in `m2`.
        let glued = |at: usize| behind[..at].ends_with(|c: char| c.is_alphabetic() || c == '^');
        let end = behind.char_indices().find(|(i, c)| c.is_ascii_digit() && !glued(*i)).map_or(behind.len(), |(i, _)| i);
        let (name, next) = behind.split_at(end);
        let u = unit(name.trim())?;
        // In brackets even a bare number is a sum.
        let n = calc::eval(&format!("({})", number.trim()), comma, points)?;
        all = match all {
            None => Some((n * u.2 + kelvin(u), u.1)),
            // `5 ft 11 in` adds up, `20 °C 5 °F` means nothing.
            Some((sum, kind)) if kind == u.1 && kind != Heat && n >= 0.0 => Some((sum + n.copysign(sum) * u.2, kind)),
            _ => return None,
        };
        rest = next;
    }
    all
}
/// Seven digits are enough for anybody, but no whole number loses one of its own.
fn round(v: f64) -> f64 {
    if v == 0.0 || !v.is_finite() {
        return v;
    }
    let k = 10f64.powi((6 - v.abs().log10().floor() as i32).clamp(0, 300));
    let r = (v * k).round() / k;
    if r.is_finite() {
        r
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(t: &str) -> Option<String> {
        convert(t, false, false).map(|(v, u)| format!("{} {u}", calc::show(v, false)))
    }
    #[test]
    fn what_people_ask_for() {
        for (q, a) in [
            ("10 km in miles", "6.213712 mi"),
            ("10km to mi", "6.213712 mi"),
            ("70 F in C", "21.11111 °C"),
            ("20°C to °F", "68 °F"),
            ("-40 c = f", "-40 °F"),
            ("0 K in celsius", "-273.15 °C"),
            ("5 ft 11 in in cm", "180.34 cm"),
            ("5'11\" to cm", "180.34 cm"),
            ("10 in in cm", "25.4 cm"),
            ("2.54 cm in in", "1 in"),
            ("1/2 cup to ml", "118.2941 ml"),
            ("1,500 g in kg", "1.5 kg"),
            ("3 sq ft in m2", "0.2787091 m²"),
            ("50 m2 in square feet", "538.1955 ft²"),
            ("100 km/h in mph", "62.13712 mph"),
            ("90 min in h", "1.5 h"),
            ("1 GiB in MB", "1073.742 MB"),
            ("1234567890 B in B", "1234567890 B"),
            ("100 Mb in MB", "12.5 MB"),
            ("2 bar in psi", "29.00755 psi"),
            ("8 fl oz to ml", "236.5882 ml"),
            ("1 mm in km", "0.000001 km"),
            ("12 kg na lb", "26.45547 lb"),
            ("10 км/ч в mph", ""),
        ] {
            assert_eq!(of(q).as_deref(), Some(a).filter(|a| !a.is_empty()), "{q}");
        }
    }
    #[test]
    fn a_comma_where_it_belongs() {
        assert_eq!(convert("1,5 km in m", true, true), Some((1500.0, "m")));
        assert_eq!(convert("1,500 km in m", false, false), Some((1_500_000.0, "m")));
    }
    #[test]
    fn other_sentences_are_left_alone() {
        for q in ["10 km", "km in miles", "10 kg in km", "in", "in in", "5 in", "10 km in", "photos in c", "log in to f", "20 C 5 C in F", "2 3 km in m", "10 km in miles please", "1/0 km in m", ""] {
            assert_eq!(of(q), None, "{q}");
        }
    }
    #[test]
    fn no_name_is_used_twice() {
        let mut seen = std::collections::HashSet::new();
        for u in UNITS {
            assert!(u.3.iter().all(|n| seen.insert(n)), "{}", u.0);
            assert!(u.3.iter().all(|n| *n == n.to_lowercase()) && u.2 > 0.0, "{}", u.0);
        }
    }
}
