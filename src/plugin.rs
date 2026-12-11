//! The plugin's answers to the Shape Setter protocol.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use shapesetter_protocol::envelope::Empty;
use shapesetter_protocol::serve::{Answer, Plugin, invalid};
use shapesetter_protocol::*;

use crate::dictionary::Dictionary;
#[cfg(not(target_arch = "wasm32"))]
use crate::discovery;
use crate::mapping::{MAPPINGS, find};
#[cfg(not(target_arch = "wasm32"))]
use crate::mqtt;
use crate::packs::{self, Pack};
use crate::profiles::{BUNDLED_VERSION, Flat, Kind, Library};
use crate::project::{self, Presets, Purge, Recipe, RecipeFilament};
use crate::purge::FlushData;
use crate::slicer;
use crate::threemf::{self, HeightRange, ModelObject};

pub const EXPORT_FORMAT: &str = "bambu-3mf";

/// Bambu's build plates by their name in project files, with the name Bambu Studio shows.
const PLATES: &[(&str, &str)] = &[
    ("Textured PEI Plate", "Textured PEI Plate"),
    ("High Temp Plate", "Smooth PEI Plate / High Temp Plate"),
    ("Cool Plate", "Cool Plate"),
    ("Supertack Plate", "Bambu Cool Plate SuperTack"),
    ("Engineering Plate", "Engineering Plate"),
    ("3D Effect Plate", "3D Effect Plate"),
];

/// Printer models without an enclosure.
const OPEN_MODELS: &[&str] = &["Bambu Lab A1", "Bambu Lab A1 mini", "Bambu Lab P1P"];

/// The most plates a Bambu Studio project holds (`MAX_PLATES_COUNT` in its `PartPlate.hpp`).
const MAX_PLATES: u32 = 36;

/// How many filaments a project may load: four AMS units of four slots.
const FILAMENT_SLOTS: u32 = 16;

pub struct Bambu {
    lib: Cow<'static, Library>,
    dict: &'static Dictionary,
    flush: FlushData,
    /// `None` natively, where every preset is built in. In the web build, the printer families
    /// whose preset packs have been added ([`Bambu::add_pack`]).
    loaded: Option<BTreeSet<String>>,
}

impl Default for Bambu {
    /// The native plugin: every preset built in, and discovery.
    fn default() -> Self {
        Bambu {
            lib: Cow::Borrowed(Library::bundled()),
            dict: Dictionary::bundled(),
            flush: FlushData::bundled(),
            loaded: None,
        }
    }
}

/// A preset's name without its printer suffix (`Bambu PLA Basic @BBL P2S` → `Bambu PLA Basic`).
fn display_name(name: &str) -> String {
    name.split(" @").next().unwrap_or(name).to_string()
}

fn num(f: &Flat, key: &str) -> Option<f64> {
    f.first(key)?.parse().ok()
}

impl Bambu {
    /// The plugin as the web build runs it: machine presets only, process and filament presets
    /// added one family at a time ([`Bambu::add_pack`]), and no discovery. Natively (for tests) it
    /// starts from the same machine presets.
    pub fn web() -> Self {
        #[cfg(target_arch = "wasm32")]
        let lib = Library::bundled().clone();
        #[cfg(not(target_arch = "wasm32"))]
        let lib = Library::bundled().machines_only();
        Bambu { lib: Cow::Owned(lib), loaded: Some(BTreeSet::new()), ..Bambu::default() }
    }

    /// Add a family's preset pack (the bytes of its file). Gives the family.
    pub fn add_pack(&mut self, bytes: &[u8]) -> Result<String, String> {
        let pack = Pack::read(bytes)?;
        let family = pack.family.clone();
        pack.add_to(self.lib.to_mut());
        if let Some(loaded) = &mut self.loaded {
            loaded.insert(family.clone());
        }
        Ok(family)
    }

