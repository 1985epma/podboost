//! Windows backend: the MMDevice API (WASAPI) for outputs and volume, the
//! undocumented `IPolicyConfig` to change the default output, and an in-app
//! Share Audio: Windows has no multi-output device, so PodBoost records what
//! the current output plays (WASAPI loopback) and plays a copy on the others.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use ::windows::Win32::Devices::FunctionDiscovery::{PKEY_Device_EnumeratorName, PKEY_Device_FriendlyName};
use ::windows::Win32::Foundation::PROPERTYKEY;
use ::windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use ::windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications,
    eConsole, eMultimedia, eRender,
};
use ::windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    STGM_READ,
};
use ::windows::core::{GUID, HSTRING, PCWSTR, PWSTR};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use super::{DeviceId, OutputDevice, Transport, UNKNOWN};

/// PodBoost shares audio itself (loopback capture copied to the other outputs).
pub const CAN_SHARE: bool = true;
/// Shown under the shared outputs' volume sliders.
pub const SHARE_VOLUME_NOTE: &str = "Each output keeps its own volume: use these sliders.";

/// Nothing outlives the app on Windows: sharing runs inside PodBoost.
pub fn cleanup_leftovers() {}

// ---------------------------------------------------------------- COM helpers

/// Starts COM on this thread once. The UI thread gets a single-threaded
/// apartment (what winit/OLE use there); other threads join the MTA. If COM
/// is already up in another mode (RPC_E_CHANGED_MODE), that's fine too.
pub(crate) fn com_init() {
    thread_local!(static DONE: Cell<bool> = const { Cell::new(false) });
    DONE.with(|done| {
        if done.replace(true) {
            return;
        }
        let mode = if std::thread::current().name() == Some("main") {
            COINIT_APARTMENTTHREADED
        } else {
            COINIT_MULTITHREADED
        };
        let _ = unsafe { CoInitializeEx(None, mode) };
    });
}

pub(crate) fn enumerator() -> Option<IMMDeviceEnumerator> {
    com_init();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()
}

/// Copies a string COM allocated and frees it.
pub(crate) fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

pub(crate) fn device_property(device: &IMMDevice, key: &PROPERTYKEY) -> String {
    unsafe { device.OpenPropertyStore(STGM_READ).and_then(|store| store.GetValue(key)) }
        .map(|v| v.to_string())
        .unwrap_or_default()
}

pub(crate) fn device_id(device: &IMMDevice) -> String {
    unsafe { device.GetId() }.map(take_pwstr).unwrap_or_default()
}

/// One render endpoint (an output Windows lists in Sound settings).
pub(crate) struct Endpoint {
    pub id: String,
    pub name: String,
    pub enumerator: String,
    pub device: IMMDevice,
}

/// Render endpoints in any of the `states` (a `DEVICE_STATE_*` mask).
pub(crate) fn render_endpoints(states: u32) -> Vec<Endpoint> {
    let Some(en) = enumerator() else { return vec![] };
    let Ok(list) = (unsafe { en.EnumAudioEndpoints(eRender, DEVICE_STATE(states)) }) else { return vec![] };
    let count = unsafe { list.GetCount() }.unwrap_or(0);
    (0..count)
        .filter_map(|i| unsafe { list.Item(i) }.ok())
        .map(|device| Endpoint {
            id: device_id(&device),
            name: device_property(&device, &PKEY_Device_FriendlyName),
            enumerator: device_property(&device, &PKEY_Device_EnumeratorName),
            device,
        })
        .filter(|e| !e.id.is_empty())
        .collect()
}

fn device_by_uid(uid: &str) -> Option<IMMDevice> {
    unsafe { enumerator()?.GetDevice(&HSTRING::from(uid)) }.ok()
}

fn default_endpoint_uid() -> Option<String> {
    let device = unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole) }.ok()?;
    Some(device_id(&device)).filter(|id| !id.is_empty())
}

// ---------------------------------------------------------------- device ids

/// Endpoint ID strings, so each gets a small stable number (index + 1).
static IDS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn id_for(uid: &str) -> DeviceId {
    let mut ids = IDS.lock().unwrap();
    match ids.iter().position(|u| u == uid) {
        Some(i) => i as DeviceId + 1,
        None => {
            ids.push(uid.to_owned());
            ids.len() as DeviceId
        }
    }
}

fn uid_for(id: DeviceId) -> Option<String> {
    if id == UNKNOWN {
        return None;
    }
    IDS.lock().unwrap().get(id as usize - 1).cloned()
}

