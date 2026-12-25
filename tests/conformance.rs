//! The plugin passes the protocol's conformance checks, the way a native host speaks to it (files
//! as paths) and the way a web host does (files inline), and declares Bambu Studio as its slicer.

use shapestudio_bambu::packs;
use shapestudio_bambu::plugin::{Bambu, EXPORT_FORMAT};
use shapestudio_bambu::profiles::Library;
use shapestudio_plugin_conformance::{FileMode, Options, Report};
use shapestudio_protocol::serve::Plugin;

fn program() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_shapestudio-plugin-bambu"))
}

fn assert_passes(report: &Report) {
    for c in &report.checks {
        println!("{} {} {}", if c.passed { "ok" } else { "FAIL" }, c.name, c.detail);
    }
    assert!(report.passed(), "{:#?}", report.checks);
    // The manifest sets `multiPlate`, so the plate checks run (spec/plates.md).
    let names = names(report);
    for check in ["export bambu-3mf on two plates", "export bambu-3mf refuses plate 0"] {
        assert!(names.contains(&check), "{check} wasn't checked: {names:?}");
    }
}

fn names(report: &Report) -> Vec<&str> {
    report.checks.iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn bambu_plugin_conforms() {
    let scratch = shapestudio_plugin_conformance::scratch_dir("bambu");
    let report = shapestudio_plugin_conformance::run(&program(), &scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    assert_passes(&report);
    assert!(!names(&report).contains(&"presetPack"), "the native build needs no packs");
}

#[test]
fn bambu_plugin_conforms_with_files_inline() {
    let scratch = shapestudio_plugin_conformance::scratch_dir("bambu-inline");
    let options = Options::default().with_files(FileMode::Inline);
    let report = shapestudio_plugin_conformance::run_program(&program(), &scratch, &options);
    let _ = std::fs::remove_dir_all(&scratch);
    assert_passes(&report);
}

/// The web build's plugin, natively and in process, with every pack supplied by the host through
/// `presetPack` and `addPresetPack`, as Shape Studio supplies them from its own deploy.
#[test]
fn web_plugin_conforms_with_packs_from_the_host() {
    let scratch = shapestudio_plugin_conformance::scratch_dir("bambu-web-packs");
    let options = Options::default().with_files(FileMode::Inline).with_packs(|r| {
        let lib = Library::bundled();
        let family = lib.families().into_keys().find(|f| packs::published_path(f) == r.path)?;
        Some(packs::build_family(lib, &family)?.to_json())
    });
    let report = shapestudio_plugin_conformance::run_in_memory_with(Bambu::web(), &scratch, &options);
    let _ = std::fs::remove_dir_all(&scratch);
    assert_passes(&report);
    let names = names(&report);
    for check in ["presetPack", "addPresetPack", "presetPack after addPresetPack", "refuses an unrequested pack"] {
        assert!(names.contains(&check), "{check} wasn't checked: {names:?}");
    }
}

#[test]
fn manifest_declares_bambu_studio() {
    for (build, plugin) in [("native", Bambu::default()), ("web", Bambu::web())] {
        let m = serde_json::to_value(plugin.manifest()).unwrap();
        assert_eq!(
            m["slicers"],
            serde_json::json!([{
                "name": "Bambu Studio",
                "formats": [EXPORT_FORMAT],
                "macos": {
                    "bundleIds": ["com.bambulab.bambu-studio"],
                    "appNames": ["BambuStudio.app"],
                    "versionKey": "CFBundleShortVersionString"
                }
            }]),
            "{build}"
        );
    }
    let native = serde_json::to_value(Bambu::default().manifest()).unwrap();
    assert!(native.get("presetPacks").is_none(), "the native build carries every preset");
    let web = serde_json::to_value(Bambu::web().manifest()).unwrap();
    assert_eq!(web["presetPacks"], serde_json::json!({"fetches": true}));
}
