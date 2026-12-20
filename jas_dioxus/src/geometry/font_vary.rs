//! Variable TrueType font instancing (`fvar`, `avar`, `gvar`, `HVAR`) for PDF
//! subsetting (Row 613). Pure Rust, bounds-checked on every read so corrupt
//! tables return `None` rather than panicking.

use std::collections::BTreeMap;

use super::font_file::Tag;

fn u16_at(t: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(t.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn i16_at(t: &[u8], at: usize) -> Option<i16> {
    u16_at(t, at).map(|n| n as i16)
}

fn u32_at(t: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(t.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn i32_at(t: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_be_bytes(t.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn fixed16(v: i32) -> f64 {
    f64::from(v) / 65536.0
}

fn f2dot14(v: i16) -> f64 {
    f64::from(v) / 16384.0
}

#[derive(Debug, Clone)]
pub(crate) struct Axis {
    pub tag: Tag,
    pub min: f64,
    pub default: f64,
    pub max: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct Instance {
    pub subfamily: String,
    pub postscript: Option<String>,
    pub coords: Vec<f64>,
}

#[derive(Debug, Clone)]
pub(crate) struct Fvar {
    pub axes: Vec<Axis>,
    pub instances: Vec<Instance>,
}

/// Read a string by `nameID` from the `name` table.
fn name_record(name_table: &[u8], wanted_id: u16) -> Option<String> {
    if wanted_id == 0 || wanted_id == 0xFFFF {
        return None;
    }
    let count = u16_at(name_table, 2)? as usize;
    let storage = u16_at(name_table, 4)? as usize;
    let mut mac_fallback: Option<String> = None;
    for i in 0..count {
        let off = 6 + 12 * i;
        let platform = u16_at(name_table, off)?;
        let id = u16_at(name_table, off + 6)?;
        if id != wanted_id {
            continue;
        }
        let len = u16_at(name_table, off + 8)? as usize;
        let from = storage.checked_add(u16_at(name_table, off + 10)? as usize)?;
        let bytes = name_table.get(from..from.checked_add(len)?)?;
        if platform == 3 || platform == 0 {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            let s = String::from_utf16_lossy(&units);
            if !s.is_empty() {
                return Some(s);
            }
        } else if platform == 1 && mac_fallback.is_none() {
            let s: String = bytes.iter().map(|&b| b as char).collect();
            if !s.is_empty() {
                mac_fallback = Some(s);
            }
        }
    }
    mac_fallback
}

/// Parse `fvar` axes and named instances.
pub(crate) fn parse_fvar(fvar: &[u8], name_table: &[u8]) -> Option<Fvar> {
    if u16_at(fvar, 0)? != 1 {
        return None;
    }
    let axes_off = u16_at(fvar, 4)? as usize;
    let axis_count = u16_at(fvar, 8)? as usize;
    let axis_size = u16_at(fvar, 10)? as usize;
    let inst_count = u16_at(fvar, 12)? as usize;
    let inst_size = u16_at(fvar, 14)? as usize;
    if axis_count == 0 || axis_count > 64 || axis_size < 20 {
        return None;
    }
    let mut axes = Vec::with_capacity(axis_count);
    for i in 0..axis_count {
        let off = axes_off.checked_add(i.checked_mul(axis_size)?)?;
        let tag: Tag = fvar.get(off..off + 4)?.try_into().ok()?;
        let min = fixed16(i32_at(fvar, off + 4)?);
        let default = fixed16(i32_at(fvar, off + 8)?);
        let max = fixed16(i32_at(fvar, off + 12)?);
        if !(min <= default && default <= max) {
            return None;
        }
        axes.push(Axis { tag, min, default, max });
    }
    let inst_start = axes_off.checked_add(axis_count.checked_mul(axis_size)?)?;
    let min_inst = 4 + 4 * axis_count;
    let mut instances = Vec::new();
    if inst_size >= min_inst {
        let has_ps = inst_size >= min_inst + 2;
        for i in 0..inst_count.min(256) {
            let off = inst_start.checked_add(i.checked_mul(inst_size)?)?;
            if off.checked_add(inst_size)? > fvar.len() {
                break;
            }
            let sub_id = u16_at(fvar, off)?;
            let mut coords = Vec::with_capacity(axis_count);
            for a in 0..axis_count {
                coords.push(fixed16(i32_at(fvar, off + 4 + 4 * a)?));
            }
            let ps_id = if has_ps { u16_at(fvar, off + min_inst).unwrap_or(0xFFFF) } else { 0xFFFF };
            let subfamily = name_record(name_table, sub_id).unwrap_or_default();
            let postscript = name_record(name_table, ps_id);
            instances.push(Instance { subfamily, postscript, coords });
        }
    }
    Some(Fvar { axes, instances })
}

/// Normalize user-space coordinates via `fvar` and optional `avar` segment maps.
pub(crate) fn normalize_coords(fvar: &Fvar, avar: Option<&[u8]>, user: &[f64]) -> Vec<f64> {
    let mut norm: Vec<f64> = fvar
        .axes
        .iter()
        .enumerate()
        .map(|(i, ax)| {
            let v = user.get(i).copied().unwrap_or(ax.default).clamp(ax.min, ax.max);
            if v < ax.default && ax.default > ax.min {
                (v - ax.default) / (ax.default - ax.min)
            } else if v > ax.default && ax.max > ax.default {
                (v - ax.default) / (ax.max - ax.default)
            } else {
                0.0
            }
        })
        .collect();
    if let Some(av) = avar {
        apply_avar(av, &mut norm);
    }
    norm
}

fn apply_avar(avar: &[u8], norm: &mut [f64]) {
    if u16_at(avar, 0) != Some(1) {
        return;
    }
    let Some(axis_count) = u16_at(avar, 6).map(|n| n as usize) else { return };
    if axis_count != norm.len() {
        return;
    }
    let mut at = 8usize;
    for coord in norm.iter_mut() {
        let Some(pair_count) = u16_at(avar, at).map(|n| n as usize) else { return };
        at += 2;
        let Some(end) = at.checked_add(pair_count.saturating_mul(4)) else { return };
        if end > avar.len() {
            return;
        }
        if pair_count >= 2 {
            let mut pairs: Vec<(f64, f64)> = Vec::with_capacity(pair_count);
            for p in 0..pair_count {
                let (Some(f), Some(t)) = (i16_at(avar, at + 4 * p), i16_at(avar, at + 4 * p + 2)) else {
                    return;
                };
                pairs.push((f2dot14(f), f2dot14(t)));
            }
            let x = *coord;
            if x <= pairs[0].0 {
                *coord = pairs[0].1;
            } else if x >= pairs[pairs.len() - 1].0 {
                *coord = pairs[pairs.len() - 1].1;
            } else {
                for w in pairs.windows(2) {
                    let ((f0, t0), (f1, t1)) = (w[0], w[1]);
                    if x >= f0 && x <= f1 {
                        *coord = if (f1 - f0).abs() < 1e-12 {
                            t0
                        } else {
                            t0 + (t1 - t0) * (x - f0) / (f1 - f0)
                        };
                        break;
                    }
                }
            }
        }
        at = end;
    }
}

/// Infer CSS weight/slant/plainness from an `fvar` subfamily name (mirrors `local_fonts::style_of`).
fn style_weight(sub: &str) -> (u16, bool, bool) {
    let low: String = sub.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let has = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let weight = if has(&["thin", "hairline"]) {
        100
    } else if has(&["extralight", "ultralight"]) {
        200
    } else if has(&["light"]) {
        300
    } else if has(&["medium"]) {
        500
    } else if has(&["semibold", "demi"]) {
        600
    } else if has(&["extrabold", "ultrabold", "heavy"]) {
        800
    } else if has(&["black"]) {
        900
    } else if has(&["bold"]) {
        700
    } else if let Some(n) = low.strip_prefix('w').and_then(|n| n.parse::<u16>().ok()) {
        (n * 100).clamp(100, 900)
    } else {
        400
    };
    let slanted = has(&["italic", "oblique", "slanted"]);
    let plain = !has(&["cond", "compressed", "narrow", "extended", "expanded", "wide"]);
    (weight, slanted, plain)
}

fn sanitize_ps(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
        .collect()
}

/// Resolve a named instance by PostScript name (e.g. `"Skia-Regular_Bold"` or `"Boxes-Bold"`).
/// Returns `(normalized_coords, instance_ps_name, inferred_weight)`.
pub(crate) fn resolve_by_name(
    fvar: &Fvar,
    avar: Option<&[u8]>,
    base_ps: &str,
    asked_name: &str,
) -> Option<(Vec<f64>, String, u16)> {
    if asked_name.is_empty() || asked_name == base_ps {
        return None;
    }
    let norm_key = |s: &str| s.to_lowercase().replace([' ', '-', '_'], "");
    let asked_key = norm_key(asked_name);
    for inst in &fvar.instances {
        let mut matched = false;
        if let Some(ps) = &inst.postscript {
            if ps == asked_name || norm_key(ps) == asked_key {
                matched = true;
            }
        }
        if !matched && !inst.subfamily.is_empty() {
            let sub_dash = inst.subfamily.replace(' ', "-");
            let sub_compact = inst.subfamily.replace(' ', "");
            let base_root = base_ps.split('-').next().unwrap_or(base_ps);
            for cand in [
                format!("{base_ps}_{sub_dash}"),
                format!("{base_ps}_{sub_compact}"),
                format!("{base_ps}-{sub_dash}"),
                format!("{base_ps}-{sub_compact}"),
                format!("{base_root}-{sub_dash}"),
                format!("{base_root}-{sub_compact}"),
                inst.subfamily.clone(),
            ] {
                if cand == asked_name || norm_key(&cand) == asked_key {
                    matched = true;
                    break;
                }
            }
        }
        if matched {
            let coords = normalize_coords(fvar, avar, &inst.coords);
            let (w, _, _) = style_weight(&inst.subfamily);
            let ps_out = inst
                .postscript
                .as_deref()
                .map(sanitize_ps)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| sanitize_ps(asked_name));
            return Some((coords, ps_out, w));
        }
    }
    None
}

/// Resolve coordinates for a CSS weight (e.g. 700 for bold) on a variable font.
/// Checks plain upright named instances first (handling Apple GX scales like
/// Skia's `0.48..3.20`), then falls back to setting `wght` directly on CSS-scale
/// variable fonts (`max >= 500`), or interpolating between named instances.
pub(crate) fn resolve_by_weight(
    fvar: &Fvar,
    avar: Option<&[u8]>,
    base_ps: &str,
    weight: u16,
) -> Option<(Vec<f64>, String, u16)> {
    // 1. Exact plain upright named instance match.
    for inst in &fvar.instances {
        let (w, slanted, plain) = style_weight(&inst.subfamily);
        if w == weight && !slanted && plain {
            let coords = normalize_coords(fvar, avar, &inst.coords);
            let ps_out = inst
                .postscript
                .as_deref()
                .map(sanitize_ps)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| sanitize_ps(&format!("{base_ps}_{}", inst.subfamily.replace(' ', "-"))));
            return Some((coords, ps_out, weight));
        }
    }
    // 2. Direct `wght` axis in CSS units (e.g. 100..900).
    let wght_idx = fvar.axes.iter().position(|a| a.tag == *b"wght")?;
    let ax = &fvar.axes[wght_idx];
    let mut user: Vec<f64> = fvar.axes.iter().map(|a| a.default).collect();
    if ax.max >= 500.0 {
        user[wght_idx] = f64::from(weight).clamp(ax.min, ax.max);
    } else {
        // Apple GX scale (e.g. Skia 0.48..3.20): interpolate between plain upright named instances.
        let mut anchors: Vec<(u16, f64)> = fvar
            .instances
            .iter()
            .filter_map(|inst| {
                let (w, slanted, plain) = style_weight(&inst.subfamily);
                if !slanted && plain {
                    Some((w, *inst.coords.get(wght_idx)?))
                } else {
                    None
                }
            })
            .collect();
        anchors.sort_by_key(|(w, _)| *w);
        anchors.dedup_by_key(|(w, _)| *w);
        if anchors.len() < 2 {
            return None;
        }
        let target = if weight <= anchors[0].0 {
            anchors[0].1
        } else if weight >= anchors[anchors.len() - 1].0 {
            anchors[anchors.len() - 1].1
        } else {
            let mut val = ax.default;
            for pair in anchors.windows(2) {
                let ((w0, c0), (w1, c1)) = (pair[0], pair[1]);
                if weight >= w0 && weight <= w1 && w1 > w0 {
                    val = c0 + (c1 - c0) * f64::from(weight - w0) / f64::from(w1 - w0);
                    break;
                }
            }
            val
        };
        user[wght_idx] = target.clamp(ax.min, ax.max);
    }
    let coords = normalize_coords(fvar, avar, &user);
    let ps_out = sanitize_ps(&format!("{base_ps}-w{weight}"));
    Some((coords, ps_out, weight))
}

/// True if every normalized coordinate is effectively at default (0).
pub(crate) fn is_default_location(coords: &[f64]) -> bool {
    coords.iter().all(|c| c.abs() < 1e-6)
}

// ---------------------------------------------------------------------------
// HVAR (Horizontal Metrics Variations)
// ---------------------------------------------------------------------------

fn region_scalar(coords: &[f64], region: &[(f64, f64, f64)]) -> f64 {
    let mut scalar = 1.0;
    for (i, &(start, peak, end)) in region.iter().enumerate() {
        let c = coords.get(i).copied().unwrap_or(0.0);
        if peak == 0.0 || (start == 0.0 && end == 0.0) {
            continue;
        }
        if start > peak || peak > end || (start < 0.0 && end > 0.0) {
            continue;
        }
        if c < start || c > end {
            return 0.0;
        }
        if c == peak {
            continue;
        }
        let f = if c < peak {
            if peak == start { 0.0 } else { (c - start) / (peak - start) }
        } else if end == peak {
            0.0
        } else {
            (end - c) / (end - peak)
        };
        scalar *= f;
        if scalar == 0.0 {
            return 0.0;
        }
    }
    scalar
}

fn delta_set_index(map: &[u8], glyph: u16) -> Option<(u16, u16)> {
    let fmt = *map.first()?;
    let entry_fmt = *map.get(1)?;
    let (map_count, header_len) = match fmt {
        0 => (u16_at(map, 2)? as usize, 4usize),
        1 => (u32_at(map, 2)?, 6usize),
        _ => return None,
    };
    if map_count == 0 {
        return None;
    }
    let inner_bits = ((entry_fmt & 0x0F) as u32) + 1;
    let entry_size = (((entry_fmt >> 4) & 0x03) as usize) + 1;
    let idx = (glyph as usize).min(map_count - 1);
    let off = header_len.checked_add(idx.checked_mul(entry_size)?)?;
    let bytes = map.get(off..off.checked_add(entry_size)?)?;
    let val = bytes.iter().fold(0u32, |acc, &b| (acc << 8) | u32::from(b));
    let outer = (val >> inner_bits) as u16;
    let inner = (val & ((1u32 << inner_bits) - 1)) as u16;
    Some((outer, inner))
}

fn item_variation_delta(ivs: &[u8], outer: u16, inner: u16, coords: &[f64]) -> Option<f64> {
    if u16_at(ivs, 0)? != 1 {
        return None;
    }
    let reg_off = u32_at(ivs, 2)?;
    let data_count = u16_at(ivs, 6)? as usize;
    if outer as usize >= data_count {
        return None;
    }
    let data_off = u32_at(ivs, 8 + 4 * outer as usize)?;
    if data_off == 0 {
        return Some(0.0);
    }
    let reg_axis_count = u16_at(ivs, reg_off)? as usize;
    let reg_count = u16_at(ivs, reg_off + 2)? as usize;
    let item_count = u16_at(ivs, data_off)? as usize;
    if inner as usize >= item_count {
        return Some(0.0);
    }
    let word_delta_raw = u16_at(ivs, data_off + 2)?;
    let long_words = (word_delta_raw & 0x8000) != 0;
    let word_delta_count = (word_delta_raw & 0x7FFF) as usize;
    let region_idx_count = u16_at(ivs, data_off + 4)? as usize;
    if word_delta_count > region_idx_count {
        return None;
    }
    let mut region_indices = Vec::with_capacity(region_idx_count);
    for i in 0..region_idx_count {
        region_indices.push(u16_at(ivs, data_off + 6 + 2 * i)? as usize);
    }
    let row_size = if long_words {
        4 * word_delta_count + 2 * (region_idx_count - word_delta_count)
    } else {
        2 * word_delta_count + (region_idx_count - word_delta_count)
    };
    let rows_start = data_off.checked_add(6 + 2 * region_idx_count)?;
    let mut at = rows_start.checked_add((inner as usize).checked_mul(row_size)?)?;
    if at.checked_add(row_size)? > ivs.len() {
        return None;
    }
    let mut total = 0.0;
    for (ri, &reg_i) in region_indices.iter().enumerate() {
        let delta: f64 = if long_words {
            if ri < word_delta_count {
                let v = i32_at(ivs, at)?;
                at += 4;
                f64::from(v)
            } else {
                let v = i16_at(ivs, at)?;
                at += 2;
                f64::from(v)
            }
        } else if ri < word_delta_count {
            let v = i16_at(ivs, at)?;
            at += 2;
            f64::from(v)
        } else {
            let v = *ivs.get(at)? as i8;
            at += 1;
            f64::from(v)
        };
        if delta == 0.0 || reg_i >= reg_count {
            continue;
        }
        let r_start = reg_off.checked_add(4)?.checked_add(reg_i.checked_mul(reg_axis_count.checked_mul(6)?)?)?;
        let mut region = Vec::with_capacity(reg_axis_count);
        for a in 0..reg_axis_count {
            let ao = r_start + 6 * a;
            region.push((
                f2dot14(i16_at(ivs, ao)?),
                f2dot14(i16_at(ivs, ao + 2)?),
                f2dot14(i16_at(ivs, ao + 4)?),
            ));
        }
        total += region_scalar(coords, &region) * delta;
    }
    Some(total)
}

/// Horizontal advance (and optional lsb) delta from `HVAR`, if the table exists.
pub(crate) fn hvar_deltas(hvar: &[u8], glyph: u16, coords: &[f64]) -> Option<(f64, Option<f64>)> {
    if u16_at(hvar, 0)? != 1 {
        return None;
    }
    let ivs_off = u32_at(hvar, 4)?;
    let adv_map_off = u32_at(hvar, 8)?;
    let lsb_map_off = u32_at(hvar, 12)?;
    let ivs = hvar.get(ivs_off..)?;
    let (adv_o, adv_i) = if adv_map_off == 0 {
        (0, glyph)
    } else {
        delta_set_index(hvar.get(adv_map_off..)?, glyph)?
    };
    let adv_delta = item_variation_delta(ivs, adv_o, adv_i, coords)?;
    let lsb_delta = if lsb_map_off == 0 {
        None
    } else {
        let (lo, li) = delta_set_index(hvar.get(lsb_map_off..)?, glyph)?;
        item_variation_delta(ivs, lo, li, coords)
    };
    Some((adv_delta, lsb_delta))
}

// ---------------------------------------------------------------------------
// glyf + gvar instancing
// ---------------------------------------------------------------------------

struct SimpleGlyph {
    end_pts: Vec<u16>,
    flags: Vec<u8>,
    xs: Vec<i32>,
    ys: Vec<i32>,
    xmin: i16,
}

struct Component {
    flags: u16,
    glyph_id: u16,
    arg1: i32,
    arg2: i32,
    transform_bytes: Vec<u8>,
}

struct CompositeGlyph {
    xmin: i16,
    ymin: i16,
    xmax: i16,
    ymax: i16,
    components: Vec<Component>,
}

enum DecodedGlyph {
    Empty,
    Simple(SimpleGlyph),
    Composite(CompositeGlyph),
}

fn decode_glyph(outline: &[u8]) -> Option<DecodedGlyph> {
    if outline.is_empty() {
        return Some(DecodedGlyph::Empty);
    }
    let num_contours = i16_at(outline, 0)?;
    let xmin = i16_at(outline, 2)?;
    let ymin = i16_at(outline, 4)?;
    let xmax = i16_at(outline, 6)?;
    let ymax = i16_at(outline, 8)?;
    if num_contours == 0 {
        return Some(DecodedGlyph::Empty);
    }
    if num_contours < 0 {
        let mut at = 10usize;
        let mut components = Vec::new();
        loop {
            let flags = u16_at(outline, at)?;
            let glyph_id = u16_at(outline, at + 2)?;
            at += 4;
            let (arg1, arg2) = if flags & 0x0001 != 0 {
                let a = if flags & 0x0002 != 0 {
                    i32::from(i16_at(outline, at)?)
                } else {
                    i32::from(u16_at(outline, at)?)
                };
                let b = if flags & 0x0002 != 0 {
                    i32::from(i16_at(outline, at + 2)?)
                } else {
                    i32::from(u16_at(outline, at + 2)?)
                };
                at += 4;
                (a, b)
            } else {
                let a = if flags & 0x0002 != 0 {
                    i32::from(*outline.get(at)? as i8)
                } else {
                    i32::from(*outline.get(at)?)
                };
                let b = if flags & 0x0002 != 0 {
                    i32::from(*outline.get(at + 1)? as i8)
                } else {
                    i32::from(*outline.get(at + 1)?)
                };
                at += 2;
                (a, b)
            };
            let tlen = if flags & 0x0080 != 0 {
                8
            } else if flags & 0x0040 != 0 {
                4
            } else if flags & 0x0008 != 0 {
                2
            } else {
                0
            };
            let transform_bytes = outline.get(at..at.checked_add(tlen)?)?.to_vec();
            at += tlen;
            components.push(Component { flags, glyph_id, arg1, arg2, transform_bytes });
            if flags & 0x0020 == 0 || components.len() > 256 {
                break;
            }
        }
        return Some(DecodedGlyph::Composite(CompositeGlyph {
            xmin,
            ymin,
            xmax,
            ymax,
            components,
        }));
    }

    let nc = num_contours as usize;
    let mut end_pts = Vec::with_capacity(nc);
    for i in 0..nc {
        end_pts.push(u16_at(outline, 10 + 2 * i)?);
    }
    let last_pt = *end_pts.last()? as usize;
    let n = last_pt + 1;
    if n > 32768 {
        return None;
    }
    // Contours must be monotonically non-decreasing.
    for w in end_pts.windows(2) {
        if w[1] < w[0] {
            return None;
        }
    }
    let instr_len = u16_at(outline, 10 + 2 * nc)? as usize;
    let mut at = (12 + 2 * nc).checked_add(instr_len)?;
    if at > outline.len() {
        return None;
    }
    let mut flags = Vec::with_capacity(n);
    while flags.len() < n {
        let f = *outline.get(at)?;
        at += 1;
        flags.push(f);
        if f & 0x08 != 0 {
            let rep = *outline.get(at)? as usize;
            at += 1;
            let take = rep.min(n - flags.len());
            for _ in 0..take {
                flags.push(f);
            }
        }
    }
    let mut xs = Vec::with_capacity(n);
    let mut cur_x = 0i32;
    for &f in &flags {
        let dx = if f & 0x02 != 0 {
            let b = i32::from(*outline.get(at)?);
            at += 1;
            if f & 0x10 != 0 { b } else { -b }
        } else if f & 0x10 != 0 {
            0
        } else {
            let v = i32::from(i16_at(outline, at)?);
            at += 2;
            v
        };
        cur_x += dx;
        xs.push(cur_x);
    }
    let mut ys = Vec::with_capacity(n);
    let mut cur_y = 0i32;
    for &f in &flags {
        let dy = if f & 0x04 != 0 {
            let b = i32::from(*outline.get(at)?);
            at += 1;
            if f & 0x20 != 0 { b } else { -b }
        } else if f & 0x20 != 0 {
            0
        } else {
            let v = i32::from(i16_at(outline, at)?);
            at += 2;
            v
        };
        cur_y += dy;
        ys.push(cur_y);
    }
    Some(DecodedGlyph::Simple(SimpleGlyph { end_pts, flags, xs, ys, xmin }))
}

fn encode_simple_glyph(end_pts: &[u16], orig_flags: &[u8], xs: &[i32], ys: &[i32]) -> (Vec<u8>, i16, i16, i16, i16) {
    let n = xs.len();
    if n == 0 || end_pts.is_empty() {
        return (vec![], 0, 0, 0, 0);
    }
    let clamp16 = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    let xmin = clamp16(xs.iter().copied().min().unwrap_or(0));
    let xmax = clamp16(xs.iter().copied().max().unwrap_or(0));
    let ymin = clamp16(ys.iter().copied().min().unwrap_or(0));
    let ymax = clamp16(ys.iter().copied().max().unwrap_or(0));

    let mut out = Vec::with_capacity(12 + 2 * end_pts.len() + n * 5);
    out.extend((end_pts.len() as i16).to_be_bytes());
    out.extend(xmin.to_be_bytes());
    out.extend(ymin.to_be_bytes());
    out.extend(xmax.to_be_bytes());
    out.extend(ymax.to_be_bytes());
    for &ep in end_pts {
        out.extend(ep.to_be_bytes());
    }
    // Drop hinting instructions on instanced outlines.
    out.extend(0u16.to_be_bytes());

    let mut out_flags = Vec::with_capacity(n);
    let mut x_bytes = Vec::with_capacity(n * 2);
    let mut y_bytes = Vec::with_capacity(n * 2);
    let (mut prev_x, mut prev_y) = (0i32, 0i32);
    for i in 0..n {
        let mut f = orig_flags[i] & 0x01; // preserve ON_CURVE_POINT
        let dx = xs[i] - prev_x;
        let dy = ys[i] - prev_y;
        prev_x = xs[i];
        prev_y = ys[i];
        if dx == 0 {
            f |= 0x10;
        } else if (-255..=255).contains(&dx) {
            f |= 0x02 | if dx > 0 { 0x10 } else { 0 };
            x_bytes.push(dx.unsigned_abs() as u8);
        } else {
            x_bytes.extend(clamp16(dx).to_be_bytes());
        }
        if dy == 0 {
            f |= 0x20;
        } else if (-255..=255).contains(&dy) {
            f |= 0x04 | if dy > 0 { 0x20 } else { 0 };
            y_bytes.push(dy.unsigned_abs() as u8);
        } else {
            y_bytes.extend(clamp16(dy).to_be_bytes());
        }
        out_flags.push(f);
    }
    out.extend(out_flags);
    out.extend(x_bytes);
    out.extend(y_bytes);
    (out, xmin, ymin, xmax, ymax)
}

fn encode_composite_glyph(comp: &CompositeGlyph, bbox: (i16, i16, i16, i16)) -> Vec<u8> {
    let mut out = Vec::with_capacity(10 + comp.components.len() * 14);
    out.extend((-1i16).to_be_bytes());
    out.extend(bbox.0.to_be_bytes());
    out.extend(bbox.1.to_be_bytes());
    out.extend(bbox.2.to_be_bytes());
    out.extend(bbox.3.to_be_bytes());
    let last = comp.components.len().saturating_sub(1);
    for (i, c) in comp.components.iter().enumerate() {
        // Strip WE_HAVE_INSTRUCTIONS (0x0100); keep MORE_COMPONENTS accurately.
        let mut flags = c.flags & !0x0100;
        if i < last {
            flags |= 0x0020;
        } else {
            flags &= !0x0020;
        }
        let need_words = if flags & 0x0002 != 0 {
            !(-128..=127).contains(&c.arg1) || !(-128..=127).contains(&c.arg2)
        } else {
            c.arg1 > 255 || c.arg2 > 255 || (flags & 0x0001 != 0)
        };
        if need_words {
            flags |= 0x0001;
        } else {
            flags &= !0x0001;
        }
        out.extend(flags.to_be_bytes());
        out.extend(c.glyph_id.to_be_bytes());
        if flags & 0x0001 != 0 {
            if flags & 0x0002 != 0 {
                out.extend((c.arg1.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16).to_be_bytes());
                out.extend((c.arg2.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16).to_be_bytes());
            } else {
                out.extend((c.arg1 as u16).to_be_bytes());
                out.extend((c.arg2 as u16).to_be_bytes());
            }
        } else if flags & 0x0002 != 0 {
            out.push((c.arg1 as i8) as u8);
            out.push((c.arg2 as i8) as u8);
        } else {
            out.push(c.arg1 as u8);
            out.push(c.arg2 as u8);
        }
        out.extend(&c.transform_bytes);
    }
    out
}

/// Read packed point numbers from `data` starting at `at`.
/// Returns `(Option<Vec<usize>>, new_at)` where `None` means "all points".
fn read_packed_points(data: &[u8], mut at: usize) -> Option<(Option<Vec<usize>>, usize)> {
    let b0 = *data.get(at)? as usize;
    at += 1;
    if b0 == 0 {
        return Some((None, at));
    }
    let count = if b0 & 0x80 != 0 {
        let b1 = *data.get(at)? as usize;
        at += 1;
        ((b0 & 0x7F) << 8) | b1
    } else {
        b0
    };
    if count > 32768 {
        return None;
    }
    let mut pts = Vec::with_capacity(count);
    let mut last = 0usize;
    while pts.len() < count {
        let header = *data.get(at)?;
        at += 1;
        let words = (header & 0x80) != 0;
        let run = ((header & 0x7F) as usize) + 1;
        for _ in 0..run {
            let delta = if words {
                let v = u16_at(data, at)? as usize;
                at += 2;
                v
            } else {
                let v = *data.get(at)? as usize;
                at += 1;
                v
            };
            last = last.saturating_add(delta);
            if pts.len() < count {
                pts.push(last);
            }
        }
    }
    Some((Some(pts), at))
}

/// Read `count` packed signed deltas from `data` starting at `at`.
fn read_packed_deltas(data: &[u8], mut at: usize, count: usize) -> Option<(Vec<i32>, usize)> {
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let ctrl = *data.get(at)?;
        at += 1;
        let run = ((ctrl & 0x3F) as usize) + 1;
        if ctrl & 0x80 != 0 {
            let take = run.min(count - out.len());
            out.resize(out.len() + take, 0);
        } else if ctrl & 0x40 != 0 {
            for _ in 0..run {
                let v = i32::from(i16_at(data, at)?);
                at += 2;
                if out.len() < count {
                    out.push(v);
                }
            }
        } else {
            for _ in 0..run {
                let v = i32::from(*data.get(at)? as i8);
                at += 1;
                if out.len() < count {
                    out.push(v);
                }
            }
        }
    }
    Some((out, at))
}

fn gvar_tuple_scalar(
    coords: &[f64],
    peak: &[f64],
    intermediate: Option<(&[f64], &[f64])>,
) -> f64 {
    let mut scalar = 1.0;
    for (i, &p) in peak.iter().enumerate() {
        let c = coords.get(i).copied().unwrap_or(0.0);
        if p == 0.0 {
            continue;
        }
        if let Some((starts, ends)) = intermediate {
            let (s, e) = (starts[i], ends[i]);
            if c < s || c > e {
                return 0.0;
            }
            if c == p {
                continue;
            }
            let f = if c < p {
                if (p - s).abs() < 1e-12 { 0.0 } else { (c - s) / (p - s) }
            } else if (e - p).abs() < 1e-12 {
                0.0
            } else {
                (e - c) / (e - p)
            };
            scalar *= f;
        } else {
            if c == 0.0 || (c < 0.0) != (p < 0.0) || c.abs() > p.abs() {
                return 0.0;
            }
            scalar *= c / p;
        }
        if scalar == 0.0 {
            return 0.0;
        }
    }
    scalar
}

/// Interpolation of Untouched Points (IUP) along one axis for a single contour.
fn iup_axis(orig: &[i32], deltas: &mut [f64], touched: &[bool], start: usize, end: usize) {
    let touched_pts: Vec<usize> = (start..=end).filter(|&i| touched[i]).collect();
    if touched_pts.is_empty() {
        return;
    }
    if touched_pts.len() == 1 {
        let d = deltas[touched_pts[0]];
        for p in start..=end {
            if !touched[p] {
                deltas[p] = d;
            }
        }
        return;
    }
    let m = touched_pts.len();
    let len = end - start + 1;
    for k in 0..m {
        let a = touched_pts[k];
        let b = touched_pts[(k + 1) % m];
        let (mut oa, mut da) = (f64::from(orig[a]), deltas[a]);
        let (mut ob, mut db) = (f64::from(orig[b]), deltas[b]);
        if oa > ob {
            std::mem::swap(&mut oa, &mut ob);
            std::mem::swap(&mut da, &mut db);
        }
        let mut p = start + ((a - start + 1) % len);
        while p != b {
            if !touched[p] {
                let op = f64::from(orig[p]);
                deltas[p] = if op <= oa {
                    da
                } else if op >= ob {
                    db
                } else {
                    da + (db - da) * (op - oa) / (ob - oa)
                };
            }
            p = start + ((p - start + 1) % len);
        }
    }
}

/// Compute accumulated `(dx, dy)` deltas for `total_points` (outline/components + 4 phantom points)
/// from `gvar` for `glyph` at normalized `coords`.
fn gvar_deltas(
    gvar: &[u8],
    glyph: u16,
    total_points: usize,
    simple_iup: Option<(&[u16], &[i32], &[i32])>,
    coords: &[f64],
) -> Option<(Vec<f64>, Vec<f64>)> {
    if u16_at(gvar, 0)? != 1 {
        return None;
    }
    let axis_count = u16_at(gvar, 4)? as usize;
    if axis_count != coords.len() || axis_count == 0 {
        return None;
    }
    let shared_count = u16_at(gvar, 6)? as usize;
    let shared_off = u32_at(gvar, 8)?;
    let glyph_count = u16_at(gvar, 12)?;
    let flags = u16_at(gvar, 14)?;
    let data_array_off = u32_at(gvar, 16)?;
    if glyph >= glyph_count {
        return Some((vec![0.0; total_points], vec![0.0; total_points]));
    }
    let g = glyph as usize;
    let (off0, off1) = if flags & 1 == 0 {
        (
            u16_at(gvar, 20 + 2 * g)? as usize * 2,
            u16_at(gvar, 20 + 2 * (g + 1))? as usize * 2,
        )
    } else {
        (
            u32_at(gvar, 20 + 4 * g)?,
            u32_at(gvar, 20 + 4 * (g + 1))?,
        )
    };
    if off0 >= off1 {
        return Some((vec![0.0; total_points], vec![0.0; total_points]));
    }
    let gdata = gvar.get(data_array_off.checked_add(off0)?..data_array_off.checked_add(off1)?)?;
    let tv_count_raw = u16_at(gdata, 0)?;
    let has_shared_points = (tv_count_raw & 0x8000) != 0;
    let tv_count = (tv_count_raw & 0x0FFF) as usize;
    let data_offset = u16_at(gdata, 2)? as usize;
    if data_offset > gdata.len() {
        return None;
    }

    let mut ser_at = data_offset;
    let shared_points: Option<Vec<usize>> = if has_shared_points {
        let (pts, next) = read_packed_points(gdata, ser_at)?;
        ser_at = next;
        pts
    } else {
        None
    };

    let mut acc_dx = vec![0.0; total_points];
    let mut acc_dy = vec![0.0; total_points];
    let mut hdr_at = 4usize;

    for _ in 0..tv_count {
        let var_data_size = u16_at(gdata, hdr_at)? as usize;
        let tuple_idx = u16_at(gdata, hdr_at + 2)?;
        hdr_at += 4;

        let peak: Vec<f64> = if tuple_idx & 0x8000 != 0 {
            let mut v = Vec::with_capacity(axis_count);
            for a in 0..axis_count {
                v.push(f2dot14(i16_at(gdata, hdr_at + 2 * a)?));
            }
            hdr_at += 2 * axis_count;
            v
        } else {
            let si = (tuple_idx & 0x0FFF) as usize;
            if si >= shared_count {
                return None;
            }
            let base = shared_off.checked_add(si.checked_mul(2 * axis_count)?)?;
            let mut v = Vec::with_capacity(axis_count);
            for a in 0..axis_count {
                v.push(f2dot14(i16_at(gvar, base + 2 * a)?));
            }
            v
        };

        let intermediate: Option<(Vec<f64>, Vec<f64>)> = if tuple_idx & 0x4000 != 0 {
            let mut starts = Vec::with_capacity(axis_count);
            let mut ends = Vec::with_capacity(axis_count);
            for a in 0..axis_count {
                starts.push(f2dot14(i16_at(gdata, hdr_at + 2 * a)?));
            }
            hdr_at += 2 * axis_count;
            for a in 0..axis_count {
                ends.push(f2dot14(i16_at(gdata, hdr_at + 2 * a)?));
            }
            hdr_at += 2 * axis_count;
            Some((starts, ends))
        } else {
            None
        };

        let tuple_end = ser_at.checked_add(var_data_size)?;
        let tuple_slice = gdata.get(ser_at..tuple_end)?;
        ser_at = tuple_end;

        let scalar = gvar_tuple_scalar(
            coords,
            &peak,
            intermediate.as_ref().map(|(s, e)| (s.as_slice(), e.as_slice())),
        );
        if scalar == 0.0 {
            continue;
        }

        let (pts_opt, d_at) = if tuple_idx & 0x2000 != 0 {
            let (p, next) = read_packed_points(tuple_slice, 0)?;
            (p, next)
        } else {
            (shared_points.clone(), 0)
        };

        let n_deltas = pts_opt.as_ref().map_or(total_points, Vec::len);
        let (dx_raw, after_x) = read_packed_deltas(tuple_slice, d_at, n_deltas)?;
        let (dy_raw, _) = read_packed_deltas(tuple_slice, after_x, n_deltas)?;

        if let Some(pts) = pts_opt {
            let mut tdx = vec![0.0; total_points];
            let mut tdy = vec![0.0; total_points];
            let mut touched = vec![false; total_points];
            for (k, &pt) in pts.iter().enumerate() {
                if pt < total_points {
                    tdx[pt] = f64::from(dx_raw[k]);
                    tdy[pt] = f64::from(dy_raw[k]);
                    touched[pt] = true;
                }
            }
            if let Some((end_pts, orig_x, orig_y)) = simple_iup {
                let mut start = 0usize;
                for &ep in end_pts {
                    let end = ep as usize;
                    if end < orig_x.len() && start <= end {
                        iup_axis(orig_x, &mut tdx, &touched, start, end);
                        iup_axis(orig_y, &mut tdy, &touched, start, end);
                    }
                    start = end + 1;
                }
            }
            for i in 0..total_points {
                acc_dx[i] += scalar * tdx[i];
                acc_dy[i] += scalar * tdy[i];
            }
        } else {
            for i in 0..total_points {
                acc_dx[i] += scalar * f64::from(dx_raw[i]);
                acc_dy[i] += scalar * f64::from(dy_raw[i]);
            }
        }
    }
    Some((acc_dx, acc_dy))
}

fn default_hmtx(tables: &BTreeMap<Tag, Vec<u8>>, glyph: u16) -> Option<(u16, i16)> {
    let hhea = tables.get(b"hhea")?;
    let hmtx = tables.get(b"hmtx")?;
    let measured = u16_at(hhea, 34).filter(|n| *n > 0)? as usize;
    let g = glyph as usize;
    if g < measured {
        Some((u16_at(hmtx, 4 * g)?, i16_at(hmtx, 4 * g + 2)?))
    } else {
        let adv = u16_at(hmtx, 4 * (measured - 1))?;
        let lsb = i16_at(hmtx, 4 * measured + 2 * (g - measured)).unwrap_or(0);
        Some((adv, lsb))
    }
}

fn default_outline<'a>(tables: &'a BTreeMap<Tag, Vec<u8>>, glyph: u16) -> Option<&'a [u8]> {
    let head = tables.get(b"head")?;
    let loca = tables.get(b"loca")?;
    let glyf = tables.get(b"glyf")?;
    let g = glyph as usize;
    let at = |i: usize| {
        if u16_at(head, 50) == Some(0) {
            u16_at(loca, 2 * i).map(|n| 2 * n as usize)
        } else {
            u32_at(loca, 4 * i)
        }
    };
    glyf.get(at(g)?..at(g + 1)?)
}

/// Compute the instanced `(advanceWidth, lsb)` in font units for `glyph` at normalized `coords`.
pub(crate) fn instanced_metrics(
    tables: &BTreeMap<Tag, Vec<u8>>,
    glyph: u16,
    coords: &[f64],
) -> Option<(u16, i16)> {
    let (def_adv, def_lsb) = default_hmtx(tables, glyph)?;
    if is_default_location(coords) {
        return Some((def_adv, def_lsb));
    }
    if let Some(hvar) = tables.get(b"HVAR") {
        if let Some((adv_d, lsb_d)) = hvar_deltas(hvar, glyph, coords) {
            let adv = (f64::from(def_adv) + adv_d).round().clamp(0.0, f64::from(u16::MAX)) as u16;
            let lsb = (f64::from(def_lsb) + lsb_d.unwrap_or(0.0))
                .round()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            return Some((adv, lsb));
        }
    }
    let Some(gvar) = tables.get(b"gvar") else {
        return Some((def_adv, def_lsb));
    };
    let outline = default_outline(tables, glyph).unwrap_or(&[]);
    let decoded = decode_glyph(outline)?;
    let (n_pts, xmin) = match &decoded {
        DecodedGlyph::Empty => (0, 0i16),
        DecodedGlyph::Simple(s) => (s.xs.len(), s.xmin),
        DecodedGlyph::Composite(c) => (c.components.len(), c.xmin),
    };
    let (acc_dx, _) = gvar_deltas(gvar, glyph, n_pts + 4, None, coords)?;
    let pp0_x = i32::from(xmin) - i32::from(def_lsb);
    let pp1_x = pp0_x + i32::from(def_adv);
    let new_pp0_x = pp0_x + acc_dx[n_pts].round() as i32;
    let new_pp1_x = pp1_x + acc_dx[n_pts + 1].round() as i32;
    let new_adv = (new_pp1_x - new_pp0_x).clamp(0, i32::from(u16::MAX)) as u16;
    Some((new_adv, def_lsb))
}

/// Instanced outline + metrics + bbox for a single glyph.
pub(crate) struct InstancedGlyph {
    pub bytes: Vec<u8>,
    pub advance: u16,
    pub lsb: i16,
    pub bbox: Option<(i16, i16, i16, i16)>,
}

/// Instantiate a single glyph at normalized `coords`. For composite glyphs,
/// `component_bboxes` can be used afterwards to tighten the composite bbox.
pub(crate) fn instance_glyph(
    tables: &BTreeMap<Tag, Vec<u8>>,
    glyph: u16,
    coords: &[f64],
    known_bboxes: &BTreeMap<u16, (i16, i16, i16, i16)>,
) -> Option<InstancedGlyph> {
    let (def_adv, def_lsb) = default_hmtx(tables, glyph)?;
    let outline = default_outline(tables, glyph).unwrap_or(&[]);
    let decoded = decode_glyph(outline)?;
    let gvar = tables.get(b"gvar");
    let hvar = tables.get(b"HVAR");

    let metrics_from_pp = |xmin: i32, new_xmin: i32, d_pp0: f64, d_pp1: f64| -> (u16, i16) {
        let pp0 = xmin - i32::from(def_lsb);
        let pp1 = pp0 + i32::from(def_adv);
        let new_pp0 = pp0 + d_pp0.round() as i32;
        let new_pp1 = pp1 + d_pp1.round() as i32;
        let mut adv = (new_pp1 - new_pp0).clamp(0, i32::from(u16::MAX)) as u16;
        let mut lsb = (new_xmin - new_pp0).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        if let Some(hv) = hvar {
            if let Some((adv_d, lsb_d)) = hvar_deltas(hv, glyph, coords) {
                adv = (f64::from(def_adv) + adv_d).round().clamp(0.0, f64::from(u16::MAX)) as u16;
                if let Some(ld) = lsb_d {
                    lsb = (f64::from(def_lsb) + ld).round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
                }
            }
        }
        (adv, lsb)
    };

    match decoded {
        DecodedGlyph::Empty => {
            let (d0, d1) = gvar
                .and_then(|gv| gvar_deltas(gv, glyph, 4, None, coords))
                .map_or((0.0, 0.0), |(dx, _)| (dx[0], dx[1]));
            let (adv, _) = metrics_from_pp(0, 0, d0, d1);
            Some(InstancedGlyph { bytes: vec![], advance: adv, lsb: 0, bbox: None })
        }
        DecodedGlyph::Simple(s) => {
            let n = s.xs.len();
            let (acc_dx, acc_dy) = gvar
                .and_then(|gv| gvar_deltas(gv, glyph, n + 4, Some((&s.end_pts, &s.xs, &s.ys)), coords))
                .unwrap_or_else(|| (vec![0.0; n + 4], vec![0.0; n + 4]));
            let new_xs: Vec<i32> = (0..n).map(|i| s.xs[i] + acc_dx[i].round() as i32).collect();
            let new_ys: Vec<i32> = (0..n).map(|i| s.ys[i] + acc_dy[i].round() as i32).collect();
            let (bytes, xmin, ymin, xmax, ymax) = encode_simple_glyph(&s.end_pts, &s.flags, &new_xs, &new_ys);
            let (adv, lsb) = metrics_from_pp(i32::from(s.xmin), i32::from(xmin), acc_dx[n], acc_dx[n + 1]);
            Some(InstancedGlyph { bytes, advance: adv, lsb, bbox: Some((xmin, ymin, xmax, ymax)) })
        }
        DecodedGlyph::Composite(mut c) => {
            let n = c.components.len();
            let (acc_dx, acc_dy) = gvar
                .and_then(|gv| gvar_deltas(gv, glyph, n + 4, None, coords))
                .unwrap_or_else(|| (vec![0.0; n + 4], vec![0.0; n + 4]));
            for (ci, comp) in c.components.iter_mut().enumerate() {
                if comp.flags & 0x0002 != 0 {
                    comp.arg1 += acc_dx[ci].round() as i32;
                    comp.arg2 += acc_dy[ci].round() as i32;
                }
            }
            // Recompute composite bbox from instanced component bboxes when available.
            let mut any = false;
            let (mut bxmin, mut bymin, mut bxmax, mut bymax) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
            for comp in &c.components {
                if let Some(&(cx0, cy0, cx1, cy1)) = known_bboxes.get(&comp.glyph_id) {
                    let (ox, oy) = if comp.flags & 0x0002 != 0 { (comp.arg1, comp.arg2) } else { (0, 0) };
                    let (a, b, cc, d) = component_matrix(comp.flags, &comp.transform_bytes);
                    for (px, py) in [(cx0, cy0), (cx1, cy0), (cx0, cy1), (cx1, cy1)] {
                        let tx = (a * f64::from(px) + cc * f64::from(py)).round() as i32 + ox;
                        let ty = (b * f64::from(px) + d * f64::from(py)).round() as i32 + oy;
                        bxmin = bxmin.min(tx);
                        bymin = bymin.min(ty);
                        bxmax = bxmax.max(tx);
                        bymax = bymax.max(ty);
                        any = true;
                    }
                }
            }
            let clamp16 = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            let bbox = if any {
                (clamp16(bxmin), clamp16(bymin), clamp16(bxmax), clamp16(bymax))
            } else {
                (c.xmin, c.ymin, c.xmax, c.ymax)
            };
            let bytes = encode_composite_glyph(&c, bbox);
            let (adv, lsb) = metrics_from_pp(i32::from(c.xmin), i32::from(bbox.0), acc_dx[n], acc_dx[n + 1]);
            Some(InstancedGlyph { bytes, advance: adv, lsb, bbox: Some(bbox) })
        }
    }
}

fn component_matrix(flags: u16, bytes: &[u8]) -> (f64, f64, f64, f64) {
    if flags & 0x0080 != 0 && bytes.len() >= 8 {
        let a = f2dot14(i16_at(bytes, 0).unwrap_or(16384));
        let b = f2dot14(i16_at(bytes, 2).unwrap_or(0));
        let c = f2dot14(i16_at(bytes, 4).unwrap_or(0));
        let d = f2dot14(i16_at(bytes, 6).unwrap_or(16384));
        (a, b, c, d)
    } else if flags & 0x0040 != 0 && bytes.len() >= 4 {
        let a = f2dot14(i16_at(bytes, 0).unwrap_or(16384));
        let d = f2dot14(i16_at(bytes, 2).unwrap_or(16384));
        (a, 0.0, 0.0, d)
    } else if flags & 0x0008 != 0 && bytes.len() >= 2 {
        let s = f2dot14(i16_at(bytes, 0).unwrap_or(16384));
        (s, 0.0, 0.0, s)
    } else {
        (1.0, 0.0, 0.0, 1.0)
    }
}
