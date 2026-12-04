//! Windows backend.
//!
//! - Paired devices: WinRT (`Windows.Devices.Bluetooth`), read every few
//!   seconds on a background thread into a cache the UI reads instantly.
//!   Vendor and product IDs come from the device's PnP IDs (`BTHENUM\…_VID&…_PID&…`).
//! - Battery: Windows doesn't expose the buds' levels, so PodBoost listens to
//!   the AirPods' Bluetooth LE "proximity pairing" broadcasts (`apple_ble`).
//! - Connect/disconnect: the Bluetooth audio driver's "one-shot" reconnect
//!   and disconnect requests (the same trick ToothTray uses), with Settings
//!   as the fallback.
//! - Noise control needs Apple's AAP protocol, which Windows doesn't let apps speak.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};

use ::windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementWatcherStatus,
    BluetoothLEScanningMode,
};
use ::windows::Devices::Bluetooth::{BluetoothAdapter, BluetoothConnectionStatus, BluetoothDevice, BluetoothMajorClass};
use ::windows::Devices::Enumeration::DeviceInformation;
use ::windows::Devices::Radios::RadioState;
use ::windows::Foundation::TypedEventHandler;
use ::windows::Storage::Streams::DataReader;
use ::windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_Get_Device_ID_List_SizeW, CM_Get_Device_ID_ListW, CR_SUCCESS,
};
use ::windows::Win32::Media::Audio::{IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IPart};
use ::windows::Win32::Media::KernelStreaming::{
    IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_TYPE_GET,
};
use ::windows::Win32::System::Com::CLSCTX_ALL;
use ::windows::core::{GUID, HSTRING, Interface, Ref, w};

use super::apple_ble::{self, Advert};
use super::{
    ADAPTIVE_PRODUCT_IDS, ANC_PRODUCT_IDS, APPLE_VENDOR_ID, AudioPeer, ListeningMode, Pod, ProfilerEntry,
    looks_like_pods,
};
use crate::audio::windows as wasapi;

/// Windows can't send Apple's AAP commands, so the mode can't be changed.
pub const NOISE_CONTROL: bool = false;

/// How often the paired devices are read again.
const POLL_EVERY: Duration = Duration::from_secs(3);
/// Battery broadcasts older than this are ignored.
const ADVERT_MAX_AGE: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------- paired devices

#[derive(Clone, Debug)]
struct Paired {
    address: String,
    name: String,
    connected: bool,
    /// Class of device says audio/video (headphones, speakers…).
    audio: bool,
    vendor: Option<u32>,
    product: Option<u32>,
}

struct Cache {
    powered: Option<bool>,
    devices: Vec<Paired>,
    scanned: bool,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache { powered: None, devices: Vec::new(), scanned: false });
static SCANNED: Condvar = Condvar::new();

/// Starts the background readers (once).
fn start() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let spawn = |name: &str, f: fn()| {
            if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
                eprintln!("PodBoost: couldn't start {name}: {e}");
            }
        };
        spawn("podboost-bt", poll_loop);
        spawn("podboost-ble", watch_adverts);
    });
}

/// Waits (up to `timeout`) for the first read of the paired devices.
fn wait_first_scan(timeout: Duration) {
    start();
    let cache = CACHE.lock().unwrap();
    let _ = SCANNED.wait_timeout_while(cache, timeout, |c| !c.scanned);
}

fn cached_devices() -> Vec<Paired> {
    start();
    CACHE.lock().unwrap().devices.clone()
}

fn poll_loop() {
    wasapi::com_init();
    let mut objects: HashMap<String, BluetoothDevice> = HashMap::new();
    loop {
        let powered = read_powered();
        let devices = match scan(&mut objects) {
            Ok(d) => Some(d),
            Err(e) => {
                eprintln!("PodBoost: couldn't list Bluetooth devices: {e}");
                None
            }
        };
        {
            let mut cache = CACHE.lock().unwrap();
            cache.powered = powered;
            if let Some(d) = devices {
                cache.devices = d;
            }
            cache.scanned = true;
        }
        SCANNED.notify_all();
        std::thread::sleep(POLL_EVERY);
    }
}

/// `Some(false)` with no adapter or the radio off; `None` if unknown.
fn read_powered() -> Option<bool> {
    let Ok(adapter) = BluetoothAdapter::GetDefaultAsync().and_then(|op| op.join()) else {
        return Some(false);
    };
    match adapter.GetRadioAsync().and_then(|op| op.join()).and_then(|r| r.State()) {
        Ok(state) => Some(state == RadioState::On),
        Err(_) => None,
    }
}

