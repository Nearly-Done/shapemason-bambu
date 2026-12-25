//! Works out the build's source link (src/source.rs) from `SHAPESTUDIO_BAMBU_TAG` and passes it
//! to the code as `SHAPESTUDIO_BAMBU_SOURCE`, for the manifest, `--version` and the preset index.

include!("src/source.rs");

fn main() {
    println!("cargo:rerun-if-env-changed={TAG_VAR}");
    println!("cargo:rerun-if-changed=src/source.rs");
    let tag = std::env::var(TAG_VAR).ok();
    match source_url(tag.as_deref()) {
        Ok(url) => println!("cargo:rustc-env=SHAPESTUDIO_BAMBU_SOURCE={url}"),
        Err(e) => panic!("{e}"),
    }
}
