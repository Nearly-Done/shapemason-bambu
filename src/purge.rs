//! Bambu Studio's automatic purge ("flushing") volumes between filaments.
//!
//! Ported from Bambu Studio 02.09.02.62, Copyright (C) Bambu Lab, licensed under the
//! GNU AGPL v3 (as is this crate). Sources, with `tools/purge_volumes.py` as the reference port:
//!
//! - `src/libslic3r/FlushVolCalc.cpp`: the colour formula and limits
//! - `src/libslic3r/FlushVolPredictor.cpp`: measured colour tables, Delta E 2000, material pairs
//! - `src/slic3r/GUI/WipeTowerDialog.cpp`: `CalcFlushingVolumes`, which builds the matrix
//! - `src/slic3r/GUI/Plater.cpp`: `get_min_flush_volumes`, the per-filament minimum
//! - `src/slic3r/Utils/ColorSpaceConvert.cpp`: `RGB2HSV`
//! - `resources/flush/*`: the data in `data/flush`
//!
//! Bambu does the colour formula in 32-bit floats, with some steps in doubles, and truncates
//! the results to whole mm³, so the port keeps each `float`, `double` and `(int)` as Bambu has them.

use std::collections::HashMap;
use std::f64::consts::PI;

/// `g_min_flush_volume_from_support`
const MIN_FLUSH_FROM_SUPPORT: i32 = 700;
/// `g_flush_volume_to_support`
const FLUSH_TO_SUPPORT: i32 = 230;
/// `g_max_flush_volume`
const MAX_FLUSH: i32 = 900;

type Rgb = [u8; 3];

/// Bambu's measured flush data: the three colour tables and the measured material pairs.
#[derive(Debug, Clone, Default)]
pub struct FlushData {
    /// Dataset 0 (standard), 1 (dual standard), 2 (dual high flow).
    tables: [Option<Table>; 3],
    /// Measured purge per (from, to) filament id.
    pairs: HashMap<(String, String), f32>,
}

impl FlushData {
    /// Parses the four `resources/flush` files. An empty table text means no table for that
    /// dataset (as when Bambu can't open the file); unparsable pair JSON means no pairs.
    pub fn parse(standard: &str, dual_standard: &str, dual_highflow: &str, pairs_json: &str) -> FlushData {
        FlushData {
            tables: [Table::parse(standard), Table::parse(dual_standard), Table::parse(dual_highflow)],
            pairs: parse_pairs(pairs_json),
        }
    }

    /// The data shipped in `data/flush` (Bambu Studio 02.09.02.62's `resources/flush`).
    pub fn bundled() -> FlushData {
        FlushData::parse(
            include_str!("../data/flush/flush_data_standard.txt"),
            include_str!("../data/flush/flush_data_dual_standard.txt"),
            include_str!("../data/flush/flush_data_dual_highflow.txt"),
            include_str!("../data/flush/flush_data_material_pair.json"),
        )
    }

    fn table(&self, dataset: i32) -> Option<&Table> {
        usize::try_from(dataset).ok().and_then(|d| self.tables.get(d)).and_then(Option::as_ref)
    }

    /// `query_measured_purge_volume` (FlushVolPredictor.cpp)
    fn measured(&self, from: &str, to: &str) -> Option<f32> {
        if from.is_empty() || to.is_empty() {
            return None;
        }
        self.pairs.get(&(from.to_owned(), to.to_owned())).copied()
    }
}

/// `MaterialPurgeTable` (FlushVolPredictor.cpp): entries without both ids or a purge are skipped.
fn parse_pairs(json: &str) -> HashMap<(String, String), f32> {
    let mut out = HashMap::new();
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(json) else { return out };
    for item in doc.get("pairs").and_then(|p| p.as_array()).into_iter().flatten() {
        let id = |k| item.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let (from, to) = (id("from"), id("to"));
        let purge = item.get("purge").and_then(|v| v.as_f64());
        if let Some(purge) = purge
            && !from.is_empty()
            && !to.is_empty()
        {
            out.insert((from.to_owned(), to.to_owned()), purge as f32);
        }
    }
    out
}

/// A measured colour-to-colour table (`FlushVolPredictor`): the first listed colours within
/// Delta E 5 of the source and destination decide.
#[derive(Debug, Clone)]
struct Table {
    /// The listed colours with their Lab values, in file order.
    colours: Vec<(Rgb, Lab)>,
    flush: HashMap<(Rgb, Rgb), f32>,
}

