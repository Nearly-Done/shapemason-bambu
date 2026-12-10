//! A printer's status report as the protocol's reading, against a P2S report captured on the local
//! network (serial numbers, spool tags and addresses removed), and the nozzle variant and plate in
//! `export` and `presets`.

use std::collections::BTreeMap;

use serde_json::Value;
use shapesetter_bambu::plugin::{Bambu, EXPORT_FORMAT};
use shapesetter_protocol::serve::Plugin;
use shapesetter_protocol::*;

fn report() -> Value {
    serde_json::from_str(include_str!("fixtures/printer/p2s-status.json")).unwrap()
}

fn p2s() -> PrinterTarget {
    PrinterTarget { id: "SERIAL".into(), address: "192.0.2.1".into(), model: Some("P2S".into()) }
}

#[test]
fn the_p2s_report_reads_as_its_machine_nozzle_plate_and_trays() {
    let state = Bambu::default().reading(&report(), &p2s());
    assert_eq!(state.machine.as_deref(), Some("Bambu Lab P2S 0.4 nozzle"));
    assert_eq!(state.firmware.as_deref(), Some("01.03.00.00"));

    assert_eq!(state.nozzles.len(), 1);
    let n = &state.nozzles[0];
    assert_eq!((n.position, n.diameter), (1, Some(0.4)));
    assert_eq!((n.variant.as_deref(), n.material.as_deref()), (Some("Standard"), Some("Hardened steel")));

    let plate = state.plate.as_ref().unwrap();
    assert_eq!((plate.id.as_deref(), plate.certainty), (Some("Textured PEI Plate"), Certainty::LastSeen));

    assert_eq!(state.units.len(), 2);
    let ams = &state.units[0];
    assert_eq!((ams.id.as_str(), ams.name.as_str(), ams.kind), ("0", "AMS 2 Pro (1)", UnitKind::Feeder));
    assert_eq!(ams.slots.len(), 4);

    let basic = &ams.slots[0];
    assert!(basic.loaded && basic.tagged);
    assert_eq!(basic.material.as_deref(), Some("Bambu PLA Basic @BBL P2S"));
    assert_eq!(basic.matched, Some(Match::Exact));
    assert_eq!(basic.filament_id.as_deref(), Some("GFA00"));
    assert_eq!(basic.name.as_deref(), Some("PLA Basic"));
    assert_eq!(basic.colours, ["#482960"]);
    assert_eq!(basic.nozzle_temperature, Some([190.0, 230.0]));
    assert_eq!((basic.spool_weight, basic.remaining), (Some(1000.0), None));

    let generic = &ams.slots[1];
    assert_eq!(generic.matched, Some(Match::Exact));
    assert!(generic.material.as_deref().is_some_and(|m| m.starts_with("Generic PLA")), "{generic:?}");
    assert_eq!((generic.tagged, generic.remaining), (false, Some(100.0)));

    assert!(!ams.slots[2].loaded);
    assert_eq!(ams.slots[2].matched, None);
    assert_eq!(ams.slots[3].colours, ["#F98C36"]);

    let external = &state.units[1];
    assert_eq!((external.id.as_str(), external.kind), ("external", UnitKind::External));
    assert!(!external.slots[0].loaded);
}

#[test]
fn without_a_model_the_trays_read_but_match_nothing() {
    let target = PrinterTarget { model: None, ..p2s() };
    let state = Bambu::default().reading(&report(), &target);
    assert_eq!(state.machine, None);
    let slot = &state.units[0].slots[0];
    assert_eq!((slot.material.as_ref(), slot.matched), (None, Some(Match::None)));
    assert_eq!(slot.filament_id.as_deref(), Some("GFA00"));
}

#[test]
fn a_tray_with_an_unknown_id_falls_back_to_the_generic_preset_of_its_type() {
    let mut report = report();
    report["print"]["ams"]["ams"][0]["tray"][0]["tray_info_idx"] = Value::from("GFZ99");
    let slot = &Bambu::default().reading(&report, &p2s()).units[0].slots[0];
    assert_eq!(slot.matched, Some(Match::ByType));
    assert!(slot.material.as_deref().is_some_and(|m| m.starts_with("Generic PLA")), "{slot:?}");
}

