//! Write a Bambu Studio project 3MF: geometry, placement, per-model and height-range overrides,
//! and the project settings. Port of `write` and `model_xml` in `tools/make_scratch_3mf.py`, with
//! real meshes and height ranges added.
//!
//! What makes Bambu Studio treat the file as a project (FORMAT.md): `Application` in
//! `3D/3dmodel.model` starting `BambuStudio-`; mesh objects wrapped in component objects; names,
//! filaments and overrides in `Metadata/model_settings.config`; height ranges in
//! `Metadata/layer_config_ranges.xml`, where a model's `<object>` id is its 1-based position; one
//! `<plate>` per plate, each listing its models' instances, with the models placed on their
//! plate in the grid Bambu Studio lays plates out in.

use std::collections::BTreeMap;
use std::fmt::Write as _;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Cursor, Write};

use serde_json::{Map, Value};

/// A triangle mesh in mm, triangles counter-clockwise seen from outside.
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

impl Mesh {
    /// Low and high corners of the bounding box.
    pub fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in &self.vertices {
            for i in 0..3 {
                lo[i] = lo[i].min(v[i]);
                hi[i] = hi[i].max(v[i]);
            }
        }
        if self.vertices.is_empty() { ([0.0; 3], [0.0; 3]) } else { (lo, hi) }
    }
}

#[derive(Debug, Clone, Default)]
/// A model to print: one Bambu Studio object (a mesh object in a component object).
pub struct Model {
    pub name: String,
    pub mesh: Mesh,
    /// Filament slot from 1.
    pub filament: u32,
    /// Bambu keys set on this model only.
    pub overrides: BTreeMap<String, String>,
    /// Which plate of the project it goes on, from 0 (Bambu Studio's plate 1).
    pub plate: usize,
    /// Centre on its plate's bed, in the plate's own coordinates; `None` lays the plate's
    /// unpositioned models out in a row across its middle.
    pub position: Option<[f64; 2]>,
    /// Degrees about Z.
    pub rotation_z: f64,
    pub height_ranges: Vec<HeightRange>,
}

#[derive(Debug, Clone, Default)]
pub struct HeightRange {
    pub min_z: f64,
    pub max_z: f64,
    pub options: BTreeMap<String, String>,
}

pub struct ProjectFile<'a> {
    pub title: &'a str,
    pub plate_name: &'a str,
    /// Bambu Studio's version, `02.09.02.62`.
    pub version: &'a str,
    pub settings: &'a Map<String, Value>,
    pub models: &'a [Model],
    /// `2025-12-08`, for the file's dates.
    pub date: &'a str,
}

/// XML-escape text for an attribute or element.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// A number as C's `%.6g` writes it (Python's `f"{v:.6g}"`).
pub fn g6(v: f64) -> String {
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    if !v.is_finite() {
        return format!("{v}");
    }
    let sci = format!("{v:.5e}"); // d.ddddde±x, rounded to 6 significant digits
    let (mantissa, exp) = sci.split_once('e').expect("exponent");
    let exp: i32 = exp.parse().expect("exponent digits");
    if !(-4..6).contains(&exp) {
        let m = mantissa.trim_end_matches('0').trim_end_matches('.');
        format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        let s = format!("{v:.*}", (5 - exp) as usize);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    }
}

/// The bed's centre from the printer's `printable_area` (`"0x0","256x0",…`).
pub fn bed_centre(settings: &Map<String, Value>) -> [f64; 2] {
    let (lo, hi) = bed_bounds(settings);
    [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]
}

/// Where plate `index` (from 0) of `plates` sits in the project, from the first plate's origin:
/// as Bambu Studio lays plates out (`PartPlateList::compute_origin`), in a grid `ceil(√plates)`
/// across, a fifth of a plate apart, growing to the right and then towards -Y. The plate's size is
/// the bed's (`printable_area`).
pub fn plate_origin(settings: &Map<String, Value>, index: usize, plates: usize) -> [f64; 2] {
    let (lo, hi) = bed_bounds(settings);
    let (width, depth) = (hi[0] - lo[0], hi[1] - lo[1]);
    let cols = (plates as f64).sqrt().ceil().max(1.0) as usize;
    let (col, row) = (index % cols, index / cols);
    let at = |n: usize, size: f64| n as f64 * size * 1.2;
    [at(col, width), if row == 0 { 0.0 } else { -at(row, depth) }]
}

/// The low and high corners of `printable_area`; a 256 mm bed when it has none.
fn bed_bounds(settings: &Map<String, Value>) -> ([f64; 2], [f64; 2]) {
    let pts: Vec<[f64; 2]> = match settings.get("printable_area") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|p| {
                let (x, y) = p.as_str()?.split_once('x')?;
                Some([x.parse().ok()?, y.parse().ok()?])
            })
            .collect(),
        _ => vec![],
    };
    if pts.is_empty() {
        return ([0.0; 2], [256.0; 2]);
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &pts {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo, hi)
}

