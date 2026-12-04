//! Linux backend: PulseAudio's API (also served by PipeWire) through libpulse.
//!
//! Outputs are sinks. Sharing loads `module-combine-sink`; the equalizer
//! loads a `module-null-sink` that apps play into (see `eq::linux`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Mutex;

use libpulse_binding as pa;
use pa::callbacks::ListResult;
use pa::context::{Context, FlagSet, State};
use pa::mainloop::standard::{IterateResult, Mainloop};
use pa::operation::{Operation, State as OpState};
use pa::volume::{ChannelVolumes, Volume};

use super::{DeviceId, OutputDevice, Transport, UNKNOWN};

/// PulseAudio/PipeWire can combine sinks.
pub const CAN_SHARE: bool = true;
/// Shown under the shared outputs' volume sliders.
pub const SHARE_VOLUME_NOTE: &str = "Each output keeps its own volume: use these sliders.";

/// Name of the virtual sink the equalizer listens to.
pub const EQ_SINK: &str = "podboost_eq";

/// While the equalizer runs, apps play into `EQ_SINK` and the "default
/// output" the user sees is the real sink the EQ plays to: its name lives here.
static EQ_TARGET: Mutex<Option<String>> = Mutex::new(None);

/// A synchronous libpulse connection (one per thread).
// Field order matters: the context must be freed before its main loop.
struct Pa {
    ctx: Context,
    ml: Mainloop,
}

impl Drop for Pa {
    fn drop(&mut self) {
        self.ctx.disconnect();
    }
}

impl Pa {
    fn connect() -> Result<Self, String> {
        let mut ml = Mainloop::new().ok_or("Couldn't start the audio client.")?;
        let mut props = pa::proplist::Proplist::new().ok_or("Couldn't start the audio client.")?;
        let _ = props.set_str(pa::proplist::properties::APPLICATION_NAME, "PodBoost");
        let _ = props.set_str(pa::proplist::properties::APPLICATION_ICON_NAME, "io.github._1985epma.PodBoost");
        let mut ctx = Context::new_with_proplist(&ml, "PodBoost", &props).ok_or("Couldn't start the audio client.")?;
        ctx.connect(None, FlagSet::NOFLAGS, None)
            .map_err(|e| format!("Couldn't reach PulseAudio/PipeWire: {e}"))?;
        loop {
            match ml.iterate(true) {
                IterateResult::Success(_) => {}
                _ => return Err("The audio server stopped answering.".into()),
            }
            match ctx.get_state() {
                State::Ready => return Ok(Pa { ctx, ml }),
                State::Failed | State::Terminated => {
                    return Err("Couldn't reach PulseAudio/PipeWire. Is the sound server running?".into());
                }
                _ => {}
            }
        }
    }

    fn wait<T: ?Sized>(&mut self, op: Operation<T>) {
        while op.get_state() == OpState::Running {
            if !matches!(self.ml.iterate(true), IterateResult::Success(_)) {
                return;
            }
        }
    }
}

thread_local! {
    static CONN: RefCell<Option<Pa>> = const { RefCell::new(None) };
}

/// Runs `f` with this thread's connection, reconnecting when needed.
fn with_pa<R>(f: impl FnOnce(&mut Pa) -> R) -> Result<R, String> {
    CONN.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_none_or(|p| p.ctx.get_state() != State::Ready) {
            *c = Some(Pa::connect()?);
        }
        Ok(f(c.as_mut().unwrap()))
    })
}

#[derive(Clone, Debug)]
pub struct Sink {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub owner_module: Option<u32>,
    pub driver: String,
    pub bus: Option<String>,
    pub api: Option<String>,
    pub form_factor: Option<String>,
    pub volume: ChannelVolumes,
}

/// PulseAudio indexes start at 0, which the app uses for "none".
fn id_of(index: u32) -> DeviceId {
    index + 1
}

