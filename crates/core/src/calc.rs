//! The calculator inside search: math, units, number bases and dates.
use crate::date::Date;

/// Solves a whole query the way the search panel shows it: math, conversions and dates.
pub fn solve(src: &str, today: Date, comma: bool) -> Option<String> {
    let s = prepare(src, comma);
    if s.trim().is_empty() {
        return None;
    }
    if let Some(a) = date_answer(&s, today) {
        return Some(a);
    }
    if let Some(a) = convert(&s) {
        return Some(a);
    }
    // A lone date is not subtraction: `2027-02-01` stays what it is.
    if s.len() == 10 && Date::parse(&s).is_some() {
        return None;
    }
    eval(&s, comma).map(show)
}

/// `comma`: the user writes decimals with one, so `1,500` is one and a half. Everybody else means fifteen hundred.
pub fn eval(src: &str, comma: bool) -> Option<f64> {
    let s = prepare(src, comma);
    let letters = s.to_ascii_lowercase();
    if !s.chars().any(|c| c.is_ascii_digit()) && !letters.contains("pi") && !letters.contains('e') {
        return None;
    }
    let whole: String = s.split_whitespace().collect();
    // A bare number is not a calculation.
    if whole.parse::<f64>().is_ok() || !spaced(&s) {
        return None;
    }
    eval_tokens(tokenize(&join_thousands(&s))?)
}

fn prepare(src: &str, comma: bool) -> String {
    let s = src.trim().trim_end_matches('=');
    let s = if comma { s.to_string() } else { ungroup(s) };
    s.replace(',', ".").replace('×', "*").replace('÷', "/").replace(" of ", "*").replace(" z ", "*")
}

/// `5,000` → `5000`. What is not grouped in thousands stays as it is: `1,5`, `0,500`.
fn ungroup(s: &str) -> String {
    let number = |c: char| c.is_ascii_digit() || matches!(c, ',' | '.');
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(number) {
        let (before, from) = rest.split_at(at);
        let (n, after) = from.split_at(from.find(|c| !number(c)).unwrap_or(from.len()));
        let whole = n.split('.').next().unwrap_or("");
        let groups: Vec<&str> = whole.split(',').collect();
        let grouped = match groups[..] {
            [first, ref more @ ..] => !more.is_empty() && (1..=3).contains(&first.len()) && !first.starts_with('0') && more.iter().all(|g| g.len() == 3),
            _ => false,
        };
        out += before;
        out += &if grouped { whole.replace(',', "") + &n[whole.len()..] } else { n.to_string() };
        rest = after;
    }
    out + rest
}

/// Between two digits a space can only part thousands: `10 000`, but not `2 3`.
fn spaced(s: &str) -> bool {
    let other = |c: char| !c.is_ascii_digit() && c != '.';
    let words: Vec<&str> = s.split_whitespace().collect();
    words.windows(2).all(|w| {
        let (a, b) = (w[0].rsplit(other).next().unwrap_or(""), w[1].split(other).next().unwrap_or(""));
        a.is_empty() || b.is_empty() || a.len() <= 3 && !a.contains('.') && b.split('.').next().is_some_and(|b| b.len() == 3)
    })
}

