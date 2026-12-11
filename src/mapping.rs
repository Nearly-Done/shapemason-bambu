//! Shape Setter catalogue settings onto Bambu Studio keys: which keys each writes, how its value is
//! written, and back again for reading preset values.

use serde_json::Value;

#[derive(Debug, Clone, Copy)]
pub enum ValueKind {
    Int,
    Float,
    /// A number written with `%` (`25` → `25%`).
    Percent,
    /// `true`/`false` written `1`/`0`.
    Bool,
    /// Catalogue value → Bambu value.
    Choice(&'static [(&'static str, &'static str)]),
}

#[derive(Debug, Clone, Copy)]
pub struct Mapping {
    pub id: &'static str,
    /// The Bambu keys it writes, all with the same value. Empty for `plate_keys` settings.
    pub keys: &'static [&'static str],
    pub kind: ValueKind,
    /// The keys depend on the build plate (bed temperature): plate id → keys.
    pub plate_keys: &'static [(&'static str, &'static [&'static str])],
}

const fn m(id: &'static str, keys: &'static [&'static str], kind: ValueKind) -> Mapping {
    Mapping { id, keys, kind, plate_keys: &[] }
}

pub static MAPPINGS: &[Mapping] = &[
    m("quality.layerHeight", &["layer_height"], ValueKind::Float),
    m("quality.firstLayerHeight", &["initial_layer_print_height"], ValueKind::Float),
    m("walls.count", &["wall_loops"], ValueKind::Int),
    m("shells.top", &["top_shell_layers"], ValueKind::Int),
    m("shells.bottom", &["bottom_shell_layers"], ValueKind::Int),
    // Bambu Studio's infill density control writes all three.
    m(
        "infill.density",
        &["sparse_infill_density", "skin_infill_density", "skeleton_infill_density"],
        ValueKind::Percent,
    ),
    m(
        "infill.pattern",
        &["sparse_infill_pattern"],
        ValueKind::Choice(&[
            ("grid", "grid"),
            ("gyroid", "gyroid"),
            ("honeycomb", "honeycomb"),
            ("cubic", "cubic"),
            ("adaptiveCubic", "adaptivecubic"),
            ("rectilinear", "zig-zag"),
            ("lines", "line"),
            ("triangles", "triangles"),
            ("lightning", "lightning"),
            ("concentric", "concentric"),
        ]),
    ),
    m("supports.enabled", &["enable_support"], ValueKind::Bool),
    m("supports.style", &["support_type"], ValueKind::Choice(&[("normal", "normal(auto)"), ("tree", "tree(auto)")])),
    m("supports.angle", &["support_threshold_angle"], ValueKind::Int),
    m(
        "adhesion.brim",
        &["brim_type"],
        ValueKind::Choice(&[
            ("auto", "auto_brim"),
            ("none", "no_brim"),
            ("outer", "outer_only"),
            ("outerAndInner", "outer_and_inner"),
        ]),
    ),
    m("adhesion.brimWidth", &["brim_width"], ValueKind::Float),
    m(
        "surface.ironing",
        &["ironing_type"],
        ValueKind::Choice(&[("off", "no ironing"), ("top", "top"), ("topmost", "topmost"), ("allSolid", "solid")]),
    ),
    m(
        "surface.seam",
        &["seam_position"],
        ValueKind::Choice(&[("aligned", "aligned"), ("nearest", "nearest"), ("back", "back"), ("random", "random")]),
    ),
    m("material.nozzleTemperature", &["nozzle_temperature"], ValueKind::Int),
    Mapping {
        id: "material.bedTemperature",
        keys: &[],
        kind: ValueKind::Int,
        plate_keys: &[
            ("Cool Plate", &["cool_plate_temp", "cool_plate_temp_initial_layer"]),
            ("Engineering Plate", &["eng_plate_temp", "eng_plate_temp_initial_layer"]),
            ("High Temp Plate", &["hot_plate_temp", "hot_plate_temp_initial_layer"]),
            ("Textured PEI Plate", &["textured_plate_temp", "textured_plate_temp_initial_layer"]),
            ("Supertack Plate", &["supertack_plate_temp", "supertack_plate_temp_initial_layer"]),
        ],
    },
    m("print.sequence", &["print_sequence"], ValueKind::Choice(&[("byLayer", "by layer"), ("byObject", "by object")])),
];

pub fn find(id: &str) -> Option<&'static Mapping> {
    MAPPINGS.iter().find(|m| m.id == id)
}

