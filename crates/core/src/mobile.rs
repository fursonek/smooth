//! what to show of a modem, out of the many connections Windows keeps for it

/// one connection as Windows describes it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// names of the network, some of them empty
    pub names: Vec<String>,
    /// number of the provider (the same on every connection of one SIM)
    pub provider: String,
    pub registered: bool,
    pub roaming: bool,
    /// bits of the data class (`WwanDataClass`)
    pub class: u32,
    /// 0–5 (None: unknown)
    pub bars: Option<u8>,
    /// carries data
    pub connected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mobile {
    /// the radio is on
    pub on: bool,
    /// name of the provider (empty: no network, or it does not say)
    pub name: String,
    /// `LTE`, `5G` (empty: unknown)
    pub kind: &'static str,
    /// 0–5
    pub bars: u8,
    pub registered: bool,
    pub roaming: bool,
    pub connected: bool,
    /// the computer goes online through it
    pub used: bool,
}

/// name people know a technology by, the newest one first
fn kind(class: u32) -> &'static str {
    match class {
        c if c & 0xc0 != 0 => "5G",
        c if c & 0x20 != 0 => "LTE",
        c if c & 0x7c != 0 || c & 0x7e_0000 != 0 => "3G",
        c if c & 0x3 != 0 || c & 0x1_0000 != 0 => "2G",
        _ => "",
    }
}

/// sums up all connections of the modem (`used`: the one the computer goes online with is among them)
pub fn sum_up(on: bool, used: bool, lines: &[Line]) -> Mobile {
    // The connection in use knows best, but it is often the one without a name
    let Some(best) = lines.iter().filter(|l| on && (l.registered || l.connected)).max_by_key(|l| (l.connected, l.bars)) else {
        return Mobile { on, ..Default::default() };
    };
    let named = |l: &&Line| l.provider == best.provider && l.names.iter().any(|n| !n.is_empty());
    let name = [best].into_iter().chain(lines).find(named).and_then(|l| l.names.iter().find(|n| !n.is_empty()));
    Mobile {
        on,
        name: name.cloned().unwrap_or_default(),
        kind: kind(best.class),
        bars: best.bars.unwrap_or(0).min(5),
        registered: true,
        roaming: best.roaming,
        connected: best.connected,
        used: used && best.connected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(name: &str, provider: &str, connected: bool) -> Line {
        Line { names: vec![name.into()], provider: provider.into(), registered: true, class: 0x20, bars: Some(3), connected, ..Default::default() }
    }

    #[test]
    fn the_connection_in_use_takes_its_name_from_the_others() {
        let all = [line("Old Telecom", "00102", false), line("", "00101", true), line("New Telecom", "00101", false)];
        let m = sum_up(true, true, &all);
        assert_eq!((m.name.as_str(), m.kind, m.bars, m.connected, m.used), ("New Telecom", "LTE", 3, true, true));
        assert!(!sum_up(true, false, &all).used, "connected, but Wi-Fi is preferred");
        assert_eq!(sum_up(true, true, &all[1..2]).name, "", "nobody knows the name");
    }
    #[test]
    fn nothing_is_left_of_a_network_when_the_radio_is_off() {
        assert_eq!(sum_up(false, false, &[line("Telecom", "00101", true)]), Mobile::default());
        let searching = Line { registered: false, ..line("Telecom", "00101", false) };
        assert_eq!(sum_up(true, false, &[searching]), Mobile { on: true, ..Default::default() });
        assert_eq!(sum_up(true, false, &[]), Mobile { on: true, ..Default::default() });
    }
    #[test]
    fn technologies_go_by_their_common_name() {
        // GPRS, EDGE, UMTS, HSPA, LTE, 5G on LTE, 5G, CDMA, EV-DO
        let all = [1, 2, 4, 0x18, 0x20, 0x40, 0x80, 0x1_0000, 0x2_0000];
        assert_eq!(all.map(kind), ["2G", "2G", "3G", "3G", "LTE", "5G", "5G", "2G", "3G"]);
        assert_eq!((kind(0x24), kind(0)), ("LTE", ""));
    }
}
