# The web build

The plugin also runs in a browser, for Shape Studio's Build mode: a WebAssembly module in its own Web Worker, speaking the plugin protocol over messages ([PROTOCOL.md](https://github.com/Nearly-Done/shape-studio-plugin-protocol/blob/main/PROTOCOL.md), "Over messages (browser workers)"). It is the same program as the native plugin, built for `wasm32-unknown-unknown`. It answers every request the native plugin answers, byte for byte, except discovery, reading a printer and printer pictures. Its presets come in one pack per printer family, fetched when a printer of that family is first used. Shape Studio builds it from a pinned tag of this repo as a separate artifact and never links it (shape-studio#5, SB-2).

## What `make web` writes

`make web` writes `target/web/`, which is everything a host serves:

| File | What |
| --- | --- |
| `shapestudio-plugin-bambu.wasm` | The plugin: the `web/` crate (`shapestudio-plugin-bambu-web`), built with the `web` Cargo profile (release, `opt-level = "z"`) |
| `worker.js` | The worker script (`web/worker.js`), an ES module that needs no build step |
| `presets/index.json` | Every pack: `family`, `file`, `machines`, `bytes`, `gzipBytes`, plus `bambuStudio`, `licence` and `source`, the source link for the tag the build was made from ([source.md](source.md)). For a host that lists or prefetches packs; the plugin doesn't read it |
| `presets/<Bambu Studio version>/<family>.json` | One pack per printer family, such as `presets/02.09.02.62/bambu-lab-p2s.json` |

A pack's path holds the Bambu Studio version, so a URL never changes content and can be cached for good. Updating the presets gives new paths.

## How a host loads it

```js
const worker = new Worker(
  new URL(`worker.js?wasm=${wasmUrl}&presets=${presetsUrl}`, base),
  { type: "module" },
);
```

- `wasm` is the module's URL and `presets` is the folder that holds `index.json`. Both resolve against the worker's URL, and both may be left out when the files sit beside `worker.js` as `make web` lays them out.
- Then the protocol over messages. Post one request as a JSON string and get one response string back. Requests are answered in order, and the first is `manifest`. The worker loads the module on that first message and sends nothing before it.
- A message that isn't a string is answered `invalidRequest`.
- The manifest leaves out `discovery`, because a browser can't listen for printers, and `discover` is refused with `unsupportedMethod`. It leaves out `printerState` too, since a browser can't connect to a printer, and sets `artwork` false, so the module doesn't carry the pictures (about 250 KB); `artwork` is refused with `unsupportedMethod`. It adds `presetPacks: {"fetches": true}` (below), and declares Bambu Studio under `slicers` as the native build does ([slicer.md](slicer.md)).
- Files travel inline as `{"base64":…}`. An `export` with no `output` returns the project inline; with an `output` path it fails, because a worker has no file system.
- A trap in the module is answered with `internal`, and the worker starts a fresh module on the next request.
- Shape Studio's bridge calls a plugin synchronously (`PluginSession::connect_fn`, one line in and its reply out). The engine worker therefore waits for the plugin worker's reply, for example with `Atomics.wait` on a `SharedArrayBuffer`, which Shape Studio's cross-origin isolation allows. While the worker fetches a pack, that wait lasts as long as the fetch.

## Presets per printer family

Natively the plugin carries all of Bambu Studio's presets, about 13 MB of JSON. The web build carries only the machine presets and the printer models, so `machines` answers at once. Each family's process and filament presets come in a pack:

- **From the host.** A host may supply the packs itself, from its own deploy or cache, through the protocol's `presetPack` and `addPresetPack` (PROTOCOL.md, "Preset packs"). `presetPack` for a machine answers `needed` with the family's pack: `id` is its path without `.json` (`02.09.02.62/bambu-lab-p2s`), `path` is where `make web` publishes it (`presets/02.09.02.62/bambu-lab-p2s.json`), and `bytes` is left out. It answers with no `needed` once the family is loaded, and `invalidParams` for a machine the plugin doesn't have. `addPresetPack` takes that `id` and the pack inline, and refuses with `invalidParams` an id it doesn't name, a pack of another family or release, or bytes that aren't a pack. A pack the host added is used and never fetched: the module's `pack_needed` stops naming it. Shape Studio supplies packs this way. The two methods sit over the same `pack_needed` and `add_pack` the worker uses.
- **When.** For a host that doesn't supply them, the worker asks the module which pack a request needs (the `pack_needed` export). That is the family's pack for `presets`, `purge` and `export` on a machine whose family isn't loaded yet, and nothing for any other request. If a pack is needed, the worker fetches it from `presets`, adds it (`add_pack`), then answers the request.
- **How often.** Each family's pack is fetched once per worker. Caching across sessions is the host's: Shape Studio's service worker caches the pack URLs, which never change content. The worker's fetches go through the page's service worker, since a dedicated worker shares its client's controller.
- **When it fails.** A pack that can't be fetched, or that the module refuses, gets an `internal` error on that request ("Couldn't load the Bambu Lab presets for this printer: …"). The worker tries again on the next request.
- **Without a pack.** If `presets`, `purge` or `export` reaches the module for a family that isn't loaded, it answers `internal` rather than an empty list.
- **Families.** A family is Bambu's printer model, the machine preset's `printer_model`, such as `Bambu Lab P2S`. There are 16, each with four machine presets, one per nozzle.
- **What a pack holds.** A pack (`src/packs.rs`, format 1) holds every process and filament preset a machine of the family can pick, plus every parent and `include` template they read. Its `source` is the repository without a tag, so the pack's content doesn't change with the plugin's release ([source.md](source.md)). Each preset is the object from Bambu Studio's file, values unchanged and whitespace dropped, so a preset flattens exactly as it does natively.
- **Release check.** A pack names its Bambu Studio release, and the module refuses a pack from another release, whether fetched or added by the host.
- **How packs are built.** `shapestudio-bambu-packs <dir>` builds the packs from the native bundle, the same files the native plugin reads, so both builds see the same presets.

