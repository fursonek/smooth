//! Network rates, independent of the operating system.
use crate::config::NetworkUnits;

/// A counter belongs to one interface; never subtract counters of different interfaces.
pub fn rate(previous: (&str, u64, u64), current: (&str, u64, u64), seconds: f64) -> (f64, f64) {
    if previous.0 != current.0 || current.1 < previous.1 || current.2 < previous.2 || !seconds.is_finite() || seconds <= 0.0 {
        return (0.0, 0.0);
    }
    ((current.1 - previous.1) as f64 / seconds, (current.2 - previous.2) as f64 / seconds)
}

pub fn speed(bytes_per_second: f64, units: NetworkUnits) -> String {
    let v = if bytes_per_second.is_finite() { bytes_per_second.max(0.0) } else { 0.0 };
    let (mut value, base, names): (f64, f64, &[&str]) = match units {
        NetworkUnits::Bytes => (v, 1024.0, &["B/s", "KiB/s", "MiB/s", "GiB/s", "TiB/s"]),
        NetworkUnits::Bits => (v * 8.0, 1000.0, &["bit/s", "kbit/s", "Mbit/s", "Gbit/s", "Tbit/s"]),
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
    }
}
