//! Standard ligature substitution for PDF glyph runs (STATUS-jas row 613(b)):
//!
//! - **OpenType `GSUB` `liga`**: LookupType 4 (Ligature Substitution Format 1,
//!   Coverage Format 1 & 2) and LookupType 7 (Extension Substitution wrapping
//!   LookupType 4), resolved from `DFLT` / `latn` `defaultLangSys`.
//! - **Apple AAT `morx` Type-2 (Ligature)**: active subtables under
//!   `defaultFlags` (horizontal logical order), used by macOS fonts such as
//!   Zapfino, Baskerville, Palatino, and Times.
//!
//! All table reads are bounds-checked and step-capped so corrupt or adversarial
//! font bytes never panic, hang, or allocate unbounded memory.

use std::collections::{BTreeMap, BTreeSet};

const MAX_LIGA_RULES: usize = 4096;
const MAX_MORX_STACK: usize = 32;
const MAX_MORX_ACT_STEPS: usize = 64;

fn u16_at(t: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(t.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(t: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(t.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// Apply standard ligatures to a shaped glyph run `(text, glyph_id, width_pt)`.
///
/// Where the font has both tables `morx` alone is read, as HarfBuzz (a browser's
/// shaper) and Core Text do; `GSUB` `liga` where it has no `morx`.
/// Substituted glyphs must satisfy `valid(gid)` (in range and drawable).
pub(crate) fn ligate_run(
    gsub: &[u8],
    morx: &[u8],
    items: Vec<(String, u16, f64)>,
    valid: impl Fn(u16) -> bool,
) -> Vec<(String, u16, f64)> {
    if items.len() < 2 {
        return items;
    }
    if matches!(u16_at(morx, 0), Some(2 | 3)) {
        return apply_morx_ligatures(morx, items, &valid);
    }
    apply_gsub_lookups(&parse_gsub_liga_lookups(gsub), items, &valid)
}

// ---------------------------------------------------------------------------
// OpenType GSUB `liga` (LookupType 4 & Extension LookupType 7 -> 4)
// ---------------------------------------------------------------------------

type LigaLookup = BTreeMap<u16, Vec<(Vec<u16>, u16)>>;

fn parse_gsub_liga_lookups(gsub: &[u8]) -> Vec<LigaLookup> {
    let (Some(major), Some(script_off), Some(feature_off), Some(lookup_off)) = (
        u16_at(gsub, 0),
        u16_at(gsub, 4).map(usize::from),
        u16_at(gsub, 6).map(usize::from),
        u16_at(gsub, 8).map(usize::from),
    ) else {
        return Vec::new();
    };
    if major != 1 {
        return Vec::new();
    }

    let feature_indices = collect_script_feature_indices(gsub, script_off).unwrap_or_default();
    let lookup_indices = collect_liga_lookup_indices(gsub, feature_off, &feature_indices);
    if lookup_indices.is_empty() {
        return Vec::new();
    }

    let Some(lookup_count) = u16_at(gsub, lookup_off).map(usize::from) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut total_rules = 0usize;
    for lidx in lookup_indices {
        if lidx >= lookup_count || total_rules >= MAX_LIGA_RULES {
            continue;
        }
        let Some(rel) = u16_at(gsub, lookup_off + 2 + 2 * lidx).map(usize::from) else {
            continue;
        };
        let Some(lo) = lookup_off.checked_add(rel) else {
            continue;
        };
        let mut map: LigaLookup = BTreeMap::new();
        parse_lookup_table(gsub, lo, &mut map, &mut total_rules);
        if !map.is_empty() {
            out.push(map);
        }
    }
    out
}

/// Collect feature indices referenced by `DFLT` or `latn` `defaultLangSys`.
/// None for a font that names neither: it says nothing of Latin letters.
fn collect_script_feature_indices(gsub: &[u8], script_off: usize) -> Option<BTreeSet<usize>> {
    let count = u16_at(gsub, script_off)? as usize;
    let mut picked: Option<usize> = None;
    for i in 0..count.min(256) {
        let rec = script_off.checked_add(2)?.checked_add(6 * i)?;
        let tag = gsub.get(rec..rec + 4)?;
        let rel = u16_at(gsub, rec + 4)? as usize;
        let st = script_off.checked_add(rel)?;
        if tag == b"latn" {
            picked = Some(st);
            break;
        }
        if tag == b"DFLT" && picked.is_none() {
            picked = Some(st);
        }
    }
    let st = picked?;
    let dflt_rel = u16_at(gsub, st)? as usize;
    if dflt_rel == 0 {
        return None;
    }
    let ls = st.checked_add(dflt_rel)?;
    let req = u16_at(gsub, ls + 2)?;
    let fcount = u16_at(gsub, ls + 4)? as usize;
    let mut out = BTreeSet::new();
    if req != 0xFFFF {
        out.insert(req as usize);
    }
    for i in 0..fcount.min(512) {
        if let Some(fi) = u16_at(gsub, ls + 6 + 2 * i) {
            out.insert(fi as usize);
        }
    }
    Some(out)
}

fn collect_liga_lookup_indices(
    gsub: &[u8],
    feature_off: usize,
    allowed: &BTreeSet<usize>,
) -> Vec<usize> {
    let Some(fcount) = u16_at(gsub, feature_off).map(usize::from) else {
        return Vec::new();
    };
    let mut seen = BTreeSet::new();
    for i in 0..fcount.min(1024) {
        if !allowed.contains(&i) {
            continue;
        }
        let Some(rec) = feature_off.checked_add(2).and_then(|o| o.checked_add(6 * i)) else {
            break;
        };
        if gsub.get(rec..rec + 4) != Some(b"liga") {
            continue;
        }
        let Some(rel) = u16_at(gsub, rec + 4).map(usize::from) else {
            continue;
        };
        let Some(ft) = feature_off.checked_add(rel) else {
            continue;
        };
        let Some(lcount) = u16_at(gsub, ft + 2).map(usize::from) else {
            continue;
        };
        for j in 0..lcount.min(256) {
            if let Some(li) = u16_at(gsub, ft + 4 + 2 * j) {
                seen.insert(li as usize);
            }
        }
    }
    seen.into_iter().collect()
}

fn parse_lookup_table(gsub: &[u8], lo: usize, out: &mut LigaLookup, total_rules: &mut usize) {
    let (Some(ltype), Some(scount)) = (u16_at(gsub, lo), u16_at(gsub, lo + 4).map(usize::from))
    else {
        return;
    };
    for i in 0..scount.min(256) {
        if *total_rules >= MAX_LIGA_RULES {
            return;
        }
        let Some(srel) = u16_at(gsub, lo + 6 + 2 * i).map(usize::from) else {
            continue;
        };
        let Some(so) = lo.checked_add(srel) else {
            continue;
        };
        match ltype {
            4 => parse_ligature_subtable(gsub, so, out, total_rules),
            7 => {
                // ExtensionSubstFormat1: format=1, extLookupType(u16), extOffset(u32)
                if u16_at(gsub, so) == Some(1)
                    && u16_at(gsub, so + 2) == Some(4)
                    && let Some(ext_rel) = u32_at(gsub, so + 4).map(|n| n as usize)
                    && let Some(target) = so.checked_add(ext_rel)
                {
                    parse_ligature_subtable(gsub, target, out, total_rules);
                }
            }
            _ => {}
        }
    }
}

fn parse_coverage(gsub: &[u8], cov: usize) -> Vec<u16> {
    match u16_at(gsub, cov) {
        Some(1) => {
            let count = u16_at(gsub, cov + 2).unwrap_or(0) as usize;
            (0..count.min(MAX_LIGA_RULES))
                .filter_map(|i| u16_at(gsub, cov + 4 + 2 * i))
                .collect()
        }
        Some(2) => {
            let count = u16_at(gsub, cov + 2).unwrap_or(0) as usize;
            let mut out = Vec::new();
            for i in 0..count.min(MAX_LIGA_RULES) {
                let Some(rec) = cov.checked_add(4).and_then(|o| o.checked_add(6 * i)) else {
                    break;
                };
                let (Some(start), Some(end)) = (u16_at(gsub, rec), u16_at(gsub, rec + 2)) else {
                    break;
                };
                if end < start {
                    continue;
                }
                for g in start..=end {
                    out.push(g);
                    if out.len() >= MAX_LIGA_RULES {
                        return out;
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

fn parse_ligature_subtable(
    gsub: &[u8],
    so: usize,
    out: &mut LigaLookup,
    total_rules: &mut usize,
) {
    if u16_at(gsub, so) != Some(1) {
        return;
    }
    let (Some(cov_rel), Some(set_count)) = (
        u16_at(gsub, so + 2).map(usize::from),
        u16_at(gsub, so + 4).map(usize::from),
    ) else {
        return;
    };
    let Some(cov_off) = so.checked_add(cov_rel) else {
        return;
    };
    let first_glyphs = parse_coverage(gsub, cov_off);
    let n = first_glyphs.len().min(set_count);
    for (idx, &first) in first_glyphs.iter().take(n).enumerate() {
        if *total_rules >= MAX_LIGA_RULES {
            return;
        }
        let Some(ls_rel) = u16_at(gsub, so + 6 + 2 * idx).map(usize::from) else {
            continue;
        };
        let Some(lso) = so.checked_add(ls_rel) else {
            continue;
        };
        let Some(lcount) = u16_at(gsub, lso).map(usize::from) else {
            continue;
        };
        let entry = out.entry(first).or_default();
        for j in 0..lcount.min(256) {
            if *total_rules >= MAX_LIGA_RULES {
                return;
            }
            let Some(lig_rel) = u16_at(gsub, lso + 2 + 2 * j).map(usize::from) else {
                continue;
            };
            let Some(ligo) = lso.checked_add(lig_rel) else {
                continue;
            };
            let (Some(lig_glyph), Some(comp_count)) = (u16_at(gsub, ligo), u16_at(gsub, ligo + 2))
            else {
                continue;
            };
            let comp_count = comp_count as usize;
            if comp_count < 2 || comp_count > 32 {
                continue;
            }
            let mut rest = Vec::with_capacity(comp_count - 1);
            let mut ok = true;
            for k in 0..(comp_count - 1) {
                match u16_at(gsub, ligo + 4 + 2 * k) {
                    Some(g) => rest.push(g),
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                entry.push((rest, lig_glyph));
                *total_rules += 1;
            }
        }
    }
}

fn apply_gsub_lookups(
    lookups: &[LigaLookup],
    mut items: Vec<(String, u16, f64)>,
    valid: &impl Fn(u16) -> bool,
) -> Vec<(String, u16, f64)> {
    for lookup in lookups {
        let mut next = Vec::with_capacity(items.len());
        let mut i = 0;
        while i < items.len() {
            let mut matched = None;
            if let Some(rules) = lookup.get(&items[i].1) {
                for (rest, lig_gid) in rules {
                    let span = 1 + rest.len();
                    if i + span <= items.len()
                        && valid(*lig_gid)
                        && rest
                            .iter()
                            .enumerate()
                            .all(|(k, &want)| items[i + 1 + k].1 == want)
                    {
                        matched = Some((span, *lig_gid));
                        break;
                    }
                }
            }
            if let Some((span, lig_gid)) = matched {
                let mut text = String::new();
                let mut wide = 0.0;
                for item in &items[i..i + span] {
                    text.push_str(&item.0);
                    wide += item.2;
                }
                next.push((text, lig_gid, wide));
                i += span;
            } else {
                next.push(items[i].clone());
                i += 1;
            }
        }
        items = next;
    }
    items
}

// ---------------------------------------------------------------------------
// Apple AAT `morx` Type-2 (Ligature subtable)
// ---------------------------------------------------------------------------

fn aat_lookup(buf: &[u8], off: usize, gid: u16) -> u16 {
    let Some(fmt) = u16_at(buf, off) else {
        return 1;
    };
    match fmt {
        0 => u16_at(buf, off + 2 + 2 * gid as usize).unwrap_or(1),
        2 => {
            let (Some(us), Some(nu)) = (u16_at(buf, off + 2), u16_at(buf, off + 4)) else {
                return 1;
            };
            let (us, nu) = (us as usize, nu as usize);
            if us < 6 {
                return 1;
            }
            for i in 0..nu.min(4096) {
                let Some(p) = off.checked_add(12).and_then(|o| o.checked_add(i * us)) else {
                    break;
                };
                let (Some(last), Some(first), Some(val)) =
                    (u16_at(buf, p), u16_at(buf, p + 2), u16_at(buf, p + 4))
                else {
                    break;
                };
                if first <= gid && gid <= last {
                    return val;
                }
            }
            1
        }
        4 => {
            let (Some(us), Some(nu)) = (u16_at(buf, off + 2), u16_at(buf, off + 4)) else {
                return 1;
            };
            let (us, nu) = (us as usize, nu as usize);
            if us < 6 {
                return 1;
            }
            for i in 0..nu.min(4096) {
                let Some(p) = off.checked_add(12).and_then(|o| o.checked_add(i * us)) else {
                    break;
                };
                let (Some(last), Some(first), Some(voff)) =
                    (u16_at(buf, p), u16_at(buf, p + 2), u16_at(buf, p + 4))
                else {
                    break;
                };
                if first <= gid && gid <= last {
                    let idx = (gid - first) as usize;
                    return off
                        .checked_add(voff as usize)
                        .and_then(|o| o.checked_add(2 * idx))
                        .and_then(|o| u16_at(buf, o))
                        .unwrap_or(1);
                }
            }
            1
        }
        6 => {
            let (Some(us), Some(nu)) = (u16_at(buf, off + 2), u16_at(buf, off + 4)) else {
                return 1;
            };
            let (us, nu) = (us as usize, nu as usize);
            if us < 4 {
                return 1;
            }
            for i in 0..nu.min(4096) {
                let Some(p) = off.checked_add(12).and_then(|o| o.checked_add(i * us)) else {
                    break;
                };
                let (Some(g), Some(val)) = (u16_at(buf, p), u16_at(buf, p + 2)) else {
                    break;
                };
                if g == gid {
                    return val;
                }
            }
            1
        }
        8 => {
            let (Some(first), Some(count)) = (u16_at(buf, off + 2), u16_at(buf, off + 4)) else {
                return 1;
            };
            if gid >= first && (gid - first) < count {
                return u16_at(buf, off + 6 + 2 * (gid - first) as usize).unwrap_or(1);
            }
            1
        }
        _ => 1,
    }
}

fn apply_morx_ligatures(
    morx: &[u8],
    mut items: Vec<(String, u16, f64)>,
    valid: &impl Fn(u16) -> bool,
) -> Vec<(String, u16, f64)> {
    let (Some(version), Some(nchains)) = (u16_at(morx, 0), u32_at(morx, 4)) else {
        return items;
    };
    if version < 2 || version > 3 {
        return items;
    }
    let mut off = 8usize;
    for _ in 0..nchains.min(32) {
        let (Some(default_flags), Some(clen), Some(nfeat), Some(nsub)) = (
            u32_at(morx, off),
            u32_at(morx, off + 4).map(|n| n as usize),
            u32_at(morx, off + 8).map(|n| n as usize),
            u32_at(morx, off + 12).map(|n| n as usize),
        ) else {
            break;
        };
        if clen < 16 || off.checked_add(clen).is_none_or(|end| end > morx.len()) {
            break;
        }
        let Some(mut so) = off.checked_add(16).and_then(|o| o.checked_add(nfeat.checked_mul(12)?))
        else {
            break;
        };
        let chain_end = off + clen;
        for _ in 0..nsub.min(64) {
            if so + 12 > chain_end {
                break;
            }
            let (Some(slen), Some(cov), Some(sflags)) = (
                u32_at(morx, so).map(|n| n as usize),
                u32_at(morx, so + 4),
                u32_at(morx, so + 8),
            ) else {
                break;
            };
            if slen < 12 || so.checked_add(slen).is_none_or(|end| end > chain_end) {
                break;
            }
            let stype = cov & 0xFF;
            let horizontal_logical = (cov & 0xC000_0000) == 0;
            if stype == 2 && horizontal_logical && (sflags & default_flags) != 0 {
                items = run_morx_type2(morx, so, so + slen, items, valid);
            }
            so += slen;
        }
        off = chain_end;
    }
    items
}

fn run_morx_type2(
    morx: &[u8],
    sub_off: usize,
    sub_end: usize,
    items: Vec<(String, u16, f64)>,
    valid: &impl Fn(u16) -> bool,
) -> Vec<(String, u16, f64)> {
    let hdr = sub_off + 12;
    if hdr + 28 > sub_end {
        return items;
    }
    let (
        Some(nclasses),
        Some(ct_off),
        Some(sa_off),
        Some(et_off),
        Some(la_off),
        Some(comp_off),
        Some(lig_off),
    ) = (
        u32_at(morx, hdr).map(|n| n as usize),
        u32_at(morx, hdr + 4).map(|n| n as usize),
        u32_at(morx, hdr + 8).map(|n| n as usize),
        u32_at(morx, hdr + 12).map(|n| n as usize),
        u32_at(morx, hdr + 16).map(|n| n as usize),
        u32_at(morx, hdr + 20).map(|n| n as usize),
        u32_at(morx, hdr + 24).map(|n| n as usize),
    )
    else {
        return items;
    };
    if nclasses == 0 || nclasses > 4096 {
        return items;
    }

    let mut slots: Vec<Option<(String, u16, f64)>> = items.into_iter().map(Some).collect();
    let mut state: usize = 0;
    let mut stack: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    let max_steps = slots.len().saturating_mul(16).max(64);
    let mut steps = 0usize;

    while i <= slots.len() && steps < max_steps {
        steps += 1;
        let cls = if i == slots.len() {
            0usize
        } else {
            match &slots[i] {
                None => 2,
                Some((_, gid, _)) => {
                    let c = hdr
                        .checked_add(ct_off)
                        .filter(|&o| o < sub_end)
                        .map(|o| aat_lookup(morx, o, *gid) as usize)
                        .unwrap_or(1);
                    if c < nclasses { c } else { 1 }
                }
            }
        };
        let Some(sa_pos) = hdr
            .checked_add(sa_off)
            .and_then(|o| o.checked_add(state.checked_mul(nclasses)?.checked_add(cls)?.checked_mul(2)?))
        else {
            break;
        };
        if sa_pos + 2 > sub_end {
            break;
        }
        let Some(eidx) = u16_at(morx, sa_pos).map(usize::from) else {
            break;
        };
        let Some(epos) = hdr.checked_add(et_off).and_then(|o| o.checked_add(eidx.checked_mul(6)?)) else {
            break;
        };
        if epos + 6 > sub_end {
            break;
        }
        let (Some(new_state), Some(flags), Some(lig_act_idx)) = (
            u16_at(morx, epos).map(usize::from),
            u16_at(morx, epos + 2),
            u16_at(morx, epos + 4).map(usize::from),
        ) else {
            break;
        };

        // 0x8000 = SET_COMPONENT
        if (flags & 0x8000) != 0 && i < slots.len() {
            if stack.len() >= MAX_MORX_STACK {
                stack.remove(0);
            }
            stack.push(i);
        }

        // 0x2000 = PERFORM_ACTION
        if (flags & 0x2000) != 0 {
            let mut act_i = lig_act_idx;
            let mut accum: usize = 0;
            let mut absorbed: Vec<(usize, String, f64)> = Vec::new();
            let mut act_steps = 0usize;
            while act_steps < MAX_MORX_ACT_STEPS {
                act_steps += 1;
                let Some(apos) = hdr.checked_add(la_off).and_then(|o| o.checked_add(act_i.checked_mul(4)?)) else {
                    break;
                };
                if apos + 4 > sub_end {
                    break;
                }
                let Some(act) = u32_at(morx, apos) else {
                    break;
                };
                let is_last = (act & 0x8000_0000) != 0;
                let is_store = (act & 0x4000_0000) != 0;
                let mut off30 = (act & 0x3FFF_FFFF) as i32;
                if (off30 & 0x2000_0000) != 0 {
                    off30 -= 0x4000_0000;
                }
                let Some(pos) = stack.pop() else {
                    break;
                };
                let Some((_, cur_gid, _)) = &slots[pos] else {
                    if is_last { break; }
                    act_i += 1;
                    continue;
                };
                let comp_idx = off30 as isize + *cur_gid as isize;
                if comp_idx < 0 {
                    break;
                }
                let Some(cpos) = hdr
                    .checked_add(comp_off)
                    .and_then(|o| o.checked_add((comp_idx as usize).checked_mul(2)?))
                else {
                    break;
                };
                if cpos + 2 > sub_end {
                    break;
                }
                let Some(comp_val) = u16_at(morx, cpos).map(usize::from) else {
                    break;
                };
                accum = accum.wrapping_add(comp_val);

                if is_last || is_store {
                    let Some(lpos) = hdr
                        .checked_add(lig_off)
                        .and_then(|o| o.checked_add(accum.checked_mul(2)?))
                    else {
                        break;
                    };
                    if lpos + 2 > sub_end {
                        break;
                    }
                    let Some(lig_gid) = u16_at(morx, lpos) else {
                        break;
                    };
                    if valid(lig_gid) {
                        if let Some((own_text, _, own_w)) = slots[pos].take() {
                            absorbed.push((pos, own_text, own_w));
                            absorbed.sort_by_key(|(p, _, _)| *p);
                            let mut text = String::new();
                            let mut wide = 0.0;
                            for (_, t, w) in absorbed.drain(..) {
                                text.push_str(&t);
                                wide += w;
                            }
                            slots[pos] = Some((text, lig_gid, wide));
                        }
                        if stack.len() < MAX_MORX_STACK {
                            stack.push(pos);
                        }
                    } else {
                        // Invalid target glyph: restore absorbed slots intact and abort action.
                        for (p, t, w) in absorbed.drain(..) {
                            if slots[p].is_none() {
                                slots[p] = Some((t, 0, w));
                            }
                        }
                        break;
                    }
                } else if let Some((t, _, w)) = slots[pos].take() {
                    absorbed.push((pos, t, w));
                }

                act_i += 1;
                if is_last {
                    break;
                }
            }
        }

        state = new_state;
        // 0x4000 = DONT_ADVANCE
        if (flags & 0x4000) == 0 {
            i += 1;
        }
    }

    slots.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::font_file::FontFile;

    /// Build a GSUB table with `liga` using Coverage Format 2 (range) and
    /// Extension LookupType 7 wrapping LookupType 4, plus two ligature rules
    /// (`f+f+i -> 10` longest first, `f+f -> 9`).
    fn synth_gsub_ext_cov2() -> Vec<u8> {
        let mut out = Vec::new();
        let push_u16 = |v: &mut Vec<u8>, n: u16| v.extend_from_slice(&n.to_be_bytes());
        let push_u32 = |v: &mut Vec<u8>, n: u32| v.extend_from_slice(&n.to_be_bytes());
        // Header: scriptList=10, featureList=38, lookupList=52
        for v in [1u16, 0, 10, 38, 52] { push_u16(&mut out, v); }
        // ScriptList at 10: 1 script "latn" -> +8 -> defaultLangSys +4 -> feature 0
        push_u16(&mut out, 1);
        out.extend_from_slice(b"latn");
        push_u16(&mut out, 8);
        push_u16(&mut out, 4);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0xFFFF);
        push_u16(&mut out, 1);
        push_u16(&mut out, 0);
        out.resize(38, 0);
        // FeatureList at 38: 1 feature "liga" -> +8 -> lookup 0
        push_u16(&mut out, 1);
        out.extend_from_slice(b"liga");
        push_u16(&mut out, 8);
        push_u16(&mut out, 0);
        push_u16(&mut out, 1);
        push_u16(&mut out, 0);
        // LookupList at 52: 1 lookup -> +4
        push_u16(&mut out, 1);
        push_u16(&mut out, 4);
        // LookupTable at 56: type=7 (Extension), flag=0, subtableCount=1, subtableOffset=8 -> 64
        push_u16(&mut out, 7);
        push_u16(&mut out, 0);
        push_u16(&mut out, 1);
        push_u16(&mut out, 8);
        // ExtensionSubstFormat1 at 64 (8 bytes): format=1, extLookupType=4, extOffset=8 -> 72
        push_u16(&mut out, 1);
        push_u16(&mut out, 4);
        push_u32(&mut out, 8);
        // LigatureSubstFormat1 at 72: format=1, covOff=8 (->80), ligSetCount=1, ligSetOff=18 (->90)
        push_u16(&mut out, 1);
        push_u16(&mut out, 8);
        push_u16(&mut out, 1);
        push_u16(&mut out, 18);
        // CoverageFormat2 at 80 (10 bytes): format=2, rangeCount=1, start=1, end=1, startCovIdx=0
        push_u16(&mut out, 2);
        push_u16(&mut out, 1);
        push_u16(&mut out, 1);
        push_u16(&mut out, 1);
        push_u16(&mut out, 0);
        // LigatureSet at 90: ligCount=2, ligOff[0]=6 (->96), ligOff[1]=14 (->104)
        push_u16(&mut out, 2);
        push_u16(&mut out, 6);
        push_u16(&mut out, 14);
        // Ligature 0 at 96 (8 bytes): lig=10, compCount=3, comps=[1, 2] (f+f+i -> 10)
        push_u16(&mut out, 10);
        push_u16(&mut out, 3);
        push_u16(&mut out, 1);
        push_u16(&mut out, 2);
        // Ligature 1 at 104 (6 bytes): lig=9, compCount=2, comps=[1] (f+f -> 9)
        push_u16(&mut out, 9);
        push_u16(&mut out, 2);
        push_u16(&mut out, 1);
        out
    }

    #[test]
    fn gsub_extension_and_coverage_format2_match_longest_first() {
        let gsub = synth_gsub_ext_cov2();
        let run = vec![
            ("f".into(), 1, 3.0),
            ("f".into(), 1, 3.0),
            ("i".into(), 2, 2.0),
            (" ".into(), 3, 2.5),
            ("f".into(), 1, 3.0),
            ("f".into(), 1, 3.0),
        ];
        let out = ligate_run(&gsub, &[], run, |g| g > 0 && g < 20);
        assert_eq!(out, vec![
            ("ffi".into(), 10, 8.0),
            (" ".into(), 3, 2.5),
            ("ff".into(), 9, 6.0),
        ]);
    }

    fn an_ffi() -> Vec<(String, u16, f64)> {
        vec![("f".into(), 1, 3.0), ("f".into(), 1, 3.0), ("i".into(), 2, 2.0)]
    }

    /// A font that names neither its Latin script nor a default one says nothing of
    /// Latin letters: HarfBuzz joins none of `office` in Laila, whose scripts are those
    /// of India.
    #[test]
    fn a_script_the_font_does_not_name_joins_nothing() {
        let joined = |gsub: &[u8]| ligate_run(gsub, &[], an_ffi(), |g| g > 0 && g < 20).len() == 1;
        let mut gsub = synth_gsub_ext_cov2();
        assert_eq!(&gsub[12..16], b"latn");
        assert!(joined(&gsub), "control: its Latin script");
        gsub[12..16].copy_from_slice(b"DFLT");
        assert!(joined(&gsub), "control: the default script");
        gsub[12..16].copy_from_slice(b"dev2");
        assert!(!joined(&gsub), "another script alone");
        gsub[12..16].copy_from_slice(b"DFLT");
        gsub[18..20].copy_from_slice(&[0, 0]);
        assert!(!joined(&gsub), "a default script with no language of its own");
    }

    /// Where a font has both tables `morx` speaks, as in HarfBuzz and Core Text: what
    /// `GSUB` alone would join stays apart.
    #[test]
    fn a_font_with_both_tables_is_read_by_morx() {
        let gsub = synth_gsub_ext_cov2();
        // One chain, with nothing in it.
        let morx = [0u8, 2, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0];
        let run = |morx: &[u8]| ligate_run(&gsub, morx, an_ffi(), |g| g > 0 && g < 20).len();
        assert_eq!((run(&[]), run(&morx), run(&[0xff; 24])), (1, 3, 1), "no morx, a morx, and bytes that are none");
        // Futura Bold has an ffi in GSUB and none in morx: `hb-shape` gives o f fi c e.
        if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Supplemental/Futura.ttc")
            && let Some(font) = FontFile::read(&bytes, "Futura-Bold")
        {
            let items = "office".chars().map(|c| (c.to_string(), font.glyph(c).unwrap(), 5.0)).collect();
            assert_eq!(font.ligate(items).iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), ["o", "f", "fi", "c", "e"]);
        }
    }

    #[test]
    fn corrupt_gsub_and_morx_never_panic_or_hang() {
        let seed = vec![("a".into(), 1, 5.0), ("b".into(), 2, 5.0)];
        for bad in [
            vec![],
            vec![0, 1],
            vec![0xFF; 64],
            vec![0, 1, 0, 0, 0, 10, 0, 10, 0, 10, 0xFF, 0xFF, 0xFF, 0xFF],
            vec![0, 2, 0, 0, 0, 0, 0, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 28, 0, 0, 0, 0, 0, 0, 0, 1],
        ] {
            let r1 = ligate_run(&bad, &[], seed.clone(), |_| true);
            assert_eq!(r1.len(), 2);
            let r2 = ligate_run(&[], &bad, seed.clone(), |_| true);
            assert_eq!(r2.len(), 2);
        }
    }

    #[test]
    fn system_fonts_gsub_and_zapfino_morx_ligate_when_present() {
        for (path, ps_name) in [
            ("/System/Library/Fonts/Supplemental/STIXGeneral.otf", "STIXGeneral-Regular"),
            ("/System/Library/Fonts/Supplemental/Trattatello.ttf", "Trattatello"),
        ] {
            if let Ok(bytes) = std::fs::read(path)
                && let Some(font) = FontFile::read(&bytes, ps_name)
            {
                let items: Vec<(String, u16, f64)> = "ffi fi fl".chars()
                    .map(|c| (c.to_string(), font.glyph(c).unwrap(), 5.0))
                    .collect();
                let out = font.ligate(items);
                assert_eq!(out.len(), 5, "{ps_name}: expected ffi, space, fi, space, fl: {out:?}");
                assert_eq!(out[0].0, "ffi");
                assert_eq!(out[2].0, "fi");
                assert_eq!(out[4].0, "fl");
                assert!((out[0].2 - 15.0).abs() < 1e-9);
            }
        }
        let zf_path = "/System/Library/Fonts/Supplemental/Zapfino.ttf";
        if let Ok(bytes) = std::fs::read(zf_path) {
            let font = FontFile::read(&bytes, "Zapfino").expect("Zapfino");
            let z_items: Vec<(String, u16, f64)> = "Zapfino".chars()
                .map(|c| (c.to_string(), font.glyph(c).unwrap(), 4.0))
                .collect();
            let z_out = font.ligate(z_items);
            assert_eq!(z_out.len(), 1, "Zapfino word ligature should collapse to 1 glyph: {z_out:?}");
            assert_eq!(z_out[0].0, "Zapfino");
            assert!((z_out[0].2 - 28.0).abs() < 1e-9);

            let ffi_items: Vec<(String, u16, f64)> = "ffi".chars()
                .map(|c| (c.to_string(), font.glyph(c).unwrap(), 3.0))
                .collect();
            let ffi_out = font.ligate(ffi_items);
            assert_eq!(ffi_out.len(), 1, "Zapfino ffi should collapse to 1 glyph: {ffi_out:?}");
            assert_eq!(ffi_out[0].0, "ffi");
            assert!((ffi_out[0].2 - 9.0).abs() < 1e-9);
        }
    }
}