fn format_address(a: u64) -> String {
    let b = a.to_be_bytes();
    format!("{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}", b[2], b[3], b[4], b[5], b[6], b[7])
}

fn scan(objects: &mut HashMap<String, BluetoothDevice>) -> ::windows::core::Result<Vec<Paired>> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let infos = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let ids = pnp_ids();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for info in &infos {
        let Ok(id) = info.Id() else { continue };
        let key = id.to_string();
        let device = match objects.get(&key) {
            Some(d) => d.clone(),
            None => match BluetoothDevice::FromIdAsync(&id).and_then(|op| op.join()) {
                Ok(d) => {
                    objects.insert(key.clone(), d.clone());
                    d
                }
                Err(_) => continue,
            },
        };
        seen.insert(key);
        let Ok(raw) = device.BluetoothAddress() else { continue };
        let address = format_address(raw);
        let name = [info.Name(), device.Name()]
            .into_iter()
            .flatten()
            .map(|n| n.to_string())
            .find(|n| !n.is_empty())
            .unwrap_or_else(|| address.clone());
        let connected = device.ConnectionStatus().is_ok_and(|s| s == BluetoothConnectionStatus::Connected);
        let audio = device
            .ClassOfDevice()
            .and_then(|c| c.MajorClass())
            .is_ok_and(|m| m == BluetoothMajorClass::AudioVideo);
        let (vendor, product) = ids.get(&address).map_or((None, None), |&(v, p)| (Some(v), Some(p)));
        out.push(Paired { address, name, connected, audio, vendor, product });
    }
    objects.retain(|k, _| seen.contains(k));
    Ok(out)
}

/// Vendor and product IDs by address, from the Bluetooth PnP instance IDs,
/// e.g. `BTHENUM\{0000110B-…}_VID&0001004C_PID&2014\7&…&0&A8913D7E9F2B_C00000000`.
fn pnp_ids() -> HashMap<String, (u32, u32)> {
    let mut len = 0u32;
    let filter = w!("BTHENUM");
    if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, filter, CM_GETIDLIST_FILTER_ENUMERATOR) } != CR_SUCCESS
        || len == 0
    {
        return HashMap::new();
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { CM_Get_Device_ID_ListW(filter, &mut buf, CM_GETIDLIST_FILTER_ENUMERATOR) } != CR_SUCCESS {
        return HashMap::new();
    }
    buf.split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .filter_map(|s| parse_instance_id(&String::from_utf16_lossy(s)))
        .map(|(addr, v, p)| (addr, (v, p)))
        .collect()
}

/// (address, vendor, product) from a `BTHENUM` instance ID.
fn parse_instance_id(id: &str) -> Option<(String, u32, u32)> {
    let id = id.to_ascii_uppercase();
    let hex_after = |tag: &str| -> Option<String> {
        let start = id.find(tag)? + tag.len();
        Some(id[start..].chars().take_while(char::is_ascii_hexdigit).collect())
    };
    // "0001004C": vendor ID source (0001 = Bluetooth SIG), then the vendor ID.
    let vid = hex_after("_VID&")?;
    let vendor = u32::from_str_radix(vid.get(vid.len().checked_sub(4)?..)?, 16).ok()?;
    let product = u32::from_str_radix(hex_after("_PID&")?.get(..4)?, 16).ok()?;
    let tail = id.rsplit('\\').next()?;
    let raw = tail.rsplit('&').next()?.split('_').next()?;
    if raw.len() != 12 || !raw.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let address = raw.as_bytes().chunks(2).map(|c| std::str::from_utf8(c).unwrap_or("00")).collect::<Vec<_>>().join(":");
    Some((address, vendor, product))
}

// ---------------------------------------------------------------- battery broadcasts

struct Seen {
    advert: Advert,
    rssi: i16,
    at: Instant,
}

static ADVERTS: Mutex<VecDeque<Seen>> = Mutex::new(VecDeque::new());

fn record(advert: Advert, rssi: i16) {
    let mut list = ADVERTS.lock().unwrap();
    let now = Instant::now();
    while list.front().is_some_and(|s| now.duration_since(s.at) > ADVERT_MAX_AGE) || list.len() >= 256 {
        list.pop_front();
    }
    list.push_back(Seen { advert, rssi, at: now });
}