fn transport_of(enumerator: &str, name: &str) -> Transport {
    let e = enumerator.to_ascii_uppercase();
    let n = name.to_lowercase();
    if e.starts_with("BTH") {
        // BTHENUM (A2DP), BTHHFENUM (hands-free), BTHLEDEVICE (LE Audio).
        Transport::Bluetooth
    } else if e == "USB" {
        Transport::Usb
    } else if n.contains("displayport") {
        Transport::DisplayPort
    } else if n.contains("hdmi") || n.contains("display audio") {
        Transport::Hdmi
    } else if matches!(e.as_str(), "HDAUDIO" | "INTELAUDIO" | "ACPI" | "PCI") {
        Transport::BuiltIn
    } else if e == "ROOT" || e == "SWD" {
        Transport::Virtual
    } else {
        Transport::Other
    }
}

pub fn output_devices() -> Vec<OutputDevice> {
    // If Windows doesn't say which bus an output is on, an output named after
    // a paired Bluetooth device ("Headphones (AirPods Pro)") is that device.
    let peers = crate::bluetooth::paired_audio_devices(&Default::default());
    let mut out: Vec<OutputDevice> = render_endpoints(DEVICE_STATE_ACTIVE.0)
        .into_iter()
        .map(|e| {
            let mut transport = transport_of(&e.enumerator, &e.name);
            if matches!(transport, Transport::Other | Transport::Virtual)
                && peers.iter().any(|p| e.name == p.name || e.name.contains(&format!("({})", p.name)))
            {
                transport = Transport::Bluetooth;
            }
            OutputDevice { id: id_for(&e.id), transport, name: e.name, uid: e.id }
        })
        .collect();
    if let Some(share) = SHARE.lock().unwrap().as_ref() {
        out.push(OutputDevice {
            id: share.id,
            name: "PodBoost Share".into(),
            uid: share.uid.clone(),
            transport: Transport::Aggregate,
        });
    }
    out
}

pub fn default_output() -> DeviceId {
    let Some(uid) = default_endpoint_uid() else { return UNKNOWN };
    if let Some(share) = SHARE.lock().unwrap().as_ref()
        && share.source == uid
    {
        // Sharing plays from the output that is still Windows' default.
        return share.id;
    }
    id_for(&uid)
}

// ---------------------------------------------------------------- IPolicyConfig

/// Undocumented interface Windows' own Sound settings use to pick the default
/// output (stable since Windows 7). Only `SetDefaultEndpoint` is called; the
/// other slots are declared to keep the vtable layout.
#[allow(non_snake_case, dead_code)]
mod policy {
    use std::ffi::c_void;

    use ::windows::Win32::Media::Audio::ERole;
    use ::windows::core::{HRESULT, PCWSTR};

    #[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: windows_core::IUnknown {
        fn GetMixFormat(&self, device: PCWSTR, format: *mut *mut c_void) -> HRESULT;
        fn GetDeviceFormat(&self, device: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
        fn ResetDeviceFormat(&self, device: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(&self, device: PCWSTR, endpoint: *mut c_void, mix: *mut c_void) -> HRESULT;
        fn GetProcessingPeriod(&self, device: PCWSTR, default: i32, period: *mut i64, min: *mut i64) -> HRESULT;
        fn SetProcessingPeriod(&self, device: PCWSTR, period: *mut i64) -> HRESULT;
        fn GetShareMode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
        fn SetShareMode(&self, device: PCWSTR, mode: *mut c_void) -> HRESULT;
        fn GetPropertyValue(&self, device: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
        fn SetPropertyValue(&self, device: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
        fn SetDefaultEndpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, device: PCWSTR, visible: i32) -> HRESULT;
    }

    /// The macro keeps the methods private to this module.
    pub fn set_default_endpoint(policy: &IPolicyConfig, device: PCWSTR, role: ERole) -> HRESULT {
        unsafe { policy.SetDefaultEndpoint(device, role) }
    }
}
use policy::IPolicyConfig;

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

fn set_default_uid(uid: &str) -> bool {
    com_init();
    let Ok(policy) = (unsafe { CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) }) else {
        return false;
    };
    let id = HSTRING::from(uid);
    let mut ok = true;
    for role in [eConsole, eMultimedia, eCommunications] {
        ok &= policy::set_default_endpoint(&policy, PCWSTR(id.as_ptr()), role).is_ok();
    }
    ok
}

pub fn set_default_output(id: DeviceId) -> bool {
    let share = SHARE.lock().unwrap().as_ref().map(|s| (s.id, s.source.clone()));
    if let Some((share_id, source)) = share
        && share_id == id
    {
        // "Use the shared output": its first member stays Windows' default
        // and PodBoost copies it to the others.
        return default_endpoint_uid().as_deref() == Some(source.as_str()) || set_default_uid(&source);
    }
    uid_for(id).is_some_and(|uid| set_default_uid(&uid))
}

// ---------------------------------------------------------------- volume

fn endpoint_volume(id: DeviceId) -> Option<IAudioEndpointVolume> {
    if SHARE.lock().unwrap().as_ref().is_some_and(|s| s.id == id) {
        return None; // each member has its own volume
    }
    let device = device_by_uid(&uid_for(id)?)?;
    unsafe { device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.ok()
}

pub fn volume(id: DeviceId) -> Option<f32> {
    let v = unsafe { endpoint_volume(id)?.GetMasterVolumeLevelScalar() }.ok()?;
    Some(v.clamp(0.0, 1.0))
}

pub fn set_volume(id: DeviceId, v: f32) {
    if let Some(ev) = endpoint_volume(id) {
        let _ = unsafe { ev.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null()) };
    }
}

// ---------------------------------------------------------------- Share Audio

/// A running share: a thread owning the loopback capture and the copies.
struct ShareState {
    id: DeviceId,
    uid: String,
    /// The output being recorded (stays Windows' default while sharing).
    source: String,
    stop: mpsc::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

static SHARE: Mutex<Option<ShareState>> = Mutex::new(None);

/// Plays the captured audio on one output (runs on cpal's audio thread):
/// a queue, linear resampling between the two clocks, latency kept in bounds.
struct Player {
    queue: HeapCons<f32>,
    /// Input frames per output frame.
    ratio: f64,
    pos: f64,
    prev: [f32; 2],
    cur: [f32; 2],
    primed: bool,
    target_samples: usize,
    max_samples: usize,
}

impl Player {
    fn next_input_frame(&mut self) -> [f32; 2] {
        if self.queue.occupied_len() >= 2 {
            let l = self.queue.try_pop().unwrap_or(0.0);
            let r = self.queue.try_pop().unwrap_or(0.0);
            [l, r]
        } else {
            self.primed = false; // underrun: wait for the queue to refill
            [0.0; 2]
        }
    }

