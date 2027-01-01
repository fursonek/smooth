//! Transfer sizes per connection and the units used by the network speed test.
//! All connections run together. The elapsed time counts once for the whole batch.
pub const LANES: usize = 3;
pub const DOWN: u32 = 7_000_000;
pub const UP: u32 = 3_000_000;
pub const TARGET: f64 = 3.0;

pub fn delay(samples: &[f64; 5]) -> (f64, f64) {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let jitter = samples.windows(2).map(|p| (p[1] - p[0]).abs()).sum::<f64>() / (samples.len() - 1) as f64;
    (sorted[sorted.len() / 2], jitter)
}
pub fn mbps(bytes_per_lane: u32, elapsed: f64) -> f64 {
    bytes_per_lane as f64 * LANES as f64 * 8.0 / 1_000_000.0 / elapsed.max(0.000_001)
}
pub fn next_size(sent: u32, limit: u32, elapsed: f64, round: usize) -> u32 {
    if sent >= limit || elapsed >= TARGET || round >= 4 {
        return 0;
    }
    if sent == 0 {
        return 200_000.min(limit);
    }
    let remaining = limit - sent;
    let estimate = (sent as f64 / elapsed.max(0.01) * (TARGET - elapsed) / 1.8) as u32;
    let ceiling = if round == 1 { remaining / 2 } else { remaining };
    estimate.max(64_000).min(ceiling)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rate_is_decimal_megabits_not_megabytes() {
        assert_eq!(mbps(1_000_000, 2.0), 12.0);
        assert_eq!(delay(&[22.0, 18.0, 20.0, 22.0, 20.0]), (20.0, 2.5));
    }
    #[test]
    fn transfer_budget_applies_to_every_lane_and_round() {
        assert_eq!((DOWN + UP) as usize * LANES, 30_000_000);
        for limit in [UP, DOWN] {
            for duration in [0.0, 0.001, 0.5, 1.3, 2.9, 3.1, 15.0] {
                let mut sent = 0;
                for r in 0..5 {
                    let n = next_size(sent, limit, duration * r as f64, r);
                    if n == 0 {
                        break;
                    }
                    sent += n;
                    assert!(sent <= limit);
                }
                assert!(sent > 0);
                if duration == 0.0 {
                    assert_eq!(sent, limit);
                }
            }
        }
    }
}
