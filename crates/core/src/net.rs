//! Network signal strength helpers.
use crate::color::Color;

/// Opacity multiplier for the inactive Wi-Fi arcs behind active signal bars.
pub const TRACK_ALPHA: f32 = 0.28;

/// Maps a `0..=100` Wi-Fi signal quality percentage to `1..=4` display bars.
pub fn wifi_bars(signal: u32) -> u8 {
    (signal / 25).clamp(1, 4) as u8
}

/// Colour for the full-strength background silhouette behind partial (`1..=3` bar) Wi-Fi icons.
/// Returns `None` for disabled (`0`) and full (`4+`) icons.
pub fn wifi_track(bars: u8, active: Color) -> Option<Color> {
    (1..4).contains(&bars).then(|| active.alpha(active.a * TRACK_ALPHA))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{rgb, Contrast, Palette};

    #[test]
    fn signal_percentage_maps_to_one_through_four_bars() {
        assert_eq!([0, 24, 40, 49].map(wifi_bars), [1, 1, 1, 1]);
        assert_eq!([50, 70, 74].map(wifi_bars), [2, 2, 2]);
        assert_eq!([75, 90, 99].map(wifi_bars), [3, 3, 3]);
        assert_eq!([100, 120].map(wifi_bars), [4, 4]);
    }

    #[test]
    fn partial_wifi_signals_include_dimmed_background_track_across_themes() {
        let dark = Palette::new(true, rgb(0x3b82f6), 0.78);
        let light = Palette::new(false, rgb(0x3b82f6), 0.78);
        let contrast = Palette::contrast(Contrast { window: rgb(0x000000), text: rgb(0xffffff), highlight: rgb(0xd6b4fd), highlight_text: rgb(0x2b2b2b), link: rgb(0x8080ff) });

        for pal in [dark, light, contrast] {
            for fg in [pal.text, pal.accent, pal.on_accent, pal.dim] {
                for signal in [10, 40, 70, 90] {
                    let bars = wifi_bars(signal);
                    let track = wifi_track(bars, fg).expect("partial signal must render inactive background arcs");
                    assert!(track.a >= 0.20 * fg.a && track.a < fg.a, "track opacity {} should stay visible yet dimmer than {}", track.a, fg.a);
                    assert_eq!((track.r, track.g, track.b), (fg.r, fg.g, fg.b));
                }
                assert_eq!(wifi_track(0, fg), None, "disabled/off icon must not draw a full silhouette behind its badge");
                assert_eq!(wifi_track(4, fg), None, "full-strength icon already renders every arc");
            }
        }
    }
}
