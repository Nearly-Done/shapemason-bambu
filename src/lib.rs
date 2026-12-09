//! Shape Setter's Bambu Lab plugin: Bambu Studio's presets flattened as Bambu loads them, its
//! automatic purge volumes, and Bambu Studio project 3MFs written from a Shape Setter job.
//!
//! Copyright (C) 2026 Nearly Done. Licensed under the GNU Affero General Public License v3.0
//! only. It carries Bambu Studio's presets and data and a port of its purge calculation, which are
//! Copyright (C) Bambu Lab and AGPL-3.0 licensed; see NOTICE.md.

pub mod dictionary;
#[cfg(not(target_arch = "wasm32"))]
pub mod discovery;
pub mod mapping;
pub mod packs;
pub mod platform;
pub mod plugin;
pub mod profiles;
pub mod project;
pub mod purge;
pub mod stl;
pub mod threemf;
pub mod zipwrite;
