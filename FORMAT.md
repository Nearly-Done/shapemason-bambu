# Bambu Studio project 3MF format

What this plugin writes and why. Verified on 8 Dec 2026 against Bambu Studio 2.09.02.62 on the Mac with a Bambu Lab P2S 0.4 nozzle, and against the matching source code. The research projects behind it are this repo's fixtures (`tests/fixtures`); the Rust code that follows these rules is in `src/` (`profiles.rs`, `project.rs`, `purge.rs`, `threemf.rs`).

## Building a project from scratch (no template): verified
The C tests show this works. `tools/make_scratch_3mf.py` (ported to `src/project.rs` and `src/threemf.rs`) builds `project_settings.config` from Bambu's own presets plus a recipe, and Bambu Studio loads it with every setting kept. Only formatting changed on re-save. The steps:
1. **Flatten each preset as Bambu loads it:** parent, then its `include` templates, then its own keys. The includes carry the start G-code and the filament variant lists.
2. **Combine printer, process and filaments.** Filament values are laid out slot after slot (3 nozzle variants per slot on the P2S), with `filament_self_index` built to match. When a filament preset lacks a key that another slot's preset has (e.g. `pre_start_fan_time`, set in only 5 of 75 P2S filament presets), fill that slot with the built-in default from `PrintConfig.cpp`. A single `null` makes Bambu reject every preset in the file ("Customized Preset… presets: -").
3. **Add identity keys:** preset names, `filament_ids` (e.g. `GFA01`), colours, bed type.
4. **Add project-level values:** filament maps, purge volumes, wipe tower position.
5. **Apply changes and list them in `different_settings_to_system`,** including per-filament-slot changes at index 1…n.
6. **Write the geometry and placement.** Use mesh objects wrapped in component objects, placed at the bed centre from `printable_area`. Put names, filaments and per-object overrides in `model_settings.config`. Models on later plates are moved to their plate (see "Plates").

**Purge volumes** (`flush_volumes_matrix`, n×n, row = from, column = to, in mm³) are worked out per pair like this (FlushVolCalc.cpp):
- **Minimum:** the nozzle volume (110 on the P2S) less any long-retraction-on-cut volume.
- **Measured colour table:** if both colours are within Delta E 2000 of 5 of a colour in Bambu's measured table, the table value is used. Otherwise an HSV/luminance formula applies, with a floor of 60.
- **Limit:** add the minimum, cap at 900.
- **Material pairs:** raise to the measured value where one exists (e.g. PLA Basic ↔ PETG Basic = 650).
- **Support filament:** purging into support is 230; purging out of support is at least 700.

Bambu flags "Purging volumes" whenever the matrix differs from this calculation. `tools/purge_volumes.py` ports it, and `src/purge.rs` ports that; the Rust matches Bambu's C++ (built without fused multiply-adds) on 1.1 million cases. Confirmed in Bambu Studio with five filaments (PLA, PLA Matte, PETG, support): not flagged.

A project with no models also works. Bambu says "The file does not contain any geometry data" and then loads all the settings, so the user can import their own model afterwards.

## Recipe for a 3MF that Bambu Studio will apply (template route)
1. Start from a project saved by Bambu Studio for the target printer and filaments. That's the template.
2. Keep `<metadata name="Application">BambuStudio-02.09.02.62</metadata>` in `3D/3dmodel.model`. If the tag doesn't start with `BambuStudio-`, the settings are ignored and only geometry loads.
3. Change values in `Metadata/project_settings.config`. **List every changed key** in `different_settings_to_system`: index 0 for the process, 1…n for each filament slot, and the last for the printer, as ";"-separated keys. Bambu resets every unlisted key to the named system preset, even when the list is missing.
4. Put per-object overrides as `<metadata key value>` inside `<object>`, modifier overrides inside `<part subtype="modifier_part">`, and plate overrides inside `<plate>`, all in `Metadata/model_settings.config`.
5. Put height-range overrides in `Metadata/layer_config_ranges.xml`. The object `id` there is the object's 1-based position, not its model_settings id.
6. Zip the files with `[Content_Types].xml` first, and open the result in Bambu Studio.

