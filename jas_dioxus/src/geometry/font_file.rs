//! A font's file, read and cut for the page (PRINT.md, Letters): which glyph draws a
//! letter, how wide it is, and a file that holds the glyphs a page uses and no more.
//!
//! Two kinds of outline are known: `glyf`, which is cut, and `CFF `, whose glyphs stay
//! where they are and are emptied. A glyph keeps its number, so what points at it does
//! too. Nothing here trusts the file: a number that points outside it is no answer.

use std::collections::{BTreeMap, BTreeSet};

type Tag = [u8; 4];

/// The tables a page needs of a font.
pub const TABLES: [&Tag; 18] = [b"head", b"hhea", b"maxp", b"hmtx", b"cmap", b"OS/2", b"post", b"name",
                                b"loca", b"glyf", b"cvt ", b"fpgm", b"prep", b"CFF ", b"fvar", b"sbix",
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
#[derive(Debug, PartialEq)]
pub struct FontFile {
    tables: BTreeMap<Tag, Vec<u8>>,
    /// Where in `cmap` the letters are, and whether they are a symbol font's.
    letters: (usize, bool),
    glyphs: u16,
    cff: Option<Cff>,
}

impl FontFile {
    /// The face of that PostScript name in a file or a collection of them; the first
    /// where none has the name.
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
        if file.get(..4)? != b"ttcf" { return face(0); }
        let at: Vec<usize> = (0..u32_at(file, 8)?.min(256)).map_while(|i| u32_at(file, 12 + 4 * i)).collect();
        at.iter().find_map(|a| face(*a).filter(|f| f.name() == name)).or_else(|| face(*at.first()?))
    }

    /// The face whose tables `table` gives. None for one that may not be embedded, or
    /// that has no outlines of the two kinds.
    pub fn from_tables(mut table: impl FnMut(&Tag) -> Option<Vec<u8>>) -> Option<Self> {
        let mut f = Self { tables: BTreeMap::new(), letters: (0, false), glyphs: 0, cff: None };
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
        let i = glyph.min(self.measured().unwrap_or(1) - 1) as usize;
        self.thousandths(u16_at(self.table(b"hmtx"), 4 * i).unwrap_or(0).into())
    }

    /// Whether it is a face that can be any weight or width, whose outlines are those of one.
    pub fn varies(&self) -> bool {
        self.tables.contains_key(b"fvar")
    }

    pub fn weight(&self) -> u16 {
        u16_at(self.table(b"OS/2"), 4).unwrap_or(400)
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
        let (mut glyf, mut loca) = (vec![], vec![0; 4]);
        for g in 0..count as u16 {
            if kept.contains(&g) { glyf.extend_from_slice(self.outline(g).unwrap_or(&[])); }
            glyf.resize(glyf.len().next_multiple_of(4), 0);
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        }
        let measured = (self.measured().unwrap_or(1) as usize).min(count);
        let mut hmtx = self.table(b"hmtx").to_vec();
        hmtx.truncate(4 * measured + 2 * (count - measured));
        let with = |tag: &Tag, at: usize, n: u16| {
            let mut t = self.table(tag).to_vec();
            if let Some(bytes) = t.get_mut(at..at + 2) { bytes.copy_from_slice(&n.to_be_bytes()); }
            t
        };
        let mut tables = vec![(*b"glyf", glyf), (*b"head", with(b"head", 50, 1)), (*b"hhea", with(b"hhea", 34, measured as u16)),
                              (*b"hmtx", hmtx), (*b"loca", loca), (*b"maxp", with(b"maxp", 4, count as u16))];
        for tag in [b"cvt ", b"fpgm", b"prep"] {
            if let Some(t) = self.tables.get(tag) { tables.push((*tag, t.clone())); }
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
#[derive(Debug, PartialEq)]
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
        for of in [boxes::tables(), boxes::compact(false), boxes::compact(true)] {
            let good = file_of(of.into_iter().collect());
            let mut try_one = |bytes: &[u8]| {
                let Some(f) = FontFile::read(bytes, "Boxes") else { return };
                read += 1;
                for c in [' ', 'A', 'B', '日', '\u{1f600}'] { f.glyph(c).map(|g| (f.advance(g), f.code(g))); }
                (f.description(), f.cut(Some(&BTreeSet::from([2, 900]))), f.cut(None));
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
}
