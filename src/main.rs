//! PodBoost: AirPods enhancements for macOS, Linux and Windows.
//! Battery and alerts, quick connect, noise control, output/volume, an
//! equalizer with volume boost, firmware updates and audio sharing.

// No console window behind the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod audio;
mod bluetooth;
mod demo;
mod eq;
mod firmware;
mod platform;
mod settings;
mod ui_kit;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, pos2, vec2};
use ui_kit as kit;

use bluetooth::{AudioPeer, ListeningMode, Pod, ProfilerEntry};
use audio::{DeviceId, OutputDevice};
use eq::{EqEngine, EqParams};
use settings::Settings;

const REFRESH_EVERY: Duration = Duration::from_secs(2);
/// Time for macOS to put the window on screen before anything that may wait
/// for a permission prompt.
const WINDOW_SHOW_DELAY: Duration = Duration::from_millis(400);
const PROFILER_EVERY: Duration = Duration::from_secs(60);
/// While waiting for a firmware update, read the version more often.
const PROFILER_EVERY_WATCHING: Duration = Duration::from_secs(20);
const FIRMWARE_CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
const FIRMWARE_WATCH_LIMIT: Duration = Duration::from_secs(90 * 60);
const SHARE_UID_PREFIX: &str = "app.podboost.share";
const SHARE_COLOR: Color32 = Color32::from_rgb(45, 205, 190);

enum Job {
    Connected { name: String, switch_output: bool, result: Result<(), String> },
    Disconnected(Result<(), String>),
}

/// Waiting for macOS to install new AirPods firmware.
struct FirmwareWatch {
    address: String,
    from: Option<String>,
    started: Instant,
    #[cfg(target_os = "macos")]
    _awake: Option<firmware::KeepAwake>,
}

/// The multi-output device that plays the same audio on several outputs.
#[derive(Clone)]
struct Share {
    id: DeviceId,
    /// (uid, name) of each output, in order; the first is the clock master.
    members: Vec<(String, String)>,
    /// Output to go back to when sharing stops.
    previous: Option<String>,
    /// Still has to become the default output (Core Audio may need a moment).
    make_default: bool,
}

type FirmwareList = Option<Result<HashMap<String, String>, String>>;

struct PodBoostApp {
    settings: Settings,
    settings_dirty: Option<Instant>,

    bt_on: bool,
    pods: Vec<Pod>,
    profiler: Arc<Mutex<HashMap<String, ProfilerEntry>>>,
    profiler_busy: Arc<AtomicBool>,
    /// Set when fresh system_profiler data has arrived.
    profiler_fresh: Arc<AtomicBool>,
    last_profiler: Option<Instant>,
    last_refresh: Option<Instant>,
    /// When the first frame was drawn. The first Bluetooth call and starting
    /// the EQ can wait for a macOS permission prompt, so they run only once
    /// the window is on screen (shortly after that frame).
    first_frame_at: Option<Instant>,
    start_eq_after_launch: bool,
    alerted: HashSet<String>,
    title: String,
    /// Last noise control mode seen/chosen per headphone. macOS only reports
    /// the mode after it changes; until then it returns 0 ("unknown").
    known_modes: HashMap<String, ListeningMode>,

    outputs: Vec<OutputDevice>,
    default_out: DeviceId,
    volume: Option<f32>,
    /// Paired Bluetooth audio devices of any brand.
    peers: Vec<AudioPeer>,

    fw_latest: Arc<Mutex<FirmwareList>>,
    fw_busy: Arc<AtomicBool>,
    fw_checked: Option<Instant>,
    fw_assistant: bool,
    fw_watch: Option<FirmwareWatch>,

    share: Option<Share>,
    /// Output UIDs picked for sharing, in the order they were picked.
    share_pick: Vec<String>,
    share_pick_init: bool,
    /// After connecting from the Share card, pick that output once it shows up.
    pending_pick: Option<(String, Instant)>,

    busy: Option<String>,
    jobs_tx: Sender<Job>,
    jobs_rx: Receiver<Job>,
    /// After connecting, switch the audio output to these headphones (until the deadline).
    pending_switch: Option<(String, Instant)>,
    status: Option<(String, bool, Instant)>,

    eq_params: Arc<EqParams>,
    eq: Option<EqEngine>,
    eq_error: Option<String>,

    /// Demo mode (README screenshots): fictional data, no system calls.
    demo: bool,
    shots: Option<demo::Shots>,
}

impl PodBoostApp {
    fn new() -> Self {
        let mut app = Self::base(Settings::load());
        audio::cleanup_leftovers();
        // A shared output left behind by a crash would keep the audio routed.
        for id in audio::devices_with_uid_prefix(SHARE_UID_PREFIX) {
            audio::destroy_aggregate(id);
        }
        app.refresh_audio();
        app.start_eq_after_launch = app.settings.eq_enabled;
        app
    }

    /// Demo mode that saves one screenshot per card into `dir`, then quits.
    fn new_demo(dir: std::path::PathBuf) -> Self {
        let mut app = Self::base(demo::settings());
        app.demo = true;
        app.shots = Some(demo::Shots::new(dir));
        app.pods = demo::pods();
        app.outputs = demo::outputs();
        app.default_out = 1;
        app.volume = Some(0.62);
        app.peers = demo::peers();
        app.share_pick = demo::share_pick();
        app.share_pick_init = true;
        *app.fw_latest.lock().unwrap() = Some(Ok(demo::firmware_list()));
        app.fw_checked = Some(Instant::now());
        app.last_refresh = Some(Instant::now());
        app.last_profiler = Some(Instant::now());
        app
    }

    /// The app state with no system calls made yet.
    fn base(settings: Settings) -> Self {
        let eq_params = Arc::new(EqParams::new());
        eq_params.set(&settings.gains, settings.boost);
        let (jobs_tx, jobs_rx) = channel();
        Self {
            settings,
            settings_dirty: None,
            bt_on: true,
            pods: vec![],
            profiler: Arc::default(),
            profiler_busy: Arc::default(),
            profiler_fresh: Arc::default(),
            last_profiler: None,
            last_refresh: None,
            first_frame_at: None,
            start_eq_after_launch: false,
            alerted: HashSet::new(),
            title: String::new(),
            known_modes: HashMap::new(),
            outputs: vec![],
            default_out: 0,
            volume: None,
            peers: vec![],
            fw_latest: Arc::default(),
            fw_busy: Arc::default(),
            fw_checked: None,
            fw_assistant: false,
            fw_watch: None,
            share: None,
            share_pick: vec![],
            share_pick_init: false,
            pending_pick: None,
            busy: None,
            jobs_tx,
            jobs_rx,
            pending_switch: None,
            status: None,
            eq_params,
            eq: None,
            eq_error: None,
            demo: false,
            shots: None,
        }
    }

