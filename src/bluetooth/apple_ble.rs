//! AirPods and Beats broadcast a "proximity pairing" message over Bluetooth
//! LE (Apple manufacturer data, type 0x07) with the model and battery levels
//! in steps of 10%. Windows has no other way to read the buds' batteries.
//!
//! Layout (bytes after Apple's company ID 0x004C):
//!   0 type 0x07 · 1 length · 2 prefix · 3-4 model (little-endian)
//!   5 status (bit 5 set: left bud is the "primary") · 6 bud levels (nibbles)
//!   7 charging flags (high nibble) and case level (low nibble)
//!
//! The broadcast uses a random address, so it can't be tied to a paired
//! device for sure: the model and signal strength pick the most likely one.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advert {
    pub model: u32,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case_level: Option<u8>,
    pub single: Option<u8>,
}

/// Nibble level: 0–10 in tens of percent, 15 means unknown.
fn level(n: u8) -> Option<u8> {
    (n <= 10).then_some(n * 10)
}

/// `data`: manufacturer data for company 0x004C, without the company ID.
pub fn parse(data: &[u8]) -> Option<Advert> {
    if data.len() < 8 || data[0] != 0x07 {
        return None;
    }
    let model = u32::from(data[3]) | u32::from(data[4]) << 8;
    let flipped = data[5] & 0x20 == 0;
    let (hi, lo) = (data[6] >> 4, data[6] & 0x0F);
    let (left, right) = if flipped { (level(lo), level(hi)) } else { (level(hi), level(lo)) };
    let case_level = level(data[7] & 0x0F);
    let mut ad = Advert { model, left, right, case_level, single: None };
    if super::SINGLE_BATTERY_PRODUCT_IDS.contains(&model) {
        ad = Advert { model, left: None, right: None, case_level: None, single: left.or(right) };
    }
    Some(ad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_airpods_pro_2() {
        // model 0x2014, primary left, buds 80/70%, case 50%.
        let data = [0x07, 0x19, 0x01, 0x14, 0x20, 0x2B, 0x87, 0x05, 0x00];
        let ad = parse(&data).unwrap();
        assert_eq!(ad, Advert { model: 0x2014, left: Some(80), right: Some(70), case_level: Some(50), single: None });
    }

    #[test]
    fn flipped_and_unknown_levels() {
        let data = [0x07, 0x19, 0x01, 0x0E, 0x20, 0x0B, 0x9F, 0x0F, 0x00];
        let ad = parse(&data).unwrap();
        assert_eq!((ad.model, ad.left, ad.right, ad.case_level), (0x200E, None, Some(90), None));
    }

    #[test]
    fn ignores_other_messages() {
        assert_eq!(parse(&[0x10, 0x05, 0x01, 0x18, 0x00, 0x00, 0x00, 0x00]), None);
        assert_eq!(parse(&[0x07, 0x19]), None);
    }
}
