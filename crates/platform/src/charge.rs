//! batteries, and the chargers at USB-C ports
use crate::devices::{interfaces, Device};
use crate::util::{looker, text};
use crate::Post;
use smooth_core::charge::*;
use smooth_core::date::Date;
use std::sync::mpsc::Sender;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Power::*;

/// look whenever asked to, away from the interface: a battery takes its time to answer
pub fn start(post: Post<Charge>) -> Sender<()> {
    looker("charge", || Charge { cells: cells(), ports: ports() }, post)
}

fn cells() -> Vec<Cell> {
    interfaces(&GUID_DEVICE_BATTERY).iter().filter_map(cell).collect()
}
fn cell(path: &HSTRING) -> Option<Cell> {
    let d = Device::open(path, GENERIC_READ | GENERIC_WRITE)?;
    let tag: u32 = d.exactly(IOCTL_BATTERY_QUERY_TAG, &0u32).filter(|t| *t != BATTERY_TAG_INVALID)?;
    let about = |level| BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: level, AtRate: 0 };
    let name = |level| d.ask::<_, [u16; 128]>(IOCTL_BATTERY_QUERY_INFORMATION, &about(level)).map(|(s, _)| text(&s).trim().to_string()).unwrap_or_default();
    let info: BATTERY_INFORMATION = d.exactly(IOCTL_BATTERY_QUERY_INFORMATION, &about(BatteryInformation))?;
    if info.Capabilities & BATTERY_SYSTEM_BATTERY == 0 {
        return None;
    }
    let state: Option<BATTERY_STATUS> = d.exactly(IOCTL_BATTERY_QUERY_STATUS, &BATTERY_WAIT_STATUS { BatteryTag: tag, ..Default::default() });
    // In tenths of a kelvin
    let heat: Option<u32> = d.exactly(IOCTL_BATTERY_QUERY_INFORMATION, &about(BatteryTemperature)).filter(|t| *t > 0);
    let made: Option<BATTERY_MANUFACTURE_DATE> = d.exactly(IOCTL_BATTERY_QUERY_INFORMATION, &about(BatteryManufactureDate));
    let known = |v: u32| (v != BATTERY_UNKNOWN_CAPACITY && v != 0).then_some(v);
    Some(Cell {
        maker: name(BatteryManufactureName),
        model: name(BatteryDeviceName),
        kind: kind(String::from_utf8_lossy(&info.Chemistry).trim_matches(['\0', ' '])),
        designed: known(info.DesignedCapacity),
        full: known(info.FullChargedCapacity),
        left: state.map(|s| s.Capacity).filter(|v| *v != BATTERY_UNKNOWN_CAPACITY),
        relative: info.Capabilities & BATTERY_CAPACITY_RELATIVE != 0,
        cycles: known(info.CycleCount),
        millivolts: state.and_then(|s| known(s.Voltage)),
        flow: state.map(|s| s.Rate).filter(|r| *r as u32 != BATTERY_UNKNOWN_RATE),
        temperature: heat.map(|t| t as f32 / 10.0 - 273.15),
        made: made.filter(|d| (1..=12).contains(&d.Month) && (1..=31).contains(&d.Day)).map(|d| Date::new(d.Year as i32, d.Month, d.Day)),
    })
}

/// what Windows knows about its USB-C ports, for its own tools: not documented, so an answer counts only if it looks as expected
const CONNECTORS: GUID = GUID::from_u128(0xae05a169_b410_4672_a8b6_a01a2de0dc78);
const COUNT: u32 = 0x57_4004;
const STATE: u32 = 0x57_400C;
type State = [u8; 0xCB4];