    fn render(&mut self, out: &mut [f32], channels: usize) {
        if !self.primed {
            if self.queue.occupied_len() >= self.target_samples {
                self.primed = true;
            } else {
                out.fill(0.0);
                return;
            }
        }
        // Too much latency built up (the clocks drift apart): drop the excess.
        let queued = self.queue.occupied_len();
        if queued > self.max_samples {
            let extra = (queued - self.target_samples) & !1;
            self.queue.skip(extra);
        }
        for frame in out.chunks_mut(channels.max(1)) {
            while self.pos >= 1.0 {
                self.prev = self.cur;
                self.cur = self.next_input_frame();
                self.pos -= 1.0;
            }
            let t = self.pos as f32;
            let l = self.prev[0] + (self.cur[0] - self.prev[0]) * t;
            let r = self.prev[1] + (self.cur[1] - self.prev[1]) * t;
            self.pos += self.ratio;
            match frame.len() {
                1 => frame[0] = 0.5 * (l + r),
                _ => {
                    frame[0] = l;
                    frame[1] = r;
                    frame[2..].fill(0.0);
                }
            }
        }
    }
}

/// Frames copied to the other outputs (diagnostics).
static SHARED_FRAMES: AtomicU64 = AtomicU64::new(0);

fn cpal_err(what: &str, e: impl std::fmt::Display) -> String {
    format!("{what}: {e}")
}

/// Opens the loopback capture of `members[0]` and one playback stream per
/// other member. The streams stop when dropped.
fn open_share(members: &[String]) -> Result<Vec<cpal::Stream>, String> {
    let host = cpal::default_host();
    let devices: Vec<cpal::Device> =
        host.output_devices().map_err(|e| cpal_err("Couldn't list the audio outputs", e))?.collect();
    let find = |uid: &str| devices.iter().find(|d| d.id().is_ok_and(|id| id.id() == uid)).cloned();

    let source = find(&members[0]).ok_or("The output playing now isn't available.")?;
    let in_config = source.default_output_config().map_err(|e| cpal_err("Couldn't read the output's format", e))?;
    if in_config.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!("Unsupported audio format: {:?}", in_config.sample_format()));
    }
    let in_rate = in_config.sample_rate() as f64;
    let in_channels = in_config.channels() as usize;

