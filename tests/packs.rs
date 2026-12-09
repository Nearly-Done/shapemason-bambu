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

/// The protocol's `presetPack` and `addPresetPack` over the same `pack_needed` and `add_pack`: the
/// pack named by id and path, a host-added pack used, and packs it didn't ask for refused.
#[test]
fn host_supplies_packs_through_the_protocol() {
    let lib = Library::bundled();
    let p2s = packs::build_family(lib, "Bambu Lab P2S").unwrap().to_json();
    let x1c = packs::build_family(lib, "Bambu Lab X1 Carbon").unwrap().to_json();
    let inline = |bytes: &[u8]| json!({"base64": shapesetter_protocol::files::base64_encode(bytes)});
    let id = packs::pack_id("Bambu Lab P2S");

    let mut web = Bambu::web();
    let needed: Value = serde_json::from_str(&ask(&mut web, "presetPack", json!({"machine": P2S}))).unwrap();
    assert_eq!(
        needed["result"]["needed"],
        json!({"id": id, "path": packs::published_path("Bambu Lab P2S")}),
        "{needed}"
    );
    assert!(ask(&mut web, "presetPack", json!({"machine": "Nope"})).contains(r#""code":"invalidParams""#));

    // Refused: an id it didn't name, another family's pack under this id, and bytes that aren't a pack.
    for (pack_id, file) in [
        ("02.01.00.00/bambu-lab-p2s".to_string(), inline(&p2s)),
        (id.clone(), inline(&x1c)),
        (id.clone(), inline(b"not a pack")),
    ] {
        let r = ask(&mut web, "addPresetPack", json!({"id": pack_id, "file": file}));
        assert!(r.contains(r#""code":"invalidParams""#), "{pack_id}: {r:.200}");
    }
    let presets = json!({"protocol": 1, "id": 1, "method": "presets", "params": {"machine": P2S}}).to_string();
    assert!(web.pack_needed(&presets).is_some(), "nothing was added yet");

    assert_eq!(ask(&mut web, "addPresetPack", json!({"id": id, "file": inline(&p2s)})), r#"{"id":1,"result":{}}"#);
    assert_eq!(ask(&mut web, "presetPack", json!({"machine": P2S})), r#"{"id":1,"result":{}}"#);
    assert_eq!(web.pack_needed(&presets), None, "a host-added pack is never fetched");
    assert_eq!(
        ask(&mut web, "presets", json!({"machine": P2S})),
        ask(&mut Bambu::default(), "presets", json!({"machine": P2S}))
    );

    // Natively every preset is built in: no pack is needed, and none is taken.
    let mut native = Bambu::default();
    assert_eq!(ask(&mut native, "presetPack", json!({"machine": P2S})), r#"{"id":1,"result":{}}"#);
    let r = ask(&mut native, "addPresetPack", json!({"id": id, "file": inline(&p2s)}));
    assert!(r.contains(r#""code":"invalidParams""#), "{r}");
}
