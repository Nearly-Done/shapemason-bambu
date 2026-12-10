# Spec

How this plugin works where the code alone doesn't say. One file per topic; change a file in the same commit as the behaviour it describes.

| File | Covers |
| --- | --- |
| [printer.md](printer.md) | Reading a printer over its local network (native only): the access code, the MQTT read and its trust check, how a status report becomes the protocol's nozzle, plate and filament reading, and the nozzle variant and plate in `export` and `presets` |
| [plates.md](plates.md) | Objects on several plates of one project: plate numbers, how many plates, positions, where Bambu Studio puts each plate, the limits |
| [slicer.md](slicer.md) | Bambu Studio as the manifest's slicer: how a host finds it and reads its version, and the version check on `export` |
| [source.md](source.md) | The AGPL source offer: the public repo is the source for every build, and the link each build gives to the tag it was built from |
| [web.md](web.md) | The web build: the wasm module and its worker, how a host loads it, preset packs per printer family (fetched, or supplied by the host) and their sizes, what differs from native |

The project format the plugin writes is in [FORMAT.md](../FORMAT.md), and what comes from Bambu Studio is in [NOTICE.md](../NOTICE.md).