impl Table {
    /// Line 2 lists the colours; from line 4, each `src dst flush` row is one measurement.
    fn parse(text: &str) -> Option<Table> {
        if text.is_empty() {
            return None;
        }
        let mut lines = text.split('\n');
        let colours = lines
            .nth(1)
            .unwrap_or("")
            .split_whitespace()
            .filter_map(|c| parse_hex(c).map(|[r, g, b, _]| [r, g, b]))
            .map(|c| (c, rgb2lab(c)))
            .collect();
        let mut flush = HashMap::new();
        for line in lines.skip(1) {
            let p: Vec<&str> = line.split_whitespace().collect();
            if let [src, dst, value] = p[..]
                && let (Some([sr, sg, sb, _]), Some([dr, dg, db, _]), Ok(v)) =
                    (parse_hex(src), parse_hex(dst), value.parse::<f32>())
            {
                flush.entry(([sr, sg, sb], [dr, dg, db])).or_insert(v);
            }
        }
        Some(Table { colours, flush })
    }

    /// `FlushVolPredictor::predict`
    fn predict(&self, from: Rgb, to: Rgb) -> Option<f32> {
        let near = |c: Rgb| {
            let lab = rgb2lab(c);
            self.colours.iter().find(|(_, k)| delta_e2000(k, &lab) <= 5.0).map(|(k, _)| *k)
        };
        self.flush.get(&(near(from)?, near(to)?)).copied()
    }
}

// ---- colour science (FlushVolPredictor.cpp, ColorSpaceConvert.cpp) ----

#[derive(Debug, Clone, Copy)]
struct Lab {
    l: f64,
    a: f64,
    b: f64,
}

/// `FlushPredict::RGB2LAB`, in doubles.
fn rgb2lab([r, g, b]: Rgb) -> Lab {
    let gamma = |c: u8| {
        let x = c as f64 / 255.0;
        (if x > 0.04045 { ((x + 0.055) / 1.055).powf(2.4) } else { x / 12.92 }) * 100.0
    };
    let (r, g, b) = (gamma(r), gamma(g), gamma(b));
    let x = 0.412453 * r + 0.357580 * g + 0.180423 * b;
    let y = 0.212671 * r + 0.715160 * g + 0.072169 * b;
    let z = 0.019334 * r + 0.119193 * g + 0.950227 * b;
    // Bambu's threshold is the float literal 0.008856f, widened to double.
    let f = |t: f64| if t > 0.008856f32 as f64 { t.powf(1.0 / 3.0) } else { 7.787 * t + 0.137931 };
    let (xn, yn, zn) = (f(x / 95.0489), f(y / 100.0), f(z / 108.8840));
    Lab { l: 116.0 * yn - 16.0, a: 500.0 * (xn - yn), b: 200.0 * (yn - zn) }
}

/// `FlushPredict::calc_color_distance` (Delta E 2000): doubles, returned as float.
fn delta_e2000(lab1: &Lab, lab2: &Lab) -> f32 {
    let rad = |deg: f64| deg * PI / 180.0;
    let p25 = 25f64.powf(7.0);
    let c1 = (lab1.a * lab1.a + lab1.b * lab1.b).sqrt();
    let c2 = (lab2.a * lab2.a + lab2.b * lab2.b).sqrt();
    let cm7 = ((c1 + c2) / 2.0).powf(7.0);
    let g = 0.5 * (1.0 - (cm7 / (cm7 + p25)).sqrt());
    let (pa1, pa2) = ((1.0 + g) * lab1.a, (1.0 + g) * lab2.a);
    let (pc1, pc2) = ((pa1 * pa1 + lab1.b * lab1.b).sqrt(), (pa2 * pa2 + lab2.b * lab2.b).sqrt());
    let hue = |a: f64, b: f64| {
        if a == 0.0 && b == 0.0 {
            0.0
        } else {
            let h = b.atan2(a);
            if h < 0.0 { h + PI * 2.0 } else { h }
        }
    };
    let (ph1, ph2) = (hue(pa1, lab1.b), hue(pa2, lab2.b));
    let (dl, dc) = (lab2.l - lab1.l, pc2 - pc1);
    let dh = if pc1 * pc2 == 0.0 {
        0.0
    } else {
        let mut d = ph2 - ph1;
        if d < -PI {
            d += 2.0 * PI;
        } else if d > PI {
            d -= 2.0 * PI;
        }
        2.0 * (pc1 * pc2).sqrt() * (d / 2.0).sin()
    };
    let (lm, cm) = ((lab1.l + lab2.l) / 2.0, (pc1 + pc2) / 2.0);
    let hs = ph1 + ph2;
    let hm = if pc1 * pc2 == 0.0 {
        hs
    } else if (ph1 - ph2).abs() <= PI {
        hs / 2.0
    } else if hs < 2.0 * PI {
        (hs + 2.0 * PI) / 2.0
    } else {
        (hs - 2.0 * PI) / 2.0
    };
    let t = 1.0 - 0.17 * (hm - rad(30.0)).cos() + 0.24 * (2.0 * hm).cos() + 0.32 * (3.0 * hm + rad(6.0)).cos()
        - 0.2 * (4.0 * hm - rad(63.0)).cos();
    let dtheta = rad(30.0) * (-((hm - rad(275.0)) / rad(25.0)).powf(2.0)).exp();
    let cm7 = cm.powf(7.0);
    let rc = 2.0 * (cm7 / (cm7 + p25)).sqrt();
    let lm2 = (lm - 50.0).powf(2.0);
    let sl = 1.0 + (0.015 * lm2) / (20.0 + lm2).sqrt();
    let (sc, sh) = (1.0 + 0.045 * cm, 1.0 + 0.015 * cm * t);
    let rt = -(2.0 * dtheta).sin() * rc;
    let de = ((dl / sl).powf(2.0) + (dc / sc).powf(2.0) + (dh / sh).powf(2.0) + rt * (dc / sc) * (dh / sh)).sqrt();
    de as f32
}