/// Removes spaces that merely part thousands: `10 000` → `10000`, while `sin 30°` keeps its space.
fn join_thousands(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < c.len() {
        if c[i].is_whitespace() {
            let prev_digit = out.as_bytes().last().is_some_and(|p| p.is_ascii_digit());
            let mut j = i;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            let next_digit = j < c.len() && c[j].is_ascii_digit();
            let thousands = prev_digit && next_digit;
            if !thousands {
                out.push(' ');
            }
            i = j;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Rounds away floating-point noise: 0.49999999999999994 becomes 0.5, 1.22e-16 becomes 0.
fn clean(v: f64) -> Option<f64> {
    if !v.is_finite() {
        return None;
    }
    if v == 0.0 || v.abs() < 1e-12 {
        return Some(0.0);
    }
    // Twelve significant digits are more than enough for a person, and tame binary noise.
    let rounded: f64 = format!("{v:.11e}").parse().ok()?;
    if rounded == 0.0 || rounded.abs() < 1e-12 {
        Some(0.0)
    } else {
        Some(rounded)
    }
}

pub fn show(v: f64) -> String {
    let v = clean(v).unwrap_or(v);
    if v == v.trunc() && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    // What rounds away to nothing has no sign either: `1-0.9-0.1` is a hair below zero.
    if s == "-0" || s.is_empty() { "0" } else { s }.to_string()
}

// ---------------------------------------------------------------------------
// Tokens and expression parser
// ---------------------------------------------------------------------------

const MAX_TOKENS: usize = 10_000;
const MAX_DEPTH: u32 = 64;
const MAX_INT: f64 = 9_007_199_254_740_992.0;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Bang,
    Percent,
    LParen,
    RParen,
    Shl,
    Shr,
    Amp,
    Pipe,
}

fn tokenize(s: &str) -> Option<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if out.len() >= MAX_TOKENS {
            return None;
        }
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || (ch == '.' && i + 1 < c.len() && c[i + 1].is_ascii_digit()) {
            let (v, next) = read_number(&c, i)?;
            out.push(Tok::Num(v));
            i = next;
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '°' {
            let start = i;
            if ch == '°' {
                i += 1;
                while i < c.len() && c[i].is_ascii_alphabetic() {
                    i += 1;
                }
            } else {
                while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
            }
            out.push(Tok::Ident(c[start..i].iter().collect()));
            continue;
        }
        let tok = match ch {
            '+' => Tok::Plus,
            '-' => Tok::Minus,
            '*' => Tok::Star,
            '/' => Tok::Slash,
            '^' => Tok::Caret,
            '!' => Tok::Bang,
            '%' => Tok::Percent,
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '&' => Tok::Amp,
            '|' => Tok::Pipe,
            '<' if i + 1 < c.len() && c[i + 1] == '<' => {
                i += 1;
                Tok::Shl
            }
            '>' if i + 1 < c.len() && c[i + 1] == '>' => {
                i += 1;
                Tok::Shr
            }
            _ => return None,
        };
        out.push(tok);
        i += 1;
    }
    Some(out)
}

fn read_number(c: &[char], start: usize) -> Option<(f64, usize)> {
    let mut i = start;
    if c[i] == '0' && i + 1 < c.len() {
        let radix: Option<u32> = match c[i + 1] {
            'x' | 'X' => Some(16),
            'b' | 'B' => Some(2),
            'o' | 'O' => Some(8),
            _ => None,
        };
        if let Some(radix) = radix {
            i += 2;
            let ds = i;
            while i < c.len() && c[i].is_digit(radix) {
                i += 1;
            }
            if i == ds || (i < c.len() && c[i].is_ascii_alphanumeric()) {
                return None;
            }
            let text: String = c[ds..i].iter().collect();
            let v = u64::from_str_radix(&text, radix).ok()? as f64;
            return Some((v, i));
        }
    }
    let ds = i;
    while i < c.len() && c[i].is_ascii_digit() {
        i += 1;
    }
    if i < c.len() && c[i] == '.' {
        i += 1;
        while i < c.len() && c[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i > ds && i < c.len() && (c[i] == 'e' || c[i] == 'E') {
        let save = i;
        let mut j = i + 1;
        if j < c.len() && (c[j] == '+' || c[j] == '-') {
            j += 1;
        }
        let es = j;
        while j < c.len() && c[j].is_ascii_digit() {
            j += 1;
        }
        if j > es {
            i = j;
        } else {
            i = save;
        }
    }
    let text: String = c[ds..i].iter().collect();
    let v: f64 = text.parse().ok()?;
    Some((v, i))
}

fn eval_tokens(t: Vec<Tok>) -> Option<f64> {
    let mut p = Parser { t, i: 0, depth: 0 };
    let v = p.parse_or()?;
    if p.i != p.t.len() {
        return None;
    }
    clean(v)
}

struct Parser {
    t: Vec<Tok>,
    i: usize,
    depth: u32,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn take(&mut self) -> Option<Tok> {
        let t = self.t.get(self.i).cloned();
        if t.is_some() {
            self.i += 1;
        }
        t
    }
    fn parse_or(&mut self) -> Option<f64> {
        let mut v = self.parse_and()?;
        while matches!(self.peek(), Some(Tok::Pipe)) {
            self.i += 1;
            v = bit_or(v, self.parse_and()?)?;
        }
        Some(v)
    }
    fn parse_and(&mut self) -> Option<f64> {
        let mut v = self.parse_shift()?;
        while matches!(self.peek(), Some(Tok::Amp)) {
            self.i += 1;
            v = bit_and(v, self.parse_shift()?)?;
        }
        Some(v)
    }
    fn parse_shift(&mut self) -> Option<f64> {
        let mut v = self.parse_sum()?;
        loop {
            let left = match self.peek() {
                Some(Tok::Shl) => true,
                Some(Tok::Shr) => false,
                _ => break,
            };
            self.i += 1;
            let r = self.parse_sum()?;
            v = if left { shift_left(v, r)? } else { shift_right(v, r)? };
        }
        Some(v)
    }
    fn parse_sum(&mut self) -> Option<f64> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let mut v = self.parse_product()?;
        loop {
            if matches!(self.peek(), Some(Tok::Plus)) {
                self.i += 1;
                v += self.parse_product()?;
            } else if matches!(self.peek(), Some(Tok::Minus)) {
                self.i += 1;
                v -= self.parse_product()?;
            } else {
                break;
            }
        }
        self.depth -= 1;
        Some(v)
    }
    fn parse_product(&mut self) -> Option<f64> {
        let mut v = self.parse_unary()?;
        loop {
            if matches!(self.peek(), Some(Tok::Star)) {
                self.i += 1;
                v *= self.parse_unary()?;
            } else if matches!(self.peek(), Some(Tok::Slash)) {
                self.i += 1;
                v /= self.parse_unary()?;
            } else if matches!(self.peek(), Some(Tok::LParen) | Some(Tok::Ident(_))) {
                // Implicit multiplication: `2(3)`, `2pi`.
                v *= self.parse_unary()?;
            } else {
                break;
            }
        }
        Some(v)
    }
    fn parse_unary(&mut self) -> Option<f64> {
        let mut neg = false;
        loop {
            match self.peek() {
                Some(Tok::Minus) => {
                    neg = !neg;
                    self.i += 1;
                }
                Some(Tok::Plus) => self.i += 1,
                _ => break,
            }
        }
        let v = self.parse_power()?;
        Some(if neg { -v } else { v })
    }
    fn parse_power(&mut self) -> Option<f64> {
        let base = self.parse_postfix()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.i += 1;
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                return None;
            }
            let exp = self.parse_unary()?;
            self.depth -= 1;
            Some(base.powf(exp))
        } else {
            Some(base)
        }
    }
    fn parse_postfix(&mut self) -> Option<f64> {
        let mut v = self.parse_atom()?;
        loop {
            let step = match self.peek() {
                Some(Tok::Bang) => 1,
                Some(Tok::Percent) => 2,
                Some(Tok::Ident(n)) if n.eq_ignore_ascii_case("deg") || n == "°" => 3,
                _ => 0,
            };
            if step == 0 {
                break;
            }
            self.i += 1;
            match step {
                1 => v = factorial(v)?,
                2 => v /= 100.0,
                _ => v = v * std::f64::consts::PI / 180.0,
            }
        }
        Some(v)
    }
    fn parse_atom(&mut self) -> Option<f64> {
        let tok = self.take()?;
        match tok {
            Tok::Num(v) => Some(v),
            Tok::LParen => {
                let v = self.parse_or()?;
                if matches!(self.peek(), Some(Tok::RParen)) {
                    self.i += 1;
                    Some(v)
                } else {
                    None
                }
            }
            Tok::Ident(raw) => {
                let name = raw.to_ascii_lowercase();
                if name == "pi" {
                    return Some(std::f64::consts::PI);
                }
                if name == "e" {
                    return Some(std::f64::consts::E);
                }
                if !is_func(&name) {
                    return None;
                }
                let arg = if matches!(self.peek(), Some(Tok::LParen)) {
                    self.i += 1;
                    let v = self.parse_or()?;
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        return None;
                    }
                    self.i += 1;
                    v
                } else {
                    self.parse_unary()?
                };
                apply_func(&name, arg)
            }
            _ => None,
        }
    }
}