pub fn sinks() -> Vec<Sink> {
    with_pa(|pa| {
        let out = Rc::new(RefCell::new(Vec::new()));
        let o = out.clone();
        let op = pa.ctx.introspect().get_sink_info_list(move |r| {
            if let ListResult::Item(i) = r {
                let get = |k: &str| i.proplist.get_str(k);
                o.borrow_mut().push(Sink {
                    index: i.index,
                    name: i.name.as_deref().unwrap_or_default().to_owned(),
                    description: i.description.as_deref().unwrap_or_default().to_owned(),
                    owner_module: i.owner_module,
                    driver: i.driver.as_deref().unwrap_or_default().to_owned(),
                    bus: get("device.bus"),
                    api: get("device.api"),
                    form_factor: get("device.form_factor"),
                    volume: i.volume,
                });
            }
        });
        pa.wait(op);
        out.take()
    })
    .unwrap_or_default()
}

fn transport_of(s: &Sink) -> Transport {
    let lname = s.name.to_lowercase();
    if s.driver.contains("combine") || s.name.starts_with("app.podboost.share") {
        Transport::Aggregate
    } else if s.bus.as_deref() == Some("bluetooth") || s.api.as_deref() == Some("bluez5") || lname.starts_with("bluez") {
        Transport::Bluetooth
    } else if s.bus.as_deref() == Some("usb") {
        Transport::Usb
    } else if lname.contains("hdmi") {
        Transport::Hdmi
    } else if s.driver.contains("null") || s.form_factor.is_none() && s.bus.is_none() && s.api.is_none() {
        Transport::Virtual
    } else if s.bus.as_deref() == Some("pci") || s.form_factor.as_deref() == Some("internal") {
        Transport::BuiltIn
    } else {
        Transport::Other
    }
}

pub fn output_devices() -> Vec<OutputDevice> {
    sinks()
        .into_iter()
        .filter(|s| s.name != EQ_SINK)
        .map(|s| OutputDevice {
            id: id_of(s.index),
            transport: transport_of(&s),
            name: if s.description.is_empty() { s.name.clone() } else { s.description.clone() },
            uid: s.name,
        })
        .collect()
}

fn server_default_sink() -> Option<String> {
    with_pa(|pa| {
        let out = Rc::new(RefCell::new(None));
        let o = out.clone();
        let op = pa.ctx.introspect().get_server_info(move |info| {
            *o.borrow_mut() = info.default_sink_name.as_deref().map(str::to_owned);
        });
        pa.wait(op);
        out.take()
    })
    .ok()
    .flatten()
}

/// Name of the sink the user is listening on (behind the EQ, if it's on).
pub fn default_sink_name() -> Option<String> {
    let name = server_default_sink()?;
    if name == EQ_SINK {
        return EQ_TARGET.lock().unwrap().clone().or(Some(name));
    }
    Some(name)
}

pub fn default_output() -> DeviceId {
    let Some(name) = default_sink_name() else { return UNKNOWN };
    sinks().into_iter().find(|s| s.name == name).map_or(UNKNOWN, |s| id_of(s.index))
}

fn sink_by_id(id: DeviceId) -> Option<Sink> {
    sinks().into_iter().find(|s| id_of(s.index) == id)
}

pub fn set_default_sink_name(name: &str) -> bool {
    with_pa(|pa| {
        let ok = Rc::new(RefCell::new(false));
        let o = ok.clone();
        let op = pa.ctx.set_default_sink(name, move |success| *o.borrow_mut() = success);
        pa.wait(op);
        ok.take()
    })
    .unwrap_or(false)
}

pub fn set_default_output(id: DeviceId) -> bool {
    let Some(sink) = sink_by_id(id) else { return false };
    let mut target = EQ_TARGET.lock().unwrap();
    if target.is_some() {
        // The EQ notices the new target and restarts there.
        *target = Some(sink.name);
        return true;
    }
    drop(target);
    set_default_sink_name(&sink.name)
}

pub fn volume(id: DeviceId) -> Option<f32> {
    let sink = sink_by_id(id)?;
    if transport_of(&sink) == Transport::Aggregate {
        return None; // each member has its own volume
    }
    Some((sink.volume.avg().0 as f32 / Volume::NORMAL.0 as f32).clamp(0.0, 1.0))
}

pub fn set_volume(id: DeviceId, v: f32) {
    let Some(sink) = sink_by_id(id) else { return };
    let mut cv = sink.volume;
    let channels = cv.len();
    cv.set(channels, Volume((v.clamp(0.0, 1.0) * Volume::NORMAL.0 as f32) as u32));
    let _ = with_pa(|pa| {
        let op = pa.ctx.introspect().set_sink_volume_by_index(sink.index, &cv, None);
        pa.wait(op);
    });
}