/// `RGB2HSV` (ColorSpaceConvert.cpp), in floats. Rust's `%` is C's `fmod`: it keeps the sign.
fn rgb2hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (cmax, cmin) = (r.max(g).max(b), r.min(g).min(b));
    let delta = cmax - cmin;
    let h = if (delta.abs() as f64) < 0.001 {
        0.0
    } else if cmax == r {
        60.0 * (((g - b) / delta) % 6.0)
    } else if cmax == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let s = if (cmax.abs() as f64) < 0.001 { 0.0 } else { delta / cmax };
    (h, s, cmax)
}

/// `get_luminance`: double arithmetic on float arguments, returned as float.
fn lum(r: f32, g: f32, b: f32) -> f32 {
    (r as f64 * 0.3 + g as f64 * 0.59 + b as f64 * 0.11) as f32
}

/// `to_radians`: `degree / 180.f * M_PI`, so the multiply is in double.
fn to_rad(deg: f32) -> f32 {
    ((deg / 180.0) as f64 * PI) as f32
}

/// `std::min`: the first argument unless the second is smaller.
fn min_first(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

// ---- FlushVolCalc.cpp ----

/// `FlushVolCalculator::calc_flush_vol_rgb`
fn calc_flush_vol_rgb(data: &FlushData, src: Rgb, dst: Rgb, dataset: i32) -> i32 {
    if dataset == 0
        && let Some(v) = data.table(0).and_then(|t| t.predict(src, dst))
    {
        return v as i32;
    }
    let [sr, sg, sb] = src.map(|c| c as f32 / 255.0);
    let [dr, dg, db] = dst.map(|c| c as f32 / 255.0);
    let (h1, s1, v1) = rgb2hsv(sr, sg, sb);
    let (h2, s2, v2) = rgb2hsv(dr, dg, db);
    // DeltaHS_BBS
    let (a1, a2) = (to_rad(h1), to_rad(h2));
    let dx = a1.cos() * s1 * v1 - a2.cos() * s2 * v2;
    let dy = a1.sin() * s1 * v1 - a2.sin() * s2 * v2;
    let mut hs_dist = min_first(1.2, (dx * dx + dy * dy).sqrt());
    // Colour difference shows more going to a light colour, or coming from a dark one.
    let (from_lumi, to_lumi) = (lum(sr, sg, sb), lum(dr, dg, db));
    let lumi_flush = if to_lumi >= from_lumi {
        (to_lumi - from_lumi).powf(0.7) * 560.0
    } else {
        hs_dist = min_first((0.67 * v2 as f64 + 0.33 * v1 as f64) as f32, hs_dist);
        (from_lumi - to_lumi) * 80.0
    };
    let hs_flush = 230.0 * hs_dist;
    // calc_triangle_3rd_edge(hs_flush, lumi_flush, 120)
    let v = (hs_flush * hs_flush + lumi_flush * lumi_flush - 2.0 * hs_flush * lumi_flush * to_rad(120.0).cos()).sqrt();
    // std::max(v, 60.f), then the int return truncates
    (if v < 60.0 { 60.0 } else { v }) as i32
}

/// `FlushVolCalculator::calc_flush_vol`, with Bambu's maximum of 900 mm³.
fn calc_flush_vol(data: &FlushData, from: &PurgeFilament, to: &PurgeFilament, dataset: i32) -> i32 {
    // Transparent counts as white.
    let rgb = |[r, g, b, a]: [u8; 4]| if a == 0 { [255; 3] } else { [r, g, b] };
    let (src, dst) = (rgb(parse_colour(&from.colour)), rgb(parse_colour(&to.colour)));
    let from_table = if dataset != 0 { data.table(dataset).and_then(|t| t.predict(src, dst)) } else { None };
    let flush = from_table.unwrap_or_else(|| {
        let mut v = calc_flush_vol_rgb(data, src, dst, dataset) as f32;
        // Bambu compares 0–255 values against 0–1 thresholds here, so in practice this 1.3×
        // "dark to light" boost only applies going to black. Mirrored as written.
        let [sr, sg, sb] = src.map(f32::from);
        let [dr, dg, db] = dst.map(f32::from);
        if dataset != 0 && lum(sr, sg, sb) > 180.0 / 255.0 && lum(dr, dg, db) < 75.0 / 255.0 {
            v = (v as f64 * 1.3) as f32; // `flush_volume *= 1.3` multiplies in double
        }
        v + from.min_flush as i32 as f32
    });
    let predicted = (flush as i32).min(MAX_FLUSH);
    match data.measured(&from.filament_id, &to.filament_id) {
        Some(measured) => predicted.max(measured as i32).min(MAX_FLUSH),
        None => predicted,
    }
}

/// `get_min_flush_volumes` (Plater.cpp): the nozzle's volume less what a long retraction on
/// filament cut already pulls out. Like Bambu, truncates the nozzle volume and the retraction
/// length to whole numbers first, then the result.
pub fn min_flush_volume(nozzle_volume: f64, filament_diameter: f64, retract_length: f64) -> i64 {
    let (nozzle, retract) = (nozzle_volume as i32, retract_length as i32);
    (nozzle as f64 - PI * filament_diameter * filament_diameter / 4.0 * retract as f64) as i32 as i64
}

/// One filament slot as the purge calculation sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurgeFilament {
    /// `#RRGGBB` or `#RRGGBBAA`. Alpha 0 counts as white, and so does an unparsable colour.
    pub colour: String,
    /// Bambu's `filament_id` (for example `GFA00`) for the measured material pairs; may be empty.
    pub filament_id: String,
    /// The minimum purge out of this filament, from [`min_flush_volume`].
    pub min_flush: i64,
    /// `filament_is_support`
    pub support: bool,
}

