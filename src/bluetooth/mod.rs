//! Headphones over Bluetooth: the types the app uses, with one backend per OS.
//!
//! Every backend offers the same functions:
//! `bluetooth_powered`, `list_pods`, `paired_audio_devices`, `connect`,
//! `disconnect`, `set_listening_mode` and `read_profiler`, plus the
//! `NOISE_CONTROL` constant (whether the OS lets apps change the mode).

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

/// Apple's accessory protocol (AAP), spoken over L2CAP on Linux.
#[cfg(any(target_os = "linux", test))]
pub mod aap;
/// Battery levels from the AirPods' Bluetooth LE advertisements (Windows).
#[cfg(any(target_os = "windows", test))]
pub mod apple_ble;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListeningMode {
    Off = 1,
    NoiseCancellation = 2,
    Transparency = 3,
    Adaptive = 4,
}

impl ListeningMode {
    pub const ALL: [ListeningMode; 4] = [
        ListeningMode::Off,
        ListeningMode::NoiseCancellation,
        ListeningMode::Transparency,
        ListeningMode::Adaptive,
    ];

    #[cfg_attr(target_os = "windows", allow(dead_code))] // Windows can't read the mode
    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|m| *m as u8 == v)
    }

    pub fn label(self) -> &'static str {
        match self {
            ListeningMode::Off => "Off",
            ListeningMode::NoiseCancellation => "Noise Cancel",
            ListeningMode::Transparency => "Transparency",
            ListeningMode::Adaptive => "Adaptive",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Pod {
    /// Address formatted as `AA:BB:CC:11:22:33`.
    pub address: String,
    pub name: String,
    pub connected: bool,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case_level: Option<u8>,
    /// Single-battery headphones (e.g. AirPods Max).
    pub single: Option<u8>,
    pub mode: Option<ListeningMode>,
    /// Raw `listeningMode` value (diagnostics).
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    pub mode_raw: Option<u8>,
    pub supports_anc: bool,
    pub supports_adaptive: bool,
    pub product_id: Option<u32>,
    /// Firmware of the buds and of the case (e.g. "9B47"). Only macOS reports it.
    pub firmware: Option<String>,
    pub case_firmware: Option<String>,
}

impl Pod {
    /// Does this audio output name belong to these headphones?
    pub fn matches_output(&self, output_name: &str) -> bool {
        output_name == self.name
            || output_name.starts_with(&self.name)
            || self.name.starts_with(output_name)
            // Windows calls the output "Headphones (AirPods Pro)".
            || output_name.contains(&format!("({})", self.name))
    }

    /// Lowest level among the buds (used in the header and window title).
    pub fn min_level(&self) -> Option<u8> {
        [self.left, self.right, self.single].into_iter().flatten().min()
    }
}

/// Slow-to-read data, gathered off the UI thread now and then (on macOS,
/// what `system_profiler` keeps even while the headphones are disconnected).
#[derive(Clone, Debug, Default)]
#[allow(dead_code)] // not every backend fills every field
pub struct ProfilerEntry {
    /// Name the user gave the device (e.g. "Alex's AirPods Pro").
    pub name: Option<String>,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case_level: Option<u8>,
    pub single: Option<u8>,
    pub product_id: Option<u32>,
    pub vendor_id: Option<u32>,
    pub minor_type: Option<String>,
    pub firmware: Option<String>,
    pub case_firmware: Option<String>,
}

/// A paired Bluetooth audio device of any brand (headphones, speakers…).
#[derive(Clone, Debug)]
pub struct AudioPeer {
    pub address: String,
    pub name: String,
    pub connected: bool,
}

/// Apple's Bluetooth vendor ID.
#[allow(dead_code)]
pub const APPLE_VENDOR_ID: u32 = 0x004C;

/// Apple product IDs with Adaptive mode: AirPods Pro 2 (Lightning and
/// USB-C), AirPods Pro 3 and AirPods 4 with Active Noise Cancellation.
pub const ADAPTIVE_PRODUCT_IDS: [u32; 4] = [0x2014, 0x2024, 0x2027, 0x201B];

/// Apple product IDs with noise cancellation: AirPods Pro (all), AirPods 4
/// with ANC and AirPods Max.
#[allow(dead_code)]
pub const ANC_PRODUCT_IDS: [u32; 7] = [0x200E, 0x2014, 0x2024, 0x2027, 0x201B, 0x200A, 0x201F];

/// Headphones with one battery instead of two buds and a case.
#[allow(dead_code)]
pub const SINGLE_BATTERY_PRODUCT_IDS: [u32; 2] = [0x200A, 0x201F];

pub fn normalize_address(s: &str) -> String {
    s.trim().to_uppercase().replace(['-', '_'], ":")
}

/// Does this name look like Apple or Beats headphones?
#[allow(dead_code)]
pub fn looks_like_pods(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("airpods") || n.contains("beats")
}
