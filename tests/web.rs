//! The web build, run as a browser runs it: the wasm module in a worker (Node's, shimmed to a
//! browser worker by `web/test/node-worker.mjs`) fetching its preset packs from a local HTTP
//! server, reached over messages through `web/test/relay.mjs`, which passes each line through.
//! Needs `make web` and Node, so the tests are ignored by a plain `cargo test`; `make web/test`
//! (part of `make check`) runs them.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use shapesetter_plugin_conformance::{FileMode, Options};

fn relay() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web/test/relay.mjs")
}

/// A plugin program spoken to line by line.
struct Program {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Program {
    fn start(program: &std::path::Path) -> Program {
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("{}: {e}", program.display()));
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Program { child, stdin, stdout }
    }

    fn ask(&mut self, request: &Value) -> String {
        writeln!(self.stdin, "{request}").unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        assert!(!line.is_empty(), "the program ended");
        line.trim_end().to_string()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn web_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/web")
}

fn conforms(tag: &str, options: &Options) -> Vec<String> {
    let scratch = shapesetter_plugin_conformance::scratch_dir(tag);
    let report = shapesetter_plugin_conformance::run_program(&relay(), &scratch, options);
    let _ = std::fs::remove_dir_all(&scratch);
    for c in &report.checks {
        println!("{} {} {}", if c.passed { "ok" } else { "FAIL" }, c.name, c.detail);
    }
    assert!(report.passed(), "{:#?}", report.checks);
    for check in ["export bambu-3mf on two plates", "export bambu-3mf refuses plate 0"] {
        assert!(report.checks.iter().any(|c| c.name == check), "{check} wasn't checked");
    }
    report.checks.iter().map(|c| format!("{}: {}", c.name, c.detail)).collect()
}

/// The checks as a web host runs them: every file inline, and the worker fetching its own packs.
#[test]
#[ignore = "needs `make web` and Node; run by `make web/test`"]
fn web_build_conforms_over_messages() {
    let checks = conforms("bambu-web", &Options::default().with_files(FileMode::Inline));
    let has = |prefix: &str| checks.iter().any(|c| c.starts_with(prefix));
    assert!(has("refuses discover"), "the web build must leave discovery out: {checks:?}");
    assert!(has("addPresetPack: left to the plugin to fetch"), "{checks:?}");
}

/// The same with every pack supplied by the host from the published files (`presetPack`,
/// `addPresetPack`), as Shape Studio supplies them from its own deploy: a host-added pack is used.
#[test]
#[ignore = "needs `make web` and Node; run by `make web/test`"]
fn web_build_conforms_with_packs_from_the_host() {
    let options = Options::default().with_files(FileMode::Inline).with_pack_dir(web_dir());
    let checks = conforms("bambu-web-packs", &options);
    let has = |prefix: &str| checks.iter().any(|c| c.starts_with(prefix));
    assert!(has("addPresetPack: ") && !has("addPresetPack: left"), "{checks:?}");
    assert!(has("presetPack after addPresetPack"), "{checks:?}");
}

/// Every printer's presets, setting map and default purge, and an export, answered by the web
/// build exactly as by the native plugin.
#[test]
#[ignore = "needs `make web` and Node; run by `make web/test`"]
fn web_build_answers_as_native() {
    let mut native = Program::start(std::path::Path::new(env!("CARGO_BIN_EXE_shapesetter-plugin-bambu")));
    let mut web = Program::start(&relay());
    let mut id = 0;
    let mut both = |method: &str, params: Value| -> String {
        id += 1;
        let req = json!({"protocol": 1, "id": id, "method": method, "params": params});
        let (n, w) = (native.ask(&req), web.ask(&req));
        assert_eq!(n, w, "{method} {params}");
        n
    };

    let machines: Value = serde_json::from_str(&both("machines", json!({}))).unwrap();
    let machines = machines["result"]["machines"].as_array().unwrap().clone();
    assert!(machines.len() >= 64);
    for m in &machines {
        let machine = m["id"].as_str().unwrap();
        both("presets", json!({"machine": machine}));
        both("settingMap", json!({"machine": machine}));
        let slots: Vec<Value> = m["defaultMaterials"]
            .as_array()
            .unwrap()
            .iter()
            .take(2)
            .zip(["#FF6A13", "#2850E0"])
            .map(|(mat, colour)| json!({"material": mat, "colour": colour}))
            .collect();
        if !slots.is_empty() {
            both("purge", json!({"machine": machine, "slots": slots}));
        }
    }

    // An export: the project files match but for part uuids, which are random.
    let stl = shapesetter_plugin_conformance::cube_stl(20.0);
    let job = json!({
        "schema": 1, "title": "Web", "presets": {"process": "0.20mm Standard @BBL P2S"},
        "machine": {"plugin": "bambu", "id": "Bambu Lab P2S 0.4 nozzle", "slots": [
            {"material": "Bambu PLA Basic @BBL P2S", "colour": "#FF6A13"},
            {"material": "Generic PETG @BBL P2S", "colour": "#2850E0"}]},
        "objects": [{"id": "cube", "name": "Cube", "mesh": "cube", "slot": 2, "rotationZ": 0}],
        "changes": [
            {"setting": "infill.density", "scope": {"kind": "global"}, "value": 25, "by": "user"},
            {"setting": "infill.density", "scope": {"kind": "object", "object": "cube"}, "value": 40, "by": "user"}]
    });
    let params = json!({
        "job": job, "format": "bambu-3mf",
        "files": {"cube": {"base64": shapesetter_protocol::files::base64_encode(&stl)}},
    });
    id += 1;
    let req = json!({"protocol": 1, "id": id, "method": "export", "params": params});
    let unzip = |line: String| -> Vec<(String, String)> {
        let r: Value = serde_json::from_str(&line).unwrap();
        let b64 = r["result"]["file"]["base64"].as_str().unwrap_or_else(|| panic!("{line:.300}"));
        let bytes = shapesetter_protocol::files::base64_decode(b64).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        (0..z.len())
            .map(|i| {
                let mut f = z.by_index(i).unwrap();
                let mut text = String::new();
                f.read_to_string(&mut text).unwrap();
                let text = text
                    .lines()
                    .map(|l| match l.find("uuid=\"") {
                        Some(i) => format!("{}uuid=\"…\">", &l[..i]),
                        None => l.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                (f.name().unwrap().to_string(), text)
            })
            .collect()
    };
    assert_eq!(unzip(native.ask(&req)), unzip(web.ask(&req)));
}
