//! What Windows writes down about its night light. There is no public interface for it, so what is not fully understood
//! is left alone: a record with anything unknown in it gives `None`, and is never written.
//!
//! A record is Bond's Compact Binary: fields in the order of their numbers, each with its type in front.
use std::ops::Range;

const HEAD: &[u8] = &[0x43, 0x42, 1, 0, 0x0a, 2, 1, 0, 0x2a, 6];
const MIDDLE: &[u8] = &[0x2a, 0x2b, 0x0e];
const BODY: &[u8] = &[0x43, 0x42, 1, 0];
/// The colour at no strength and at full strength, in kelvin.
const WEAKEST: f32 = 6500.0;
const STRONGEST: f32 = 1200.0;
/// What Windows takes while nothing else has been chosen.
const USUAL: f32 = 4000.0;

fn number(d: &[u8], at: &mut usize) -> Option<u64> {
    let mut n = 0;
    for i in 0..10 {
        let b = *d.get(*at)?;
        *at += 1;
        n |= ((b & 127) as u64) << (7 * i);
        if b < 128 {
            return Some(n);
        }
    }
    None
}
fn put(out: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

/// The number of a field, where all of it is, and where its value begins.
type Part = (u8, Range<usize>, usize);

/// The fields from here to the end of the structure.
fn fields(d: &[u8], at: &mut usize, inside: bool) -> Option<Vec<Part>> {
    let mut out = vec![];
    loop {
        let start = *at;
        let b = *d.get(*at)?;
        *at += 1;
        if b == 0 {
            return Some(out);
        }
        let id = match b >> 5 {
            6 => {
                *at += 1;
                *d.get(*at - 1)?
            }
            7 => return None,
            n => n,
        };
        let value = *at;
        match b & 31 {
            // Yes or no, and small numbers.
            2 | 3 | 14 => *at += 1,
            4..=6 | 15..=17 => drop(number(d, at)?),
            // A time of day.
            10 if !inside => drop(fields(d, at, true)?),
            _ => return None,
        }
        out.push((id, start..*at, value));
    }
}

/// When it was written, what is in it, and its fields.
fn open(d: &[u8]) -> Option<(u64, &[u8], Vec<Part>)> {
    let mut at = 0;
    let rest = d.strip_prefix(HEAD)?;
    let written = number(rest, &mut at)?;
    let (&size, body) = rest[at..].strip_prefix(MIDDLE)?.strip_suffix(&[0; 3])?.split_first()?;
    let mut at = BODY.len();
    let parts = (body.len() == size as usize && size < 128 && body.starts_with(BODY)).then(|| fields(body, &mut at, false))??;
    (at == body.len()).then_some((written, body, parts))
}
/// Windows only looks at a record that is newer than the one before. `now` is in seconds since 1970.
fn close(before: u64, now: u64, body: &[u8]) -> Option<Vec<u8>> {
    let mut out = HEAD.to_vec();
    put(&mut out, now.max(before + 1));
    out.extend(MIDDLE);
    out.push(u8::try_from(body.len()).ok().filter(|n| *n < 128)?);
    out.extend(body);
    out.extend([0; 3]);
    Some(out)
}

pub fn on(state: &[u8]) -> Option<bool> {
    let (_, _, parts) = open(state)?;
    // Whether it is on, whether somebody did that by hand, and when.
    parts.iter().all(|p| matches!(p.0, 0 | 10 | 20)).then(|| parts.iter().any(|p| p.0 == 0))
}
/// The record that switches it, as if done by hand.
pub fn switched(state: &[u8], to: bool, now: u64) -> Option<Vec<u8>> {
    on(state)?;
    let mut body = BODY.to_vec();
    if to {
        body.extend([0x10, 0]);
    }
    body.extend([0xd0, 10, 2, 0xc6, 20]);
    // In steps of 100 nanoseconds since 1601.
    put(&mut body, (now + 11_644_473_600) * 10_000_000);
    body.push(0);
    close(open(state)?.0, now, &body)
}

fn kelvin(body: &[u8], parts: &[Part]) -> Option<f32> {
    let Some(p) = parts.iter().find(|p| p.0 == 40) else { return Some(USUAL) };
    // Numbers with a sign are kept doubled.
    let n = (body[p.1.start] == 0xcf).then(|| number(body, &mut { p.2 }))??;
    (n % 2 == 0 && (STRONGEST as u64..=WEAKEST as u64).contains(&(n / 2))).then_some((n / 2) as f32)
}
/// From 0 to 1.
pub fn strength(settings: &[u8]) -> Option<f32> {
    let (_, body, parts) = open(settings)?;
    Some((WEAKEST - kelvin(body, &parts)?) / (WEAKEST - STRONGEST))
}
/// The record with another strength. The schedule in it stays as it is. A `preview` shows the colour at once, also while
/// night light is off; Windows does the same as long as its slider is held.
pub fn with_strength(settings: &[u8], to: f32, preview: bool, now: u64) -> Option<Vec<u8>> {
    let (written, old, parts) = open(settings)?;
    kelvin(old, &parts)?;
    // Windows' own slider has a hundred steps.
    let to = (to.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    let mut strength = vec![0xcf, 40];
    put(&mut strength, (WEAKEST + (STRONGEST - WEAKEST) * to).round() as u64 * 2);
    let mut all: Vec<(u8, &[u8])> = parts.iter().filter(|p| !matches!(p.0, 40 | 70)).map(|p| (p.0, &old[p.1.clone()])).collect();
    all.push((40, &strength));
    if preview {
        all.push((70, &[0xc2, 70, 1]));
    }
    all.sort_by_key(|p| p.0);
    let mut body = BODY.to_vec();
    all.iter().for_each(|p| body.extend(p.1));
    body.push(0);
    close(written, now, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Both written by Windows 11 25H2.
    const OFF: &[u8] = b"\x43\x42\x01\x00\x0a\x02\x01\x00\x2a\x06\x83\xbd\xbc\xd9\x06\x2a\x2b\x0e\x13\x43\x42\x01\x00\xd0\x0a\x02\xc6\x14\xdc\xaa\xe3\xb4\xc2\x9b\xe5\xee\x01\x00\x00\x00\x00";
    const SETTINGS: &[u8] =
        b"\x43\x42\x01\x00\x0a\x02\x01\x00\x2a\x06\xe0\xd9\xbb\xd9\x06\x2a\x2b\x0e\x19\x43\x42\x01\x00\xca\x14\x0e\x15\x00\xca\x1e\x0e\x07\x00\xcf\x28\x8c\x46\xca\x32\x00\xca\x3c\x00\x00\x00\x00\x00";
    const WRITTEN: u64 = 1_798_250_115;

    #[test]
    fn it_can_be_switched() {
        assert_eq!(on(OFF), Some(false));
        let lit = switched(OFF, true, WRITTEN + 60).unwrap();
        assert_eq!(on(&lit), Some(true));
        assert_eq!(open(&lit).unwrap().0, WRITTEN + 60);
        // Twice in the same second, and the second time still counts as newer.
        let off = switched(&lit, false, WRITTEN + 60).unwrap();
        assert_eq!(on(&off), Some(false));
        assert_eq!(open(&off).unwrap().0, WRITTEN + 61);
        // The same as Windows writes, but for the parts of a second.
        let again = switched(OFF, false, WRITTEN).unwrap();
        assert_eq!((again.len(), &again[18..28]), (OFF.len(), &OFF[18..28]));
        assert_eq!(&again[32..], &OFF[32..]);
    }

    #[test]
    fn a_schedule_switches_without_a_hand() {
        let mut d = OFF.to_vec();
        d.drain(23..26);
        d[18] -= 3;
        assert_eq!(on(&d), Some(false));
        assert_eq!(on(&switched(&d, true, 0).unwrap()), Some(true));
    }

    #[test]
    fn only_the_strength_changes() {
        assert_eq!(strength(SETTINGS), Some(0.38));
        let same = with_strength(SETTINGS, 0.38, false, 0).unwrap();
        assert_eq!(same[15..], SETTINGS[15..]);
        for n in 0..=100 {
            let v = n as f32 / 100.0;
            let d = with_strength(SETTINGS, v, n % 2 == 0, 0).unwrap();
            assert!((strength(&d).unwrap() - v).abs() < 0.0002, "{n}");
            assert_eq!(with_strength(&d, 0.38, false, 0).unwrap()[15..], SETTINGS[15..]);
        }
    }

    #[test]
    fn a_strength_that_was_never_chosen() {
        let mut d = SETTINGS.to_vec();
        d.drain(33..37);
        d[18] -= 4;
        assert_eq!(strength(&d).map(|v| (v * 100.0).round()), Some(47.0));
        // It takes its place in the order of the fields.
        assert_eq!(with_strength(&d, 0.38, false, 0).unwrap()[15..], SETTINGS[15..]);
    }

    #[test]
    fn what_is_not_understood_is_not_touched() {
        for whole in [OFF, SETTINGS] {
            for n in 0..whole.len() {
                let (cut, mut wrong) = (&whole[..n], whole.to_vec());
                assert!(on(cut).is_none() && strength(cut).is_none());
                // No value may make it panic.
                for b in 0..=255 {
                    wrong[n] = b;
                    let _ = (switched(&wrong, true, 0), with_strength(&wrong, 0.5, true, 0));
                }
            }
        }
        assert_eq!(on(SETTINGS), None);
        // A field of a type that has no business here.
        let mut d = SETTINGS.to_vec();
        d[33] = 0xc9;
        assert_eq!(with_strength(&d, 0.5, false, 0), None);
    }
}
