//! Linux backend: BlueZ over D-Bus for devices and connections, plus Apple's
//! AAP protocol on an L2CAP socket for per-bud battery and noise control.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use zbus::blocking::{Connection, Proxy, fdo::ObjectManagerProxy};
use zbus::zvariant::OwnedValue;

use super::aap::{self, Battery, Message};
use super::{
    ADAPTIVE_PRODUCT_IDS, ANC_PRODUCT_IDS, APPLE_VENDOR_ID, AudioPeer, ListeningMode, Pod, ProfilerEntry,
    looks_like_pods, normalize_address,
};

/// Linux lets us change the mode through AAP.
pub const NOISE_CONTROL: bool = true;

const BLUEZ: &str = "org.bluez";
const DEVICE: &str = "org.bluez.Device1";
const ADAPTER: &str = "org.bluez.Adapter1";
const BATTERY: &str = "org.bluez.Battery1";
/// Wait this long before retrying an AAP connection that failed.
const AAP_RETRY: Duration = Duration::from_secs(20);

fn bus() -> Option<&'static Connection> {
    static BUS: OnceLock<Option<Connection>> = OnceLock::new();
    BUS.get_or_init(|| match Connection::system() {
        Ok(c) => Some(c),
        Err(e) => {
            eprintln!("PodBoost: no D-Bus system bus ({e}); Bluetooth features are off.");
            None
        }
    })
    .as_ref()
}

type Props = HashMap<String, OwnedValue>;

/// One BlueZ object (adapter or device) with its interfaces' properties.
struct Object {
    path: String,
    ifaces: HashMap<String, Props>,
}

fn objects() -> Vec<Object> {
    let Some(bus) = bus() else { return vec![] };
    let Ok(om) = ObjectManagerProxy::builder(bus).destination(BLUEZ).and_then(|b| b.path("/")).and_then(|b| b.build())
    else {
        return vec![];
    };
    let Ok(all) = om.get_managed_objects() else { return vec![] };
    all.into_iter()
        .map(|(path, ifaces)| Object {
            path: path.to_string(),
            ifaces: ifaces.into_iter().map(|(name, props)| (name.to_string(), props)).collect(),
        })
        .collect()
}

fn prop<T: TryFrom<OwnedValue>>(props: &Props, key: &str) -> Option<T> {
    props.get(key)?.try_clone().ok()?.try_into().ok()
}

/// `bluetooth:v004Cp2014d0B47` → (vendor 0x004C, product 0x2014).
fn parse_modalias(m: &str) -> (Option<u32>, Option<u32>) {
    let rest = m.split_once(':').map_or(m, |(_, r)| r);
    let field = |tag: char| -> Option<u32> {
        let start = rest.find(tag)? + 1;
        u32::from_str_radix(rest.get(start..start + 4)?, 16).ok()
    };
    (field('v'), field('p'))
}

/// A paired device as BlueZ reports it.
struct Device {
    path: String,
    address: String,
    name: String,
    connected: bool,
    class: Option<u32>,
    icon: Option<String>,
    vendor: Option<u32>,
    product: Option<u32>,
    battery: Option<u8>,
}

fn paired_devices() -> Vec<Device> {
    objects()
        .into_iter()
        .filter_map(|o| {
            let d = o.ifaces.get(DEVICE)?;
            if !prop::<bool>(d, "Paired").unwrap_or(false) {
                return None;
            }
            let address = normalize_address(&prop::<String>(d, "Address")?);
            let (vendor, product) =
                prop::<String>(d, "Modalias").map(|m| parse_modalias(&m)).unwrap_or((None, None));
            Some(Device {
                name: prop::<String>(d, "Alias").or_else(|| prop(d, "Name")).unwrap_or_else(|| address.clone()),
                connected: prop::<bool>(d, "Connected").unwrap_or(false),
                class: prop(d, "Class"),
                icon: prop(d, "Icon"),
                battery: o.ifaces.get(BATTERY).and_then(|b| prop::<u8>(b, "Percentage")),
                path: o.path,
                address,
                vendor,
                product,
            })
        })
        .collect()
}

pub fn bluetooth_powered() -> bool {
    objects().iter().any(|o| o.ifaces.get(ADAPTER).is_some_and(|a| prop::<bool>(a, "Powered").unwrap_or(false)))
}