fn is_func(name: &str) -> bool {
    matches!(name, "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sqrt" | "cbrt" | "log" | "ln" | "log2" | "abs" | "round" | "floor" | "ceil")
}

fn apply_func(name: &str, v: f64) -> Option<f64> {
    Some(match name {
        "sin" => v.sin(),
        "cos" => v.cos(),
        "tan" => v.tan(),
        "asin" => v.asin(),
        "acos" => v.acos(),
        "atan" => v.atan(),
        "sqrt" => v.sqrt(),
        "cbrt" => v.cbrt(),
        "log" => v.log10(),
        "ln" => v.ln(),
        "log2" => v.log2(),
        "abs" => v.abs(),
        "round" => v.round(),
        "floor" => v.floor(),
        "ceil" => v.ceil(),
        _ => return None,
    })
}

fn factorial(v: f64) -> Option<f64> {
    if !v.is_finite() || v < 0.0 || v.fract() != 0.0 || v > 170.0 {
        return None;
    }
    let n = v as u32;
    let mut r = 1.0;
    for k in 2..=n {
        r *= k as f64;
    }
    Some(r)
}

fn as_i64(v: f64) -> Option<i64> {
    if v.is_finite() && v.fract() == 0.0 && v.abs() <= MAX_INT {
        Some(v as i64)
    } else {
        None
    }
}

