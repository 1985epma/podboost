//! Demo mode for README screenshots: fictional devices, no Bluetooth or
//! Core Audio calls, and an automatic tour that saves one PNG per section.
//!
//! `PodBoost --screenshots <dir>` opens the window, scrolls to each card,
//! saves `<dir>/<name>.png` and quits.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui::ColorImage;

use crate::bluetooth::{AudioPeer, ListeningMode, Pod};
use crate::coreaudio::OutputDevice;
use crate::settings::Settings;

/// (file name, card to scroll to).
pub const SHOTS: [(&str, &str); 5] = [
    ("overview", "device"),
    ("share-audio", "share"),
    ("genre-studio", "genre"),
    ("equalizer", "eq"),
    ("firmware", "firmware"),
];

/// Frames to wait after scrolling before taking the picture.
const SETTLE_FRAMES: u32 = 10;

pub struct Shots {
    pub dir: PathBuf,
    pub index: usize,
    pub frame: u32,
    requested: bool,
    pending: Arc<Mutex<Option<Arc<ColorImage>>>>,
}

pub enum Step {
    /// Keep rendering.
    Wait,
    /// Ask the integration for a screenshot.
    Capture(Arc<Mutex<Option<Arc<ColorImage>>>>),
    /// All pictures saved.
    Finished,
}

impl Shots {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, index: 0, frame: 0, requested: false, pending: Arc::default() }
    }

    /// Card the current shot scrolls to, while it is still settling.
    pub fn scroll_target(&self) -> Option<&'static str> {
        SHOTS.get(self.index).filter(|_| self.frame <= 4).map(|s| s.1)
    }

    /// Advances one frame: saves a finished picture or asks for the next one.
    pub fn step(&mut self) -> Step {
        let image = self.pending.lock().unwrap().take();
        if let Some(image) = image {
            let path = self.dir.join(format!("{}.png", SHOTS[self.index].0));
            match save_png(&path, &image) {
                Ok(()) => println!("saved {} ({}×{})", path.display(), image.width(), image.height()),
                Err(e) => eprintln!("couldn't save {}: {e}", path.display()),
            }
            self.index += 1;
            self.frame = 0;
            self.requested = false;
            return if self.index >= SHOTS.len() { Step::Finished } else { Step::Wait };
        }
        self.frame += 1;
        if !self.requested && self.frame >= SETTLE_FRAMES {
            self.requested = true;
            return Step::Capture(self.pending.clone());
        }
        Step::Wait
    }
}

fn save_png(path: &Path, image: &ColorImage) -> Result<(), String> {
    let file = File::create(path).map_err(|e| e.to_string())?;
    let [w, h] = image.resolution();
    let mut encoder = png::Encoder::new(BufWriter::new(file), w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    writer.write_image_data(&data).map_err(|e| e.to_string())
}

fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

pub fn pods() -> Vec<Pod> {
    vec![
        Pod {
            address: "00:00:00:00:00:01".into(),
            name: "AirPods Pro".into(),
            connected: true,
            left: Some(82),
            right: Some(79),
            case_level: Some(56),
            mode: Some(ListeningMode::Adaptive),
            supports_anc: true,
            supports_adaptive: true,
            product_id: Some(0x2024),
            firmware: Some("9A350".into()),
            case_firmware: Some("9A350".into()),
            ..Default::default()
        },
        Pod {
            address: "00:00:00:00:00:02".into(),
            name: "Beats Studio Pro".into(),
            single: Some(64),
            supports_anc: true,
            ..Default::default()
        },
    ]
}

pub fn outputs() -> Vec<OutputDevice> {
    let out = |id, name: &str, uid: &str, t: &[u8; 4]| OutputDevice {
        id,
        name: name.into(),
        uid: uid.into(),
        transport: fourcc(t),
    };
    vec![
        out(1, "AirPods Pro", "demo-airpods", b"blue"),
        out(2, "JBL Tune 770NC", "demo-jbl", b"blue"),
        out(3, "MacBook Pro Speakers", "demo-speakers", b"bltn"),
        out(4, "Studio Display Speakers", "demo-display", b"usb "),
    ]
}

/// Picked in the Share Audio card.
pub fn share_pick() -> Vec<String> {
    vec!["demo-airpods".into(), "demo-jbl".into()]
}

pub fn peers() -> Vec<AudioPeer> {
    let peer = |address: &str, name: &str| AudioPeer { address: address.into(), name: name.into(), connected: false };
    vec![peer("00:00:00:00:00:02", "Beats Studio Pro"), peer("00:00:00:00:00:03", "Sony WH-1000XM5")]
}

pub fn firmware_list() -> HashMap<String, String> {
    HashMap::from([("AirPods Pro 2 with MagSafe Charging Case (USB-C)".to_owned(), "9B47".to_owned())])
}

pub fn settings() -> Settings {
    let preset = &crate::eq::GENRES[0].presets[0];
    Settings {
        gains: preset.gains,
        boost: preset.boost,
        preset: preset.name.to_owned(),
        eq_enabled: true,
        alerts: true,
        threshold: 20,
        selected: Some("00:00:00:00:00:01".into()),
        genre: 0,
        firmware_seen: HashMap::new(),
    }
}
