//! Preferences saved as settings.json in the OS's config folder:
//! macOS ~/Library/Application Support/PodBoost, Windows %APPDATA%\PodBoost,
//! Linux ~/.config/podboost.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::eq::BANDS;

pub struct Settings {
    pub gains: [f32; BANDS],
    pub boost: f32,
    pub preset: String,
    pub eq_enabled: bool,
    pub alerts: bool,
    pub threshold: u8,
    pub selected: Option<String>,
    pub genre: usize,
    /// Last firmware seen per headphone address (to announce updates).
    pub firmware_seen: HashMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gains: [0.0; BANDS],
            boost: 0.0,
            preset: "Flat".into(),
            eq_enabled: false,
            alerts: true,
            threshold: 20,
            selected: None,
            genre: 0,
            firmware_seen: HashMap::new(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(crate::platform::config_dir()?.join("settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        let mut s = Self::default();
        let Some(v) = path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            return s;
        };
        if let Some(g) = v["gains"].as_array() {
            for (slot, x) in s.gains.iter_mut().zip(g) {
                *slot = x.as_f64().unwrap_or(0.0).clamp(-12.0, 12.0) as f32;
            }
        }
        s.boost = v["boost"].as_f64().unwrap_or(0.0).clamp(0.0, 12.0) as f32;
        // Only keep preset names this version knows about (older versions
        // used Portuguese names).
        if let Some(p) = v["preset"].as_str() {
            let known = crate::eq::PRESETS.iter().any(|(n, _)| *n == p)
                || crate::eq::GENRES.iter().flat_map(|g| g.presets).any(|g| g.name == p);
            s.preset = if known || p == "Custom" { p.to_owned() } else { "Custom".to_owned() };
        }
        s.eq_enabled = v["eq_enabled"].as_bool().unwrap_or(false);
        s.alerts = v["alerts"].as_bool().unwrap_or(true);
        s.threshold = v["threshold"].as_u64().unwrap_or(20).clamp(5, 50) as u8;
        s.selected = v["selected"].as_str().map(str::to_owned);
        s.genre = v["genre"].as_u64().unwrap_or(0) as usize;
        if let Some(m) = v["firmware_seen"].as_object() {
            s.firmware_seen = m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect();
        }
        s
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let v = json!({
            "gains": self.gains,
            "boost": self.boost,
            "preset": self.preset,
            "eq_enabled": self.eq_enabled,
            "alerts": self.alerts,
            "threshold": self.threshold,
            "selected": self.selected,
            "genre": self.genre,
            "firmware_seen": self.firmware_seen,
        });
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, serde_json::to_vec_pretty(&v).unwrap_or_default());
    }
}
