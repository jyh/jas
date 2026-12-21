//! The fonts in an exported PDF (PRINT.md, Letters): which faces the runs of the
//! drawing are printed in, the letters each page uses of them, and the objects that
//! hold them, written once for the whole file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use crate::geometry::font_file::FontFile;
use crate::geometry::pdf::PdfBuilder;

/// A face of the drawing, as a page prints in it. A platform that has no bold or no
/// slanted letters of a family makes them of the plain ones, and so does the page.
#[derive(Clone, Debug)]
pub struct PrintedFace {
    pub file: Rc<FontFile>,
    /// How much wider each line of a letter is made, as a part of the size.
    pub thicker: f64,
    /// How far a letter leans for each unit up.
    pub slant: f64,
    /// The letters it stands in for another face with. None for all it has.
    pub only: Option<BTreeSet<char>>,
}

impl PrintedFace {
    /// The glyph it prints a letter with, if it does.
    pub fn glyph(&self, c: char) -> Option<u16> {
        self.file.glyph(c).filter(|_| !needs_its_neighbours(c) && self.only.as_ref().is_none_or(|o| o.contains(&c)))
    }
}

/// The faces of a run's font, `<style> <weight> <family>`: each letter is printed in
/// the first that has it, and one that none has in a face every reader has.
pub type Faces = Rc<dyn Fn(&str) -> Vec<PrintedFace>>;

/// A font of the file: its object, and what has been written in it.
struct Held {
    object: usize,
    file: Rc<FontFile>,
    letters: BTreeMap<u16, String>,
}

#[derive(Default)]
pub(super) struct Letters {
    /// Where the faces come from; without one the file holds no font.
    pub faces: Option<Faces>,
    /// Each font is held whole.
    pub whole: bool,
    /// What each font of the drawing was asked to write.
    pub asked: BTreeMap<String, BTreeSet<char>>,
    given: HashMap<String, Vec<PrintedFace>>,
    held: Vec<Held>,
}

impl Letters {
    /// The faces a run is printed in.
    pub fn of(&mut self, font: &str, text: &str) -> Vec<PrintedFace> {
        self.asked.entry(font.to_string()).or_default().extend(text.chars());
        let Some(faces) = &self.faces else { return vec![] };
        self.given.entry(font.to_string()).or_insert_with(|| faces(font)).clone()
    }
}

/// Whether a letter is drawn as its neighbours and the way of its line have it, which
/// is more than a font's list of letters says: from right to left (Hebrew, Arabic and
/// those beside them), or joined and put in another order (the scripts of India,
/// Tibet, Burma, Cambodia and Mongolia).
fn needs_its_neighbours(c: char) -> bool {
    matches!(c as u32, 0x590..=0xdff | 0xf00..=0x109f | 0x1780..=0x18af | 0xfb1d..=0xfdff | 0xfe70..=0xfefe | 0x10800..=0x11fff)
}

impl PdfBuilder {
    /// The font's object and the number by which it calls the glyph of `text`.
    pub(super) fn letter(&mut self, file: &Rc<FontFile>, glyph: u16, text: &str) -> (usize, u16) {
        let held = &mut self.letters.held;
        let i = held.iter().position(|h| Rc::ptr_eq(&h.file, file) || h.file == *file).unwrap_or(held.len());
        if i == self.letters.held.len() {
            let object = self.next_id();
            self.letters.held.push(Held { object, file: file.clone(), letters: BTreeMap::new() });
        }
        let held = &mut self.letters.held[i];
        // One glyph may draw several letters, a space and one that does not break: the first is the plain one.
        held.letters
            .entry(glyph)
            .and_modify(|was| {
                if text < was.as_str() {
                    *was = text.to_string();
                }
            })
            .or_insert_with(|| text.to_string());
        (held.object, file.code(glyph))
    }

