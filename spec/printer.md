# Reading a printer

Natively, the plugin answers the protocol's `printerState` (protocol v0.5.0): it reads a Bambu printer once over its local network and reports the nozzle fitted, the last plate it identified and the filament in each AMS tray and the external spool. The web build can't open a connection, so its manifest leaves `printerState` out.

## The manifest and the access code

The manifest's `printerState.access` has one field: `accessCode`, labelled "Access code", secret, with a hint saying the printer shows it in its network or LAN settings. A `printerState` request without it gets `accessRequired` before any connection is made. Discovered printers carry no `access` of their own, since every Bambu printer signs in the same way. `discover` sets `account` when the printer announces it is bound to a Bambu account, and keeps its `notes`.

## The read (`src/mqtt.rs`)

1. Connect over TCP to the printer's address, port 8883, within the request's `timeoutMs` (default 8 s, at most 30 s; one deadline covers the whole read).
2. TLS, with the trust check below.
3. MQTT 3.1.1 `CONNECT` as user `bblp` with the access code as password. A refusal (return code 4 or 5) is `accessRefused`.
4. Subscribe to `device/<serial>/report`, then publish `pushall` and `get_version` to `device/<serial>/request`. Both only ask the printer to report: nothing on the printer changes. Older models (P1, A1) send partial updates and only send a full status when asked; the P2S sends one every second anyway.
5. Merge each report message into one state (a later message replaces only the keys it carries), until the state has a full status (`print.ams` or `print.nozzle_diameter`) and the version list (`info.module`), or the deadline passes.
6. Send `DISCONNECT` and close.

No connection, a TLS failure or no answer in time is `unreachable`, with a sentence saying which. Signed in but no full status by the deadline is also `unreachable`. The access code goes into the `CONNECT` packet and nowhere else: no message, error or log holds it.

The hand-written MQTT client covers only these packets; a general MQTT crate would bring an async runtime for one read. TLS is `rustls` with the `ring` provider, and certificate names come from `x509-parser`. These dependencies are native only, like discovery's `socket2`.

### Trust

A Bambu printer presents a certificate issued by Bambu's own authority, which no system trusts. The plugin accepts the certificate when its subject's common name, or one of its DNS names, is the printer's serial (the `id` from `discover`), and still verifies the handshake signatures, so the other end holds that certificate's key. This confirms the address is the printer asked for, not that Bambu issued its certificate: anyone on the local network could present a certificate naming that serial. Checking the chain against Bambu's authority would need its certificate in this repo; that is left for later.

## The translation (`src/printer.rs`)

Pure, so it is tested on every target against `tests/fixtures/printer/p2s-status.json`, a P2S report captured on the local network with serial numbers, spool tags and addresses removed.

- **Nozzles.** `print.device.nozzle.info` lists each nozzle (`id` from 0, so `position` is `id + 1`), with `diameter` and a `type` code. Older printers send only `print.nozzle_type` and `print.nozzle_diameter`. A code is decoded as in Bambu Studio's `DevNozzleSystem.cpp`:

  | Part | Values |
  | --- | --- |
  | First letter | `H` hotend; other tools (`C` cutter, `L` laser, `F` fan) give no nozzle details |
  | Second letter: flow | `S`, `A`, `X` Standard; `H`, `E` High Flow; `U` TPU High Flow; `T` TPU285; `B` E3D High Flow |
  | Two digits: material | `00` Stainless steel, `01` Hardened steel, `05` Tungsten carbide |

  A code may end in `-<diameter>` (`HS01-0.4`). Older printers send a word instead: `stainless_steel`, `hardened_steel`, `tungsten_carbide` or `brass`.

- **Plate.** `print.device.plate.base`, read as the order of Bambu Studio's plate types: 1 Cool Plate, 2 Engineering Plate, 3 High Temp Plate, 4 Textured PEI Plate, 5 Supertack Plate, 6 3D Effect Plate. 0 (nothing identified) and codes past that list give no plate. The printer's camera reads a marker on the plate when a print starts, so this is the last job's plate: `certainty` is always `lastSeen`. The mapping is unconfirmed beyond base 4 on the owner's P2S.

- **Units.** Each entry of `print.ams.ams` is a feeder unit, its `id` kept as the unit id. Its name is the version report's product name for module `…/<id>` when that names an AMS (`AMS 2 Pro (1)`), else `AMS <id + 1>`. Its trays become slots at `id + 1`. The external spool is `print.vir_slot` (one per nozzle) on newer firmware, `print.vt_tray` before, as unit `external`.

- **A tray.** No `tray_type` means empty (`loaded` false). Otherwise: `filamentId` from `tray_info_idx`, `materialType` from `tray_type`, `name` from `tray_sub_brands`, `colours` from `cols` (or `tray_color`) as `#RRGGBB`, dropping an opaque alpha; `nozzleTemperature` from `nozzle_temp_min`/`max` when both are set; `spoolWeight` from `tray_weight` when above 0; `remaining` from `remain` when 0–100 (−1 means unknown); `tagged` when `tag_uid` isn't all zeros.

- **Matching.** The reading's machine is the one whose model is the request's `model` and whose nozzle diameter is the first nozzle's. Each tray is matched to that machine's filament presets: by `filament_id` (`exact`), else to the `Generic` preset of the tray's type (`byType`), else `none`. Without a model or diameter there is no machine, and every loaded tray is `none`. Generic spools report their generic preset's id (`GFL99`), so they match `exact`.

- **Firmware.** The `sw_ver` of module `ota` in the version report.

## Machines, export and presets

- `machines` lists `nozzleMaterials` as Stainless steel, Hardened steel and Tungsten carbide for every machine: Bambu Studio's presets don't say which a model takes.
- `export` writes `job.machine.nozzleVariant` as the project's `nozzle_volume_type` (`Standard` when absent), refusing a variant the machine's `nozzleVariants` doesn't list. Single-nozzle printers only: a dual-nozzle printer needs a variant per nozzle, which the job can't say yet. Whether Bambu Studio needs more than this key to open a High Flow project as High Flow is unchecked: a fixture needs Bambu Studio itself. `tests/printer.rs` checks the key is written.
- `presets` takes `plate`, so each filament's `material.bedTemperature` is that plate's temperature, and refuses a plate the machine doesn't take.

## What needs the printer

The tests never reach a printer: the conformance checks read an address that can't answer, and the translation runs on the saved report. The read itself (sign-in, `pushall`, the version report, the trust check against a real certificate) needs a Bambu printer and its access code.

## Pictures

The manifest sets `artwork` natively, and `artwork` answers with Bambu Studio's picture of the model asked for: the cover it shows when choosing a printer, a 180 × 180 PNG, sent inline (`src/artwork.rs`, from `data/covers/`, copied unchanged from Bambu Studio's `resources/profiles/BBL/<printer model>_cover.png`; NOTICE.md). Every model `machines` lists has one (`tests/artwork.rs`); a model it doesn't list is refused with `invalidParams`. The web build carries none ([web.md](web.md)). The answer also carries the maker's `logo` (protocol 0.6): the Bambu Lab mark Bambu Studio draws, a one-colour SVG (`data/logos/bambu_mark.svg`, copied unchanged from `resources/images/bambu_mark.svg`), marked `monochrome` so a host draws it in its own text colour. It is shown only to say what printer it is, as NOTICE.md's trademark line says.
