//! Bambu Studio's setting definitions (from PrintConfig.cpp, PrintConfig.hpp and Tab.cpp, built by
//! `tools/build_dictionary.py`): which keys are real settings, their types, built-in defaults and
//! where they may be overridden.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Setting {
    pub key: String,
    pub label: Option<String>,
    pub tooltip: Option<String>,
    /// `coInt`, `coFloats`, `coPercent`, `coEnum`…
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub unit: Option<String>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// The hard-coded default in PrintConfig.cpp (not a preset's value).
    pub default_cpp: Option<String>,
    /// `process`, `filament` or `printer`.
    pub preset: Option<String>,
    /// Bambu Studio's per-object scope, from its config classes: `global-only`, `object` or
    /// `object+modifier`.
    pub per_object_scope: Option<String>,
}

impl Setting {
    /// The built-in default, written the way Bambu writes values (`true` → `1`, `12.0` → `12`).
    pub fn cpp_default(&self) -> String {
        let Some(v) = self.default_cpp.as_deref() else { return String::new() };
        let v = match v {
            "true" => "1",
            "false" => "0",
            v => v,
        };
        match v.parse::<f64>() {
            Ok(f) if f.is_finite() => python_float(f),
            _ => v.trim_matches('"').to_string(),
        }
    }

    /// Whether it can be set per model (and per height range): Bambu Studio sets it per object.
    pub fn per_model(&self) -> bool {
        matches!(self.per_object_scope.as_deref(), Some("object" | "object+modifier"))
    }
}

/// A float written as Python's `str(int(f)) if f == int(f) else repr(f)` writes it.
pub fn python_float(f: f64) -> String {
    if f == f.trunc() && f.abs() < 1e16 {
        format!("{}", f as i64)
    } else {
        // Rust's shortest round-trip form matches Python's repr for ordinary magnitudes.
        let s = format!("{f}");
        if s.contains('.') || s.contains('e') { s } else { format!("{s}.0") }
    }
}

#[derive(Deserialize)]
struct File {
    settings: Vec<Setting>,
}

pub struct Dictionary {
    by_key: HashMap<String, Setting>,
}

impl Dictionary {
    pub fn bundled() -> &'static Dictionary {
        static DICT: OnceLock<Dictionary> = OnceLock::new();
        DICT.get_or_init(|| {
            let f: File = serde_json::from_str(include_str!("../data/settings-dictionary.json"))
                .expect("bundled settings dictionary parses");
            Dictionary { by_key: f.settings.into_iter().map(|s| (s.key.clone(), s)).collect() }
        })
    }

    pub fn get(&self, key: &str) -> Option<&Setting> {
        self.by_key.get(key)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_written_as_bambu_writes_them() {
        let d = Dictionary::bundled();
        assert_eq!(d.len(), 827);
        assert_eq!(d.get("pre_start_fan_time").unwrap().cpp_default(), "0");
        assert_eq!(d.get("enable_support").unwrap().cpp_default(), "0");
        assert_eq!(python_float(0.2), "0.2");
        assert_eq!(python_float(12.0), "12");
    }
}
