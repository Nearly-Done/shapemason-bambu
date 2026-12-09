//! The research projects (C1 to C3d), rebuilt from their recipes, match the files Bambu Studio
//! 2.09.02.62 opened with every setting applied (tests/fixtures/expected, written by
//! tools/make_scratch_3mf.py and checked by hand in Bambu Studio).

use std::collections::BTreeMap;
use std::io::Read;
use std::path::PathBuf;

use serde_json::{Map, Value};
use shapesetter_bambu::dictionary::Dictionary;
use shapesetter_bambu::profiles::Library;
use shapesetter_bambu::project::{Presets, Purge, Recipe, build_settings};
use shapesetter_bambu::purge::FlushData;
use shapesetter_bambu::threemf::{self, Mesh, ModelObject};

const FIXTURES: &[&str] = &["C1", "C1b", "C2", "C3", "C3a", "C3b", "C3c", "C3d"];
/// Written before the research tool computed purge volumes: a flat 280.
const FLAT_PURGE: &[&str] = &["C1", "C2"];

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn recipe(name: &str) -> (Recipe, Value) {
    let text = std::fs::read_to_string(dir().join(format!("recipes/{name}.json"))).unwrap();
    (serde_json::from_str(&text).unwrap(), serde_json::from_str(&text).unwrap())
}

/// The research tool's stand-in shapes, centred on the origin (`mesh` in make_scratch_3mf.py).
fn shape(o: &Value) -> Mesh {
    let f = |v: &Value| v.as_f64().unwrap();
    match o["shape"].as_str().unwrap() {
        "box" => {
            let s: Vec<f64> = o["size"].as_array().unwrap().iter().map(f).collect();
            let (x, y, z) = (s[0] / 2.0, s[1] / 2.0, s[2] / 2.0);
            Mesh {
                vertices: vec![
                    [-x, -y, -z],
                    [x, -y, -z],
                    [x, y, -z],
                    [-x, y, -z],
                    [-x, -y, z],
                    [x, -y, z],
                    [x, y, z],
                    [-x, y, z],
                ],
                triangles: vec![
                    [0, 2, 1],
                    [0, 3, 2],
                    [4, 5, 6],
                    [4, 6, 7],
                    [0, 1, 5],
                    [0, 5, 4],
                    [1, 2, 6],
                    [1, 6, 5],
                    [2, 3, 7],
                    [2, 7, 6],
                    [3, 0, 4],
                    [3, 4, 7],
                ],
            }
        }
        "cylinder" => {
            let (r, h) = (f(&o["d"]) / 2.0, f(&o["h"]));
            let seg = o.get("segments").and_then(Value::as_u64).unwrap_or(64) as u32;
            let mut v = vec![[0.0, 0.0, -h / 2.0], [0.0, 0.0, h / 2.0]];
            for i in 0..seg {
                let a = 2.0 * std::f64::consts::PI * f64::from(i) / f64::from(seg);
                v.push([r * a.cos(), r * a.sin(), -h / 2.0]);
                v.push([r * a.cos(), r * a.sin(), h / 2.0]);
            }
            let mut t = vec![];
            for i in 0..seg {
                let (b0, t0) = (2 + 2 * i, 3 + 2 * i);
                let (b1, t1) = (2 + 2 * ((i + 1) % seg), 3 + 2 * ((i + 1) % seg));
                t.extend([[0, b1, b0], [1, t0, t1], [b0, b1, t1], [b0, t1, t0]]);
            }
            Mesh { vertices: v, triangles: t }
        }
        s => panic!("shape {s}"),
    }
}

fn objects(raw: &Value) -> Vec<ModelObject> {
    raw["objects"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|o| ModelObject {
                    name: o["name"].as_str().unwrap().into(),
                    mesh: shape(o),
                    filament: o.get("filament").and_then(Value::as_u64).unwrap_or(1) as u32,
                    overrides: o
                        .get("overrides")
                        .and_then(Value::as_object)
                        .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())).collect())
                        .unwrap_or_default(),
                    ..ModelObject::default()
                })
                .collect()
        })
        .unwrap_or_default()
}

fn settings(name: &str) -> Map<String, Value> {
    let (r, _) = recipe(name);
    let presets = Presets::load(Library::bundled(), &r).unwrap();
    let flush = FlushData::bundled();
    let purge = if FLAT_PURGE.contains(&name) { Purge::Flat } else { Purge::Auto(&flush) };
    build_settings(&presets, Dictionary::bundled(), &r, purge, "02.09.02.62").unwrap()
}

fn expected(name: &str, file: &str) -> String {
    std::fs::read_to_string(dir().join(format!("expected/{name}/{file}"))).unwrap()
}

#[test]
fn project_settings_match_what_bambu_accepted() {
    let mut failures = vec![];
    for name in FIXTURES {
        let ours = settings(name);
        let theirs: Map<String, Value> =
            serde_json::from_str(&expected(name, "Metadata/project_settings.config")).unwrap();
        let keys: std::collections::BTreeSet<&String> = ours.keys().chain(theirs.keys()).collect();
        for k in keys {
            if ours.get(k) != theirs.get(k) {
                failures.push(format!("{name} {k}: ours {:?}, expected {:?}", ours.get(k), theirs.get(k)));
            }
        }
    }
    assert!(failures.is_empty(), "{} differences:\n{}", failures.len(), failures.join("\n"));
}

fn unzip(bytes: &[u8]) -> BTreeMap<String, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            (f.name().unwrap().to_string(), s)
        })
        .collect()
}

/// Dates and part uuids change on every write.
fn stable(text: &str) -> String {
    text.lines()
        .filter(|l| !l.contains("CreationDate") && !l.contains("ModificationDate"))
        .map(|l| match l.find("uuid=\"") {
            Some(i) => format!("{}uuid=\"…\">", &l[..i]),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn geometry_and_objects_match_what_bambu_accepted() {
    for name in FIXTURES {
        let (r, raw) = recipe(name);
        let s = settings(name);
        let objs = objects(&raw);
        let bytes = threemf::write(&threemf::ProjectFile {
            title: &r.title,
            plate_name: &r.plate_name,
            version: "02.09.02.62",
            settings: &s,
            objects: &objs,
            date: "2026-12-08",
        })
        .unwrap();
        let files = unzip(&bytes);
        for f in
            ["3D/3dmodel.model", "Metadata/model_settings.config", "Metadata/slice_info.config", "[Content_Types].xml"]
        {
            assert_eq!(stable(&files[f]), stable(&expected(name, f)), "{name} {f}");
        }
        let names: Vec<&String> = files.keys().collect();
        assert!(names.contains(&&"_rels/.rels".to_string()), "{name}: {names:?}");
    }
}