fn bit_and(a: f64, b: f64) -> Option<f64> {
    Some((as_i64(a)? & as_i64(b)?) as f64)
}

fn bit_or(a: f64, b: f64) -> Option<f64> {
    Some((as_i64(a)? | as_i64(b)?) as f64)
}

fn shift_left(a: f64, b: f64) -> Option<f64> {
    let a = as_i64(a)?;
    let n = as_i64(b)?;
    if !(0..64).contains(&n) {
        return None;
    }
    Some(a.wrapping_shl(n as u32) as f64)
}

fn shift_right(a: f64, b: f64) -> Option<f64> {
    let a = as_i64(a)?;
    let n = as_i64(b)?;
    if !(0..64).contains(&n) {
        return None;
    }
    Some(a.wrapping_shr(n as u32) as f64)
}

// ---------------------------------------------------------------------------
// Conversions: number bases and fixed units
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Storage,
    Time,
    Angle,
    TempC,
    TempF,
    Length,
}

#[derive(Clone, Copy, Debug)]
struct Unit {
    kind: Kind,
    factor: f64,
}

fn unit(name: &str) -> Option<Unit> {
    let n = name.to_ascii_lowercase();
    let (kind, factor) = match n.as_str() {
        "b" | "byte" | "bytes" => (Kind::Storage, 1.0),
        "kb" | "kilobyte" | "kilobytes" => (Kind::Storage, 1e3),
        "mb" | "megabyte" | "megabytes" => (Kind::Storage, 1e6),
        "gb" | "gigabyte" | "gigabytes" => (Kind::Storage, 1e9),
        "tb" | "terabyte" | "terabytes" => (Kind::Storage, 1e12),
        "kib" => (Kind::Storage, 1024.0),
        "mib" => (Kind::Storage, 1024.0 * 1024.0),
        "gib" => (Kind::Storage, 1024.0_f64.powi(3)),
        "tib" => (Kind::Storage, 1024.0_f64.powi(4)),
        "ms" | "millisecond" | "milliseconds" => (Kind::Time, 0.001),
        "s" | "sec" | "secs" | "second" | "seconds" => (Kind::Time, 1.0),
        "min" | "mins" | "minute" | "minutes" => (Kind::Time, 60.0),
        "h" | "hr" | "hrs" | "hour" | "hours" => (Kind::Time, 3600.0),
        "d" | "day" | "days" => (Kind::Time, 86_400.0),
        "rad" | "rads" | "radian" | "radians" => (Kind::Angle, 1.0),
        "deg" | "degs" | "degree" | "degrees" | "°" => (Kind::Angle, std::f64::consts::PI / 180.0),
        "c" | "°c" | "celsius" => (Kind::TempC, 1.0),
        "f" | "°f" | "fahrenheit" => (Kind::TempF, 1.0),
        "mm" | "millimeter" | "millimeters" => (Kind::Length, 0.001),
        "cm" | "centimeter" | "centimeters" => (Kind::Length, 0.01),
        "m" | "meter" | "meters" | "metre" | "metres" => (Kind::Length, 1.0),
        "km" | "kilometer" | "kilometers" => (Kind::Length, 1000.0),
        "inch" | "in" | "inches" => (Kind::Length, 0.0254),
        _ => return None,
    };
    Some(Unit { kind, factor })
}

