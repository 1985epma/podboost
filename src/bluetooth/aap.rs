//! AAP, the protocol AirPods and Beats speak on L2CAP channel (PSM) 0x1001.
//! Apple doesn't document it; the packets below come from the open-source
//! LibrePods and MagicPods projects. All messages start with `04 00 04 00`
//! followed by a little-endian opcode.

/// L2CAP channel the headphones listen on.
pub const PSM: u16 = 0x1001;

/// First packet after connecting; without it the headphones stay silent.
pub const HANDSHAKE: [u8; 16] = [0x00, 0x00, 0x04, 0x00, 0x01, 0x00, 0x02, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
/// Turns on the optional features newer firmware hides by default.
pub const SET_FEATURES: [u8; 14] = [0x04, 0x00, 0x04, 0x00, 0x4D, 0x00, 0xD7, 0x00, 0, 0, 0, 0, 0, 0];
/// Asks for battery, noise control and ear detection updates.
pub const REQUEST_NOTIFICATIONS: [u8; 10] = [0x04, 0x00, 0x04, 0x00, 0x0F, 0x00, 0xFF, 0xFF, 0xFF, 0xFF];

const HEADER: [u8; 4] = [0x04, 0x00, 0x04, 0x00];
const OP_BATTERY: u8 = 0x04;
const OP_CONTROL: u8 = 0x09;
/// Control command "listening mode" (values as in `ListeningMode`).
const CONTROL_NOISE: u8 = 0x0D;

/// Packet that switches the listening mode (1 off, 2 ANC, 3 transparency, 4 adaptive).
pub fn set_noise_control(mode: u8) -> [u8; 11] {
    [0x04, 0x00, 0x04, 0x00, OP_CONTROL, 0x00, CONTROL_NOISE, mode, 0x00, 0x00, 0x00]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case_level: Option<u8>,
    /// One-battery headphones (AirPods Max, some Beats).
    pub single: Option<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    Battery(Battery),
    /// Current listening mode.
    NoiseControl(u8),
    Other,
}

pub fn parse(p: &[u8]) -> Message {
    if p.len() < 7 || p[..4] != HEADER {
        return Message::Other;
    }
    match p[4] {
        // 04 00 04 00 04 00 <count> then <count> × [component 01 level status 01]
        OP_BATTERY => {
            let count = p[6] as usize;
            let mut b = Battery::default();
            for entry in p[7..].chunks_exact(5).take(count) {
                let (component, level, status) = (entry[0], entry[2], entry[3]);
                // status: 1 charging, 2 not charging, 4 disconnected
                let level = (status != 0x04 && level <= 100).then_some(level);
                match component {
                    0x01 => b.single = level,
                    0x02 => b.right = level,
                    0x04 => b.left = level,
                    0x08 => b.case_level = level,
                    _ => {}
                }
            }
            Message::Battery(b)
        }
        // 04 00 04 00 09 00 0D <mode> 00 00 00
        OP_CONTROL if p.len() >= 8 && p[6] == CONTROL_NOISE => Message::NoiseControl(p[7]),
        _ => Message::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_battery() {
        // Right 100% charging, left 99% not charging, case 17% not charging.
        let p = [
            0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x03, 0x02, 0x01, 0x64, 0x01, 0x01, 0x04, 0x01, 0x63, 0x02, 0x01, 0x08,
            0x01, 0x11, 0x02, 0x01,
        ];
        let want = Battery { left: Some(99), right: Some(100), case_level: Some(17), single: None };
        assert_eq!(parse(&p), Message::Battery(want));
    }

    #[test]
    fn disconnected_bud_has_no_level() {
        let p = [0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x01, 0x04, 0x01, 0x00, 0x04, 0x01];
        assert_eq!(parse(&p), Message::Battery(Battery::default()));
    }

    #[test]
    fn noise_control_round_trip() {
        let p = set_noise_control(2);
        assert_eq!(parse(&p), Message::NoiseControl(2));
        assert_eq!(parse(&[0x01, 0x02, 0x03]), Message::Other);
    }
}
