//! the network a modem is in: which carriers it puts together, and how well it hears each of them
use std::net::IpAddr;
use std::ops::RangeInclusive;

/// what a carrier is there for
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// the others are added to this one
    #[default]
    Main,
    Active,
    /// added, but there is too little to do for it
    Waiting,
}

/// one of the carriers (None: the modem does not say)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carrier {
    pub role: Role,
    /// 5G, otherwise LTE
    pub nr: bool,
    /// number of the band (unknown with 5G, where bands share their channels)
    pub band: Option<u8>,
    /// what the band is called after, or where the channel is with 5G (MHz)
    pub mhz: Option<u32>,
    /// EARFCN, or NR-ARFCN with 5G
    pub channel: Option<u32>,
    /// MHz
    pub width: Option<f32>,
    /// id of the cell among those around it (PCI)
    pub pci: Option<u16>,
    /// id of the cell in the whole network (CI)
    pub cell: Option<u64>,
    /// tracking area (TAC)
    pub area: Option<u32>,
    /// dBm
    pub rssi: Option<f32>,
    /// dBm
    pub rsrp: Option<f32>,
    /// dB
    pub rsrq: Option<f32>,
    /// dB
    pub snr: Option<f32>,
    /// how long the way to the cell and back takes in µs (timing advance)
    pub advance: Option<u32>,
}

/// what there is to know about the network the modem is in
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cellular {
    /// numbers of the country and the provider: `001 01`
    pub network: String,
    /// the main one first
    pub carriers: Vec<Carrier>,
    /// those this computer goes online with through the modem
    pub addresses: Vec<IpAddr>,
    /// APN
    pub access_point: String,
}

/// bands of LTE: number, what they are called after (MHz), their channels, and their number in QMI
static BANDS: [(u8, u32, RangeInclusive<u32>, u16); 45] = [
    (1, 2100, 0..=599, 120),
    (2, 1900, 600..=1199, 121),
    (3, 1800, 1200..=1949, 122),
    (4, 1700, 1950..=2399, 123),
    (5, 850, 2400..=2649, 124),
    (6, 800, 2650..=2749, 125),
    (7, 2600, 2750..=3449, 126),
    (8, 900, 3450..=3799, 127),
    (9, 1800, 3800..=4149, 128),
    (10, 1700, 4150..=4749, 129),
    (11, 1500, 4750..=4949, 130),
    (12, 700, 5010..=5179, 131),
    (13, 700, 5180..=5279, 132),
    (14, 700, 5280..=5379, 133),
    (17, 700, 5730..=5849, 134),
    (18, 850, 5850..=5999, 143),
    (19, 850, 6000..=6149, 144),
    (20, 800, 6150..=6449, 145),
    (21, 1500, 6450..=6599, 146),
    (23, 2000, 7500..=7699, 152),
    (24, 1600, 7700..=8039, 147),
    (25, 1900, 8040..=8689, 148),
    (26, 850, 8690..=9039, 153),
    (27, 800, 9040..=9209, 164),
    (28, 700, 9210..=9659, 158),
    (29, 700, 9660..=9769, 159),
    (30, 2300, 9770..=9869, 160),
    (31, 450, 9870..=9919, 165),
    (32, 1500, 9920..=10359, 154),
    (33, 1900, 36000..=36199, 135),
    (34, 2000, 36200..=36349, 136),
    (35, 1900, 36350..=36949, 137),
    (36, 1900, 36950..=37549, 138),
    (37, 1900, 37550..=37749, 139),
    (38, 2600, 37750..=38249, 140),
    (39, 1900, 38250..=38649, 141),
    (40, 2300, 38650..=39649, 142),
    (41, 2500, 39650..=41589, 149),
    (42, 3500, 41590..=43589, 150),
    (43, 3700, 43590..=45589, 151),
    (46, 5200, 46790..=54539, 163),
    (47, 5900, 54540..=55239, 166),
    (48, 3500, 55240..=56739, 167),
    (66, 1700, 66436..=67335, 161),
    (71, 600, 68586..=68935, 168),
];