/// Loads a server module; returns its index.
pub fn load_module(name: &str, args: &str) -> Result<u32, String> {
    with_pa(|pa| {
        let idx = Rc::new(RefCell::new(u32::MAX));
        let i = idx.clone();
        let op = pa.ctx.introspect().load_module(name, args, move |n| *i.borrow_mut() = n);
        pa.wait(op);
        idx.take()
    })
    .and_then(|i| if i == u32::MAX { Err(format!("The sound server refused to load {name}.")) } else { Ok(i) })
}

pub fn unload_module(index: u32) {
    let _ = with_pa(|pa| {
        let op = pa.ctx.introspect().unload_module(index, |_| {});
        pa.wait(op);
    });
}

/// (index, name, argument) of every loaded module.
fn modules() -> Vec<(u32, String, String)> {
    with_pa(|pa| {
        let out = Rc::new(RefCell::new(Vec::new()));
        let o = out.clone();
        let op = pa.ctx.introspect().get_module_info_list(move |r| {
            if let ListResult::Item(m) = r {
                o.borrow_mut().push((
                    m.index,
                    m.name.as_deref().unwrap_or_default().to_owned(),
                    m.argument.as_deref().unwrap_or_default().to_owned(),
                ));
            }
        });
        pa.wait(op);
        out.take()
    })
    .unwrap_or_default()
}

/// Unloads modules a crashed PodBoost may have left loaded (the EQ sink
/// would otherwise keep swallowing all audio).
pub fn cleanup_leftovers() {
    for (index, name, arg) in modules() {
        if name == "module-null-sink" && arg.contains(&format!("sink_name={EQ_SINK}")) {
            unload_module(index);
        }
    }
}

/// Quotes a sink description for a module argument.
fn description_arg(desc: &str) -> String {
    format!("sink_properties='device.description=\"{}\"'", desc.replace(['\'', '"'], ""))
}

/// Combines several sinks into one ("PodBoost Share") and returns its id.
pub fn create_multi_output(name: &str, uid: &str, sub_uids: &[String]) -> Result<DeviceId, String> {
    if sub_uids.len() < 2 {
        return Err("Pick at least two outputs to share.".into());
    }
    let args = format!("sink_name={uid} slaves={} {}", sub_uids.join(","), description_arg(name));
    load_module("module-combine-sink", &args)?;
    sinks()
        .into_iter()
        .find(|s| s.name == uid)
        .map(|s| id_of(s.index))
        .ok_or_else(|| "The shared output didn't appear.".to_owned())
}

pub fn destroy_aggregate(id: DeviceId) {
    if let Some(m) = sink_by_id(id).and_then(|s| s.owner_module) {
        unload_module(m);
    }
}

pub fn devices_with_uid_prefix(prefix: &str) -> Vec<DeviceId> {
    sinks().into_iter().filter(|s| s.name.starts_with(prefix)).map(|s| id_of(s.index)).collect()
}

/// For the EQ: loads the virtual sink and routes apps into it. Returns the
/// module index and the real sink the EQ must play to.
pub fn eq_begin() -> Result<(u32, String), String> {
    cleanup_leftovers();
    let target = server_default_sink().filter(|n| n != EQ_SINK).ok_or("No audio output available.")?;
    let args = format!("sink_name={EQ_SINK} rate=48000 channels=2 {}", description_arg("PodBoost EQ"));
    let module = load_module("module-null-sink", &args)?;
    *EQ_TARGET.lock().unwrap() = Some(target.clone());
    Ok((module, target))
}

/// Sends apps into the EQ sink (once its output stream is playing).
pub fn eq_route_apps() -> bool {
    set_default_sink_name(EQ_SINK)
}

/// For the EQ: the sink it should play to now (the user may have picked another).
#[allow(dead_code)]
pub fn eq_target() -> Option<String> {
    EQ_TARGET.lock().unwrap().clone()
}

/// Undoes `eq_begin`: apps go back to the real sink and the virtual one goes away.
pub fn eq_end(module: u32) {
    let target = EQ_TARGET.lock().unwrap().take();
    if let Some(t) = target {
        set_default_sink_name(&t);
    }
    unload_module(module);
}
