//! The cells and carriers of the modem, and the addresses it goes online with
use crate::util::{answer, looker};
use crate::Post;
use smooth_core::cellular::{ask, network, Carrier, Cellular, Role};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::mpsc::Sender;
use windows::core::*;
use windows::Foundation::IReference;
use windows::Networking::NetworkOperators::*;
use windows::Storage::Streams::{DataReader, DataWriter};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::*;

/// look whenever asked to, away from the interface
pub fn start(post: Post<Cellular>) -> Sender<()> {
    looker("cellular", look, post)
}

fn look() -> Cellular {
    let modem = MobileBroadbandModem::GetDefault();
    let Ok((modem, net)) = modem.and_then(|m| m.CurrentNetwork().map(|n| (m, n))) else { return Default::default() };
    // Windows knows less than the modem, but not every modem speaks QMI
    let carriers = asked(&modem).ok().filter(|all| !all.is_empty()).or_else(|| told(&net).ok()).unwrap_or_default();
    let adapter = net.NetworkAdapter().and_then(|a| a.NetworkAdapterId());
    Cellular {
        network: net.RegisteredProviderId().map(|id| network(&id.to_string())).unwrap_or_default(),
        carriers,
        addresses: adapter.map(addresses).unwrap_or_default(),
        access_point: net.AccessPointName().map(|n| n.to_string()).unwrap_or_default(),
    }
}

/// QMI inside of MBIM, the language Windows and modems talk in
const QMI: GUID = GUID::from_u128(0xd1a30bc2_f97a_6e43_bf65_c7e24fb0f0d3);
fn asked(modem: &MobileBroadbandModem) -> Result<Vec<Carrier>> {
    let session = modem.GetDeviceService(QMI)?.OpenCommandSession()?;
    let send = |message: &[u8]| {
        let to = DataWriter::new()?;
        to.WriteBytes(message)?;
        let message = to.DetachBuffer()?;
        // What it says is gone together with the reply, so that has to stay until all is copied
        let reply = answer(|f| session.SendSetCommandAsync(1, &message)?.when(f))?;
        let from = reply.ResponseData()?;
        let mut b = vec![0; from.Length()? as usize];
        DataReader::FromBuffer(&from)?.ReadBytes(&mut b)?;
        Ok(b)
    };
    let all = ask(|message| Result::ok(send(message)));
    session.CloseSession()?;
    Ok(all)
}

/// what Windows says itself, which is nothing about carriers that are added
fn told(net: &MobileBroadbandNetwork) -> Result<Vec<Carrier>> {
    let cells = answer(|f| net.GetCellsInfoAsync()?.when(f))?;
    let level = |v: Result<IReference<f64>>| v.and_then(|v| v.Value()).ok().map(|v| v as f32);
    let number = |v: Result<IReference<i32>>| v.and_then(|v| v.Value()).ok().map(|v| v as u32);
    let mut all = vec![];
    for c in cells.ServingCellsLte()? {
        all.push(Carrier {
            pci: number(c.PhysicalCellId()).map(|n| n as u16),
            cell: number(c.CellId()).map(u64::from),
            area: number(c.TrackingAreaCode()),
            rsrp: level(c.ReferenceSignalReceivedPowerInDBm()),
            rsrq: level(c.ReferenceSignalReceivedQualityInDBm()),
            ..number(c.ChannelNumber()).map(Carrier::lte).unwrap_or_default()
        });
    }
    for c in cells.ServingCellsNR()? {
        all.push(Carrier {
            nr: true,
            pci: number(c.PhysicalCellId()).map(|n| n as u16),
            cell: c.CellId().and_then(|v| v.Value()).ok().map(|v| v as u64),
            area: number(c.TrackingAreaCode()),
            rsrp: level(c.ReferenceSignalReceivedPowerInDBm()),
            rsrq: level(c.ReferenceSignalReceivedQualityInDBm()),
            snr: level(c.SignalToNoiseRatioInDB()),
            ..number(c.ChannelNumber()).map(Carrier::nr).unwrap_or_default()
        });
    }
    all.iter_mut().skip(1).for_each(|c| c.role = Role::Active);
    Ok(all)
}

/// those Windows would go online with through this adapter, out of the many it may have
fn addresses(adapter: GUID) -> Vec<IpAddr> {
    // Nothing is sent there, it only has to be somewhere in the internet
    let far: [IpAddr; 2] = [Ipv4Addr::new(1, 1, 1, 1).into(), Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111).into()];
    let own = |to: IpAddr| unsafe {
        let (mut id, mut route, mut from) = Default::default();
        ConvertInterfaceGuidToLuid(&adapter, &mut id).ok().ok()?;
        GetBestRoute2(Some(&id), 0, None, &SocketAddr::new(to, 0).into(), 0, &mut route, &mut from).ok().ok()?;
        match from.si_family {
            AF_INET => Some(Ipv4Addr::from(from.Ipv4.sin_addr).into()),
            AF_INET6 => Some(Ipv6Addr::from(from.Ipv6.sin6_addr).into()),
            _ => None,
        }
    };
    far.into_iter().filter_map(own).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "asks the modem of this computer"]
    fn what_this_modem_says() {
        let t = std::time::Instant::now();
        let all = look();
        println!("{:?}\n{all:#?}", t.elapsed());
        // Not only once: an answer can get lost now and then
        for n in 1..=20 {
            assert_eq!(look().carriers.is_empty(), all.carriers.is_empty(), "look {n}");
        }
    }
}