#[test]
fn the_native_manifest_offers_printer_state_and_the_web_one_doesnt() {
    let native = Bambu::default().manifest();
    let support = native.printer_state.expect("native reads printers");
    assert_eq!(support.access.len(), 1);
    assert!(support.access[0].secret);
    assert!(Bambu::web().manifest().printer_state.is_none());
}

#[test]
fn reading_without_the_access_code_asks_for_it() {
    let params = PrinterStateParams { printer: p2s(), access: BTreeMap::new(), timeout_ms: Some(200) };
    let r = Bambu::default().printer_state(params).unwrap();
    assert_eq!((r.status, r.state), (ReadStatus::AccessRequired, None));
}

#[test]
fn machines_list_nozzle_materials() {
    let machines = Bambu::default().machines().unwrap().machines;
    assert!(machines.iter().all(|m| m.nozzle_materials.contains(&"Hardened steel".to_string())));
}

fn cube_job(variant: Option<&str>) -> ExportParams {
    let mut b = Bambu::default();
    let machine = "Bambu Lab P2S 0.4 nozzle";
    let presets = b.presets(PresetsParams { machine: machine.into(), plate: None }).unwrap();
    let job = Job {
        schema: JOB_SCHEMA,
        title: "Cube".into(),
        machine: JobMachine {
            plugin: "bambu".into(),
            id: machine.into(),
            nozzle_variant: variant.map(str::to_string),
            slots: vec![Slot { material: presets.materials[0].id.clone(), colour: "#FF0000".into() }],
            ..Default::default()
        },
        presets: JobPresets { process: presets.process[0].id.clone() },
        objects: vec![JobObject { id: "a".into(), name: "A".into(), mesh: "a".into(), slot: 1, ..Default::default() }],
        changes: vec![],
    };
    let stl = shapesetter_plugin_conformance::cube_stl(20.0);
    ExportParams {
        job,
        files: BTreeMap::from([("a".to_string(), FileRef::inline(&stl))]),
        format: EXPORT_FORMAT.into(),
        output: None,
        slicer_version: None,
    }
}

/// `nozzle_volume_type` as the exported project's settings hold it.
fn nozzle_volume_type(r: &ExportResult) -> Value {
    let bytes = r.file.read().unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("Metadata/project_settings.config").unwrap(), &mut text).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["nozzle_volume_type"].clone()
}

#[test]
fn export_writes_the_nozzle_variant_and_refuses_one_the_machine_lacks() {
    let mut b = Bambu::default();
    let standard = b.export(cube_job(None)).unwrap();
    assert_eq!(nozzle_volume_type(&standard), serde_json::json!(["Standard"]));
    let high = b.export(cube_job(Some("High Flow"))).unwrap();
    assert_eq!(nozzle_volume_type(&high), serde_json::json!(["High Flow"]));
    let err = b.export(cube_job(Some("Brass"))).unwrap_err();
    assert_eq!(err.0, ErrorCode::InvalidParams);
}

#[test]
fn presets_fit_the_plate_asked_for_and_refuse_one_the_machine_lacks() {
    let mut b = Bambu::default();
    let machine = "Bambu Lab P2S 0.4 nozzle";
    let ask = |b: &mut Bambu, plate: Option<&str>| {
        b.presets(PresetsParams { machine: machine.into(), plate: plate.map(str::to_string) })
    };
    let textured = ask(&mut b, None).unwrap();
    let supertack = ask(&mut b, Some("Supertack Plate")).unwrap();
    let plate_temps = |p: &PresetsResult| -> Vec<Option<Value>> {
        p.materials.iter().map(|m| m.values.get("material.bedTemperature").cloned()).collect()
    };
    assert!(plate_temps(&textured).iter().all(Option::is_some));
    assert_ne!(plate_temps(&textured), plate_temps(&supertack), "plate temperatures should follow the plate");
    assert_eq!(ask(&mut b, Some("Glass")).unwrap_err().0, ErrorCode::InvalidParams);
}
