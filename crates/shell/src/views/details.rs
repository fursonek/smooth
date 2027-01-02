//! What some pages of quick settings tell: facts under headings.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{pair, tr};
use smooth_core::thunderbolt::{Device, Link, Router};
use smooth_core::Rect;

const TITLE: f32 = 28.0;
const FACT: f32 = 27.0;
/// above and below the facts
const EDGE: f32 = 8.0;
const GAP: f32 = 8.0;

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
    pub facts: Vec<Fact>,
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
    fn height(&self) -> f32 {
        let facts = if self.facts.is_empty() { 0.0 } else { EDGE * 2.0 + self.facts.len() as f32 * FACT + GAP };
        let title = if self.title.is_empty() { 0.0 } else { TITLE };
        title + facts
    }
}
pub fn height(all: &[Group]) -> f32 {
    all.iter().map(Group::height).sum()
}

pub fn draw(ui: &mut Ui, mut a: Rect, all: &[Group]) {
    let c = ui.c;
    for g in all {
        if !g.title.is_empty() {
            ui.text(&g.title, a.cut_top(TITLE).inset(4.0, 0.0), 12.5, 600, c.dim);
        }
        if g.facts.is_empty() {
            continue;
        }
        let card = a.cut_top(EDGE * 2.0 + g.facts.len() as f32 * FACT);
        a.cut_top(GAP);
        ui.card(card);
        let mut r = card.inset(14.0, EDGE);
        for (what, is, tone) in &g.facts {
            let mut line = r.cut_top(FACT);
            ui.text(what, line.cut_left(ui.p.measure(what, 13.0, 400) + 12.0), 13.0, 400, c.dim);
            let ink = match tone {
                Tone::Plain => c.text,
                Tone::Faint => c.faint,
                Tone::Warn => c.warn,
            };
            ui.right(is, line, 13.0, 600, ink);
        }
        let title = if g.title.is_empty() { String::new() } else { format!("{}. ", g.title) };
        let all: Vec<_> = g.facts.iter().map(|(what, is, _)| pair(what, is)).collect();
        ui.reading(card, &(title + &all.join(", ")));
    }
}