impl Carrier {
    pub fn lte(channel: u32) -> Carrier {
        let band = BANDS.iter().find(|b| b.2.contains(&channel));
        Carrier { band: band.map(|b| b.0), mhz: band.map(|b| b.1), channel: Some(channel), ..Default::default() }
    }
    pub fn nr(channel: u32) -> Carrier {
        let n = channel as f64;
        let mhz = match channel {
            0..600_000 => n * 0.005,
            600_000..2_016_667 => 3000.0 + (n - 600_000.0) * 0.015,
            _ => 24250.08 + (n - 2_016_667.0) * 0.06,
        };
        Carrier { nr: true, mhz: Some(mhz.round() as u32), channel: Some(channel), ..Default::default() }
    }
}

/// all of them in one line: `LTE 1800 + 2600 + 5G 3500`
pub fn sum(all: &[Carrier]) -> String {
    let mut before = None;
    let each = all.iter().map(|c| {
        let kind = if c.nr { "5G" } else { "LTE" };
        let name = c.mhz.map(|n| n.to_string()).unwrap_or_default();
        if before.replace(c.nr) == Some(c.nr) {
            name
        } else {
            format!("{kind} {name}")
        }
    });
    each.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" + ")
}

/// `00101` as people write it: the country, then the provider
pub fn network(id: &str) -> String {
    match id.split_at_checked(3) {
        Some((country, provider)) if provider.len() >= 2 => format!("{country} {provider}"),
        _ => String::new(),
    }
}

/// services of a modem in QMI, the language of those by Qualcomm
const CONTROL: u8 = 0;
const NETWORK: u8 = 3;
/// asks the first one for a number to talk to another one with, and gives it back
const ALLOCATE: u16 = 0x22;
const RELEASE: u16 = 0x23;
/// asks the second one for the cells around, the carriers, and how good the signal is
const CELLS: u16 = 0x43;
const CARRIERS: u16 = 0xac;
const SIGNAL: u16 = 0x4f;

/// ask a modem in QMI (`send` takes a message to it and brings back the answer)
pub fn ask(mut send: impl FnMut(&[u8]) -> Option<Vec<u8>>) -> Vec<Carrier> {
    let mut turn = 0;
    let mut ask = |service, client, what, field: &[u8]| {
        turn += 1;
        fields(&send(&message(service, client, turn, what, field))?, service, what)
    };
    let Some([NETWORK, client]) = ask(CONTROL, 0, ALLOCATE, &[NETWORK]).and_then(|a| Bytes(&a).field(1)?.take()) else { return vec![] };
    let answers = [CELLS, CARRIERS, SIGNAL].map(|what| ask(NETWORK, client, what, &[]).unwrap_or_default());
    // There are only a few of these numbers, so it goes back whatever the answers are
    ask(CONTROL, 0, RELEASE, &[NETWORK, client]);
    let [cells, carriers, signal] = answers.each_ref().map(|a| Bytes(a));
    let mut all = lte(cells, carriers, signal).unwrap_or_default();
    if let Some(c) = nr(cells, signal) {
        all.push(Carrier { role: if all.is_empty() { Role::Main } else { Role::Active }, ..c });
    }
    all
}

/// a message with one field at most
fn message(service: u8, client: u8, turn: u16, what: u16, field: &[u8]) -> Vec<u8> {
    let mut m = vec![0, service, client, 0];
    m.extend(&turn.to_le_bytes()[..if service == CONTROL { 1 } else { 2 }]);
    m.extend(what.to_le_bytes());
    let field = if field.is_empty() { vec![] } else { [&[1, field.len() as u8, 0], field].concat() };
    m.extend((field.len() as u16).to_le_bytes());
    m.extend(field);
    [&[1], &(m.len() as u16 + 2).to_le_bytes()[..], &m].concat()
}
/// the fields of an answer, unless it is about something else or the modem says no
fn fields(answer: &[u8], service: u8, what: u16) -> Option<Vec<u8>> {
    let mut b = Bytes(answer);
    let [start, _, _, _, from, _] = b.take()?;
    // Which kind of message it is, and the turn
    b.skip(if service == CONTROL { 2 } else { 3 })?;
    let (about, _) = (b.u16()?, b.u16()?);
    let fine = b.field(2)?.u16()? == 0;
    (start == 1 && from == service && about == what && fine).then(|| b.0.to_vec())
}

