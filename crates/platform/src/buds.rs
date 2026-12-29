//! Samsung Galaxy Buds3 Pro RFCOMM (SPP) worker.
use crate::Post;
use smooth_core::bluetooth::is_galaxy_buds3_pro;
use smooth_core::galaxy_buds::{
    decode_stream, encode_set_equalizer, encode_set_noise_control, BudsEvent, BudsState, EqPreset, NoiseControl, SPP_UUID,
};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Devices::Bluetooth::Rfcomm::RfcommServiceId;
use windows::Devices::Bluetooth::BluetoothDevice;
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Networking::Sockets::StreamSocket;
use windows::Storage::Streams::{DataReader, DataWriter, InputStreamOptions};

pub enum Cmd {
    Refresh,
    SetNoiseControl(NoiseControl),
    SetEqualizer(EqPreset),
}

struct Conn {
    writer: DataWriter,
    _socket: StreamSocket,
}

fn spp_guid() -> GUID {
    // 2e73a4ad-332d-41fc-90e2-16bef06523f2
    GUID::from_values(0x2e73a4ad, 0x332d, 0x41fc, [0x90, 0xe2, 0x16, 0xbe, 0xf0, 0x65, 0x23, 0xf2])
}

fn find_buds3_pro() -> Result<Option<BluetoothDevice>> {
    let selector = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
        windows::Devices::Bluetooth::BluetoothConnectionStatus::Connected,
    )?;
    let all = DeviceInformation::FindAllAsyncWithKindAqsFilter(&selector, DeviceInformationKind::AssociationEndpoint)?.join()?;
    for info in all {
        let Ok(name) = info.Name() else { continue };
        if is_galaxy_buds3_pro(&name.to_string()) {
            if let Ok(dev) = BluetoothDevice::FromIdAsync(&info.Id()?)?.join() {
                return Ok(Some(dev));
            }
        }
    }
    Ok(None)
}

fn connect(post: &Post<BudsState>, state: &Arc<Mutex<BudsState>>) -> Result<Conn> {
    let Some(dev) = find_buds3_pro()? else {
        return Err(Error::empty());
    };
    let svc_id = RfcommServiceId::FromUuid(spp_guid())?;
    let res = dev.GetRfcommServicesForIdAsync(&svc_id)?.join()?;
    let services = res.Services()?;
    if services.Size()? == 0 {
        return Err(Error::empty());
    }
    let service = services.GetAt(0)?;
    let socket = StreamSocket::new()?;
    socket
        .ConnectWithProtectionLevelAsync(
            &service.ConnectionHostName()?,
            &service.ConnectionServiceName()?,
            service.ProtectionLevel()?,
        )?
        .join()?;

    let writer = DataWriter::CreateDataWriter(&socket.OutputStream()?)?;
    let reader = DataReader::CreateDataReader(&socket.InputStream()?)?;
    reader.SetInputStreamOptions(InputStreamOptions::Partial)?;

    {
        let mut st = state.lock().unwrap();
        st.connected = true;
        post(st.clone());
    }

    let post_rx = post.clone();
    let state_rx = state.clone();
    crate::util::thread("buds-rx", move || {
        let mut buf = Vec::with_capacity(512);
        let mut chunk = [0u8; 256];
        loop {
            let Ok(op) = reader.LoadAsync(256) else { break };
            let Ok(n) = op.join() else { break };
            if n == 0 {
                break;
            }
            let n = n as usize;
            if reader.ReadBytes(&mut chunk[..n]).is_err() {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            let events = decode_stream(&mut buf);
            if !events.is_empty() {
                let mut st = state_rx.lock().unwrap();
                for ev in events {
                    match ev {
                        BudsEvent::ExtendedStatus(s) => *st = s,
                        BudsEvent::NoiseControlChanged(m) => st.noise_control = m,
                    }
                }
                post_rx(st.clone());
            }
        }
        let mut st = state_rx.lock().unwrap();
        *st = BudsState::default();
        post_rx(st.clone());
    });

    Ok(Conn { writer, _socket: socket })
}

fn send_bytes(conn: &Conn, bytes: &[u8]) -> Result<()> {
    conn.writer.WriteBytes(bytes)?;
    conn.writer.StoreAsync()?.join()?;
    Ok(())
}

pub fn start(post: Post<BudsState>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let _ = SPP_UUID;
    crate::util::thread("buds", move || {
        let state = Arc::new(Mutex::new(BudsState::default()));
        let mut conn: Option<Conn> = None;
        while let Ok(cmd) = rx.recv() {
            match cmd {
                Cmd::Refresh => {
                    let disconnected = !state.lock().unwrap().connected;
                    if conn.is_none() || disconnected {
                        conn = connect(&post, &state).ok();
                    }
                }
                Cmd::SetNoiseControl(mode) => {
                    if conn.is_none() || !state.lock().unwrap().connected {
                        conn = connect(&post, &state).ok();
                    }
                    if let Some(c) = &conn {
                        if send_bytes(c, &encode_set_noise_control(mode)).is_ok() {
                            let mut st = state.lock().unwrap();
                            st.noise_control = mode;
                            post(st.clone());
                        } else {
                            conn = None;
                        }
                    }
                }
                Cmd::SetEqualizer(preset) => {
                    if conn.is_none() || !state.lock().unwrap().connected {
                        conn = connect(&post, &state).ok();
                    }
                    if let Some(c) = &conn {
                        if send_bytes(c, &encode_set_equalizer(preset)).is_ok() {
                            let mut st = state.lock().unwrap();
                            st.eq_preset = preset;
                            post(st.clone());
                        } else {
                            conn = None;
                        }
                    }
                }
            }
        }
    });
    tx
}