    let mut streams = Vec::new();
    let mut queues: Vec<HeapProd<f32>> = Vec::new();
    for uid in &members[1..] {
        let device = find(uid).ok_or("One of the outputs went away.")?;
        let supported =
            device.default_output_config().map_err(|e| cpal_err("Couldn't read an output's format", e))?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("Unsupported audio format: {:?}", supported.sample_format()));
        }
        let config = supported.config();
        let out_rate = config.sample_rate as f64;
        let channels = config.channels as usize;
        // Up to 1 s of stereo audio, counted in input samples.
        let (prod, cons) = HeapRb::<f32>::new(in_rate as usize * 2).split();
        let mut player = Player {
            queue: cons,
            ratio: in_rate / out_rate,
            pos: 1.0,
            prev: [0.0; 2],
            cur: [0.0; 2],
            primed: false,
            // Bluetooth outputs pull audio in bursts: keep a bit more slack.
            target_samples: (in_rate * 0.06) as usize * 2, // ~60 ms
            max_samples: (in_rate * 0.25) as usize * 2,    // ~250 ms
        };
        let stream = device
            .build_output_stream(
                config,
                move |data: &mut [f32], _| player.render(data, channels),
                |e| eprintln!("PodBoost: shared output error: {e}"),
                None,
            )
            .map_err(|e| cpal_err("Couldn't open an output", e))?;
        stream.play().map_err(|e| cpal_err("Couldn't start an output", e))?;
        streams.push(stream);
        queues.push(prod);
    }

    // Building an input stream on an output device records what it plays.
    let capture = source
        .build_input_stream(
            in_config.config(),
            move |data: &[f32], _| {
                let ch = in_channels.max(1);
                for f in data.chunks_exact(ch) {
                    let pair = [f[0], *f.get(1).unwrap_or(&f[0])];
                    for q in queues.iter_mut() {
                        if q.vacant_len() >= 2 {
                            q.push_slice(&pair);
                        }
                    }
                }
                SHARED_FRAMES.fetch_add((data.len() / ch) as u64, Ordering::Relaxed);
            },
            |e| eprintln!("PodBoost: share capture error: {e}"),
            None,
        )
        .map_err(|e| cpal_err("Couldn't record the output playing now", e))?;
    capture.play().map_err(|e| cpal_err("Couldn't start recording", e))?;
    streams.push(capture);
    Ok(streams)
}

/// Plays what `sub_uids[0]` plays on every other output too. Returns an id
/// for the share (listed by `output_devices` as "PodBoost Share").
pub fn create_multi_output(name: &str, uid: &str, sub_uids: &[String]) -> Result<DeviceId, String> {
    let _ = name; // the share is always listed as "PodBoost Share"
    if sub_uids.len() < 2 {
        return Err("Pick at least two outputs to share.".into());
    }
    if let Some(old) = SHARE.lock().unwrap().as_ref().map(|s| s.id) {
        destroy_aggregate(old);
    }
    let members = sub_uids.to_vec();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("podboost-share".into())
        .spawn(move || {
            com_init();
            match open_share(&members) {
                Ok(streams) => {
                    let _ = ready_tx.send(Ok(()));
                    let _ = stop_rx.recv(); // until destroy_aggregate (or the sender is dropped)
                    drop(streams);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        })
        .map_err(|e| format!("Couldn't start sharing: {e}"))?;
    match ready_rx.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = thread.join();
            return Err(e);
        }
        Err(_) => return Err("Sharing stopped unexpectedly.".into()),
    }
    let id = id_for(uid);
    *SHARE.lock().unwrap() =
        Some(ShareState { id, uid: uid.to_owned(), source: sub_uids[0].clone(), stop: stop_tx, thread: Some(thread) });
    Ok(id)
}

pub fn destroy_aggregate(id: DeviceId) {
    let share = {
        let mut slot = SHARE.lock().unwrap();
        if slot.as_ref().is_some_and(|s| s.id == id) { slot.take() } else { None }
    };
    if let Some(mut s) = share {
        let _ = s.stop.send(());
        if let Some(t) = s.thread.take() {
            let _ = t.join();
        }
    }
}

pub fn devices_with_uid_prefix(prefix: &str) -> Vec<DeviceId> {
    let mut ids: Vec<DeviceId> = SHARE
        .lock()
        .unwrap()
        .as_ref()
        .filter(|s| s.uid.starts_with(prefix))
        .map(|s| s.id)
        .into_iter()
        .collect();
    ids.extend(render_endpoints(DEVICE_STATE_ACTIVE.0).iter().filter(|e| e.id.starts_with(prefix)).map(|e| id_for(&e.id)));
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transports() {
        assert_eq!(transport_of("BTHENUM", "Headphones (AirPods Pro)"), Transport::Bluetooth);
        assert_eq!(transport_of("BTHHFENUM", "Headset (AirPods Pro)"), Transport::Bluetooth);
        assert_eq!(transport_of("USB", "Speakers (USB Audio)"), Transport::Usb);
        assert_eq!(transport_of("HDAUDIO", "Speakers (Realtek(R) Audio)"), Transport::BuiltIn);
        assert_eq!(transport_of("HDAUDIO", "LG TV (NVIDIA High Definition Audio) HDMI"), Transport::Hdmi);
    }
}