/// numbers in a row, the low end of each first
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn skip(&mut self, n: usize) -> Option<&'a [u8]> {
        let (skipped, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(skipped)
    }
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.skip(N)?.try_into().ok()
    }
    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn level(&mut self) -> Option<f32> {
        self.take().map(|b| i16::from_le_bytes(b) as f32)
    }
    fn tenths(&mut self) -> Option<f32> {
        self.level().map(|v| v / 10.0)
    }
    /// what is in the field of that kind
    fn field(&self, kind: u8) -> Option<Bytes<'a>> {
        let mut rest = *self;
        loop {
            let ([k], n) = (rest.take()?, rest.u16()?);
            let inside = rest.skip(n as usize)?;
            if k == kind {
                return Some(Bytes(inside));
            }
        }
    }
    /// as many as the number in front says, or as there are
    fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Option<T>) -> Vec<T> {
        let [n] = self.take().unwrap_or_default();
        (0..n).map_while(|_| one(self)).collect()
    }
}
/// a level that was measured (the lowest number stands for none)
fn known(level: f32) -> Option<f32> {
    (level > i16::MIN as f32 / 10.0).then_some(level)
}

/// channel and PCI, which tell the cells apart in all answers
type At = (u16, u16);

/// RSRQ, RSRP and RSSI of one cell
fn heard(b: &mut Bytes, channel: u16) -> Option<(At, [f32; 3])> {
    let all = ((channel, b.u16()?), [b.tenths()?, b.tenths()?, b.tenths()?]);
    // How it does against the one in use
    b.skip(2)?;
    Some(all)
}
/// one in the list of carriers
fn listed(b: &mut Bytes) -> Option<(At, Carrier)> {
    let (pci, low, width, name) = (b.u16()?, b.u16()?, b.u32()?, b.u16()?);
    let mut c = Carrier { pci: Some(pci), width: [1.4, 3.0, 5.0, 10.0, 15.0, 20.0].get(width as usize).copied(), ..Default::default() };
    if let Some(band) = BANDS.iter().find(|b| b.3 == name) {
        (c.band, c.mhz) = (Some(band.0), Some(band.1));
        // Large numbers are cut off here, but only one of the two is in the band
        c.channel = [low as u32, low as u32 + 0x1_0000].into_iter().find(|n| band.2.contains(n));
    }
    Some(((low, pci), c))
}
/// the same for one that is added to the main one, if it still is
fn added(b: &mut Bytes) -> Option<Option<(At, Carrier)>> {
    let (at, c) = listed(b)?;
    let role = match b.u32()? {
        1 => Some(Role::Waiting),
        2 => Some(Role::Active),
        _ => None,
    };
    Some(role.map(|role| (at, Carrier { role, ..c })))
}

