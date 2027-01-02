//! Thunderbolt and USB4: which controllers the computer has, and what is connected to them

/// a chip that passes the connection on, in the computer or in a device
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Router {
    pub maker: String,
    pub model: String,
    /// speaks Thunderbolt 3, from the time before USB4
    pub old: bool,
    /// of USB4
    pub version: Option<(u8, u8)>,
    pub firmware: String,
    /// towards the computer
    pub link: Option<Link>,
    /// pictures for screens that it sends on their way, and how many it could
    pub screens: Option<(u32, u32)>,
    /// number that Windows gives to what is wrong with it (0: nothing)
    pub problem: u32,
}
impl Router {
    /// the version from the way it is stored: three bits, and five after the point
    pub fn version(v: u8) -> Option<(u8, u8)> {
        (v > 0).then_some((v >> 5, v & 31))
    }
    pub fn name(&self) -> String {
        [self.maker.trim(), self.model.trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }
}

/// speed of a connection
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// Gb/s of one lane
    pub lane: u32,
    /// lanes to the device, and from it
    pub down: u32,
    pub up: u32,
}
impl Link {
    /// from the numbers of the standard
    pub fn read(speed: u32, width: u32) -> Option<Link> {
        let lane = match speed {
            8 => 10,
            4 => 20,
            2 => 40,
            _ => return None,
        };
        // With four lanes for both ways, a screen may get three of them
        let (down, up) = match width {
            1 => (1, 1),
            2 => (2, 2),
            4 => (1, 3),
            8 => (3, 1),
            _ => return None,
        };
        Some(Link { lane, down, up })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub router: Router,
    /// another computer, with which this one shares a network
    pub computer: bool,
    /// device in between, by its number (None: it is connected to the computer itself)
    pub behind: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controller {
    /// maker and chip as PCI numbers them
    pub chip: (u16, u16),
    pub driver: String,
    pub problem: u32,
    /// its own router (None: the driver does not tell)
    pub router: Option<Router>,
    /// each one after the device that it is connected to
    pub devices: Vec<Device>,
}

const INTEL: u16 = 0x8086;
/// Intel's controllers by what they can do. The first ones have names without a number
const CHIPS: [(&str, &[u16]); 5] = [
    ("Thunderbolt", &[0x1513, 0x151a, 0x151b, 0x1547, 0x1548, 0x1549, 0x1566, 0x1568]),
    ("Thunderbolt 2", &[0x156a, 0x156c, 0x157d]),
    ("Thunderbolt 3", &[0x1575, 0x1577, 0x15bf, 0x15d2, 0x15d9, 0x15e8, 0x15eb, 0x8a0d, 0x8a17]),
    ("Thunderbolt 4", &[0x1134, 0x1137, 0x463e, 0x466d, 0x5784, 0x7eb2, 0x7ec2, 0x7ec3, 0x9a1b, 0x9a1d, 0x9a1f, 0x9a21, 0xa73e, 0xa76d, 0xa833, 0xa834, 0xe333, 0xe334, 0xe433, 0xe434]),
    ("Thunderbolt 5", &[0x5781, 0xd333, 0xd433]),
];
/// name of what such a controller can do, for those that are known
pub fn known((maker, chip): (u16, u16)) -> Option<&'static str> {
    CHIPS.iter().find(|(_, all)| maker == INTEL && all.contains(&chip)).map(|(name, _)| *name)
}
/// the numbers in `PCI\VEN_8086&DEV_463E&…`
pub fn chip(id: &str) -> Option<(u16, u16)> {
    let number = |key: &str| {
        let at = id.find(key)? + key.len();
        u16::from_str_radix(id.get(at..at + 4)?, 16).ok()
    };
    Some((number("VEN_")?, number("DEV_")?))
}
impl Controller {
    pub fn name(&self) -> &'static str {
        known(self.chip).unwrap_or(if self.chip.0 == INTEL { "Thunderbolt" } else { "USB4" })
    }
}

