//! AirPods access through IOBluetooth (Objective-C, via objc2).
//!
//! Per-bud battery and noise control use *private* `IOBluetoothDevice`
//! methods (`batteryPercentLeft`, `listeningMode`, `setListeningMode:` …).
//! Every call is guarded by `respondsToSelector:`, so if Apple removes one
//! of them the app just loses that feature instead of crashing.

use std::collections::HashMap;
use std::ffi::{CStr, c_char};
use std::process::Command;

use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::NSString;

#[link(name = "IOBluetooth", kind = "framework")]
unsafe extern "C" {
    fn IOBluetoothPreferenceGetControllerPowerState() -> i32;
}

/// `true` if the Mac's Bluetooth is on.
pub fn bluetooth_powered() -> bool {
    unsafe { IOBluetoothPreferenceGetControllerPowerState() != 0 }
}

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

    fn from_u8(v: u8) -> Option<Self> {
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
    pub mode_raw: Option<u8>,
    pub supports_anc: bool,
    pub supports_adaptive: bool,
    pub product_id: Option<u32>,
    /// Firmware of the buds and of the case (e.g. "9B47").
    pub firmware: Option<String>,
    pub case_firmware: Option<String>,
}

impl Pod {
    /// Does this audio output name belong to these headphones?
    pub fn matches_output(&self, output_name: &str) -> bool {
        output_name == self.name
            || output_name.starts_with(&self.name)
            || self.name.starts_with(output_name)
    }

    /// Lowest level among the buds (used in the header and window title).
    pub fn min_level(&self) -> Option<u8> {
        [self.left, self.right, self.single].into_iter().flatten().min()
    }
}

/// Data `system_profiler` keeps even while the headphones are disconnected.
#[derive(Clone, Debug, Default)]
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

/// Apple product IDs with Adaptive mode: AirPods Pro 2 (Lightning and
/// USB-C), AirPods Pro 3 and AirPods 4 with Active Noise Cancellation.
const ADAPTIVE_PRODUCT_IDS: [u32; 4] = [0x2014, 0x2024, 0x2027, 0x201B];

fn normalize_address(s: &str) -> String {
    s.trim().to_uppercase().replace('-', ":")
}

fn ns_to_string(obj: *mut AnyObject) -> Option<String> {
    if obj.is_null() {
        return None;
    }
    unsafe {
        let c: *const c_char = msg_send![obj, UTF8String];
        if c.is_null() {
            return None;
        }
        Some(CStr::from_ptr(c).to_string_lossy().into_owned())
    }
}

fn responds(obj: &AnyObject, s: Sel) -> bool {
    unsafe { msg_send![obj, respondsToSelector: s] }
}

fn nonzero(v: u8) -> Option<u8> {
    (v > 0 && v <= 100).then_some(v)
}

fn device_class() -> Option<&'static AnyClass> {
    AnyClass::get(c"IOBluetoothDevice")
}

/// Reads every Apple/Beats headphone paired with this Mac.
pub fn list_pods(profiler: &HashMap<String, ProfilerEntry>) -> Vec<Pod> {
    let Some(cls) = device_class() else { return vec![] };
    autoreleasepool(|_| unsafe {
        let arr: *mut AnyObject = msg_send![cls, pairedDevices];
        if arr.is_null() {
            return vec![];
        }
        let count: usize = msg_send![arr, count];
        let mut pods = Vec::new();
        for i in 0..count {
            let ptr: *mut AnyObject = msg_send![arr, objectAtIndex: i];
            let Some(dev) = ptr.as_ref() else { continue };
            if let Some(pod) = read_pod(dev, profiler) {
                pods.push(pod);
            }
        }
        // Connected first, then by name.
        pods.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
        pods
    })
}