pub fn list_pods(_profiler: &HashMap<String, ProfilerEntry>) -> Vec<Pod> {
    let mut pods: Vec<Pod> = paired_devices()
        .into_iter()
        .filter(|d| d.vendor == Some(APPLE_VENDOR_ID) || looks_like_pods(&d.name))
        .map(|d| {
            let mut pod = Pod {
                connected: d.connected,
                product_id: d.product,
                supports_anc: d.product.is_some_and(|p| ANC_PRODUCT_IDS.contains(&p)),
                supports_adaptive: d.product.is_some_and(|p| ADAPTIVE_PRODUCT_IDS.contains(&p)),
                ..Default::default()
            };
            if d.connected {
                let session = aap_session(&d.address);
                let b = *session.battery.lock().unwrap();
                pod.left = b.left;
                pod.right = b.right;
                pod.case_level = b.case_level;
                pod.single = b.single;
                let raw = session.mode.load(Ordering::Relaxed);
                if raw != 0 {
                    pod.mode_raw = Some(raw);
                    pod.mode = ListeningMode::from_u8(raw);
                    pod.supports_anc = true;
                }
                // No AAP data (yet): BlueZ's own reading is one overall level.
                if pod.min_level().is_none() {
                    pod.single = d.battery;
                }
            } else {
                close_aap(&d.address);
            }
            pod.address = d.address;
            pod.name = d.name;
            pod
        })
        .collect();
    pods.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.cmp(&b.name)));
    pods
}

pub fn paired_audio_devices(_profiler: &HashMap<String, ProfilerEntry>) -> Vec<AudioPeer> {
    const MAJOR_AUDIO: u32 = 0x04;
    let mut peers: Vec<AudioPeer> = paired_devices()
        .into_iter()
        .filter(|d| {
            d.class.is_some_and(|c| (c >> 8) & 0x1F == MAJOR_AUDIO)
                || d.icon.as_deref().is_some_and(|i| i.starts_with("audio-"))
        })
        .map(|d| AudioPeer { address: d.address, name: d.name, connected: d.connected })
        .collect();
    peers.sort_by(|a, b| a.name.cmp(&b.name));
    peers
}

fn device_call(address: &str, method: &str) -> Result<(), String> {
    let bus = bus().ok_or("Bluetooth isn't available (no D-Bus system bus).")?;
    let path = paired_devices()
        .into_iter()
        .find(|d| d.address == address)
        .map(|d| d.path)
        .ok_or("Headphones not found.")?;
    let proxy = Proxy::new(bus, BLUEZ, path.as_str(), DEVICE).map_err(|e| e.to_string())?;
    proxy.call_method(method, &()).map(|_| ()).map_err(|e| {
        let msg = e.to_string();
        let msg = msg.rsplit_once(": ").map_or(msg.as_str(), |(_, m)| m).to_owned();
        format!("Bluetooth said: {msg}")
    })
}

/// Connects the headphones. Blocks for a few seconds: call it off the UI thread.
pub fn connect(address: &str) -> Result<(), String> {
    device_call(address, "Connect")
        .map_err(|e| format!("Couldn't connect. Open the case near the computer and try again. ({e})"))
}

pub fn disconnect(address: &str) -> Result<(), String> {
    close_aap(address);
    device_call(address, "Disconnect").map_err(|e| format!("Couldn't disconnect. ({e})"))
}

pub fn set_listening_mode(address: &str, mode: ListeningMode) -> Result<(), String> {
    let session = SESSIONS.lock().unwrap().get(address).cloned();
    let Some(session) = session.filter(|s| s.alive.load(Ordering::SeqCst)) else {
        return Err("Still talking to the headphones; try again in a moment.".into());
    };
    let fd = session.fd.lock().unwrap();
    let Some(fd) = fd.as_ref() else { return Err("The headphones aren't answering.".into()) };
    write_packet(fd, &aap::set_noise_control(mode as u8))
        .map_err(|e| format!("Couldn't change the mode ({e})."))?;
    session.mode.store(mode as u8, Ordering::Relaxed);
    Ok(())
}

/// Everything is read live on Linux.
pub fn read_profiler() -> HashMap<String, ProfilerEntry> {
    HashMap::new()
}

// ---------------------------------------------------------------- AAP over L2CAP

