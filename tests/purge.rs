//! The purge port against matrices Bambu Studio itself accepted or saved.

use serde_json::Value;
use shapestudio_bambu::purge::*;

/// A fixture's `Metadata/project_settings.config`.
macro_rules! settings {
    ($name:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!(
            "fixtures/expected/",
            $name,
            "/Metadata/project_settings.config"
        )))
        .unwrap()
    };
}

fn strings(s: &Value, key: &str) -> Vec<String> {
    match &s[key] {
        Value::Array(a) => a.iter().map(|v| v.as_str().unwrap().to_owned()).collect(),
        Value::String(v) => vec![v.clone()],
        Value::Number(n) => vec![n.to_string()],
        v => panic!("{key}: {v}"),
    }
}

/// `get_min_flush_volumes` (Plater.cpp) for nozzle 0, as `tools/make_scratch_3mf.py` `purge_matrix()`
/// applies it, reading each filament's value for the printer's first extruder variant.
fn min_flushes(s: &Value) -> Vec<i64> {
    let num = |key: &str, i: usize| strings(s, key)[i].parse::<f64>().unwrap();
    let nozzle_volume = num("nozzle_volume", 0);
    let level = num("enable_long_retraction_when_cut", 0) as i64;
    let machine_on = strings(s, "long_retractions_when_cut")[0] == "1";
    let printer_len = num("retraction_distances_when_cut", 0);
    let variant = &strings(s, "printer_extruder_variant")[0];
    let variants = strings(s, "filament_extruder_variant");
    let n = strings(s, "filament_colour").len();
    let per = variants.len() / n;
    (0..n)
        .map(|i| {
            let k = i * per + variants[i * per..(i + 1) * per].iter().position(|v| v == variant).unwrap();
            let f_on = &strings(s, "filament_long_retractions_when_cut")[k];
            let f_len = &strings(s, "filament_retraction_distances_when_cut")[k];
            let mut retract = if level != 0 && machine_on { printer_len } else { 0.0 };
            if f_on == "0" {
                retract = 0.0;
            } else if f_on == "1" && level == 2 {
                retract = if f_len == "nil" { printer_len } else { f_len.parse().unwrap() };
            }
            min_flush_volume(nozzle_volume, num("filament_diameter", i), retract)
        })
        .collect()
}

/// Works out the matrix from a fixture's own colours, ids, support flags and printer, and
/// compares it with the `flush_volumes_matrix` Bambu Studio accepted.
fn check(s: Value) {
    let colours = strings(&s, "filament_colour");
    let ids = strings(&s, "filament_ids");
    let support = strings(&s, "filament_is_support");
    let mins = min_flushes(&s);
    // The P2S: nozzle_volume 110 and long retraction on cut off at the machine
    // (long_retractions_when_cut 0) with no filament turning it on (nil), so every slot gets 110.
    assert!(mins.iter().all(|&m| m == 110), "{mins:?}");
    let filaments: Vec<PurgeFilament> = (0..colours.len())
        .map(|i| PurgeFilament {
            colour: colours[i].clone(),
            filament_id: ids[i].clone(),
            min_flush: mins[i],
            support: support[i] == "1",
        })
        .collect();
    let dataset = strings(&s, "nozzle_flush_dataset")[0].parse().unwrap();
    let got: Vec<String> =
        flush_matrix(&FlushData::bundled(), &filaments, dataset, 1.0).iter().map(|v| v.to_string()).collect();
    assert_eq!(got, strings(&s, "flush_volumes_matrix"));
}

#[test]
fn c1b_auto_purge() {
    check(settings!("C1b"));
}

#[test]
fn c3_every_rule() {
    check(settings!("C3"));
}

#[test]
fn c3a_with_one_change() {
    check(settings!("C3a"));
}

#[test]
fn c3b_pla_only() {
    check(settings!("C3b"));
}

#[test]
fn c3c_pla_and_petg() {
    check(settings!("C3c"));
}

#[test]
fn c3d_pla_and_support() {
    check(settings!("C3d"));
}

/// The MakerWorld "Arbolito" project (P2S, two PLA Matte), saved by Bambu Studio 2.08 and again
/// by 2.09 with `flush_volumes_matrix` 0, 279, 173, 0 (Presets Exploration, 01 Samples).
#[test]
fn makerworld_arbolito() {
    let pla_matte = |colour: &str| PurgeFilament {
        colour: colour.to_owned(),
        filament_id: "GFA01".to_owned(),
        min_flush: min_flush_volume(110.0, 1.75, 0.0),
        support: false,
    };
    let m = flush_matrix(&FlushData::bundled(), &[pla_matte("#68724D"), pla_matte("#AE835B")], 0, 1.0);
    assert_eq!(m, [0.0, 279.0, 173.0, 0.0]);
}

#[test]
fn min_flush_volume_truncates_like_bambu() {
    assert_eq!(min_flush_volume(110.0, 1.75, 0.0), 110);
    assert_eq!(min_flush_volume(110.0, 1.75, 10.0), 85); // 110 − 24.05
    assert_eq!(min_flush_volume(110.0, 1.75, 18.0), 66); // 110 − 43.30
    assert_eq!(min_flush_volume(110.9, 1.75, 10.9), 85); // both truncated to whole numbers first
}

fn filament(colour: &str) -> PurgeFilament {
    PurgeFilament { colour: colour.to_owned(), filament_id: String::new(), min_flush: 110, support: false }
}

#[test]
fn unparsable_and_transparent_colours_count_as_white() {
    let data = FlushData::bundled();
    let white = flush_matrix(&data, &[filament("#C12E1F"), filament("#FFFFFF")], 1, 1.0);
    for odd in ["", "#", "nonsense", "#12345", "#12345G", "#ÿÿÿÿÿÿ", "#123456ZZ", "#00000000"] {
        assert_eq!(flush_matrix(&data, &[filament("#C12E1F"), filament(odd)], 1, 1.0), white, "{odd:?}");
    }
    // The # is optional and hex digits may be lower case.
    assert_eq!(flush_matrix(&data, &[filament("c12e1f"), filament("#ffffff")], 1, 1.0), white);
}

#[test]
fn support_rules_and_multiplier() {
    let data = FlushData::bundled();
    let mut support = filament("#FFFFFF");
    support.support = true;
    let m = flush_matrix(&data, &[filament("#000000"), support], 0, 1.0);
    assert_eq!(m[1], 230.0); // into support
    assert!(m[2] >= 700.0); // out of support
    let half = flush_matrix(&data, &[filament("#000000"), filament("#F4EE2A")], 0, 0.5);
    let full = flush_matrix(&data, &[filament("#000000"), filament("#F4EE2A")], 0, 1.0);
    assert_eq!(half, full.iter().map(|v| v * 0.5).collect::<Vec<_>>());
}

#[test]
fn missing_data_falls_back_to_the_formula() {
    let none = FlushData::parse("", "", "", "not json");
    let pair = [filament("#000000"), filament("#F4EE2A")];
    for dataset in [0, 1, 2, 7, -1] {
        let m = flush_matrix(&none, &pair, dataset, 1.0);
        assert!(m[1] > 110.0 && m[1] <= 900.0, "{m:?}");
    }
    // Dataset 0's table has black to yellow at 450; the formula alone gives something else.
    assert_eq!(flush_matrix(&FlushData::bundled(), &pair, 0, 1.0)[1], 560.0);
    assert_ne!(flush_matrix(&none, &pair, 0, 1.0)[1], 560.0);
}
