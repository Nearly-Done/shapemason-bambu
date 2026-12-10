//! Objects on several plates of one Bambu Studio project (protocol v0.4.0, `JobObject.plate`;
//! FORMAT.md, "Plates"): one `<plate>` per plate number with each object's instance on its plate,
//! the plates' objects moved to where Bambu Studio puts each plate, and the per-plate settings.

use std::collections::BTreeMap;
use std::io::Read;

use serde_json::{Value, json};
use shapesetter_bambu::plugin::Bambu;
use shapesetter_protocol::serve::{Plugin, handle};

/// The objects, as (name, plate, position).
type Objects<'a> = &'a [(&'a str, Option<u32>, Option<[f64; 2]>)];

fn request(objects: Objects) -> Value {
    let stl = shapesetter_plugin_conformance::cube_stl(20.0);
    let objects: Vec<Value> = objects
        .iter()
        .map(|(name, plate, position)| {
            let mut o = json!({"id": name, "name": name, "mesh": "cube", "slot": 1, "rotationZ": 0});
            if let Some(p) = plate {
                o["plate"] = json!(p);
            }
            if let Some(at) = position {
                o["position"] = json!(at);
            }
            o
        })
        .collect();
    json!({"protocol": 1, "id": 1, "method": "export", "params": {
        "format": "bambu-3mf",
        "files": {"cube": {"base64": shapesetter_protocol::files::base64_encode(&stl)}},
        "job": {
            "schema": 1, "title": "Plates", "presets": {"process": "0.20mm Standard @BBL P2S"},
            "machine": {"plugin": "bambu", "id": "Bambu Lab P2S 0.4 nozzle",
                "slots": [{"material": "Bambu PLA Basic @BBL P2S", "colour": "#FF6A13"}]},
            "objects": objects,
            "changes": [
                {"setting": "infill.density", "scope": {"kind": "object", "object": objects.last().map_or("", |o| o["id"].as_str().unwrap())}, "value": 40, "by": "user"}
            ]
        }
    }})
}

fn answer(objects: Objects) -> Value {
    serde_json::to_value(handle(&mut Bambu::default(), &request(objects).to_string())).unwrap()
}

/// The project's files by name, for a job that exports.
fn export(objects: Objects) -> BTreeMap<String, String> {
    let r = answer(objects);
    let b64 = r["result"]["file"]["base64"].as_str().unwrap_or_else(|| panic!("{r:.400}"));
    let bytes = shapesetter_protocol::files::base64_decode(b64).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut text = String::new();
            f.read_to_string(&mut text).unwrap();
            (f.name().unwrap().to_string(), text)
        })
        .collect()
}

/// Each `<plate>` in model_settings.config: its metadata lines, and the object ids it holds.
fn plates(files: &BTreeMap<String, String>) -> Vec<(Vec<String>, Vec<String>)> {
    let ms = &files["Metadata/model_settings.config"];
    ms.split("<plate>")
        .skip(1)
        .map(|p| {
            let p = p.split("</plate>").next().unwrap();
            let (head, instances) = p.split_once("<model_instance>").unwrap_or((p, ""));
            let meta = head.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            let ids = instances
                .split("key=\"object_id\" value=\"")
                .skip(1)
                .map(|s| s.split('"').next().unwrap().to_string())
                .collect();
            (meta, ids)
        })
        .collect()
}

/// Each build item's X/Y translation, in the job's object order.
fn translations(files: &BTreeMap<String, String>) -> Vec<[f64; 2]> {
    files["3D/3dmodel.model"]
        .split("<item ")
        .skip(1)
        .map(|item| {
            let t = item.split("transform=\"").nth(1).unwrap().split('"').next().unwrap();
            let v: Vec<f64> = t.split(' ').map(|n| n.parse().unwrap()).collect();
            [v[9], v[10]]
        })
        .collect()
}

/// The object ids model_settings.config gives, in order.
fn object_ids(files: &BTreeMap<String, String>) -> Vec<String> {
    files["Metadata/model_settings.config"]
        .split("<object id=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap().to_string())
        .collect()
}

fn settings(files: &BTreeMap<String, String>) -> Value {
    serde_json::from_str(&files["Metadata/project_settings.config"]).unwrap()
}

fn bed(files: &BTreeMap<String, String>) -> (f64, f64) {
    let pts: Vec<(f64, f64)> = settings(files)["printable_area"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let (x, y) = p.as_str().unwrap().split_once('x').unwrap();
            (x.parse().unwrap(), y.parse().unwrap())
        })
        .collect();
    let w = pts.iter().map(|p| p.0).fold(f64::MIN, f64::max) - pts.iter().map(|p| p.0).fold(f64::MAX, f64::min);
    let d = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max) - pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    (w, d)
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