impl Mapping {
    /// The keys it writes on this plate.
    pub fn keys_for(&self, plate: &str) -> &'static [&'static str] {
        if self.plate_keys.is_empty() {
            self.keys
        } else {
            self.plate_keys.iter().find(|(p, _)| *p == plate).map(|(_, k)| *k).unwrap_or(&[])
        }
    }

    /// A catalogue value written as Bambu writes it.
    pub fn format(&self, v: &Value) -> Result<String, String> {
        let bad = || format!("{} can't be {v}", self.id);
        let num = || v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim_end_matches('%').parse().ok()));
        Ok(match self.kind {
            ValueKind::Int => {
                let f = num().ok_or_else(bad)?;
                if f.fract() != 0.0 {
                    return Err(bad());
                }
                format!("{}", f as i64)
            }
            ValueKind::Float => crate::dictionary::python_float(num().ok_or_else(bad)?),
            ValueKind::Percent => format!("{}%", crate::dictionary::python_float(num().ok_or_else(bad)?)),
            ValueKind::Bool => match v {
                Value::Bool(b) => if *b { "1" } else { "0" }.into(),
                _ => return Err(bad()),
            },
            ValueKind::Choice(options) => {
                let s = v.as_str().ok_or_else(bad)?;
                options.iter().find(|(c, _)| *c == s).map(|(_, b)| b.to_string()).ok_or_else(bad)?
            }
        })
    }

    /// What Bambu Studio uses for `key` when no preset sets it (its built-in default), read as a
    /// catalogue value. A choice's default is a C++ enum name (`btAutoBrim`,
    /// `PrintSequence::ByLayer`), matched to the option it names (`auto_brim`, `by_layer`).
    pub fn built_in(&self, key: &str) -> Option<Value> {
        let raw = crate::dictionary::Dictionary::bundled().get(key)?.cpp_default();
        if raw.is_empty() {
            return None;
        }
        if let Some(v) = self.parse(&raw) {
            return Some(v);
        }
        let ValueKind::Choice(options) = self.kind else { return None };
        let name = raw.rsplit("::").next().unwrap_or(&raw);
        let name = name.trim_start_matches(|c: char| c.is_ascii_lowercase());
        let squash = |s: &str| s.replace(['_', ' '], "").to_ascii_lowercase();
        let name = squash(name);
        options.iter().find(|(_, b)| !name.is_empty() && squash(b) == name).map(|(c, _)| Value::String((*c).into()))
    }

    /// A Bambu value read back as a catalogue value. `None` when it has no catalogue form.
    pub fn parse(&self, bambu: &str) -> Option<Value> {
        let num = || bambu.trim_end_matches('%').parse::<f64>().ok();
        match self.kind {
            ValueKind::Int => num().map(|f| Value::from(f as i64)),
            ValueKind::Float | ValueKind::Percent => num().map(Value::from),
            ValueKind::Bool => Some(Value::Bool(bambu == "1" || bambu == "true")),
            ValueKind::Choice(options) => {
                options.iter().find(|(_, b)| *b == bambu).map(|(c, _)| Value::String((*c).into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::Dictionary;

    #[test]
    fn every_key_is_a_bambu_setting() {
        let d = Dictionary::bundled();
        for m in MAPPINGS {
            for k in m.keys.iter().chain(m.plate_keys.iter().flat_map(|(_, k)| k.iter())) {
                assert!(d.contains(k), "{} → {k}", m.id);
            }
        }
    }

    #[test]
    fn built_in_defaults_read_as_catalogue_values() {
        let v = |id: &str, key: &str| find(id).unwrap().built_in(key);
        assert_eq!(v("adhesion.brim", "brim_type"), Some(Value::from("auto")));
        assert_eq!(v("print.sequence", "print_sequence"), Some(Value::from("byLayer")));
        assert_eq!(v("surface.ironing", "ironing_type"), Some(Value::from("off")));
        assert_eq!(v("surface.seam", "seam_position"), Some(Value::from("aligned")));
        assert_eq!(v("supports.enabled", "enable_support"), Some(Value::Bool(false)));
    }

    #[test]
    fn formats_and_parses() {
        let density = find("infill.density").unwrap();
        assert_eq!(density.format(&Value::from(25)).unwrap(), "25%");
        assert_eq!(density.parse("15%"), Some(Value::from(15.0)));
        let supports = find("supports.enabled").unwrap();
        assert_eq!(supports.format(&Value::Bool(true)).unwrap(), "1");
        let brim = find("adhesion.brim").unwrap();
        assert_eq!(brim.format(&Value::from("none")).unwrap(), "no_brim");
        assert!(brim.format(&Value::from("sideways")).is_err());
        assert!(find("walls.count").unwrap().format(&Value::from(2.5)).is_err());
    }
}
