//! Shape Studio's Bambu Lab plugin: Bambu Studio's presets flattened as Bambu loads them, its
//! automatic purge volumes, and Bambu Studio project 3MFs written from a Shape Studio job.
//!
//! Copyright (C) 2026 Nearly Done. Licensed under the GNU Affero General Public License v3.0
//! only. It carries Bambu Studio's presets and data and a port of its purge calculation, which are
//! Copyright (C) Bambu Lab and AGPL-3.0 licensed; see NOTICE.md.

#[cfg(not(target_arch = "wasm32"))]
pub mod artwork;
pub mod dictionary;
#[cfg(not(target_arch = "wasm32"))]
pub mod discovery;
pub mod mapping;
#[cfg(not(target_arch = "wasm32"))]
pub mod mqtt;
pub mod packs;
pub mod platform;
pub mod plugin;
pub mod printer;
pub mod profiles;
pub mod project;
pub mod purge;
pub mod slicer;
pub mod source;
pub mod stl;
pub mod threemf;
pub mod zipwrite;

/// This build's source link: the public repository at the tag the build was made from, or the
/// repository itself for an untagged development build (`source::source_url`, set by build.rs).
/// The manifest, `--version` and the preset index all give it.
pub const SOURCE: &str = env!("SHAPESTUDIO_BAMBU_SOURCE");
