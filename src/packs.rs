//! Preset packs: the process and filament presets of one printer family, for the web build.
//!
//! Natively the plugin carries all of Bambu Studio's presets (about 13 MB of JSON). The web build
//! carries only the machine presets and loads the rest one family at a time: when a request names a
//! machine whose family isn't loaded, the worker fetches that family's pack and hands it to the
//! plugin before answering (spec/web.md). A pack holds every process and filament preset a machine
//! of the family can pick, plus every parent and `include` template they read, as Bambu Studio's
//! files have them (whitespace aside), so a preset flattens exactly as it does natively.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::profiles::{BUNDLED_VERSION, Kind, Library};

/// The pack format this build reads and writes.
pub const PACK_FORMAT: u32 = 1;

/// One family's presets.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pack {
    pub format: u32,
    /// The Bambu Studio release the presets come from; a pack only loads into a plugin built
    /// with the same presets.
    pub bambu_studio: String,
    /// The printer family: Bambu's printer model, e.g. `Bambu Lab P2S`.
    pub family: String,
    /// The machine presets (printer and nozzle) the pack serves.
    pub machines: Vec<String>,
    pub licence: String,
    pub source: String,
    pub process: Vec<Map<String, Value>>,
    pub filament: Vec<Map<String, Value>>,
}

/// One entry in a pack folder's `index.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub family: String,
    /// The pack's path under the presets base URL, as [`file_name`] gives it.
    pub file: String,
    pub machines: Vec<String>,
    /// Size of the pack file in bytes.
    pub bytes: u64,
    /// Size gzipped (level 9), what a server sending `Content-Encoding: gzip` transfers.
    pub gzip_bytes: u64,
}

/// A pack folder's `index.json`: every pack, for a host that wants to list or prefetch them. The
/// plugin itself doesn't need it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub format: u32,
    pub bambu_studio: String,
    pub licence: String,
    pub source: String,
    pub packs: Vec<IndexEntry>,
}

/// The licence the presets are under, and where their source is. The index gives this build's
/// source link, at its tag ([`crate::SOURCE`]).
pub const LICENCE: &str = "AGPL-3.0-only";
pub const SOURCE: &str = crate::SOURCE;
/// The source link inside each pack: the repository, without a tag. A pack's path holds only the
/// Bambu Studio version and its URL must never change content, so a pack can't name the plugin
/// tag it was built with; the index next to it does.
pub const PACK_SOURCE: &str = crate::source::REPOSITORY;

/// A family's pack path under the presets base URL: the Bambu Studio version, then the family
/// in lower case with dashes (`02.09.02.62/bambu-lab-p2s.json`). The version is in the path so a
/// pack's URL never serves different content and can be cached for good.
pub fn file_name(family: &str) -> String {
    let mut slug = String::new();
    for c in family.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    format!("{BUNDLED_VERSION}/{}.json", slug.trim_matches('-'))
}

/// A family's pack id for the protocol's `presetPack`: its path under the presets base URL without
/// `.json` (`02.09.02.62/bambu-lab-p2s`). The Bambu Studio version is in it, so new content gets a
/// new id and a host can cache a pack by id for good.
pub fn pack_id(family: &str) -> String {
    file_name(family).trim_end_matches(".json").to_string()
}

/// A family's pack path among the files `make web` publishes (`presets/02.09.02.62/bambu-lab-p2s.json`),
/// the `path` the protocol's `presetPack` names.
pub fn published_path(family: &str) -> String {
    format!("presets/{}", file_name(family))
}

/// Every family's pack, from a library holding all the presets (the native bundle).
pub fn build(lib: &Library) -> Vec<Pack> {
    lib.families().into_iter().map(|(family, machines)| build_one(lib, family, machines)).collect()
}

/// One family's pack, if the library has the family.
pub fn build_family(lib: &Library, family: &str) -> Option<Pack> {
    let machines = lib.families().remove(family)?;
    Some(build_one(lib, family.to_string(), machines))
}

fn build_one(lib: &Library, family: String, machines: Vec<String>) -> Pack {
    // Every pickable preset of the kind for any machine of the family, and what each reads.
    let take = |kind: Kind| -> Vec<Map<String, Value>> {
        let mut names = BTreeSet::new();
        for m in &machines {
            for f in lib.compatible(kind, m) {
                lib.closure(kind, &f.name, &mut names);
            }
        }
        names.iter().filter_map(|n| lib.raw(kind, n).cloned()).collect()
    };
    let (process, filament) = (take(Kind::Process), take(Kind::Filament));
    Pack {
        format: PACK_FORMAT,
        bambu_studio: BUNDLED_VERSION.into(),
        family,
        machines,
        licence: LICENCE.into(),
        source: PACK_SOURCE.into(),
        process,
        filament,
    }
}

impl Pack {
    /// The pack as its file holds it: compact JSON.
    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("a pack always serialises")
    }

    /// Read a pack file, refusing one of another format or Bambu Studio release.
    pub fn read(bytes: &[u8]) -> Result<Pack, String> {
        let pack: Pack = serde_json::from_slice(bytes).map_err(|e| format!("not a preset pack: {e}"))?;
        if pack.format != PACK_FORMAT {
            return Err(format!("preset pack format {} isn't {PACK_FORMAT}", pack.format));
        }
        if pack.bambu_studio != BUNDLED_VERSION {
            return Err(format!(
                "the presets for {} are from Bambu Studio {}, but this plugin is built for {BUNDLED_VERSION}",
                pack.family, pack.bambu_studio
            ));
        }
        Ok(pack)
    }

    /// Add the pack's presets to a library.
    pub fn add_to(self, lib: &mut Library) {
        lib.add_presets(Kind::Process, self.process);
        lib.add_presets(Kind::Filament, self.filament);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_packs_by_version_and_family() {
        assert_eq!(file_name("Bambu Lab P2S"), format!("{BUNDLED_VERSION}/bambu-lab-p2s.json"));
        assert_eq!(file_name("Bambu Lab A1 mini"), format!("{BUNDLED_VERSION}/bambu-lab-a1-mini.json"));
        assert_eq!(pack_id("Bambu Lab P2S"), format!("{BUNDLED_VERSION}/bambu-lab-p2s"));
        assert_eq!(published_path("Bambu Lab P2S"), format!("presets/{BUNDLED_VERSION}/bambu-lab-p2s.json"));
    }

    #[test]
    fn refuses_another_release() {
        let mut p = build_one(Library::bundled(), "Bambu Lab P2S".into(), vec!["Bambu Lab P2S 0.4 nozzle".into()]);
        p.bambu_studio = "01.00.00.00".into();
        assert!(Pack::read(&p.to_json()).unwrap_err().contains("01.00.00.00"));
        assert!(Pack::read(b"{}").is_err());
    }
}
