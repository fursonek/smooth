//! Render both TURZX layouts with representative readings, without touching a display.
//!
//! `cargo run -p smooth-turzx --example preview -- target/turzx-preview`
use smooth_core::config::{Turzx, TurzxRotation};
use smooth_core::feeds;
use smooth_core::i18n;
use smooth_platform::image;
use smooth_turzx::{render, DiskReading, FrameData, GpuReading};

fn main() {
    // WIC, which encodes the preview PNG, is a COM service.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    i18n::set_language("ru");
    let weather = feeds::weather(r#"{
      "current":{"time":"2027-01-01T19:42","temperature_2m":-4.2,"apparent_temperature":-8.1,"relative_humidity_2m":78,"wind_speed_10m":12.0,"weather_code":3,"is_day":0},
      "hourly":{"time":["2027-01-01T19:00"],"temperature_2m":[-4.2],"weather_code":[3],"precipitation_probability":[10],"is_day":[0]},
      "daily":{"time":["2027-01-01"],"weather_code":[3],"temperature_2m_max":[-1.0],"temperature_2m_min":[-7.0],"precipitation_probability_max":[10],"uv_index_max":[0.2],"sunrise":["2027-01-01T08:55"],"sunset":["2027-01-01T16:05"]}
    }"#)
    .expect("the sample forecast parses");
    let data = FrameData {
        cpu: 0.37,
        mem_used: 12_100_000_000,
        mem_total: 31_900_000_000,
        gpu: Some(GpuReading { load: 0.64, used: 3_100_000_000, total: 8_100_000_000, celsius: Some(56.0) }),
        disks: vec![DiskReading { letter: 'C', used: 274_000_000_000, total: 476_000_000_000, busy: 0.22 }, DiskReading { letter: 'D', used: 640_000_000_000, total: 1_900_000_000_000, busy: 0.41 }],
        down: 18_600_000.0,
        up: 720_000.0,
        weather: Some(weather),
        town: Some("Москва".into()),
        weather_loading: false,
        fahrenheit: false,
        local_time: 19 * 3600 + 42 * 60,
    };
    let prefix = std::env::args().nth(1).unwrap_or_else(|| "target/turzx-preview".into());
    let largest = std::env::args().nth(2).as_deref() == Some("largest");
    for (name, rotation) in [("90", TurzxRotation::Rotate90), ("180", TurzxRotation::Rotate180), ("270", TurzxRotation::Rotate270), ("360", TurzxRotation::Rotate360)] {
        let cfg = Turzx { rotation, value_size: if largest { 3 } else { 0 }, detail_size: if largest { 3 } else { 0 }, disk_size: if largest { 3 } else { 0 }, ..Default::default() };
        let frame = render(&cfg, &data, None).expect("GDI renders the preview");
        let path = format!("{prefix}-{name}.png");
        image::save_png(std::path::Path::new(&path), &frame).expect("preview png");
        println!("{path}: {}x{}", frame.w, frame.h);
    }
}