    /// Is the equalizer running (or shown as running in demo mode)?
    fn eq_on(&self) -> bool {
        self.eq.is_some() || (self.demo && self.settings.eq_enabled)
    }

    /// In demo mode, scrolls the card that starts at `top` into view when the
    /// screenshot tour asks for it.
    fn scroll_mark(&self, ui: &mut egui::Ui, card: &str, top: f32) {
        if self.shots.as_ref().and_then(|s| s.scroll_target()) == Some(card) {
            let r = ui.min_rect();
            let rect = egui::Rect::from_x_y_ranges(r.x_range(), top..=r.bottom());
            ui.scroll_to_rect_animation(rect, Some(egui::Align::TOP), egui::style::ScrollAnimation::none());
        }
    }

    /// Demo mode: drives the screenshot tour instead of touching the system.
    fn demo_logic(&mut self, ctx: &egui::Context) {
        self.update_title(ctx);
        let Some(shots) = &mut self.shots else { return };
        ctx.request_repaint();
        match shots.step() {
            demo::Step::Wait => {}
            demo::Step::Capture(slot) => {
                let c = ctx.clone();
                ctx.request_screenshot(move |image| {
                    *slot.lock().unwrap() = Some(image);
                    c.request_repaint();
                });
            }
            demo::Step::Finished => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    fn selected_pod(&self) -> Option<&Pod> {
        self.settings
            .selected
            .as_ref()
            .and_then(|a| self.pods.iter().find(|p| &p.address == a))
            .or_else(|| self.pods.iter().find(|p| p.connected))
            .or(self.pods.first())
    }

    fn refresh(&mut self) {
        if self.demo {
            return;
        }
        self.bt_on = bluetooth::bluetooth_powered();
        let profiler = self.profiler.lock().unwrap().clone();
        self.pods = bluetooth::list_pods(&profiler);
        for pod in self.pods.iter_mut().filter(|p| p.connected) {
            match pod.mode {
                Some(m) => {
                    self.known_modes.insert(pod.address.clone(), m);
                }
                None => pod.mode = self.known_modes.get(&pod.address).copied(),
            }
        }
        self.peers = bluetooth::paired_audio_devices(&profiler);
        self.refresh_audio();
        self.last_refresh = Some(Instant::now());
        self.sync_share();
    }

    fn refresh_audio(&mut self) {
        self.outputs = audio::output_devices();
        self.default_out = audio::default_output();
        self.volume = audio::volume(self.default_out);
    }

    /// Keeps the shared output in step with what Core Audio reports.
    fn sync_share(&mut self) {
        if let Some((name, deadline)) = self.pending_pick.clone() {
            if Instant::now() > deadline {
                self.pending_pick = None;
            } else if let Some(d) = self.outputs.iter().find(|d| names_match(&d.name, &name)) {
                if !self.share_pick.contains(&d.uid) {
                    self.share_pick.push(d.uid.clone());
                }
                self.pending_pick = None;
            }
        }
        let Some(share) = &mut self.share else { return };
        if !self.outputs.iter().any(|d| d.id == share.id) {
            if !share.make_default {
                self.share = None; // removed outside the app
            }
            return;
        }
        if share.make_default {
            if audio::set_default_output(share.id) {
                share.make_default = false;
                self.default_out = share.id;
                self.volume = None;
            }
        } else if self.default_out != share.id {
            // Another output was picked (here or in macOS): sharing is over.
            self.stop_share();
            self.set_status("Stopped sharing", false);
        }
    }

    fn start_share(&mut self) {
        let current = self.outputs.iter().find(|d| d.id == self.default_out).map(|d| d.uid.clone());
        let mut members: Vec<(String, String)> = self
            .share_pick
            .iter()
            .filter_map(|u| self.outputs.iter().find(|d| &d.uid == u).map(|d| (d.uid.clone(), d.name.clone())))
            .collect();
        // The output playing now is the clock master: the others follow it.
        if let Some(pos) = members.iter().position(|(u, _)| Some(u) == current.as_ref()) {
            let m = members.remove(pos);
            members.insert(0, m);
        }
        let uids: Vec<String> = members.iter().map(|(u, _)| u.clone()).collect();
        let uid = format!("{SHARE_UID_PREFIX}.{}", std::process::id());
        match audio::create_multi_output("PodBoost Share", &uid, &uids) {
            Ok(id) => {
                let n = members.len();
                self.share = Some(Share { id, members, previous: current, make_default: true });
                self.outputs = audio::output_devices();
                self.sync_share();
                self.set_status(format!("Sharing audio to {n} outputs"), false);
            }
            Err(e) => self.set_status(e, true),
        }
    }

    fn stop_share(&mut self) {
        let Some(share) = self.share.take() else { return };
        let was_default = audio::default_output() == share.id;
        if was_default {
            let back = share
                .previous
                .iter()
                .chain(share.members.iter().map(|(u, _)| u))
                .find_map(|u| self.outputs.iter().find(|d| &d.uid == u && d.id != share.id))
                .map(|d| d.id);
            if let Some(id) = back {
                audio::set_default_output(id);
            }
        }
        audio::destroy_aggregate(share.id);
        self.outputs = audio::output_devices().into_iter().filter(|d| d.id != share.id).collect();
        self.default_out = audio::default_output();
        self.volume = audio::volume(self.default_out);
    }

    fn check_firmware_latest(&mut self, ctx: &egui::Context) {
        if self.fw_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        self.fw_checked = Some(Instant::now());
        let (slot, busy, ctx) = (self.fw_latest.clone(), self.fw_busy.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = firmware::fetch_latest();
            *slot.lock().unwrap() = Some(result);
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    /// Announces firmware changes (an update finished) and ends the watch.
    fn check_firmware_changes(&mut self) {
        let mut changed = false;
        for pod in &self.pods {
            let Some(new) = pod.firmware.clone() else { continue };
            let old = self.settings.firmware_seen.insert(pod.address.clone(), new.clone());
            if old.as_ref() == Some(&new) {
                continue;
            }
            changed = true;
            if let Some(old) = old {
                notify("AirPods updated", &format!("{}: firmware {old} → {new}.", pod.name));
                self.status = Some((format!("{} updated to {new}", pod.name), false, Instant::now()));
            }
            if self.fw_watch.as_ref().is_some_and(|w| w.address == pod.address && w.from.as_ref() != Some(&new)) {
                self.fw_watch = None;
            }
        }
        if changed {
            self.mark_dirty();
        }
        if self.fw_watch.as_ref().is_some_and(|w| w.started.elapsed() > FIRMWARE_WATCH_LIMIT) {
            self.fw_watch = None;
            notify(
                "Firmware update",
                &format!(
                    "No update arrived in 90 minutes. Keep the AirPods in the case, charging and near the {}, then try again.",
                    platform::COMPUTER
                ),
            );
        }
    }

    fn refresh_profiler(&mut self, ctx: &egui::Context) {
        if self.profiler_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        self.last_profiler = Some(Instant::now());
        let (map, busy, ctx) = (self.profiler.clone(), self.profiler_busy.clone(), ctx.clone());
        let fresh = self.profiler_fresh.clone();
        std::thread::spawn(move || {
            let data = bluetooth::read_profiler();
            *map.lock().unwrap() = data;
            fresh.store(true, Ordering::SeqCst);
            busy.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        self.status = Some((msg.into(), error, Instant::now()));
    }

    /// `switch_output`: make it the audio output once it shows up.
    fn connect(&mut self, address: &str, name: &str, switch_output: bool, ctx: &egui::Context) {
        self.busy = Some(format!("Connecting {name}…"));
        let (tx, addr, name, ctx) = (self.jobs_tx.clone(), address.to_owned(), name.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let result = bluetooth::connect(&addr);
            let _ = tx.send(Job::Connected { name, switch_output, result });
            ctx.request_repaint();
        });
    }

    fn disconnect(&mut self, pod: &Pod, ctx: &egui::Context) {
        self.busy = Some(format!("Disconnecting {}…", pod.name));
        let (tx, addr, ctx) = (self.jobs_tx.clone(), pod.address.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = bluetooth::disconnect(&addr);
            let _ = tx.send(Job::Disconnected(r));
            ctx.request_repaint();
        });
    }

    fn handle_jobs(&mut self) {
        while let Ok(job) = self.jobs_rx.try_recv() {
            self.busy = None;
            match job {
                Job::Connected { name, switch_output, result: Ok(()) } => {
                    self.set_status(format!("{name} connected."), false);
                    let deadline = Instant::now() + Duration::from_secs(10);
                    if switch_output {
                        self.pending_switch = Some((name, deadline));
                    } else {
                        self.pending_pick = Some((name, deadline));
                    }
                }
                Job::Disconnected(Ok(())) => self.set_status("Disconnected.", false),
                Job::Connected { result: Err(e), .. } | Job::Disconnected(Err(e)) => self.set_status(e, true),
            }
            self.refresh();
        }
    }

    /// After connecting, wait for the headphones to show up in Core Audio and use them as output.
    fn try_pending_switch(&mut self) {
        let Some((name, deadline)) = self.pending_switch.clone() else { return };
        if Instant::now() > deadline {
            self.pending_switch = None;
            return;
        }
        let Some(pod) = self.pods.iter().find(|p| p.name == name) else { return };
        if let Some(dev) = self.outputs.iter().find(|d| pod.matches_output(&d.name)) {
            if dev.id != self.default_out {
                audio::set_default_output(dev.id);
                self.default_out = dev.id;
                self.volume = audio::volume(dev.id);
            }
            self.pending_switch = None;
        }
    }

    fn check_battery_alerts(&mut self) {
        if !self.settings.alerts {
            return;
        }
        let threshold = self.settings.threshold;
        let mut to_notify = vec![];
        for pod in self.pods.iter().filter(|p| p.connected) {
            for (part, level) in [("left bud", pod.left), ("right bud", pod.right), ("battery", pod.single)] {
                let Some(level) = level else { continue };
                let key = format!("{}|{part}", pod.address);
                if level <= threshold {
                    if self.alerted.insert(key) {
                        to_notify.push(format!("{}: {part} at {level}%.", pod.name));
                    }
                } else if level > threshold.saturating_add(5) {
                    self.alerted.remove(&key);
                }
            }
        }
        for body in to_notify {
            notify("Low battery", &body);
        }
    }

    fn start_eq(&mut self) {
        self.eq = None;
        match EqEngine::start(self.eq_params.clone()) {
            Ok(engine) => {
                self.eq = Some(engine);
                self.eq_error = None;
            }
            Err(e) => self.eq_error = Some(e),
        }
    }

    fn set_eq_enabled(&mut self, on: bool) {
        if on {
            self.start_eq();
        } else {
            self.eq = None; // Drop restores normal audio
            self.eq_error = None;
        }
        self.settings.eq_enabled = self.eq.is_some();
        self.mark_dirty();
    }

    fn mark_dirty(&mut self) {
        self.settings_dirty.get_or_insert_with(Instant::now);
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match self.selected_pod() {
            Some(p) if p.connected => match p.min_level() {
                Some(l) => format!("PodBoost: {} · {l}%", p.name),
                None => format!("PodBoost: {}", p.name),
            },
            _ => "PodBoost".to_owned(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

/// Same device under two names ("AirPods Pro" vs "AirPods Pro EPMA", or
/// Windows' "Headphones (AirPods Pro)")?
fn names_match(a: &str, b: &str) -> bool {
    a == b || a.starts_with(b) || b.starts_with(a) || a.contains(&format!("({b})")) || b.contains(&format!("({a})"))
}

use platform::{notify, open_url};

impl eframe::App for PodBoostApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.demo {
            self.demo_logic(ctx);
            return;
        }
        let shown = self.first_frame_at.get_or_insert_with(Instant::now).elapsed();
        if shown < WINDOW_SHOW_DELAY {
            ctx.request_repaint_after(WINDOW_SHOW_DELAY - shown);
            return;
        }
        if std::mem::take(&mut self.start_eq_after_launch) {
            self.start_eq();
        }
        ctx.request_repaint_after(REFRESH_EVERY);
        self.handle_jobs();
        let fresh = self.profiler_fresh.swap(false, Ordering::SeqCst);
        if fresh || self.last_refresh.is_none_or(|t| t.elapsed() >= REFRESH_EVERY) {
            self.refresh();
            self.try_pending_switch();
            self.check_battery_alerts();
            self.check_firmware_changes();
        }
        let profiler_every = if self.fw_watch.is_some() { PROFILER_EVERY_WATCHING } else { PROFILER_EVERY };
        if self.last_profiler.is_none_or(|t| t.elapsed() >= profiler_every) {
            self.refresh_profiler(ctx);
        }
        if self.fw_checked.is_none_or(|t| t.elapsed() >= FIRMWARE_CHECK_EVERY) {
            self.check_firmware_latest(ctx);
        }
        // The EQ plays on the default output; if it changed, restart there.
        if let Some(engine) = &self.eq
            && engine.output_device != self.default_out
            && self.default_out != 0
        {
            self.start_eq();
            if !self.eq_on() {
                self.settings.eq_enabled = false;
            }
        }
        if self.settings_dirty.is_some_and(|t| t.elapsed() > Duration::from_millis(800)) {
            self.settings.save();
            self.settings_dirty = None;
        }
        self.update_title(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(kit::BG).inner_margin(egui::Margin { left: 18, right: 18, top: 0, bottom: 12 }))
            .show(ui, |ui| {
                self.header(ui, &ctx);
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;
                    let top = ui.cursor().top();
                    self.device_card(ui, &ctx);
                    self.scroll_mark(ui, "device", top);
                    self.noise_card(ui);
                    self.output_card(ui);
                    let top = ui.cursor().top();
                    self.share_card(ui, &ctx);
                    self.scroll_mark(ui, "share", top);
                    let top = ui.cursor().top();
                    self.genre_card(ui);
                    self.scroll_mark(ui, "genre", top);
                    let top = ui.cursor().top();
                    self.eq_card(ui);
                    self.scroll_mark(ui, "eq", top);
                    let top = ui.cursor().top();
                    self.firmware_card(ui, &ctx);
                    self.scroll_mark(ui, "firmware", top);
                    self.alerts_card(ui);
                });
            });
        self.toast(&ctx);
    }

    fn on_exit(&mut self) {
        if self.demo {
            return;
        }
        self.stop_share();
        self.fw_watch = None;
        self.eq = None;
        self.settings.save();
    }
}

impl PodBoostApp {
    /// Top strip (the title bar is transparent): dragging it moves the window.
    fn header(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // macOS draws the traffic lights over this strip; elsewhere the
        // window has its own title bar, so the strip can be shorter.
        let (height, y) = if cfg!(target_os = "macos") { (66.0, 44.0) } else { (52.0, 28.0) };
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        if resp.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let p = ui.painter();
        p.text(pos2(rect.left() + 2.0, rect.top() + y), Align2::LEFT_CENTER, "PodBoost", kit::rounded(25.0), kit::TEXT);
        let (sub, color) = if self.last_refresh.is_none() {
            ("Checking Bluetooth…".to_owned(), kit::MUTED)
        } else if !self.bt_on {
            ("Bluetooth is off".to_owned(), kit::ORANGE)
        } else {
            match self.selected_pod().filter(|p| p.connected) {
                Some(pod) => match pod.min_level() {
                    Some(l) => (format!("{} · {l}%", pod.name), kit::MUTED),
                    None => (pod.name.clone(), kit::MUTED),
                },
                None => ("No headphones connected".to_owned(), kit::MUTED),
            }
        };
        p.text(pos2(rect.right() - 2.0, rect.top() + y + 2.0), Align2::RIGHT_CENTER, sub, FontId::proportional(12.0), color);
    }

    fn device_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        kit::card(ui, |ui| {
            if self.pods.is_empty() {
                let looking = self.last_refresh.is_none();
                ui.horizontal(|ui| {
                    kit::gradient_badge(ui, "🎧", 46.0);
                    ui.vertical(|ui| {
                        if looking {
                            ui.label(RichText::new("Looking for your AirPods…").font(kit::rounded(17.0)));
                            kit::muted(ui, "If asked, allow PodBoost to use Bluetooth.");
                        } else {
                            ui.label(RichText::new("No AirPods paired").font(kit::rounded(17.0)));
                            kit::muted(ui, format!("Pair them in {} and they show up here.", platform::BLUETOOTH_SETTINGS_NAME));
                        }
                    });
                });
                return;
            }

            if self.pods.len() > 1 {
                let selected = self.selected_pod().map(|p| p.address.clone());
                let mut chosen = None;
                ui.horizontal_wrapped(|ui| {
                    for p in &self.pods {
                        if kit::chip(ui, &p.name, Some(&p.address) == selected.as_ref()).clicked() {
                            chosen = Some(p.address.clone());
                        }
                    }
                });
                if let Some(a) = chosen {
                    self.settings.selected = Some(a);
                    self.mark_dirty();
                }
                ui.add_space(6.0);
            }

            let Some(pod) = self.selected_pod().cloned() else { return };
            ui.horizontal(|ui| {
                kit::gradient_badge(ui, "🎧", 48.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.label(RichText::new(&pod.name).font(kit::rounded(18.0)).color(kit::TEXT));
                    if pod.connected {
                        kit::status_pill(ui, "Connected", kit::GREEN);
                    } else {
                        kit::status_pill(ui, "Disconnected", kit::MUTED);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.busy.is_some() {
                        ui.spinner();
                    } else if pod.connected {
                        if kit::pill_button(ui, "Disconnect", false).clicked() {
                            self.disconnect(&pod, ctx);
                        }
                    } else if kit::pill_button(ui, "Connect", true).clicked() {
                        self.connect(&pod.address, &pod.name, true, ctx);
                    }
                });
            });

            ui.add_space(14.0);
            let th = self.settings.threshold;
            let rings: Vec<(&str, Option<u8>)> = if pod.single.is_some() && pod.left.is_none() {
                vec![("Battery", pod.single)]
            } else {
                vec![("Left", pod.left), ("Right", pod.right), ("Case", pod.case_level)]
            };
            let (size, gap) = (86.0, 22.0);
            let total = rings.len() as f32 * size + (rings.len() as f32 - 1.0) * gap;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                for (i, (label, level)) in rings.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(gap);
                    }
                    kit::battery_ring(ui, label, *level, th, size);
                }
            });
            if !pod.connected {
                ui.vertical_centered(|ui| kit::muted(ui, "Last known level · goes live when connected"));
            }
        });
    }

    fn noise_card(&mut self, ui: &mut egui::Ui) {
        let Some(pod) = self.selected_pod().cloned() else { return };
        kit::card(ui, |ui| {
            kit::section_label(ui, "Noise Control");
            let options: Vec<(ListeningMode, &str)> = ListeningMode::ALL
                .into_iter()
                .filter(|m| *m != ListeningMode::Adaptive || pod.supports_adaptive)
                .map(|m| (m, m.label()))
                .collect();
            let enabled = pod.connected && pod.supports_anc && bluetooth::NOISE_CONTROL;
            if let Some(mode) = kit::segmented(ui, "noise", &options, pod.mode, enabled, kit::ACCENT) {
                match bluetooth::set_listening_mode(&pod.address, mode) {
                    Ok(()) => {
                        if let Some(p) = self.pods.iter_mut().find(|p| p.address == pod.address) {
                            p.mode = Some(mode);
                        }
                        self.known_modes.insert(pod.address.clone(), mode);
                        self.set_status(format!("{} mode", mode.label()), false);
                    }
                    Err(e) => self.set_status(e, true),
                }
            }
            if !bluetooth::NOISE_CONTROL {
                kit::muted(ui, "Windows doesn't let apps change the noise control mode. Press and hold the stem to switch.");
            } else if !pod.connected {
                kit::muted(ui, "Connect your headphones to change the mode.");
            } else if !pod.supports_anc {
                kit::muted(ui, "This model doesn't support noise cancellation.");
            }
        });
    }

    fn output_card(&mut self, ui: &mut egui::Ui) {
        kit::card(ui, |ui| {
            kit::section_label(ui, "Audio Output");
            let current = self
                .outputs
                .iter()
                .find(|d| d.id == self.default_out)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| "—".into());
            let mut chosen = None;
            egui::ComboBox::from_id_salt("output")
                .selected_text(RichText::new(current).size(13.5))
                .width(ui.available_width())
                .height(260.0)
                .show_ui(ui, |ui| {
                    for d in &self.outputs {
                        if ui.selectable_label(d.id == self.default_out, &d.name).clicked() {
                            chosen = Some(d.id);
                        }
                    }
                });
            if self.share.is_none()
                && let Some(pod) = self.selected_pod().filter(|p| p.connected).cloned()
                && let Some(dev) = self.outputs.iter().find(|d| pod.matches_output(&d.name))
                && dev.id != self.default_out
                && kit::pill_button(ui, &format!("Play on {}", pod.name), true).clicked()
            {
                chosen = Some(dev.id);
            }
            if let Some(id) = chosen
                && self.share.as_ref().is_some_and(|s| s.id != id)
            {
                self.stop_share();
                self.set_status("Stopped sharing", false);
            }
            if let Some(id) = chosen
                && audio::set_default_output(id)
            {
                self.default_out = id;
                self.volume = audio::volume(id);
            }

            ui.add_space(4.0);
            match self.volume {
                Some(mut v) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("🔈").color(kit::MUTED));
                        let w = ui.available_width() - 78.0;
                        if kit::hslider(ui, &mut v, 0.0..=1.0, w, 0.01).changed() {
                            audio::set_volume(self.default_out, v);
                            self.volume = Some(v);
                        }
                        ui.label(RichText::new("🔊").color(kit::MUTED));
                        ui.label(RichText::new(format!("{:.0}%", v * 100.0)).font(kit::rounded(13.0)).color(kit::MUTED));
                    });
                }
                None if self.share.as_ref().is_some_and(|s| s.id == self.default_out) => {
                    kit::muted(ui, "Sharing is on: set each output's volume in Share Audio.")
                }
                None => kit::muted(ui, "This output has no system volume control."),
            }
        });
    }

    /// Genre Studio: expert-tuned curves for metal, rock and electronic music.
    fn genre_card(&mut self, ui: &mut egui::Ui) {
        let mut apply: Option<&'static eq::GenrePreset> = None;
        let mut enable = false;
        kit::card(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                kit::section_label(ui, "Genre Studio");
                kit::muted(ui, "Expert-tuned curves for every style");
            });

            let index = self.settings.genre.min(eq::GENRES.len() - 1);
            let tabs: Vec<(usize, &str)> = eq::GENRES.iter().enumerate().map(|(i, g)| (i, g.name)).collect();
            if let Some(i) = kit::segmented(ui, "genre", &tabs, Some(index), true, kit::genre_colors(index).0) {
                self.settings.genre = i;
                self.mark_dirty();
            }
            let index = self.settings.genre.min(eq::GENRES.len() - 1);
            let (c1, c2) = kit::genre_colors(index);
            let genre = &eq::GENRES[index];

            kit::gradient_banner(ui, genre.name, genre.tagline, c1, c2);

            let gap = 8.0;
            let width = (ui.available_width() - gap) / 2.0;
            for row in genre.presets.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for preset in row {
                        if kit::preset_tile(ui, preset, c1, c2, self.settings.preset == preset.name, width).clicked() {
                            apply = Some(preset);
                        }
                    }
                });
            }

            if let Some(p) = genre.presets.iter().find(|p| p.name == self.settings.preset) {
                let title = format!("Expert tip · suggested boost +{:.1} dB", p.boost);
                kit::tip_box(ui, &title, p.tip, c1);
            } else {
                kit::muted(ui, "Pick a preset to apply its curve and see the expert tip.");
            }

            if !self.eq_on() {
                ui.horizontal(|ui| {
                    if kit::pill_button_color(ui, "Turn on equalizer", c1).clicked() {
                        enable = true;
                    }
                    kit::muted(ui, "Presets are applied when the equalizer is on.");
                });
            }
        });
        if let Some(p) = apply {
            self.settings.preset = p.name.to_owned();
            self.settings.gains = p.gains;
            self.settings.boost = p.boost;
            self.eq_params.set(&self.settings.gains, self.settings.boost);
            self.mark_dirty();
            self.set_status(format!("{} applied", p.name), false);
        }
        if enable {
            self.set_eq_enabled(true);
        }
    }

    fn eq_card(&mut self, ui: &mut egui::Ui) {
        let mut toggle_to = None;
        let mut changed = false;
        kit::card(ui, |ui| {
            let mut on = self.eq_on();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    kit::section_label(ui, "Equalizer & Boost");
                    kit::muted(ui, eq::SCOPE_NOTE);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if kit::toggle(ui, &mut on).changed() {
                        toggle_to = Some(on);
                    }
                });
            });
            if let Some(e) = &self.eq_error {
                ui.label(RichText::new(e).size(12.0).color(kit::RED));
            }

            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (name, gains) in eq::PRESETS {
                    if kit::chip(ui, name, self.settings.preset == *name).clicked() {
                        self.settings.preset = (*name).to_owned();
                        self.settings.gains = *gains;
                        changed = true;
                    }
                }
                // Genre Studio presets and custom curves show up as an extra chip.
                if !eq::PRESETS.iter().any(|(n, _)| *n == self.settings.preset) {
                    kit::chip(ui, &self.settings.preset, true);
                }
            });

            ui.add_space(4.0);
            kit::eq_curve(ui, &self.settings.gains, 92.0, on);

            ui.add_space(4.0);
            let slot = ui.available_width() / eq::BANDS as f32;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for i in 0..eq::BANDS {
                    ui.allocate_ui_with_layout(
                        vec2(slot, 178.0),
                        egui::Layout::top_down(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            let g = &mut self.settings.gains[i];
                            let color = if *g == 0.0 { kit::MUTED } else { kit::TEXT };
                            ui.label(RichText::new(format!("{g:+.0}")).font(kit::rounded(11.5)).color(color));
                            if kit::eq_band_slider(ui, g, eq::GAIN_RANGE, 132.0, on).changed() {
                                self.settings.preset = "Custom".into();
                                changed = true;
                            }
                            ui.label(RichText::new(eq::LABELS[i]).size(10.5).color(kit::MUTED));
                        },
                    );
                }
            });

            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Boost").size(13.0));
                let w = ui.available_width() - 64.0;
                if kit::hslider(ui, &mut self.settings.boost, 0.0..=eq::MAX_BOOST, w, 0.5).changed() {
                    changed = true;
                }
                ui.label(
                    RichText::new(format!("+{:.1} dB", self.settings.boost)).font(kit::rounded(12.5)).color(kit::MUTED),
                );
            });
            kit::muted(ui, eq::FOOTNOTE);
        });
        if changed {
            self.eq_params.set(&self.settings.gains, self.settings.boost);
            self.mark_dirty();
        }
        if let Some(on) = toggle_to {
            self.set_eq_enabled(on);
        }
    }

    /// Share Audio: the same audio on two or more outputs (any brand).
    fn share_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut start = false;
        let mut stop = false;
        let mut toggle: Option<String> = None;
        let mut connect: Option<(String, String)> = None;
        kit::card(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                kit::section_label(ui, "Share Audio");
                kit::muted(ui, "Listen together on two or more headphones: AirPods, Beats or any brand");
            });

            if !audio::CAN_SHARE {
                kit::muted(ui, "This system can't play to several outputs at once.");
                return;
            }
            if let Some(share) = self.share.clone() {
                kit::status_pill(ui, &format!("Sharing to {} outputs", share.members.len()), SHARE_COLOR);
                for (uid, name) in &share.members {
                    match self.outputs.iter().find(|d| &d.uid == uid).cloned() {
                        Some(d) => kit::device_row(ui, &d.name, d.kind(), |ui| match audio::volume(d.id) {
                            Some(mut v) => {
                                ui.label(RichText::new(format!("{:.0}%", v * 100.0)).font(kit::rounded(12.0)).color(kit::MUTED));
                                if kit::hslider(ui, &mut v, 0.0..=1.0, 110.0, 0.01).changed() {
                                    audio::set_volume(d.id, v);
                                }
                            }
                            None => kit::muted(ui, "No volume control"),
                        }),
                        None => kit::device_row(ui, name, "Disconnected", |_| {}),
                    }
                }
                kit::muted(ui, audio::SHARE_VOLUME_NOTE);
                if kit::pill_button(ui, "Stop sharing", false).clicked() {
                    stop = true;
                }
                return;
            }

            let candidates: Vec<OutputDevice> = self
                .outputs
                .iter()
                .filter(|d| {
                    !d.uid.is_empty() && d.transport != audio::Transport::Aggregate && !d.uid.starts_with(SHARE_UID_PREFIX)
                })
                .cloned()
                .collect();
            if !self.share_pick_init {
                self.share_pick_init = true;
                if let Some(d) = candidates.iter().find(|d| d.id == self.default_out && d.is_bluetooth()) {
                    self.share_pick.push(d.uid.clone());
                }
            }
            for d in &candidates {
                let subtitle =
                    if d.id == self.default_out { format!("{} · playing now", d.kind()) } else { d.kind().to_owned() };
                if kit::select_row(ui, &d.name, &subtitle, self.share_pick.contains(&d.uid), SHARE_COLOR).clicked() {
                    toggle = Some(d.uid.clone());
                }
            }

            let offline: Vec<AudioPeer> = self.peers.iter().filter(|p| !p.connected).cloned().collect();
            if !offline.is_empty() {
                ui.add_space(2.0);
                kit::section_label(ui, "Paired, not connected");
                for peer in offline {
                    kit::device_row(ui, &peer.name, "Bluetooth", |ui| {
                        if self.busy.is_some() {
                            ui.spinner();
                        } else if kit::pill_button(ui, "Connect", false).clicked() {
                            connect = Some((peer.address.clone(), peer.name.clone()));
                        }
                    });
                }
            }

            let picked = candidates.iter().filter(|d| self.share_pick.contains(&d.uid)).count();
            ui.add_space(2.0);
            if picked >= 2 {
                if kit::pill_button_color(ui, &format!("Start sharing to {picked} outputs"), SHARE_COLOR).clicked() {
                    start = true;
                }
            } else {
                kit::muted(ui, "Pick at least two outputs to share.");
            }
            ui.horizontal_wrapped(|ui| {
                kit::muted(ui, "New headphones? Pair them first.");
                if kit::link(ui, "Open Bluetooth Settings").clicked() {
                    platform::open_bluetooth_settings();
                }
            });
        });
        if let Some(uid) = toggle {
            match self.share_pick.iter().position(|u| *u == uid) {
                Some(i) => {
                    self.share_pick.remove(i);
                }
                None => self.share_pick.push(uid),
            }
        }
        if let Some((addr, name)) = connect {
            self.connect(&addr, &name, false, ctx);
        }
        if start {
            self.start_share();
        }
        if stop {
            self.stop_share();
            self.set_status("Stopped sharing", false);
        }
    }

    /// Firmware: installed vs latest version and the update assistant.
    fn firmware_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(pod) = self.selected_pod().cloned() else { return };
        let list = self.fw_latest.lock().unwrap().clone();
        let checking = self.fw_busy.load(Ordering::SeqCst);
        let model = pod.product_id.and_then(firmware::model_name);
        let latest = match (&list, model) {
            (Some(Ok(m)), Some(name)) => m.get(name).cloned(),
            _ => None,
        };
        let status = match (&pod.firmware, &latest) {
            (Some(i), Some(l)) => firmware::compare(i, l),
            _ => firmware::Status::Unknown,
        };
        let mut check_now = false;
        let mut watch: Option<bool> = None;
        kit::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    kit::section_label(ui, "Firmware");
                    kit::muted(ui, "Keep your AirPods up to date");
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (text, color) = match status {
                        firmware::Status::UpToDate => ("Up to date", kit::GREEN),
                        firmware::Status::UpdateAvailable => ("Update available", kit::ORANGE),
                        firmware::Status::Newer => ("Beta firmware", kit::ACCENT),
                        firmware::Status::Unknown if checking => ("Checking…", kit::MUTED),
                        firmware::Status::Unknown => ("Unknown", kit::MUTED),
                    };
                    kit::status_pill(ui, text, color);
                });
            });

            let unknown = if cfg!(target_os = "macos") { "Unknown" } else { "Shown on Apple devices only" };
            let installed = pod.firmware.clone().unwrap_or_else(|| unknown.into());
            kit::info_row(ui, "Installed", &installed, kit::TEXT);
            if let Some(case) = pod.case_firmware.as_ref().filter(|c| Some(*c) != pod.firmware.as_ref()) {
                kit::info_row(ui, "Charging case", case, kit::TEXT);
            }
            let latest_text = match (&list, &latest) {
                (_, Some(l)) => l.clone(),
                (None, _) => "Checking…".into(),
                (Some(Err(_)), _) => "Couldn't check".into(),
                (Some(Ok(_)), None) if model.is_none() => "Not listed for this model".into(),
                (Some(Ok(_)), None) => "Not listed".into(),
            };
            let latest_color = if status == firmware::Status::UpdateAvailable { kit::ORANGE } else { kit::TEXT };
            kit::info_row(ui, "Latest from Apple", &latest_text, latest_color);
            if let Some(Err(e)) = &list {
                ui.label(RichText::new(e).size(11.5).color(kit::RED));
            }
            if let Some(m) = model {
                kit::muted(ui, format!("Model: {m}"));
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if !checking && kit::link(ui, "Check now").clicked() {
                    check_now = true;
                }
                if kit::link(ui, "What's new").clicked() {
                    open_url(firmware::APPLE_FIRMWARE_URL);
                }
                if !cfg!(target_os = "macos") {
                    return;
                }
                let label = if self.fw_assistant { "Hide update assistant" } else { "Update assistant" };
                if kit::link(ui, label).clicked() {
                    self.fw_assistant = !self.fw_assistant;
                }
            });

            if !cfg!(target_os = "macos") {
                kit::muted(
                    ui,
                    format!(
                        "AirPods firmware installs only from an iPhone, iPad or Mac they are paired with. \
                         PodBoost shows Apple's latest version so you know when it's time; this {} can't install it.",
                        platform::COMPUTER
                    ),
                );
                return;
            }
            let show = self.fw_assistant || status == firmware::Status::UpdateAvailable || self.fw_watch.is_some();
            if !show {
                return;
            }
            ui.add_space(2.0);
            egui::Frame::new().fill(kit::CONTROL).corner_radius(14).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(RichText::new("UPDATE ASSISTANT").size(10.5).strong().color(kit::ACCENT));
                kit::muted(
                    ui,
                    "macOS installs AirPods firmware by itself: no app can force it, not even Apple's. \
                     PodBoost sets up what Apple asks for and tells you as soon as the new version lands.",
                );
                let max = model.is_some_and(|m| m.contains("Max")) || pod.name.contains("Max");
                let online = matches!(list, Some(Ok(_)));
                let watching = self.fw_watch.as_ref().is_some_and(|w| w.address == pod.address);
                let state = |ok: bool| if ok { kit::Check::Done } else { kit::Check::Missing };
                kit::check_row(
                    ui,
                    state(pod.connected || watching),
                    "Connected to this Mac",
                    if pod.connected || watching { "" } else { "Connect them once (button at the top) so the Mac can reach them." },
                );
                kit::check_row(ui, state(online), "Mac is online", "Apple sends the update through the Mac's internet connection.");
                if max {
                    kit::check_row(ui, kit::Check::Manual, "Charge your AirPods Max", "Keep them plugged in and next to this Mac.");
                } else {
                    kit::check_row(
                        ui,
                        kit::Check::Manual,
                        "AirPods in the case, lid closed, case charging",
                        "Plug the case into power and keep it next to this Mac.",
                    );
                }
                kit::check_row(
                    ui,
                    if watching { kit::Check::Done } else { kit::Check::Manual },
                    "Mac awake for about 30 minutes",
                    "PodBoost keeps the Mac awake while it watches.",
                );
                match &self.fw_watch {
                    Some(w) if w.address == pod.address => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            let mins = w.started.elapsed().as_secs() / 60;
                            ui.label(RichText::new(format!("Watching for the update · {mins} min")).size(13.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if kit::pill_button(ui, "Stop", false).clicked() {
                                    watch = Some(false);
                                }
                            });
                        });
                        kit::muted(ui, "You'll get a notification when the firmware changes.");
                    }
                    _ => {
                        if kit::pill_button(ui, "Start update watch", true).clicked() {
                            watch = Some(true);
                        }
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    kit::muted(ui, "Nothing after an hour? Reset the AirPods and try again.");
                    if kit::link(ui, "Bluetooth Settings").clicked() {
                        platform::open_bluetooth_settings();
                    }
                });
            });
        });
        if check_now {
            self.check_firmware_latest(ctx);
        }
        match watch {
            Some(true) => {
                self.fw_watch = Some(FirmwareWatch {
                    address: pod.address.clone(),
                    from: pod.firmware.clone(),
                    started: Instant::now(),
                    #[cfg(target_os = "macos")]
                    _awake: firmware::KeepAwake::start(),
                });
                self.set_status("Watching for the firmware update", false);
            }
            Some(false) => {
                self.fw_watch = None;
                self.set_status("Stopped watching", false);
            }
            None => {}
        }
    }

    fn alerts_card(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        kit::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    kit::section_label(ui, "Alerts");
                    kit::muted(ui, "Notify me when the battery is low");
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    changed |= kit::toggle(ui, &mut self.settings.alerts).changed();
                });
            });
            if self.settings.alerts {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Notify at").size(13.0));
                    let mut t = self.settings.threshold as f32;
                    let w = ui.available_width() - 48.0;
                    if kit::hslider(ui, &mut t, 5.0..=50.0, w, 1.0).changed() {
                        self.settings.threshold = t as u8;
                        changed = true;
                    }
                    ui.label(RichText::new(format!("{}%", self.settings.threshold)).font(kit::rounded(12.5)).color(kit::MUTED));
                });
            }
        });
        if changed {
            self.alerted.clear();
            self.mark_dirty();
        }
    }

    /// Floating notice at the bottom; fades out on its own.
    fn toast(&mut self, ctx: &egui::Context) {
        let Some((msg, err, at)) = self.status.clone() else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 4.0 {
            self.status = None;
            return;
        }
        let alpha = ((4.0 - age) / 0.4).clamp(0.0, 1.0) * (age / 0.15).clamp(0.0, 1.0);
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -20.0))
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(32, 35, 45).gamma_multiply(alpha))
                    .stroke(Stroke::new(1.0, kit::CARD_STROKE.gamma_multiply(alpha)))
                    .corner_radius(255)
                    .inner_margin(egui::Margin::symmetric(16, 9))
                    .show(ui, |ui| {
                        let color = if err { kit::RED } else { kit::TEXT };
                        ui.label(RichText::new(msg).size(13.0).color(color.gamma_multiply(alpha)));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(33));
    }
}

