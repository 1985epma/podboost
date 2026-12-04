//! 10-band equalizer + volume boost for all of the computer's audio.
//!
//! This module holds what every OS shares: presets, the filters and the
//! per-sample processing (`Dsp`). Each backend wires it to the system:
//!   macOS:   Core Audio process tap → DSP → default output (cpal)
//!   Linux:   PulseAudio/PipeWire virtual sink → DSP → real output
//!   Windows: writes the curve for Equalizer APO, which runs it system-wide

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::*;

/// Audio frames processed since start (diagnostics).
pub static FRAMES: AtomicU64 = AtomicU64::new(0);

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

    /// Changes every time `set` is called.
    pub fn version(&self) -> u32 {
        self.version.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> ([f32; BANDS], f32) {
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
    // Filter state: only used where PodBoost runs its own DSP (not Windows).
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    z1: [f32; 2],
    #[cfg_attr(target_os = "windows", allow(dead_code))]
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
    #[cfg_attr(target_os = "windows", allow(dead_code))]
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

#[cfg_attr(target_os = "windows", allow(dead_code))]
const LIMITER_CEILING: f32 = 0.97;

/// The filters, boost and limiter for a stereo stream at one sample rate.
/// Lives on the audio thread; picks up new settings from `EqParams` lock-free.
/// Not used on Windows, where Equalizer APO does the processing.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub struct Dsp {
    params: std::sync::Arc<EqParams>,
    version: u32,
    fs: f32,
    bands: [Biquad; BANDS],
    gain: f32,
    limiter_gain: f32,
    release: f32,
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
impl Dsp {
    pub fn new(params: std::sync::Arc<EqParams>, sample_rate: f32) -> Self {
        Self {
            params,
            version: 0,
            fs: sample_rate,
            bands: [Biquad::default(); BANDS],
            gain: 1.0,
            limiter_gain: 1.0,
            // Limiter release: ~150 ms.
            release: 1.0 - (-1.0 / (0.15 * sample_rate)).exp(),
        }
    }

    /// Call once per buffer, before processing it.
    pub fn refresh_params(&mut self) {
        let v = self.params.version();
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

    /// Boost → EQ → limiter (instant attack, smooth release) for one frame.
    #[inline]
    pub fn process(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let mut s = frame;
        for (ch, x) in s.iter_mut().enumerate() {
            let mut v = *x * self.gain;
            for band in &mut self.bands {
                v = band.process(ch, v);
            }
            *x = v;
        }
        let peak = s[0].abs().max(s[1].abs());
        if peak * self.limiter_gain > LIMITER_CEILING {
            self.limiter_gain = LIMITER_CEILING / peak;
        } else {
            self.limiter_gain += (1.0 - self.limiter_gain) * self.release;
        }
        [s[0] * self.limiter_gain, s[1] * self.limiter_gain]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn flat_curve_is_transparent_and_limiter_caps_peaks() {
        let params = Arc::new(EqParams::new());
        let mut dsp = Dsp::new(params.clone(), 48_000.0);
        dsp.refresh_params();
        let out = dsp.process([0.5, -0.25]);
        assert!((out[0] - 0.5).abs() < 1e-4 && (out[1] + 0.25).abs() < 1e-4);

        params.set(&[0.0; BANDS], 12.0); // 4x gain
        dsp.refresh_params();
        for _ in 0..100 {
            let out = dsp.process([0.9, 0.9]);
            assert!(out[0].abs() <= LIMITER_CEILING + 1e-4);
        }
    }

    #[test]
    fn response_matches_gains_at_band_centres() {
        let mut gains = [0.0; BANDS];
        gains[5] = 6.0; // 1 kHz
        let r = response_db(&gains, &[1000.0, 100.0]);
        assert!((r[0] - 6.0).abs() < 0.5, "{r:?}");
        assert!(r[1].abs() < 0.5, "{r:?}");
    }
}