fn convert_units(v: f64, from: Unit, to: Unit) -> Option<f64> {
    if from.kind == to.kind {
        return Some(v * from.factor / to.factor);
    }
    match (from.kind, to.kind) {
        (Kind::TempC, Kind::TempF) => Some(v * 9.0 / 5.0 + 32.0),
        (Kind::TempF, Kind::TempC) => Some((v - 32.0) * 5.0 / 9.0),
        _ => None,
    }
}

fn base_target(name: &str) -> Option<&'static str> {
    match name {
        "hex" | "hexadecimal" => Some("hex"),
        "dec" | "decimal" => Some("dec"),
        "bin" | "binary" => Some("bin"),
        "oct" | "octal" => Some("oct"),
        _ => None,
    }
}

fn format_base(n: i64, base: &str) -> String {
    let abs = n.unsigned_abs();
    let body = match base {
        "hex" => format!("0x{abs:X}"),
        "bin" => format!("0b{abs:b}"),
        "oct" => format!("0o{abs:o}"),
        _ => return format!("{n}"),
    };
    if n < 0 {
        format!("-{body}")
    } else {
        body
    }
}

fn convert(src: &str) -> Option<String> {
    let toks = tokenize(&join_thousands(src))?;
    let mut cuts = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if matches!(t, Tok::Ident(n) if n.eq_ignore_ascii_case("in") || n.eq_ignore_ascii_case("to")) {
            cuts.push(i);
        }
    }
    for &k in cuts.iter().rev() {
        if k == 0 || k + 2 != toks.len() {
            continue;
        }
        let Tok::Ident(target_raw) = &toks[k + 1] else { continue };
        let target_key = target_raw.to_ascii_lowercase();
        if let Some(base) = base_target(&target_key) {
            let Some(v) = eval_tokens(toks[..k].to_vec()) else { continue };
            let Some(n) = as_i64(v) else { continue };
            return Some(format_base(n, base));
        }
        let Some(target) = unit(&target_key) else { continue };
        if k < 2 {
            continue;
        }
        let Tok::Ident(source_raw) = &toks[k - 1] else { continue };
        let Some(source) = unit(&source_raw.to_ascii_lowercase()) else { continue };
        let Some(v) = eval_tokens(toks[..k - 1].to_vec()) else { continue };
        let Some(out) = convert_units(v, source, target) else { continue };
        let Some(out) = clean(out) else { continue };
        return Some(format!("{} {}", show(out), target_raw));
    }
    None
}

// ---------------------------------------------------------------------------
// Dates: `today + 2 weeks`, `2027-02-01 - today`
// ---------------------------------------------------------------------------

fn date_answer(s: &str, today: Date) -> Option<String> {
    date_shift(s, today).or_else(|| date_diff(s, today))
}

fn date_shift(s: &str, today: Date) -> Option<String> {
    let t = s.trim();
    let head = t.get(..5)?;
    if !head.eq_ignore_ascii_case("today") {
        return None;
    }
    let rest = t[5..].trim();
    if rest.is_empty() {
        return Some(today.key());
    }
    let sign = rest.chars().next()?;
    if sign != '+' && sign != '-' {
        return None;
    }
    let rem = rest[1..].trim_start();
    let digits = rem.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let n: i64 = rem[..digits].parse().ok()?;
    if n > 3_650_000 {
        return None;
    }
    let days = match rem[digits..].trim().to_ascii_lowercase().as_str() {
        "d" | "day" | "days" => n,
        "w" | "week" | "weeks" => n * 7,
        _ => return None,
    };
    Some(today.add(if sign == '-' { -days } else { days }).key())
}

fn date_operand(s: &str, today: Date) -> Option<(i64, &str)> {
    let t = s.trim_start();
    if t.get(..5).is_some_and(|h| h.eq_ignore_ascii_case("today")) {
        let rest = &t[5..];
        if rest.is_empty() || !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            return Some((today.days(), rest));
        }
        return None;
    }
    if t.len() < 10 || !t.is_char_boundary(10) {
        return None;
    }
    let d = Date::parse(&t[..10])?;
    let rest = &t[10..];
    if rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some((d.days(), rest))
}

