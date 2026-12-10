# Objects on several plates

`export` writes one Bambu Studio project with as many plates as the job numbers, each object on its plate (protocol `v0.4.0`, `JobObject.plate`; PROTOCOL.md, "The job"). The manifest says so with `multiPlate: true`, in the native and web builds alike, so Shape Setter may send objects on plates above 1. How the plates look in the file is in [FORMAT.md](../FORMAT.md), "Plates".

## What the job says, and what the plugin does

- **Plate numbers.** An object's `plate` counts from 1. Left out, the object is on plate 1, so a job that numbers no plates writes the same one-plate project as before, byte for byte apart from part UUIDs.
- **How many plates.** The highest `plate` in the job. A number no object uses gives an empty plate, which Bambu Studio shows as an empty plate.
- **Refused.** Plate `0`, and a plate above 36, the most a Bambu Studio project holds (`MAX_PLATES_COUNT`), get `invalidParams`.
- **Positions.** An object's `position` is in its own plate's coordinates, the same bed coordinates as plate 1. The plugin moves it to where Bambu Studio puts that plate.
- **Unpositioned objects.** Each plate's are laid out in a row across the middle of that plate, as plate 1's were before. Objects on other plates don't move them.
- **The build plate type** (`machine.plate`, such as Textured PEI Plate) is the project's, shared by every plate.
- **Per-object and height-range changes** stay with their object, whatever plate it is on.
- **Per-plate settings.** Each plate gets the same settings as plate 1: its name (the job's title), `locked` false and the filament map mode. Each plate also gets the wipe tower position plate 1 has.

## Where the plates sit

Bambu Studio keeps every plate's objects in one coordinate space, with the plates in a grid (`PartPlateList::compute_origin`):

- The grid is `ceil(√n)` plates across for `n` plates. It fills to the right, then the next row goes towards -Y.
- Plates are a plate's width (or depth) plus a fifth apart. The plate's size is the bed's, from `printable_area`.

A 256 mm bed with two plates puts plate 2's origin at X 307.2. Shape Setter's own layout (`crates/rules/src/arrange.rs`) uses the same grid.

## Tests

- `tests/plates.rs` covers several jobs:
  - a two-plate job: both `<plate>`s, each object's instance on its plate, the same plate settings, plate 2's object centred at its origin, and one wipe tower position per plate;
  - positions in plate coordinates on a four-plate grid, with an empty plate;
  - a job that numbers no plates, the same as one that puts everything on plate 1;
  - the refusals.
- The protocol's conformance checks run `export bambu-3mf on two plates` and `export bambu-3mf refuses plate 0`, in path and inline modes, natively and in the web build (`tests/conformance.rs`, `tests/web.rs`).
- Not yet checked by hand: a multi-plate project opened in Bambu Studio itself. The structure follows Bambu Studio's source and the one-plate projects it accepted.