#[test]
fn the_manifest_says_it_writes_several_plates() {
    for plugin in [Bambu::default(), Bambu::web()] {
        assert_eq!(serde_json::to_value(plugin.manifest()).unwrap()["multiPlate"], json!(true));
    }
}

#[test]
fn a_two_plate_job_writes_both_plates_each_object_on_its_own() {
    let one = export(&[("a", None, None), ("b", Some(1), None), ("c", Some(2), None)]);
    let ids = object_ids(&one);
    assert_eq!(ids.len(), 3);
    let plates = plates(&one);
    assert_eq!(plates.len(), 2, "{plates:?}");
    assert_eq!(plates[0].1, [ids[0].clone(), ids[1].clone()], "a (no plate) and b on plate 1");
    assert_eq!(plates[1].1, [ids[2].clone()], "c on plate 2");
    // The plates' settings are the same but for their number.
    assert!(plates[0].0.contains(&r#"<metadata key="plater_id" value="1"/>"#.to_string()), "{:?}", plates[0].0);
    assert!(plates[1].0.contains(&r#"<metadata key="plater_id" value="2"/>"#.to_string()), "{:?}", plates[1].0);
    let without_id = |m: &[String]| m.iter().filter(|l| !l.contains("plater_id")).cloned().collect::<Vec<_>>();
    assert_eq!(without_id(&plates[0].0), without_id(&plates[1].0));

    // Plate 2 sits a fifth of a plate to the right of plate 1 (two plates: one row of two), and its
    // lone object is centred on it, as plate 1's would be.
    let (w, d) = bed(&one);
    let t = translations(&one);
    let centre = [w / 2.0, d / 2.0];
    // A cube centred on 0 is set down with its centre at the translation.
    assert!(close(t[2], [centre[0] + 1.2 * w, centre[1]]), "{t:?}");
    assert!(close([(t[0][0] + t[1][0]) / 2.0, t[0][1]], centre), "plate 1's row is centred: {t:?}");

    // One wipe tower position per plate; the per-object override stays with its object.
    let s = settings(&one);
    assert_eq!(s["wipe_tower_x"], json!(["165", "165"]));
    assert_eq!(s["wipe_tower_y"], json!(["220", "220"]));
    let c_meta = one["Metadata/model_settings.config"].split(&format!("<object id=\"{}\">", ids[2])).nth(1).unwrap();
    assert!(c_meta.split("</object>").next().unwrap().contains("sparse_infill_density"));
}

#[test]
fn positions_are_in_their_plates_coordinates() {
    let files = export(&[("a", Some(1), Some([50.0, 60.0])), ("b", Some(3), Some([50.0, 60.0])), ("c", Some(4), None)]);
    let (w, d) = bed(&files);
    let t = translations(&files);
    // Four plates: two across. Plate 3 is the first of the second row, towards -Y.
    assert!(close(t[0], [50.0, 60.0]), "{t:?}");
    assert!(close(t[1], [50.0, 60.0 - 1.2 * d]), "{t:?}");
    assert!(close(t[2], [w / 2.0 + 1.2 * w, d / 2.0 - 1.2 * d]), "{t:?}");
    let plates = plates(&files);
    assert_eq!(plates.len(), 4);
    assert!(plates[1].1.is_empty(), "plate 2 has no objects and is still written");
    assert_eq!(settings(&files)["wipe_tower_x"].as_array().unwrap().len(), 4);
}

#[test]
fn a_job_that_numbers_no_plates_writes_one_plate_as_before() {
    let none = export(&[("a", None, None), ("b", None, None)]);
    let first = export(&[("a", Some(1), None), ("b", Some(1), None)]);
    let strip = |files: &BTreeMap<String, String>| -> BTreeMap<String, String> {
        // Part uuids are random.
        files
            .iter()
            .map(|(k, v)| {
                let v = v.lines().map(|l| l.split(" uuid=").next().unwrap()).collect::<Vec<_>>().join("\n");
                (k.clone(), v)
            })
            .collect()
    };
    assert_eq!(strip(&none), strip(&first));
    assert_eq!(plates(&none).len(), 1);
    assert_eq!(settings(&none)["wipe_tower_x"], json!(["165"]));
}

#[test]
fn refuses_plate_0_and_more_plates_than_bambu_studio_holds() {
    for plate in [0, 37] {
        let r = answer(&[("a", Some(plate), None)]);
        assert_eq!(r["error"]["code"], "invalidParams", "plate {plate}: {r}");
    }
    assert!(answer(&[("a", Some(36), None)])["result"]["file"].is_object());
}
