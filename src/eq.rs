//! 10-band equalizer + volume boost for all of the Mac's audio.
//!
//! Signal path:
//!   apps → [Core Audio tap, original muted] → queue (ring buffer)
//!        → resampling → EQ → boost → limiter → default output (cpal)

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Frames received from the tap since start (diagnostics).
pub static TAP_FRAMES: AtomicU64 = AtomicU64::new(0);

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

use crate::coreaudio::{self, AudioBufferList, AudioObjectID, OSStatus, SystemTap};

pub const BANDS: usize = 10;
pub const FREQS: [f32; BANDS] = [32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
pub const LABELS: [&str; BANDS] = ["32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
pub const GAIN_RANGE: f32 = 12.0;
pub const MAX_BOOST: f32 = 12.0;

pub const PRESETS: &[(&str, [f32; BANDS])] = &[
    ("Flat", [0.0; BANDS]),
    ("Bass Boost", [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Vocal / Podcast", [-4.0, -2.0, 0.0, 1.0, 3.0, 4.0, 3.0, 1.0, -1.0, -3.0]),
    ("Treble Boost", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 4.0, 5.0, 6.0]),
    ("Classical", [3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 2.0, 3.0]),
];

/// Expert preset: curve, suggested boost and an explanation.
pub struct GenrePreset {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub gains: [f32; BANDS],
    pub boost: f32,
    pub tip: &'static str,
}

pub struct Genre {
    pub name: &'static str,
    pub tagline: &'static str,
    pub presets: &'static [GenrePreset],
}

//                         32    64   125   250   500    1k    2k    4k    8k   16k
pub const GENRES: &[Genre] = &[
    Genre {
        name: "Metal",
        tagline: "Heavy kick drums, cutting guitars, clean mix",
        presets: &[
            GenrePreset {
                name: "Heavy Metal",
                subtitle: "Classic V: heavy and bright",
                gains: [5.0, 4.0, 2.0, -1.0, -3.0, -2.0, 1.0, 3.0, 4.0, 3.0],
                boost: 1.0,
                tip: "A V-shaped curve: lows and highs go up, and the 500 Hz cut removes the boxy tone from distorted guitars.",
            },
            GenrePreset {
                name: "Thrash",
                subtitle: "Tight, fast picking",
                gains: [3.0, 4.0, 2.0, -1.0, -2.0, 1.0, 3.0, 4.0, 3.0, 1.0],
                boost: 1.0,
                tip: "The 2–4 kHz lift brings out the pick attack; a firm 64 Hz keeps double-kick patterns defined instead of muddy.",
            },
            GenrePreset {
                name: "Death / Djent",
                subtitle: "Low tunings, deep low end",
                gains: [6.0, 5.0, 2.0, -2.0, -3.0, -1.0, 2.0, 4.0, 3.0, 2.0],
                boost: 0.5,
                tip: "7- and 8-string guitars live below 100 Hz. Opening the sub-bass and cleaning up 250–500 Hz keeps breakdowns from turning to mud.",
            },
            GenrePreset {
                name: "Doom / Stoner",
                subtitle: "Slow, warm wall of fuzz",
                gains: [6.0, 6.0, 4.0, 2.0, 0.0, -1.0, 0.0, 1.0, 1.0, 0.0],
                boost: 1.0,
                tip: "Full lows and low-mids let the fuzz breathe; the highs stay restrained so it sounds warm and vintage.",
            },
            GenrePreset {
                name: "Melodic Metal",
                subtitle: "Solos and vocals up front",
                gains: [3.0, 3.0, 1.0, 0.0, -1.0, 1.0, 3.0, 3.0, 4.0, 3.0],
                boost: 0.5,
                tip: "Presence at 2–8 kHz lets solos and clean vocals sit on top of the rhythm section without cranking the volume.",
            },
        ],
    },
    Genre {
        name: "Rock",
        tagline: "Punchy drums, solid bass, vocals up front",
        presets: &[
            GenrePreset {
                name: "Classic Rock",
                subtitle: "Warm, analog, '70s",
                gains: [3.0, 2.0, 1.0, 0.0, -1.0, 0.0, 2.0, 3.0, 3.0, 2.0],
                boost: 0.5,
                tip: "A gentle V that keeps the mids of tube-amp guitars and adds shimmer to cymbals on tape-era recordings.",
            },
            GenrePreset {
                name: "Hard Rock",
                subtitle: "Big riffs, hard-hitting drums",
                gains: [4.0, 3.0, 2.0, 0.0, -1.0, 1.0, 3.0, 4.0, 3.0, 3.0],
                boost: 1.0,
                tip: "Upper mids at 2–4 kHz give riffs their bite; 64 Hz brings out the kick drum's punch on fills.",
            },
            GenrePreset {
                name: "Grunge",
                subtitle: "Raw, gritty and full",
                gains: [4.0, 3.0, 2.0, 1.0, -1.0, 0.0, 1.0, 2.0, 2.0, 1.0],
                boost: 0.5,
                tip: "Body at 125–250 Hz and unpolished highs make it dense and raw, like '90s garage recordings.",
            },
            GenrePreset {
                name: "Punk",
                subtitle: "Fast, direct, mids in your face",
                gains: [3.0, 2.0, 0.0, -1.0, 1.0, 3.0, 4.0, 3.0, 2.0, 1.0],
                boost: 1.0,
                tip: "Mids at 1–2 kHz up front: that's where the snare and power-chord guitars live. Moderate highs prevent listening fatigue.",
            },
            GenrePreset {
                name: "Indie / Alternative",
                subtitle: "Airy and detailed",
                gains: [2.0, 1.0, 0.0, 1.0, 2.0, 2.0, 1.0, 2.0, 3.0, 2.0],
                boost: 0.0,
                tip: "A gentle curve that brings out textures, synths and layered vocals without changing the mix's character.",
            },
            GenrePreset {
                name: "Acoustic",
                subtitle: "Natural guitars and vocals",
                gains: [1.0, 1.0, 2.0, 2.0, 1.0, 0.0, 1.0, 2.0, 2.0, 1.0],
                boost: 0.0,
                tip: "Guitar body at 125–250 Hz and a touch of 4–8 kHz make the strings sound alive, with no artificial bass.",
            },
        ],
    },
    Genre {
        name: "Electronic",
        tagline: "Tight sub-bass, punchy kicks, crystal-clear highs",
        presets: &[
            GenrePreset {
                name: "EDM / Festival",
                subtitle: "Huge drops, maximum energy",
                gains: [6.0, 5.0, 3.0, 0.0, -2.0, -1.0, 1.0, 3.0, 5.0, 5.0],
                boost: 1.5,
                tip: "Full sub and bass for the drop, open highs for the leads. The 500 Hz cut keeps the mix from getting cluttered.",
            },
            GenrePreset {
                name: "House",
                subtitle: "Four-on-the-floor groove",
                gains: [5.0, 4.0, 2.0, 0.0, -1.0, 0.0, 1.0, 2.0, 3.0, 3.0],
                boost: 1.0,
                tip: "A round kick at 64 Hz and crisp hi-hats at 8 kHz keep the groove locked in without tiring your ears over long sets.",
            },
            GenrePreset {
                name: "Techno",
                subtitle: "Hypnotic, dry kick and sub",
                gains: [6.0, 6.0, 3.0, 0.0, -2.0, -1.0, 0.0, 2.0, 3.0, 2.0],
                boost: 1.0,
                tip: "Lots of sub-bass with restrained mids: the kick becomes physical and loops gain depth, like on a dark dance floor.",
            },
            GenrePreset {
                name: "Drum & Bass",
                subtitle: "Fast breaks and reese bass",
                gains: [7.0, 6.0, 2.0, -1.0, -2.0, 0.0, 1.0, 3.0, 4.0, 4.0],
                boost: 1.0,
                tip: "The bass lives at 32–64 Hz and the fast snares at 2–4 kHz. Cutting 250–500 Hz keeps them apart at high tempo.",
            },
            GenrePreset {
                name: "Dubstep / Bass",
                subtitle: "Wobbles and extreme sub-bass",
                gains: [8.0, 7.0, 3.0, -1.0, -3.0, -1.0, 1.0, 2.0, 3.0, 3.0],
                boost: 0.5,
                tip: "Maximum sub so you feel the wobble. Keep the boost low: the limiter catches peaks, but the low end is already intense.",
            },
            GenrePreset {
                name: "Trance",
                subtitle: "Wide pads, bright leads",
                gains: [4.0, 3.0, 1.0, 0.0, -1.0, 1.0, 2.0, 3.0, 5.0, 5.0],
                boost: 1.0,
                tip: "Highs at 8–16 kHz add supersaw shimmer and air to the breakdowns; firm lows without crowding the mix.",
            },
            GenrePreset {
                name: "Synthwave",
                subtitle: "Warm, retro '80s",
                gains: [3.0, 3.0, 2.0, 0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 3.0],
                boost: 0.5,
                tip: "Rounded lows and smooth highs evoke tape and analog synths; the mids stay natural for vocals.",
            },
        ],
    },
];
/// Parameters shared with the audio thread, lock-free.
pub struct EqParams {
    gains: [AtomicU32; BANDS],
    boost: AtomicU32,
    version: AtomicU32,
}

impl EqParams {
    pub fn new() -> Self {
        Self {
            gains: std::array::from_fn(|_| AtomicU32::new(0f32.to_bits())),
            boost: AtomicU32::new(0f32.to_bits()),
            version: AtomicU32::new(1),
        }
    }

    pub fn set(&self, gains: &[f32; BANDS], boost_db: f32) {
        for (slot, g) in self.gains.iter().zip(gains) {
            slot.store(g.to_bits(), Ordering::Relaxed);
        }
        self.boost.store(boost_db.to_bits(), Ordering::Relaxed);
        self.version.fetch_add(1, Ordering::Release);
    }

    fn snapshot(&self) -> ([f32; BANDS], f32) {
        let gains = std::array::from_fn(|i| f32::from_bits(self.gains[i].load(Ordering::Relaxed)));
        (gains, f32::from_bits(self.boost.load(Ordering::Relaxed)))
    }
}

#[derive(Clone, Copy)]
enum FilterKind {
    LowShelf,
    Peak,
    HighShelf,
}

/// Stereo biquad filter ("Audio EQ Cookbook" formulas).
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: [f32; 2],
    z2: [f32; 2],
}

impl Biquad {
    fn design(&mut self, kind: FilterKind, fs: f32, f0: f32, gain_db: f32) {
        let f0 = f0.min(fs * 0.45) as f64;
        let a = 10f64.powf(gain_db as f64 / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * f0 / fs as f64;
        let (sin, cos) = w0.sin_cos();
        let (b0, b1, b2, a0, a1, a2);
        match kind {
            FilterKind::Peak => {
                let alpha = sin / (2.0 * 1.41);
                b0 = 1.0 + alpha * a;
                b1 = -2.0 * cos;
                b2 = 1.0 - alpha * a;
                a0 = 1.0 + alpha / a;
                a1 = -2.0 * cos;
                a2 = 1.0 - alpha / a;
            }
            FilterKind::LowShelf | FilterKind::HighShelf => {
                let alpha = sin / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
                let k = 2.0 * a.sqrt() * alpha;
                let sign = if matches!(kind, FilterKind::LowShelf) { 1.0 } else { -1.0 };
                b0 = a * ((a + 1.0) - sign * (a - 1.0) * cos + k);
                b1 = sign * 2.0 * a * ((a - 1.0) - sign * (a + 1.0) * cos);
                b2 = a * ((a + 1.0) - sign * (a - 1.0) * cos - k);
                a0 = (a + 1.0) + sign * (a - 1.0) * cos + k;
                a1 = -sign * 2.0 * ((a - 1.0) + sign * (a + 1.0) * cos);
                a2 = (a + 1.0) + sign * (a - 1.0) * cos - k;
            }
        }
        self.b0 = (b0 / a0) as f32;
        self.b1 = (b1 / a0) as f32;
        self.b2 = (b2 / a0) as f32;
        self.a1 = (a1 / a0) as f32;
        self.a2 = (a2 / a0) as f32;
    }

    fn magnitude_db(&self, f: f32, fs: f32) -> f32 {
        let w = 2.0 * std::f32::consts::PI * f / fs;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
    }

    #[inline]
    fn process(&mut self, ch: usize, x: f32) -> f32 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }
}

fn kind_for(band: usize) -> FilterKind {
    match band {
        0 => FilterKind::LowShelf,
        b if b == BANDS - 1 => FilterKind::HighShelf,
        _ => FilterKind::Peak,
    }
}

/// Equalizer curve: total gain (dB) at each frequency in `freqs`.
/// Uses the same filters as the real processing, so the curve is accurate.
pub fn response_db(gains: &[f32; BANDS], freqs: &[f32]) -> Vec<f32> {
    const FS: f32 = 48_000.0;
    let filters: Vec<Biquad> = (0..BANDS)
        .map(|i| {
            let mut b = Biquad::default();
            b.design(kind_for(i), FS, FREQS[i], gains[i]);
            b
        })
        .collect();
    freqs
        .iter()
        .map(|&f| filters.iter().map(|b| b.magnitude_db(f, FS)).sum())
        .collect()
}

const LIMITER_CEILING: f32 = 0.97;

/// Runs on cpal's audio thread.
struct Processor {
    params: Arc<EqParams>,
    ratio: Arc<AtomicU64>,
    version: u32,
    fs: f32,
    bands: [Biquad; BANDS],
    gain: f32,
    limiter_gain: f32,
    release: f32,
    pos: f64,
    prev: [f32; 2],
    cur: [f32; 2],
    queue: HeapCons<f32>,
    primed: bool,
    target_samples: usize,
    max_samples: usize,
}

impl Processor {
    fn refresh_params(&mut self) {
        let v = self.params.version.load(Ordering::Acquire);
        if v == self.version {
            return;
        }
        self.version = v;
        let (gains, boost) = self.params.snapshot();
        for (i, band) in self.bands.iter_mut().enumerate() {
            band.design(kind_for(i), self.fs, FREQS[i], gains[i]);
        }
        self.gain = 10f32.powf(boost / 20.0);
    }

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
        self.refresh_params();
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
            let mut s = [
                self.prev[0] + (self.cur[0] - self.prev[0]) * t,
                self.prev[1] + (self.cur[1] - self.prev[1]) * t,
            ];
            self.pos += ratio;

            for (ch, x) in s.iter_mut().enumerate() {
                let mut v = *x * self.gain;
                for band in &mut self.bands {
                    v = band.process(ch, v);
                }
                *x = v;
            }
            // Limiter: instant attack, smooth release (~150 ms).
            let peak = s[0].abs().max(s[1].abs());
            if peak * self.limiter_gain > LIMITER_CEILING {
                self.limiter_gain = LIMITER_CEILING / peak;
            } else {
                self.limiter_gain += (1.0 - self.limiter_gain) * self.release;
            }
            let (l, r) = (s[0] * self.limiter_gain, s[1] * self.limiter_gain);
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
        TAP_FRAMES.fetch_add(frames, Ordering::Relaxed);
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
    pub output_device: AudioObjectID,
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
            params,
            ratio: ratio.clone(),
            version: 0,
            fs: out_rate as f32,
            bands: [Biquad::default(); BANDS],
            gain: 1.0,
            limiter_gain: 1.0,
            release: 1.0 - (-1.0 / (0.15 * out_rate as f32)).exp(),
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