    /// The fonts' own objects, once every page is written.
    pub(super) fn write_fonts(&mut self) {
        for Held { object, file, letters } in std::mem::take(&mut self.letters.held) {
            let used: BTreeSet<u16> = letters.keys().copied().collect();
            let whole = self.letters.whole;
            // A font that is a part of one says so, by six letters that tell two parts apart.
            let mut part = used.iter().fold(0xcbf29ce484222325u64, |h, g| (h ^ *g as u64).wrapping_mul(0x100000001b3));
            let tag: String = (0..6).map(|_| { let c = b'A' + (part % 26) as u8; part /= 26; c as char }).collect();
            let name = if whole { file.name() } else { format!("{tag}+{}", file.name()) };
            let bytes = file.cut((!whole).then_some(&used));
            let (kind, key, of) = if file.is_cff() { (0, "FontFile3", "/Subtype /CIDFontType0C".to_string()) } else { (2, "FontFile2", format!("/Length1 {}", bytes.len())) };
            let held = self.write_packed(&of, &bytes);
            let says = self.write_dict(&format!("<< /Type /FontDescriptor /FontName /{name} {} /{key} {held} 0 R >>", file.description()));
            let mut codes: Vec<(u16, u16, String)> = letters.iter().map(|(g, s)| (file.code(*g), *g, s.clone())).collect();
            codes.sort();
            let widths: String = codes.iter().map(|(code, g, _)| format!("{code} [{:.0}] ", file.advance(*g))).collect();
            let map = if kind == 2 { " /CIDToGIDMap /Identity" } else { "" };
            let glyphs = self.write_dict(&format!("<< /Type /Font /Subtype /CIDFontType{kind} /BaseFont /{name} /CIDSystemInfo << /Registry (jas) /Ordering (Identity) /Supplement 0 >> \
                /FontDescriptor {says} 0 R /DW 0 /W [{}]{map} >>", widths.trim_end()));
            let reads = self.write_packed("", as_text(&codes).as_bytes());
            self.write_dict_as(object, &format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{glyphs} 0 R] /ToUnicode {reads} 0 R >>"));
        }
    }
}

/// What each number says, so that a reader can search the page and copy from it.
fn as_text(codes: &[(u16, u16, String)]) -> String {
    let mut out = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /jas-letters def\n/CMapType 2 def\n\
        1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    // A hundred at a time, as the format has it.
    for some in codes.chunks(100) {
        out += &format!("{} beginbfchar\n", some.len());
        for (code, _, s) in some {
            let text: String = s.encode_utf16().map(|u| format!("{u:04X}")).collect();
            out += &format!("<{code:04X}> <{text}>\n");
        }
        out += "endbfchar\n";
    }
    out + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::font_file::boxes;

    /// A space and one that does not break are one glyph: what is copied from the page
    /// is the plain one, whichever was written first. And the glyph is in one font,
    /// though its face was given twice.
    #[test]
    fn a_glyph_says_the_plainest_of_its_letters() {
        let face = || Rc::new(boxes::font(&boxes::tables()).unwrap());
        for order in [[" ", "\u{a0}"], ["\u{a0}", " "]] {
            let mut b = PdfBuilder::new();
            let objects = order.map(|s| b.letter(&face(), 3, s).0);
            assert_eq!(objects[0], objects[1]);
            assert_eq!(b.letters.held.iter().map(|h| h.letters.clone()).collect::<Vec<_>>(), [BTreeMap::from([(3, " ".to_string())])]);
        }
    }

    /// A letter that is drawn as its neighbours have it is not printed by a list of
    /// letters, though the face has it; and a face that stands in prints what it is for.
    #[test]
    fn a_face_prints_the_letters_it_is_for() {
        let mut of = boxes::tables();
        let cmap = of.get_mut(b"cmap").unwrap();
        // An alef where the sun is.
        for at in [12 + 14 + 4, 12 + 16 + 8 + 4] { cmap[at..at + 2].copy_from_slice(&0x627u16.to_be_bytes()); }
        cmap[12 + 16 + 16 + 4..][..2].copy_from_slice(&4u16.wrapping_sub(0x627).to_be_bytes());
        let file = Rc::new(boxes::font(&of).unwrap());
        assert_eq!(file.glyph('\u{627}'), Some(4));
        let face = |only: Option<&str>| PrintedFace { file: file.clone(), thicker: 0.0, slant: 0.0, only: only.map(|o| o.chars().collect()) };
        assert_eq!(['A', 'B', '\u{627}'].map(|c| face(None).glyph(c)), [Some(1), Some(2), None]);
        assert_eq!(['A', 'B'].map(|c| face(Some("B")).glyph(c)), [None, Some(2)]);
        for (c, needs) in [('\u{58f}', false), ('א', true), ('ع', true), ('ह', true), ('ไ', false), ('བ', true), ('ა', false), ('ក', true), ('ﷲ', true), ('ﺀ', true), ('\u{feff}', false), ('𐤀', true)] {
            assert_eq!(needs_its_neighbours(c), needs, "{c:?}");
        }
    }

    /// The hundreds a list of letters is written in, and a letter past the first 65,536.
    #[test]
    fn what_the_numbers_say_is_written_a_hundred_at_a_time() {
        let codes: Vec<(u16, u16, String)> = (0..150)
            .map(|n| (n, n, "a".to_string()))
            .chain([(150, 150, "\u{1f600}".to_string()), (151, 151, "ffi".to_string())])
            .collect();
        let said = as_text(&codes);
        assert!(said.contains("100 beginbfchar\n<0000> <0061>\n") && said.contains("52 beginbfchar\n<0064> <0061>\n"), "{said}");
        assert!(said.contains("<0096> <D83DDE00>\n<0097> <006600660069>\nendbfchar"), "{said}");
    }
}
