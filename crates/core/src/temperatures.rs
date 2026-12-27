//! Read Celsius temperatures from the documented shared memory layouts of HWiNFO and Core Temp.
//! A missing or stale sensor is different from a reading of zero.

pub fn celsius(v: f64) -> Option<i16> {
    (1.0..=125.0).contains(&v).then(|| v.round() as i16)
}

fn word(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

fn section(header: &[u8], offset: usize, min: usize) -> Option<(usize, usize, usize)> {
    let start = word(header, offset)?;
    let size = word(header, offset + 4)?;
    let count = word(header, offset + 8)?;
    if start < 44 || !(min..=4096).contains(&size) || !(1..=8192).contains(&count) {
        return None;
    }
    let end = start.checked_add(size.checked_mul(count)?)?;
    (end <= 4 * 1024 * 1024).then_some((start, end, size))
}

/// Read just the header first. Never map more than the last reading.
pub fn hwinfo_size(header: &[u8]) -> Option<usize> {
    if header.get(..4)? != b"HWiS" || word(header, 4)? != 2 {
        return None;
    }
    Some(section(header, 32, 316)?.1)
}

pub fn hwinfo_cpu(data: &[u8], now: i64) -> Option<i16> {
    if data.get(..4)? != b"HWiS" || word(data, 4)? != 2 {
        return None;
    }
    let stamp = i64::from_le_bytes(data.get(12..20)?.try_into().ok()?);
    if now.abs_diff(stamp) > 15 {
        return None;
    }
    let (sensor, stop, stride) = section(data, 20, 264)?;
    let (start, end, size) = section(data, 32, 316)?;
    if stop > start {
        return None;
    }
    let mut best = None;
    for row in data.get(start..end)?.chunks_exact(size) {
        if word(row, 0)? != 1 {
            continue;
        } // Temperature, not a clock or load.
        let index = word(row, 4)?;
        if index >= (stop - sensor) / stride {
            continue;
        }
        let device = sensor + index * stride + 8;
        if !data[device..device + 3].eq_ignore_ascii_case(b"CPU") {
            continue;
        }
        let priority = match row[12..140].split(|&b| b == 0).next()? {
            b"CPU (Tctl/Tdie)" | b"CPU Package" | b"CPU (Tdie)" => 2,
            b"CPU Die (average)" | b"Core Max" => 1,
            _ => continue,
        };
        let value = f64::from_le_bytes(row[284..292].try_into().ok()?);
        let value = match row[268..284].split(|&b| b == 0).next()?.last() {
            Some(b'C') => value,
            Some(b'F') => (value - 32.0) / 1.8,
            _ => continue,
        };
        if let Some(t) = celsius(value) {
            best = best.max(Some((priority, t)));
        }
    }
    best.map(|(_, temp)| temp)
}

pub fn core_temp_cpu(data: &[u8]) -> Option<i16> {
    let total = word(data, 1536)?.checked_mul(word(data, 1540)?)?;
    if !(1..=256).contains(&total) || *data.get(2685)? != 0 {
        return None;
    } // A delta to TjMax is not a temperature.
    let fahrenheit = match data[2684] {
        0 => false,
        1 => true,
        _ => return None,
    };
    data[1544..1544 + 4 * total]
        .as_chunks::<4>()
        .0
        .iter()
        .filter_map(|r| {
            let v = f64::from(f32::from_le_bytes(*r));
            celsius(if fahrenheit { (v - 32.0) / 1.8 } else { v })
        })
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_unrealistic_and_invalid_values() {
        for v in [0.0, -1.0, 255.0, f64::NAN, f64::INFINITY] {
            assert_eq!(celsius(v), None);
        }
        assert_eq!(celsius(34.98), Some(35));
    }

    fn write(b: &mut [u8], at: usize, n: u32) {
        b[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }

    fn hwinfo_sample() -> Vec<u8> {
        let mut b = vec![0; 48 + 392 + 460];
        b[..4].copy_from_slice(b"HWiS");
        write(&mut b, 4, 2);
        b[12..20].copy_from_slice(&500_i64.to_le_bytes());
        for (at, n) in [(20, 48), (24, 392), (28, 1), (32, 440), (36, 460), (40, 1), (440, 1)] {
            write(&mut b, at, n);
        }
        b[56..59].copy_from_slice(b"CPU");
        let name = b"CPU (Tctl/Tdie)";
        b[452..452 + name.len()].copy_from_slice(name);
        b[708..710].copy_from_slice(b"\xb0C");
        b[724..732].copy_from_slice(&61.625_f64.to_le_bytes());
        b
    }

    #[test]
    fn ryzen_package_rejects_stale_truncated_and_non_cpu_data() {
        let mut b = hwinfo_sample();
        assert_eq!(hwinfo_size(&b[..44]), Some(b.len()));
        assert_eq!(hwinfo_cpu(&b, 502), Some(62));
        assert_eq!(hwinfo_cpu(&b, 518), None);
        for n in 0..b.len() {
            assert_eq!(hwinfo_cpu(&b[..n], 501), None);
        }
        b[56] = b'G';
        assert_eq!(hwinfo_cpu(&b, 501), None);
        b[56] = b'C';
        b[709] = b'F';
        b[724..732].copy_from_slice(&140_f64.to_le_bytes());
        assert_eq!(hwinfo_cpu(&b, 501), Some(60));
        write(&mut b, 40, u32::MAX);
        assert_eq!(hwinfo_cpu(&b, 501), None);
        write(&mut b, 40, 1);
        b[..4].copy_from_slice(b"DEAD");
        assert_eq!(hwinfo_cpu(&b, 501), None);
    }

    #[test]
    fn core_temp_uses_the_hottest_valid_core_and_ignores_delta_mode() {
        let mut b = vec![0; 2686];
        write(&mut b, 1536, 2);
        write(&mut b, 1540, 1);
        b[1544..1548].copy_from_slice(&49_f32.to_le_bytes());
        b[1548..1552].copy_from_slice(&64_f32.to_le_bytes());
        assert_eq!(core_temp_cpu(&b), Some(64));
        b[2685] = 1;
        assert_eq!(core_temp_cpu(&b), None);
        b[2685] = 0;
        write(&mut b, 1536, 257);
        assert_eq!(core_temp_cpu(&b), None);
    }
}