/// The most likely broadcast for headphones of this model (any model if
/// unknown): recent ones first, then the strongest signal, then the newest.
fn best_advert(model: Option<u32>) -> Option<Advert> {
    let list = ADVERTS.lock().unwrap();
    let now = Instant::now();
    list.iter()
        .filter(|s| now.duration_since(s.at) < ADVERT_MAX_AGE && model.is_none_or(|m| s.advert.model == m))
        .max_by_key(|s| (now.duration_since(s.at) < Duration::from_secs(15), s.rssi / 6, s.at))
        .map(|s| s.advert)
}

fn on_advert(args: &BluetoothLEAdvertisementReceivedEventArgs) -> ::windows::core::Result<()> {
    let rssi = args.RawSignalStrengthInDBm()?;
    let list = args.Advertisement()?.GetManufacturerDataByCompanyId(APPLE_VENDOR_ID as u16)?;
    for data in &list {
        let buffer = data.Data()?;
        let mut bytes = vec![0u8; buffer.Length()? as usize];
        DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
        if let Some(advert) = apple_ble::parse(&bytes) {
            record(advert, rssi);
        }
    }
    Ok(())
}

fn start_watcher() -> ::windows::core::Result<BluetoothLEAdvertisementWatcher> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Passive)?;
    watcher.Received(&TypedEventHandler::new(
        |_, args: Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            if let Ok(args) = args.ok() {
                let _ = on_advert(args);
            }
            Ok(())
        },
    ))?;
    watcher.Start()?;
    Ok(watcher)
}

