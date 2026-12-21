//! A font's file, read and cut for the page (PRINT.md, Letters): which glyph draws a
//! letter, how wide it is, and a file that holds the glyphs a page uses and no more.
//!
//! Two kinds of outline are known: `glyf`, which is cut, and `CFF `, whose glyphs stay
//! where they are and are emptied. A glyph keeps its number, so what points at it does
//! too. Nothing here trusts the file: a number that points outside it is no answer.

use std::collections::{BTreeMap, BTreeSet};

pub(crate) type Tag = [u8; 4];

/// The tables a page needs of a font.
pub const TABLES: [&Tag; 21] = [b"head", b"hhea", b"maxp", b"hmtx", b"cmap", b"OS/2", b"post", b"name",
                                b"loca", b"glyf", b"cvt ", b"fpgm", b"prep", b"CFF ", b"fvar", b"gvar", b"avar", b"HVAR", b"sbix",
                                b"GSUB", b"morx"];

fn u16_at(t: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(t.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn i16_at(t: &[u8], at: usize) -> Option<i16> {
    u16_at(t, at).map(|n| n as i16)
}

fn u32_at(t: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(t.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// A face whose letters may be put in another file, and can be.
#[derive(Debug, Clone, PartialEq)]
pub struct FontFile {
    tables: BTreeMap<Tag, Vec<u8>>,
    /// Where in `cmap` the letters are, and whether they are a symbol font's.
    letters: (usize, bool),
    glyphs: u16,
    cff: Option<Cff>,
    /// Normalized variation coordinates (`fvar` + `avar`), empty at the default instance.
    location: Vec<f64>,
    /// PostScript name of an instanced variable face, if instantiated away from default.
    instance_name: Option<String>,
    /// CSS weight of an instanced variable face, if instantiated away from default.
    weight_override: Option<u16>,
}

impl FontFile {
    /// The face of that PostScript name in a file or a collection of them; the first
    /// where none has the name. When a variable font holds a named instance matching
    /// `name` (such as `Skia-Regular_Bold`), it is instantiated at that instance.
    pub fn read(file: &[u8], name: &str) -> Option<Self> {
        let face = |at: usize| {
            let n = u16_at(file, at.checked_add(4)?)? as usize;
            let dir = file.get(at..)?.get(12..12 + 16 * n)?;
            let table = |tag: &Tag| {
                let entry = dir.chunks(16).find(|e| e[..4] == *tag)?;
                let (from, len) = (u32_at(entry, 8)?, u32_at(entry, 12)?);
                Some(file.get(from..from.checked_add(len)?)?.to_vec())
            };
            Self::from_tables(table)
        };
        if file.get(..4)? != b"ttcf" {
            let f = face(0)?;
            return Some(if f.varies() && f.name() != name { f.at_name(name).unwrap_or(f) } else { f });
        }
        let at: Vec<usize> = (0..u32_at(file, 8)?.min(256)).map_while(|i| u32_at(file, 12 + 4 * i)).collect();
        at.iter().find_map(|a| face(*a).filter(|f| f.name() == name))
            .or_else(|| at.iter().find_map(|a| face(*a).and_then(|f| f.at_name(name))))
            .or_else(|| face(*at.first()?))
    }

    /// The face whose tables `table` gives. None for one that may not be embedded, or
    /// that has no outlines of the two kinds.
    pub fn from_tables(mut table: impl FnMut(&Tag) -> Option<Vec<u8>>) -> Option<Self> {
        let mut f = Self {
            tables: BTreeMap::new(),
            letters: (0, false),
            glyphs: 0,
            cff: None,
            location: Vec::new(),
            instance_name: None,
            weight_override: None,
        };
        // What a face may be used for is asked before its outlines are fetched.
        for tag in [b"head", b"hhea", b"maxp", b"hmtx", b"cmap", b"OS/2"] {
            if let Some(t) = table(tag) { f.tables.insert(*tag, t); }
        }
        // "Restricted" (and nothing milder beside it), or bitmaps only.
        let rights = u16_at(f.table(b"OS/2"), 8).unwrap_or(0);
        if rights & 0xe == 2 || rights & 0x200 != 0 { return None; }
        f.glyphs = u16_at(f.table(b"maxp"), 4).filter(|n| *n > 0)?;
        f.letters = letters_of(f.table(b"cmap"))?;
        (f.units()?, f.measured()?);
        for tag in TABLES {
            if !f.tables.contains_key(tag) && let Some(t) = table(tag) { f.tables.insert(*tag, t); }
        }
        if f.tables.contains_key(b"CFF ") {
            f.cff = Some(Cff::read(f.table(b"CFF "))?);
        } else if f.tables.contains_key(b"sbix") || f.outline(0).is_none() {
            return None;
        }
        Some(f)
    }

    fn table(&self, tag: &Tag) -> &[u8] {
        self.tables.get(tag).map_or(&[], |t| t)
    }

    fn units(&self) -> Option<f64> {
        u16_at(self.table(b"head"), 18).filter(|n| *n > 0).map(f64::from)
    }

    /// How many glyphs have a width of their own; the rest have the last one's.
    fn measured(&self) -> Option<u16> {
        let n = u16_at(self.table(b"hhea"), 34).filter(|n| *n > 0)?;
        (self.table(b"hmtx").len() >= 4 * n as usize).then_some(n)
    }

    /// A number of the font's own units, in thousandths of the size.
    fn thousandths(&self, n: f64) -> f64 {
        n * 1000.0 / self.units().unwrap_or(1000.0)
    }

    /// The PostScript name.
    pub fn name(&self) -> String {
        if let Some(name) = &self.instance_name {
            return name.clone();
        }
        let t = self.table(b"name");
        let texts = u16_at(t, 4).unwrap_or(0) as usize;
        let read = |at: usize| {
            let (platform, id) = (u16_at(t, at)?, u16_at(t, at + 6)?);
            let (len, from) = (u16_at(t, at + 8)? as usize, texts + u16_at(t, at + 10)? as usize);
            let text = t.get(from..from + len)?;
            (id == 6).then(|| text.iter().skip(if platform == 1 { 0 } else { 1 }).step_by(if platform == 1 { 1 } else { 2 })
                .map(|b| *b as char).filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).collect::<String>())
        };
        (0..u16_at(t, 2).unwrap_or(0) as usize).find_map(|i| read(6 + 12 * i)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Font".into())
    }

    /// Instantiate a variable TrueType face at a named instance matching `name`
    /// (such as `"Skia-Regular_Bold"`). Returns `None` if not variable or no
    /// named instance matches.
    pub fn at_name(&self, name: &str) -> Option<Self> {
        if self.cff.is_some() || !self.varies() {
            return None;
        }
        let fvar = super::font_vary::parse_fvar(self.table(b"fvar"), self.table(b"name"))?;
        let avar = self.tables.get(b"avar").map(Vec::as_slice);
        let (coords, ps_name, weight) = super::font_vary::resolve_by_name(&fvar, avar, &self.name(), name)?;
        Some(self.with_location(coords, ps_name, weight))
    }

    /// Instantiate a variable TrueType face at a CSS weight (e.g. 700 for bold).
    /// Returns `None` if the face is not a TrueType variable font with a weight
    /// axis or matching named instance.
    pub fn at_weight(&self, weight: u16) -> Option<Self> {
        if self.cff.is_some() || !self.varies() {
            return None;
        }
        let fvar = super::font_vary::parse_fvar(self.table(b"fvar"), self.table(b"name"))?;
        let avar = self.tables.get(b"avar").map(Vec::as_slice);
        let (coords, ps_name, w) = super::font_vary::resolve_by_weight(&fvar, avar, &self.name(), weight)?;
        Some(self.with_location(coords, ps_name, w))
    }

    fn with_location(&self, coords: Vec<f64>, ps_name: String, weight: u16) -> Self {
        let mut out = self.clone();
        if super::font_vary::is_default_location(&coords) {
            out.location.clear();
            out.instance_name = None;
            out.weight_override = None;
        } else {
            out.location = coords;
            out.instance_name = if ps_name.is_empty() { None } else { Some(ps_name) };
            out.weight_override = Some(weight);
        }
        out
    }

    /// The glyph that draws a letter. None where the face has not the letter, or has
    /// a place for it and nothing in it, as a font of coloured pictures does.
    pub fn glyph(&self, c: char) -> Option<u16> {
        let (at, symbols) = self.letters;
        let cmap = self.table(b"cmap").get(at..)?;
        let of = |c: u32| glyph_in(cmap, c).filter(|g| *g != 0 && *g < self.glyphs);
        let g = of(c as u32).or_else(|| of(0xf000 + c as u32).filter(|_| symbols && (c as u32) < 0x100))?;
        let blank = self.cff.is_none() && self.outline(g).is_none_or(<[u8]>::is_empty);
        (!blank || c.is_whitespace() || self.advance(g) == 0.0).then_some(g)
    }

    /// Apply standard ligatures (`GSUB` `liga`, or AAT `morx` Type-2) to a
    /// glyph run `(text, glyph_id, width_pt)` before emitting PDF TJ operators.
    pub fn ligate(&self, items: Vec<(String, u16, f64)>) -> Vec<(String, u16, f64)> {
        super::font_liga::ligate_run(self.table(b"GSUB"), self.table(b"morx"), items, |g| {
            g != 0
                && g < self.glyphs
                && (self.cff.is_some() || !self.outline(g).is_none_or(<[u8]>::is_empty))
        })
    }

    /// How far a glyph moves the pen, in thousandths of the size.
    pub fn advance(&self, glyph: u16) -> f64 {
        if !self.location.is_empty() {
            if let Some((adv, _)) = super::font_vary::instanced_metrics(&self.tables, glyph, &self.location) {
                return self.thousandths(f64::from(adv));
            }
        }
        let i = glyph.min(self.measured().unwrap_or(1) - 1) as usize;
        self.thousandths(u16_at(self.table(b"hmtx"), 4 * i).unwrap_or(0).into())
    }

    /// Whether it is a face that can be any weight or width, whose outlines are those of one.
    pub fn varies(&self) -> bool {
        self.tables.contains_key(b"fvar")
    }

    pub fn weight(&self) -> u16 {
        self.weight_override.unwrap_or_else(|| u16_at(self.table(b"OS/2"), 4).unwrap_or(400))
    }

    /// The number by which a page calls a glyph: a font ordered by character
    /// collection has its own (PDF 1.7, 9.7.4.2).
    pub fn code(&self, glyph: u16) -> u16 {
        self.cff.as_ref().and_then(|c| c.codes.as_ref()).map_or(glyph, |codes| codes.get(glyph as usize).copied().unwrap_or(0))
    }

    pub fn is_cff(&self) -> bool {
        self.cff.is_some()
    }

    /// What a PDF says of a font beside its name and its file.
    pub fn description(&self) -> String {
        let (head, post, os2) = (self.table(b"head"), self.table(b"post"), self.table(b"OS/2"));
        let n = |t: &[u8], at: usize| self.thousandths(i16_at(t, at).unwrap_or(0).into()).round();
        let angle = u32_at(post, 4).map_or(0.0, |a| a as u32 as i32 as f64 / 65536.0);
        let fixed = u32_at(post, 12).unwrap_or(0) != 0;
        let (up, down) = (n(self.table(b"hhea"), 4), n(self.table(b"hhea"), 6));
        let capitals = Some(n(os2, 88)).filter(|h| *h > 0.0 && u16_at(os2, 0) >= Some(2)).unwrap_or(up);
        let heavy = self.weight() as f64 / 65.0;
        format!("/Flags {} /FontBBox [{} {} {} {}] /ItalicAngle {angle} /Ascent {up} /Descent {down} /CapHeight {capitals} /StemV {}",
            4 + fixed as u32 + if angle != 0.0 { 64 } else { 0 }, n(head, 36), n(head, 38), n(head, 40), n(head, 42), (50.0 + heavy * heavy).round())
    }

    /// A glyph's outline in `glyf`: nothing in it for a blank one, None for one that is not there.
    fn outline(&self, glyph: u16) -> Option<&[u8]> {
        let (loca, g) = (self.table(b"loca"), glyph as usize);
        let at = |i: usize| if u16_at(self.table(b"head"), 50) == Some(0) { u16_at(loca, 2 * i).map(|n| 2 * n as usize) } else { u32_at(loca, 4 * i) };
        self.table(b"glyf").get(at(g)?..at(g + 1)?)
    }

    /// A file with the glyphs of `used`, or whole: where `used` is None, and where its
    /// maker lets it be embedded but not cut.
    pub fn cut(&self, used: Option<&BTreeSet<u16>>) -> Vec<u8> {
        let used = used.filter(|_| u16_at(self.table(b"OS/2"), 8).unwrap_or(0) & 0x100 == 0);
        if let Some(cff) = &self.cff {
            return cff.cut(self.table(b"CFF "), used);
        }
        // A glyph may be made of others, and those of others.
        let mut kept: BTreeSet<u16> = BTreeSet::new();
        let mut open: Vec<u16> = used.map_or_else(|| (0..self.glyphs).collect(), |u| u.iter().copied().chain([0]).collect());
        while let Some(g) = open.pop() {
            if g < self.glyphs && kept.insert(g) { open.extend(parts(self.outline(g).unwrap_or(&[]))); }
        }
        let count = *kept.last().expect("the first glyph") as usize + 1;
        let instanced = !self.location.is_empty();
        let (mut glyf, mut loca) = (vec![], vec![0; 4]);
        let (measured, hmtx, inst_bbox) = if instanced {
            // Instantiate simple glyphs first so composite glyphs can compute tight bboxes.
            let mut known_bboxes: BTreeMap<u16, (i16, i16, i16, i16)> = BTreeMap::new();
            let mut built: BTreeMap<u16, super::font_vary::InstancedGlyph> = BTreeMap::new();
            let mut composites: Vec<u16> = Vec::new();
            for &g in &kept {
                let is_comp = self.outline(g).and_then(|o| i16_at(o, 0)).is_some_and(|n| n < 0);
                if is_comp {
                    composites.push(g);
                } else if let Some(ig) = super::font_vary::instance_glyph(&self.tables, g, &self.location, &known_bboxes) {
                    if let Some(bb) = ig.bbox {
                        known_bboxes.insert(g, bb);
                    }
                    built.insert(g, ig);
                }
            }
            // Resolve composites (up to 4 passes for nested composites).
            for _ in 0..4 {
                let mut progress = false;
                for &g in &composites {
                    if let Some(ig) = super::font_vary::instance_glyph(&self.tables, g, &self.location, &known_bboxes) {
                        if let Some(bb) = ig.bbox {
                            if known_bboxes.insert(g, bb) != Some(bb) {
                                progress = true;
                            }
                        }
                        built.insert(g, ig);
                    }
                }
                if !progress {
                    break;
                }
            }
            let inst_bbox = known_bboxes.values().copied().reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
            let def_measured = self.measured().unwrap_or(1) as usize;
            let def_hmtx = self.table(b"hmtx");
            let mut new_hmtx = Vec::with_capacity(4 * count);
            for g in 0..count as u16 {
                let (adv, lsb) = if let Some(ig) = built.get(&g) {
                    glyf.extend_from_slice(&ig.bytes);
                    (ig.advance, ig.lsb)
                } else {
                    if kept.contains(&g) {
                        glyf.extend_from_slice(self.outline(g).unwrap_or(&[]));
                    }
                    let gi = (g as usize).min(def_measured - 1);
                    let a = u16_at(def_hmtx, 4 * gi).unwrap_or(0);
                    let l = if (g as usize) < def_measured {
                        i16_at(def_hmtx, 4 * g as usize + 2).unwrap_or(0)
                    } else {
                        i16_at(def_hmtx, 4 * def_measured + 2 * (g as usize - def_measured)).unwrap_or(0)
                    };
                    (a, l)
                };
                glyf.resize(glyf.len().next_multiple_of(4), 0);
                loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
                new_hmtx.extend_from_slice(&adv.to_be_bytes());
                new_hmtx.extend_from_slice(&lsb.to_be_bytes());
            }
            (count, new_hmtx, inst_bbox)
        } else {
            for g in 0..count as u16 {
                if kept.contains(&g) { glyf.extend_from_slice(self.outline(g).unwrap_or(&[])); }
                glyf.resize(glyf.len().next_multiple_of(4), 0);
                loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
            }
            let measured = (self.measured().unwrap_or(1) as usize).min(count);
            let mut hmtx = self.table(b"hmtx").to_vec();
            hmtx.truncate(4 * measured + 2 * (count - measured));
            (measured, hmtx, None)
        };
        let with = |tag: &Tag, at: usize, n: u16| {
            let mut t = self.table(tag).to_vec();
            if let Some(bytes) = t.get_mut(at..at + 2) { bytes.copy_from_slice(&n.to_be_bytes()); }
            t
        };
        let mut head = with(b"head", 50, 1);
        if let Some((x0, y0, x1, y1)) = inst_bbox {
            if head.len() >= 44 {
                let cx0 = i16_at(&head, 36).unwrap_or(x0).min(x0);
                let cy0 = i16_at(&head, 38).unwrap_or(y0).min(y0);
                let cx1 = i16_at(&head, 40).unwrap_or(x1).max(x1);
                let cy1 = i16_at(&head, 42).unwrap_or(y1).max(y1);
                head[36..38].copy_from_slice(&cx0.to_be_bytes());
                head[38..40].copy_from_slice(&cy0.to_be_bytes());
                head[40..42].copy_from_slice(&cx1.to_be_bytes());
                head[42..44].copy_from_slice(&cy1.to_be_bytes());
            }
        }
        let mut tables = vec![(*b"glyf", glyf), (*b"head", head), (*b"hhea", with(b"hhea", 34, measured as u16)),
                              (*b"hmtx", hmtx), (*b"loca", loca), (*b"maxp", with(b"maxp", 4, count as u16))];
        // Instanced outlines drop hinting bytecode, so omit stale cvt/fpgm/prep programs.
        if !instanced {
            for tag in [b"cvt ", b"fpgm", b"prep"] {
                if let Some(t) = self.tables.get(tag) { tables.push((*tag, t.clone())); }
            }
        }
        file_of(tables)
    }
}

/// A font file of `tables`.
fn file_of(mut tables: Vec<(Tag, Vec<u8>)>) -> Vec<u8> {
    tables.sort();
    let sum = |t: &[u8]| t.chunks(4).map(|c| c.iter().enumerate().map(|(i, b)| (*b as u32) << (24 - 8 * i)).sum::<u32>()).fold(0, u32::wrapping_add);
    let n = tables.len() as u16;
    let largest = 1u16 << n.max(1).ilog2();
    let mut out = vec![0, 1, 0, 0];
    for v in [n, 16 * largest, largest.ilog2() as u16, 16 * (n - largest)] { out.extend(v.to_be_bytes()); }
    let mut at = 12 + 16 * tables.len();
    for (tag, t) in &tables {
        out.extend(tag);
        for v in [sum(t), at as u32, t.len() as u32] { out.extend(v.to_be_bytes()); }
        at += t.len().next_multiple_of(4);
    }
    for (_, t) in &tables {
        out.extend(t);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

/// The glyphs a glyph is made of.
fn parts(outline: &[u8]) -> Vec<u16> {
    let mut out = vec![];
    if i16_at(outline, 0).is_none_or(|n| n >= 0) { return out; }
    let mut at = 10;
    while let (Some(how), Some(g)) = (u16_at(outline, at), u16_at(outline, at + 2)) {
        out.push(g);
        at += if how & 1 != 0 { 8 } else { 6 };
        at += if how & 0x8 != 0 { 2 } else if how & 0x40 != 0 { 4 } else if how & 0x80 != 0 { 8 } else { 0 };
        if how & 0x20 == 0 { break }
    }
    out
}

/// Where in `cmap` the fullest list of letters is, and whether it is a symbol font's.
fn letters_of(cmap: &[u8]) -> Option<(usize, bool)> {
    let best = (0..u16_at(cmap, 2)? as usize).filter_map(|i| {
        let (platform, kind, at) = (u16_at(cmap, 4 + 8 * i)?, u16_at(cmap, 6 + 8 * i)?, u32_at(cmap, 8 + 8 * i)?);
        let rank = match (platform, kind, u16_at(cmap, at)?) {
            (3, 10, 12) | (0, _, 12) => 3,
            (3, 1, 4) | (0, _, 4) => 2,
            (3, 0, 4) => 1,
            _ => return None,
        };
        Some((rank, at))
    }).max()?;
    Some((best.1, best.0 == 1))
}

/// The glyph of a letter in a list of `cmap`.
fn glyph_in(list: &[u8], c: u32) -> Option<u16> {
    if u16_at(list, 0)? == 12 {
        return list.get(16..)?.chunks_exact(12).take(u32_at(list, 12)?).find_map(|g| {
            let (from, to, first) = (u32_at(g, 0)? as u32, u32_at(g, 4)? as u32, u32_at(g, 8)? as u32);
            (from..=to).contains(&c).then(|| u16::try_from(first.checked_add(c - from)?).ok())?
        });
    }
    let (c, n) = (u16::try_from(c).ok()?, u16_at(list, 6)? as usize);
    let i = (0..n / 2).find(|i| u16_at(list, 14 + 2 * i).is_some_and(|last| last >= c))?;
    let (first, delta, range) = (u16_at(list, 16 + n + 2 * i)?, u16_at(list, 16 + 2 * n + 2 * i)?, u16_at(list, 16 + 3 * n + 2 * i)? as usize);
    if first > c { return None; }
    if range == 0 { return Some(c.wrapping_add(delta)); }
    u16_at(list, 16 + 3 * n + 2 * i + range + 2 * (c - first) as usize).filter(|g| *g != 0).map(|g| g.wrapping_add(delta))
}

/// What a page needs to know of outlines in the compact format (`CFF `).
#[derive(Debug, Clone, PartialEq)]
struct Cff {
    /// Each glyph's program, from where to where.
    programs: Vec<(usize, usize)>,
    /// Each glyph's number in the collection the font is ordered by, if it is.
    codes: Option<Vec<u16>>,
}

impl Cff {
    fn read(t: &[u8]) -> Option<Self> {
        let names = list_at(t, *t.get(2)? as usize)?;
        let tops = list_at(t, names.1)?;
        let top = t.get(tops.0.first()?.0..tops.0.first()?.1)?;
        let says = numbers_of(top);
        let one = |op: u16| says.iter().find(|(o, _)| *o == op).and_then(|(_, n)| n.last()).map(|n| *n as usize);
        let programs = list_at(t, one(17)?)?.0;
        // Ordered by a collection: it names the registry, the ordering, the supplement.
        let codes = says.iter().any(|(op, _)| *op == 0x0c1e).then(|| codes_at(t, one(15)?, programs.len())).map_or(Some(None), |c| c.map(Some))?;
        Some(Self { programs, codes })
    }

    /// The table with the glyphs of `used`. Only a font ordered by a collection is cut,
    /// as they are the large ones: a glyph of another may call on one that nothing here
    /// names.
    fn cut(&self, t: &[u8], used: Option<&BTreeSet<u16>>) -> Vec<u8> {
        let mut out = t.to_vec();
        if let (Some(used), Some(_)) = (used, &self.codes) {
            for (g, (from, to)) in self.programs.iter().enumerate() {
                if g == 0 || used.contains(&(g as u16)) || from == to { continue }
                out[*from..*to].fill(0);
                // "End of the glyph", and the rest is never read.
                out[*from] = 14;
            }
        }
        out
    }
}

/// The list at a place, each thing in it from where to where, and where it ends.
fn list_at(t: &[u8], at: usize) -> Option<(Vec<(usize, usize)>, usize)> {
    let n = u16_at(t, at)? as usize;
    if n == 0 { return Some((vec![], at + 2)); }
    let wide = *t.get(at + 2)? as usize;
    let from = at + 2 + (n + 1) * wide;
    let place = |i: usize| t.get(at + 3 + i * wide..at + 3 + (i + 1) * wide).map(|b| b.iter().fold(0usize, |n, b| (n << 8) | *b as usize) + from);
    let places: Vec<usize> = (0..=n).map(place).collect::<Option<_>>()?;
    let good = (1..=4).contains(&wide) && places[0] == from + 1 && places.is_sorted() && places[n] <= t.len();
    good.then(|| (places.windows(2).map(|w| (w[0], w[1])).collect(), places[n]))
}

/// What a dictionary says: each operator with the whole numbers before it. A
/// fraction counts as 0, as nothing read here is one.
fn numbers_of(dict: &[u8]) -> Vec<(u16, Vec<i32>)> {
    let (mut out, mut numbers, mut at) = (vec![], vec![], 0);
    while let Some(&b) = dict.get(at) {
        let next = |i: usize| dict.get(at + i).copied().unwrap_or(0) as i32;
        let (number, long) = match b {
            12 => { out.push((0x0c00 | next(1) as u16, std::mem::take(&mut numbers))); at += 2; continue }
            0..=21 => { out.push((b as u16, std::mem::take(&mut numbers))); at += 1; continue }
            28 => ((next(1) << 8 | next(2)) as i16 as i32, 3),
            29 => (next(1) << 24 | next(2) << 16 | next(3) << 8 | next(4), 5),
            30 => (0, 2 + dict[at + 1..].iter().take_while(|b| **b & 0xf != 0xf).count()),
            32..=246 => (b as i32 - 139, 1),
            247..=250 => ((b as i32 - 247) * 256 + next(1) + 108, 2),
            251..=254 => (-(b as i32 - 251) * 256 - next(1) - 108, 2),
            _ => (0, 1),
        };
        numbers.push(number);
        at += long;
    }
    out
}

/// The numbers of `n` glyphs in their collection.
fn codes_at(t: &[u8], at: usize, n: usize) -> Option<Vec<u16>> {
    let mut out = vec![0];
    let (kind, mut at) = (*t.get(at)?, at + 1);
    while out.len() < n {
        let first = u16_at(t, at)?;
        let (more, long) = match kind { 0 => (0, 2), 1 => (*t.get(at + 2)? as u16, 3), 2 => (u16_at(t, at + 2)?, 4), _ => return None };
        out.extend((0..=more).map(|i| first.wrapping_add(i)));
        at += long;
    }
    out.truncate(n);
    Some(out)
}

/// Fonts whose letters are boxes, so that what a page shows of them is known to the
/// pixel on every machine.
#[cfg(test)]
pub(crate) mod boxes {
    use super::*;

    fn be(words: &[i32]) -> Vec<u8> {
        words.iter().flat_map(|w| (*w as i16).to_be_bytes()).collect()
    }

    /// 1000 units to the size. `A` fills 100 to 500 across and 0 to 700 up, and is 600
    /// wide; `B` is an `A`, 300 further along, and 700 wide; a space is 300; `日` fills
    /// 100 to 900 and is 1000, as is the glyph of no letter, which is empty. A glyph no
    /// letter has, large, is the last.
    pub fn tables() -> BTreeMap<Tag, Vec<u8>> {
        let boxed = |x0: i32, x1: i32, y1: i32| {
            let mut g = be(&[1, x0, 0, x1, y1, 3, 0]);
            g.extend([1, 1, 1, 1]);
            g.extend(be(&[x0, 0, x1 - x0, 0, 0, y1, 0, -y1]));
            g
        };
        let mut made = be(&[-1, 400, 0, 800, 700, 3, 1, 300, 0]);
        made.extend([0; 2]);
        // .notdef, A, B, space, the sun, and the one no letter has.
        let outlines = [vec![], boxed(100, 500, 700), made, vec![], boxed(100, 900, 800), boxed(0, 999, 999)];
        let (mut glyf, mut loca) = (vec![], vec![0, 0]);
        for o in &outlines {
            glyf.extend(o);
            loca.extend(((glyf.len() / 2) as u16).to_be_bytes());
        }
        // Letters by fours: 0x20, 0x41 to 0x42, 0x65e5, and the end.
        let mut cmap = be(&[0, 1, 3, 1, 0, 12]);
        cmap.extend(be(&[4, 48, 0, 8, 8, 2, 0, 0x20, 0x42, 0x65e5, -1, 0, 0x20, 0x41, 0x65e5, -1, 3 - 0x20, 1 - 0x41, 4 - 0x65e5, 1, 0, 0, 0, 0]));
        let mut head = be(&[1, 0, 1, 0, 0, 0, 0x5f0f, 0x3cf5, 0, 1000]);
        head.extend([0; 16]);
        head.extend(be(&[0, 0, 999, 999, 0, 8, 2, 0, 0]));
        let mut hhea = be(&[1, 0, 800, -200, 0, 1000]);
        hhea.extend([0; 22]);
        hhea.extend(be(&[5]));
        let mut name = be(&[0, 1, 18, 3, 1, 0x409, 6, 10, 0]);
        name.extend("Boxes".encode_utf16().flat_map(u16::to_be_bytes));
        let mut maxp = be(&[1, 0, 6, 4, 1, 4, 1, 2]);
        maxp.resize(32, 0);
        maxp[30] = 0;
        maxp[28..32].copy_from_slice(&be(&[1, 1]));
        let mut os2 = be(&[4, 500, 400, 5, 0]);
        os2.resize(96, 0);
        os2[88..90].copy_from_slice(&be(&[700]));
        let mut post = be(&[3, 0]);
        post.resize(32, 0);
        BTreeMap::from([(*b"glyf", glyf), (*b"loca", loca), (*b"cmap", cmap), (*b"head", head), (*b"hhea", hhea),
                        (*b"hmtx", be(&[1000, 0, 600, 100, 700, 400, 300, 0, 1000, 100, 0])), (*b"maxp", maxp), (*b"name", name), (*b"OS/2", os2), (*b"post", post)])
    }

    /// The whole file.
    pub fn file() -> Vec<u8> {
        file_of_tables(tables())
    }

    pub fn file_of_tables(of: BTreeMap<Tag, Vec<u8>>) -> Vec<u8> {
        file_of(of.into_iter().collect())
    }

    pub fn font(of: &BTreeMap<Tag, Vec<u8>>) -> Option<FontFile> {
        FontFile::from_tables(|t| of.get(t).cloned())
    }

    /// The same letters in the compact format; `ordered` by a collection, where the
    /// glyph numbered `n` is called `10 n`.
    pub fn compact(ordered: bool) -> BTreeMap<Tag, Vec<u8>> {
        let list = |things: &[Vec<u8>]| {
            let mut out = (things.len() as u16).to_be_bytes().to_vec();
            if things.is_empty() { return out; }
            out.push(2);
            let mut at = 1u16;
            out.extend(at.to_be_bytes());
            for t in things { at += t.len() as u16; out.extend(at.to_be_bytes()); }
            things.iter().for_each(|t| out.extend(t));
            out
        };
        let n = |v: i32| { let [a, b] = (v as i16).to_be_bytes(); vec![28, a, b] };
        // A width, a move and three sides: the last closes itself.
        let boxed = |w: i32, x0: i32, x1: i32, y1: i32| [n(w), n(x0), n(0), vec![21], n(x1 - x0), n(y1), n(x0 - x1), vec![6, 14]].concat();
        let programs = list(&[vec![14], boxed(600, 100, 500, 700), boxed(700, 400, 800, 700), [n(300), vec![14]].concat(),
                              boxed(1000, 100, 900, 800), boxed(1000, 0, 999, 999)]);
        let five = |v: usize| { let mut o = vec![29]; o.extend((v as u32).to_be_bytes()); o };
        let names = list(&[b"Boxes".to_vec()]);
        let global = list(&[]);
        // The dictionary's own length does not turn on the places in it.
        let top = |charset: usize, programs: usize, private: usize, select: usize, array: usize| if ordered {
            [n(391), n(392), n(0), vec![12, 30], five(charset), vec![15], five(programs), vec![17], five(array), vec![12, 36], five(select), vec![12, 37]].concat()
        } else {
            [five(charset), vec![15], five(programs), vec![17], n(0), five(private), vec![18]].concat()
        };
        let strings = if ordered { list(&[b"jas".to_vec(), b"Boxes".to_vec()]) } else { list(&[]) };
        let start = 4 + names.len() + list(&[top(0, 0, 0, 0, 0)]).len() + strings.len() + global.len();
        let charset = if ordered { [vec![0], be(&[10, 20, 30, 40, 50])].concat() } else { [vec![0], be(&[34, 35, 1, 2, 3])].concat() };
        let select = vec![0; 7];
        let (at_programs, at_select) = (start + charset.len(), start + charset.len() + programs.len());
        let at_array = at_select + select.len();
        let array = list(&[[n(0), five(at_array), vec![18]].concat()]);
        let top = top(start, at_programs, start, at_select, at_array);
        let mut cff = vec![1, 0, 4, 4];
        for t in [names, list(&[top]), strings, global, charset, programs] { cff.extend(t); }
        if ordered { cff.extend(select); cff.extend(array); }
        let mut of = tables();
        of.remove(b"glyf");
        of.remove(b"loca");
        of.insert(*b"CFF ", cff);
        of
    }

    /// A variable TrueType version of `tables()` with `fvar` (`wght` 400..900, named
    /// Regular=400 and Bold=700), `avar` (0.6 -> 0.5), and `gvar` (sparse-point IUP on
    /// `A`, composite component shift on `B`, and phantom advance delta on space).
    /// At Bold (`wght=700`, `avar=0.5`):
    /// - `A`: box (100..600, 0..750), advance 700
    /// - `B`: composite of `A` at (350, 0) -> box (450..950, 0..750), advance 800
    /// - `' '`: advance 350
    pub fn variable_tables() -> BTreeMap<Tag, Vec<u8>> {
        let mut of = tables();
        // Rebuild `name` with PostScript name (6) and fvar instance names (256..259).
        let entries: &[(u16, &str)] = &[
            (6, "Boxes"),
            (256, "Regular"),
            (257, "Boxes-Regular"),
            (258, "Bold"),
            (259, "Boxes-Bold"),
        ];
        let str_off = 6 + 12 * entries.len();
        let mut name = be(&[0, entries.len() as i32, str_off as i32]);
        let mut pool = Vec::new();
        for &(id, s) in entries {
            let encoded: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
            name.extend(be(&[3, 1, 0x409, id as i32, encoded.len() as i32, pool.len() as i32]));
            pool.extend(encoded);
        }
        name.extend(pool);
        of.insert(*b"name", name);

        // `fvar`: 1 axis (`wght` 400..900), 2 named instances (Regular=400, Bold=700).
        let fixed = |v: i32| ((v as u32) << 16).to_be_bytes();
        let mut fvar = be(&[1, 0, 16, 2, 1, 20, 2, 10]);
        fvar.extend(b"wght");
        fvar.extend(fixed(400));
        fvar.extend(fixed(400));
        fvar.extend(fixed(900));
        fvar.extend(be(&[0, 256]));
        // Instance 0: Regular (400), ps=Boxes-Regular
        fvar.extend(be(&[256, 0]));
        fvar.extend(fixed(400));
        fvar.extend(be(&[257]));
        // Instance 1: Bold (700), ps=Boxes-Bold
        fvar.extend(be(&[258, 0]));
        fvar.extend(fixed(700));
        fvar.extend(be(&[259]));
        of.insert(*b"fvar", fvar);

        // `avar`: map raw 0.6 (wght=700) -> 0.5 so Bold gets exactly half of peak deltas.
        let avar = be(&[1, 0, 0, 1, 4, -16384, -16384, 0, 0, 9830, 8192, 16384, 16384]);
        of.insert(*b"avar", avar);

        // `gvar`: 1 shared peak tuple (+1.0), short offsets (flags=0).
        let tuple_data = |pts: &[u8], dx: &[u8], dy: &[u8]| {
            let mut serial = Vec::new();
            serial.extend_from_slice(pts);
            serial.extend_from_slice(dx);
            serial.extend_from_slice(dy);
            let mut out = be(&[1, 8, serial.len() as i32, 0x2000]);
            out.extend(serial);
            if out.len() % 2 != 0 {
                out.push(0);
            }
            out
        };
        // Glyph 1 (`A`): touch p0 (0,0), p2 (+200,+100), p5 advance (+200,0); p1 & p3 via IUP.
        let mut a_dx = vec![0x80, 0x41];
        a_dx.extend(200i16.to_be_bytes());
        a_dx.extend(200i16.to_be_bytes());
        let g1 = tuple_data(&[3, 0x02, 0, 2, 3], &a_dx, &[0x02, 0, 100, 0]);
        // Glyph 2 (`B`, composite): shift comp 0 (+100,0) and phantom p2 (+200,0).
        let mut b_dx = vec![0x00, 100, 0x40];
        b_dx.extend(200i16.to_be_bytes());
        let g2 = tuple_data(&[2, 0x01, 0, 2], &b_dx, &[0x81]);
        // Glyph 3 (` `, empty): shift phantom p1 advance (+100,0).
        let g3 = tuple_data(&[1, 0x00, 1], &[0x00, 100], &[0x80]);

        let glyph_datas: [&[u8]; 6] = [&[], &g1, &g2, &g3, &[], &[]];
        let mut gvar = be(&[1, 0, 1, 1]);
        gvar.extend(34u32.to_be_bytes()); // sharedTuplesOffset = 20 + 7*2
        gvar.extend(be(&[6, 0])); // glyphCount=6, flags=0
        gvar.extend(36u32.to_be_bytes()); // glyphVariationDataArrayOffset = 34 + 2
        let mut off = 0usize;
        for d in &glyph_datas {
            gvar.extend(((off / 2) as u16).to_be_bytes());
            off += d.len();
        }
        gvar.extend(((off / 2) as u16).to_be_bytes());
        gvar.extend(16384i16.to_be_bytes()); // shared tuple 0: +1.0
        for d in &glyph_datas {
            gvar.extend_from_slice(d);
        }
        of.insert(*b"gvar", gvar);
        of
    }

    /// Add an `HVAR` table overriding glyph 1's advance delta by `glyph1_delta` at peak +1.0.
    pub fn with_hvar(mut of: BTreeMap<Tag, Vec<u8>>, glyph1_delta: i16) -> BTreeMap<Tag, Vec<u8>> {
        // Header (20 bytes): major=1, minor=0, ivsOffset=20, advMapOffset=48, lsbMap=0, rsbMap=0.
        // IVS at 20 (28 bytes):
        //   format=1, varRegionListOff=12 (at 32), itemVarDataCount=1, dataOff[0]=22 (at 42)
        //   RegionList at 32 (10 bytes): axisCount=1, regionCount=1, region0=(0, +1, +1)
        //   VarData at 42 (10 bytes -> wait: itemCount=2, shortDeltaCount=1, regionIdxCount=1,
        //     regionIdx[0]=0, row0=0i16, row1=glyph1_delta) -> 12 bytes (42..54)
        // AdvMap at 54: format=0, entryFormat=0x00 (1-byte inner), mapCount=2, entries=[0, 1]
        let mut hvar = be(&[1, 0]);
        hvar.extend(20u32.to_be_bytes()); // itemVariationStoreOffset
        hvar.extend(54u32.to_be_bytes()); // advanceWidthMappingOffset
        hvar.extend(0u32.to_be_bytes());  // lsbMappingOffset
        hvar.extend(0u32.to_be_bytes());  // rsbMappingOffset
        // IVS (offset 20)
        hvar.extend(be(&[1]));            // format=1
        hvar.extend(12u32.to_be_bytes()); // variationRegionListOffset (20+12=32)
        hvar.extend(be(&[1]));            // itemVariationDataCount=1
        hvar.extend(22u32.to_be_bytes()); // itemVariationDataOffsets[0] (20+22=42)
        // RegionList (offset 32)
        hvar.extend(be(&[1, 1, 0, 16384, 16384]));
        // ItemVariationData (offset 42)
        hvar.extend(be(&[2, 1, 1, 0, 0, glyph1_delta as i32]));
        // DeltaSetIndexMap (offset 54): glyph 0 -> 0, glyph 1 -> 1 (glyph1_delta), glyph 2+ -> 0.
        hvar.extend([0, 0x00, 0, 3, 0, 1, 0]);
        of.insert(*b"HVAR", hvar);
        of
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes() -> FontFile {
        boxes::font(&boxes::tables()).expect("a font")
    }

    /// A letter's glyph and its width; no glyph for a letter the font has not, nor
    /// for one it has a place for and no outline.
    #[test]
    fn a_font_says_its_letters() {
        let f = boxes();
        for (c, glyph, wide) in [('A', 1, 600.0), ('B', 2, 700.0), (' ', 3, 300.0), ('日', 4, 1000.0)] {
            assert_eq!((f.glyph(c), f.advance(glyph)), (Some(glyph), wide), "{c}");
        }
        // The last one before a space is told from a B by its range alone.
        for c in ['C', '@', '本', '\u{1f}', '\u{1f600}', '\u{ffff}', '\0'] { assert_eq!(f.glyph(c), None, "{c:?}"); }
        assert_eq!(f.advance(5), 1000.0, "a glyph past the widths has the last one");
        assert_eq!(f.name(), "Boxes");

        let mut of = boxes::tables();
        of.get_mut(b"loca").unwrap()[4..6].copy_from_slice(&[0, 0]);
        assert_eq!(boxes::font(&of).unwrap().glyph('A'), None, "nothing is drawn for it");

        // What is said of a face is in thousandths of the size, whatever its own units.
        let mut of = boxes::tables();
        of.get_mut(b"head").unwrap()[18..20].copy_from_slice(&2000u16.to_be_bytes());
        let fine = boxes::font(&of).unwrap();
        assert_eq!(fine.advance(1), 300.0);
        let says = |f: &FontFile| f.description().split("/ItalicAngle").next().unwrap().to_string();
        assert_eq!((says(&f), says(&fine)), ("/Flags 4 /FontBBox [0 0 999 999] ".to_string(), "/Flags 4 /FontBBox [0 0 500 500] ".to_string()));
    }

    /// The longer list, for letters past the first 65,536, is taken where there is
    /// one; a symbol font's letters are 0xf000 further on.
    #[test]
    fn the_fullest_list_of_letters_is_read() {
        let mut of = boxes::tables();
        let short = of[b"cmap"].clone();
        let long: Vec<u8> = [12u16, 0, 0, 40, 0, 0, 0, 2, 0, 0x41, 0, 0x42, 0, 1, 1, 0xf600, 1, 0xf600, 0, 4].iter().flat_map(|w| w.to_be_bytes()).collect();
        let mut both: Vec<u8> = [0u16, 2, 3, 1, 0, 20, 3, 10, 0, 20 + 48].iter().flat_map(|w| w.to_be_bytes()).collect();
        both.extend(&short[12..]);
        both.extend(long);
        of.insert(*b"cmap", both);
        let f = boxes::font(&of).unwrap();
        assert_eq!(['A', 'B', '\u{1f600}', '日'].map(|c| f.glyph(c)), [Some(1), Some(2), Some(4), None]);

        let mut symbol = short;
        symbol[7] = 0;
        for at in [12 + 14 + 2, 12 + 16 + 8 + 2] { symbol[at] = 0xf0; }
        symbol[12 + 16 + 16 + 2] = symbol[12 + 16 + 16 + 2].wrapping_sub(0xf0);
        of.insert(*b"cmap", symbol);
        let f = boxes::font(&of).unwrap();
        assert_eq!((f.glyph('A'), f.glyph('B')), (Some(1), Some(2)));
    }

    /// A cut font holds the glyphs used, and those they are made of, each by its own
    /// number, and is a font.
    #[test]
    fn a_cut_font_holds_the_glyphs_used_and_their_parts() {
        let f = boxes();
        let again = |bytes: &[u8], name: &str| {
            let mut t = boxes::tables();
            let file = bytes.to_vec();
            let n = u16_at(&file, 4).unwrap() as usize;
            for e in file[12..12 + 16 * n].chunks(16) {
                let (from, len) = (u32_at(e, 8).unwrap(), u32_at(e, 12).unwrap());
                t.insert(e[..4].try_into().unwrap(), file[from..from + len].to_vec());
            }
            boxes::font(&t).unwrap_or_else(|| panic!("{name}: not a font"))
        };
        let cut = again(&f.cut(Some(&BTreeSet::from([2]))), "B");
        assert_eq!(cut.glyphs, 3);
        // An outline may have a few bytes of nothing after it.
        let same = |cut: &FontFile, g: u16| cut.outline(g).unwrap().starts_with(f.outline(g).unwrap()) && cut.advance(g) == f.advance(g);
        assert!(same(&cut, 2) && same(&cut, 1), "a B, and the A it is made of");
        let cut = again(&f.cut(Some(&BTreeSet::from([4]))), "the sun");
        assert_eq!((cut.glyphs, cut.outline(1), cut.outline(2)), (5, Some(&[][..]), Some(&[][..])));
        assert!(same(&cut, 4));
        let whole = again(&f.cut(None), "whole");
        assert!(whole.glyphs == 6 && same(&whole, 5));
        assert_eq!(whole.table(b"hmtx"), f.table(b"hmtx"));
    }

    /// A maker's word on embedding is kept.
    #[test]
    fn a_font_is_embedded_as_its_maker_allows() {
        let with = |rights: u8, more: u8| {
            let mut of = boxes::tables();
            of.get_mut(b"OS/2").unwrap()[8..10].copy_from_slice(&[more, rights]);
            boxes::font(&of)
        };
        for (rights, more) in [(2, 0), (0, 2), (4, 2)] { assert!(with(rights, more).is_none(), "{rights} {more}"); }
        for (rights, more) in [(0, 0), (4, 0), (8, 0), (6, 0)] { assert!(with(rights, more).is_some(), "{rights} {more}"); }
        let uncut = with(4, 1).unwrap();
        assert_eq!(uncut.cut(Some(&BTreeSet::from([1]))), uncut.cut(None));
    }

    /// The compact format: a font ordered by a collection calls its glyphs by the
    /// collection's numbers, and the glyphs no page uses are emptied; another is whole.
    #[test]
    fn a_compact_font_is_read_and_cut() {
        let used = BTreeSet::from([1]);
        let plain = boxes::font(&boxes::compact(false)).expect("a font");
        assert_eq!((plain.glyph('B'), plain.code(2), plain.is_cff()), (Some(2), 2, true));
        assert_eq!(plain.cut(Some(&used)), boxes::compact(false)[b"CFF "]);
        let ordered = boxes::font(&boxes::compact(true)).expect("a font");
        assert_eq!((ordered.glyph('B'), ordered.code(2), ordered.code(5)), (Some(2), 20, 50));
        let (was, cut) = (&boxes::compact(true)[b"CFF "], ordered.cut(Some(&used)));
        assert_eq!(&ordered.cut(None), was);
        assert_eq!(cut.len(), was.len());
        for (g, (from, to)) in ordered.cff.as_ref().unwrap().programs.iter().enumerate() {
            if g < 2 { assert_eq!(cut[*from..*to], was[*from..*to]); continue }
            assert!(cut[*from] == 14 && cut[from + 1..*to].iter().all(|b| *b == 0), "{g}");
        }
    }

    /// The shorter ways of writing a collection's numbers: a first one and how many follow it.
    #[test]
    fn a_collections_numbers_are_read_in_each_of_their_ways() {
        assert_eq!(codes_at(&[0, 0, 7, 0, 9], 0, 3), Some(vec![0, 7, 9]));
        assert_eq!(codes_at(&[1, 0, 7, 2, 0, 20, 1], 0, 6), Some(vec![0, 7, 8, 9, 20, 21]));
        assert_eq!(codes_at(&[2, 1, 0, 0, 3], 0, 4), Some(vec![0, 256, 257, 258]));
        assert_eq!((codes_at(&[1, 0, 7, 2], 0, 6), codes_at(&[3, 0, 7, 2], 0, 2)), (None, None));
    }

    /// What a glyph is made of, whatever is said of where each part goes.
    #[test]
    fn a_glyph_names_its_parts() {
        let made = |parts: &[(u16, u16)]| {
            let mut out = vec![0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0];
            for (i, (how, g)) in parts.iter().enumerate() {
                let more = if i + 1 < parts.len() { 0x20 } else { 0 };
                out.extend([how | more, *g].iter().flat_map(|w| w.to_be_bytes()));
                let places = if how & 1 != 0 { 4 } else { 2 };
                let scale = if how & 0x80 != 0 { 8 } else if how & 0x40 != 0 { 4 } else if how & 8 != 0 { 2 } else { 0 };
                out.extend(vec![0x55; places + scale]);
            }
            out
        };
        // Places in bytes and in words; one scale, two, and a turn.
        assert_eq!(parts(&made(&[(0, 7), (1, 8), (8, 9), (0x41, 10), (0x80, 11), (1, 12)])), [7, 8, 9, 10, 11, 12]);
        assert_eq!((parts(&[0, 1, 0, 0]), parts(&made(&[(1, 5)])[..12])), (vec![], vec![]));
    }

    /// A file of several fonts gives the one asked for by name.
    #[test]
    fn a_collection_gives_the_font_of_that_name() {
        let mut second = boxes::tables();
        let name = second.get_mut(b"name").unwrap();
        let end = name.len();
        name[end - 1] = b'2';
        let (a, b) = (file_of(boxes::tables().into_iter().collect()), file_of(second.into_iter().collect()));
        let mut both = [&b"ttcf"[..], &[0, 1, 0, 0, 0, 0, 0, 2]].concat();
        let (at_a, at_b) = (20, 20 + a.len());
        for at in [at_a, at_b] { both.extend((at as u32).to_be_bytes()); }
        for (font, at) in [(a, at_a), (b, at_b)] {
            let mut font = font;
            let n = u16_at(&font, 4).unwrap() as usize;
            for i in 0..n {
                let from = u32_at(&font, 12 + 16 * i + 8).unwrap() + at;
                font[12 + 16 * i + 8..12 + 16 * i + 12].copy_from_slice(&(from as u32).to_be_bytes());
            }
            both.extend(font);
        }
        for (asked, got) in [("Boxes", "Boxes"), ("Boxe2", "Boxe2"), ("None", "Boxes")] {
            assert_eq!(FontFile::read(&both, asked).map(|f| f.name()).as_deref(), Some(got), "{asked}");
        }
    }

    /// A file cut short or damaged anywhere is refused, or read as far as it goes.
    #[test]
    fn a_damaged_font_is_no_crash() {
        let mut read = 0;
        for of in [boxes::tables(), boxes::compact(false), boxes::compact(true), boxes::variable_tables(), boxes::with_hvar(boxes::variable_tables(), 300)] {
            let good = file_of(of.into_iter().collect());
            let mut try_one = |bytes: &[u8]| {
                let Some(f) = FontFile::read(bytes, "Boxes") else { return };
                read += 1;
                for c in [' ', 'A', 'B', '日', '\u{1f600}'] { f.glyph(c).map(|g| (f.advance(g), f.code(g))); }
                (f.description(), f.cut(Some(&BTreeSet::from([2, 900]))), f.cut(None));
                if let Some(b) = f.at_weight(700).or_else(|| f.at_name("Boxes-Bold")) {
                    for c in [' ', 'A', 'B'] { b.glyph(c).map(|g| b.advance(g)); }
                    let _ = b.cut(Some(&BTreeSet::from([1, 2, 3])));
                }
            };
            for n in 0..good.len() { try_one(&good[..n]); }
            for i in 0..good.len() {
                for v in [0, 1, 0x7f, 0x80, 0xff] {
                    let mut bad = good.clone();
                    bad[i] = v;
                    try_one(&bad);
                }
            }
        }
        assert!(read > 1000, "hardly a file was read: {read}");
    }

    /// A synthetic variable TrueType font exercises `fvar`, `avar`, `gvar` (sparse
    /// points + IUP, composite component shift, empty-glyph phantom advance), `HVAR`
    /// precedence, and static subset emission (`cut`).
    #[test]
    fn a_variable_font_instances_weight_avar_iup_composite_and_hvar() {
        let raw = boxes::file_of_tables(boxes::variable_tables());
        let reg = FontFile::read(&raw, "Boxes-Regular").expect("regular");
        let bold = FontFile::read(&raw, "Boxes-Bold").expect("bold by name");
        let bold_w = reg.at_weight(700).expect("bold by weight");
        let black_w = reg.at_weight(900).expect("black by weight");
        assert_eq!(bold.name(), "Boxes-Bold");
        assert_eq!(bold.weight(), 700);
        assert_eq!(bold_w.name(), "Boxes-Bold");
        assert_eq!(black_w.weight(), 900);

        // Advances: Regular (600, 700, 300), Bold via avar(0.6)=0.5 (700, 800, 350), Black (800, 900, 400).
        for (f, want) in [(&reg, [600.0, 700.0, 300.0]), (&bold, [700.0, 800.0, 350.0]), (&bold_w, [700.0, 800.0, 350.0]), (&black_w, [800.0, 900.0, 400.0])] {
            let got = ['A', 'B', ' '].map(|c| f.advance(f.glyph(c).unwrap()));
            assert_eq!(got, want, "{}", f.name());
        }

        // Cut produces a static TrueType font carrying the instanced outlines, bboxes, and hmtx.
        let cut = bold.cut(Some(&BTreeSet::from([1, 2, 3])));
        let n = u16_at(&cut, 4).unwrap() as usize;
        let mut t = boxes::tables();
        for e in cut[12..12 + 16 * n].chunks(16) {
            let (from, len) = (u32_at(e, 8).unwrap(), u32_at(e, 12).unwrap());
            t.insert(e[..4].try_into().unwrap(), cut[from..from + len].to_vec());
        }
        let parsed = boxes::font(&t).expect("re-parse cut");
        assert!(!parsed.varies(), "instanced cut drops fvar");
        assert_eq!(parsed.advance(1), 700.0);
        assert_eq!(parsed.advance(2), 800.0);
        assert_eq!(parsed.advance(3), 350.0);
        // Glyph 1 (`A`) bbox in cut glyf: (100, 0)..(600, 750) (verifies IUP on p1 and p3!).
        let g1 = parsed.outline(1).expect("A outline");
        assert_eq!((i16_at(g1, 2), i16_at(g1, 4), i16_at(g1, 6), i16_at(g1, 8)), (Some(100), Some(0), Some(600), Some(750)));
        // Glyph 2 (`B`, composite) bbox in cut glyf: (450, 0)..(950, 750).
        let g2 = parsed.outline(2).expect("B outline");
        assert_eq!((i16_at(g2, 2), i16_at(g2, 4), i16_at(g2, 6), i16_at(g2, 8)), (Some(450), Some(0), Some(950), Some(750)));

        // HVAR takes precedence over gvar phantom points when present:
        // glyph 1 gets +300 * 0.5 = +150 (-> 750), glyph 2 gets HVAR delta 0 (-> 700, not gvar's 800).
        let hvar_raw = boxes::file_of_tables(boxes::with_hvar(boxes::variable_tables(), 300));
        let hvar_bold = FontFile::read(&hvar_raw, "Boxes-Bold").expect("hvar bold");
        assert_eq!(hvar_bold.advance(1), 750.0);
        assert_eq!(hvar_bold.advance(2), 700.0);
    }

    /// A variable font read for a named bold instance carries that instance's
    /// widths and outlines (Row 613: Skia on macOS, verified against CoreText,
    /// FreeType, and HarfBuzz).
    #[test]
    fn skia_bold_instance_has_bold_advances() {
        let Ok(bytes) = std::fs::read("/System/Library/Fonts/Supplemental/Skia.ttf") else { return };
        // Simple & empty glyphs match CoreText, FreeType, and HarfBuzz to <= 1 unit.
        // Accented composites (é, ä, Å, ñ) match FreeType & HarfBuzz OpenType gvar phantom rules.
        let cases: &[(&str, &[(char, f64)])] = &[
            ("Skia-Regular", &[
                ('S', 504.0), ('k', 525.0), ('i', 266.0), ('a', 514.0), (',', 260.0), (' ', 250.0),
                ('t', 392.0), ('s', 407.0), ('o', 569.0), ('w', 803.0), ('n', 581.0), ('b', 554.0),
                ('l', 267.0), ('d', 554.0), ('W', 1045.0), ('g', 551.0), ('m', 876.0), ('&', 731.0),
                ('1', 381.0), ('é', 510.0), ('ä', 514.0), ('Å', 663.0), ('ñ', 581.0),
            ]),
            ("Skia-Regular_Bold", &[
                ('S', 560.0), ('k', 575.0), ('i', 297.0), ('a', 551.0), (',', 304.0), (' ', 227.0),
                ('t', 427.0), ('s', 449.0), ('o', 597.0), ('w', 837.0), ('n', 621.0), ('b', 590.0),
                ('l', 297.0), ('d', 590.0), ('W', 1040.0), ('g', 588.0), ('m', 932.0), ('&', 784.0),
                ('1', 427.0), ('é', 535.0), ('ä', 540.0), ('Å', 682.0), ('ñ', 603.0),
            ]),
            ("Skia-Regular_Black", &[
                ('S', 634.0), ('k', 641.0), ('i', 337.0), ('a', 600.0), (',', 361.0), (' ', 195.0),
                ('W', 1033.0), ('m', 1004.0),
            ]),
            ("Skia-Regular_Light", &[
                ('S', 464.0), ('k', 477.0), ('i', 221.0), ('a', 469.0), (',', 211.0), (' ', 250.0),
                ('W', 973.0), ('m', 836.0),
            ]),
        ];
        for (ps, expected) in cases {
            let f = FontFile::read(&bytes, ps).unwrap_or_else(|| panic!("read {ps}"));
            assert_eq!(f.name(), *ps);
            for &(c, want) in *expected {
                let g = f.glyph(c).unwrap_or_else(|| panic!("{ps} glyph {c:?}"));
                let got = f.advance(g).round();
                assert!((got - want).abs() <= 1.0, "{ps} {c:?}: got {got}, want {want}");
            }
        }
        // `at_weight(700)` resolves the same Bold instance as `Skia-Regular_Bold`, and `cut` preserves it.
        let reg = FontFile::read(&bytes, "Skia-Regular").unwrap();
        let bold_by_w = reg.at_weight(700).expect("Skia at_weight(700)");
        assert_eq!(bold_by_w.name(), "Skia-Regular_Bold");
        let used: BTreeSet<u16> = "Skia, its own boldéÅ".chars().filter_map(|c| bold_by_w.glyph(c)).collect();
        let cut = bold_by_w.cut(Some(&used));
        let re = FontFile::from_tables(|tag| {
            let n = u16_at(&cut, 4)? as usize;
            let dir = cut.get(12..12 + 16 * n)?;
            let e = dir.chunks(16).find(|e| e[..4] == *tag)?;
            Some(cut.get(u32_at(e, 8)?..u32_at(e, 8)? + u32_at(e, 12)?)?.to_vec())
        });
        // `cut` omits `cmap` (PDF uses Identity-H CIDs), so check hmtx & glyf directly via raw dir.
        assert!(re.is_none()); // cmap omitted in PDF subset
        let n = u16_at(&cut, 4).unwrap() as usize;
        let tags: BTreeSet<[u8; 4]> = (0..n).map(|i| cut[12 + 16 * i..16 + 16 * i].try_into().unwrap()).collect();
        for dropped in [b"fvar", b"gvar", b"cvt ", b"fpgm", b"prep"] {
            assert!(!tags.contains(dropped), "instanced subset should drop {:?}", std::str::from_utf8(dropped));
        }
        let hmtx_e = cut[12..12 + 16 * n].chunks(16).find(|e| &e[..4] == b"hmtx").unwrap();
        let hmtx = &cut[u32_at(hmtx_e, 8).unwrap()..u32_at(hmtx_e, 8).unwrap() + u32_at(hmtx_e, 12).unwrap()];
        let units = f64::from(u16_at(bold_by_w.table(b"head"), 18).unwrap());
        let g_s = bold_by_w.glyph('S').unwrap() as usize;
        let cut_adv = (f64::from(u16_at(hmtx, 4 * g_s).unwrap()) * 1000.0 / units).round();
        assert!((cut_adv - 560.0).abs() <= 1.0, "cut hmtx 'S' advance = {cut_adv}, want 560");
    }
}
