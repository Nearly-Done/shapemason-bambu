# Bambu Studio as the plugin's slicer

The projects `export` writes open in Bambu Studio. Everything a host needs to know about Bambu Studio comes from this plugin, so a host builds in no slicer's name, location or version format (owner decision, 9 Dec 2026; protocol `v0.3.0`, "Slicers in the manifest"). The code is `src/slicer.rs`.

## What the manifest declares

The manifest's `slicers` names Bambu Studio, in both the native and the web build:

| Field | Value | For |
| --- | --- | --- |
| `name` | `Bambu Studio` | What a host shows ("Open in Bambu Studio") |
| `formats` | `["bambu-3mf"]` | The export format it opens, the only one in `exportFormats` |
| `macos.bundleIds` | `["com.bambulab.bambu-studio"]` | Finding the app by bundle id |
| `macos.appNames` | `["BambuStudio.app"]` | Finding it by name in `/Applications` or `~/Applications` |
| `macos.versionKey` | `CFBundleShortVersionString` | The Info.plist key a host reads the version from |

A host that finds the app reads its version from that key, passes it with `export` as `slicerVersion`, and opens the written project in that app. The web build declares the same slicer: Shape Studio may offer the download for Bambu Studio by name.

## The version a host passes

The plugin checks `slicerVersion` itself. Bambu Studio's version has four dotted parts of digits, the first starting with 0 (`02.09.02.62`).

- **A Bambu Studio version** is written into the project: the `Application` metadata and the project settings' `version`, which Bambu Studio reads to decide how to load the file. If it isn't the release the presets come from (`BUNDLED_VERSION`), `export` warns that Bambu Studio may reset settings that release changed.
- **Anything else** is not used: a marketing version such as `2.3.0`, another app's version, or text that isn't a version. The project is written for `BUNDLED_VERSION`, and `export` warns that the given value isn't a Bambu Studio version. The check also keeps a host's text out of the project's XML.
- **No version** (Bambu Studio not installed, or a web host) writes the project for `BUNDLED_VERSION`, without a warning.

Before protocol `v0.3.0` Shape Setter's CLI and Mac app made this check and sent nothing when it failed, so no warning was given.

## Tests

- `tests/conformance.rs` checks the declared slicer field by field, and the protocol's conformance checks validate it (a name, formats that are in `exportFormats`, a bundle id or app name).
- `tests/slicer.rs` exports with good, other-release and invalid versions and reads back the version the project names.
- `src/slicer.rs` unit-tests the version check.
