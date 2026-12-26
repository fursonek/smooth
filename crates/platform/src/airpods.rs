//! Passive Bluetooth listening for the lifetime of the AirPods tab.
use crate::{Post, Result};
use smooth_core::airpods::{parse, Battery, Scan, Status};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Instant;
use windows::Devices::Bluetooth::Advertisement::{BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEManufacturerData};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::{DataReader, DataWriter};

const APPLE: u16 = 0x004c;

enum Event {
    Sample(u64, Battery),
    Aborted,
    Close,
}

pub struct Watch {
    /// Distinguish queued updates from an earlier visit to the tab.
    pub started: Instant,
    tx: Sender<Event>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.tx.send(Event::Close);
    }
}

fn listen(tx: Sender<Event>) -> Result<BluetoothLEAdvertisementWatcher> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    // Filter on the manufacturer and proximity header before waking the worker.
    let prefix = DataWriter::new()?;
    prefix.WriteBytes(&[0x07, 0x19])?;
    watcher.AdvertisementFilter()?.Advertisement()?.ManufacturerData()?.Append(&BluetoothLEManufacturerData::Create(APPLE, &prefix.DetachBuffer()?)?)?;
    let stopped = tx.clone();
    watcher.Stopped(&TypedEventHandler::new(move |_, _| {
        let _ = stopped.send(Event::Aborted);
        Ok(())
    }))?;
    watcher.Received(&TypedEventHandler::<_, BluetoothLEAdvertisementReceivedEventArgs>::new(move |_, args| {
        let event = args.ok()?;
        for entry in event.Advertisement()?.GetManufacturerDataByCompanyId(APPLE)? {
            let buffer = entry.Data()?;
            let mut data = [0; 27];
            if buffer.Length()? != data.len() as u32 {
                continue;
            }
            DataReader::FromBuffer(&buffer)?.ReadBytes(&mut data)?;
            if let Some(battery) = parse(&data) {
                let _ = tx.send(Event::Sample(event.BluetoothAddress()?, battery));
            }
        }
        Ok(())
    }))?;
    watcher.Start()?;
    Ok(watcher)
}

pub fn watch(post: Post<(Instant, Status)>) -> Watch {
    let started = Instant::now();
    let (tx, rx) = channel();
    let events = tx.clone();
    crate::util::thread("airpods", move || {
        let Ok(watcher) = listen(events) else {
            post((started, Status::Unavailable));
            return;
        };
        let mut scan = Scan::new(Instant::now());
        let mut previous = Status::Searching;
        loop {
            let (status, next) = scan.status(Instant::now());
            if status != previous {
                post((started, status));
                previous = status;
            }
            let event = if let Some(deadline) = next {
                match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(e) => e,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                let Ok(e) = rx.recv() else { break };
                e
            };
            match event {
                Event::Sample(address, battery) => scan.receive(address, battery, Instant::now()),
                Event::Aborted => {
                    post((started, Status::Unavailable));
                    break;
                }
                Event::Close => break,
            }
        }
        let _ = watcher.Stop();
    });
    Watch { started, tx }
}
