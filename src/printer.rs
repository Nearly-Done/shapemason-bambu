//! A Bambu printer's status report in the protocol's terms: the nozzle fitted, the last plate it
//! saw and the filament in each AMS tray. Pure: the report comes in as JSON (read by
//! [`crate::mqtt`] natively), so this runs and is tested on every target.
//!
//! The nozzle codes follow Bambu Studio's `DevNozzleSystem.cpp`; the plate codes follow the order
//! of Bambu Studio's plate types, which the printer's `device.plate.base` appears to use
//! (spec/printer.md).

use serde_json::Value;
use shapesetter_protocol::{
    Certainty, FilamentUnit, InstalledNozzle, Match, PlateReading, PrinterState, UnitKind, UnitSlot,
};

/// The nozzle materials Bambu fits to its hotends, as `machines` lists them. Bambu Studio's
/// presets don't say which a model takes, so every machine lists all three.
pub const NOZZLE_MATERIALS: [&str; 3] = ["Stainless steel", "Hardened steel", "Tungsten carbide"];

/// A material preset the reading may match a tray to.
#[derive(Debug, Clone, Default)]
pub struct Candidate {
    pub id: String,
    pub filament_id: Option<String>,
    /// `filament_type` (`PLA`).
    pub material: String,
    pub vendor: String,
}

/// A nozzle code (`HS01`, `HH00-0.6`) or the word older printers send (`hardened_steel`) as a
/// variant and a material, each `None` when the code doesn't say.
pub fn decode_nozzle(code: &str) -> (Option<&'static str>, Option<&'static str>) {
    let word = match code {
        "stainless_steel" => Some("Stainless steel"),
        "hardened_steel" => Some("Hardened steel"),
        "tungsten_carbide" => Some("Tungsten carbide"),
        "brass" => Some("Brass"),
        _ => None,
    };
    if word.is_some() {
        return (None, word);
    }
    let code = code.split('-').next().unwrap_or(code);
    let b = code.as_bytes();
    // A hotend's code: `H`, a flow letter, two material digits. `C`, `L` and `F` are other tools.
    if b.len() < 4 || b[0] != b'H' {
        return (None, None);
    }
    let variant = match b[1] {
        b'S' | b'A' | b'X' => Some("Standard"),
        b'H' | b'E' => Some("High Flow"),
        b'U' => Some("TPU High Flow"),
        b'T' => Some("TPU285"),
        b'B' => Some("E3D High Flow"),
        _ => None,
    };
    let material = match &code[2..4] {
        "00" => Some("Stainless steel"),
        "01" => Some("Hardened steel"),
        "05" => Some("Tungsten carbide"),
        _ => None,
    };
    (variant, material)
}

/// The plate `device.plate.base` names, as this plugin's plate id. `None` for 0 (no plate
/// identified) and codes past Bambu Studio's public list.
pub fn decode_plate(base: i64) -> Option<&'static str> {
    match base {
        1 => Some("Cool Plate"),
        2 => Some("Engineering Plate"),
        3 => Some("High Temp Plate"),
        4 => Some("Textured PEI Plate"),
        5 => Some("Supertack Plate"),
        6 => Some("3D Effect Plate"),
        _ => None,
    }
}