/// `WipingDialog::CalcFlushingVolumes` (WipeTowerDialog.cpp), each volume times `multiplier`.
///
/// Row-major n×n, row = from, column = to, mm³, 0 on the diagonal. `dataset` is the printer's
/// `nozzle_flush_dataset` (0, 1 or 2); any other value has no colour table.
pub fn flush_matrix(data: &FlushData, filaments: &[PurgeFilament], dataset: i32, multiplier: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(filaments.len() * filaments.len());
    for (i, from) in filaments.iter().enumerate() {
        for (j, to) in filaments.iter().enumerate() {
            let v = if i == j {
                0
            } else if to.support {
                FLUSH_TO_SUPPORT
            } else if from.support {
                MIN_FLUSH_FROM_SUPPORT.max(calc_flush_vol(data, from, to, dataset))
            } else {
                calc_flush_vol(data, from, to, dataset)
            };
            out.push(v as f64 * multiplier);
        }
    }
    out
}

/// `#RRGGBB` or `#RRGGBBAA` (the `#` optional) as RGBA, or opaque white when unparsable.
fn parse_colour(s: &str) -> [u8; 4] {
    parse_hex(s).unwrap_or([255; 4])
}

fn parse_hex(s: &str) -> Option<[u8; 4]> {
    let b = s.trim_start_matches('#').as_bytes();
    let byte = |i: usize| {
        let digit = |c: &u8| (*c as char).to_digit(16);
        Some((digit(b.get(i)?)? * 16 + digit(b.get(i + 1)?)?) as u8)
    };
    let alpha = if b.len() >= 8 { byte(6)? } else { 255 };
    Some([byte(0)?, byte(2)?, byte(4)?, alpha])
}