fn date_diff(s: &str, today: Date) -> Option<String> {
    let (a, rest) = date_operand(s, today)?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('-')?.trim();
    if rest.is_empty() {
        return None;
    }
    let (b, tail) = date_operand(rest, today)?;
    if !tail.trim().is_empty() {
        return None;
    }
    Some(format!("{} days", a - b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> Date {
        Date::new(2026, 12, 26)
    }
    fn answer(s: &str) -> Option<String> {
        solve(s, today(), false)
    }
    fn ok(s: &str, v: &str) {
        assert_eq!(answer(s).as_deref(), Some(v), "{s}");
    }
    fn math(s: &str, v: &str) {
        assert_eq!(eval(s, false).map(show).as_deref(), Some(v), "{s}");
    }

    #[test]
    fn works() {
        let ok = |s: &str, v: &str| assert_eq!(eval(s, false).map(show).as_deref(), Some(v), "{s}");
        ok("2*(3+4)", "14");
        ok("2+3*4-1", "13");
        ok("-2^2", "-4");
        ok("15% of 80", "12");
        ok("1,5 * 2", "3");
        ok("0.1+0.2", "0.3");
        ok("sqrt(2)*10", "14.1421356237");
        ok("2(3)", "6");
        for bad in ["42", "disc", "3+", "1/0", "c++", "2026-", "x64"] {
            assert_eq!(eval(bad, false), None, "{bad}");
        }
        assert_eq!(eval(&"(".repeat(100_000), false), None);
        assert_eq!(eval(&"2^".repeat(100_000), false), None);
        ok("2^3^2", "512");
        ok("1-0.9-0.1", "0");
        ok("-sin(pi)", "0");
        ok("10 000 * 2", "20000");
        ok("1 000 000.5+1", "1000001.5");
        ok(" 2 * ( 3 + 4 ) ", "14");
        for bad in ["7 11", "2026 12", "10 000", "2 3*4", "4*2 3", "1.5 000+1", "1000 000+1"] {
            assert_eq!(eval(bad, false), None, "{bad}");
        }
    }

    #[test]
    fn commas() {
        for (s, point, comma) in [
            ("5,000+500", "5500", "505"),
            ("1,234.56*2", "2469.12", ""),
            ("1,000,000+1", "1000001", ""),
            ("1,00,000+1", "", ""),
            ("(2,000+1)*1,000", "2001000", "3"),
            ("1,5 * 2", "3", "3"),
            ("0,500*2", "1", "1"),
            ("1,5000*2", "3", "3"),
            ("1.234,500*2", "", ""),
            (",500*2", "1", "1"),
        ] {
            assert_eq!(eval(s, false).map(show).unwrap_or_default(), point, "{s}");
            assert_eq!(eval(s, true).map(show).unwrap_or_default(), comma, "{s} where decimals have a comma");
        }
        assert_eq!(solve("1,5+1", today(), true).as_deref(), Some("2.5"));
        assert_eq!(solve("1,500+1", today(), false).as_deref(), Some("1501"));
        assert_eq!(solve("1,25 GB in MB", today(), true).as_deref(), Some("1250 MB"));
        assert_eq!(solve("1,250 GB in MB", today(), false).as_deref(), Some("1250000 MB"));
    }

    #[test]
    fn precision_cleaning() {
        assert_eq!(show(0.49999999999999994), "0.5");
        assert_eq!(show(1.22e-16), "0");
        assert_eq!(show(-1.22e-16), "0");
        assert_eq!(show(0.1 + 0.2), "0.3");
        math("sin(30°)", "0.5");
        math("sin(pi)", "0");
        assert_eq!(eval("0/0", false), None);
        assert_eq!(eval("-1/0", false), None);
    }

    #[test]
    fn scientific_functions_and_angles() {
        math("sin 30°", "0.5");
        math("sin(30°)+1", "1.5");
        math("cos(60deg)", "0.5");
        math("cos(60 deg)", "0.5");
        math("tan(45deg)", "1");
        math("sin(pi/2)", "1");
        math("cos(pi)", "-1");
        math("asin(1)", "1.5707963268");
        math("acos(1)", "0");
        math("atan(1)", "0.7853981634");
        math("sqrt(16)", "4");
        math("cbrt(27)", "3");
        math("log(1000)", "3");
        math("ln(e)", "1");
        math("log2(8)", "3");
        math("abs(-5)", "5");
        math("round(2.5)", "3");
        math("floor(-1.2)", "-2");
        math("ceil(1.2)", "2");
        math("sin 30deg", "0.5");
        math(" sin(30°) ", "0.5");
        math("pi", "3.1415926536");
        math("2pi", "6.2831853072");
    }

    #[test]
    fn powers_and_factorials() {
        math("5!", "120");
        math("0!", "1");
        math("3!^2", "36");
        math("2^3!", "64");
        math("(2+3)!", "120");
        math("2^-3", "0.125");
        math("-2^-3^2", "-0.001953125");
        assert_eq!(eval("(-1)!", false), None);
        assert_eq!(eval("1.5!", false), None);
        assert_eq!(eval("171!", false), None);
        assert_eq!(eval("(-2)!_", false), None);
    }

    #[test]
    fn number_bases_and_bitwise() {
        ok("0xff", "255");
        ok("0xFF", "255");
        ok("0b1010", "10");
        ok("0o17", "15");
        math("0xff + 1", "256");
        math("0b1010 + 0b0101", "15");
        math("0xA + 0b101", "15");
        math("0b1010 & 0b1100", "8");
        math("0b1010 | 0b0101", "15");
        math("1 << 4", "16");
        math("32 >> 2", "8");
        math("1 + 2 << 1", "6");
        math("1 | 2 & 4", "1");
        assert_eq!(eval("1.5 & 1", false), None);
        assert_eq!(eval("1 << 64", false), None);
        assert_eq!(eval("1 << -1", false), None);
        assert_eq!(eval("0b102", false), None);
    }

    #[test]
    fn base_conversions() {
        ok("255 in hex", "0xFF");
        ok("0xff to dec", "255");
        ok("0b1010 in dec", "10");
        ok("42 to bin", "0b101010");
        ok("255 to oct", "0o377");
        ok("0b1111 in hex", "0xF");
        ok("(0xff & 0x0f) in hex", "0xF");
        ok("-255 in hex", "-0xFF");
        ok("42 to decimal", "42");
        assert_eq!(answer("255.5 in hex"), None);
        assert_eq!(answer("(1/0) in hex"), None);
    }

    #[test]
    fn storage_units() {
        ok("500 GiB in GB", "536.870912 GB");
        ok("16 GB to MB", "16000 MB");
        ok("1 KiB in B", "1024 B");
        ok("1024 B in KiB", "1 KiB");
        ok("1 MiB in KiB", "1024 KiB");
        ok("1 TiB in GiB", "1024 GiB");
        ok("500 KiB to MB", "0.512 MB");
        assert_eq!(answer("5 GB in min"), None);
    }

    #[test]
    fn time_angle_temperature_and_length() {
        ok("185 min in hours", "3.0833333333 hours");
        ok("2 h in min", "120 min");
        ok("1 day in hours", "24 hours");
        ok("2000 ms in s", "2 s");
        ok("180 deg in rad", "3.1415926536 rad");
        ok("1 rad in deg", "57.2957795131 deg");
        ok("72 F in C", "22.2222222222 C");
        ok("0 C in F", "32 F");
        ok("212 F in C", "100 C");
        ok("-40 C in F", "-40 F");
        ok("15.6 inch in cm", "39.624 cm");
        ok("15.6 in in cm", "39.624 cm");
        ok("12 in to cm", "30.48 cm");
        ok("10 cm in mm", "100 mm");
        ok("1 m in cm", "100 cm");
        ok("(1+1) GB to MB", "2000 MB");
    }

    #[test]
    fn dates() {
        ok("today", "2026-12-26");
        ok("today + 1 day", "2026-12-27");
        ok("today + 2 weeks", "2027-01-09");
        ok("today - 10 days", "2026-12-16");
        ok("Today + 1 day", "2026-12-27");
        ok("today+2days", "2026-12-28");
        ok("2027-02-01 - today", "37 days");
        ok("today - 2027-02-01", "-37 days");
        ok("2028-03-01 - 2028-02-28", "2 days");
        ok("today - today", "0 days");
        assert_eq!(answer("today + 2 months"), None);
        assert_eq!(answer("today + days"), None);
        assert_eq!(answer("2026-02-30 - today"), None);
        assert_eq!(answer("today - 2026-02-30"), None);
        assert_eq!(answer("todayish"), None);
        assert_eq!(answer("2027-02-01"), None);
    }

    #[test]
    fn leaves_other_queries_alone() {
        for s in ["", "  ", "42", "disc", "hello world", "5 kg in lb", "0xff in banana", "15.6 in", "timer 10"] {
            assert_eq!(answer(s), None, "{s}");
        }
        assert_eq!(solve(&"9".repeat(20_000), today(), false), None);
    }
}