    /// The pack (its path under the presets base URL, as in [`packs::file_name`]) that must be
    /// added before this request can be answered, if any: in the web build, for `presets`,
    /// `purge` and `export` naming a machine whose family isn't loaded yet. `None` natively, and
    /// for anything this plugin will refuse anyway.
    pub fn pack_needed(&self, request: &str) -> Option<String> {
        self.loaded.as_ref()?;
        let req: Value = serde_json::from_str(request).ok()?;
        let params = req.get("params")?;
        let machine = match req.get("method")?.as_str()? {
            "presets" | "purge" => params.get("machine")?,
            "export" => params.get("job")?.get("machine")?.get("id")?,
            _ => return None,
        }
        .as_str()?;
        self.missing_family(machine).map(|family| packs::file_name(&family))
    }

    /// The family of a known machine whose pack hasn't been added yet, in the web build. `None`
    /// natively, for a machine this plugin doesn't have, and once the family is loaded.
    fn missing_family(&self, machine: &str) -> Option<String> {
        let loaded = self.loaded.as_ref()?;
        if !self.lib.machine_names().iter().any(|n| n == machine) {
            return None;
        }
        let family = self.lib.family(machine)?;
        (!loaded.contains(&family)).then_some(family)
    }

    /// In the web build, refuse to answer for a machine whose presets aren't loaded, rather than
    /// answer with none.
    fn need_presets(&self, machine: &str) -> Answer<()> {
        let Some(loaded) = &self.loaded else { return Ok(()) };
        match self.lib.family(machine) {
            Some(f) if !loaded.contains(&f) => {
                Err((ErrorCode::Internal, format!("the presets for the {f} haven't been loaded")))
            }
            _ => Ok(()),
        }
    }

    fn machine_flat(&self, id: &str) -> Answer<Flat> {
        if !self.lib.machine_names().iter().any(|n| n == id) {
            return Err(invalid(format!("no Bambu printer named {id:?}")));
        }
        self.lib.resolve(Kind::Machine, id).ok_or_else(|| invalid(format!("no Bambu printer named {id:?}")))
    }

    fn machine(&self, f: &Flat) -> Option<Machine> {
        let area: Vec<[f64; 2]> = f
            .strings("printable_area")
            .iter()
            .filter_map(|p| {
                let (x, y) = p.split_once('x')?;
                Some([x.parse().ok()?, y.parse().ok()?])
            })
            .collect();
        if area.len() < 3 {
            return None;
        }
        let span = |i: usize| {
            let (lo, hi) =
                area.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
            hi - lo
        };
        let model_name = f.first("printer_model").unwrap_or("").to_string();
        let model = self.lib.model(&model_name);
        let model_str = |k: &str| model.and_then(|m| m.get(k)).and_then(Value::as_str).unwrap_or("");
        let unsupported: Vec<&str> = model_str("not_support_bed_type").split(';').collect();
        let default_plate = model_str("default_bed_type");
        let mut plates: Vec<Plate> = PLATES
            .iter()
            .filter(|(id, _)| !unsupported.contains(id))
            .map(|(id, name)| Plate { id: (*id).into(), name: (*name).into() })
            .collect();
        if let Some(i) = plates.iter().position(|p| p.id == default_plate) {
            let p = plates.remove(i);
            plates.insert(0, p);
        }
        let variants = f.strings("extruder_variant_list");
        Some(Machine {
            id: f.name.clone(),
            name: f.name.clone(),
            vendor: "Bambu Lab".into(),
            model: model_name.trim_start_matches("Bambu Lab ").to_string(),
            nozzle_diameter: num(f, "nozzle_diameter").unwrap_or(0.4),
            nozzle_variants: variants
                .first()
                .map(|v| v.split(',').map(|s| s.trim_start_matches("Direct Drive ").to_string()).collect())
                .unwrap_or_default(),
            nozzle_materials: crate::printer::NOZZLE_MATERIALS.iter().map(|m| m.to_string()).collect(),
            build_volume: [span(0), span(1), num(f, "printable_height").unwrap_or(0.0)],
            printable_area: area,
            plates,
            filament_slots: FILAMENT_SLOTS,
            enclosed: !OPEN_MODELS.contains(&model_name.as_str()),
            max_nozzle_temperature: None,
            layer_height: Range {
                min: num(f, "min_layer_height").unwrap_or(0.08),
                max: num(f, "max_layer_height").unwrap_or(0.28),
            },
            default_process: f.first("default_print_profile").map(str::to_string),
            default_materials: f.strings("default_filament_profile"),
        })
    }

