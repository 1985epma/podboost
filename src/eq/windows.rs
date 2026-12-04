//! Windows engine: Equalizer APO (free, system-wide) does the processing.
//! PodBoost writes the curve to `podboost.txt` in Equalizer APO's config
//! folder and includes it from `config.txt`; Equalizer APO reloads it live.
//!
//! Windows can't capture and replace the system's audio without a driver,
//! which is exactly what Equalizer APO installs.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use ::windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use ::windows::core::w;

use super::{BANDS, EqParams, response_db};
use crate::audio::{self, DeviceId};

/// Shown under the equalizer's title.
pub const SCOPE_NOTE: &str = "Applies to all audio through Equalizer APO";
/// Shown under the sliders.
pub const FOOTNOTE: &str = "Double-click a band to reset it. The preamp drops to make room for boosted bands; \
the volume boost has no limiter on Windows and can clip loud tracks.";

const INSTALL: &str =
    "Install Equalizer APO (free) to use the equalizer on Windows: https://sourceforge.net/projects/equalizerapo/";
const FILE: &str = "podboost.txt";
const INCLUDE: &str = "Include: podboost.txt";

/// A running equalizer. When dropped, the curve goes back to flat.
pub struct EqEngine {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    file: PathBuf,
    /// Default output when the EQ was turned on.
    pub output_device: DeviceId,
}

/// Equalizer APO's config folder, if it's installed.
fn config_dir() -> Option<PathBuf> {
    registry_config_path()
        .or_else(|| {
            let pf = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
            Some(PathBuf::from(pf).join(r"EqualizerAPO\config"))
        })
        .filter(|p| p.is_dir())
}

/// `HKLM\SOFTWARE\EqualizerAPO` → `ConfigPath`.
fn registry_config_path() -> Option<PathBuf> {
    let (key, value) = (w!(r"SOFTWARE\EqualizerAPO"), w!("ConfigPath"));
    let mut size = 0u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_SZ, None, None, Some(&mut size)) }
        .ok()
        .ok()?;
    let mut buf = vec![0u16; size as usize / 2 + 1];
    let mut size = (buf.len() * 2) as u32;
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key,
            value,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .ok()
    .ok()?;
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let path = String::from_utf16_lossy(&buf[..len]);
    (!path.trim().is_empty()).then(|| PathBuf::from(path.trim()))
}

/// Points of the curve, about three per octave from 20 Hz to 20 kHz.
fn curve_freqs() -> Vec<f32> {
    (0..=30).map(|i| 20.0 * 1000f32.powf(i as f32 / 30.0)).collect()
}

/// The file's text: the app's exact curve as a GraphicEQ, with the preamp
/// lowered by the highest point of the curve (so boosted bands don't clip)
/// and raised by the user's volume boost.
fn curve_text(gains: &[f32; BANDS], boost: f32) -> String {
    let freqs = curve_freqs();
    let response = response_db(gains, &freqs);
    let peak = response.iter().copied().fold(0.0f32, f32::max);
    let points: Vec<String> = freqs.iter().zip(&response).map(|(f, g)| format!("{f:.0} {g:.1}")).collect();
    format!(
        "# Written by PodBoost; it changes whenever you move its equalizer.\r\nPreamp: {:.1} dB\r\nGraphicEQ: {}\r\n",
        boost - peak,
        points.join("; ")
    )
}

const FLAT: &str = "# Written by PodBoost: its equalizer is off.\r\nPreamp: 0 dB\r\n";

fn write_err(dir: &Path, e: std::io::Error) -> String {
    if e.kind() == ErrorKind::PermissionDenied {
        format!(
            "Windows denied access to Equalizer APO's config folder ({}). Give your account write access to it, \
             or run PodBoost once as administrator.",
            dir.display()
        )
    } else {
        format!("Couldn't write Equalizer APO's settings: {e}")
    }
}

/// Adds `Include: podboost.txt` to config.txt once (keeping its encoding).
fn ensure_include(config: &Path) -> std::io::Result<()> {
    let bytes = match std::fs::read(config) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let utf16 = bytes.starts_with(&[0xFF, 0xFE]);
    let text = if utf16 {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    if text.lines().any(|l| l.trim().eq_ignore_ascii_case(INCLUDE)) {
        return Ok(());
    }
    let mut add = String::new();
    if !text.is_empty() && !text.ends_with('\n') {
        add.push_str("\r\n");
    }
    add.push_str(INCLUDE);
    add.push_str("\r\n");
    let mut f = std::fs::OpenOptions::new().append(true).create(true).open(config)?;
    if utf16 {
        let out: Vec<u8> = add.encode_utf16().flat_map(u16::to_le_bytes).collect();
        f.write_all(&out)
    } else {
        f.write_all(add.as_bytes())
    }
}

fn write_curve(file: &Path, params: &EqParams) -> std::io::Result<()> {
    let (gains, boost) = params.snapshot();
    std::fs::write(file, curve_text(&gains, boost))
}

impl EqEngine {
    pub fn start(params: Arc<EqParams>) -> Result<Self, String> {
        let dir = config_dir().ok_or(INSTALL)?;
        let file = dir.join(FILE);
        let mut version = params.version();
        write_curve(&file, &params).map_err(|e| write_err(&dir, e))?;
        ensure_include(&dir.join("config.txt")).map_err(|e| write_err(&dir, e))?;

        let stop = Arc::new(AtomicBool::new(false));
        let (s, f) = (stop.clone(), file.clone());
        let thread = std::thread::Builder::new()
            .name("podboost-eq".into())
            .spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(250));
                    let v = params.version();
                    if v != version {
                        version = v;
                        if let Err(e) = write_curve(&f, &params) {
                            eprintln!("PodBoost: couldn't update {}: {e}", f.display());
                        }
                    }
                }
            })
            .map_err(|e| format!("Couldn't start the equalizer: {e}"))?;
        Ok(EqEngine { stop, thread: Some(thread), file, output_device: audio::default_output() })
    }
}

impl Drop for EqEngine {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        // Leave the Include line: a flat file is harmless and saves a rewrite.
        if let Err(e) = std::fs::write(&self.file, FLAT) {
            eprintln!("PodBoost: couldn't reset {}: {e}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_keeps_headroom() {
        let mut gains = [0.0; BANDS];
        gains[5] = 6.0;
        let text = curve_text(&gains, 2.0);
        assert!(text.contains("Preamp: -4.0 dB") || text.contains("Preamp: -3.9 dB"), "{text}");
        assert!(text.contains("GraphicEQ: 20 "), "{text}");
        assert!(curve_text(&[0.0; BANDS], 0.0).contains("Preamp: 0.0 dB"));
    }
}
