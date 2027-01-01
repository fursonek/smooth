//! Keeps the screen in step with Smooth: picks up a connected TURZX display, samples Windows, draws and sends.
use crate::proto::{rgb565_le, Serial};
use crate::render::{render, DiskReading, FrameData, GpuReading};
use smooth_core::config::{Config, Units};
use smooth_core::feeds::{self, Town, Weather};
use smooth_platform::image::{self, Pixels};
use smooth_platform::stats::{Ask, Sampler};
use smooth_platform::{util, web};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// The screen output is switched off in Smooth's settings.
    #[default]
    Off,
    /// Searching for or opening the USB serial port.
    Searching,
    /// A TURZX display is open and being updated.
    Connected,
    /// The display was not found or its connection failed. The message says why.
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub port: String,
    pub detail: String,
}

type Shared = Arc<Mutex<Status>>;

enum Command {
    Update(Box<Config>),
    Stop,
}

/// The interface holds this handle. Dropping it leaves the worker to finish by itself; call [`Worker::stop`] first
/// when an orderly shutdown is wanted.
pub struct Worker {
    tx: Sender<Command>,
    status: Shared,
}

impl Worker {
    pub fn new(cfg: &Config) -> Worker {
        let (tx, rx) = mpsc::channel();
        let status: Shared = Arc::new(Mutex::new(Status { state: State::Searching, ..Default::default() }));
        let shared = status.clone();
        let initial = cfg.clone();
        // util::thread initializes COM (WIC decodes the chosen background on this thread) and has a small stack.
        util::thread("turzx display", move || run(initial, rx, shared));
        Worker { tx, status }
    }

    pub fn update(&self, cfg: &Config) {
        let _ = self.tx.send(Command::Update(Box::new(cfg.clone())));
    }

    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }

    pub fn status(&self) -> Status {
        self.status.lock().map_or_else(|e| e.into_inner().clone(), |s| s.clone())
    }
}

fn publish(status: &Shared, state: State, port: &str, detail: &str) {
    if let Ok(mut s) = status.lock() {
        *s = Status { state, port: port.into(), detail: detail.into() };
    }
}

struct WeatherBox {
    town: Option<Town>,
    weather: Option<Weather>,
    due: Instant,
    loading: bool,
    generation: u64,
}
impl WeatherBox {
    fn new(town: Option<Town>) -> WeatherBox {
        WeatherBox { town, weather: None, due: Instant::now(), loading: false, generation: 0 }
    }
    fn set_town(&mut self, town: Option<Town>) {
        if self.town != town {
            self.town = town;
            self.weather = None;
            self.loading = false;
            self.generation = self.generation.wrapping_add(1);
            self.due = Instant::now();
        }
    }
}

struct WeatherReply {
    generation: u64,
    result: Option<Weather>,
}