    /// Catalogue values a preset holds for the settings this plugin maps. A key no preset in the
    /// chain sets (no Bambu process preset sets `brim_type`) has Bambu Studio's built-in default,
    /// as Bambu Studio itself does, so every mapped setting has a value.
    fn values(&self, f: &Flat, plate: &str) -> BTreeMap<String, Value> {
        MAPPINGS
            .iter()
            .filter_map(|m| {
                let key = m.keys_for(plate).first()?;
                let v = match f.first(key) {
                    Some(v) => m.parse(v)?,
                    None => m.built_in(key)?,
                };
                Some((m.id.to_string(), v))
            })
            .collect()
    }

    fn default_plate(&self, f: &Flat) -> String {
        self.machine(f).and_then(|m| m.plates.first().map(|p| p.id.clone())).unwrap_or_else(|| PLATES[0].0.into())
    }

    /// The job in Bambu's terms: presets, Bambu keys and objects with their meshes.
    fn recipe(&self, p: &ExportParams, warnings: &mut Vec<String>) -> Answer<(Recipe, Vec<ModelObject>)> {
        let job = &p.job;
        if job.schema != JOB_SCHEMA {
            return Err(invalid(format!("job schema {} isn't one this plugin reads ({JOB_SCHEMA})", job.schema)));
        }
        let mach = self.machine_flat(&job.machine.id)?;
        let plate = job.machine.plate.clone().unwrap_or_else(|| self.default_plate(&mach));
        if !PLATES.iter().any(|(id, _)| *id == plate) {
            return Err(invalid(format!("no Bambu plate named {plate:?}")));
        }
        if let Some(v) = &job.machine.nozzle_variant {
            let variants = self.machine(&mach).map(|m| m.nozzle_variants).unwrap_or_default();
            if !variants.contains(v) {
                return Err(invalid(format!("the {} takes no {v:?} nozzle", job.machine.id)));
            }
        }
        let n = job.machine.slots.len();
        if n == 0 {
            return Err(invalid("the job loads no filament"));
        }
        let mut r = Recipe {
            title: job.title.clone(),
            printer: job.machine.id.clone(),
            process: job.presets.process.clone(),
            bed: Some(plate.clone()),
            plate_name: job.title.clone(),
            filaments: job
                .machine
                .slots
                .iter()
                .map(|s| RecipeFilament { preset: s.material.clone(), colour: s.colour.clone() })
                .collect(),
            nozzle_volume_type: job.machine.nozzle_variant.clone(),
            ..Recipe::default()
        };

        let mut objects = vec![];
        for o in &job.objects {
            let plate = match o.plate {
                None => 0,
                Some(0) => return Err(invalid(format!("{} is on plate 0; plates are numbered from 1", o.name))),
                Some(n) if n > MAX_PLATES => {
                    return Err(invalid(format!(
                        "{} is on plate {n}; Bambu Studio holds at most {MAX_PLATES}",
                        o.name
                    )));
                }
                Some(n) => n as usize - 1,
            };
            if o.slot == 0 || o.slot as usize > n {
                return Err(invalid(format!("{} prints with slot {}, but the job loads {n}", o.name, o.slot)));
            }
            let file = p.files.get(&o.mesh).ok_or_else(|| invalid(format!("no file {:?} for {}", o.mesh, o.name)))?;
            let bytes = file.read().map_err(invalid)?;
            let mesh = crate::stl::read(&bytes).map_err(|e| invalid(format!("{}: {e}", o.name)))?;
            objects.push(ModelObject {
                name: o.name.clone(),
                mesh,
                filament: o.slot,
                plate,
                position: o.position,
                rotation_z: o.rotation_z,
                ..ModelObject::default()
            });
        }
        let object_index = |id: &str| -> Answer<usize> {
            job.objects.iter().position(|o| o.id == id).ok_or_else(|| invalid(format!("no object {id:?} in the job")))
        };

        for c in &job.changes {
            let m =
                find(&c.setting).ok_or_else(|| invalid(format!("Bambu Studio has no setting for {}", c.setting)))?;
            let keys = m.keys_for(&plate);
            if keys.is_empty() {
                warnings.push(format!("{} can't be set on the {plate}; left as the preset has it", c.setting));
                continue;
            }
            let value = m.format(&c.value).map_err(invalid)?;
            for key in keys {
                let d = self.dict.get(key).ok_or_else(|| invalid(format!("unknown Bambu key {key}")))?;
                let preset = d.preset.as_deref().unwrap_or("process");
                match &c.scope {
                    Scope::Global => match preset {
                        "filament" => {
                            for slot in 1..=n {
                                r.filament_changes
                                    .entry(slot.to_string())
                                    .or_default()
                                    .insert(key.to_string(), value.clone());
                            }
                        }
                        "printer" => {
                            r.printer_changes.insert(key.to_string(), value.clone());
                        }
                        _ => {
                            r.process_changes.insert(key.to_string(), value.clone());
                        }
                    },
                    Scope::Slot { slot } => {
                        if preset != "filament" {
                            return Err(invalid(format!(
                                "{} is not a filament setting, so it can't be set per slot",
                                c.setting
                            )));
                        }
                        if *slot == 0 || *slot as usize > n {
                            return Err(invalid(format!("there is no filament slot {slot}")));
                        }
                        r.filament_changes.entry(slot.to_string()).or_default().insert(key.to_string(), value.clone());
                    }
                    Scope::Object { object } => {
                        if !d.per_object() {
                            return Err(invalid(format!("{} can't be set per object in Bambu Studio", c.setting)));
                        }
                        objects[object_index(object)?].overrides.insert(key.to_string(), value.clone());
                    }
                    Scope::HeightRange { object, min_z, max_z } => {
                        if !d.per_object() {
                            return Err(invalid(format!(
                                "{} can't be set per height range in Bambu Studio",
                                c.setting
                            )));
                        }
                        if !(min_z < max_z && *min_z >= 0.0) {
                            return Err(invalid(format!("bad height range {min_z}–{max_z}")));
                        }
                        let o = &mut objects[object_index(object)?];
                        let range = match o.height_ranges.iter().position(|h| h.min_z == *min_z && h.max_z == *max_z) {
                            Some(i) => &mut o.height_ranges[i],
                            None => {
                                o.height_ranges.push(HeightRange {
                                    min_z: *min_z,
                                    max_z: *max_z,
                                    options: BTreeMap::new(),
                                });
                                o.height_ranges.last_mut().expect("just pushed")
                            }
                        };
                        range.options.insert(key.to_string(), value.clone());
                    }
                }
            }
        }
        r.plates = threemf::plate_count(&objects);
        Ok((r, objects))
    }
}