/// `podboost --probe`: prints what the app sees, without opening a window.
fn probe() {
    println!("Bluetooth on: {}", bluetooth::bluetooth_powered());
    let profiler = bluetooth::read_profiler();
    for p in bluetooth::list_pods(&profiler) {
        println!("{p:#?}");
    }
    let def = audio::default_output();
    for d in audio::output_devices() {
        let mark = if d.id == def { "*" } else { " " };
        println!("{mark} output {:>3}: {} (volume {:?})", d.id, d.name, audio::volume(d.id));
    }
}

/// `--fw-test`: reads Apple's firmware list and compares it with the paired AirPods.
fn firmware_test() {
    let profiler = bluetooth::read_profiler();
    match firmware::fetch_latest() {
        Ok(list) => {
            println!("Apple lists {} models", list.len());
            for p in bluetooth::list_pods(&profiler) {
                let model = p.product_id.and_then(firmware::model_name);
                let latest = model.and_then(|m| list.get(m));
                let status = match (&p.firmware, latest) {
                    (Some(i), Some(l)) => format!("{:?}", firmware::compare(i, l)),
                    _ => "Unknown".into(),
                };
                println!("{}: installed {:?}, model {model:?}, latest {latest:?} → {status}", p.name, p.firmware);
            }
        }
        Err(e) => println!("Firmware check failed: {e}"),
    }
}