fn lte(cells: Bytes, carriers: Bytes, signal: Bytes) -> Option<Vec<Carrier>> {
    let mut b = cells.field(0x13)?;
    // Whether it is idle, and the provider
    b.skip(4)?;
    let (area, cell, channel, pci) = (b.u16()?, b.u32()?, b.u16()?, b.u16()?);
    // From when on it looks for a better one
    b.skip(4)?;
    let mut levels = b.list(|b| heard(b, channel));
    if let Some(mut b) = cells.field(0x14) {
        b.skip(1)?;
        let other = b.list(|b| {
            let (channel, _) = (b.u16()?, b.skip(3)?);
            Some(b.list(|b| heard(b, channel)))
        });
        levels.extend(other.concat());
    }
    // It may have moved on between two answers
    let main = carriers.field(0x13).and_then(|mut b| listed(&mut b)).filter(|c| c.0 == (channel, pci));
    let main = main.map_or_else(|| Carrier { pci: Some(pci), ..Carrier::lte(channel as u32) }, |c| c.1);
    let others = match (carriers.field(0x15), carriers.field(0x12)) {
        (Some(mut all), _) => all.list(|b| added(b).filter(|_| b.skip(1).is_some())),
        // Older modems only tell about one
        (_, one) => one.and_then(|mut b| added(&mut b)).into_iter().collect(),
    };
    let mut all: Vec<_> = [((channel, pci), main)].into_iter().chain(others.into_iter().flatten()).collect();
    for (at, c) in &mut all {
        if let Some((_, level)) = levels.iter().find(|l| l.0 == *at) {
            [c.rsrq, c.rsrp, c.rssi] = level.map(known);
        }
    }
    let main = &mut all[0].1;
    main.area = Some(area as u32).filter(|a| (1..0xfffe).contains(a));
    main.cell = Some(cell as u64).filter(|c| *c < 1 << 28);
    main.advance = cells.field(0x1e).and_then(|mut b| b.u32()).filter(|t| *t != u32::MAX);
    if let Some(mut b) = signal.field(0x14) {
        let ([rssi, rsrq], rsrp, snr) = (b.take()?.map(|v| i8::from_le_bytes([v]) as f32), b.level()?, b.tenths()?);
        (main.rssi, main.rsrq, main.rsrp) = (main.rssi.or(Some(rssi)), main.rsrq.or(Some(rsrq)), main.rsrp.or(known(rsrp)));
        main.snr = known(snr);
    }
    Some(all.into_iter().map(|c| c.1).collect())
}

