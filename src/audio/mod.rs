//! Audio outputs and volume, with one backend per OS.
//!
//! Every backend offers: `output_devices`, `default_output`,
//! `set_default_output`, `volume`, `set_volume`, `create_multi_output`,
//! `destroy_aggregate`, `devices_with_uid_prefix` and the `CAN_SHARE`
//! constant (whether the OS can play one stream on several outputs).

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "windows")]
pub mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

/// Identifies an output while it is present (it may change after a reconnect;
/// `OutputDevice::uid` doesn't). `0` means "none".
pub type DeviceId = u32;
pub const UNKNOWN: DeviceId = 0;

/// How an output is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(dead_code)] // not every OS reports every kind
pub enum Transport {
    Bluetooth,
    BuiltIn,
    Usb,
    Hdmi,
    DisplayPort,
    AirPlay,
    Thunderbolt,
    Virtual,
    /// A device that plays on several others (PodBoost Share).
    Aggregate,
    #[default]
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutputDevice {
    pub id: DeviceId,
    pub name: String,
    /// Persistent identifier (survives reconnects, unlike `id`).
    pub uid: String,
    pub transport: Transport,
}

impl OutputDevice {
    pub fn is_bluetooth(&self) -> bool {
        self.transport == Transport::Bluetooth
    }

    /// Short description of how the device is connected.
    pub fn kind(&self) -> &'static str {
        match self.transport {
            Transport::Bluetooth => "Bluetooth",
            Transport::BuiltIn => "Built-in",
            Transport::Usb => "USB",
            Transport::Hdmi => "HDMI",
            Transport::DisplayPort => "DisplayPort",
            Transport::AirPlay => "AirPlay",
            Transport::Thunderbolt => "Thunderbolt",
            Transport::Virtual => "Virtual",
            Transport::Aggregate => "Multi-output",
            Transport::Other => "Audio device",
        }
    }
}
