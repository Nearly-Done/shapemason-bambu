//! Bambu Studio, the app this plugin's projects open in: how a host finds it, and which version
//! strings the plugin takes from it (spec/slicer.md).

use shapestudio_protocol::{MacosApp, Slicer};

/// The name a host shows for the slicer.
pub const NAME: &str = "Bambu Studio";
/// Bambu Studio's macOS bundle identifier.
pub const BUNDLE_ID: &str = "com.bambulab.bambu-studio";
/// The app bundle's file name, for a host that looks by name in `/Applications`.
pub const APP_NAME: &str = "BambuStudio.app";
/// The Info.plist key holding Bambu Studio's version (`02.09.02.62`).
pub const VERSION_KEY: &str = "CFBundleShortVersionString";

/// The slicer this plugin declares in its manifest: Bambu Studio, opening the projects `export`
/// writes (`format`).
pub fn bambu_studio(format: &str) -> Slicer {
    Slicer {
        name: NAME.into(),
        formats: vec![format.into()],
        macos: Some(MacosApp {
            bundle_ids: vec![BUNDLE_ID.into()],
            app_names: vec![APP_NAME.into()],
            version_key: Some(VERSION_KEY.into()),
        }),
    }
}

/// Whether `version` is a Bambu Studio version the plugin can write a project for: four dotted
/// parts of digits, the first starting with 0 (`02.09.02.62`). Anything else (a build of another
/// slicer, a marketing version such as `2.3.0`, or text that isn't a version) is not used, since
/// the version is written into the project and Bambu Studio reads it back.
pub fn is_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && version.starts_with('0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_bambu_studio_versions_only() {
        for good in ["02.09.02.62", "02.03.00.70", "01.10.0.89", "0.0.0.0"] {
            assert!(is_version(good), "{good}");
        }
        for bad in [
            "",
            "2.3.0",
            "1.2.3.4",
            "02.09.02",
            "02.09.02.62.1",
            "02.09.02.6a",
            "02..02.62",
            "0\"/>.1.2.3",
            " 02.09.02.62",
        ] {
            assert!(!is_version(bad), "{bad}");
        }
    }
}