/// what Windows lists: a router, or another computer
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub id: String,
    /// what it is connected to
    pub parent: String,
    pub device: Device,
}
/// a controller with everything that is connected to it, taken out of the list
pub fn gather(id: &str, mut c: Controller, all: &mut Vec<Entry>) -> Controller {
    let mut take = |of: &str| -> Vec<Entry> {
        let (found, rest) = std::mem::take(all).into_iter().partition(|e: &Entry| e.parent == of);
        *all = rest;
        found
    };
    // The controller has nothing but its own router, and perhaps another computer
    let mut own = take(id);
    if let Some(i) = own.iter().position(|e| !e.device.computer) {
        let root = own.remove(i);
        own.extend(take(&root.id));
        c.router = Some(root.device.router);
    }
    let mut open: Vec<_> = own.into_iter().rev().map(|e| (e, None)).collect();
    while let Some((e, behind)) = open.pop() {
        let at = c.devices.len();
        open.extend(take(&e.id).into_iter().rev().map(|e| (e, Some(at))));
        c.devices.push(Device { behind, ..e.device });
    }
    c
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thunderbolt {
    pub controllers: Vec<Controller>,
    /// Windows keeps devices away from memory that is none of their business
    pub guarded: Option<bool>,
}
impl Thunderbolt {
    pub fn devices(&self) -> impl Iterator<Item = &Device> {
        self.controllers.iter().flat_map(|c| &c.devices)
    }
    /// the first thing that is wrong
    pub fn problem(&self) -> Option<u32> {
        let of = |c: &Controller| [c.problem, c.router.as_ref().map_or(0, |r| r.problem)];
        self.controllers.iter().flat_map(of).chain(self.devices().map(|d| d.router.problem)).find(|n| *n > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, parent: &str) -> Entry {
        let router = Router { model: id.into(), ..Default::default() };
        Entry { id: id.into(), parent: parent.into(), device: Device { router, ..Default::default() } }
    }
    fn tree(c: &Controller) -> Vec<(&str, Option<usize>)> {
        c.devices.iter().map(|d| (d.router.model.as_str(), d.behind)).collect()
    }

    #[test]
    fn devices_come_after_what_they_are_connected_to() {
        let mut all = vec![entry("disk", "dock"), entry("other root", "other"), entry("screen", "root"), entry("dock", "root"), entry("root", "host"), entry("camera", "disk")];
        let c = gather("host", Controller::default(), &mut all);
        assert_eq!(c.router.as_ref().map(|r| r.model.as_str()), Some("root"));
        assert_eq!(tree(&c), [("screen", None), ("dock", None), ("disk", Some(1)), ("camera", Some(2))]);
        assert_eq!(all.len(), 1, "what belongs to the other controller stays");
        assert_eq!(gather("host", Controller::default(), &mut all), Controller::default());
    }
    #[test]
    fn another_computer_is_not_the_controllers_own_router() {
        let mut other = entry("computer", "host");
        other.device.computer = true;
        let c = gather("host", Controller::default(), &mut vec![other.clone(), entry("root", "host")]);
        assert_eq!((c.router.is_some(), tree(&c)), (true, vec![("computer", None)]));
        let c = gather("host", Controller::default(), &mut vec![other]);
        assert_eq!((c.router.is_some(), tree(&c)), (false, vec![("computer", None)]));
    }
    #[test]
    fn a_ring_does_not_last_forever() {
        let mut all = vec![entry("root", "host"), entry("a", "root"), entry("b", "a"), entry("a", "b")];
        assert_eq!(gather("host", Controller::default(), &mut all).devices.len(), 3);
    }
    #[test]
    fn controllers_have_names() {
        let of = |id| Controller { chip: chip(id).unwrap(), ..Default::default() }.name();
        assert_eq!(of("PCI\\VEN_8086&DEV_463E&SUBSYS_00000000&REV_04\\3&1"), "Thunderbolt 4");
        assert_eq!(of("PCI\\VEN_8086&DEV_15EB&REV_06"), "Thunderbolt 3");
        assert_eq!(of("PCI\\VEN_8086&DEV_5781"), "Thunderbolt 5");
        assert_eq!(of("PCI\\VEN_8086&DEV_0001"), "Thunderbolt", "newer than this program");
        assert_eq!(of("PCI\\VEN_1022&DEV_162E"), "USB4", "only Intel's controllers are called Thunderbolt");
        assert_eq!(known((0x1022, 0x463e)), None);
        assert_eq!(["", "PCI\\VEN_8086", "PCI\\VEN_80", "ACPI\\ACPI0015\\0"].map(chip), [None; 4]);
    }
    #[test]
    fn a_connection_can_have_more_lanes_one_way() {
        assert_eq!(Link::read(4, 2), Some(Link { lane: 20, down: 2, up: 2 }));
        assert_eq!(Link::read(2, 8), Some(Link { lane: 40, down: 3, up: 1 }));
        assert_eq!(Link::read(2, 4), Some(Link { lane: 40, down: 1, up: 3 }));
        assert_eq!([Link::read(0, 2), Link::read(4, 0), Link::read(1, 1)], [None; 3]);
    }
    #[test]
    fn versions_are_packed() {
        assert_eq!([0x20, 0x40, 0x41, 0].map(Router::version), [Some((1, 0)), Some((2, 0)), Some((2, 1)), None]);
    }
    #[test]
    fn a_name_can_miss_a_part() {
        let of = |maker: &str, model: &str| Router { maker: maker.into(), model: model.into(), ..Default::default() }.name();
        assert_eq!([of("Acme", "Dock"), of("", "Dock"), of("Acme ", ""), of("", "")], ["Acme Dock", "Dock", "Acme", ""]);
    }
    #[test]
    fn the_first_problem_counts() {
        let with = |problem| Controller { problem, ..Default::default() };
        let mut t = Thunderbolt { controllers: vec![with(0), with(0)], guarded: None };
        assert_eq!(t.problem(), None);
        t.controllers[1].devices.push(Device { router: Router { problem: 43, ..Default::default() }, ..Default::default() });
        assert_eq!(t.problem(), Some(43));
        t.controllers[0].router = Some(Router { problem: 10, ..Default::default() });
        assert_eq!((t.problem(), t.devices().count()), (Some(10), 1));
    }
}