fn run(mut cfg: Config, rx: Receiver<Command>, shared: Shared) {
    let mut wire: Option<Serial> = None;
    let mut applied_rotation = None;
    let mut brightness = None;
    let mut next = Instant::now();
    let mut pending: Option<Command> = None;
    let mut sampler = Sampler::default();
    let mut backdrop: Option<(String, Option<Pixels>)> = None;
    let mut weather = WeatherBox::new(cfg.weather.town.clone());
    let (weather_tx, weather_rx) = mpsc::channel::<WeatherReply>();
    let mut force = false;

    loop {
        // Take everything that has arrived. A frame takes a couple of seconds on the 115200-baud wire, so the
        // newest settings matter, not the order in which they were changed meanwhile.
        let mut batch = Vec::new();
        if let Some(c) = pending.take() {
            batch.push(c);
        }
        batch.extend(rx.try_recv().into_iter().collect::<Vec<_>>());
        let mut stop = false;
        for c in batch {
            match c {
                Command::Stop => stop = true,
                Command::Update(new) => {
                    let old = cfg.turzx.clone();
                    let old_town = cfg.weather.town.clone();
                    cfg = *new;
                    let new = &cfg.turzx;
                    if old_town != cfg.weather.town {
                        weather.set_town(cfg.weather.town.clone());
                        force = true;
                    }
                    if old.rotation != new.rotation
                        || old.background != new.background
                        || old.widgets != new.widgets
                        || old.refresh_secs != new.refresh_secs
                        || old.value_size != new.value_size
                        || old.detail_size != new.detail_size
                        || old.disk_size != new.disk_size
                        || old.disks != new.disks
                    {
                        force = true;
                    }
                }
            }
        }
        if stop {
            if let Some(mut d) = wire.take() {
                let _ = d.screen_off();
            }
            publish(&shared, State::Off, "", "");
            return;
        }
        if force {
            force = false;
            next = Instant::now();
        }

        if !cfg.turzx.enabled {
            if let Some(mut d) = wire.take() {
                let _ = d.screen_off();
            }
            applied_rotation = None;
            brightness = None;
            publish(&shared, State::Off, "", "");
            if !await_command(&rx, &mut pending, Duration::from_secs(60)) {
                // Nothing else to do while off; go back to process messages.
            }
            continue;
        }

        // A brightness-only change is a six-byte command and can be applied without redrawing 300 kB of pixels.
        if let Some(d) = wire.as_mut().filter(|_| brightness != Some(cfg.turzx.brightness)) {
            let wanted = cfg.turzx.brightness;
            match d.set_brightness(wanted) {
                Ok(()) => brightness = Some(wanted),
                Err(e) => {
                    let port = d.port.clone();
                    wire = None;
                    applied_rotation = None;
                    brightness = None;
                    publish(&shared, State::Error, &port, &e);
                    next = Instant::now() + Duration::from_millis(900);
                    continue;
                }
            }
        }

        if wire.is_none() {
            publish(&shared, State::Searching, "", "");
            match Serial::open_turzx() {
                Ok(mut d) => match d.screen_on() {
                    Ok(()) => {
                        let port = d.port.clone();
                        wire = Some(d);
                        applied_rotation = None;
                        brightness = None;
                        next = Instant::now();
                        publish(&shared, State::Connected, &port, "");
                    }
                    Err(e) => {
                        publish(&shared, State::Error, &d.port, &e);
                        await_command(&rx, &mut pending, Duration::from_secs(2));
                        continue;
                    }
                },
                Err(e) => {
                    publish(&shared, State::Error, "", &e);
                    await_command(&rx, &mut pending, Duration::from_secs(2));
                    continue;
                }
            }
        }

        // Collect weather replies from the small HTTP thread.
        while let Ok(reply) = weather_rx.try_recv() {
            if reply.generation == weather.generation {
                weather.loading = false;
                if let Some(w) = reply.result {
                    weather.weather = Some(w);
                    weather.due = Instant::now() + Duration::from_secs(30 * 60);
                } else {
                    // A temporary network error should not leave the tile empty for half an hour.
                    weather.due = Instant::now() + Duration::from_secs(60);
                }
            }
        }
        if cfg.turzx.widgets.weather && !weather.loading && Instant::now() >= weather.due {
            if let Some(town) = weather.town.clone() {
                weather.loading = true;
                let generation = weather.generation;
                let tx = weather_tx.clone();
                let url = format!(
                    "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max,sunrise,sunset&timezone=auto&forecast_days=2",
                    town.lat, town.lon
                );
                util::thread("turzx weather", move || {
                    let result = web::get(&url).ok().and_then(|json| feeds::weather(&json));
                    let _ = tx.send(WeatherReply { generation, result });
                });
            }
        }

        if Instant::now() >= next {
            let frame_at = Instant::now();
            let mut failed: Option<String> = None;
            let mut port = String::new();
            if backdrop.as_ref().map(|b| b.0.as_str()) != Some(cfg.turzx.background.as_str()) {
                let picture = if cfg.turzx.background.is_empty() { None } else { image::load(&cfg.turzx.background, 1600).ok() };
                backdrop = Some((cfg.turzx.background.clone(), picture));
            }
            if let Some(draw) = wire.as_mut() {
                port = draw.port.clone();
                if applied_rotation != Some(cfg.turzx.rotation) {
                    match draw.set_rotation(cfg.turzx.rotation) {
                        Ok(()) => applied_rotation = Some(cfg.turzx.rotation),
                        Err(e) => failed = Some(e),
                    }
                }
                if failed.is_none() {
                    let data = frame_data(&mut sampler, &cfg, &weather);
                    let picture = backdrop.as_ref().and_then(|b| b.1.as_ref());
                    match render(&cfg.turzx, &data, picture) {
                        Ok(frame) => {
                            let rgb = rgb565_le(&frame.bgra);
                            if let Err(e) = draw.display_rgb565(&rgb) {
                                failed = Some(e);
                            }
                        }
                        Err(e) => failed = Some(e),
                    }
                }
            }
            if let Some(e) = failed {
                // Take the failed handle out so the next pass searches and opens the display again.
                wire = None;
                applied_rotation = None;
                brightness = None;
                publish(&shared, State::Error, &port, &e);
                next = Instant::now() + Duration::from_millis(900);
            } else {
                let period = Duration::from_secs(cfg.turzx.refresh_secs.max(2) as u64);
                // Never start another large frame immediately: the screen needs a breath after receiving one.
                next = (frame_at + period).max(Instant::now() + Duration::from_millis(350));
                publish(&shared, State::Connected, &port, "");
            }
        }

        // Reply to settings while a frame is not due. A bounded wait also lets weather replies be picked up.
        let now = Instant::now();
        let wake = next.saturating_duration_since(now).min(Duration::from_millis(500));
        if await_command(&rx, &mut pending, wake) {
            // The next pass handles it; nothing else belongs in here.
        }
    }
}

