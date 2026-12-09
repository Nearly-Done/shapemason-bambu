//! The Bambu Studio version a host passes with `export` (read from the installed app, as the
//! manifest's `slicers` says): a Bambu Studio version is written into the project, anything else
//! is ignored with a warning (spec/slicer.md).

use std::io::Read;

use serde_json::{Value, json};
use shapesetter_bambu::plugin::Bambu;
use shapesetter_bambu::profiles::BUNDLED_VERSION;
use shapesetter_protocol::serve::handle;

/// Export a cube for `slicer_version`; gives the warnings and the version the project names.
fn export(slicer_version: Option<&str>) -> (Vec<String>, String) {
    let stl = shapesetter_plugin_conformance::cube_stl(20.0);
    let mut params = json!({
        "format": "bambu-3mf",
        "files": {"cube": {"base64": shapesetter_protocol::files::base64_encode(&stl)}},
        "job": {
            "schema": 1, "title": "Cube", "presets": {"process": "0.20mm Standard @BBL P2S"},
            "machine": {"plugin": "bambu", "id": "Bambu Lab P2S 0.4 nozzle",
                "slots": [{"material": "Bambu PLA Basic @BBL P2S", "colour": "#FF6A13"}]},
            "objects": [{"id": "cube", "name": "Cube", "mesh": "cube", "slot": 1, "rotationZ": 0}],
            "changes": []
        }
    });
    if let Some(v) = slicer_version {
        params["slicerVersion"] = json!(v);
    }
    let req = json!({"protocol": 1, "id": 1, "method": "export", "params": params});
    let r: Value = serde_json::to_value(handle(&mut Bambu::default(), &req.to_string())).unwrap();
    let result = &r["result"];
    let warnings = serde_json::from_value(result["warnings"].clone()).unwrap_or_default();
    let bytes = shapesetter_protocol::files::base64_decode(result["file"]["base64"].as_str().expect("a file")).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut model = String::new();
    zip.by_name("3D/3dmodel.model").unwrap().read_to_string(&mut model).unwrap();
    let start = model.find("BambuStudio-").expect("the application metadata") + "BambuStudio-".len();
    let version = model[start..].split('<').next().unwrap().to_string();
    (warnings, version)
}

#[test]
fn writes_the_bambu_studio_version_it_is_given() {
    let (warnings, version) = export(None);
    assert_eq!((warnings.len(), version.as_str()), (0, BUNDLED_VERSION));
    let (warnings, version) = export(Some(BUNDLED_VERSION));
    assert_eq!((warnings.len(), version.as_str()), (0, BUNDLED_VERSION));

    let (warnings, version) = export(Some("02.03.00.70"));
    assert_eq!(version, "02.03.00.70");
    assert!(warnings.iter().any(|w| w.contains("02.03.00.70")), "{warnings:?}");
}

#[test]
fn ignores_a_version_that_is_not_bambu_studios() {
    for bad in ["2.3.0", "1.2.3.4", "02.09.02", "0<1.2.3"] {
        let (warnings, version) = export(Some(bad));
        assert_eq!(version, BUNDLED_VERSION, "{bad}");
        assert_eq!(warnings.len(), 1, "{bad}: {warnings:?}");
        assert!(warnings[0].contains("isn't a Bambu Studio version"), "{warnings:?}");
    }
}
