//! Built-in notification sounds synthesized as mono 16-bit PCM WAV data.
use crate::config::AlertSound;
use std::f32::consts::TAU;

const SAMPLE_RATE: u32 = 44_100;
const MAX_AMP: f32 = 0.85 * i16::MAX as f32;

/// Generates a complete RIFF/WAVE buffer for a built-in alert sound.
/// Returns `None` for `Off`, `System`, or non-positive / non-finite volume.
pub fn wav(sound: AlertSound, volume: f32) -> Option<Vec<u8>> {
    if !volume.is_finite() || volume <= 0.0 {
        return None;
    }
    let gain = volume.clamp(0.0, 1.0).powf(1.6);
    let mut raw = match sound {
        AlertSound::Off | AlertSound::System => return None,
        AlertSound::Soft => soft(),
        AlertSound::Chime => chime(),
        AlertSound::Drop => drop_tone(),
        AlertSound::Bell => bell(),
    };
    fade_out(&mut raw, 0.010);
    let peak = raw.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    if peak <= f32::EPSILON {
        return None;
    }
    let scale = (MAX_AMP * gain) / peak;
    let samples: Vec<i16> = raw.into_iter().map(|s| (s * scale).round().clamp(-i16::MAX as f32, i16::MAX as f32) as i16).collect();
    Some(encode_wav(&samples, SAMPLE_RATE))
}

fn len(seconds: f32) -> usize {
    (seconds * SAMPLE_RATE as f32).round() as usize
}

/// Smooth raised-cosine attack ramp in `[0.0, 1.0]`.
fn attack(t: f32, dur: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else if t < dur {
        0.5 - 0.5 * (std::f32::consts::PI * t / dur).cos()
    } else {
        1.0
    }
}

/// Apply a smooth cosine fade-out to the tail so playback never clicks.
fn fade_out(buf: &mut [f32], seconds: f32) {
    let n = len(seconds).min(buf.len());
    let start = buf.len() - n;
    for (i, s) in buf[start..].iter_mut().enumerate() {
        let u = (i + 1) as f32 / n as f32;
        *s *= 0.5 + 0.5 * (std::f32::consts::PI * u).cos();
    }
}

/// Warm two-note gentle tap (E5 + B5).
fn soft() -> Vec<f32> {
    let total = len(0.260);
    let mut out = vec![0.0f32; total];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        // E5 for 0..120 ms with subtle 2nd harmonic.
        if t < 0.145 {
            let env = attack(t, 0.006) * (-t * 22.0).exp();
            let w = (TAU * 659.25 * t).sin() + 0.15 * (TAU * 1318.5 * t).sin();
            *s += 0.65 * env * w;
        }
        // B5 starting at 75 ms.
        let t2 = t - 0.075;
        if t2 >= 0.0 {
            let env = attack(t2, 0.007) * (-t2 * 16.0).exp();
            let w = (TAU * 987.77 * t2).sin() + 0.15 * (TAU * 1975.54 * t2).sin();
            *s += 0.85 * env * w;
        }
    }
    out
}

/// Bright glassy two-tone ascending chime (C6 + shimmer, then G6).
fn chime() -> Vec<f32> {
    let total = len(0.380);
    let mut out = vec![0.0f32; total];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let env1 = attack(t, 0.005) * (-t * 11.0).exp();
        let env1_hi = attack(t, 0.005) * (-t * 22.0).exp();
        *s += 0.65 * env1 * (TAU * 1046.5 * t).sin() + 0.22 * env1_hi * (TAU * 2093.0 * t).sin();
        let t2 = t - 0.070;
        if t2 >= 0.0 {
            let env2 = attack(t2, 0.005) * (-t2 * 9.5).exp();
            let env2_hi = attack(t2, 0.005) * (-t2 * 19.0).exp();
            *s += 0.85 * env2 * (TAU * 1567.98 * t2).sin() + 0.20 * env2_hi * (TAU * 3135.96 * t2).sin();
        }
    }
    out
}