/// `--share-test`: builds a shared output from the first two outputs, checks
/// that it shows up, then removes it (the default output is not touched).
fn share_test() {
    let outs: Vec<_> = audio::output_devices()
        .into_iter()
        .filter(|d| !d.uid.is_empty() && d.transport != audio::Transport::Aggregate)
        .collect();
    for d in &outs {
        println!("  {} · {} · {}", d.name, d.kind(), d.uid);
    }
    if outs.len() < 2 {
        println!("Need two outputs to test sharing.");
        return;
    }
    let uids = vec![outs[0].uid.clone(), outs[1].uid.clone()];
    match audio::create_multi_output("PodBoost Share Test", "app.podboost.share.test", &uids) {
        Ok(id) => {
            std::thread::sleep(Duration::from_millis(300));
            let listed = audio::output_devices().into_iter().find(|d| d.id == id);
            println!("Created shared output {id}: {listed:?}");
            audio::destroy_aggregate(id);
            std::thread::sleep(Duration::from_millis(500));
            let gone = audio::devices_with_uid_prefix("app.podboost.share.test").is_empty();
            println!("Removed: {gone}");
        }
        Err(e) => println!("Share failed: {e}"),
    }
}

fn main() -> eframe::Result {
    if std::env::args().len() > 1 {
        platform::attach_console();
    }
    if std::env::args().any(|a| a == "--eq-test") {
        let params = Arc::new(EqParams::new());
        match EqEngine::start(params) {
            Ok(engine) => {
                std::thread::sleep(Duration::from_secs(4));
                let frames = eq::FRAMES.load(Ordering::Relaxed);
                println!("EQ running on output {}; frames processed in 4 s: {frames}", engine.output_device);
            }
            Err(e) => println!("EQ failed: {e}"),
        }
        return Ok(());
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--screenshots") {
        let dir = std::path::PathBuf::from(args.get(i + 1).map(String::as_str).unwrap_or("docs/screenshots"));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("couldn't create {}: {e}", dir.display());
            return Ok(());
        }
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("PodBoost")
                .with_inner_size([440.0, 760.0])
                .with_resizable(false)
                .with_mouse_passthrough(true)
                .with_fullsize_content_view(true)
                .with_title_shown(false)
                .with_titlebar_shown(false),
            ..Default::default()
        };
        return eframe::run_native("PodBoost", options, Box::new(move |cc| {
            kit::install(&cc.egui_ctx);
            Ok(Box::new(PodBoostApp::new_demo(dir)))
        }));
    }
    if std::env::args().any(|a| a == "--fw-test") {
        firmware_test();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--share-test") {
        share_test();
        return Ok(());
    }
    if std::env::args().any(|a| a == "--probe") {
        probe();
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PodBoost")
            // Linux: matches the .desktop file, so the dock shows the right icon.
            .with_app_id("io.github._1985epma.PodBoost")
            .with_inner_size([440.0, 880.0])
            .with_min_inner_size([420.0, 520.0])
            .with_fullsize_content_view(true)
            .with_title_shown(false)
            .with_titlebar_shown(false),
        ..Default::default()
    };
    eframe::run_native("PodBoost", options, Box::new(|cc| {
            kit::install(&cc.egui_ctx);
            Ok(Box::new(PodBoostApp::new()))
        }))
}
