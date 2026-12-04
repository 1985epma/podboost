//! macOS engine:
//!   apps → [Core Audio tap, original muted] → queue (ring buffer)
//!        → resampling → DSP → default output (cpal)

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use super::{Dsp, EqParams, FRAMES};
use crate::audio::macos::{self as coreaudio, AudioBufferList, AudioObjectID, OSStatus, SystemTap};
use crate::audio::DeviceId;

/// Shown under the equalizer's title.
pub const SCOPE_NOTE: &str = "Applies to all audio on your Mac";
/// Shown under the sliders.
pub const FOOTNOTE: &str = "Double-click a band to reset it. A limiter prevents distortion when boosting.";

/// Runs on cpal's audio thread.
struct Processor {
    dsp: Dsp,
    ratio: Arc<AtomicU64>,
    pos: f64,
    prev: [f32; 2],
    cur: [f32; 2],
    queue: HeapCons<f32>,
    primed: bool,
    target_samples: usize,
    max_samples: usize,
}

impl Processor {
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
        self.dsp.refresh_params();
        if !self.primed {
            if self.queue.occupied_len() >= self.target_samples {
                self.primed = true;
            } else {
                out.fill(0.0);
                return;
            }
        }
        // Too much latency built up (clock drift): drop the excess.
        let queued = self.queue.occupied_len();
        if queued > self.max_samples {
            let extra = (queued - self.target_samples) & !1;
            self.queue.skip(extra);
        }
        let ratio = f64::from_bits(self.ratio.load(Ordering::Relaxed));
        for frame in out.chunks_mut(channels) {
            while self.pos >= 1.0 {
                self.prev = self.cur;
                self.cur = self.next_input_frame();
                self.pos -= 1.0;
            }
            let t = self.pos as f32;
            let s = [
                self.prev[0] + (self.cur[0] - self.prev[0]) * t,
                self.prev[1] + (self.cur[1] - self.prev[1]) * t,
            ];
            self.pos += ratio;
            let [l, r] = self.dsp.process(s);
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

struct TapClient {
    queue: HeapProd<f32>,
}

/// Receives the captured audio (Core Audio real-time thread).
unsafe extern "C" fn on_tap_audio(
    _device: AudioObjectID,
    _now: *const c_void,
    input: *const AudioBufferList,
    _input_time: *const c_void,
    _output: *mut AudioBufferList,
    _output_time: *const c_void,
    client: *mut c_void,
) -> OSStatus {
    unsafe {
        let client = &mut *(client as *mut TapClient);
        let Some(list) = input.as_ref() else { return 0 };
        let bufs = list.buffers();
        let Some(first) = bufs.first() else { return 0 };
        if first.data.is_null() {
            return 0;
        }
        let frames = first.byte_size as u64 / 4 / first.channels.max(1) as u64;
        FRAMES.fetch_add(frames, Ordering::Relaxed);
        let as_slice = |b: &coreaudio::AudioBuffer| {
            std::slice::from_raw_parts(b.data as *const f32, b.byte_size as usize / 4)
        };
        if bufs.len() == 1 {
            // Interleaved: L R L R …
            let ch = first.channels.max(1) as usize;
            for f in as_slice(first).chunks_exact(ch) {
                let pair = [f[0], *f.get(1).unwrap_or(&f[0])];
                if client.queue.vacant_len() < 2 {
                    break;
                }
                client.queue.push_slice(&pair);
            }
        } else if !bufs[1].data.is_null() {
            // One buffer per channel.
            for (&l, &r) in as_slice(&bufs[0]).iter().zip(as_slice(&bufs[1])) {
                if client.queue.vacant_len() < 2 {
                    break;
                }
                client.queue.push_slice(&[l, r]);
            }
        }
        0
    }
}

/// A running equalizer. When dropped, audio goes back to normal.
pub struct EqEngine {
    tap: Option<SystemTap>,
    client: *mut TapClient,
    _stream: cpal::Stream,
    /// Default output at the time the EQ was turned on.
    pub output_device: DeviceId,
}

impl EqEngine {
    pub fn start(params: Arc<EqParams>) -> Result<Self, String> {
        let output_device = coreaudio::default_output();
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or("No audio output available.")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("Unsupported output format: {:?}", supported.sample_format()));
        }
        let config = supported.config();
        let out_rate = config.sample_rate as f64;
        let channels = config.channels as usize;

        // Queue holding up to 1 s of stereo audio.
        let (prod, cons) = HeapRb::<f32>::new(out_rate as usize * 2).split();
        let ratio = Arc::new(AtomicU64::new(1f64.to_bits()));
        let mut processor = Processor {
            dsp: Dsp::new(params, out_rate as f32),
            ratio: ratio.clone(),
            pos: 1.0,
            prev: [0.0; 2],
            cur: [0.0; 2],
            queue: cons,
            primed: false,
            target_samples: (out_rate * 0.04) as usize * 2, // ~40 ms
            max_samples: (out_rate * 0.15) as usize * 2,    // ~150 ms
        };
        let stream = device
            .build_output_stream(
                config,
                move |data: &mut [f32], _| processor.render(data, channels),
                |e| eprintln!("PodBoost: audio output error: {e}"),
                None,
            )
            .map_err(|e| format!("Couldn't open the audio output: {e}"))?;
        stream.play().map_err(|e| e.to_string())?;

        let client = Box::into_raw(Box::new(TapClient { queue: prod }));
        let mut engine = EqEngine { tap: None, client, _stream: stream, output_device };
        let tap = unsafe { SystemTap::start(on_tap_audio, client.cast())? };
        ratio.store((tap.format.sample_rate / out_rate).to_bits(), Ordering::Relaxed);
        engine.tap = Some(tap);
        Ok(engine)
    }
}

impl Drop for EqEngine {
    fn drop(&mut self) {
        // Stop the capture first (the original sound returns), then free the queue.
        self.tap.take();
        unsafe { drop(Box::from_raw(self.client)) };
    }
}
