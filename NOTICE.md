# Notice

Shape Studio plugin for Bambu Lab printers. Copyright (C) 2026 Nearly Done.

This program is free software: you can redistribute it and/or modify it under the terms of the GNU Affero General Public License as published by the Free Software Foundation, version 3. It is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See [LICENSE](LICENSE).

## Source

The complete corresponding source for every build of this plugin (the native plugin, the CLI build and the web build that Shape Studio serves to web users) and for the Bambu Studio presets it carries is this repository, <https://github.com/Nearly-Done/shape-studio-bambu>, which is public from launch. Each build names the tag it was built from: its manifest's `source`, the end of `shapestudio-plugin-bambu --version`, and the web build's `presets/index.json` link to `https://github.com/Nearly-Done/shape-studio-bambu/tree/<tag>`. See [spec/source.md](spec/source.md).

## Bambu Studio

This work includes and is based on parts of [Bambu Studio](https://github.com/bambulab/BambuStudio) 2.09.02.62, Copyright (C) Bambu Lab, licensed under the GNU AGPL v3. Bambu Studio is itself based on PrusaSlicer (Copyright (C) Prusa Research) and Slic3r (Copyright (C) Alessandro Ranellucci and contributors).

| Here | From Bambu Studio | Changes |
| --- | --- | --- |
| `data/profiles/BBL/`, `data/profiles/BBL.json` | `resources/profiles/BBL/`, `resources/profiles/BBL.json` | None |
| `data/flush/` | `resources/flush/` | None |
| `data/covers/` | `resources/profiles/BBL/<printer model>_cover.png` | None (native builds only; `src/artwork.rs`) |
| `data/logos/bambu_mark.svg` | `resources/images/bambu_mark.svg` | None (native builds only; `src/artwork.rs`) |
| Preset packs for the web build (`make web`, `target/web/presets/`; `src/packs.rs`) | `resources/profiles/BBL/process/` and `filament/`, as in `data/profiles/BBL/` | Regrouped by printer family into one JSON file per family. Each preset's object is kept with its values unchanged; only the whitespace is dropped. See spec/web.md |
| `data/settings-dictionary.json` | Setting definitions in `src/libslic3r/PrintConfig.cpp`, config classes in `PrintConfig.hpp`, UI placement in `src/slic3r/GUI/Tab.cpp` | Extracted into JSON by `tools/build_dictionary.py` (labels, tooltips, types, units, ranges, options, defaults, per-object scope) |
| `src/purge.rs`, `tools/purge_volumes.py` | `src/libslic3r/FlushVolCalc.cpp`, `FlushVolPredictor.cpp`, `src/slic3r/GUI/WipeTowerDialog.cpp` (`CalcFlushingVolumes`), `Plater.cpp` (`get_min_flush_volumes`), `src/slic3r/Utils/ColorSpaceConvert.cpp` | Ported from C++ to Python, then to Rust; same results |
| `src/profiles.rs`, `tools/flatten_presets.py` | Preset inheritance and `include` handling in `src/libslic3r/PresetBundle.cpp` and `Preset.cpp` | Reimplemented: flattens presets as Bambu Studio loads them |
| `src/project.rs`, `src/threemf.rs`, `tools/make_scratch_3mf.py` | Project settings and 3MF layout in `src/libslic3r/PresetBundle.cpp` (`full_config`), `src/libslic3r/Format/bbs_3mf.cpp` | Reimplemented: writes a project from presets and changes without Bambu Studio |
| `src/printer.rs` | Nozzle codes in `src/slic3r/GUI/DeviceCore/DevNozzleSystem.cpp`; the order of plate types in `src/libslic3r/PrintConfig.hpp` | Reimplemented: decodes a printer's nozzle and plate codes. See spec/printer.md |
| `src/dictionary.rs` | Default values from `src/libslic3r/PrintConfig.cpp` | Read from `data/settings-dictionary.json` |

"Bambu Lab", "Bambu Studio" and the printer names are trademarks of Bambu Lab, used only to say what this plugin works with. This plugin is not made, endorsed or supported by Bambu Lab.