impl Plugin for Bambu {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "bambu".into(),
            name: "Bambu Lab".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            licence: "AGPL-3.0-only".into(),
            source: crate::SOURCE.into(),
            protocols: vec![PROTOCOL_VERSION],
            capabilities: vec![
                Capability::Machines,
                Capability::Presets,
                Capability::SettingMap,
                Capability::Purge,
                Capability::Export,
            ]
            .into_iter()
            .chain(self.loaded.is_none().then_some(Capability::Discovery))
            .collect(),
            export_formats: vec![ExportFormat {
                id: EXPORT_FORMAT.into(),
                name: "Bambu Studio project".into(),
                extension: "3mf".into(),
            }],
            slicers: vec![slicer::bambu_studio(EXPORT_FORMAT)],
            // The web build keeps its presets in packs: a host may supply them (`presetPack`,
            // `addPresetPack`), and the worker fetches any it hasn't been given.
            preset_packs: self.loaded.is_some().then_some(PresetPacks { fetches: true }),
            // `export` writes each object to the plate its `plate` names (FORMAT.md, "Plates").
            multi_plate: true,
            // Natively the plugin reads a printer over its local network with the access code
            // (spec/printer.md); a browser can't open the connection.
            printer_state: self.loaded.is_none().then(|| PrinterStateSupport { access: vec![access_code()] }),
            // Natively it answers `artwork` with Bambu Studio's picture of each model.
            artwork: cfg!(not(target_arch = "wasm32")) && self.loaded.is_none(),
        }
    }

    fn preset_pack(&mut self, p: MachineParams) -> Answer<PresetPackResult> {
        self.machine_flat(&p.machine)?;
        Ok(PresetPackResult {
            needed: self.missing_family(&p.machine).map(|family| PackRef {
                id: packs::pack_id(&family),
                path: packs::published_path(&family),
                bytes: None,
            }),
        })
    }

    fn add_preset_pack(&mut self, p: AddPresetPackParams) -> Answer<Empty> {
        if self.loaded.is_none() {
            return Err(invalid("this build carries every preset and takes no packs"));
        }
        let family = self
            .lib
            .families()
            .into_keys()
            .find(|f| packs::pack_id(f) == p.id)
            .ok_or_else(|| invalid(format!("{:?} isn't a preset pack of this plugin's release", p.id)))?;
        let bytes = p.file.read().map_err(invalid)?;
        let pack = Pack::read(&bytes).map_err(invalid)?;
        if pack.family != family {
            return Err(invalid(format!("pack {} holds the {}, not the {family}", p.id, pack.family)));
        }
        self.add_pack(&bytes).map_err(invalid)?;
        Ok(Empty {})
    }

    fn machines(&mut self) -> Answer<MachinesResult> {
        let machines = self
            .lib
            .machine_names()
            .iter()
            .filter_map(|n| self.lib.resolve(Kind::Machine, n))
            .filter_map(|f| self.machine(&f))
            .collect();
        Ok(MachinesResult { machines })
    }

    fn presets(&mut self, p: PresetsParams) -> Answer<PresetsResult> {
        let mach = self.machine_flat(&p.machine)?;
        self.need_presets(&p.machine)?;
        let plate = match p.plate {
            Some(plate) => {
                let plates = self.machine(&mach).map(|m| m.plates).unwrap_or_default();
                if !plates.iter().any(|x| x.id == plate) {
                    return Err(invalid(format!("the {} takes no {plate:?}", p.machine)));
                }
                plate
            }
            None => self.default_plate(&mach),
        };
        let process = self
            .lib
            .compatible(Kind::Process, &p.machine)
            .iter()
            .map(|f| ProcessPreset { id: f.name.clone(), name: display_name(&f.name), values: self.values(f, &plate) })
            .collect();
        let materials = self
            .lib
            .compatible(Kind::Filament, &p.machine)
            .iter()
            .map(|f| MaterialPreset {
                id: f.name.clone(),
                name: display_name(&f.name),
                material: f.first("filament_type").unwrap_or("").to_string(),
                vendor: f.first("filament_vendor").unwrap_or("").to_string(),
                filament_id: f.values.get("filament_id").and_then(crate::profiles::first_str).map(str::to_string),
                support: f.first("filament_is_support") == Some("1"),
                nozzle_temperature: match (
                    num(f, "nozzle_temperature_range_low"),
                    num(f, "nozzle_temperature_range_high"),
                ) {
                    (Some(lo), Some(hi)) => Some([lo, hi]),
                    _ => None,
                },
                values: self.values(f, &plate),
            })
            .collect();
        Ok(PresetsResult { process, materials })
    }

    fn setting_map(&mut self, p: MachineParams) -> Answer<SettingMapResult> {
        self.machine_flat(&p.machine)?;
        let settings = MAPPINGS
            .iter()
            .map(|m| {
                let keys: Vec<String> = if m.plate_keys.is_empty() {
                    m.keys.iter().map(|k| k.to_string()).collect()
                } else {
                    m.plate_keys.iter().flat_map(|(_, k)| k.iter().map(|k| k.to_string())).collect()
                };
                let d = keys.first().and_then(|k| self.dict.get(k));
                let mut scopes = vec!["global".to_string()];
                if d.and_then(|d| d.preset.as_deref()) == Some("filament") {
                    scopes.push("slot".into());
                }
                if d.is_some_and(|d| d.per_object()) {
                    scopes.extend(["object".into(), "heightRange".into()]);
                }
                SettingMapping {
                    id: m.id.into(),
                    keys,
                    scopes,
                    options: None,
                    note: (!m.plate_keys.is_empty()).then(|| "the key depends on the build plate".into()),
                }
            })
            .collect();
        Ok(SettingMapResult { settings })
    }

    fn purge(&mut self, p: PurgeParams) -> Answer<PurgeResult> {
        let r = Recipe {
            printer: p.machine.clone(),
            process: String::new(),
            filaments: p
                .slots
                .iter()
                .map(|s| RecipeFilament { preset: s.material.clone(), colour: s.colour.clone() })
                .collect(),
            ..Recipe::default()
        };
        self.machine_flat(&p.machine)?;
        self.need_presets(&p.machine)?;
        let machine = self.lib.resolve(Kind::Machine, &p.machine).expect("checked");
        let filaments = r
            .filaments
            .iter()
            .map(|f| {
                self.lib
                    .resolve(Kind::Filament, &f.preset)
                    .ok_or_else(|| invalid(format!("no filament preset {:?}", f.preset)))
            })
            .collect::<Answer<Vec<_>>>()?;
        let presets = Presets { machine: machine.clone(), process: machine, filaments };
        let flat = project::auto_purge(&self.flush, &presets, &r);
        let n = p.slots.len();
        let matrix =
            (0..n).map(|i| flat[i * n..(i + 1) * n].iter().map(|v| v.parse().unwrap_or(0.0)).collect()).collect();
        Ok(PurgeResult { matrix })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn discover(&mut self, p: DiscoverParams) -> Answer<DiscoverResult> {
        if self.loaded.is_some() {
            return Err((ErrorCode::UnsupportedMethod, "a plugin in a browser can't listen for printers".into()));
        }
        // Printers announce every few seconds; four catches each at least once.
        let timeout = std::time::Duration::from_millis(u64::from(p.timeout_ms.unwrap_or(4000).min(30_000)));
        let heard = discovery::listen(timeout)
            .map_err(|e| (ErrorCode::Internal, format!("couldn't listen for printers on the network: {e}")))?;
        Ok(DiscoverResult { printers: heard.into_iter().map(|a| self.printer(a)).collect() })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn artwork(&mut self, p: ArtworkParams) -> Answer<ArtworkResult> {
        if self.loaded.is_some() {
            return Err((ErrorCode::UnsupportedMethod, "the web build carries no printer pictures".into()));
        }
        if self.lib.model(&format!("Bambu Lab {}", p.machine_model)).is_none() {
            return Err(invalid(format!("no printer model {}", p.machine_model)));
        }
        let picture = crate::artwork::cover(&p.machine_model).map(|png| Picture {
            image: FileRef::inline(png),
            media_type: "image/png".into(),
            monochrome: false,
        });
        // The mark is one colour (dark grey): a host draws it in its own text colour.
        let logo = Picture {
            image: FileRef::inline(crate::artwork::LOGO),
            media_type: "image/svg+xml".into(),
            monochrome: true,
        };
        Ok(ArtworkResult { picture, logo: Some(logo) })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn printer_state(&mut self, p: PrinterStateParams) -> Answer<PrinterStateResult> {
        if self.loaded.is_some() {
            return Err((ErrorCode::UnsupportedMethod, "a plugin in a browser can't connect to a printer".into()));
        }
        let code = p.access.get(ACCESS_CODE).map(|s| s.expose().trim()).unwrap_or("");
        if code.is_empty() {
            return Ok(PrinterStateResult {
                status: ReadStatus::AccessRequired,
                message: Some("Enter the printer's access code.".into()),
                state: None,
            });
        }
        let timeout = std::time::Duration::from_millis(u64::from(p.timeout_ms.unwrap_or(8000).clamp(100, 30_000)));
        let report = match mqtt::read(&p.printer.address, &p.printer.id, code, timeout) {
            Ok(report) => report,
            Err(e) => return Ok(e.into_result()),
        };
        Ok(PrinterStateResult { status: ReadStatus::Ok, message: None, state: Some(self.reading(&report, &p.printer)) })
    }

    fn export(&mut self, p: ExportParams) -> Answer<ExportResult> {
        if p.format != EXPORT_FORMAT {
            return Err(invalid(format!("this plugin writes {EXPORT_FORMAT}, not {}", p.format)));
        }
        let mut warnings = vec![];
        self.machine_flat(&p.job.machine.id)?;
        self.need_presets(&p.job.machine.id)?;
        let (recipe, objects) = self.recipe(&p, &mut warnings)?;
        let presets = Presets::load(&self.lib, &recipe).map_err(|e| invalid(e.to_string()))?;
        // The host passes the installed slicer's version as it read it; only a Bambu Studio
        // version is written into the project.
        let version = match p.slicer_version.as_deref() {
            Some(v) if slicer::is_version(v) => v.to_string(),
            Some(v) => {
                warnings.push(format!(
                    "{v:?} isn't a Bambu Studio version; the file is written for Bambu Studio {BUNDLED_VERSION}"
                ));
                BUNDLED_VERSION.to_string()
            }
            None => BUNDLED_VERSION.to_string(),
        };
        if version != BUNDLED_VERSION {
            warnings.push(format!(
                "presets are from Bambu Studio {BUNDLED_VERSION}; the file is written for {version}, which may reset settings it changed"
            ));
        }
        let settings = project::build_settings(&presets, self.dict, &recipe, Purge::Auto(&self.flush), &version)
            .map_err(|e| invalid(e.to_string()))?;
        let bytes = threemf::write(&threemf::ProjectFile {
            title: &recipe.title,
            plate_name: &recipe.plate_name,
            version: &version,
            settings: &settings,
            objects: &objects,
            date: &today(),
        })
        .map_err(|e| (ErrorCode::Internal, e.to_string()))?;
        let file = match &p.output {
            Some(path) => {
                std::fs::write(path, &bytes).map_err(|e| (ErrorCode::Internal, format!("{path}: {e}")))?;
                FileRef::path(path.clone())
            }
            None => FileRef::inline(&bytes),
        };
        Ok(ExportResult { file, warnings })
    }
}

/// The access code's field id.
const ACCESS_CODE: &str = "accessCode";

/// What a host asks for before reading a Bambu printer.
fn access_code() -> AccessField {
    AccessField {
        id: ACCESS_CODE.into(),
        label: "Access code".into(),
        hint: Some("Shown on the printer's screen in its network or LAN settings.".into()),
        secret: true,
    }
}

impl Bambu {
    /// A status report as the protocol's reading: the machine matching the printer's model and
    /// nozzle, and each tray matched to that machine's material presets.
    pub fn reading(&self, report: &Value, target: &PrinterTarget) -> PrinterState {
        let nozzles = crate::printer::nozzles(report);
        let diameter = nozzles.first().and_then(|n| n.diameter);
        let machine = target.model.as_deref().zip(diameter).and_then(|(model, d)| {
            self.lib
                .machine_names()
                .iter()
                .filter_map(|n| self.lib.resolve(Kind::Machine, n))
                .filter_map(|f| self.machine(&f))
                .find(|m| m.model == model && (m.nozzle_diameter - d).abs() < 1e-6)
                .map(|m| m.id)
        });
        let candidates: Vec<crate::printer::Candidate> = machine
            .as_deref()
            .filter(|m| self.need_presets(m).is_ok())
            .map(|m| {
                self.lib
                    .compatible(Kind::Filament, m)
                    .iter()
                    .map(|f| crate::printer::Candidate {
                        id: f.name.clone(),
                        filament_id: f
                            .values
                            .get("filament_id")
                            .and_then(crate::profiles::first_str)
                            .map(str::to_string),
                        material: f.first("filament_type").unwrap_or("").to_string(),
                        vendor: f.first("filament_vendor").unwrap_or("").to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        crate::printer::translate(report, machine, &candidates)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Bambu {
    /// A heard announcement as the protocol's printer, with the model named as `machines` names it.
    pub fn printer(&self, a: discovery::Announcement) -> DiscoveredPrinter {
        let mut notes = vec![];
        if a.connect.as_deref() == Some("lan") {
            notes.push("LAN only".to_string());
        }
        let account = a.bind.as_deref() == Some("occupied");
        if account {
            notes.push("Bound to a Bambu account".to_string());
        }
        DiscoveredPrinter {
            id: a.serial,
            name: a.name,
            model: self.lib.model_for_id(&a.model_id).map(|m| m.trim_start_matches("Bambu Lab ").to_string()),
            reported_model: a.model_id,
            address: a.address,
            notes,
            account,
            access: None,
        }
    }
}

/// Today's date (UTC) as `YYYY-MM-DD`.
pub fn today() -> String {
    let days = crate::platform::days_since_epoch();
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