unsafe fn read_pod(dev: &AnyObject, profiler: &HashMap<String, ProfilerEntry>) -> Option<Pod> {
    unsafe {
        let address = normalize_address(&ns_to_string(msg_send![dev, addressString])?);
        let info = profiler.get(&address).cloned().unwrap_or_default();
        // IOBluetooth may only report the model ("AirPods Pro"); the profiler
        // has the custom name, which is also what the audio output uses.
        let name = info
            .name
            .clone()
            .or_else(|| ns_to_string(msg_send![dev, name]))
            .unwrap_or_else(|| address.clone());

        let apple_audio = responds(dev, sel!(isAdvancedAppleAudioDevice))
            && msg_send![dev, isAdvancedAppleAudioDevice];
        let lname = name.to_lowercase();
        let is_headphone = matches!(info.minor_type.as_deref(), Some("Headphones" | "Headset"));
        let is_pod = lname.contains("airpods")
            || lname.contains("beats")
            || apple_audio
            || (info.vendor_id == Some(0x004C) && is_headphone);
        if !is_pod {
            return None;
        }

        let connected: bool = msg_send![dev, isConnected];
        let mut pod = Pod {
            address,
            name,
            connected,
            supports_adaptive: info.product_id.is_some_and(|p| ADAPTIVE_PRODUCT_IDS.contains(&p)),
            product_id: info.product_id,
            firmware: info.firmware.clone(),
            case_firmware: info.case_firmware.clone(),
            ..Default::default()
        };

        if connected {
            if responds(dev, sel!(batteryPercentLeft)) {
                pod.left = nonzero(msg_send![dev, batteryPercentLeft]);
                pod.right = nonzero(msg_send![dev, batteryPercentRight]);
                pod.case_level = nonzero(msg_send![dev, batteryPercentCase]);
                pod.single = nonzero(msg_send![dev, batteryPercentSingle]);
            }
            if responds(dev, sel!(isANCSupported)) {
                pod.supports_anc = msg_send![dev, isANCSupported];
            }
            if pod.supports_anc && responds(dev, sel!(listeningMode)) {
                let raw: u8 = msg_send![dev, listeningMode];
                pod.mode_raw = Some(raw);
                pod.mode = ListeningMode::from_u8(raw);
            }
        }
        // No live reading: fall back to the last value the system knows.
        pod.left = pod.left.or(info.left);
        pod.right = pod.right.or(info.right);
        pod.case_level = pod.case_level.or(info.case_level);
        if pod.left.is_none() && pod.right.is_none() {
            pod.single = pod.single.or(info.single);
        }
        Some(pod)
    }
}

/// A paired Bluetooth audio device of any brand (headphones, speakers…).
#[derive(Clone, Debug)]
pub struct AudioPeer {
    pub address: String,
    pub name: String,
    pub connected: bool,
}

/// Every paired device whose Bluetooth class is "audio/video".
pub fn paired_audio_devices(profiler: &HashMap<String, ProfilerEntry>) -> Vec<AudioPeer> {
    const MAJOR_AUDIO: u32 = 0x04;
    let Some(cls) = device_class() else { return vec![] };
    autoreleasepool(|_| unsafe {
        let arr: *mut AnyObject = msg_send![cls, pairedDevices];
        if arr.is_null() {
            return vec![];
        }
        let count: usize = msg_send![arr, count];
        let mut peers = Vec::new();
        for i in 0..count {
            let ptr: *mut AnyObject = msg_send![arr, objectAtIndex: i];
            let Some(dev) = ptr.as_ref() else { continue };
            let major: u32 = msg_send![dev, deviceClassMajor];
            if major != MAJOR_AUDIO {
                continue;
            }
            let Some(raw) = ns_to_string(msg_send![dev, addressString]) else { continue };
            let address = normalize_address(&raw);
            let name = profiler
                .get(&address)
                .and_then(|p| p.name.clone())
                .or_else(|| ns_to_string(msg_send![dev, name]))
                .unwrap_or_else(|| address.clone());
            let connected: bool = msg_send![dev, isConnected];
            peers.push(AudioPeer { address, name, connected });
        }
        peers.sort_by(|a, b| a.name.cmp(&b.name));
        peers
    })
}