/// Wait for a command, remembering it for the next pass. `true` means there is now something to process.
fn await_command(rx: &Receiver<Command>, pending: &mut Option<Command>, how_long: Duration) -> bool {
    if pending.is_some() {
        return true;
    }
    match rx.recv_timeout(how_long) {
        Ok(c) => {
            *pending = Some(c);
            true
        }
        Err(RecvTimeoutError::Timeout) => false,
        // Smooth has dropped its handle without asking us to stop. Treat that like an orderly exit.
        Err(RecvTimeoutError::Disconnected) => {
            *pending = Some(Command::Stop);
            true
        }
    }
}

fn frame_data(sampler: &mut Sampler, cfg: &Config, weather: &WeatherBox) -> FrameData {
    let ask = Ask {
        disks: cfg.turzx.widgets.disk,
        disk_activity: cfg.turzx.widgets.disk,
        adapter: cfg.bar.adapter.clone(),
        gpu: cfg.turzx.widgets.gpu,
        card: cfg.bar.card.clone(),
        celsius: cfg.turzx.widgets.gpu,
        top: None,
    };
    let st = sampler.sample(&ask);
    let gpu = if cfg.turzx.widgets.gpu { st.gpus.first().map(|g| GpuReading { load: g.load, used: g.used, total: g.total, celsius: g.celsius }) } else { None };
    let disks = if cfg.turzx.widgets.disk {
        cfg.turzx
            .disks
            .iter()
            .take(2)
            .filter_map(|letter| {
                st.disks.iter().find(|d| letter.trim().chars().next().is_some_and(|c| c.eq_ignore_ascii_case(&d.letter))).map(|d| DiskReading {
                    letter: d.letter,
                    used: d.total.saturating_sub(d.free),
                    total: d.total,
                    busy: d.busy,
                })
            })
            .collect()
    } else {
        vec![]
    };
    FrameData {
        cpu: st.cpu,
        mem_used: st.mem_used,
        mem_total: st.mem_total,
        gpu,
        disks,
        down: st.down,
        up: st.up,
        weather: if cfg.turzx.widgets.weather { weather.weather.clone() } else { None },
        town: weather.town.as_ref().map(|t| t.name.clone()),
        weather_loading: weather.loading,
        fahrenheit: cfg.weather.units == Units::Fahrenheit,
        local_time: util::local_now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Turzx;
    use smooth_core::feeds::Town;

    #[test]
    fn a_new_town_drops_the_previous_weather_and_queues_its_own_request() {
        let a = Town { name: "A".into(), region: String::new(), lat: 1.0, lon: 2.0 };
        let b = Town { name: "B".into(), region: String::new(), lat: 3.0, lon: 4.0 };
        let mut w = WeatherBox::new(Some(a.clone()));
        w.loading = true;
        let generation = w.generation;
        w.set_town(Some(b));
        assert_eq!(w.generation, generation + 1);
        assert!(!w.loading && w.weather.is_none());
        w.set_town(Some(w.town.clone().unwrap()));
        assert_eq!(w.generation, generation + 1, "the same town keeps its cache");
    }

    #[test]
    fn only_the_selected_readings_are_sampled() {
        let mut cfg = Config::default();
        cfg.turzx.widgets = smooth_core::config::TurzxWidgets { cpu: true, gpu: false, ram: true, disk: false, lan: false, weather: false };
        let mut s = Sampler::default();
        let mut w = WeatherBox::new(None);
        let data = frame_data(&mut s, &cfg, &w);
        assert!(data.gpu.is_none() && data.disks.is_empty() && data.weather.is_none());
        let _ = Turzx::default();
        w.loading = false;
    }
}
