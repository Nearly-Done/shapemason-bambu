//! Combine Bambu presets and a list of changes into a project's `project_settings.config`, the way
//! Bambu Studio builds a project. Port of `build_settings` in `tools/make_scratch_3mf.py`.
//!
//! The rules (all verified in Bambu Studio 2.09.02.62, see FORMAT.md):
//! - printer, then process, then filament keys; only keys Bambu defines;
//! - filament values laid out slot after slot (one entry per nozzle variant on printers that have
//!   them), a slot whose preset lacks a key taking Bambu's built-in default, never `null`;
//! - every changed key listed in `different_settings_to_system` (index 0 the process, 1…n the
//!   filament slots, last the printer), or Bambu resets it to the system preset.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::dictionary::Dictionary;
use crate::profiles::{Flat, Kind, Library, first_str};
use crate::purge::{FlushData, PurgeFilament, flush_matrix, min_flush_volume};

/// Keys that describe a preset rather than set anything.
const SKIP: &[&str] = &[
    "_inherits_chain",
    "name",
    "type",
    "from",
    "instantiation",
    "inherits",
    "include",
    "setting_id",
    "description",
    "filament_id",
    "compatible_printers",
    "compatible_printers_condition",
    "compatible_prints",
    "compatible_prints_condition",
    "renamed_from",
];

/// What a project is made from, in Bambu's own terms: preset names and Bambu setting keys.
/// The research tool's recipe files (tests/fixtures/recipes) are this shape.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recipe {
    pub title: String,
    pub printer: String,
    pub process: String,
    pub bed: Option<String>,
    pub plate_name: String,
    pub filaments: Vec<RecipeFilament>,
    pub process_changes: BTreeMap<String, String>,
    /// By slot number from 1, as text (`"2"`).
    pub filament_changes: BTreeMap<String, BTreeMap<String, String>>,
    pub printer_changes: BTreeMap<String, String>,
    /// How many plates the project has; 0 or absent is one.
    pub plates: usize,
    /// The nozzle's flow variant (`High Flow`), written as `nozzle_volume_type`; absent is
    /// `Standard`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nozzle_volume_type: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecipeFilament {
    pub preset: String,
    pub colour: String,
}

#[derive(Debug)]
pub enum ProjectError {
    UnknownPreset(Kind, String),
    UnknownKey(String),
    BadSlot(usize),
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::UnknownPreset(k, n) => write!(f, "no {k:?} preset named {n:?}"),
            ProjectError::UnknownKey(k) => write!(f, "Bambu Studio has no setting {k:?}"),
            ProjectError::BadSlot(s) => write!(f, "there is no filament slot {s}"),
        }
    }
}

/// How purge volumes are filled in.
pub enum Purge<'a> {
    /// Bambu's own calculation from the colours and materials.
    Auto(&'a FlushData),
    /// A flat 280 mm³ between different filaments (what the research tool wrote without flush
    /// data; Bambu flags it). Kept for the C1 and C2 fixtures.
    Flat,
}

/// The presets a recipe names, flattened.
pub struct Presets {
    pub machine: Flat,
    pub process: Flat,
    pub filaments: Vec<Flat>,
}

impl Presets {
    pub fn load(lib: &Library, r: &Recipe) -> Result<Presets, ProjectError> {
        let get = |kind, name: &str| lib.resolve(kind, name).ok_or(ProjectError::UnknownPreset(kind, name.into()));
        Ok(Presets {
            machine: get(Kind::Machine, &r.printer)?,
            process: get(Kind::Process, &r.process)?,
            filaments: r.filaments.iter().map(|f| get(Kind::Filament, &f.preset)).collect::<Result<_, _>>()?,
        })
    }
}