/// Crisp water-droplet upward pitch glide (520 Hz -> 1180 Hz).
fn drop_tone() -> Vec<f32> {
    let total = len(0.150);
    let mut out = vec![0.0f32; total];
    let mut phase = 0.0f32;
    let glide_dur = 0.115f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let u = (t / glide_dur).clamp(0.0, 1.0);
        // Smooth ease-out frequency sweep.
        let eased = 1.0 - (1.0 - u) * (1.0 - u);
        let freq = 520.0 + (1180.0 - 520.0) * eased;
        phase += TAU * freq / SAMPLE_RATE as f32;
        // Smooth bell envelope peaking early and tapering gently.
        let env = attack(t, 0.008) * (-t * 26.0).exp() * (1.0 + 0.6 * (std::f32::consts::PI * u).sin());
        *s = env * phase.sin();
    }
    out
}

/// Crystalline bell (A5 fundamental with 2.0x and 2.756x partials).
fn bell() -> Vec<f32> {
    let total = len(0.440);
    let mut out = vec![0.0f32; total];
    let f0 = 880.0f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let att = attack(t, 0.004);
        let p1 = 0.70 * (-t * 7.2).exp() * (TAU * f0 * t).sin();
        let p2 = 0.30 * (-t * 14.0).exp() * (TAU * f0 * 2.0 * t).sin();
        let p3 = 0.22 * (-t * 21.0).exp() * (TAU * f0 * 2.756 * t).sin();
        *s = att * (p1 + p2 + p3);
    }
    out
}

fn encode_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for &sample in samples {
        buf.extend_from_slice(&sample.to_le_bytes());
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak_sample(wav: &[u8]) -> i16 {
        wav[44..].as_chunks::<2>().0.iter().map(|&b| i16::from_le_bytes(b).abs()).max().unwrap_or(0)
    }

    #[test]
    fn none_for_off_system_or_silent() {
        assert!(wav(AlertSound::Off, 0.7).is_none());
        assert!(wav(AlertSound::System, 0.7).is_none());
        assert!(wav(AlertSound::Soft, 0.0).is_none());
        assert!(wav(AlertSound::Chime, -0.5).is_none());
        assert!(wav(AlertSound::Bell, f32::NAN).is_none());
    }

    #[test]
    fn built_in_sounds_produce_valid_wav() {
        for sound in [AlertSound::Soft, AlertSound::Chime, AlertSound::Drop, AlertSound::Bell] {
            let data = wav(sound, 0.7).expect("sound should synthesize");
            assert!(data.len() > 44);
            assert_eq!(&data[0..4], b"RIFF");
            assert_eq!(&data[8..12], b"WAVE");
            assert_eq!(&data[12..16], b"fmt ");
            assert_eq!(&data[36..40], b"data");
            let riff_len = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
            let data_len = u32::from_le_bytes(data[40..44].try_into().unwrap()) as usize;
            assert_eq!(riff_len + 8, data.len());
            assert_eq!(data_len + 44, data.len());
            assert_eq!(data_len % 2, 0);
            assert!(peak_sample(&data) > 1000, "{sound:?} peak too quiet");
            let last = i16::from_le_bytes([data[data.len() - 2], data[data.len() - 1]]);
            assert!(last.abs() <= 4, "{sound:?} does not end silently: {last}");
            assert!(data[44..].as_chunks::<2>().0.iter().all(|&b| i16::from_le_bytes(b) != i16::MIN));
        }
    }

    #[test]
    fn volume_scales_peak_amplitude() {
        let low = peak_sample(&wav(AlertSound::Chime, 0.25).unwrap());
        let high = peak_sample(&wav(AlertSound::Chime, 1.0).unwrap());
        assert!(low > 0 && low < high, "expected {low} < {high}");
    }
}
