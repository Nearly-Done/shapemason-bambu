//! The plugin passes the protocol's conformance checks.

#[test]
fn bambu_plugin_conforms() {
    let program = std::path::PathBuf::from(env!("CARGO_BIN_EXE_shapesetter-plugin-bambu"));
    let scratch = shapesetter_plugin_conformance::scratch_dir("bambu");
    let report = shapesetter_plugin_conformance::run(&program, &scratch);
    let _ = std::fs::remove_dir_all(&scratch);
    for c in &report.checks {
        println!("{} {} {}", if c.passed { "ok" } else { "FAIL" }, c.name, c.detail);
    }
    assert!(report.passed(), "{:#?}", report.checks);
}