fn ports() -> Vec<Port> {
    let one = |path: &HSTRING| {
        let d = Device::open(path, GENERIC_READ)?;
        let n: u32 = d.exactly(COUNT, &())?;
        Some((0..n.min(16)).filter_map(|i| port(&d.exactly(STATE, &i)?)).collect::<Vec<_>>())
    };
    interfaces(&CONNECTORS).iter().filter_map(one).flatten().collect()
}
fn port(b: &State) -> Option<Port> {
    let at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    // A number with as many values and the objects of the standard after it
    let offers = |i: usize| (b[i] <= 7).then(|| (1..=b[i] as usize).map(|n| Offer::read(at(i + 4 * n))).collect::<Vec<_>>());
    let partner = [Partner::Nothing, Partner::Device, Partner::Host, Partner::Cable, Partner::Device, Partner::Headphones, Partner::Debug];
    let partner = *partner.get(at(0x10) as usize)?;
    let takes = [false, true, false].get(at(0x28) as usize).copied()?;
    let pace = [None, None, Some(Pace::Normal), Some(Pace::Slow), Some(Pace::Trickle)];
    let offers = [offers(0x30)?, offers(0x70)?].into_iter().nth(takes as usize)?;
    if b[8] == 0 || partner == Partner::Nothing {
        return Some(Port::default());
    }
    Some(Port {
        partner,
        takes,
        host: [None, Some(true), Some(false)].get(at(0x24) as usize).copied()?,
        plain: [0, 0, 1500, 0, 3000].get(at(0x18) as usize).copied()?,
        contract: (at(0x1C) == 3).then(|| Contract::read(at(0x20), &offers)).flatten(),
        offers,
        pace: pace.get(at(0x2C) as usize).copied()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(of: &[(usize, u32)]) -> State {
        let mut b = [0; 0xCB4];
        for (i, v) in of {
            b[*i..*i + 4].copy_from_slice(&v.to_le_bytes());
        }
        b
    }
    /// a charger with two voltages, the second one in use
    const CHARGER: [(usize, u32); 10] = [(0x08, 1), (0x10, 2), (0x18, 1), (0x1C, 3), (0x20, 2 << 28 | 150 << 10), (0x24, 2), (0x28, 1), (0x2C, 3), (0x70, 2), (0x74, 100 << 10 | 300)];

    #[test]
    #[ignore = "reads the battery and the ports of this computer"]
    fn what_this_computer_says() {
        println!("{:#?}\n{:#?}", cells(), ports());
    }
    #[test]
    fn a_port_tells_about_its_charger() {
        let mut b = state(&CHARGER);
        b[0x78..0x7C].copy_from_slice(&(400u32 << 10 | 225).to_le_bytes());
        let p = port(&b).unwrap();
        assert_eq!((p.partner, p.takes, p.host, p.pace), (Partner::Host, true, Some(false), Some(Pace::Slow)));
        assert_eq!(p.offers.iter().map(|o| o.mw).collect::<Vec<_>>(), [15000, 45000]);
        assert_eq!(p.contract, Some(Contract { at: 1, mv: 20000, ma: 1500 }));
    }
    #[test]
    fn a_port_that_gives_power_shows_its_own_offers() {
        let p = port(&state(&[(0x08, 1), (0x10, 1), (0x18, 4), (0x1C, 1), (0x24, 1), (0x28, 2), (0x2C, 1), (0x30, 1), (0x34, 100 << 10 | 300)])).unwrap();
        assert_eq!((p.partner, p.takes, p.host, p.plain, p.pace), (Partner::Device, false, Some(true), 3000, None));
        assert_eq!((p.offers.len(), p.contract), (1, None));
    }
    #[test]
    fn nothing_is_left_at_a_port_that_was_unplugged() {
        let mut b = state(&CHARGER);
        b[8] = 0;
        assert_eq!(port(&b), Some(Port::default()));
    }
    #[test]
    fn an_answer_that_makes_no_sense_is_left_out() {
        for (i, v) in [(0x10, 9), (0x18, 7), (0x24, 5), (0x28, 3), (0x2C, 8), (0x30, 200), (0x70, 8)] {
            let mut b = state(&CHARGER);
            b[i] = v;
            assert_eq!(port(&b), None, "{i:x}");
        }
    }
}