/// Keeps a passive LE scan running (restarting it if Bluetooth was off).
fn watch_adverts() {
    wasapi::com_init();
    loop {
        match start_watcher() {
            Ok(watcher) => {
                loop {
                    std::thread::sleep(Duration::from_secs(20));
                    let status = watcher.Status();
                    if !matches!(
                        status,
                        Ok(BluetoothLEAdvertisementWatcherStatus::Started | BluetoothLEAdvertisementWatcherStatus::Created)
                    ) {
                        break;
                    }
                }
                let _ = watcher.Stop();
            }
            Err(e) => eprintln!("PodBoost: couldn't listen for AirPods battery broadcasts: {e}"),
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

// ---------------------------------------------------------------- public API

pub fn bluetooth_powered() -> bool {
    start();
    CACHE.lock().unwrap().powered.unwrap_or(true)
}

fn is_pods(d: &Paired) -> bool {
    (d.vendor == Some(APPLE_VENDOR_ID) && d.audio) || looks_like_pods(&d.name)
}

pub fn list_pods(_profiler: &HashMap<String, ProfilerEntry>) -> Vec<Pod> {
    let mut pods: Vec<Pod> = cached_devices()
        .into_iter()
        .filter(is_pods)
        .map(|d| {
            let mut pod = Pod { connected: d.connected, product_id: d.product, ..Default::default() };
            if d.connected
                && let Some(ad) = best_advert(d.product)
            {
                pod.left = ad.left;
                pod.right = ad.right;
                pod.case_level = ad.case_level;
                pod.single = ad.single;
                pod.product_id = pod.product_id.or(Some(ad.model));
            }
            pod.supports_anc = pod.product_id.is_some_and(|p| ANC_PRODUCT_IDS.contains(&p));
            pod.supports_adaptive = pod.product_id.is_some_and(|p| ADAPTIVE_PRODUCT_IDS.contains(&p));
            pod.address = d.address;
            pod.name = d.name;
            pod
        })
        .collect();
    pods.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
    pods
}

pub fn paired_audio_devices(_profiler: &HashMap<String, ProfilerEntry>) -> Vec<AudioPeer> {
    let mut peers: Vec<AudioPeer> = cached_devices()
        .into_iter()
        .filter(|d| d.audio || is_pods(d))
        .map(|d| AudioPeer { address: d.address, name: d.name, connected: d.connected })
        .collect();
    peers.sort_by(|a, b| a.name.cmp(&b.name));
    peers
}

/// Runs on a worker thread: waits for the first read of the paired devices
/// (so the app refreshes as soon as it lands) and reports their IDs.
pub fn read_profiler() -> HashMap<String, ProfilerEntry> {
    wait_first_scan(Duration::from_secs(10));
    cached_devices()
        .into_iter()
        .map(|d| {
            let entry = ProfilerEntry {
                name: Some(d.name),
                vendor_id: d.vendor,
                product_id: d.product,
                ..Default::default()
            };
            (d.address, entry)
        })
        .collect()
}

pub fn set_listening_mode(_address: &str, _mode: ListeningMode) -> Result<(), String> {
    Err("Windows doesn't let apps change the noise control mode. Press and hold a stem (or the noise control button) to switch it.".into())
}

/// Bluetooth audio driver requests (`KSPROPSETID_BtAudio`).
const KSPROPSETID_BTAUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const KSPROPERTY_ONESHOT_RECONNECT: u32 = 0;
const KSPROPERTY_ONESHOT_DISCONNECT: u32 = 1;
/// Every endpoint state (active, disabled, not present, unplugged).
const DEVICE_STATEMASK_ALL: u32 = 0xF;

/// Sends the one-shot request to the Bluetooth driver behind one output:
/// endpoint → its connector → the driver's filter → `IKsControl`.
fn oneshot(en: &IMMDeviceEnumerator, endpoint: &IMMDevice, request: u32) -> ::windows::core::Result<String> {
    unsafe {
        let topology: IDeviceTopology = endpoint.Activate(CLSCTX_ALL, None)?;
        let connector = topology.GetConnector(0)?;
        let part: IPart = connector.GetConnectedTo()?.cast()?;
        let filter_id = wasapi::take_pwstr(part.GetTopologyObject()?.GetDeviceId()?);
        let filter = en.GetDevice(&HSTRING::from(&filter_id))?;
        let ks: IKsControl = filter.Activate(CLSCTX_ALL, None)?;
        let property = KSIDENTIFIER {
            Anonymous: KSIDENTIFIER_0 {
                Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BTAUDIO, Id: request, Flags: KSPROPERTY_TYPE_GET },
            },
        };
        let mut returned = 0u32;
        ks.KsProperty(
            &property,
            size_of::<KSIDENTIFIER>() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
        )?;
        Ok(filter_id)
    }
}

/// Sends `request` through every output that belongs to the device named
/// `name` ("Headphones (AirPods Pro)", "Headset (AirPods Pro)"…).
/// Returns how many Bluetooth drivers accepted it.
fn oneshot_by_name(name: &str, request: u32) -> usize {
    let Some(en) = wasapi::enumerator() else { return 0 };
    let endpoints = wasapi::render_endpoints(DEVICE_STATEMASK_ALL);
    let exact: Vec<&wasapi::Endpoint> =
        endpoints.iter().filter(|e| e.name == name || e.name.contains(&format!("({name})"))).collect();
    let matching = if exact.is_empty() {
        endpoints.iter().filter(|e| e.name.contains(name)).collect()
    } else {
        exact
    };
    let mut done = HashSet::new();
    for e in matching {
        match oneshot(&en, &e.device, request) {
            Ok(filter) => {
                done.insert(filter);
            }
            Err(err) => eprintln!("PodBoost: Bluetooth request on \"{}\" failed: {err}", e.name),
        }
    }
    done.len()
}

fn name_of(address: &str) -> Option<String> {
    wait_first_scan(Duration::from_secs(5));
    let address = super::normalize_address(address);
    cached_devices().into_iter().find(|d| d.address == address).map(|d| d.name)
}

/// Connects the headphones. Blocks briefly: call it off the UI thread.
pub fn connect(address: &str) -> Result<(), String> {
    let Some(name) = name_of(address) else { return Err("Headphones not found.".into()) };
    if oneshot_by_name(&name, KSPROPERTY_ONESHOT_RECONNECT) > 0 {
        return Ok(());
    }
    crate::platform::open_url("ms-settings:bluetooth");
    Err("Windows couldn't connect them on its own; finish in Settings › Bluetooth & devices.".into())
}

pub fn disconnect(address: &str) -> Result<(), String> {
    let Some(name) = name_of(address) else { return Err("Headphones not found.".into()) };
    if oneshot_by_name(&name, KSPROPERTY_ONESHOT_DISCONNECT) > 0 {
        return Ok(());
    }
    crate::platform::open_url("ms-settings:bluetooth");
    Err("Windows couldn't disconnect them on its own; finish in Settings › Bluetooth & devices.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_instance_ids() {
        let id = r"BTHENUM\{0000110b-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&2014\7&1f4b6e2&0&A8913D7E9F2B_C00000000";
        assert_eq!(parse_instance_id(id), Some(("A8:91:3D:7E:9F:2B".into(), 0x4C, 0x2014)));
        assert_eq!(parse_instance_id(r"BTHENUM\Dev_A8913D7E9F2B\8&2a&0&BluetoothDevice_A8913D7E9F2B"), None);
    }

    #[test]
    fn formats_addresses() {
        assert_eq!(format_address(0xA891_3D7E_9F2B), "A8:91:3D:7E:9F:2B");
    }
}