/// Runs `f` with the `IOBluetoothDevice` for the given address.
fn with_device<R>(address: &str, f: impl FnOnce(&AnyObject) -> R) -> Option<R> {
    let cls = device_class()?;
    autoreleasepool(|_| unsafe {
        let addr = NSString::from_str(&address.replace(':', "-").to_lowercase());
        let ptr: *mut AnyObject = msg_send![cls, deviceWithAddressString: &*addr];
        ptr.as_ref().map(f)
    })
}

/// Connects the headphones. Blocks for a few seconds: call it off the UI thread.
pub fn connect(address: &str) -> Result<(), String> {
    match with_device(address, |dev| unsafe { msg_send![dev, openConnection] }) {
        None => Err("Headphones not found.".into()),
        Some(0i32) => Ok(()),
        Some(code) => Err(format!(
            "Couldn't connect (code {code:#x}). Open the case near the Mac and try again."
        )),
    }
}

pub fn disconnect(address: &str) -> Result<(), String> {
    match with_device(address, |dev| unsafe { msg_send![dev, closeConnection] }) {
        None => Err("Headphones not found.".into()),
        Some(0i32) => Ok(()),
        Some(code) => Err(format!("Couldn't disconnect (code {code:#x}).")),
    }
}

pub fn set_listening_mode(address: &str, mode: ListeningMode) -> Result<(), String> {
    let ok = with_device(address, |dev| unsafe {
        if !responds(dev, sel!(setListeningMode:)) {
            return false;
        }
        let _: () = msg_send![dev, setListeningMode: mode as u8];
        true
    });
    match ok {
        Some(true) => Ok(()),
        Some(false) => Err("This version of macOS doesn't allow changing the noise control mode.".into()),
        None => Err("Headphones not found.".into()),
    }
}

/// Reads battery and model info for every device via `system_profiler`
/// (slow: ~1–2 s, run it on another thread).
pub fn read_profiler() -> HashMap<String, ProfilerEntry> {
    let mut map = HashMap::new();
    let Ok(out) = Command::new("/usr/sbin/system_profiler")
        .args(["SPBluetoothDataType", "-json"])
        .output()
    else {
        return map;
    };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return map;
    };
    let pct = |v: Option<&serde_json::Value>| -> Option<u8> {
        v?.as_str()?.trim_end_matches('%').parse().ok()
    };
    let hex = |v: Option<&serde_json::Value>| -> Option<u32> {
        u32::from_str_radix(v?.as_str()?.trim_start_matches("0x"), 16).ok()
    };
    let Some(sections) = json["SPBluetoothDataType"].as_array() else { return map };
    for section in sections {
        for key in ["device_connected", "device_not_connected"] {
            let Some(list) = section[key].as_array() else { continue };
            for item in list {
                let Some(obj) = item.as_object() else { continue };
                for (name, info) in obj {
                    let Some(addr) = info["device_address"].as_str() else { continue };
                    map.insert(
                        normalize_address(addr),
                        ProfilerEntry {
                            name: Some(name.clone()),
                            left: pct(info.get("device_batteryLevelLeft")),
                            right: pct(info.get("device_batteryLevelRight")),
                            case_level: pct(info.get("device_batteryLevelCase")),
                            single: pct(info.get("device_batteryLevelMain")),
                            product_id: hex(info.get("device_productID")),
                            vendor_id: hex(info.get("device_vendorID")),
                            minor_type: info["device_minorType"].as_str().map(str::to_owned),
                            firmware: info["device_firmwareVersion"].as_str().map(str::to_owned),
                            case_firmware: info["device_caseVersion"].as_str().map(str::to_owned),
                        },
                    );
                }
            }
        }
    }
    map
}