/// The build item transform (3MF's row-vector 3×4) that turns the model about its own centre and
/// sets it down on the bed at `centre`.
fn placement(mesh: &Mesh, centre: [f64; 2], rotation_z: f64) -> [f64; 12] {
    let (lo, hi) = mesh.bounds();
    let (bx, by) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
    let (s, c) = rotation_z.to_radians().sin_cos();
    let (s, c) = if rotation_z == 0.0 { (0.0, 1.0) } else { (s, c) };
    let tx = centre[0] - (c * bx - s * by);
    let ty = centre[1] - (s * bx + c * by);
    let neg = |v: f64| if v == 0.0 { 0.0 } else { -v };
    [c, s, 0.0, neg(s), c, 0.0, 0.0, 0.0, 1.0, tx, ty, neg(lo[2])]
}

/// How many plates the project has: one more than the highest plate a model is on, and at
/// least one.
pub fn plate_count(models: &[Model]) -> usize {
    models.iter().map(|o| o.plate + 1).max().unwrap_or(1)
}

/// Each model's centre in the project: its own position, or its place in a row of its plate's
/// unpositioned models across the middle of the plate, then moved to its plate (`plate_origin`).
fn centres(p: &ProjectFile, plates: usize) -> Vec<[f64; 2]> {
    let centre = bed_centre(p.settings);
    let width = |o: &Model| {
        let (lo, hi) = o.mesh.bounds();
        hi[0] - lo[0]
    };
    let gap = 10.0;
    let mut out = vec![[0.0; 2]; p.models.len()];
    for plate in 0..plates {
        let origin = plate_origin(p.settings, plate, plates);
        let on: Vec<usize> = (0..p.models.len()).filter(|&i| p.models[i].plate == plate).collect();
        let row: Vec<usize> = on.iter().copied().filter(|&i| p.models[i].position.is_none()).collect();
        let total = row.iter().map(|&i| width(&p.models[i])).sum::<f64>() + gap * row.len().saturating_sub(1) as f64;
        let mut x = centre[0] - total / 2.0;
        for &i in &on {
            let o = &p.models[i];
            let local = match o.position {
                Some(at) => at,
                None => {
                    let w = width(o);
                    x += w + gap;
                    [x - gap - w / 2.0, centre[1]]
                }
            };
            out[i] = [local[0] + origin[0], local[1] + origin[1]];
        }
    }
    out
}

