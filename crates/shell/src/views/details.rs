//! What some pages of quick settings tell: facts under headings.
use super::bar::temperature;
use crate::state::*;
use crate::ui::*;
use smooth_core::charge::{Cell, Offer, Pace, Partner, Port};
use smooth_core::i18n::{pair, percent, tr};
use smooth_core::{rect, Rect};

const TITLE: f32 = 28.0;
const FACT: f32 = 27.0;
/// above and below the facts
const EDGE: f32 = 8.0;
const GAP: f32 = 8.0;
const TILE: f32 = 68.0;
const TILES: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tone {
    #[default]
    Plain,
    Faint,
    Warn,
}

type Fact = (String, String, Tone);

/// facts that belong together
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub title: String,
    /// at the other end of the title
    pub note: String,
    pub facts: Vec<Fact>,
    /// more of them, in a second column
    pub beside: Vec<Fact>,
    /// voltages of a charger, and whether it is this one
    pub offers: Vec<(Offer, bool)>,
}
impl Group {
    pub fn new(title: impl Into<String>) -> Group {
        Group { title: title.into(), ..Default::default() }
    }
    pub fn fact(&mut self, what: impl Into<String>, is: impl Into<String>) {
        self.toned(what, is, Tone::Plain);
    }
    pub fn toned(&mut self, what: impl Into<String>, is: impl Into<String>, tone: Tone) {
        self.facts.push((what.into(), is.into(), tone));
    }
    fn rows(&self) -> usize {
        self.facts.len().max(self.beside.len())
    }
    fn height(&self) -> f32 {
        let facts = if self.rows() == 0 { 0.0 } else { EDGE * 2.0 + self.rows() as f32 * FACT + GAP };
        let title = if self.title.is_empty() { 0.0 } else { TITLE };
        title + facts + self.offers.len().div_ceil(TILES) as f32 * (TILE + GAP)
    }
}
pub fn height(all: &[Group]) -> f32 {
    all.iter().map(Group::height).sum()
}

pub fn draw(ui: &mut Ui, mut a: Rect, all: &[Group]) {
    let c = ui.c;
    for g in all {
        if !g.title.is_empty() {
            let mut line = a.cut_top(TITLE).inset(4.0, 0.0);
            if !g.note.is_empty() {
                ui.right(&g.note, line.cut_right(ui.p.measure(&g.note, 12.5, 400) + 1.0), 12.5, 400, c.dim);
            }
            ui.text(&g.title, line, 12.5, 600, c.dim);
        }
        if g.rows() > 0 {
            let card = a.cut_top(EDGE * 2.0 + g.rows() as f32 * FACT);
            a.cut_top(GAP);
            ui.card(card);
            let columns = card.inset(14.0, EDGE).columns(if g.beside.is_empty() { 1 } else { 2 }, 24.0);
            for (mut r, facts) in columns.into_iter().zip([&g.facts, &g.beside]) {
                for (what, is, tone) in facts {
                    let mut line = r.cut_top(FACT);
                    ui.text(what, line.cut_left(ui.p.measure(what, 13.0, 400) + 12.0), 13.0, 400, c.dim);
                    let ink = match tone {
                        Tone::Plain => c.text,
                        Tone::Faint => c.faint,
                        Tone::Warn => c.warn,
                    };
                    let value = || ui.right(is, line, 13.0, 600, ink);
                    // What every language calls the same, such as an address, keeps its digits as well
                    if what.is_ascii() {
                        ui.p.verbatim(value)
                    } else {
                        value()
                    }
                }
            }
            let title: String = [&g.title, &g.note].into_iter().filter(|s| !s.is_empty()).map(|s| format!("{s}. ")).collect();
            let all: Vec<_> = g.facts.iter().chain(&g.beside).map(|(what, is, _)| pair(what, is)).collect();
            ui.reading(card, &(title + &all.join(", ")));
        }
        for row in g.offers.chunks(TILES) {
            for ((o, on), r) in row.iter().zip(a.cut_top(TILE).columns(TILES, GAP)) {
                if *on {
                    ui.chosen(r, 13.0, 0.24)
                } else {
                    ui.plate(r, 13.0, c.card)
                }
                let line = |y: f32, h: f32| rect(r.x + 4.0, r.y + y, r.w - 8.0, h);
                ui.center(&volts(o), line(9.0, 20.0), 14.5, 600, c.text);
                ui.center(&amount(o.ma, 2, "A"), line(29.0, 15.0), 11.5, 400, c.dim);
                ui.center(&amount(o.mw, 1, "W"), line(44.0, 15.0), 11.5, 400, c.dim);
            }
            a.cut_top(GAP);
        }
    }
}