/// what people call it, if one of the controllers may be called so
pub fn family(st: &State) -> &'static str {
    let all = &st.thunderbolt.controllers;
    if all.is_empty() || all.iter().any(|c| c.name() != "USB4") {
        "Thunderbolt"
    } else {
        "USB4"
    }
}
/// names of the controllers; an older one is only there while something is connected to it
pub fn names(st: &State) -> String {
    let mut all: Vec<_> = st.thunderbolt.controllers.iter().map(|c| c.name()).collect();
    all.dedup();
    if all.is_empty() {
        all.push(family(st));
    }
    all.join(" · ")
}
/// what is connected, or what is wrong
pub fn connected(st: &State) -> (String, Tone) {
    let t = &st.thunderbolt;
    if let Some(n) = t.problem() {
        return (problem(n), Tone::Warn);
    }
    let all: Vec<_> = t.devices().map(device_name).collect();
    match all.as_slice() {
        [] if t.controllers.iter().all(|c| c.router.is_some()) => (tr("Nothing connected").into(), Tone::Faint),
        // Older drivers do not tell
        [] => (tr("Ready").into(), Tone::Faint),
        [one] => (one.clone(), Tone::Plain),
        [one, more @ ..] => (format!("{one} +{}", more.len()), Tone::Plain),
    }
}
/// with the number that people find in Windows and on the web
fn problem(n: u32) -> String {
    tr("Problem (code {})").replace("{}", &n.to_string())
}
/// the controllers for Thunderbolt and USB4, each with its devices
pub fn thunderbolt(st: &State) -> Vec<Group> {
    let t = &st.thunderbolt;
    let mut all = vec![];
    for (i, c) in t.controllers.iter().enumerate() {
        let several = t.controllers.len() > 1;
        let mut g = Group::new(if several { format!("{} · {}", tr("Controller {}").replace("{}", &(i + 1).to_string()), c.name()) } else { String::new() });
        match c.router.iter().map(|r| r.problem).chain([c.problem]).find(|n| *n > 0) {
            Some(n) => g.toned(tr("Status"), problem(n), Tone::Warn),
            None => g.fact(tr("Status"), tr("Ready")),
        }
        if let Some(r) = &c.router {
            router(&mut g, r);
        }
        if !c.driver.is_empty() {
            g.fact(tr("Driver"), &c.driver);
        }
        if let Some(on) = t.guarded {
            g.fact(tr("Memory access protection"), if on { tr("On") } else { tr("Off") });
        }
        all.push(g);
        for d in &c.devices {
            let mut g = Group::new(device_name(d));
            if d.router.problem > 0 {
                g.toned(tr("Status"), problem(d.router.problem), Tone::Warn);
            }
            if d.computer {
                g.fact(tr("Connection"), tr("Network"));
            }
            if let Some(l) = &d.router.link {
                g.fact(tr("Speed"), speed(l));
            }
            if let Some(o) = d.behind.and_then(|i| c.devices.get(i)) {
                g.fact(tr("Connected to"), device_name(o));
            }
            router(&mut g, &d.router);
            all.push(g);
        }
    }
    all
}
fn router(g: &mut Group, r: &Router) {
    if r.old || r.version.is_some() {
        g.fact(tr("Version"), generation(r));
    }
    let name = r.name();
    if !name.is_empty() && name != g.title {
        g.fact(tr("Model"), name);
    }
    if !r.firmware.is_empty() {
        g.fact(tr("Firmware"), &r.firmware);
    }
    if let Some((used, all)) = r.screens {
        g.fact(tr("Screens"), format!("{used} / {all}"));
    }
}
fn generation(r: &Router) -> String {
    match r.version {
        _ if r.old => "Thunderbolt 3".into(),
        Some((a, b)) => format!("USB4 {a}.{b}"),
        None => "USB4".into(),
    }
}
fn device_name(d: &Device) -> String {
    let name = d.router.name();
    if !name.is_empty() {
        name
    } else if d.computer {
        tr("Computer").into()
    } else {
        generation(&d.router)
    }
}
/// all lanes together, and what they are made of
fn speed(l: &Link) -> String {
    let unit = tr("Gbps");
    if l.down == l.up {
        format!("{} {unit} · {} × {}", l.down * l.lane, l.down, l.lane)
    } else {
        format!("↓ {} · ↑ {} {unit}", l.down * l.lane, l.up * l.lane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_core::thunderbolt::{Controller, Thunderbolt};

    fn lines(g: &Group) -> Vec<String> {
        g.facts.iter().map(|(what, is, _)| format!("{what}: {is}")).collect()
    }
    fn controller(devices: Vec<Device>) -> Controller {
        let own = Router { maker: "INTEL".into(), model: "Gen12".into(), version: Some((1, 0)), firmware: "18.3".into(), screens: Some((1, 2)), ..Default::default() };
        Controller { chip: (0x8086, 0x463e), driver: "Microsoft 10.0".into(), router: Some(own), devices, ..Default::default() }
    }
    fn dock() -> Device {
        let router = Router { maker: "Acme".into(), model: "Dock".into(), version: Some((2, 0)), firmware: "41.2".into(), link: Link::read(2, 8), ..Default::default() };
        Device { router, ..Default::default() }
    }
    fn plugged_in(controllers: Vec<Controller>, guarded: Option<bool>) -> State {
        let mut st = state();
        st.thunderbolt = Thunderbolt { controllers, guarded };
        st
    }
    #[test]
    fn a_controller_tells_what_it_is() {
        let st = plugged_in(vec![controller(vec![])], Some(true));
        let all = thunderbolt(&st);
        assert_eq!((all.len(), all[0].title.as_str()), (1, ""));
        let own = ["Status: Ready", "Version: USB4 1.0", "Model: INTEL Gen12", "Firmware: 18.3", "Screens: 1 / 2", "Driver: Microsoft 10.0", "Memory access protection: On"];
        assert_eq!(lines(&all[0]), own);
        assert_eq!((names(&st).as_str(), connected(&st)), ("Thunderbolt 4", ("Nothing connected".into(), Tone::Faint)));
        let older = Controller { chip: (0x8086, 0x15eb), router: None, ..controller(vec![]) };
        let st = plugged_in(vec![older, Controller { chip: (0x1b21, 0x2425), ..controller(vec![]) }], None);
        let all = thunderbolt(&st);
        assert_eq!(all.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Controller 1 · Thunderbolt 3", "Controller 2 · USB4"]);
        assert_eq!(lines(&all[0]), ["Status: Ready", "Driver: Microsoft 10.0"]);
        assert_eq!((names(&st).as_str(), connected(&st).0.as_str()), ("Thunderbolt 3 · USB4", "Ready"), "nobody knows what is connected to the first one");
    }
    #[test]
    fn a_controller_may_be_gone_while_its_page_is_open() {
        let st = plugged_in(vec![], Some(true));
        assert_eq!((names(&st).as_str(), connected(&st).0.as_str(), thunderbolt(&st).len()), ("Thunderbolt", "Nothing connected", 0));
    }
    #[test]
    fn what_is_connected_tells_how_fast_it_is() {
        let disk = Router { maker: "Acme".into(), old: true, link: Link::read(4, 2), ..Default::default() };
        let nameless = Device { router: Router { version: Some((1, 0)), ..Default::default() }, behind: Some(1), ..Default::default() };
        let st = plugged_in(vec![controller(vec![dock(), Device { router: disk, behind: Some(0), ..Default::default() }, nameless])], None);
        let all = thunderbolt(&st);
        assert_eq!(all[1..].iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["Acme Dock", "Acme", "USB4 1.0"]);
        assert_eq!(lines(&all[1]), ["Speed: ↓ 120 · ↑ 40 Gbps", "Version: USB4 2.0", "Firmware: 41.2"]);
        assert_eq!(lines(&all[2]), ["Speed: 40 Gbps · 2 × 20", "Connected to: Acme Dock", "Version: Thunderbolt 3"]);
        assert_eq!(connected(&st), ("Acme Dock +2".into(), Tone::Plain));
        let st = plugged_in(vec![Controller { chip: (0x1022, 0x162e), ..controller(vec![Device { computer: true, ..Default::default() }]) }], None);
        assert_eq!((thunderbolt(&st)[1].title.as_str(), lines(&thunderbolt(&st)[1])), ("Computer", vec!["Connection: Network".into()]));
        assert_eq!((family(&st), connected(&st).0.as_str()), ("USB4", "Computer"));
    }
    #[test]
    fn a_problem_is_said_where_it_is_and_above() {
        let mut broken = dock();
        broken.router.problem = 43;
        let mut st = plugged_in(vec![controller(vec![broken])], None);
        assert_eq!((lines(&thunderbolt(&st)[0])[0].as_str(), lines(&thunderbolt(&st)[1])[0].as_str()), ("Status: Ready", "Status: Problem (code 43)"));
        assert_eq!(connected(&st), ("Problem (code 43)".into(), Tone::Warn));
        st.thunderbolt.controllers[0].problem = 10;
        assert_eq!(lines(&thunderbolt(&st)[0])[0], "Status: Problem (code 10)");
        assert_eq!(connected(&st).0, "Problem (code 10)");
    }
    #[test]
    fn a_page_is_as_high_as_what_it_tells() {
        let mut g = Group::new("x");
        assert_eq!(height(&[g.clone(), g.clone()]), 2.0 * TITLE);
        g.fact("a", "b");
        let one = height(&[g.clone()]);
        assert_eq!(height(&[Group { title: String::new(), ..g }]), one - TITLE);
    }
    #[test]
    fn a_page_ends_where_its_last_fact_does() {
        let (easel, st) = (Easel::new(), state());
        let mut g = Group::new("Dock");
        g.fact("Version", "USB4 1.0");
        g.fact("Firmware", "41.2");
        let all = [g.clone(), Group { title: String::new(), ..g }, Group::new("Nothing")];
        let out = easel.draw(&st, screen(1080.0), (352.0, height(&all)), |ui| {
            let a = ui.p.area();
            draw(ui, a, &all)
        });
        let read: Vec<_> = out.spots.iter().map(|s| (s.label.as_str(), s.r.bottom())).collect();
        let first = TITLE + 2.0 * EDGE + 2.0 * FACT;
        assert_eq!(read, [("Dock. Version: USB4 1.0, Firmware: 41.2", first), ("Version: USB4 1.0, Firmware: 41.2", height(&all) - TITLE - GAP)]);
    }
}
