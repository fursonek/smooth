//! What the modem knows about the network it is in, as facts for quick settings.
use super::details::Group;
use crate::state::State;
use crate::ui::tenths;
use smooth_core::cellular::{Carrier, Role};
use smooth_core::i18n::{decimal_comma, tr};

/// the addresses, and all carriers with how well they are heard
pub fn facts(st: &State) -> Vec<Group> {
    let c = &st.cellular;
    let mut own = Group::default();
    for a in &c.addresses {
        own.fact(if a.is_ipv4() { "IPv4" } else { "IPv6" }, a.to_string());
    }
    if !c.access_point.is_empty() {
        own.fact("APN", &c.access_point);
    }
    [own].into_iter().filter(|g| !g.facts.is_empty()).chain(c.carriers.iter().map(carrier)).collect()
}
fn carrier(c: &Carrier) -> Group {
    let name = match c.band {
        _ if c.nr => "5G".into(),
        Some(n) => format!("LTE B{n}"),
        None => "LTE".into(),
    };
    let mut g = Group::new(c.mhz.map_or(name.clone(), |n| format!("{name} · {n} {}", tr("MHz"))));
    g.note = match c.role {
        Role::Main => tr("Primary").into(),
        Role::Active => tr("Active").into(),
        Role::Waiting => tr("Standby").into(),
    };
    match c.cell {
        Some(id) if c.nr => g.fact("NCI", id.to_string()),
        Some(id) => {
            g.fact("CI", id.to_string());
            // The mast, and which of its cells it is
            g.fact("eNB:CID", format!("{}:{}", id >> 8, id & 0xff));
        }
        None => {}
    }
    if let Some(n) = c.area {
        g.fact("TAC", n.to_string());
    }
    if let Some(n) = c.pci {
        g.fact("PCI", n.to_string());
    }
    if let Some(n) = c.channel {
        let channel = (if c.nr { "NR-ARFCN" } else { "EARFCN" }.into(), n.to_string());
        // Where there is room for it
        if c.cell.is_some() { &mut g.beside } else { &mut g.facts }.push(channel);
    }
    if let Some(w) = c.width {
        g.fact(tr("Bandwidth"), format!("{} {}", tenths(w.into()), tr("MHz")));
    }
    for (what, level, unit) in [("RSSI", c.rssi, "dBm"), ("RSRP", c.rsrp, "dBm"), ("RSRQ", c.rsrq, "dB"), ("SNR", c.snr, "dB")] {
        if let Some(v) = level {
            let s = if unit == "dB" { format!("{v:.1}") } else { format!("{v:.0}") };
            let s = if decimal_comma() { s.replace('.', ",") } else { s };
            g.beside.push((what.into(), format!("{s} {}", tr(unit))));
        }
    }
    if let Some(t) = c.advance {
        g.beside.push(("TA".into(), format!("{t} {}", tr("µs"))));
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(all: &[(String, String)]) -> Vec<String> {
        all.iter().map(|(what, is)| format!("{what}: {is}")).collect()
    }

    #[test]
    fn a_carrier_tells_where_it_is_and_how_well_it_is_heard() {
        let main = Carrier {
            width: Some(20.0),
            pci: Some(101),
            cell: Some(66051 << 8 | 13),
            area: Some(4660),
            rssi: Some(-39.4),
            rsrp: Some(-66.1),
            rsrq: Some(-9.5),
            snr: Some(16.0),
            advance: Some(2),
            ..Carrier::lte(1300)
        };
        let g = carrier(&main);
        assert_eq!((g.title.as_str(), g.note.as_str()), ("LTE B3 · 1800 MHz", "Primary"));
        assert_eq!(said(&g.facts), ["CI: 16909069", "eNB:CID: 66051:13", "TAC: 4660", "PCI: 101", "Bandwidth: 20 MHz"]);
        assert_eq!(said(&g.beside), ["EARFCN: 1300", "RSSI: -39 dBm", "RSRP: -66 dBm", "RSRQ: -9.5 dB", "SNR: 16.0 dB", "TA: 2 µs"]);
        let g = carrier(&Carrier { role: Role::Waiting, width: Some(1.4), pci: Some(101), rsrp: Some(-75.5), ..Carrier::lte(2850) });
        assert_eq!((g.title.as_str(), g.note.as_str()), ("LTE B7 · 2600 MHz", "Standby"));
        assert_eq!((said(&g.facts), said(&g.beside)), (vec!["PCI: 101".into(), "EARFCN: 2850".into(), "Bandwidth: 1.4 MHz".into()], vec!["RSRP: -76 dBm".into()]));
        let g = carrier(&Carrier { role: Role::Active, cell: Some(16909069), ..Carrier::nr(633984) });
        assert_eq!((g.title.as_str(), g.note.as_str()), ("5G · 3510 MHz", "Active"));
        assert_eq!((said(&g.facts), said(&g.beside)), (vec!["NCI: 16909069".into()], vec!["NR-ARFCN: 633984".into()]));
        assert_eq!(carrier(&Carrier::default()).title, "LTE", "nothing is known but this");
    }
    #[test]
    fn a_mobile_network_begins_with_the_addresses() {
        let mut st = crate::ui::tests::state();
        assert_eq!(facts(&st), [], "nobody has looked yet");
        st.cellular.carriers = vec![Carrier::lte(1300), Carrier::lte(2850)];
        assert_eq!(facts(&st).iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["LTE B3 · 1800 MHz", "LTE B7 · 2600 MHz"]);
        st.cellular.addresses = ["192.0.2.17", "2001:db8::3f28"].map(|a| a.parse().unwrap()).into();
        st.cellular.access_point = "internet".into();
        let all = facts(&st);
        assert_eq!((all.len(), said(&all[0].facts)), (3, vec!["IPv4: 192.0.2.17".into(), "IPv6: 2001:db8::3f28".into(), "APN: internet".into()]));
    }
}
