//! Network rates, independent of the operating system.
use crate::config::NetworkUnits;

/// A counter belongs to one interface; never subtract counters of different interfaces.
pub fn rate(previous: (&str, u64, u64), current: (&str, u64, u64), seconds: f64) -> (f64, f64) {
    if previous.0 != current.0 || current.1 < previous.1 || current.2 < previous.2 || !seconds.is_finite() || seconds <= 0.0 {
        return (0.0, 0.0);
    }
    ((current.1 - previous.1) as f64 / seconds, (current.2 - previous.2) as f64 / seconds)
}

/// Fixed scales make values comparable across samples; automatic modes retain the
/// original adaptive display. Every unit is a rate per second.
pub fn fixed_unit(units: NetworkUnits) -> Option<(f64, &'static str)> {
    Some(match units {
        NetworkUnits::Bytes | NetworkUnits::Bits => return None,
        NetworkUnits::Kbit => (1000.0 / 8.0, "kbit/s"),
        NetworkUnits::Kibit => (1024.0 / 8.0, "Kibit/s"),
        NetworkUnits::Kb => (1000.0, "kB/s"),
        NetworkUnits::Kib => (1024.0, "KiB/s"),
        NetworkUnits::Mbit => (1_000_000.0 / 8.0, "Mbit/s"),
        NetworkUnits::Mibit => (1_048_576.0 / 8.0, "Mibit/s"),
        NetworkUnits::Mb => (1_000_000.0, "MB/s"),
        NetworkUnits::Mib => (1_048_576.0, "MiB/s"),
    })
}

pub fn speed(bytes_per_second: f64, units: NetworkUnits) -> String {
    let v = if bytes_per_second.is_finite() { bytes_per_second.max(0.0) } else { 0.0 };
    if let Some((divisor, label)) = fixed_unit(units) {
        let value = v / divisor;
        return if value < 1.0 {
            format!("{value:.2} {label}")
        } else if value < 100.0 {
            format!("{value:.1} {label}")
        } else {
            format!("{value:.0} {label}")
        };
    }
    let (mut value, base, names): (f64, f64, &[&str]) = match units {
        NetworkUnits::Bytes => (v, 1024.0, &["B/s", "KiB/s", "MiB/s", "GiB/s", "TiB/s"]),
        NetworkUnits::Bits => (v * 8.0, 1000.0, &["bit/s", "kbit/s", "Mbit/s", "Gbit/s", "Tbit/s"]),
        _ => unreachable!("fixed units handled above"),
    };
    let mut i = 0;
    while value >= base && i + 1 < names.len() {
        value /= base;
        i += 1;
    }
    if i == 0 || value >= 100.0 {
        format!("{value:.0} {}", names[i])
    } else {
        format!("{value:.1} {}", names[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rates_and_resets() {
        assert_eq!(rate(("a", 100, 200), ("a", 2100, 600), 2.0), (1000.0, 200.0));
        assert_eq!(rate(("a", 100, 200), ("b", 2100, 600), 2.0), (0.0, 0.0));
        assert_eq!(rate(("a", 100, 200), ("a", 10, 600), 2.0), (0.0, 0.0));
        assert_eq!(rate(("a", 100, 200), ("a", 2100, 600), 0.0), (0.0, 0.0));
    }
    #[test]
    fn units_are_correct() {
        assert_eq!(speed(0.0, NetworkUnits::Bytes), "0 B/s");
        assert_eq!(speed(1024.0, NetworkUnits::Bytes), "1.0 KiB/s");
        assert_eq!(speed(1048576.0, NetworkUnits::Bytes), "1.0 MiB/s");
        assert_eq!(speed(125000.0, NetworkUnits::Bits), "1.0 Mbit/s");
        assert_eq!(speed(f64::NAN, NetworkUnits::Bits), "0 bit/s");
        for (u, divisor, label) in [
            (NetworkUnits::Kbit, 125.0, "kbit/s"),
            (NetworkUnits::Kibit, 128.0, "Kibit/s"),
            (NetworkUnits::Kb, 1000.0, "kB/s"),
            (NetworkUnits::Kib, 1024.0, "KiB/s"),
            (NetworkUnits::Mbit, 125_000.0, "Mbit/s"),
            (NetworkUnits::Mibit, 131_072.0, "Mibit/s"),
            (NetworkUnits::Mb, 1_000_000.0, "MB/s"),
            (NetworkUnits::Mib, 1_048_576.0, "MiB/s"),
        ] {
            assert_eq!(speed(divisor, u), format!("1.0 {label}"));
            assert_eq!(speed(divisor / 2.0, u), format!("0.50 {label}"));
            assert_eq!(speed(0.0, u), format!("0.00 {label}"));
        }
        assert_eq!(speed(1_048_576.0, NetworkUnits::Mbit), "8.4 Mbit/s");
    }
}
