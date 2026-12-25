//! The AGPL source offer (NOTICE.md, "Source"): every build names the public repository at the
//! tag it was built from, in its manifest, its `--version` and its preset index. `make` passes
//! the tag in `SHAPESTUDIO_BAMBU_TAG`; an untagged build names the repository itself.
//! `web/test/worker.test.mjs` checks the same links in the web build.

use serde_json::{Value, json};
use shapestudio_bambu::plugin::Bambu;
use shapestudio_bambu::source::{REPOSITORY, source_url};
use shapestudio_bambu::{SOURCE, packs};
use shapestudio_protocol::serve::handle;

/// The link this test build should carry, from the same variable the library was built with.
fn expected() -> String {
    source_url(option_env!("SHAPESTUDIO_BAMBU_TAG")).unwrap()
}

#[test]
fn a_tagged_build_links_the_public_repo_at_its_tag() {
    assert_eq!(source_url(Some("v0.2.0")).unwrap(), "https://github.com/Nearly-Done/shape-studio-bambu/tree/v0.2.0");
    assert_eq!(source_url(Some("v1.0.0-rc.1+web")).unwrap(), format!("{REPOSITORY}/tree/v1.0.0-rc.1+web"));
}

#[test]
fn an_untagged_build_links_the_repo_itself() {
    assert_eq!(source_url(None).unwrap(), REPOSITORY);
    assert_eq!(source_url(Some("")).unwrap(), REPOSITORY);
    assert_eq!(source_url(Some("  ")).unwrap(), REPOSITORY);
}

#[test]
fn a_tag_unsafe_in_a_url_is_refused() {
    for tag in ["v1/../main", "v1 beta", "v1?x=1", "..", ".hidden", "v1#a"] {
        assert!(source_url(Some(tag)).is_err(), "{tag:?} should be refused");
    }
}

#[test]
fn the_build_carries_the_link_for_its_tag() {
    assert_eq!(SOURCE, expected());
    assert!(SOURCE.starts_with("https://github.com/Nearly-Done/shape-studio-bambu"));
}

#[test]
fn the_manifest_names_the_source() {
    let req = json!({"protocol": 1, "id": 1, "method": "manifest", "params": {}});
    let res: Value = serde_json::to_value(handle(&mut Bambu::default(), &req.to_string())).unwrap();
    assert_eq!(res["result"]["source"], expected());
    assert_eq!(res["result"]["licence"], "AGPL-3.0-only");
}

#[test]
fn version_names_the_source() {
    let out =
        std::process::Command::new(env!("CARGO_BIN_EXE_shapestudio-plugin-bambu")).arg("--version").output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.trim_end().ends_with(&format!("source: {}", expected())), "{text}");
}

#[test]
fn the_preset_index_names_the_source() {
    assert_eq!(packs::SOURCE, expected());
    let dir = std::env::temp_dir().join(format!("bambu-source-{}", std::process::id()));
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_shapestudio-bambu-packs"))
        .arg(&dir)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    let index: Value = serde_json::from_slice(&std::fs::read(dir.join("index.json")).unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(index["source"], expected());
    assert_eq!(index["licence"], "AGPL-3.0-only");
}

#[test]
fn a_pack_names_the_repo_without_a_tag_so_its_url_keeps_its_content() {
    let lib = shapestudio_bambu::profiles::Library::bundled();
    let built = packs::build(lib);
    assert!(!built.is_empty());
    for pack in built {
        assert_eq!(pack.source, REPOSITORY, "{}", pack.family);
    }
}
