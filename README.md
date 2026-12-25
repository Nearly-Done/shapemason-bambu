# Shape Studio plugin for Bambu Lab printers

`shapestudio-plugin-bambu` lets [Shape Studio](https://github.com/Nearly-Done/shape-studio) prepare print jobs for Bambu Lab printers in its Build mode. It speaks the [Shape Studio plugin protocol](https://github.com/Nearly-Done/shape-studio-plugin-protocol) and:

- lists Bambu Lab printers, build plates and AMS slots from Bambu Studio's own machine presets;
- lists their process and filament presets, flattened the way Bambu Studio loads them;
- maps Shape Studio's settings (layer height, walls, infill, supports, brim, temperatures…) to Bambu Studio's keys, for the project, a filament slot, a model or a height range;
- works out purge volumes between filaments exactly as Bambu Studio does;
- writes a Bambu Studio project 3MF that opens with every setting applied, nothing flagged, with the job's models on as many plates as it numbers;
- finds Bambu printers on the local network by listening for the announcements they broadcast (it sends nothing to a printer);
- reads a printer with its access code: the nozzle fitted, the last plate it saw and the filament in each AMS tray, matched to Bambu Studio's presets ([spec/printer.md](spec/printer.md));
- gives a picture of each printer model and the Bambu Lab mark, Bambu Studio's own (`artwork`).

It carries Bambu Studio 2.09.02.62's presets and data and ports parts of its code, so it is licensed, like Bambu Studio, under the [GNU AGPL v3](LICENSE). Every build links its source in this repo at the tag it was built from. See [NOTICE.md](NOTICE.md) for the source offer and for what comes from Bambu Studio and what was changed, and [FORMAT.md](FORMAT.md) for the project format it writes.

## Running it

It is a normal program; Shape Studio starts it and talks to it over standard input and output, and so can you:

```bash
cargo build --release
echo '{"protocol":1,"id":1,"method":"manifest","params":{}}' | target/release/shapestudio-plugin-bambu
```

Shape Studio finds it by name (`shapestudio-plugin-bambu`) on `SHAPESTUDIO_PLUGIN_PATH`, beside the app, or in `~/Library/Application Support/ShapeStudio/Plugins`. Its manifest names Bambu Studio as the app its projects open in (bundle id, app name, where to read the version), so a host knows nothing about Bambu Studio itself; see [spec/slicer.md](spec/slicer.md).

## In a browser

`make web` builds the plugin for the web: a WebAssembly module, the worker script that runs it, and Bambu Studio's presets split into one pack per printer family. The worker fetches a family's pack when a printer of that family is first used, unless the host has already supplied it through the protocol's `presetPack` and `addPresetPack`. Shape Studio runs it in a Web Worker and talks to it over messages. It answers as the native plugin does, without printer discovery, reading a printer or printer pictures. See [spec/web.md](spec/web.md) for how a host loads it, the pack layout and the sizes.

## Development

Needs Rust (the version in `rust-toolchain.toml`, with its `wasm32-unknown-unknown` target) and, for the web build's tests, Node 22 or later. The protocol and its conformance checks come from the protocol repo by git tag; while that repo is private, Cargo fetches it over SSH with your GitHub key. `make check` runs rustfmt, clippy (native and wasm32) and the tests:

- `tests/fixtures.rs` rebuilds eight projects that Bambu Studio accepted (`tests/fixtures`) and compares every setting, the purge matrix, geometry, placement and per-model overrides;
- `tests/purge.rs` checks the purge port against saved Bambu projects;
- `tests/conformance.rs` runs the protocol's conformance checks with files as paths and inline, and against the web mode with the host supplying packs, and checks the declared slicer;
- `tests/plates.rs` checks projects with models on several plates ([spec/plates.md](spec/plates.md));
- `tests/slicer.rs` checks the Bambu Studio version a host passes ([spec/slicer.md](spec/slicer.md));
- `tests/packs.rs` checks the preset packs and the web mode natively;
- `tests/source.rs` checks the source link each build gives, at the tag `make` built it from ([spec/source.md](spec/source.md));
- `make web/test` runs the web build in a worker against a local server: `web/test/` and `tests/web.rs` (conformance over messages in inline mode, with packs fetched and supplied by the host, and the same answers as native).

`tools/` holds the Python research tools the Rust code was ported from, kept as the reference. A change to what the exporter writes should also be opened once in Bambu Studio.

Updating to a newer Bambu Studio: replace `data/profiles` and `data/flush` with its `resources/profiles/BBL` (and `BBL.json`) and `resources/flush`, rebuild `data/settings-dictionary.json` with `tools/build_dictionary.py`, update `BUNDLED_VERSION` in `src/profiles.rs` and NOTICE.md, rerun the tests, and update the pack sizes in spec/web.md.