### Pack sizes

Built from Bambu Studio 02.09.02.62. Gzip is level 9, which is what a server sending `Content-Encoding: gzip` transfers. `make web/test` fails when these numbers differ from the built packs.

| Family | Bytes | Gzipped | Machines |
| --- | --- | --- | --- |
| Bambu Lab A1 | 213,011 | 15,414 | 4 |
| Bambu Lab A1 mini | 172,673 | 12,526 | 4 |
| Bambu Lab A2L | 196,071 | 13,376 | 4 |
| Bambu Lab H2C | 449,445 | 22,976 | 4 |
| Bambu Lab H2D | 363,644 | 21,858 | 4 |
| Bambu Lab H2D Pro | 342,108 | 20,448 | 4 |
| Bambu Lab H2S | 361,754 | 21,286 | 4 |
| Bambu Lab H3C | 339,484 | 19,659 | 4 |
| Bambu Lab P1P | 237,542 | 15,180 | 4 |
| Bambu Lab P1S | 360,866 | 19,873 | 4 |
| Bambu Lab P2S | 339,870 | 19,877 | 4 |
| Bambu Lab P3C | 320,934 | 19,133 | 4 |
| Bambu Lab X1 | 322,928 | 18,917 | 4 |
| Bambu Lab X1 Carbon | 356,203 | 19,563 | 4 |
| Bambu Lab X1E | 340,763 | 19,479 | 4 |
| Bambu Lab X2D | 416,210 | 22,588 | 4 |

All 16 packs come to 5.1 MB, or 302 KB gzipped. Shared parents are repeated in each pack.

### The module's size

As of protocol v0.4.0 (#5), the module is 2,053,179 bytes, or 364,348 gzipped (level 9). Data is 1.64 MB of that: the machine presets (905 KB of JSON) and the settings dictionary (642 KB). The code is 394 KB. The `release` profile instead of `web` gives 2.28 MB, or 423 KB gzipped.

## The module's interface

The module has no wasm-bindgen; `worker.js` drives plain exports. Strings cross as UTF-8 bytes. The worker writes input into memory from `alloc(len)`, calls an export with the pointer and length, and frees the input with `dealloc(ptr, len)`. It then reads the export's output, `len` bytes at `output()`, before the next call.

| Export | Returns |
| --- | --- |
| `handle(ptr, len)` | The length of the response message for one request message |
| `pack_needed(ptr, len)` | The length of the pack path the request needs first (under `presets`), or 0 for none |
| `add_pack(ptr, len)` | 0 when the pack was added, or else the length of the reason it was refused |

It imports two functions from the module `host` (`src/platform.rs`), because `std` on `wasm32-unknown-unknown` has neither randomness nor a clock:

- `random(ptr, len)` fills bytes from `crypto.getRandomValues`, for the part UUIDs in a project.
- `now()` gives `Date.now()`, for the project's date.

## What differs from the native build

| | Native | Web |
| --- | --- | --- |
| Presets | All built in | Machine presets built in; process and filament presets by pack |
| Discovery | Yes | No (not in the manifest) |
| Reading a printer (`printerState`) | Yes ([printer.md](printer.md)) | No (not in the manifest) |
| Printer pictures (`artwork`) | Yes ([printer.md](printer.md#pictures)) | No (`artwork` false) |
| Files | Paths or inline | Inline only |
| Zip writer | The `zip` crate | `src/zipwrite.rs` |
| Randomness, date | `std` | The worker, through `host.random` and `host.now` |

On wasm32 the `zip` crate always pulls in `getrandom` with its wasm-bindgen backend, even for unencrypted writing. A module run without wasm-bindgen's generated JavaScript can't instantiate with it. The web build therefore writes the same entries, deflated and in the same order, with a writer of about 90 lines. The writer is tested natively against the `zip` crate's reader, and the native build keeps the `zip` crate, so native output is unchanged.

## Tests

- **`make test`** (in `make check`) runs `tests/packs.rs`, which exercises web mode natively:
  - families and their packs;
  - `pack_needed`;
  - the refusal before a pack is added;
  - after the pack is added, `presets` and `purge` equal to native.
- **`make web/test`** (in `make check`) builds `target/web`, serves it from a local HTTP server and runs the worker in a Node worker thread shimmed to a browser worker (`web/test/node-worker.mjs`, `host.mjs`). It runs:
  - `web/test/worker.test.mjs`, which checks the manifest without discovery, messages that aren't strings, answers in order, each pack fetched once and only when needed, a host-added pack used and never fetched, a fetch failure and recovery, a pack from another release, and the size table above;
  - `tests/web.rs`, through `web/test/relay.mjs`, which passes each line to the worker and back unchanged:
    - **conformance:** the protocol's conformance checks in inline mode (every file sent inline, as a web host sends them), all passing, `refuses discover` included; once with the worker fetching its packs, and once with every pack supplied by the host from `target/web` (`presetPack`, `addPresetPack`);
    - **same answers as native:** for every printer, `machines`, `presets`, `settingMap` and a default `purge` byte-identical to the native plugin's, and an export whose project files are identical apart from part UUIDs.

`tests/conformance.rs` (in `make test`) also runs the checks against the web mode natively, in process and inline, with the host supplying every pack. `tests/packs.rs` covers `presetPack` and `addPresetPack` and their refusals.