/// The project 3MF's bytes.
pub fn write(p: &ProjectFile) -> std::io::Result<Vec<u8>> {
    let plates = plate_count(p.models);
    let centres = centres(p, plates);

    let (mut res, mut build, mut meta) = (String::new(), String::new(), String::new());
    let mut inst = vec![String::new(); plates];
    let mut ranges = String::new();
    for (index, (o, centre)) in p.models.iter().zip(&centres).enumerate() {
        let (mid, wid) = (2 * index + 1, 2 * index + 2);
        let _ = write!(res, "  <object id=\"{mid}\" type=\"model\">\n   <mesh>\n    <vertices>\n");
        for v in &o.mesh.vertices {
            let _ = writeln!(res, "     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", g6(v[0]), g6(v[1]), g6(v[2]));
        }
        res.push_str("    </vertices>\n    <triangles>\n");
        for t in &o.mesh.triangles {
            let _ = writeln!(res, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0], t[1], t[2]);
        }
        res.push_str("    </triangles>\n   </mesh>\n  </object>\n");
        let _ = write!(
            res,
            "  <object id=\"{wid}\" type=\"model\">\n   <components>\n    <component objectid=\"{mid}\" transform=\"1 0 0 0 1 0 0 0 1 0 0 0\"/>\n   </components>\n  </object>\n"
        );
        let t = placement(&o.mesh, *centre, o.rotation_z);
        let t: Vec<String> = t.iter().map(|v| g6(*v)).collect();
        let _ = writeln!(build, "  <item objectid=\"{wid}\" transform=\"{}\" printable=\"1\"/>", t.join(" "));

        let name = escape(&o.name);
        let faces = o.mesh.triangles.len();
        let _ = write!(
            meta,
            "  <object id=\"{wid}\">\n    <metadata key=\"name\" value=\"{name}\"/>\n    <metadata key=\"extruder\" value=\"{}\"/>\n",
            o.filament
        );
        for (k, v) in &o.overrides {
            let _ = writeln!(meta, "    <metadata key=\"{}\" value=\"{}\"/>", escape(k), escape(v));
        }
        let _ = write!(
            meta,
            "    <metadata face_count=\"{faces}\"/>\n    <part id=\"{mid}\" subtype=\"normal_part\" uuid=\"{}\">\n      <metadata key=\"name\" value=\"{name}\"/>\n      <metadata key=\"matrix\" value=\"1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1\"/>\n      <mesh_stat face_count=\"{faces}\" edges_fixed=\"0\" degenerate_facets=\"0\" facets_removed=\"0\" facets_reversed=\"0\" backwards_edges=\"0\"/>\n    </part>\n  </object>\n",
            crate::platform::new_uuid()
        );
        let _ = write!(
            inst[o.plate],
            "    <model_instance>\n      <metadata key=\"object_id\" value=\"{wid}\"/>\n      <metadata key=\"instance_id\" value=\"0\"/>\n    </model_instance>\n"
        );
        if !o.height_ranges.is_empty() {
            // The id here is the model's 1-based position, not its model_settings id.
            let _ = writeln!(ranges, " <object id=\"{}\">", index + 1);
            for r in &o.height_ranges {
                let _ = writeln!(ranges, "  <range min_z=\"{}\" max_z=\"{}\">", g6(r.min_z), g6(r.max_z));
                for (k, v) in &r.options {
                    let _ = writeln!(ranges, "   <option opt_key=\"{}\">{}</option>", escape(k), escape(v));
                }
                ranges.push_str("  </range>\n");
            }
            ranges.push_str(" </object>\n");
        }
    }

    let v = p.version;
    let model = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\" xmlns:BambuStudio=\"http://schemas.bambulab.com/package/2021\">\n <metadata name=\"Application\">BambuStudio-{v}</metadata>\n <metadata name=\"BambuStudio:3mfVersion\">1</metadata>\n <metadata name=\"CreationDate\">{d}</metadata>\n <metadata name=\"ModificationDate\">{d}</metadata>\n <metadata name=\"Title\">{t}</metadata>\n <resources>\n{res} </resources>\n <build>\n{build} </build>\n</model>\n",
        d = p.date,
        t = escape(p.title)
    );
    // One plate per number, each with the same settings as the first and its own models.
    let mut plate = String::new();
    for (i, inst) in inst.iter().enumerate() {
        let _ = write!(
            plate,
            "  <plate>\n    <metadata key=\"plater_id\" value=\"{}\"/>\n    <metadata key=\"plater_name\" value=\"{}\"/>\n    <metadata key=\"locked\" value=\"false\"/>\n    <metadata key=\"filament_map_mode\" value=\"Auto For Flush\"/>\n{inst}  </plate>\n",
            i + 1,
            escape(p.plate_name)
        );
    }
    let model_settings = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n{meta}{plate}</config>\n");

    let mut files: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n <Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n <Default Extension=\"png\" ContentType=\"image/png\"/>\n <Default Extension=\"gcode\" ContentType=\"text/x.gcode\"/>\n</Types>\n".into()),
        ("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n <Relationship Target=\"/3D/3dmodel.model\" Id=\"rel-1\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n</Relationships>\n".into()),
        ("3D/3dmodel.model", model),
        ("Metadata/project_settings.config", settings_json(p.settings)),
        ("Metadata/model_settings.config", model_settings),
    ];
    if !ranges.is_empty() {
        files.push((
            "Metadata/layer_config_ranges.xml",
            format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<objects>\n{ranges}</objects>\n"),
        ));
    }
    files.push((
        "Metadata/slice_info.config",
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n  <header>\n    <header_item key=\"X-BBL-Client-Type\" value=\"slicer\"/>\n    <header_item key=\"X-BBL-Client-Version\" value=\"{v}\"/>\n  </header>\n</config>\n"),
    ));

    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, text) in files {
            zip.start_file(name, opts).map_err(std::io::Error::other)?;
            zip.write_all(text.as_bytes())?;
        }
        Ok(zip.finish().map_err(std::io::Error::other)?.into_inner())
    }
    // The same entries, through the web build's own writer (src/zipwrite.rs).
    #[cfg(target_arch = "wasm32")]
    {
        let entries: Vec<(&str, &[u8])> = files.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
        crate::zipwrite::deflated(&entries)
    }
}

/// `project_settings.config` as Bambu writes it: JSON with four-space indents.
pub fn settings_json(s: &Map<String, Value>) -> String {
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    serde::Serialize::serialize(s, &mut ser).expect("settings serialise");
    String::from_utf8(out).expect("utf-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g6_matches_c() {
        for (v, s) in [
            (0.0, "0"),
            (15.0, "15"),
            (128.0, "128"),
            (14.992_772_737_723_68, "14.9928"),
            (1.836_970_198_721_030_3e-15, "1.83697e-15"),
            (-7.5, "-7.5"),
            (1_234_567.0, "1.23457e+06"),
            (0.000_123_456_7, "0.000123457"),
            (100_000.0, "100000"),
            (999_999.5, "1e+06"),
        ] {
            assert_eq!(g6(v), s, "{v}");
        }
    }
}