/// One AAP connection to a pair of headphones, read on its own thread.
struct Session {
    fd: Mutex<Option<OwnedFd>>,
    alive: AtomicBool,
    started: Instant,
    battery: Mutex<Battery>,
    /// Last listening mode reported (0: unknown).
    mode: AtomicU8,
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Arc<Session>>>> = LazyLock::new(Mutex::default);

/// The session for these headphones, (re)starting it when needed.
fn aap_session(address: &str) -> Arc<Session> {
    let mut map = SESSIONS.lock().unwrap();
    if let Some(s) = map.get(address)
        && (s.alive.load(Ordering::SeqCst) || s.started.elapsed() < AAP_RETRY)
    {
        return s.clone();
    }
    let session = Arc::new(Session {
        fd: Mutex::new(None),
        alive: AtomicBool::new(true),
        started: Instant::now(),
        battery: Mutex::new(Battery::default()),
        mode: AtomicU8::new(0),
    });
    map.insert(address.to_owned(), session.clone());
    let (addr, s) = (address.to_owned(), session.clone());
    std::thread::spawn(move || {
        if let Err(e) = run_session(&addr, &s) {
            eprintln!("PodBoost: AAP with {addr}: {e}");
        }
        s.alive.store(false, Ordering::SeqCst);
        s.fd.lock().unwrap().take();
    });
    session
}

fn close_aap(address: &str) {
    let session = SESSIONS.lock().unwrap().remove(address);
    if let Some(s) = session
        && let Some(fd) = s.fd.lock().unwrap().as_ref()
    {
        // Wakes the reader thread, which then closes the socket.
        unsafe { libc::shutdown(fd.as_raw_fd(), libc::SHUT_RDWR) };
    }
}

#[repr(C)]
struct SockaddrL2 {
    family: libc::sa_family_t,
    psm: u16,
    bdaddr: [u8; 6],
    cid: u16,
    bdaddr_type: u8,
}

fn open_l2cap(address: &str) -> Result<OwnedFd, String> {
    let mut bdaddr = [0u8; 6];
    let parts: Vec<u8> = address.split(':').filter_map(|p| u8::from_str_radix(p, 16).ok()).collect();
    if parts.len() != 6 {
        return Err(format!("bad address {address}"));
    }
    // bdaddr_t is little-endian.
    for (i, b) in parts.iter().rev().enumerate() {
        bdaddr[i] = *b;
    }
    const BTPROTO_L2CAP: i32 = 0;
    let fd = unsafe { libc::socket(libc::AF_BLUETOOTH, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, BTPROTO_L2CAP) };
    if fd < 0 {
        return Err(format!("socket: {}", std::io::Error::last_os_error()));
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let addr = SockaddrL2 {
        family: libc::AF_BLUETOOTH as libc::sa_family_t,
        psm: aap::PSM.to_le(),
        bdaddr,
        cid: 0,
        bdaddr_type: 0, // BR/EDR
    };
    let r = unsafe {
        libc::connect(
            fd.as_raw_fd(),
            (&raw const addr).cast(),
            size_of::<SockaddrL2>() as libc::socklen_t,
        )
    };
    if r < 0 {
        return Err(format!("connect: {}", std::io::Error::last_os_error()));
    }
    Ok(fd)
}

fn write_packet(fd: &OwnedFd, p: &[u8]) -> std::io::Result<()> {
    let n = unsafe { libc::write(fd.as_raw_fd(), p.as_ptr().cast(), p.len()) };
    if n < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
}

fn run_session(address: &str, s: &Session) -> Result<(), String> {
    let fd = open_l2cap(address)?;
    for packet in [&aap::HANDSHAKE[..], &aap::SET_FEATURES, &aap::REQUEST_NOTIFICATIONS] {
        write_packet(&fd, packet).map_err(|e| format!("write: {e}"))?;
        std::thread::sleep(Duration::from_millis(50));
    }
    let raw = fd.as_raw_fd();
    *s.fd.lock().unwrap() = Some(fd);
    let mut buf = [0u8; 1024];
    loop {
        let n = unsafe { libc::read(raw, buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            return Ok(()); // closed (headphones gone or we shut it down)
        }
        match aap::parse(&buf[..n as usize]) {
            Message::Battery(b) => *s.battery.lock().unwrap() = b,
            Message::NoiseControl(m) => s.mode.store(m, Ordering::Relaxed),
            Message::Other => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_modalias() {
        assert_eq!(parse_modalias("bluetooth:v004Cp2014d0B47"), (Some(0x4C), Some(0x2014)));
        assert_eq!(parse_modalias("usb:v05ACp0265d0001"), (Some(0x05AC), Some(0x0265)));
        assert_eq!(parse_modalias("junk"), (None, None));
    }
}
