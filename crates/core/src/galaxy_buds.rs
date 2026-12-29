//! Samsung Galaxy Buds3 Pro SPP (RFCOMM) protocol codec.
//!
//! Reference: GalaxyBudsClient (Buds3ProDeviceSpec, SppMessage, ExtendedStatusUpdateDecoder).

pub const SPP_UUID: &str = "2e73a4ad-332d-41fc-90e2-16bef06523f2";
pub const SOM: u8 = 0xFD;
pub const EOM: u8 = 0xDD;

pub const MSG_EXTENDED_STATUS_UPDATED: u8 = 97;
pub const MSG_NOISE_CONTROLS_UPDATE: u8 = 119;
pub const MSG_NOISE_CONTROLS: u8 = 120;
pub const MSG_EQUALIZER: u8 = 134;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum NoiseControl {
    #[default]
    Off = 0,
    Anc = 1,
    Ambient = 2,
    Adaptive = 3,
}

impl NoiseControl {
    pub const ALL: [NoiseControl; 4] = [
        NoiseControl::Off,
        NoiseControl::Anc,
        NoiseControl::Ambient,
        NoiseControl::Adaptive,
    ];

    pub fn from_byte(b: u8) -> Self {
        match b {
            1 => Self::Anc,
            2 => Self::Ambient,
            3 => Self::Adaptive,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum EqPreset {
    #[default]
    Normal = 0,
    BassBoost = 1,
    Soft = 2,
    Dynamic = 3,
    Clear = 4,
    TrebleBoost = 5,
    Custom = 7,
}

impl EqPreset {
    pub const PRESETS: [EqPreset; 6] = [
        EqPreset::Normal,
        EqPreset::BassBoost,
        EqPreset::Soft,
        EqPreset::Dynamic,
        EqPreset::Clear,
        EqPreset::TrebleBoost,
    ];

    pub fn from_byte(b: u8) -> Self {
        match b {
            1 => Self::BassBoost,
            2 => Self::Soft,
            3 => Self::Dynamic,
            4 => Self::Clear,
            5 => Self::TrebleBoost,
            7 => Self::Custom,
            _ => Self::Normal,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BudsState {
    pub connected: bool,
    pub battery_l: Option<u8>,
    pub battery_r: Option<u8>,
    pub battery_case: Option<u8>,
    pub charging_l: bool,
    pub charging_r: bool,
    pub charging_case: bool,
    pub noise_control: NoiseControl,
    pub eq_preset: EqPreset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BudsEvent {
    ExtendedStatus(BudsState),
    NoiseControlChanged(NoiseControl),
}

#[rustfmt::skip]
const CRC16_TAB: [u16; 256] = [
    0, 4129, 8258, 12387, 16516, 20645, 24774, 28903, 33032, 37161, 41290,
    45419, 49548, 53677, 57806, 61935, 4657, 528, 12915, 8786, 21173, 17044, 29431, 25302,
    37689, 33560, 45947, 41818, 54205, 50076, 62463, 58334, 9314, 13379, 1056, 5121, 25830,
    29895, 17572, 21637, 42346, 46411, 34088, 38153, 58862, 62927, 50604, 54669, 13907,
    9842, 5649, 1584, 30423, 26358, 22165, 18100, 46939, 42874, 38681, 34616, 63455, 59390,
    55197, 51132, 18628, 22757, 26758, 30887, 2112, 6241, 10242, 14371, 51660, 55789,
    59790, 63919, 35144, 39273, 43274, 47403, 23285, 19156, 31415, 27286, 6769, 2640,
    14899, 10770, 56317, 52188, 64447, 60318, 39801, 35672, 47931, 43802, 27814, 31879,
    19684, 23749, 11298, 15363, 3168, 7233, 60846, 64911, 52716, 56781, 44330, 48395,
    36200, 40265, 32407, 28342, 24277, 20212, 15891, 11826, 7761, 3696, 65439, 61374,
    57309, 53244, 48923, 44858, 40793, 36728, 37256, 33193, 45514, 41451, 53516, 49453,
    61774, 57711, 4224, 161, 12482, 8419, 20484, 16421, 28742, 24679, 33721, 37784, 41979,
    46042, 49981, 54044, 58239, 62302, 689, 4752, 8947, 13010, 16949, 21012, 25207, 29270,
    46570, 42443, 38312, 34185, 62830, 58703, 54572, 50445, 13538, 9411, 5280, 1153, 29798,
    25671, 21540, 17413, 42971, 47098, 34713, 38840, 59231, 63358, 50973, 55100, 9939,
    14066, 1681, 5808, 26199, 30326, 17941, 22068, 55628, 51565, 63758, 59695, 39368,
    35305, 47498, 43435, 22596, 18533, 30726, 26663, 6336, 2273, 14466, 10403, 52093,
    56156, 60223, 64286, 35833, 39896, 43963, 48026, 19061, 23124, 27191, 31254, 2801,
    6864, 10931, 14994, 64814, 60687, 56684, 52557, 48554, 44427, 40424, 36297, 31782,
    27655, 23652, 19525, 15522, 11395, 7392, 3265, 61215, 65342, 53085, 57212, 44955,
    49082, 36825, 40952, 28183, 32310, 20053, 24180, 11923, 16050, 3793, 7920,
];

pub fn crc16_ccitt(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        let idx = ((crc >> 8) ^ (b as u16)) & 0xFF;
        crc = CRC16_TAB[idx as usize] ^ (crc << 8);
    }
    crc
}

pub fn encode_packet(msg_id: u8, payload: &[u8]) -> Vec<u8> {
    let size = (1 + payload.len() + 2) as u16;
    let mut out = Vec::with_capacity(size as usize + 4);
    out.push(SOM);
    // MsgTypes::Request has bit 0x1000 cleared (only Response sets 0x1000 in SppMessage).
    out.extend_from_slice(&size.to_le_bytes());
    out.push(msg_id);
    out.extend_from_slice(payload);

    let mut crc_in = Vec::with_capacity(1 + payload.len());
    crc_in.push(msg_id);
    crc_in.extend_from_slice(payload);
    let crc = crc16_ccitt(&crc_in);
    out.extend_from_slice(&crc.to_le_bytes());
    out.push(EOM);
    out
}

pub fn encode_set_noise_control(mode: NoiseControl) -> Vec<u8> {
    encode_packet(MSG_NOISE_CONTROLS, &[mode as u8])
}

pub fn encode_set_equalizer(preset: EqPreset) -> Vec<u8> {
    encode_packet(MSG_EQUALIZER, &[preset as u8])
}

/// Decodes as many complete SPP packets as possible from `buf`, leaving incomplete trailing bytes.
pub fn decode_stream(buf: &mut Vec<u8>) -> Vec<BudsEvent> {
    let mut events = Vec::new();
    loop {
        let Some(som_pos) = buf.iter().position(|&b| b == SOM) else {
            buf.clear();
            break;
        };
        if som_pos > 0 {
            buf.drain(..som_pos);
        }
        if buf.len() < 4 {
            break;
        }
        let header = u16::from_le_bytes([buf[1], buf[2]]);
        let size = (header & 0x3FF) as usize;
        let total_len = 1 + 2 + size + 1;
        if size < 3 || total_len > 1024 {
            buf.remove(0);
            continue;
        }
        if buf.len() < total_len {
            break;
        }
        if buf[total_len - 1] != EOM {
            buf.remove(0);
            continue;
        }

        let msg_id = buf[3];
        let payload_len = size - 3;
        let payload = &buf[4..4 + payload_len];
        let crc_lo = buf[4 + payload_len];
        let crc_hi = buf[4 + payload_len + 1];
        let expected_crc = u16::from_le_bytes([crc_lo, crc_hi]);

        let mut crc_in = Vec::with_capacity(1 + payload_len);
        crc_in.push(msg_id);
        crc_in.extend_from_slice(payload);
        let actual_crc = crc16_ccitt(&crc_in);

        if actual_crc == expected_crc {
            if let Some(ev) = parse_message(msg_id, payload) {
                events.push(ev);
            }
            buf.drain(..total_len);
        } else {
            buf.remove(0);
        }
    }
    events
}

fn valid_pct(b: u8) -> Option<u8> {
    (b <= 100).then_some(b)
}

fn parse_message(msg_id: u8, payload: &[u8]) -> Option<BudsEvent> {
    match msg_id {
        MSG_EXTENDED_STATUS_UPDATED if payload.len() >= 13 => {
            let mut state = BudsState {
                connected: true,
                battery_l: valid_pct(payload[2]),
                battery_r: valid_pct(payload[3]),
                battery_case: valid_pct(payload[7]),
                eq_preset: EqPreset::from_byte(payload[9]),
                noise_control: NoiseControl::from_byte(payload[12]),
                ..Default::default()
            };
            if payload.len() > 43 {
                let chg = payload[43];
                state.charging_l = (chg & 0x10) != 0;
                state.charging_r = (chg & 0x04) != 0;
                state.charging_case = (chg & 0x01) != 0;
            }
            Some(BudsEvent::ExtendedStatus(state))
        }
        MSG_NOISE_CONTROLS_UPDATE | MSG_NOISE_CONTROLS if !payload.is_empty() => {
            Some(BudsEvent::NoiseControlChanged(NoiseControl::from_byte(payload[0])))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_noise_control_and_eq() {
        let pkt = encode_set_noise_control(NoiseControl::Anc);
        assert_eq!(pkt[0], SOM);
        assert_eq!(*pkt.last().unwrap(), EOM);

        let mut buf = pkt.clone();
        let evs = decode_stream(&mut buf);
        assert_eq!(evs, vec![BudsEvent::NoiseControlChanged(NoiseControl::Anc)]);
        assert!(buf.is_empty());

        let eq = encode_set_equalizer(EqPreset::Dynamic);
        assert_eq!(eq[3], MSG_EQUALIZER);
        assert_eq!(eq[4], EqPreset::Dynamic as u8);
    }

    #[test]
    fn decode_extended_status() {
        let mut payload = vec![0u8; 45];
        payload[2] = 85;
        payload[3] = 90;
        payload[7] = 60;
        payload[9] = EqPreset::BassBoost as u8;
        payload[12] = NoiseControl::Adaptive as u8;
        payload[43] = 0x10 | 0x01; // L + Case charging

        let mut raw = vec![0x00, 0x11]; // leading garbage
        raw.extend(encode_packet(MSG_EXTENDED_STATUS_UPDATED, &payload));
        let evs = decode_stream(&mut raw);
        assert!(raw.is_empty());
        assert_eq!(
            evs,
            vec![BudsEvent::ExtendedStatus(BudsState {
                connected: true,
                battery_l: Some(85),
                battery_r: Some(90),
                battery_case: Some(60),
                charging_l: true,
                charging_r: false,
                charging_case: true,
                noise_control: NoiseControl::Adaptive,
                eq_preset: EqPreset::BassBoost,
            })]
        );
    }
}