fn volts(o: &Offer) -> String {
    let (from, to) = o.mv;
    let to = amount(to, 1, "V");
    if from == o.mv.1 {
        to
    } else {
        format!("{}–{to}", thousandth(from, 1))
    }
}
fn port_name(i: usize) -> String {
    tr("Port {}").replace("{}", &(i + 1).to_string())
}

/// the battery, what charges it, and the USB-C ports
pub fn battery(st: &State) -> Vec<Group> {
    let c = &st.charge;
    // The only one is what the whole page is called after
    let name = |i: usize| if c.cells.len() > 1 { format!("{} {}", tr("Battery"), i + 1) } else { String::new() };
    let mut all: Vec<_> = c.cells.iter().enumerate().map(|(i, x)| cell(st, name(i), x)).collect();
    let plugged = st.battery.is_some_and(|b| b.plugged);
    let mut charger = Group::new(tr("Charger"));
    match c.charger() {
        Some(i) => {
            let p = &c.ports[i];
            charger.fact(tr("Connection"), if c.ports.len() > 1 { format!("USB-C · {}", port_name(i)) } else { "USB-C".into() });
            if let Some(mw) = p.most() {
                charger.fact(tr("At most"), amount(mw, 1, "W"));
            }
            match p.pace {
                Some(Pace::Normal) => charger.fact(tr("Speed"), tr("Normal")),
                Some(Pace::Slow) => charger.toned(tr("Speed"), tr("Slow"), Tone::Warn),
                Some(Pace::Trickle) => charger.toned(tr("Speed"), tr("Very slow"), Tone::Warn),
                None => {}
            }
        }
        // It has a plug of its own, and those tell nothing
        None if plugged => {
            charger.fact(tr("Connection"), tr("Power adapter"));
            charger.toned(tr("At most"), tr("Unknown"), Tone::Faint);
        }
        None => charger.toned(tr("Connection"), tr("Nothing connected"), Tone::Faint),
    }
    all.push(charger);
    let talks = |p: &&Port| !p.offers.is_empty();
    let many = c.ports.iter().filter(talks).count() > 1;
    for (i, p) in c.ports.iter().enumerate().filter(|(_, p)| talks(p)) {
        all.push(delivery(p, if many { format!("USB Power Delivery · {}", port_name(i)) } else { "USB Power Delivery".into() }));
    }
    if c.ports.len() > 1 || c.ports.len() == 1 && c.charger().is_none() {
        let mut g = Group::new(tr("USB-C ports"));
        for (i, p) in c.ports.iter().enumerate() {
            let (name, tone) = partner(p);
            // What it gives away; what comes in is above
            let mw = p.most().filter(|_| !p.takes && p.partner != Partner::Nothing);
            g.toned(port_name(i), mw.map_or(name.to_string(), |mw| format!("{name} · {}", amount(mw, 1, "W"))), tone);
        }
        all.push(g);
    }
    all
}
fn cell(st: &State, title: String, c: &Cell) -> Group {
    let mut g = Group::new(title);
    let charging = st.battery.is_some_and(|b| b.charging);
    match c.flow {
        Some(w) if w > 0 || w == 0 && charging => g.fact(tr("Charging with"), amount(w as u32, 1, "W")),
        Some(w) if w < 0 => g.fact(tr("Uses now"), amount(w.unsigned_abs(), 1, "W")),
        // Full, and the charger does all the work
        _ => {}
    }
    let of = |v: Option<u32>, all: Option<u32>| match (v, all) {
        (Some(v), Some(all)) if !c.relative => Some(format!("{} / {}", thousandth(v, 1), amount(all, 1, "Wh"))),
        _ => None,
    };
    if let Some(s) = of(c.left, c.full) {
        g.fact(tr("Charge"), s);
    }
    if let Some(h) = c.health() {
        g.fact(tr("Health"), [Some(percent(h)), of(c.full, c.designed)].into_iter().flatten().collect::<Vec<_>>().join(" · "));
    }
    if let Some(n) = c.cycles {
        g.fact(tr("Charge cycles"), n.to_string());
    }
    if let Some(mv) = c.millivolts {
        g.fact(tr("Voltage"), amount(mv, 2, "V"));
    }
    if let Some(t) = c.temperature {
        g.fact(tr("Temperature"), temperature(st, t));
    }
    // Some makers write their name into both
    let maker = Some(c.maker.as_str()).filter(|m| !c.model.to_lowercase().starts_with(&m.to_lowercase()));
    let model = [maker, Some(&c.model)].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let model: Vec<_> = [model.as_str(), &c.kind].into_iter().filter(|s| !s.is_empty()).collect();
    if !model.is_empty() {
        g.fact(tr("Model"), model.join(" · "));
    }
    if let Some(d) = c.made {
        g.fact(tr("Made"), st.month_year(d));
    }
    g
}
/// what both sides have agreed on, and what else there would have been
fn delivery(p: &Port, title: String) -> Group {
    let mut g = Group::new(title);
    if let Some(c) = p.contract {
        g.fact(tr("Agreed on"), [amount(c.mv, 2, "V"), amount(c.ma, 2, "A"), amount(c.mw(), 1, "W")].join(" · "));
    }
    let role = p.host.map(|h| if h { tr("Host") } else { tr("Device") });
    g.fact(tr("Role"), [Some(if p.takes { tr("Takes power") } else { tr("Gives power") }), role].into_iter().flatten().collect::<Vec<_>>().join(" · "));
    let used = p.contract.map(|c| c.at);
    g.offers = p.offers.iter().enumerate().filter(|(_, o)| o.mw > 0).map(|(i, o)| (*o, used == Some(i))).collect();
    g
}
fn partner(p: &Port) -> (&'static str, Tone) {
    match p.partner {
        Partner::Nothing => (tr("Nothing connected"), Tone::Faint),
        // Power banks take either side
        _ if p.takes => (tr("Charger"), Tone::Plain),
        Partner::Device => (tr("Device"), Tone::Plain),
        Partner::Host => (tr("Computer"), Tone::Plain),
        Partner::Cable => (tr("Only a cable"), Tone::Faint),
        Partner::Headphones => (tr("Headphones"), Tone::Plain),
        Partner::Debug => (tr("Accessory"), Tone::Plain),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::charge::{Charge, Contract};
    use smooth_platform::power::Battery;

    fn state(plugged: bool, cells: Vec<Cell>, ports: Vec<Port>) -> State {
        let mut st = crate::ui::tests::state();
        st.battery = Some(Battery { percent: 60, charging: plugged, plugged, saver: false, minutes: None });
        st.charge = Charge { cells, ports };
        st
    }
    fn old() -> Cell {
        Cell {
            maker: "Acme".into(),
            model: "A1".into(),
            kind: "Li-ion".into(),
            designed: Some(50000),
            full: Some(45000),
            left: Some(27000),
            cycles: Some(310),
            millivolts: Some(11520),
            flow: Some(-8240),
            ..Default::default()
        }
    }
    fn charger() -> Port {
        let offers = vec![Offer::read(100 << 10 | 300), Offer::read(400 << 10 | 225)];
        Port { partner: Partner::Host, takes: true, host: Some(false), contract: Contract::read(2 << 28 | 200 << 10, &offers), offers, pace: Some(Pace::Slow), ..Default::default() }
    }
    fn said(all: &[Fact]) -> Vec<String> {
        all.iter().map(|(what, is, _)| format!("{what}: {is}")).collect()
    }
    fn lines(g: &Group) -> Vec<String> {
        said(&g.facts)
    }

    #[test]
    fn a_battery_tells_what_it_knows() {
        let all = battery(&state(false, vec![old()], vec![]));
        assert_eq!(all.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["", "Charger"]);
        assert_eq!(lines(&all[0]), ["Uses now: 8.2 W", "Charge: 27 / 45 Wh", "Health: 90% · 45 / 50 Wh", "Charge cycles: 310", "Voltage: 11.52 V", "Model: Acme A1 · Li-ion"]);
        assert_eq!(lines(&all[1]), ["Connection: Nothing connected"]);
        let shares = battery(&state(false, vec![Cell { relative: true, model: "ACME A1".into(), ..old() }], vec![]));
        assert_eq!(lines(&shares[0])[1], "Health: 90%", "its numbers are not watt hours");
        assert_eq!(lines(&shares[0])[4], "Model: ACME A1 · Li-ion");
        let warm = battery(&state(false, vec![Cell { temperature: Some(31.4), ..old() }], vec![]));
        assert_eq!(lines(&warm[0])[5], "Temperature: 31 °C");
        assert_eq!(battery(&state(false, vec![old(), old()], vec![]))[1].title, "Battery 2");
        let mut full = state(true, vec![Cell { flow: Some(0), ..old() }], vec![]);
        assert_eq!(lines(&battery(&full)[0])[0], "Charging with: 0 W", "it waits for its turn");
        full.battery.as_mut().unwrap().charging = false;
        assert_eq!(lines(&battery(&full)[0])[0], "Charge: 27 / 45 Wh");
        assert!(battery(&state(false, vec![Cell::default()], vec![]))[0].facts.is_empty());
    }
    #[test]
    fn a_charger_tells_what_was_agreed_on() {
        let all = battery(&state(true, vec![Cell { flow: Some(17700), ..old() }], vec![Port::default(), charger()]));
        assert_eq!(all.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["", "Charger", "USB Power Delivery", "USB-C ports"]);
        assert_eq!(lines(&all[0])[0], "Charging with: 17.7 W");
        assert_eq!(lines(&all[1]), ["Connection: USB-C · Port 2", "At most: 45 W", "Speed: Slow"]);
        assert_eq!(lines(&all[2]), ["Agreed on: 20 V · 2 A · 40 W", "Role: Takes power · Device"]);
        assert_eq!(all[2].offers.iter().map(|o| (volts(&o.0), o.1)).collect::<Vec<_>>(), [("5 V".into(), false), ("20 V".into(), true)]);
        assert_eq!(lines(&all[3]), ["Port 1: Nothing connected", "Port 2: Charger"]);
    }
    #[test]
    fn a_plug_of_its_own_tells_nothing() {
        let all = battery(&state(true, vec![old()], vec![Port { partner: Partner::Device, plain: 3000, ..Default::default() }]));
        assert_eq!(lines(&all[1]), ["Connection: Power adapter", "At most: Unknown"]);
        assert_eq!(lines(&all[2]), ["Port 1: Device · 15 W"]);
        assert_eq!(battery(&state(true, vec![], vec![charger()])).len(), 2, "the only port is the charger's");
    }
    #[test]
    fn a_range_of_voltages_is_one_offer() {
        assert_eq!(volts(&Offer::read(3 << 30 | 210 << 17 | 33 << 8 | 60)), "3.3–21 V");
    }
    #[test]
    fn a_page_is_as_high_as_what_it_tells() {
        let mut g = Group::new("x");
        assert_eq!(height(&[g.clone(), g.clone()]), 2.0 * TITLE);
        g.fact("a", "b");
        let one = height(&[g.clone()]);
        assert_eq!(height(&[Group { title: String::new(), ..g.clone() }]), one - TITLE);
        g.beside = g.facts.clone();
        assert_eq!(height(&[g.clone()]), one, "the second column has room");
        assert_eq!(height(&[Group { beside: vec![Fact::default(); 3], ..g.clone() }]), one + 2.0 * FACT);
        g.offers = vec![(Offer::read(1), false); 4];
        assert_eq!(height(&[g.clone()]), one + TILE + GAP);
        g.offers.push((Offer::read(1), false));
        assert_eq!(height(&[g]), one + 2.0 * (TILE + GAP));
    }
    #[test]
    fn a_page_ends_where_its_last_fact_does() {
        use crate::ui::tests::{screen, state, Easel};
        let (easel, st) = (Easel::new(), state());
        let mut g = Group::new("Tower");
        (g.note, g.beside) = ("Near".into(), vec![("RSRP".into(), "-80 dBm".into(), Tone::Plain)]);
        g.fact("Bandwidth", "20 MHz");
        let all = [g.clone(), Group { title: String::new(), beside: vec![], ..g }, Group::new("Nothing")];
        let out = easel.draw(&st, screen(1080.0), (352.0, height(&all)), |ui| {
            let a = ui.p.area();
            draw(ui, a, &all)
        });
        let read: Vec<_> = out.spots.iter().map(|s| (s.label.as_str(), s.r.bottom())).collect();
        let first = TITLE + 2.0 * EDGE + FACT;
        assert_eq!(read, [("Tower. Near. Bandwidth: 20 MHz, RSRP: -80 dBm", first), ("Near. Bandwidth: 20 MHz", height(&all) - TITLE - GAP)]);
    }
}