/// `project_settings.config` for a recipe, as an ordered JSON object of strings and string lists.
pub fn build_settings(
    presets: &Presets,
    dict: &Dictionary,
    r: &Recipe,
    purge: Purge,
    version: &str,
) -> Result<Map<String, Value>, ProjectError> {
    let keep = |f: &Flat| -> Vec<(String, Value)> {
        f.values
            .iter()
            .filter(|(k, _)| !SKIP.contains(&k.as_str()) && dict.contains(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let mut s = Map::new();
    s.extend(keep(&presets.machine));
    s.extend(keep(&presets.process));

    // Filament settings: each slot's list, one slot after another.
    let fils = &presets.filaments;
    let kept: Vec<Map<String, Value>> = fils.iter().map(|f| keep(f).into_iter().collect()).collect();
    let mut fil_keys: Vec<&String> = kept.iter().flat_map(|m| m.keys()).collect();
    fil_keys.sort();
    fil_keys.dedup();
    for k in fil_keys {
        let mut vals = vec![];
        for m in &kept {
            match m.get(k) {
                Some(Value::Array(a)) => vals.extend(a.iter().cloned()),
                Some(v) => vals.push(v.clone()),
                // A preset without this key gets Bambu's built-in default, as Bambu does.
                None => vals.push(Value::String(dict.get(k).map(|d| d.cpp_default()).unwrap_or_default())),
            }
        }
        s.insert(k.clone(), Value::Array(vals));
    }
    let n = fils.len();
    let self_index: Vec<Value> = fils
        .iter()
        .enumerate()
        .flat_map(|(i, f)| {
            let variants = f.strings("filament_extruder_variant").len().max(1);
            std::iter::repeat_n(Value::String((i + 1).to_string()), variants)
        })
        .collect();
    s.insert("filament_self_index".into(), Value::Array(self_index));

    let strs = |v: Vec<String>| Value::Array(v.into_iter().map(Value::String).collect());
    let text = |v: &str| Value::String(v.to_string());
    // Identity.
    s.insert("name".into(), text("project_settings"));
    s.insert("from".into(), text("project"));
    s.insert("version".into(), text(version));
    s.insert("print_settings_id".into(), text(&r.process));
    s.insert("printer_settings_id".into(), text(&r.printer));
    s.insert("filament_settings_id".into(), strs(r.filaments.iter().map(|f| f.preset.clone()).collect()));
    s.insert(
        "filament_ids".into(),
        strs(fils.iter().map(|f| f.values.get("filament_id").and_then(first_str).unwrap_or("").to_string()).collect()),
    );
    s.insert("filament_colour".into(), strs(r.filaments.iter().map(|f| f.colour.clone()).collect()));
    s.insert("curr_bed_type".into(), text(r.bed.as_deref().unwrap_or("Textured PEI Plate")));
    s.insert("print_compatible_printers".into(), strs(vec![r.printer.clone()]));

    // Project-level values no preset holds.
    let rep = |v: &str, k: usize| strs(vec![v.to_string(); k]);
    s.insert("filament_map".into(), rep("1", n));
    s.insert("filament_map_mode".into(), text("Auto For Flush"));
    s.insert("filament_nozzle_map".into(), rep("0", n));
    s.insert("filament_volume_map".into(), rep("0", n));
    let matrix: Vec<String> = match purge {
        Purge::Auto(data) => auto_purge(data, presets, r),
        Purge::Flat => (0..n * n).map(|i| if i / n == i % n { "0" } else { "280" }.to_string()).collect(),
    };
    s.insert("flush_volumes_matrix".into(), strs(matrix));
    s.insert("flush_volumes_vector".into(), rep("140", 2 * n));
    // One wipe tower position per plate, each where the first plate's is.
    s.insert("wipe_tower_x".into(), rep("165", r.plates.max(1)));
    s.insert("wipe_tower_y".into(), rep("220", r.plates.max(1)));
    s.insert("nozzle_volume_type".into(), rep(r.nozzle_volume_type.as_deref().unwrap_or("Standard"), 1));

    // The changes, listed so Bambu keeps them.
    let mut diff: Vec<Vec<String>> = vec![vec![]; n + 2];
    for (k, v) in &r.process_changes {
        if !dict.contains(k) {
            return Err(ProjectError::UnknownKey(k.clone()));
        }
        s.insert(k.clone(), text(v));
        diff[0].push(k.clone());
    }
    for (slot, changes) in &r.filament_changes {
        let i = slot.parse::<usize>().ok().filter(|i| (1..=n).contains(i)).ok_or(ProjectError::BadSlot(0))? - 1;
        for (k, v) in changes {
            let Some(Value::Array(list)) = s.get_mut(k) else { return Err(ProjectError::UnknownKey(k.clone())) };
            let per = list.len() / n;
            for e in &mut list[i * per..(i + 1) * per] {
                *e = text(v);
            }
            diff[i + 1].push(k.clone());
        }
    }
    for (k, v) in &r.printer_changes {
        if !dict.contains(k) {
            return Err(ProjectError::UnknownKey(k.clone()));
        }
        s.insert(k.clone(), text(v));
        diff[n + 1].push(k.clone());
    }
    for d in &mut diff {
        d.sort();
        d.dedup();
    }
    s.insert("different_settings_to_system".into(), strs(diff.iter().map(|d| d.join(";")).collect()));
    Ok(s)
}

/// Bambu's automatic purge volumes for these filaments and colours on this printer
/// (`purge_matrix` in the research tool; `get_min_flush_volumes` in Plater.cpp for the minimum).
pub fn auto_purge(data: &FlushData, p: &Presets, r: &Recipe) -> Vec<String> {
    let num = |f: &Flat, k: &str, d: f64| f.first(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d);
    let m = &p.machine;
    let dataset = num(m, "nozzle_flush_dataset", 0.0) as i32;
    let nozzle_volume = num(m, "nozzle_volume", 0.0);
    let level = num(m, "enable_long_retraction_when_cut", 0.0) as i32;
    let machine_on = m.first("long_retractions_when_cut") == Some("1");
    let printer_len = num(m, "retraction_distances_when_cut", 18.0);
    let filaments: Vec<PurgeFilament> = p
        .filaments
        .iter()
        .zip(&r.filaments)
        .map(|(f, rf)| {
            let mut retract = if level != 0 && machine_on { printer_len } else { 0.0 };
            match f.first("filament_long_retractions_when_cut") {
                Some("0") => retract = 0.0,
                Some("1") if level == 2 => {
                    retract = f
                        .first("filament_retraction_distances_when_cut")
                        .filter(|v| *v != "nil")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(printer_len)
                }
                _ => {}
            }
            PurgeFilament {
                colour: rf.colour.clone(),
                filament_id: f.values.get("filament_id").and_then(first_str).unwrap_or("").to_string(),
                min_flush: min_flush_volume(nozzle_volume, num(f, "filament_diameter", 1.75), retract),
                support: f.first("filament_is_support") == Some("1"),
            }
        })
        .collect();
    flush_matrix(data, &filaments, dataset, 1.0).into_iter().map(|v| (v as i64).to_string()).collect()
}
