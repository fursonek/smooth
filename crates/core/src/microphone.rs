//! Map microphone input levels to the visual indicator.

/// Ignore quiet background noise and scale speech into the display range.
pub fn target(rms: f32) -> f32 {
    if rms <= 0.009 {
        0.0
    } else {
        ((rms - 0.009) / 0.022).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_rejects_quiet_noise_and_responds_to_speech() {
        assert_eq!(target(0.008), 0.0);
        assert!(target(0.025) > 0.4);
        assert_eq!(target(0.05), 1.0);
    }
}
