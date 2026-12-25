//! Network rates, independent of the operating system.
use crate::config::NetworkUnits;

/// A counter belongs to one interface; never subtract counters of different interfaces.
pub fn rate(previous: (&str, u64, u64), current: (&str, u64, u64), seconds: f64) -> (f64, f64) {
    if previous.0 != current.0 || current.1 < previous.1 || current.2 < previous.2 || !seconds.is_finite() || seconds <= 0.0 {
        return (0.0, 0.0);
    }
    ((current.1 - previous.1) as f64 / seconds, (current.2 - previous.2) as f64 / seconds)
}

/// Fixed scales make values comparable across samples. Every unit is a rate per second.
pub fn fixed_unit(units: NetworkUnits) -> (f64, &'static str) {
    match units {
        NetworkUnits::Kbit => (1000.0 / 8.0, "kbit/s"),
        NetworkUnits::Kibit => (1024.0 / 8.0, "Kibit/s"),
        NetworkUnits::Kb => (1000.0, "kB/s"),
        NetworkUnits::Kib => (1024.0, "KiB/s"),
        NetworkUnits::Mbit => (1_000_000.0 / 8.0, "Mbit/s"),
        NetworkUnits::Mibit => (1_048_576.0 / 8.0, "Mibit/s"),
        NetworkUnits::Mb => (1_000_000.0, "MB/s"),
        NetworkUnits::Mib => (1_048_576.0, "MiB/s"),
    }
}

pub fn speed(bytes_per_second: f64, units: NetworkUnits, precision: u8) -> String {
    let v = if bytes_per_second.is_finite() { bytes_per_second.max(0.0) } else { 0.0 };
    let (divisor, label) = fixed_unit(units);
    let value = v / divisor;
    let digits = usize::from(precision.min(3));
    format!("{value:.digits$} {label}")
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
        assert_eq!(speed(1_048_576.0, NetworkUnits::default(), 0), "1024 KiB/s");
        assert_eq!(speed(f64::NAN, NetworkUnits::Kib, 2), "0.00 KiB/s");
        assert_eq!(speed(-5.0, NetworkUnits::Kib, 3), "0.000 KiB/s");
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
            for precision in 0..=3 {
                let digits = usize::from(precision);
                let v = 12.3456;
                assert_eq!(speed(divisor * v, u, precision), format!("{v:.digits$} {label}"));
                assert_eq!(speed(divisor, u, precision), format!("{:.digits$} {label}", 1.0));
                assert_eq!(speed(0.0, u, precision), format!("{:.digits$} {label}", 0.0));
            }
        }
        assert_eq!(speed(1_048_576.0, NetworkUnits::Mbit, 1), "8.4 Mbit/s");
        assert_eq!(speed(1_048_576.0, NetworkUnits::Mbit, 3), "8.389 Mbit/s");
        assert_eq!(speed(1_000.0, NetworkUnits::Kbit, 0), "8 kbit/s");
        assert_eq!(speed(1_000.0, NetworkUnits::Kbit, 255), "8.000 kbit/s");
    }
}