/// the cell of 5G, if the modem hears one
fn nr(cells: Bytes, signal: Bytes) -> Option<Carrier> {
    let mut c = cells.field(0x2e).and_then(|mut b| b.u32()).map(Carrier::nr).unwrap_or(Carrier { nr: true, ..Default::default() });
    if let Some(mut b) = signal.field(0x17) {
        (c.rsrp, c.snr) = (known(b.level()?), known(b.tenths()?));
    }
    c.rsrq = signal.field(0x18).and_then(|mut b| b.level()).and_then(known);
    if let Some(mut b) = cells.field(0x2f) {
        // The provider
        b.skip(3)?;
        let [x, y, z] = b.take()?;
        c.area = Some(u32::from_be_bytes([0, x, y, z]));
        c.cell = Some(u64::from_le_bytes(b.take()?));
        c.pci = b.u16();
        let [rsrq, rsrp, snr] = [b.tenths()?, b.tenths()?, b.tenths()?].map(known);
        (c.rsrq, c.rsrp, c.snr) = (rsrq.or(c.rsrq), rsrp.or(c.rsrp), snr.or(c.snr));
    }
    c.rsrp.is_some().then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<_> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
        digits.chunks(2).map(|d| (d[0] * 16 + d[1]) as u8).collect()
    }
    type Answers<'a> = [(u16, &'a [(u8, &'a str)])];
    /// what comes out with a modem that gives these answers, and what it was asked
    fn talk(answers: &Answers) -> (Vec<Carrier>, Vec<Vec<u8>>) {
        let mut asked = vec![];
        let all = ask(|m| {
            asked.push(m.to_vec());
            let turn = if m[4] == CONTROL { 8 } else { 9 };
            let what = u16::from_le_bytes([m[turn], m[turn + 1]]);
            let mut a = [&m[..turn], &what.to_le_bytes(), &[0, 0]].concat();
            let fields = answers.iter().find(|a| a.0 == what).map(|a| a.1);
            // Success, or an error with its number
            a.extend(bytes(if fields.is_some() || m[4] == CONTROL { "02 0400 0000 0000" } else { "02 0400 0100 4a00" }));
            if what == ALLOCATE {
                a.extend(bytes("01 0200 03 07"));
            }
            for (kind, hex) in fields.unwrap_or_default() {
                let b = bytes(hex);
                a.extend([&[*kind], &(b.len() as u16).to_le_bytes()[..], &b].concat());
            }
            Some(a)
        });
        (all, asked)
    }
    const HERE: (u8, &str) = (0x13, "00 00f110 3412 0d030201 1405 6500 00000000 02 6500 a1ff 6bfd 76fe 0000 6600 38ff fbfc 37fe 0000");
    const AROUND: (u8, &str) = (0x14, "00 02 220b 000000 02 6600 38ff 9cfc d6fd 0000 6500 82ff 0dfd d6fd 0000 dc05 000000 01 6500 99ff 73fd 28fe 0000");
    const MAIN: (u8, &str) = (0x13, "6500 1405 05000000 7a00");
    const OTHERS: (u8, &str) = (0x15, "03 6500 220b 03000000 7e00 01000000 01 6500 dc05 03000000 7a00 02000000 02 6600 dc05 03000000 7a00 00000000 03");
    const GOOD: (u8, &str) = (0x14, "de f6 bdff a200");

    #[test]
    fn carriers_and_their_levels_come_from_different_answers() {
        let (all, _) = talk(&[(CELLS, &[HERE, AROUND, (0x1e, "02000000")]), (CARRIERS, &[MAIN, OTHERS]), (SIGNAL, &[GOOD])]);
        let main = Carrier {
            band: Some(3),
            mhz: Some(1800),
            channel: Some(1300),
            width: Some(20.0),
            pci: Some(101),
            cell: Some(66051 << 8 | 13),
            area: Some(4660),
            rssi: Some(-39.4),
            rsrp: Some(-66.1),
            rsrq: Some(-9.5),
            snr: Some(16.2),
            advance: Some(2),
            ..Default::default()
        };
        let second = Carrier {
            role: Role::Waiting,
            band: Some(7),
            mhz: Some(2600),
            channel: Some(2850),
            width: Some(10.0),
            pci: Some(101),
            rssi: Some(-55.4),
            rsrp: Some(-75.5),
            rsrq: Some(-12.6),
            ..Default::default()
        };
        assert_eq!(all[..2], [main, second]);
        assert_eq!((all.len(), all[2].role, all[2].channel, all[2].rsrp), (3, Role::Active, Some(1500), Some(-65.3)), "one was taken away again");
        assert_eq!(sum(&all), "LTE 1800 + 2600 + 1800");
    }
    #[test]
    fn a_modem_is_asked_politely() {
        let (all, asked) = talk(&[]);
        assert_eq!(all, [], "it says no to everything");
        let own = ["01 0f00 000000 00 01 2200 0400 01 0100 03", "01 1000 000000 00 05 2300 0500 01 0200 03 07"].map(bytes);
        assert_eq!((asked.len(), &asked[0], &asked[4]), (5, &own[0], &own[1]), "and gets its number back");
        assert_eq!(asked[1], bytes("01 0c00 000307 00 0200 4300 0000"));
        let mut n = 0;
        let silent = ask(|_| {
            n += 1;
            None
        });
        assert_eq!((silent, n), (vec![], 1), "nobody goes on asking one that does not answer");
    }
    #[test]
    fn older_modems_know_less() {
        let (all, _) = talk(&[(CELLS, &[HERE])]);
        assert_eq!((all.len(), all[0].band, all[0].channel, all[0].width, all[0].rsrp, all[0].snr), (1, Some(3), Some(1300), None, Some(-66.1), None));
        let one = (0x12, "6500 220b 03000000 7e00 02000000");
        assert_eq!(sum(&talk(&[(CELLS, &[HERE]), (CARRIERS, &[MAIN, one])]).0), "LTE 1800 + 2600");
        let alone = (0x13, "00 00f110 feff ffffffff 1405 6500 00000000 00");
        let (all, _) = talk(&[(CELLS, &[alone, (0x1e, "ffffffff")]), (SIGNAL, &[GOOD])]);
        assert_eq!((all[0].area, all[0].cell, all[0].advance), (None, None, None), "numbers that stand for nothing");
        assert_eq!((all[0].rssi, all[0].rsrq, all[0].rsrp), (Some(-34.0), Some(-10.0), Some(-67.0)));
    }
    #[test]
    fn a_cell_does_not_get_the_width_of_the_one_before() {
        let (all, _) = talk(&[(CELLS, &[HERE]), (CARRIERS, &[(0x13, "6600 220b 03000000 7e00")])]);
        assert_eq!((all[0].band, all[0].width, all[0].pci), (Some(3), None, Some(101)));
    }
    #[test]
    fn large_channels_are_cut_off() {
        let list = |low: &str| bytes(&format!("6500 {low} 05000000 a100"));
        let read = |b: Vec<u8>| listed(&mut Bytes(&b)).map(|c| (c.1.band, c.1.mhz, c.1.channel));
        assert_eq!(read(list("e204")), Some((Some(66), Some(1700), Some(66786))));
        assert_eq!(read(list("ffff")), Some((Some(66), Some(1700), None)));
        assert_eq!(read(bytes("6500 e204 05000000 f000")), Some((None, None, None)), "a band nobody here has heard of");
    }
    #[test]
    fn a_cell_of_5g_is_added_or_stands_alone() {
        let channel = (0x2e, "80ac0900");
        let level = (0x17, "a1ff 7800");
        let (all, _) = talk(&[(CELLS, &[HERE, channel]), (SIGNAL, &[GOOD, level, (0x18, "f5ff")])]);
        let c = Carrier { role: Role::Active, nr: true, mhz: Some(3510), channel: Some(633984), rsrp: Some(-95.0), rsrq: Some(-11.0), snr: Some(12.0), ..Default::default() };
        assert_eq!((all.len(), &all[1], sum(&all).as_str()), (2, &c, "LTE 1800 + 5G 3510"));
        let cell = (0x2f, "00f110 001234 0d03020100000000 f401 97ff 49fc 0080");
        let (all, _) = talk(&[(CELLS, &[channel, cell]), (SIGNAL, &[level])]);
        let own = Carrier { role: Role::Main, area: Some(4660), cell: Some(16909069), pci: Some(500), rsrp: Some(-95.1), rsrq: Some(-10.5), ..c };
        assert_eq!(all, [own]);
        assert_eq!(talk(&[(CELLS, &[HERE, channel]), (SIGNAL, &[GOOD, (0x17, "0080 0080")])]).0.len(), 1, "it hears none");
    }
    #[test]
    fn channels_of_5g_have_a_frequency_each() {
        assert_eq!([428_000, 156_000, 600_000, 2_016_667].map(|n| Carrier::nr(n).mhz), [2140, 780, 3000, 24250].map(Some));
    }
    #[test]
    fn a_channel_belongs_to_one_band_of_lte() {
        assert!(BANDS.windows(2).all(|b| b[0].0 < b[1].0 && b[0].2.end() < b[1].2.start()));
        let mut names: Vec<_> = BANDS.iter().map(|b| b.3).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), BANDS.len());
        assert_eq!([1749, 3400, 9300, 66786, 5000].map(|n| Carrier::lte(n).band), [Some(3), Some(7), Some(28), Some(66), None]);
    }
    #[test]
    fn what_is_unknown_is_left_out_of_the_sum() {
        let unknown = Carrier { mhz: None, ..Carrier::lte(1300) };
        assert_eq!(sum(&[unknown.clone(), Carrier::lte(2850), unknown.clone()]), "LTE + 2600");
        assert_eq!((sum(&[unknown]).as_str(), sum(&[]).as_str()), ("LTE", ""));
    }
    #[test]
    fn a_network_has_two_numbers() {
        assert_eq!(["00101", "001001", "001", ""].map(network), ["001 01", "001 001", "", ""]);
    }
}