A minimal settings file also works, because of the reset rule in step 3. It needs the preset names, the identity keys, every filament-preset key (required when there are two or more slots), the project-level keys (`flush_volumes_matrix`, `wipe_tower_x/y`, `filament_colour_type`, `filament_nozzle_map`), and the listed changes. A full template is simpler and safer.

## Project settings (project_settings.config)
- Flat JSON with about 645 keys. Every value is a string ("0.2", "6%", "1"/"0").
- Base presets: `print_settings_id`, `printer_settings_id`, and `filament_settings_id[]` with one entry per slot.
- The number of filaments comes from the length of `filament_colour`. `filament_extruder_variant` and `filament_self_index` must cover every slot, or the settings are rejected.
- List lengths: one per filament slot, one per nozzle-flow variant (3 on the P2S: Standard / High Flow / E3D High Flow), or filament × variant (6 with two slots). `wipe_tower_x/y` have one entry per plate.
- Changing a setting in the UI can write linked keys: infill density writes `sparse_`, `skin_` and `skeleton_infill_density`.

## Per-object, modifier and plate overrides (model_settings.config)
```xml
<object id="5">
  <metadata key="name" value="Cylinder"/>
  <metadata key="extruder" value="1"/>
  <metadata key="sparse_infill_density" value="37%"/>      <!-- per-object override -->
  <part id="4" subtype="normal_part">…</part>
  <part id="2" subtype="modifier_part">                    <!-- modifier: own matrix + overrides; extruder 0 = inherit -->
    <metadata key="sparse_infill_density" value="81%"/>
  </part>
</object>
<plate>
  <metadata key="plater_name" value="Hand-written"/>
  <metadata key="bed_type" value="High Temp Plate"/>        <!-- only when it differs from the project's -->
  <metadata key="print_sequence" value="by object"/>
</plate>
```
- Per-object overrides don't appear in `different_settings_to_system` and don't change project_settings.
- Which keys can go where: `PrintObjectConfig` keys work per object and per height range (layer height, supports, brim, seam). `PrintRegionConfig` keys also work per modifier (walls, infill, shells, ironing). See `per_object_scope` in the settings dictionary.
- Bed types use internal names in the file: "High Temp Plate" is shown as "Smooth PEI Plate / High Temp Plate", and "Supertack Plate" as "Bambu Cool Plate SuperTack".

## Plates
A project with several plates (written since protocol v0.4.0; [spec/plates.md](spec/plates.md)). This follows Bambu Studio's source (`PartPlateList`, the 3MF loader) and the one-plate projects it accepted. A multi-plate project hasn't been opened in Bambu Studio by hand yet.
- `Metadata/model_settings.config` has one `<plate>` per plate, in order, `plater_id` from 1. Each plate lists the instances on it as `<model_instance>` entries (`object_id`, `instance_id`). An empty plate is a `<plate>` with no instances. Every plate repeats plate 1's metadata (`plater_name`, `locked`, `filament_map_mode`).
- `3D/3dmodel.model` holds every plate's objects in one coordinate space. A build item's transform includes its plate's origin: plates sit in a grid `ceil(√n)` across, `1.2 ×` the bed's width apart in X and `1.2 ×` its depth apart towards -Y (`PartPlateList::compute_origin`).
- `wipe_tower_x` and `wipe_tower_y` in `project_settings.config` have one entry per plate.
- Height-range ids in `layer_config_ranges.xml` stay the object's 1-based position across the whole project.

## Height ranges (layer_config_ranges.xml)
```xml
<object id="2"><range min_z="10" max_z="20"><option opt_key="wall_loops">3</option></range></object>
```

## "Export Generic 3MF"
Keeps both settings files unchanged. It only writes the geometry inline without the production extension, so other slicers can read it.

## Where the data comes from

| In this repo | From Bambu Studio 2.09.02.62 | Made with |
| --- | --- | --- |
| `data/profiles/BBL`, `BBL.json` | `resources/profiles/BBL`, unmodified | copied |
| `data/flush/*` | `resources/flush/*`, unmodified | copied |
| `data/settings-dictionary.json` | `src/libslic3r/PrintConfig.cpp`, `PrintConfig.hpp`, `src/slic3r/GUI/Tab.cpp` | `tools/build_dictionary.py` |
