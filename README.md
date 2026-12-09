# Shape Setter plugin for Bambu Lab printers

`shapesetter-plugin-bambu` lets [Shape Setter](https://github.com/Nearly-Done/shapesetter) prepare print jobs for Bambu Lab printers. It speaks the [Shape Setter plugin protocol](https://github.com/Nearly-Done/shapesetter-plugin-protocol) and:

- lists Bambu Lab printers, build plates and AMS slots from Bambu Studio's own machine presets;
- lists their process and filament presets, flattened the way Bambu Studio loads them;
- maps Shape Setter's settings (layer height, walls, infill, supports, brim, temperatures…) to Bambu Studio's keys, for the whole print, a filament, an object or a height range;
- works out purge volumes between filaments exactly as Bambu Studio does;
- writes a Bambu Studio project 3MF that opens with every setting applied, nothing flagged;
- finds Bambu printers on the local network by listening for the announcements they broadcast (it sends nothing to a printer).

It carries Bambu Studio 2.09.02.62's presets and data and ports parts of its code, so it is licensed, like Bambu Studio, under the [GNU AGPL v3](LICENSE). See [NOTICE.md](NOTICE.md) for what comes from Bambu Studio and what was changed, and [FORMAT.md](FORMAT.md) for the project format it writes.

## Running it

It is a normal program; Shape Setter starts it and talks to it over standard input and output, and so can you:

```bash
cargo build --release
echo '{"protocol":1,"id":1,"method":"manifest"}' | target/release/shapesetter-plugin-bambu
```

Shape Setter finds it by name (`shapesetter-plugin-bambu`) on `SHAPESETTER_PLUGIN_PATH`, beside the app, or in `~/Library/Application Support/ShapeSetter/Plugins`.

## Development

Needs Rust (the version in `rust-toolchain.toml`). The protocol and its conformance checks come from the protocol repo by git tag; while that repo is private, Cargo fetches it over SSH with your GitHub key. `make check` runs rustfmt, clippy and the tests:

- `tests/fixtures.rs` rebuilds eight projects that Bambu Studio accepted (`tests/fixtures`) and compares every setting, the purge matrix, geometry, placement and object overrides;
- `tests/purge.rs` checks the purge port against saved Bambu projects;
- `tests/conformance.rs` runs the protocol's conformance checks.

`tools/` holds the Python research tools the Rust code was ported from, kept as the reference. A change to what the exporter writes should also be opened once in Bambu Studio.

Updating to a newer Bambu Studio: replace `data/profiles` and `data/flush` with its `resources/profiles/BBL` (and `BBL.json`) and `resources/flush`, rebuild `data/settings-dictionary.json` with `tools/build_dictionary.py`, update `BUNDLED_VERSION` in `src/profiles.rs` and NOTICE.md, and rerun the tests.
