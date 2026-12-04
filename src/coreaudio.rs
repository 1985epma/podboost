//! Minimal Core Audio FFI: audio outputs, volume and the "process tap"
//! (system-wide audio capture, macOS 14.2+).

use std::ffi::c_void;
use std::ptr;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::{CFString, CFStringRef};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;
use objc2_foundation::{NSArray, NSNumber, NSString};

pub type AudioObjectID = u32;
pub type OSStatus = i32;

#[repr(C)]
pub struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AudioBuffer {
    pub channels: u32,
    pub byte_size: u32,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct AudioBufferList {
    pub count: u32,
    pub buffers: [AudioBuffer; 1],
}

impl AudioBufferList {
    /// The actual buffers (the C list has a variable length).
    pub unsafe fn buffers(&self) -> &[AudioBuffer] {
        unsafe { std::slice::from_raw_parts(self.buffers.as_ptr(), self.count as usize) }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct StreamDescription {
    pub sample_rate: f64,
    pub format_id: u32,
    pub format_flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels_per_frame: u32,
    pub bits_per_channel: u32,
    pub reserved: u32,
}

pub type IOProc = unsafe extern "C" fn(
    device: AudioObjectID,
    now: *const c_void,
    input: *const AudioBufferList,
    input_time: *const c_void,
    output: *mut AudioBufferList,
    output_time: *const c_void,
    client: *mut c_void,
) -> OSStatus;
pub type IOProcID = *mut c_void;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(
        id: AudioObjectID, addr: *const PropertyAddress, qsize: u32, q: *const c_void,
        out_size: *mut u32,
    ) -> OSStatus;
    fn AudioObjectGetPropertyData(
        id: AudioObjectID, addr: *const PropertyAddress, qsize: u32, q: *const c_void,
        io_size: *mut u32, out: *mut c_void,
    ) -> OSStatus;
    fn AudioObjectSetPropertyData(
        id: AudioObjectID, addr: *const PropertyAddress, qsize: u32, q: *const c_void,
        size: u32, data: *const c_void,
    ) -> OSStatus;
    fn AudioObjectHasProperty(id: AudioObjectID, addr: *const PropertyAddress) -> u8;
    fn AudioObjectIsPropertySettable(
        id: AudioObjectID, addr: *const PropertyAddress, out: *mut u8,
    ) -> OSStatus;
    fn AudioHardwareCreateProcessTap(desc: *mut AnyObject, out: *mut AudioObjectID) -> OSStatus;
    fn AudioHardwareDestroyProcessTap(id: AudioObjectID) -> OSStatus;
    fn AudioHardwareCreateAggregateDevice(desc: *const c_void, out: *mut AudioObjectID) -> OSStatus;
    fn AudioHardwareDestroyAggregateDevice(id: AudioObjectID) -> OSStatus;
    fn AudioDeviceCreateIOProcID(
        dev: AudioObjectID, proc_: IOProc, client: *mut c_void, out: *mut IOProcID,
    ) -> OSStatus;
    fn AudioDeviceDestroyIOProcID(dev: AudioObjectID, id: IOProcID) -> OSStatus;
    fn AudioDeviceStart(dev: AudioObjectID, id: IOProcID) -> OSStatus;
    fn AudioDeviceStop(dev: AudioObjectID, id: IOProcID) -> OSStatus;
}

const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

const SYSTEM_OBJECT: AudioObjectID = 1;
pub const UNKNOWN: AudioObjectID = 0;
const SCOPE_GLOBAL: u32 = fourcc(b"glob");
const SCOPE_OUTPUT: u32 = fourcc(b"outp");
const ELEMENT_MAIN: u32 = 0;

const HW_DEVICES: u32 = fourcc(b"dev#");
const HW_DEFAULT_OUTPUT: u32 = fourcc(b"dOut");
const HW_DEFAULT_SYSTEM_OUTPUT: u32 = fourcc(b"sOut");
const HW_PID_TO_PROCESS: u32 = fourcc(b"id2p");
const OBJ_NAME: u32 = fourcc(b"lnam");
const DEV_UID: u32 = fourcc(b"uid ");
const DEV_TRANSPORT: u32 = fourcc(b"tran");
const DEV_STREAM_CONFIG: u32 = fourcc(b"slay");
const DEV_VIRTUAL_MAIN_VOLUME: u32 = fourcc(b"vmvc");
const DEV_VOLUME_SCALAR: u32 = fourcc(b"volm");
const TAP_FORMAT: u32 = fourcc(b"tfmt");
const FORMAT_LINEAR_PCM: u32 = fourcc(b"lpcm");
const FORMAT_FLAG_FLOAT: u32 = 1;

fn addr(selector: u32, scope: u32, element: u32) -> PropertyAddress {
    PropertyAddress { selector, scope, element }
}

unsafe fn get<T: Copy>(id: AudioObjectID, a: &PropertyAddress, mut value: T) -> Option<T> {
    let mut size = size_of::<T>() as u32;
    let st = unsafe {
        AudioObjectGetPropertyData(id, a, 0, ptr::null(), &mut size, (&raw mut value).cast())
    };
    (st == 0).then_some(value)
}

unsafe fn set<T>(id: AudioObjectID, a: &PropertyAddress, value: &T) -> OSStatus {
    unsafe {
        AudioObjectSetPropertyData(id, a, 0, ptr::null(), size_of::<T>() as u32, (value as *const T).cast())
    }
}

fn get_string(id: AudioObjectID, selector: u32) -> Option<String> {
    let raw: CFStringRef = unsafe { get(id, &addr(selector, SCOPE_GLOBAL, ELEMENT_MAIN), ptr::null())? };
    if raw.is_null() {
        return None;
    }
    Some(unsafe { CFString::wrap_under_create_rule(raw) }.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutputDevice {
    pub id: AudioObjectID,
    pub name: String,
    /// Persistent identifier (survives reconnects, unlike `id`).
    pub uid: String,
    pub transport: u32,
}

pub const TRANSPORT_BLUETOOTH: u32 = fourcc(b"blue");
pub const TRANSPORT_BLUETOOTH_LE: u32 = fourcc(b"blea");
pub const TRANSPORT_AGGREGATE: u32 = fourcc(b"grup");

impl OutputDevice {
    pub fn is_bluetooth(&self) -> bool {
        matches!(self.transport, TRANSPORT_BLUETOOTH | TRANSPORT_BLUETOOTH_LE)
    }

    /// Short description of how the device is connected.
    pub fn kind(&self) -> &'static str {
        match &self.transport.to_be_bytes() {
            b"blue" | b"blea" => "Bluetooth",
            b"bltn" => "Built-in",
            b"usb " => "USB",
            b"hdmi" => "HDMI",
            b"dprt" => "DisplayPort",
            b"airp" => "AirPlay",
            b"thun" => "Thunderbolt",
            b"virt" => "Virtual",
            b"grup" => "Multi-output",
            _ => "Audio device",
        }
    }
}

fn output_channels(id: AudioObjectID) -> u32 {
    let a = addr(DEV_STREAM_CONFIG, SCOPE_OUTPUT, ELEMENT_MAIN);
    let mut size = 0u32;
    unsafe {
        if AudioObjectGetPropertyDataSize(id, &a, 0, ptr::null(), &mut size) != 0 || size == 0 {
            return 0;
        }
        // u64 guarantees enough alignment for AudioBufferList.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        if AudioObjectGetPropertyData(id, &a, 0, ptr::null(), &mut size, buf.as_mut_ptr().cast()) != 0 {
            return 0;
        }
        let list = &*(buf.as_ptr() as *const AudioBufferList);
        list.buffers().iter().map(|b| b.channels).sum()
    }
}

fn all_device_ids() -> Vec<AudioObjectID> {
    let a = addr(HW_DEVICES, SCOPE_GLOBAL, ELEMENT_MAIN);
    let mut size = 0u32;
    unsafe {
        if AudioObjectGetPropertyDataSize(SYSTEM_OBJECT, &a, 0, ptr::null(), &mut size) != 0 {
            return vec![];
        }
        let mut ids = vec![0 as AudioObjectID; size as usize / size_of::<AudioObjectID>()];
        if AudioObjectGetPropertyData(SYSTEM_OBJECT, &a, 0, ptr::null(), &mut size, ids.as_mut_ptr().cast()) != 0 {
            return vec![];
        }
        ids
    }
}

pub fn output_devices() -> Vec<OutputDevice> {
    all_device_ids()
        .into_iter()
        .filter(|&id| output_channels(id) > 0)
        .filter_map(|id| {
            Some(OutputDevice {
                id,
                name: get_string(id, OBJ_NAME)?,
                uid: get_string(id, DEV_UID).unwrap_or_default(),
                transport: unsafe { get(id, &addr(DEV_TRANSPORT, SCOPE_GLOBAL, ELEMENT_MAIN), 0u32) }.unwrap_or(0),
            })
        })
        .collect()
}

/// Creates a public multi-output device ("stacked" aggregate) that plays the
/// same audio on every device in `sub_uids`. The first one is the clock
/// master; the others get drift correction so they stay in sync.
pub fn create_multi_output(name: &str, uid: &str, sub_uids: &[String]) -> Result<AudioObjectID, String> {
    if sub_uids.len() < 2 {
        return Err("Pick at least two outputs to share.".into());
    }
    let s = |v: &str| CFString::new(v).as_CFType();
    let b = |v: bool| CFBoolean::from(v).as_CFType();
    let subs: Vec<CFType> = sub_uids
        .iter()
        .enumerate()
        .map(|(i, u)| {
            let entry: CFDictionary<CFString, CFType> = CFDictionary::from_CFType_pairs(&[
                (CFString::new("uid"), s(u)),
                (CFString::new("drift"), b(i > 0)),
            ]);
            entry.as_CFType()
        })
        .collect();
    let desc: CFDictionary<CFString, CFType> = CFDictionary::from_CFType_pairs(&[
        (CFString::new("name"), s(name)),
        (CFString::new("uid"), s(uid)),
        (CFString::new("subdevices"), CFArray::from_CFTypes(&subs).as_CFType()),
        (CFString::new("master"), s(&sub_uids[0])),
        (CFString::new("clock"), s(&sub_uids[0])),
        (CFString::new("stacked"), b(true)),
        // Public, so the whole system (every app) can play through it.
        (CFString::new("private"), b(false)),
    ]);
    let mut id = UNKNOWN;
    let st = unsafe { AudioHardwareCreateAggregateDevice(desc.as_concrete_TypeRef().cast(), &mut id) };
    if st != 0 || id == UNKNOWN {
        return Err(format!("Couldn't create the shared output (error {st})."));
    }
    Ok(id)
}

pub fn destroy_aggregate(id: AudioObjectID) {
    unsafe {
        AudioHardwareDestroyAggregateDevice(id);
    }
}

/// Devices whose UID starts with `prefix` (to clean up after a crash).
pub fn devices_with_uid_prefix(prefix: &str) -> Vec<AudioObjectID> {
    all_device_ids()
        .into_iter()
        .filter(|&id| get_string(id, DEV_UID).is_some_and(|u| u.starts_with(prefix)))
        .collect()
}

pub fn default_output() -> AudioObjectID {
    unsafe { get(SYSTEM_OBJECT, &addr(HW_DEFAULT_OUTPUT, SCOPE_GLOBAL, ELEMENT_MAIN), UNKNOWN) }
        .unwrap_or(UNKNOWN)
}

pub fn set_default_output(id: AudioObjectID) -> bool {
    unsafe {
        let ok = set(SYSTEM_OBJECT, &addr(HW_DEFAULT_OUTPUT, SCOPE_GLOBAL, ELEMENT_MAIN), &id) == 0;
        // System sounds (alerts) go to the same device too.
        set(SYSTEM_OBJECT, &addr(HW_DEFAULT_SYSTEM_OUTPUT, SCOPE_GLOBAL, ELEMENT_MAIN), &id);
        ok
    }
}

/// Volume properties to try: the "virtual" main volume and, as a
/// fallback, the main channel volume.
fn volume_addresses() -> [PropertyAddress; 2] {
    [
        addr(DEV_VIRTUAL_MAIN_VOLUME, SCOPE_OUTPUT, ELEMENT_MAIN),
        addr(DEV_VOLUME_SCALAR, SCOPE_OUTPUT, ELEMENT_MAIN),
    ]
}

pub fn volume(id: AudioObjectID) -> Option<f32> {
    volume_addresses().iter().find_map(|a| unsafe {
        if AudioObjectHasProperty(id, a) == 0 {
            return None;
        }
        get(id, a, 0f32)
    })
}

pub fn set_volume(id: AudioObjectID, v: f32) {
    let v = v.clamp(0.0, 1.0);
    for a in volume_addresses() {
        unsafe {
            let mut settable = 0u8;
            if AudioObjectHasProperty(id, &a) != 0
                && AudioObjectIsPropertySettable(id, &a, &mut settable) == 0
                && settable != 0
                && set(id, &a, &v) == 0
            {
                return;
            }
        }
    }
}

/// Captures audio from every app (except ours) and mutes the original
/// output while it is being read. When dropped, everything goes back to normal.
pub struct SystemTap {
    tap: AudioObjectID,
    aggregate: AudioObjectID,
    proc_id: IOProcID,
    pub format: StreamDescription,
}

impl SystemTap {
    /// `callback` receives the captured audio (Float32) on the real-time thread.
    pub unsafe fn start(callback: IOProc, client: *mut c_void) -> Result<Self, String> {
        unsafe {
            // This process's audio object (the PID goes in as the "qualifier"),
            // so our own output is excluded from the capture (no feedback loop).
            let pid = std::process::id() as i32;
            let mut own_id = UNKNOWN;
            let mut size = size_of::<AudioObjectID>() as u32;
            AudioObjectGetPropertyData(
                SYSTEM_OBJECT,
                &addr(HW_PID_TO_PROCESS, SCOPE_GLOBAL, ELEMENT_MAIN),
                size_of::<i32>() as u32,
                (&raw const pid).cast(),
                &mut size,
                (&raw mut own_id).cast(),
            );
            if own_id == UNKNOWN {
                return Err("Core Audio hasn't registered this app yet; please try again.".into());
            }

            let cls = AnyClass::get(c"CATapDescription")
                .ok_or("This macOS version has no system audio capture (requires 14.2 or later).")?;
            let exclude = NSArray::from_retained_slice(&[NSNumber::new_u32(own_id)]);
            let alloc: Allocated<AnyObject> = msg_send![cls, alloc];
            let desc: Retained<AnyObject> =
                msg_send![alloc, initStereoGlobalTapButExcludeProcesses: &*exclude];
            let name = NSString::from_str("PodBoost EQ");
            let _: () = msg_send![&*desc, setName: &*name];
            let _: () = msg_send![&*desc, setPrivate: true];
            // CATapMutedWhenTapped: the original sound is only muted while we read
            // it. If the app quits, audio comes back on its own.
            let _: () = msg_send![&*desc, setMuteBehavior: 2isize];
            let uuid: Retained<AnyObject> = msg_send![&*desc, UUID];
            let uuid_str: Retained<NSString> = msg_send![&*uuid, UUIDString];
            let uuid_str = uuid_str.to_string();

            let mut tap = UNKNOWN;
            let st = AudioHardwareCreateProcessTap(Retained::as_ptr(&desc) as *mut _, &mut tap);
            if st != 0 {
                return Err(format!("Couldn't create the audio capture (error {st})."));
            }
            let mut this = SystemTap { tap, aggregate: UNKNOWN, proc_id: ptr::null_mut(), format: Default::default() };

            this.format = get(tap, &addr(TAP_FORMAT, SCOPE_GLOBAL, ELEMENT_MAIN), StreamDescription::default())
                .ok_or("Couldn't read the captured audio format.")?;
            let f = this.format;
            if f.format_id != FORMAT_LINEAR_PCM || f.format_flags & FORMAT_FLAG_FLOAT == 0 || f.bits_per_channel != 32 {
                return Err(format!("Unexpected audio format: {f:?}"));
            }

            // Aggregate device with only the tap. Leaving the AirPods out as a
            // sub-device keeps their microphone off (which would otherwise switch
            // Bluetooth to the low-quality call profile).
            let s = |v: &str| CFString::new(v).as_CFType();
            let t = || CFBoolean::true_value().as_CFType();
            let tap_entry: CFDictionary<CFString, CFType> = CFDictionary::from_CFType_pairs(&[
                (CFString::new("uid"), s(&uuid_str)),
                (CFString::new("drift"), t()),
            ]);
            let agg_uid = format!("podboost.eq.{}", std::process::id());
            let desc: CFDictionary<CFString, CFType> = CFDictionary::from_CFType_pairs(&[
                (CFString::new("name"), s("PodBoost EQ")),
                (CFString::new("uid"), s(&agg_uid)),
                (CFString::new("private"), t()),
                (CFString::new("tapautostart"), t()),
                (CFString::new("taps"), CFArray::from_CFTypes(&[tap_entry.as_CFType()]).as_CFType()),
            ]);
            let st = AudioHardwareCreateAggregateDevice(desc.as_concrete_TypeRef().cast(), &mut this.aggregate);
            if st != 0 {
                return Err(format!("Couldn't create the capture device (error {st})."));
            }
            let st = AudioDeviceCreateIOProcID(this.aggregate, callback, client, &mut this.proc_id);
            if st != 0 {
                return Err(format!("Couldn't prepare the capture (error {st})."));
            }
            let st = AudioDeviceStart(this.aggregate, this.proc_id);
            if st != 0 {
                return Err(format!(
                    "Couldn't start the capture (error {st}). Check System Settings › \
                     Privacy & Security › Screen & System Audio Recording."
                ));
            }
            Ok(this)
        }
    }
}

impl Drop for SystemTap {
    fn drop(&mut self) {
        unsafe {
            if !self.proc_id.is_null() {
                AudioDeviceStop(self.aggregate, self.proc_id);
                AudioDeviceDestroyIOProcID(self.aggregate, self.proc_id);
            }
            if self.aggregate != UNKNOWN {
                AudioHardwareDestroyAggregateDevice(self.aggregate);
            }
            if self.tap != UNKNOWN {
                AudioHardwareDestroyProcessTap(self.tap);
            }
        }
    }
}
