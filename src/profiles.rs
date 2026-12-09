//! Bambu Studio's preset library, and flattening a preset the way Bambu Studio loads it.
//!
//! Bambu's presets inherit from each other (`inherits`) and pull in shared templates (`include`).
//! Bambu applies a preset as: its parent (flattened), then its `include` templates, then its own
//! keys (PresetBundle.cpp, `load_vendor_configs_from_json`). Port of `tools/flatten_presets.py`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::OnceLock;

use include_dir::{Dir, include_dir};
use serde_json::{Map, Value};

/// Bambu Studio's own presets (resources/profiles/BBL at the version in `BUNDLED_VERSION`),
/// unmodified.
#[cfg(not(target_arch = "wasm32"))]
static BUNDLED: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/data/profiles/BBL");

/// The web build carries only the machine presets (every printer, so `machines` answers at once);
/// the process and filament presets come in per-family packs when a printer is chosen
/// ([`crate::packs`], spec/web.md).
#[cfg(target_arch = "wasm32")]
static BUNDLED_MACHINES: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/data/profiles/BBL/machine");

/// The JSON files built into this build, by kind.
fn bundled_files() -> Vec<(Kind, &'static [u8])> {
    let mut files = vec![];
    #[cfg(not(target_arch = "wasm32"))]
    for kind in [Kind::Machine, Kind::Process, Kind::Filament] {
        if let Some(dir) = BUNDLED.get_dir(kind.dir()) {
            for f in dir.files() {
                if f.path().extension().is_some_and(|e| e == "json") {
                    files.push((kind, f.contents()));
                }
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    for f in BUNDLED_MACHINES.files() {
        if f.path().extension().is_some_and(|e| e == "json") {
            files.push((Kind::Machine, f.contents()));
        }
    }
    files
}

/// The Bambu Studio release the bundled presets come from.
pub const BUNDLED_VERSION: &str = "02.09.02.62";

/// Keys that describe a preset rather than set anything; an `include` template doesn't pass them on.
const META: &[&str] = &["name", "type", "from", "instantiation", "inherits", "include", "setting_id", "description"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Machine,
    Process,
    Filament,
}

impl Kind {
    pub fn dir(self) -> &'static str {
        match self {
            Kind::Machine => "machine",
            Kind::Process => "process",
            Kind::Filament => "filament",
        }
    }
}

/// A flattened preset: every key it ends up with, and the chain it was built from.
#[derive(Debug, Clone)]
pub struct Flat {
    pub name: String,
    pub values: Map<String, Value>,
    /// The preset, its parents and its includes, in the order Bambu reads them.
    pub chain: Vec<String>,
}

impl Flat {
    /// A key's value as text, the first entry if it is a list.
    pub fn first(&self, key: &str) -> Option<&str> {
        first_str(self.values.get(key)?)
    }

    pub fn strings(&self, key: &str) -> Vec<String> {
        match self.values.get(key) {
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
            Some(Value::String(s)) => vec![s.clone()],
            _ => vec![],
        }
    }
}

pub fn first_str(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        Value::Array(a) => a.first().and_then(Value::as_str),
        _ => None,
    }
}

/// Every preset of one vendor folder, by kind and name, plus the printer models.
#[derive(Clone)]
pub struct Library {
    raw: HashMap<(Kind, String), Map<String, Value>>,
    models: HashMap<String, Map<String, Value>>,
    /// Instantiable machine presets, sorted by name.
    machine_names: Vec<String>,
}

impl Library {
    /// The presets bundled with the plugin.
    pub fn bundled() -> &'static Library {
        static LIB: OnceLock<Library> = OnceLock::new();
        LIB.get_or_init(|| Library::from_files(bundled_files()))
    }

    /// The same library with only its machine presets and printer models: what the web build
    /// starts with.
    pub fn machines_only(&self) -> Library {
        Library {
            raw: self
                .raw
                .iter()
                .filter(|((k, _), _)| *k == Kind::Machine)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            models: self.models.clone(),
            machine_names: self.machine_names.clone(),
        }
    }

    /// Add process or filament presets (from a preset pack), each a preset file's object with its
    /// `name`. A preset already present is replaced. Machine presets are built in and not added.
    pub fn add_presets(&mut self, kind: Kind, presets: impl IntoIterator<Item = Map<String, Value>>) {
        if kind == Kind::Machine {
            return;
        }
        for d in presets {
            if let Some(name) = d.get("name").and_then(Value::as_str).map(str::to_string) {
                self.raw.insert((kind, name), d);
            }
        }
    }

    /// A preset as its file has it, unflattened.
    pub fn raw(&self, kind: Kind, name: &str) -> Option<&Map<String, Value>> {
        self.raw.get(&(kind, name.to_string()))
    }

    /// The printer family (Bambu's printer model, `Bambu Lab P2S`) a machine preset belongs to.
    pub fn family(&self, machine: &str) -> Option<String> {
        self.resolve(Kind::Machine, machine)?.first("printer_model").map(str::to_string)
    }

    /// Every family with the machine presets a user can pick in it, by family name.
    pub fn families(&self) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for m in &self.machine_names {
            if let Some(f) = self.family(m) {
                out.entry(f).or_default().push(m.clone());
            }
        }
        out
    }

    /// Add `name` and every preset it reads (parents and `include` templates, all the way up) to
    /// `out`: what a library needs to flatten it.
    pub fn closure(&self, kind: Kind, name: &str, out: &mut BTreeSet<String>) {
        let Some(d) = self.raw.get(&(kind, name.to_string())) else { return };
        if !out.insert(name.to_string()) {
            return;
        }
        if let Some(parent) = d.get("inherits").and_then(Value::as_str).filter(|p| !p.is_empty()) {
            self.closure(kind, parent, out);
        }
        match d.get("include") {
            Some(Value::String(s)) => self.closure(kind, s, out),
            Some(Value::Array(a)) => {
                for inc in a.iter().filter_map(Value::as_str) {
                    self.closure(kind, inc, out);
                }
            }
            _ => {}
        }
    }

    /// The presets in a Bambu Studio `profiles/BBL` folder (an installed Bambu Studio's, or a
    /// newer source checkout's).
    pub fn from_dir(root: &Path) -> std::io::Result<Library> {
        let mut texts = vec![];
        for kind in [Kind::Machine, Kind::Process, Kind::Filament] {
            for entry in std::fs::read_dir(root.join(kind.dir()))? {
                let p = entry?.path();
                if p.extension().is_some_and(|e| e == "json") {
                    texts.push((kind, std::fs::read(&p)?));
                }
            }
        }
        Ok(Library::from_files(texts.iter().map(|(k, b)| (*k, b.as_slice())).collect()))
    }

    fn from_files(files: Vec<(Kind, &[u8])>) -> Library {
        let mut raw = HashMap::new();
        let mut models = HashMap::new();
        for (kind, bytes) in files {
            // Bambu skips a file it can't read; so do we.
            let Ok(Value::Object(d)) = serde_json::from_slice::<Value>(bytes) else { continue };
            let Some(name) = d.get("name").and_then(Value::as_str).map(str::to_string) else { continue };
            if d.get("type").and_then(Value::as_str) == Some("machine_model") {
                models.insert(name, d);
            } else {
                raw.insert((kind, name), d);
            }
        }
        let mut machine_names: Vec<String> = raw
            .iter()
            .filter(|((k, _), d)| *k == Kind::Machine && instantiable(d))
            .map(|((_, n), _)| n.clone())
            .collect();
        machine_names.sort();
        Library { raw, models, machine_names }
    }

    /// One preset, flattened. `None` if there is no preset of that kind and name.
    pub fn resolve(&self, kind: Kind, name: &str) -> Option<Flat> {
        self.raw.get(&(kind, name.to_string()))?;
        let (values, chain) = self.flatten(kind, name, 0);
        Some(Flat { name: name.to_string(), values, chain })
    }

    fn flatten(&self, kind: Kind, name: &str, depth: usize) -> (Map<String, Value>, Vec<String>) {
        let Some(d) = self.raw.get(&(kind, name.to_string())) else {
            return (Map::new(), vec![format!("{name} (missing)")]);
        };
        let mut chain = vec![name.to_string()];
        let mut merged = Map::new();
        if let Some(parent) = d.get("inherits").and_then(Value::as_str).filter(|p| !p.is_empty())
            && depth < 32
        {
            let (base, parent_chain) = self.flatten(kind, parent, depth + 1);
            merged = base;
            chain.extend(parent_chain);
        }
        let includes: Vec<&str> = match d.get("include") {
            Some(Value::String(s)) => vec![s.as_str()],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        for inc in includes {
            match self.raw.get(&(kind, inc.to_string())) {
                Some(t) => {
                    for (k, v) in t {
                        if !META.contains(&k.as_str()) {
                            merged.insert(k.clone(), v.clone());
                        }
                    }
                    chain.push(format!("include: {inc}"));
                }
                None => chain.push(format!("{inc} (missing include)")),
            }
        }
        for (k, v) in d {
            if k != "inherits" && k != "include" {
                merged.insert(k.clone(), v.clone());
            }
        }
        (merged, chain)
    }

    /// The names of the machine presets a user can pick (one per printer and nozzle).
    pub fn machine_names(&self) -> &[String] {
        &self.machine_names
    }

    /// A printer model (`Bambu Lab P2S`): its plates, default materials and so on.
    pub fn model(&self, name: &str) -> Option<&Map<String, Value>> {
        self.models.get(name)
    }

    /// The printer model (`Bambu Lab P1S`) a printer reporting `model_id` (`C12`) is.
    pub fn model_for_id(&self, model_id: &str) -> Option<&str> {
        self.models
            .iter()
            .find(|(_, m)| m.get("model_id").and_then(Value::as_str) == Some(model_id))
            .map(|(name, _)| name.as_str())
    }

    /// The process or filament presets a user can pick for one machine preset, flattened, by name.
    pub fn compatible(&self, kind: Kind, machine: &str) -> Vec<Flat> {
        let mut names: Vec<&String> =
            self.raw.iter().filter(|((k, _), d)| *k == kind && instantiable(d)).map(|((_, n), _)| n).collect();
        names.sort();
        names
            .into_iter()
            .filter_map(|n| self.resolve(kind, n))
            .filter(|f| match f.values.get("compatible_printers") {
                Some(Value::Array(a)) => a.iter().any(|p| p.as_str() == Some(machine)),
                _ => false,
            })
            .collect()
    }
}

fn instantiable(d: &Map<String, Value>) -> bool {
    d.get("instantiation").and_then(Value::as_str) == Some("true")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_the_p2s_like_the_research_tool() {
        let lib = Library::bundled();
        let m = lib.resolve(Kind::Machine, "Bambu Lab P2S 0.4 nozzle").unwrap();
        assert_eq!(m.chain[1], "fdm_bbl_3dp_001_common");
        assert!(m.chain.iter().any(|c| c == "include: Bambu Lab P2S 0.4 nozzle template machine_start_gcode"));
        assert_eq!(m.first("printable_height"), Some("256"));
        assert_eq!(m.strings("nozzle_volume"), ["110", "110", "110"]);
        assert!(m.values.contains_key("machine_start_gcode"));
        let procs = lib.compatible(Kind::Process, "Bambu Lab P2S 0.4 nozzle");
        assert_eq!(procs.len(), 7, "{:?}", procs.iter().map(|p| &p.name).collect::<Vec<_>>());
        let fils = lib.compatible(Kind::Filament, "Bambu Lab P2S 0.4 nozzle");
        assert_eq!(fils.len(), 75);
    }
}
