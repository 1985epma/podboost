//! Linux engine:
//!   apps → virtual sink "PodBoost EQ" → its monitor (record stream)
//!        → DSP → real output (playback stream)
//! Both streams are fixed at 48 kHz stereo float; the server resamples.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use libpulse_binding::def::BufferAttr;
use libpulse_binding::sample::{Format, Spec};
use libpulse_binding::stream::Direction;
use libpulse_simple_binding::Simple;

use super::{Dsp, EqParams, FRAMES};
use crate::audio::{self, DeviceId};

/// Shown under the equalizer's title.
pub const SCOPE_NOTE: &str = "Applies to all audio on this computer";
/// Shown under the sliders.
pub const FOOTNOTE: &str = "Double-click a band to reset it. A limiter prevents distortion when boosting.";

const RATE: u32 = 48_000;
/// Frames per block (10 ms).
const BLOCK: usize = 480;

/// A running equalizer. When dropped, audio goes back to normal.
pub struct EqEngine {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    module: u32,
    /// Output the EQ plays to (what the user sees as the default output).
    pub output_device: DeviceId,
}

fn bytes(ms: u32) -> u32 {
    RATE / 1000 * ms * 8 // stereo f32
}

fn open(direction: Direction, device: &str, name: &str, attr: &BufferAttr) -> Result<Simple, String> {
    let spec = Spec { format: Format::F32le, channels: 2, rate: RATE };
    Simple::new(None, "PodBoost", direction, Some(device), name, &spec, None, Some(attr))
        .map_err(|e| format!("Couldn't open the audio stream: {e}"))
}

impl EqEngine {
    pub fn start(params: Arc<EqParams>) -> Result<Self, String> {
        let (module, target) = audio::eq_begin()?;
        let mut engine = EqEngine { stop: Arc::default(), thread: None, module, output_device: audio::default_output() };

        let max = u32::MAX;
        let input = open(
            Direction::Record,
            &format!("{}.monitor", audio::EQ_SINK),
            "Equalizer input",
            &BufferAttr { maxlength: max, tlength: max, prebuf: max, minreq: max, fragsize: bytes(10) },
        )?;
        let output = open(
            Direction::Playback,
            &target,
            "Equalizer output",
            &BufferAttr { maxlength: max, tlength: bytes(40), prebuf: max, minreq: max, fragsize: max },
        )?;

        let stop = engine.stop.clone();
        engine.thread = Some(std::thread::spawn(move || {
            let mut dsp = Dsp::new(params, RATE as f32);
            let mut raw = vec![0u8; BLOCK * 8];
            while !stop.load(Ordering::Relaxed) {
                if input.read(&mut raw).is_err() {
                    break; // the virtual sink went away
                }
                dsp.refresh_params();
                for frame in raw.chunks_exact_mut(8) {
                    let l = f32::from_le_bytes(frame[0..4].try_into().unwrap());
                    let r = f32::from_le_bytes(frame[4..8].try_into().unwrap());
                    let [l, r] = dsp.process([l, r]);
                    frame[0..4].copy_from_slice(&l.to_le_bytes());
                    frame[4..8].copy_from_slice(&r.to_le_bytes());
                }
                FRAMES.fetch_add(BLOCK as u64, Ordering::Relaxed);
                if output.write(&raw).is_err() {
                    break;
                }
            }
        }));

        // Only now, with our own output stream pinned to the real sink, send
        // every app into the virtual one.
        if !audio::eq_route_apps() {
            return Err("Couldn't route the audio through the equalizer.".into());
        }
        Ok(engine)
    }
}

impl Drop for EqEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Unloading the virtual sink also ends the blocking read.
        audio::eq_end(self.module);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
