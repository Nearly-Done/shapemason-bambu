//! Preset packs and the plugin's web mode, run natively: a family's pack holds everything its
//! printers' presets read, and the web mode asks for it, refuses without it and answers as the
//! native plugin with it (spec/web.md). `tests/web.rs` checks the same through the real wasm.

use serde_json::{Value, json};
use shapesetter_bambu::packs::{self, Pack};
use shapesetter_bambu::plugin::Bambu;
use shapesetter_bambu::profiles::Library;
use shapesetter_protocol::serve::handle;

const P2S: &str = "Bambu Lab P2S 0.4 nozzle";

fn ask(plugin: &mut Bambu, method: &str, params: Value) -> String {
    let req = json!({"protocol": 1, "id": 1, "method": method, "params": params});
    serde_json::to_string(&handle(plugin, &req.to_string())).unwrap()
}

#[test]
fn one_pack_per_family_with_every_machine() {
    let lib = Library::bundled();
    let families = lib.families();
    assert_eq!(families.len(), 16);
    assert_eq!(families.values().map(Vec::len).sum::<usize>(), lib.machine_names().len());
    assert_eq!(families["Bambu Lab P2S"].len(), 4);
}

#[test]
fn web_mode_asks_for_the_pack_then_answers_as_native() {
    let lib = Library::bundled();
    let p2s = Pack::read(&packs::build_family(lib, "Bambu Lab P2S").expect("a P2S pack").to_json()).unwrap();
    assert!(p2s.process.iter().any(|d| d["name"] == "fdm_process_common"), "parents come along");

    let mut web = Bambu::web();
    let mut native = Bambu::default();
    let presets = json!({"protocol": 1, "id": 1, "method": "presets", "params": {"machine": P2S}}).to_string();
    assert_eq!(web.pack_needed(&presets), Some(packs::file_name("Bambu Lab P2S")));
    assert_eq!(native.pack_needed(&presets), None, "native needs no packs");
    for other in [
        json!({"protocol": 1, "id": 1, "method": "machines", "params": {}}).to_string(),
        json!({"protocol": 1, "id": 1, "method": "settingMap", "params": {"machine": P2S}}).to_string(),
        json!({"protocol": 1, "id": 1, "method": "presets", "params": {"machine": "Nope"}}).to_string(),
        "not json".to_string(),
    ] {
        assert_eq!(web.pack_needed(&other), None, "{other}");
    }
    assert!(ask(&mut web, "presets", json!({"machine": P2S})).contains(r#""code":"internal""#));
    assert_eq!(ask(&mut web, "machines", json!({})), ask(&mut native, "machines", json!({})));

    assert_eq!(web.add_pack(&p2s.to_json()).unwrap(), "Bambu Lab P2S");
    assert_eq!(web.pack_needed(&presets), None);
    for machine in &p2s.machines {
        assert_eq!(
            ask(&mut web, "presets", json!({"machine": machine})),
            ask(&mut native, "presets", json!({"machine": machine})),
            "{machine}"
        );
    }
    let slots = json!([
        {"material": "Bambu PLA Basic @BBL P2S", "colour": "#FFFFFF"},
        {"material": "Generic PETG @BBL P2S", "colour": "#000000"}
    ]);
    assert_eq!(
        ask(&mut web, "purge", json!({"machine": P2S, "slots": slots})),
        ask(&mut native, "purge", json!({"machine": P2S, "slots": slots}))
    );
    // Another family still needs its own pack.
    let x1c =
        json!({"protocol": 1, "id": 1, "method": "presets", "params": {"machine": "Bambu Lab X1 Carbon 0.4 nozzle"}});
    assert!(web.pack_needed(&x1c.to_string()).is_some());
}