/// A number the printer sends as a number or a numeric string.
fn number(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn text(v: Option<&Value>) -> Option<String> {
    v?.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// The nozzles a report names: the `device.nozzle` list where the printer sends one, else the
/// top-level `nozzle_type` and `nozzle_diameter` older printers send.
pub fn nozzles(report: &Value) -> Vec<InstalledNozzle> {
    let print = &report["print"];
    let listed: Vec<InstalledNozzle> = print["device"]["nozzle"]["info"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let position = n["id"].as_u64()? as u32 + 1;
            let (variant, material) = n["type"].as_str().map(decode_nozzle).unwrap_or_default();
            Some(InstalledNozzle {
                position,
                diameter: number(n.get("diameter")).filter(|d| *d > 0.0),
                variant: variant.map(str::to_string),
                material: material.map(str::to_string),
            })
        })
        .collect();
    if !listed.is_empty() {
        return listed;
    }
    let diameter = number(print.get("nozzle_diameter")).filter(|d| *d > 0.0);
    let (variant, material) = print["nozzle_type"].as_str().map(decode_nozzle).unwrap_or_default();
    if diameter.is_none() && variant.is_none() && material.is_none() {
        return vec![];
    }
    vec![InstalledNozzle {
        position: 1,
        diameter,
        variant: variant.map(str::to_string),
        material: material.map(str::to_string),
    }]
}

/// The last plate the printer identified.
pub fn plate(report: &Value) -> Option<PlateReading> {
    let id = decode_plate(report["print"]["device"]["plate"]["base"].as_i64()?)?;
    Some(PlateReading { id: Some(id.into()), name: None, certainty: Certainty::LastSeen })
}

/// `482960FF` as `#482960`; a colour that isn't opaque keeps its alpha.
fn colour(hex: &str) -> Option<String> {
    let hex = hex.trim().trim_start_matches('#');
    if !(hex.len() == 6 || hex.len() == 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_uppercase();
    Some(match hex.strip_suffix("FF").filter(|h| h.len() == 6) {
        Some(rgb) => format!("#{rgb}"),
        None => format!("#{hex}"),
    })
}

/// One AMS tray or external spool as a slot, matched against `candidates`.
fn slot(tray: &Value, position: u32, candidates: &[Candidate]) -> UnitSlot {
    let material_type = text(tray.get("tray_type"));
    if material_type.is_none() {
        return UnitSlot { position, ..UnitSlot::default() };
    }
    let filament_id = text(tray.get("tray_info_idx"));
    let exact = filament_id.as_deref().and_then(|id| candidates.iter().find(|c| c.filament_id.as_deref() == Some(id)));
    let by_type = || {
        let t = material_type.as_deref()?;
        candidates.iter().find(|c| c.vendor == "Generic" && c.material.eq_ignore_ascii_case(t))
    };
    let (preset, matched) = match exact {
        Some(c) => (Some(c), Match::Exact),
        None => match by_type() {
            Some(c) => (Some(c), Match::ByType),
            None => (None, Match::None),
        },
    };
    let colours: Vec<String> = match tray["cols"].as_array() {
        Some(cols) if !cols.is_empty() => cols.iter().filter_map(|c| c.as_str().and_then(colour)).collect(),
        _ => tray["tray_color"].as_str().and_then(colour).into_iter().collect(),
    };
    let temp = (number(tray.get("nozzle_temp_min")), number(tray.get("nozzle_temp_max")));
    let tag = tray["tag_uid"].as_str().unwrap_or("");
    UnitSlot {
        position,
        loaded: true,
        material: preset.map(|c| c.id.clone()),
        matched: Some(matched),
        filament_id,
        material_type,
        name: text(tray.get("tray_sub_brands")),
        vendor: preset.map(|c| c.vendor.clone()).filter(|v| !v.is_empty()),
        colours,
        nozzle_temperature: match temp {
            (Some(lo), Some(hi)) if lo > 0.0 && hi >= lo => Some([lo, hi]),
            _ => None,
        },
        spool_weight: number(tray.get("tray_weight")).filter(|w| *w > 0.0),
        remaining: number(tray.get("remain")).filter(|r| (0.0..=100.0).contains(r)),
        tagged: !tag.is_empty() && tag.bytes().any(|b| b != b'0'),
    }
}

/// The name of AMS unit `id` from the version report's modules (`AMS 2 Pro (1)`), else `AMS n`.
fn unit_name(report: &Value, id: u64) -> String {
    let suffix = format!("/{id}");
    report["info"]["module"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["name"].as_str().is_some_and(|n| n.ends_with(&suffix)))
        .find_map(|m| text(m.get("product_name")).filter(|p| p.contains("AMS")))
        .unwrap_or_else(|| format!("AMS {}", id + 1))
}

/// Every AMS unit and the external spool holder, with their trays.
pub fn units(report: &Value, candidates: &[Candidate]) -> Vec<FilamentUnit> {
    let print = &report["print"];
    let mut units: Vec<FilamentUnit> = print["ams"]["ams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| {
            let id = text(u.get("id"))?.parse::<u64>().ok()?;
            let slots = u["tray"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| {
                    let pos = text(t.get("id"))?.parse::<u32>().ok()? + 1;
                    Some(slot(t, pos, candidates))
                })
                .collect();
            Some(FilamentUnit { id: id.to_string(), name: unit_name(report, id), kind: UnitKind::Feeder, slots })
        })
        .collect();
    // The external spool: `vir_slot` (a list, one per nozzle) on newer firmware, `vt_tray` before.
    let external: Vec<&Value> = match print["vir_slot"].as_array() {
        Some(list) => list.iter().collect(),
        None => print.get("vt_tray").into_iter().filter(|v| v.is_object()).collect(),
    };
    if !external.is_empty() {
        let slots = external.iter().enumerate().map(|(i, t)| slot(t, i as u32 + 1, candidates)).collect();
        units.push(FilamentUnit {
            id: "external".into(),
            name: "External spool".into(),
            kind: UnitKind::External,
            slots,
        });
    }
    units
}

/// The printer's firmware version, from the version report.
pub fn firmware(report: &Value) -> Option<String> {
    report["info"]["module"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| m["name"] == "ota")
        .and_then(|m| text(m.get("sw_ver")))
}

/// The whole reading. `machine` is the plugin's machine for the printer as fitted, when known, and
/// `candidates` its material presets.
pub fn translate(report: &Value, machine: Option<String>, candidates: &[Candidate]) -> PrinterState {
    PrinterState {
        machine,
        nozzles: nozzles(report),
        plate: plate(report),
        units: units(report, candidates),
        firmware: firmware(report),
        notes: vec![],
    }
}

/// Merge one report message into the state read so far: the printer sends partial updates, each
/// replacing only the keys it carries.
pub fn merge(into: &mut Value, more: Value) {
    match (into, more) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                match a.get_mut(&k) {
                    Some(existing) if existing.is_object() && v.is_object() => merge(existing, v),
                    _ => {
                        a.insert(k, v);
                    }
                }
            }
        }
        (slot, v) => *slot = v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nozzle_codes_decode() {
        assert_eq!(decode_nozzle("HS01"), (Some("Standard"), Some("Hardened steel")));
        assert_eq!(decode_nozzle("HH00-0.6"), (Some("High Flow"), Some("Stainless steel")));
        assert_eq!(decode_nozzle("HS05"), (Some("Standard"), Some("Tungsten carbide")));
        assert_eq!(decode_nozzle("HB01"), (Some("E3D High Flow"), Some("Hardened steel")));
        assert_eq!(decode_nozzle("hardened_steel"), (None, Some("Hardened steel")));
        assert_eq!(decode_nozzle("C001"), (None, None));
        assert_eq!(decode_nozzle("N/A"), (None, None));
    }

    #[test]
    fn plate_codes_decode() {
        assert_eq!(decode_plate(4), Some("Textured PEI Plate"));
        assert_eq!(decode_plate(0), None);
        assert_eq!(decode_plate(13), None);
    }

    #[test]
    fn colours_drop_an_opaque_alpha() {
        assert_eq!(colour("482960FF").as_deref(), Some("#482960"));
        assert_eq!(colour("00000000").as_deref(), Some("#00000000"));
        assert_eq!(colour("zz"), None);
    }

    #[test]
    fn partial_updates_merge() {
        let mut state = serde_json::json!({"print": {"ams": {"tray_now": "255"}, "bed_temper": 20}});
        merge(&mut state, serde_json::json!({"print": {"ams": {"version": 1}, "bed_temper": 25}}));
        assert_eq!(state, serde_json::json!({"print": {"ams": {"tray_now": "255", "version": 1}, "bed_temper": 25}}));
    }

    #[test]
    fn an_older_report_gives_its_nozzle_from_the_top_level() {
        let report = serde_json::json!({"print": {"nozzle_diameter": "0.6", "nozzle_type": "stainless_steel"}});
        let n = nozzles(&report);
        assert_eq!(n.len(), 1);
        assert_eq!((n[0].diameter, n[0].material.as_deref()), (Some(0.6), Some("Stainless steel")));
        assert!(plate(&report).is_none());
        assert!(units(&report, &[]).is_empty());
    }

    #[test]
    fn an_older_external_spool_comes_from_vt_tray() {
        let report =
            serde_json::json!({"print": {"vt_tray": {"id": "254", "tray_type": "PETG", "tray_color": "FFFFFFFF"}}});
        let u = units(&report, &[]);
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].kind, UnitKind::External);
        assert_eq!(u[0].slots[0].matched, Some(Match::None));
        assert_eq!(u[0].slots[0].colours, ["#FFFFFF"]);
    }
}
