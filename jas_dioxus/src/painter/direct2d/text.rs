//! `draw_text_run` on DirectWrite.
//!
//! # This file is where the project's largest open divergence lives
//!
//! S3 named host text metrics as the #1 cross-port risk and B1 confirmed it:
//! **no API can make DirectWrite agree with Chrome's `measureText`.** Different
//! shapers, different font resolution, and jas bundles no font file while
//! defaulting to the CSS generic `sans-serif`, which DirectWrite has no concept
//! of. The Captain has ruled the fix — **2a: one shared measurer in the core,
//! backends only draw** — with **2b (full `PlacedGlyphs`) as the endgame**.
//!
//! Until 2a lands, ADVANCES COME FROM DIRECTWRITE, and that is a divergence, not
//! a detail. It is confined to `placed` below so 2a has one
//! function to delete.
//!
//! # Why `DrawGlyphRun` and not `DrawText`
//!
//! `TextRun::FastRun` carries a BASELINE origin `(x, y)`. `DrawText` takes a
//! layout RECT whose top edge is the ascent top, so using it would require
//! subtracting an ascent — a conversion that is easy to get subtly wrong and
//! silently shifts every line vertically. `DrawGlyphRun` takes the baseline
//! origin directly, so there is nothing to convert.
//!
//! It is also the shape 2b wants: a `PlacedGlyphs` run is the same call with
//! advances zeroed and per-glyph offsets supplied, which is the documented
//! DirectWrite idiom for absolute positioning.
//!
//! # The font-family policy is app-authored, and it should not be
//!
//! DirectWrite has no CSS generic families. `sans-serif` has to become a real
//! family name, and the browser resolved that from a PER-USER PREFERENCE — so
//! there is no fixed target to match, and any mapping here is a guess with a
//! default. Named loudly rather than buried: 2a's bundled font removes this
//! whole function.

use windows::core::{implement, Interface, OutRef, Ref, Result, PCWSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN, D2D1_FIGURE_END,
    D2D1_FIGURE_END_CLOSED, D2D1_FILL_MODE, D2D1_PATH_SEGMENT, ID2D1SimplifiedGeometrySink,
    ID2D1SimplifiedGeometrySink_Impl,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1RenderTarget, D2D1_DRAW_TEXT_OPTIONS_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory2, IDWriteFont, IDWriteFont3, IDWriteFontCollection,
    IDWriteFontFace, IDWriteFontFallback, IDWriteNumberSubstitution, IDWriteTextAnalysisSink,
    IDWriteTextAnalysisSink_Impl, IDWriteTextAnalysisSource, IDWriteTextAnalysisSource_Impl,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_ALTERNATES,
    DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_LIGATURES, DWRITE_FONT_FEATURE_TAG_DISCRETIONARY_LIGATURES,
    DWRITE_FONT_FEATURE_TAG_GLYPH_COMPOSITION_DECOMPOSITION, DWRITE_FONT_FEATURE_TAG_HISTORICAL_LIGATURES,
    DWRITE_FONT_FEATURE_TAG_KERNING, DWRITE_FONT_FEATURE_TAG_LOCALIZED_FORMS, DWRITE_FONT_FEATURE_TAG_MARK_POSITIONING,
    DWRITE_FONT_FEATURE_TAG_MARK_TO_MARK_POSITIONING, DWRITE_FONT_FEATURE_TAG_REQUIRED_LIGATURES,
    DWRITE_FONT_FEATURE_TAG_STANDARD_LIGATURES, DWRITE_GLYPH_OFFSET, DWRITE_LINE_BREAKPOINT,
    DWRITE_SCRIPT_ANALYSIS, DWRITE_SHAPING_GLYPH_PROPERTIES, DWRITE_SHAPING_TEXT_PROPERTIES,
    DWRITE_FONT_SIMULATIONS, DWRITE_FONT_SIMULATIONS_BOLD, DWRITE_FONT_SIMULATIONS_OBLIQUE,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STYLE_OBLIQUE, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_GLYPH_RUN, DWRITE_MEASURING_MODE_NATURAL, DWRITE_READING_DIRECTION,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_TYPOGRAPHIC_FEATURES,
};
use windows_numerics::Vector2;

use unicode_segmentation::UnicodeSegmentation;

use crate::geometry::font_file::FontFile;
use crate::geometry::pdf::PrintedFace;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

/// The three parts of a `TextRun::FastRun`'s `font` field.
///
/// ⛔ THAT FIELD IS A CSS FONT SHORTHAND MINUS THE SIZE, and this backend did
/// not know it. Measured 2026-09-01: the seam builds
/// `format!("{style} {weight} {family}")` and `Canvas2dPainter` consumes it as
/// `set_font("{size}px {font}")` — valid CSS, and it works. Direct2D passed the
/// WHOLE string to [`resolve_family`], which matches a bare family, so
/// `"normal normal sans-serif"` resolved to nothing and drew **0 pixels** where
/// `"sans-serif"` drew **615**. The seam and Canvas2D agreed; this backend was
/// the odd one out.
///
/// ⚖️ The contract is therefore the OTHER TWO, not a preference of mine: two
/// independent consumers already read the field one way.
#[derive(Debug, PartialEq)]
pub struct FontSpec<'a> {
    pub family: &'a str,
    pub weight: DWRITE_FONT_WEIGHT,
    pub style: DWRITE_FONT_STYLE,
}

/// Parse `"{style} {weight} {family}"`, honouring style and weight rather than
/// dropping them.
///
/// ⚠️ THE FAMILY IS THE TAIL, NOT THE LAST WORD. `"normal normal Times New
/// Roman"` has a three-word family; splitting on whitespace and taking the last
/// token would resolve `"Roman"` — a family that does not exist, which fails
/// closed here but would be an invisible typeface change on a system where it
/// did. So leading tokens are consumed ONLY while they are recognised keywords,
/// and everything from the first unrecognised token onward is the family.
///
/// An absent style/weight is `normal`, which is what CSS means by omitting them.
pub fn parse_font_spec(font: &str) -> FontSpec<'_> {
    let mut style = DWRITE_FONT_STYLE_NORMAL;
    let mut weight = DWRITE_FONT_WEIGHT_NORMAL;
    let mut rest = font.trim();
    loop {
        let (head, tail) = match rest.split_once(char::is_whitespace) {
            Some((h, t)) => (h, t.trim_start()),
            // The last token is always the family, never a keyword: a font
            // named only `"bold"` is a family called bold.
            None => break,
        };
        match head {
            "italic" => style = DWRITE_FONT_STYLE_ITALIC,
            "oblique" => style = DWRITE_FONT_STYLE_OBLIQUE,
            "bold" => weight = DWRITE_FONT_WEIGHT_BOLD,
            "bolder" => weight = DWRITE_FONT_WEIGHT_BOLD,
            "lighter" => weight = DWRITE_FONT_WEIGHT_LIGHT,
            "normal" => {}
            // A numeric CSS weight (100..900). DirectWrite's enum IS that
            // number, so no table is needed and none is invented.
            n if n.len() == 3 && n.chars().all(|c| c.is_ascii_digit()) => {
                if let Ok(v) = n.parse::<i32>() {
                    if (100..=900).contains(&v) {
                        weight = DWRITE_FONT_WEIGHT(v);
                    }
                }
            }
            // ⇒ NOT A KEYWORD, SO THE FAMILY STARTS HERE. Everything left,
            // spaces included.
            _ => break,
        }
        rest = tail;
    }
    FontSpec { family: resolve_family(rest), weight, style }
}

/// CSS generic → a real Windows family.
///
/// **This is a policy, not a mapping.** The browser picked `sans-serif` from a
/// per-user preference; there is no correct answer to reproduce. 2a's bundled
/// font deletes this.
pub fn resolve_family(css: &str) -> &str {
    match css {
        "sans-serif" => "Segoe UI",
        "serif" => "Times New Roman",
        "monospace" => "Consolas",
        other => other,
    }
}

/// UTF-16 **with a NUL terminator**. `PCWSTR` is a pointer to a NUL-terminated
/// wide string; handing it an unterminated buffer makes the callee read past the
/// end. That is undefined behaviour whose observable symptom here was
/// `FindFamilyName` reporting that "Segoe UI" does not exist -- a plausible,
/// entirely wrong answer rather than a crash.
fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The DirectWrite factory, created once per process.
fn factory() -> Result<IDWriteFactory> {
    unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
}

/// The families a CSS `font-family` asks for, in order: `"Open Sans", Arial`.
fn families(css: &str) -> impl Iterator<Item = &str> {
    css.split(',').map(|f| resolve_family(f.trim().trim_matches(['"', '\'']).trim())).filter(|f| !f.is_empty())
}

/// The own face of a spec (the tests' door; the app's is [`Resolved`]).
#[cfg(test)]
fn font_face(spec: &FontSpec) -> Result<IDWriteFontFace> {
    unsafe { found(spec)?.2.CreateFontFace() }
}

/// Resolve a `font-family` to a font via the system collection: the first
/// of its families this machine has, else the default one. With it, the collection
/// and the name of the family it was found under (NUL-terminated): the base a letter
/// it has not is asked of the fallback for ([`Resolved`]).
///
/// ⚖️ THE DEFAULT IS ROW 548'S, AND IT REVERSES A RULE THIS FILE KEPT. A family
/// the machine lacks was an error here, so that no document would be drawn in
/// the wrong typeface on one platform only. The other two apps draw one in
/// their default face (a browser's rule; `TextMeasure.swift`'s `systemFont`),
/// so refusing WAS the difference, and what it cost was the text, or the whole
/// page where the text is measured: a file from a Mac that names Helvetica
/// opened as a blank window. The document keeps the name it was given.
fn found(spec: &FontSpec) -> Result<(IDWriteFontCollection, Vec<u16>, IDWriteFont)> {
    let f = factory()?;
    unsafe {
        // windows-rs 0.62 uses the out-param form here, not a return value.
        let mut coll_opt = None;
        f.GetSystemFontCollection(&mut coll_opt, false)?;
        let coll = coll_opt.ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?;
        let mut found = None;
        for family in families(spec.family).chain([resolve_family("sans-serif")]) {
            let mut idx = 0u32;
            let mut exists = windows::core::BOOL(0);
            let name = utf16(family);
            coll.FindFamilyName(PCWSTR(name.as_ptr()), &mut idx, &mut exists)?;
            if exists.as_bool() {
                found = Some((idx, name));
                break;
            }
        }
        let (idx, name) = found.ok_or_else(|| windows::core::Error::from_hresult(E_FAIL))?;
        let fam = coll.GetFontFamily(idx)?;
        // ⇒ THE PARSED WEIGHT AND STYLE, not three hardcoded NORMALs. Dropping
        // them is why `<text font-weight="bold">` rendered regular here while
        // rendering bold everywhere else -- a wrong picture, not a missing one.
        let font = fam.GetFirstMatchingFont(spec.weight, DWRITE_FONT_STRETCH_NORMAL, spec.style)?;
        Ok((coll, name, font))
    }
}

/// The faces a text in one font is drawn in: the font's own, and for a letter it has
/// not, the face DirectWrite's own fallback gives that letter
/// (`IDWriteFontFallback::MapCharacters`, for the text's weight and slant and this
/// machine's locale), as a browser on Windows does and as the Mac does with Core
/// Text's. Row 611: before, the own face's glyph 0 was drawn, a box, and the page
/// printed a question mark. A letter that no face has is still the own face's box.
///
/// ⚖️ ONE ANSWER FOR THE DRAWING, THE MEASURING AND THE PAGE: all three ask
/// [`Resolved::glyph`], so a letter cannot be drawn in one face and measured in
/// another. A letter is asked of the fallback BY ITSELF, never with its neighbours,
/// so that the answer is the letter's and the same in every run it is in.
///
/// ⚠️ THE FALLBACK'S SCALE IS READ AND NOT APPLIED: the system's mappings carry none
/// (a scale comes only from a fallback built by `IDWriteFontFallbackBuilder`), and a
/// page could not carry one. `fallback_tests` asserts it is 1 for its letters.
struct Resolved {
    coll: IDWriteFontCollection,
    family: Vec<u16>,
    weight: DWRITE_FONT_WEIGHT,
    style: DWRITE_FONT_STYLE,
    /// Made when a letter first needs it, as most texts never do.
    fallback: OnceCell<Option<(IDWriteFontFallback, Vec<u16>)>>,
    /// This machine's locale, NUL-terminated, for the shaper.
    locale: Vec<u16>,
    /// The own font first, then each other font a letter took, once.
    fonts: RefCell<Vec<(IDWriteFont, IDWriteFontFace)>>,
    /// Each letter the own face has not: the font it is drawn in and its glyph.
    others: RefCell<HashMap<char, (usize, u16)>>,
}

impl Resolved {
    fn new(spec: &FontSpec) -> Result<Resolved> {
        let (coll, family, font) = found(spec)?;
        let face = unsafe { font.CreateFontFace()? };
        Ok(Resolved {
            coll, family, weight: spec.weight, style: spec.style,
            fallback: OnceCell::new(),
            locale: user_locale(),
            fonts: RefCell::new(vec![(font, face)]),
            others: RefCell::new(HashMap::new()),
        })
    }

    fn face(&self, i: usize) -> IDWriteFontFace {
        self.fonts.borrow()[i].1.clone()
    }

    /// The font a letter is drawn in, 0 for the own one, and its glyph there.
    fn glyph(&self, c: char) -> (usize, u16) {
        match glyph_in(&self.face(0), c) {
            0 => self.other(c),
            g => (0, g),
        }
    }

    /// A letter the own face has not, asked of the fallback once.
    fn other(&self, c: char) -> (usize, u16) {
        if let Some(at) = self.others.borrow().get(&c) {
            return *at;
        }
        let at = self.mapped(c).unwrap_or((0, 0));
        self.others.borrow_mut().insert(c, at);
        at
    }

    /// The font the fallback gives a letter, and the scale it gives with it.
    fn map(&self, c: char) -> Option<(IDWriteFont, f32)> {
        let (fallback, locale) = self.fallback.get_or_init(|| {
            let fallback = factory().and_then(|f| f.cast::<IDWriteFactory2>()).and_then(|f| unsafe { f.GetSystemFontFallback() });
            fallback.ok().map(|f| (f, user_locale()))
        }).as_ref()?;
        let text: Vec<u16> = c.encode_utf16(&mut [0; 2]).to_vec();
        let n = text.len() as u32;
        let source: IDWriteTextAnalysisSource = Source { text, locale: locale.clone() }.into();
        let (mut length, mut font, mut scale): (u32, Option<IDWriteFont>, f32) = (0, None, 1.0);
        unsafe {
            fallback.MapCharacters(&source, 0, n, &self.coll, PCWSTR(self.family.as_ptr()),
                self.weight, self.style, DWRITE_FONT_STRETCH_NORMAL, &mut length, &mut font, &mut scale).ok()?;
        }
        font.filter(|_| length == n).map(|font| (font, scale))
    }

    fn mapped(&self, c: char) -> Option<(usize, u16)> {
        let (font, _scale) = self.map(c)?;
        let face = unsafe { font.CreateFontFace().ok()? };
        let g = glyph_in(&face, c);
        if g == 0 {
            return None;
        }
        let mut fonts = self.fonts.borrow_mut();
        let i = match fonts.iter().position(|(f, _)| same_font(f, &font)) {
            Some(i) => i,
            None => {
                fonts.push((font, face));
                fonts.len() - 1
            }
        };
        Some((i, g))
    }

    /// A text as the runs of one face each, in order, each with its text (UTF-16): the
    /// own face's glyphs asked for the whole text at once, and only a letter it has not
    /// one by one. The runs are shaped by [`placed`].
    fn runs(&self, text: &str) -> Result<Vec<(IDWriteFontFace, Vec<u16>)>> {
        let mut codepoints: Vec<u32> = text.chars().map(|c| c as u32).collect();
        let mut own = vec![0u16; codepoints.len()];
        // GetGlyphIndices IS the cmap lookup, so no Rust shaping crate is
        // needed for a FastRun -- B1's finding, and it is why 2b's shaper only
        // has to produce glyph ids, not do font resolution.
        unsafe { self.face(0).GetGlyphIndices(codepoints.as_mut_ptr(), codepoints.len() as u32, own.as_mut_ptr())? };
        let mut runs: Vec<(usize, Vec<u16>)> = vec![];
        for (c, g) in text.chars().zip(own) {
            let i = if g == 0 { self.other(c).0 } else { 0 };
            if !matches!(runs.last(), Some((j, _)) if *j == i) {
                runs.push((i, vec![]));
            }
            if let Some((_, units)) = runs.last_mut() {
                units.extend(c.encode_utf16(&mut [0; 2]).iter());
            }
        }
        Ok(runs.into_iter().map(|(i, units)| (self.face(i), units)).collect())
    }

    /// A text as it is set: each stretch of it in one face, placed, with the letter
    /// spacing that falls to it of the whole text's ([`spacing_after`]).
    fn set(&self, text: &str, size: f64, letter_spacing: f64) -> Result<Vec<(IDWriteFontFace, Placed)>> {
        let after = if letter_spacing != 0.0 && text.chars().any(crate::algorithms::text_layout::is_virama) {
            let measure = |s: &str| -> f64 {
                self.set(s, size, 0.0)
                    .map(|runs| runs.into_iter().flat_map(|(_, p)| p.advances).map(|a| a as f64).sum())
                    .unwrap_or(0.0)
            };
            spacing_after_shaped(text, letter_spacing, &measure)
        } else {
            spacing_after(text, letter_spacing)
        };
        let mut at = 0;
        self.runs(text)?.into_iter().map(|(face, units)| {
            let made = placed(&face, &units, size, &after[at..at + units.len()], &self.locale)?;
            at += units.len();
            Ok((face, made))
        }).collect()
    }

    #[cfg(test)]
    fn family_of(&self, c: char) -> Option<String> {
        let (i, g) = self.glyph(c);
        if g == 0 {
            return None;
        }
        let font = self.fonts.borrow()[i].0.clone();
        unsafe {
            let names = font.GetFontFamily().ok()?.GetFamilyNames().ok()?;
            let mut name = vec![0u16; names.GetStringLength(0).ok()? as usize + 1];
            names.GetString(0, &mut name).ok()?;
            Some(String::from_utf16_lossy(&name[..name.len() - 1]))
        }
    }
}

/// A letter's glyph in a face, 0 where it has none.
fn glyph_in(face: &IDWriteFontFace, c: char) -> u16 {
    let mut glyph = [0u16];
    match unsafe { face.GetGlyphIndices([c as u32].as_ptr(), 1, glyph.as_mut_ptr()) } {
        Ok(()) => glyph[0],
        Err(_) => 0,
    }
}

/// Whether two fonts are one (`IDWriteFont3::Equals`, Windows 10 on). Where it cannot
/// be asked each letter's font is kept apart: a page then holds one face twice, and
/// the drawing does not change.
fn same_font(a: &IDWriteFont, b: &IDWriteFont) -> bool {
    a.cast::<IDWriteFont3>().is_ok_and(|a| unsafe { a.Equals(b) }.as_bool())
}

/// This machine's locale, NUL-terminated: what the fallback chooses among Han faces
/// by, as the browser and the Mac do by the person's language.
fn user_locale() -> Vec<u16> {
    let mut name = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH
    match unsafe { GetUserDefaultLocaleName(&mut name) } {
        n if n > 0 => name[..n as usize].to_vec(),
        _ => utf16("en-us"),
    }
}

/// A text as DirectWrite's analysis reads it (one letter for the fallback, a run for the
/// shaper): from left to right, in one locale, with no number substitution.
#[implement(IDWriteTextAnalysisSource)]
struct Source {
    text: Vec<u16>,
    locale: Vec<u16>,
}

impl IDWriteTextAnalysisSource_Impl for Source_Impl {
    fn GetTextAtPosition(&self, at: u32, text: *mut *mut u16, length: *mut u32) -> Result<()> {
        let rest = self.text.get(at as usize..).filter(|r| !r.is_empty());
        unsafe {
            *text = rest.map_or(std::ptr::null_mut(), |r| r.as_ptr() as *mut u16);
            *length = rest.map_or(0, |r| r.len() as u32);
        }
        Ok(())
    }

    fn GetTextBeforePosition(&self, at: u32, text: *mut *mut u16, length: *mut u32) -> Result<()> {
        let before = self.text.get(..at as usize).filter(|b| !b.is_empty());
        unsafe {
            *text = before.map_or(std::ptr::null_mut(), |b| b.as_ptr() as *mut u16);
            *length = before.map_or(0, |b| b.len() as u32);
        }
        Ok(())
    }

    fn GetParagraphReadingDirection(&self) -> DWRITE_READING_DIRECTION {
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
    }

    fn GetLocaleName(&self, at: u32, length: *mut u32, locale: *mut *mut u16) -> Result<()> {
        unsafe {
            *length = (self.text.len() as u32).saturating_sub(at);
            *locale = self.locale.as_ptr() as *mut u16;
        }
        Ok(())
    }

    fn GetNumberSubstitution(&self, at: u32, length: *mut u32, substitution: OutRef<IDWriteNumberSubstitution>) -> Result<()> {
        unsafe { *length = (self.text.len() as u32).saturating_sub(at) };
        substitution.write(None)
    }
}

/// The face that draws a run, as an exported page holds it (`geometry::pdf`): its own
/// tables, and what DirectWrite makes of its letters where the family has no bold or
/// no slanted ones. None for a face that may not be embedded, and for a weight that a
/// face which can be any is not stored in.
pub fn printed_faces(font: &str) -> Vec<PrintedFace> {
    printed_faces_of(font, &BTreeSet::new())
}

/// [`printed_faces`], and after the own face the face of each of `letters` that it has
/// not, as the drawing has it, printing only those letters.
pub fn printed_faces_of(font: &str, letters: &BTreeSet<char>) -> Vec<PrintedFace> {
    let Ok(resolved) = Resolved::new(&parse_font_spec(font)) else { return vec![] };
    let mut others: BTreeMap<usize, BTreeSet<char>> = BTreeMap::new();
    for c in letters.iter().copied().filter(|c| !c.is_whitespace()) {
        match resolved.glyph(c) {
            (0, _) => {}
            (i, _) => { others.entry(i).or_default().insert(c); }
        }
    }
    let fonts = resolved.fonts.borrow();
    let own = printed_face(&fonts[0].0, None);
    own.into_iter().chain(others.into_iter().filter_map(|(i, only)| printed_face(&fonts[i].0, Some(only)))).collect()
}

fn printed_face(font: &IDWriteFont, only: Option<BTreeSet<char>>) -> Option<PrintedFace> {
    unsafe {
        let face = font.CreateFontFace().ok()?;
        let file = FontFile::from_tables(|tag| table_of(&face, tag))?;
        let made = face.GetSimulations();
        let has = |what: DWRITE_FONT_SIMULATIONS| made.0 & what.0 != 0;
        let file = if !has(DWRITE_FONT_SIMULATIONS_BOLD) && file.varies() && file.weight() as i32 != font.GetWeight().0 {
            file.at_weight(font.GetWeight().0 as u16)?
        } else {
            file
        };
        Some(PrintedFace {
            file: Rc::new(file),
            thicker: if has(DWRITE_FONT_SIMULATIONS_BOLD) { 1.0 / 32.0 } else { 0.0 },
            slant: if has(DWRITE_FONT_SIMULATIONS_OBLIQUE) { 1.0 / 3.0 } else { 0.0 },
            only,
        })
    }
}

/// A table of the face's file.
fn table_of(face: &IDWriteFontFace, tag: &[u8; 4]) -> Option<Vec<u8>> {
    let (mut at, mut len, mut held, mut there) = (std::ptr::null_mut(), 0u32, std::ptr::null_mut(), windows::core::BOOL(0));
    unsafe {
        face.TryGetFontTable(u32::from_le_bytes(*tag), &mut at, &mut len, &mut held, &mut there).ok()?;
        if !there.as_bool() { return None; }
        let table = std::slice::from_raw_parts(at as *const u8, len as usize).to_vec();
        face.ReleaseFontTable(held);
        Some(table)
    }
}

/// A run's glyphs as a line sets them: which glyphs, how far each moves the pen, and
/// where each stands off it.
struct Placed {
    glyphs: Vec<u16>,
    advances: Vec<f32>,
    offsets: Vec<DWRITE_GLYPH_OFFSET>,
}

/// **THE DIVERGENCE, in one function.** A run in one face, shaped as DirectWrite
/// shapes a line (`IDWriteTextAnalyzer`: its scripts, then `GetGlyphs` and
/// `GetGlyphPlacements` for each), with `after` each of its units the letter spacing
/// that stands there ([`spacing_after`]).
/// Row 609: the face's own tables now set its pairs (a `kern` feature in `GPOS`, which
/// Segoe UI has and `GetKerningPairAdjustments` cannot read) and its default
/// features, as a browser's shaper and Core Text do; before, each glyph took its own
/// advance alone, so *AVATAR* was looser here than in every other program.
///
/// ⚠️ FROM LEFT TO RIGHT ONLY: a script written from the right is shaped, joined, and
/// still laid out from the left, as before it was laid out unjoined (row 612).
///
/// Chrome shapes with HarfBuzz against a font it resolved; these numbers will
/// not match it to the last digit, and no gate in this project can see the
/// difference — the conformance corpus injects a synthetic `char_width` measurer
/// and pins the layout algorithm GIVEN a measurer, never the measurer.
///
/// 2a replaces this whole function with the core's shared measurer.
fn placed(face: &IDWriteFontFace, text: &[u16], size: f64, after: &[f64], locale: &[u16]) -> Result<Placed> {
    let mut out = Placed { glyphs: vec![], advances: vec![], offsets: vec![] };
    if text.is_empty() {
        return Ok(out);
    }
    let analyzer = unsafe { factory()?.CreateTextAnalyzer()? };
    let found = Rc::new(RefCell::new(vec![]));
    let source: IDWriteTextAnalysisSource = Source { text: text.to_vec(), locale: locale.to_vec() }.into();
    let sink: IDWriteTextAnalysisSink = Scripts { found: found.clone() }.into();
    unsafe { analyzer.AnalyzeScript(&source, 0, text.len() as u32, &sink)? };
    let mut scripts = found.take();
    scripts.sort_by_key(|(at, _, _)| *at);
    for (at, length, script) in scripts {
        let part = &text[at as usize..(at + length) as usize];
        let n = part.len();
        // Row 716: when a script run carries letter-spacing, disable optional ligatures
        // (liga, clig, dlig, hlig) just as Chrome (CSS Text 3 §8.2) and CoreText
        // (.ligature = 0) do, so spaced "ffi"/"fi" breaks into separate glyphs instead
        // of keeping one ligature glyph. Unspaced runs and joined cursive scripts
        // (where `after` is all 0.0) pass no feature list and keep their default shaping.
        // A feature list takes the place of DirectWrite's own defaults (kerning went with
        // the ligatures), so the list names those too.
        let mut no_ligs = [
            (DWRITE_FONT_FEATURE_TAG_STANDARD_LIGATURES, 0),
            (DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_LIGATURES, 0),
            (DWRITE_FONT_FEATURE_TAG_DISCRETIONARY_LIGATURES, 0),
            (DWRITE_FONT_FEATURE_TAG_HISTORICAL_LIGATURES, 0),
            (DWRITE_FONT_FEATURE_TAG_KERNING, 1),
            (DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_ALTERNATES, 1),
            (DWRITE_FONT_FEATURE_TAG_GLYPH_COMPOSITION_DECOMPOSITION, 1),
            (DWRITE_FONT_FEATURE_TAG_LOCALIZED_FORMS, 1),
            (DWRITE_FONT_FEATURE_TAG_REQUIRED_LIGATURES, 1),
            (DWRITE_FONT_FEATURE_TAG_MARK_POSITIONING, 1),
            (DWRITE_FONT_FEATURE_TAG_MARK_TO_MARK_POSITIONING, 1),
        ]
        .map(|(name, on)| DWRITE_FONT_FEATURE { nameTag: name, parameter: on });
        let feat_set = DWRITE_TYPOGRAPHIC_FEATURES {
            features: no_ligs.as_mut_ptr(),
            featureCount: no_ligs.len() as u32,
        };
        let feat_ptr: *const DWRITE_TYPOGRAPHIC_FEATURES = &feat_set;
        let range_len = n as u32;
        let spaced = after[at as usize..][..n].iter().any(|&more| more != 0.0);
        let (feats, feat_lens, feat_ranges) = if spaced {
            (Some(&feat_ptr as *const _), Some(&range_len as *const u32), 1u32)
        } else {
            (None, None, 0u32)
        };
        // DirectWrite's own advice for the first guess; a face that makes more glyphs
        // than that says so, and is asked again with room for four to a letter.
        let mut room = n * 3 / 2 + 16;
        let (mut cluster, mut props) = (vec![0u16; n], vec![DWRITE_SHAPING_TEXT_PROPERTIES::default(); n]);
        let (glyphs, glyph_props, count) = loop {
            let (mut glyphs, mut glyph_props, mut count) = (vec![0u16; room], vec![DWRITE_SHAPING_GLYPH_PROPERTIES::default(); room], 0u32);
            let got = unsafe {
                analyzer.GetGlyphs(PCWSTR(part.as_ptr()), n as u32, face, false, false, &script, PCWSTR(locale.as_ptr()),
                    None::<&IDWriteNumberSubstitution>, feats, feat_lens, feat_ranges, room as u32,
                    cluster.as_mut_ptr(), props.as_mut_ptr(), glyphs.as_mut_ptr(), glyph_props.as_mut_ptr(), &mut count)
            };
            match got {
                Err(_) if room < n * 4 + 16 => room = n * 4 + 16,
                Err(e) => return Err(e),
                Ok(()) => break (glyphs, glyph_props, count as usize),
            }
        };
        let (mut advances, mut offsets) = (vec![0f32; count], vec![DWRITE_GLYPH_OFFSET::default(); count]);
        unsafe {
            analyzer.GetGlyphPlacements(PCWSTR(part.as_ptr()), cluster.as_ptr(), props.as_mut_ptr(), n as u32,
                glyphs.as_ptr(), glyph_props.as_ptr(), count as u32, face, size as f32, false, false, &script,
                PCWSTR(locale.as_ptr()), feats, feat_lens, feat_ranges, advances.as_mut_ptr(), offsets.as_mut_ptr())?;
        }
        out.glyphs.extend(&glyphs[..count]);
        // On the last glyph of what the face made of the unit it stands after, for an
        // accent on its own is a glyph. A face may make none at all of what draws nothing.
        for (unit, more) in after[at as usize..][..n].iter().enumerate().filter(|(_, more)| **more != 0.0) {
            let end = cluster[unit + 1..].iter().find(|c| **c > cluster[unit]).map_or(count, |c| *c as usize);
            if let Some(last) = advances[..end].last_mut() { *last = (*last as f64 + more) as f32; }
        }
        out.advances.extend(advances);
        out.offsets.extend(offsets);
    }
    Ok(out)
}

fn spacing_after_shaped(text: &str, spacing: f64, measure: &crate::algorithms::text_layout::Measurer<'_>) -> Vec<f64> {
    let mut after = vec![0.0; text.encode_utf16().count()];
    let mut to = 0;
    for (_, letter) in crate::algorithms::text_layout::shaped_letters(text, measure) {
        to += letter.encode_utf16().count();
        if crate::algorithms::text_layout::cluster_gets_letter_spacing(letter) {
            after[to - 1] = spacing;
        }
    }
    after
}

/// The spacing that stands after each UTF-16 unit of a text: once after each letter a
/// reader sees (an extended grapheme cluster, as `add_grapheme_spacing` counts them),
/// over the whole text. A mark can be of another face, or of another script, than the
/// letter it stands on, and is then shaped apart from it.
fn spacing_after(text: &str, spacing: f64) -> Vec<f64> {
    let mut after = vec![0.0; text.encode_utf16().count()];
    let mut to = 0;
    for letter in text.graphemes(true) {
        to += letter.encode_utf16().count();
        if crate::algorithms::text_layout::cluster_gets_letter_spacing(letter) {
            after[to - 1] = spacing;
        }
    }
    after
}

/// What DirectWrite's script analysis says of a text: each stretch of one script.
#[implement(IDWriteTextAnalysisSink)]
struct Scripts {
    found: Rc<RefCell<Vec<(u32, u32, DWRITE_SCRIPT_ANALYSIS)>>>,
}

impl IDWriteTextAnalysisSink_Impl for Scripts_Impl {
    fn SetScriptAnalysis(&self, at: u32, length: u32, script: *const DWRITE_SCRIPT_ANALYSIS) -> Result<()> {
        self.found.borrow_mut().push((at, length, unsafe { *script }));
        Ok(())
    }

    fn SetLineBreakpoints(&self, _at: u32, _length: u32, _breaks: *const DWRITE_LINE_BREAKPOINT) -> Result<()> {
        Ok(())
    }

    fn SetBidiLevel(&self, _at: u32, _length: u32, _explicit: u8, _resolved: u8) -> Result<()> {
        Ok(())
    }

    fn SetNumberSubstitution(&self, _at: u32, _length: u32, _substitution: Ref<IDWriteNumberSubstitution>) -> Result<()> {
        Ok(())
    }
}

/// Draw one `FastRun` at its baseline origin. Returns false when the family
/// cannot be resolved, so the caller reports rather than draws nothing quietly.
pub fn draw_fast_run(
    rt: &ID2D1RenderTarget, brush: &ID2D1Brush,
    font: &str, size: f64, text: &str, letter_spacing: f64, x: f64, y: f64,
) -> bool {
    if text.is_empty() {
        return true;
    }
    let Ok(faces) = Resolved::new(&parse_font_spec(font)) else { return false };
    let Ok(runs) = faces.set(text, size, letter_spacing) else { return false };
    // One glyph run for each face, each where the one before it ends: the pen the
    // measurer ([`try_advance_of`]) gives the same text.
    let mut pen = x;
    for (face, Placed { glyphs, advances: adv, offsets }) in runs {
        let mut run = DWRITE_GLYPH_RUN {
            fontFace: std::mem::ManuallyDrop::new(Some(face)),
            fontEmSize: size as f32,
            glyphCount: glyphs.len() as u32,
            glyphIndices: glyphs.as_ptr(),
            glyphAdvances: adv.as_ptr(),
            glyphOffsets: offsets.as_ptr(),
            isSideways: false.into(),
            bidiLevel: 0,
        };
        unsafe {
            rt.DrawGlyphRun(
                Vector2 { X: pen as f32, Y: y as f32 },
                &run, brush, DWRITE_MEASURING_MODE_NATURAL,
            );
            // The run holds its face by a reference it does not give back itself.
            std::mem::ManuallyDrop::drop(&mut run.fontFace);
        }
        pen += adv.iter().map(|a| *a as f64).sum::<f64>();
    }
    let units = utf16(text);
    let _ = units;
    let _ = D2D1_COLOR_F::default();
    let _ = D2D1_DRAW_TEXT_OPTIONS_NONE;
    true
}

/// Sink collecting DirectWrite glyph outlines into our `PathCommand` vector,
/// translated by `(ox, oy)` (the baseline origin of the glyph run).
#[implement(ID2D1SimplifiedGeometrySink)]
struct OutlineSink {
    cmds: Rc<RefCell<Vec<crate::geometry::element::PathCommand>>>,
    ox: f64,
    oy: f64,
}

impl ID2D1SimplifiedGeometrySink_Impl for OutlineSink_Impl {
    fn SetFillMode(&self, _fillmode: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _vertexflags: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, startpoint: &Vector2, _figurebegin: D2D1_FIGURE_BEGIN) {
        self.cmds.borrow_mut().push(crate::geometry::element::PathCommand::MoveTo {
            x: self.ox + startpoint.X as f64,
            y: self.oy + startpoint.Y as f64,
        });
    }
    fn AddLines(&self, points: *const Vector2, pointscount: u32) {
        if points.is_null() || pointscount == 0 {
            return;
        }
        let slice = unsafe { std::slice::from_raw_parts(points, pointscount as usize) };
        let mut cmds = self.cmds.borrow_mut();
        for p in slice {
            cmds.push(crate::geometry::element::PathCommand::LineTo {
                x: self.ox + p.X as f64,
                y: self.oy + p.Y as f64,
            });
        }
    }
    fn AddBeziers(&self, beziers: *const D2D1_BEZIER_SEGMENT, bezierscount: u32) {
        if beziers.is_null() || bezierscount == 0 {
            return;
        }
        let slice = unsafe { std::slice::from_raw_parts(beziers, bezierscount as usize) };
        let mut cmds = self.cmds.borrow_mut();
        for b in slice {
            cmds.push(crate::geometry::element::PathCommand::CurveTo {
                x1: self.ox + b.point1.X as f64,
                y1: self.oy + b.point1.Y as f64,
                x2: self.ox + b.point2.X as f64,
                y2: self.oy + b.point2.Y as f64,
                x: self.ox + b.point3.X as f64,
                y: self.oy + b.point3.Y as f64,
            });
        }
    }
    fn EndFigure(&self, figureend: D2D1_FIGURE_END) {
        if figureend == D2D1_FIGURE_END_CLOSED {
            self.cmds.borrow_mut().push(crate::geometry::element::PathCommand::ClosePath);
        }
    }
    fn Close(&self) -> Result<()> {
        Ok(())
    }
}

/// Extract the vector outline of one `FastRun` at its baseline origin `(x, y)`
/// via DirectWrite `IDWriteFontFace::GetGlyphRunOutline`, so stroked text on
/// Windows draws through the frozen `Painter` seam (`fill_path` + `stroke_path`,
/// row 578). Returns `None` if the family cannot be resolved or outlined.
pub fn glyph_run_outline(
    font: &str,
    size: f64,
    text: &str,
    letter_spacing: f64,
    x: f64,
    y: f64,
) -> Option<Vec<crate::geometry::element::PathCommand>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    let faces = Resolved::new(&parse_font_spec(font)).ok()?;
    let runs = faces.set(text, size, letter_spacing).ok()?;
    let cmds = Rc::new(RefCell::new(Vec::new()));
    let mut pen = x;
    for (face, Placed { glyphs, advances: adv, offsets }) in runs {
        if !glyphs.is_empty() {
            let sink: ID2D1SimplifiedGeometrySink = OutlineSink {
                cmds: cmds.clone(),
                ox: pen,
                oy: y,
            }
            .into();
            unsafe {
                face.GetGlyphRunOutline(
                    size as f32,
                    glyphs.as_ptr(),
                    Some(adv.as_ptr()),
                    Some(offsets.as_ptr()),
                    glyphs.len() as u32,
                    false,
                    false,
                    &sink,
                )
                .ok()?;
            }
        }
        pen += adv.iter().map(|a| *a as f64).sum::<f64>();
    }
    Some(cmds.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generic-family policy is a POLICY. This test exists so that changing
    /// it is a deliberate act with a diff, not a silent retypesetting of every
    /// document.
    #[test]
    fn css_generics_resolve_to_named_windows_families() {
        assert_eq!(resolve_family("sans-serif"), "Segoe UI");
        assert_eq!(resolve_family("serif"), "Times New Roman");
        assert_eq!(resolve_family("monospace"), "Consolas");
        assert_eq!(resolve_family("Arial"), "Arial", "a real family passes through");
    }

    #[test]
    fn a_real_family_resolves_to_a_font_face() {
        match font_face(&parse_font_spec("Segoe UI")) {
            Ok(_) => {}
            Err(e) => panic!("Segoe UI should exist on Windows: {e:?}"),
        }
    }

    /// A list is asked for in order, its quotes aside, and a generic is one of
    /// its families; a machine with none of them draws its default face, as the
    /// other two apps do. The widths say which face was found.
    #[test]
    fn a_family_list_is_the_first_the_machine_has_else_the_default() {
        let width = |font: &str| try_advance_of(font, 100.0).expect("a face")("Hamburgefons");
        let (times, consolas, default) = (width("Times New Roman"), width("Consolas"), width("sans-serif"));
        assert!(times != consolas && times != default && consolas != default, "the faces must differ for this to tell");
        for (font, want) in [
            ("NoSuchFamily-jas-b1, 'Times New Roman', Consolas", times),
            ("normal normal \"NoSuchFamily-jas-b1\", monospace", consolas),
            ("Consolas,serif", consolas),
            ("serif", times),
            ("NoSuchFamily-jas-b1", default),
            ("normal bold NoSuchFamily-jas-b1, AlsoNone", width("normal bold sans-serif")),
        ] { assert_eq!(width(font), want, "{font}"); }
    }

    /// A page is given the very face that draws: the same glyph for each letter, as
    /// wide, and what DirectWrite makes itself said beside it (Lucida Console has no
    /// bold and no italic file).
    #[test]
    fn a_page_is_given_the_face_that_draws() {
        for font in ["Georgia", "normal bold Segoe UI", "italic normal Times New Roman", "Consolas", "NoSuchFamily-jas-b1"] {
            let faces = printed_faces(font);
            let [face] = &faces[..] else { panic!("{font}: {} faces", faces.len()) };
            assert_eq!((face.thicker, face.slant), (0.0, 0.0), "{font}");
            let drawn = font_face(&parse_font_spec(font)).expect("a face");
            let wide = try_advance_of(font, 1000.0).expect("a measurer");
            for c in "Hamburgefons 12,5 é—ж".chars() {
                let mut glyph = [0u16];
                unsafe { drawn.GetGlyphIndices([c as u32].as_mut_ptr(), 1, glyph.as_mut_ptr()).unwrap() };
                assert_eq!(face.file.glyph(c), Some(glyph[0]), "{font}: {c}");
                let (of_file, of_screen) = (face.file.advance(glyph[0]), wide(&c.to_string()));
                assert!((of_file - of_screen).abs() < 0.01, "{font}: {c} is {of_file}, drawn {of_screen}");
            }
        }
        for (font, thicker, leans) in [("Lucida Console", false, false), ("normal bold Lucida Console", true, false), ("italic normal Lucida Console", false, true)] {
            let face = &printed_faces(font)[0];
            assert_eq!((face.thicker > 0.0, face.slant > 0.0), (thicker, leans), "{font}");
        }
    }

    /// So the exported page holds it, cut to its letters, and none of the faces every
    /// reader has but the one the marks are in.
    #[test]
    fn an_exported_page_holds_the_face_that_draws() {
        let doc = crate::geometry::svg::svg_to_document(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><text x=\"20\" y=\"60\" font-family=\"Georgia\" font-size=\"40\">Жук é</text></svg>");
        let pdf = crate::geometry::pdf::document_to_pdf(&doc);
        let said = String::from_utf8_lossy(&pdf);
        assert_eq!((said.matches("/FontFile2").count(), said.matches("+Georgia /Encoding").count(), said.matches("/Type1").count()), (1, 1, 1), "{said}");
        let whole = font_face(&parse_font_spec("Georgia")).map(|f| table_of(&f, b"glyf").unwrap().len()).unwrap();
        assert!(pdf.len() < whole / 4, "{} bytes, of a face of {whole}", pdf.len());
    }

    /// Advances must scale with size and respond to letter spacing. This does
    /// NOT assert agreement with Chrome -- nothing here can -- it asserts the
    /// arithmetic is the arithmetic.
    #[test]
    fn advances_scale_with_size_and_letter_spacing() {
        let face = font_face(&parse_font_spec("Segoe UI")).expect("face");
        let (text, locale): (Vec<u16>, _) = ("AV".encode_utf16().collect(), user_locale());
        let a16 = placed(&face, &text, 16.0, &[0.0; 2], &locale).unwrap().advances;
        let a32 = placed(&face, &text, 32.0, &[0.0; 2], &locale).unwrap().advances;
        assert!(a16.len() == 2 && a16[0] > 0.0, "a glyph has a positive advance: {a16:?}");
        assert!((a32[0] / a16[0] - 2.0).abs() < 1e-3, "advance scales linearly with em size");

        let spaced = placed(&face, &text, 16.0, &spacing_after("AV", 3.0), &locale).unwrap().advances;
        assert!((spaced[0] - a16[0] - 3.0).abs() < 1e-3, "letter spacing adds per letter");
    }

    /// A loose accent is part of its letter: the spacing stands once after both, as the
    /// layout counts it (`add_grapheme_spacing`), and never between them. No face has an
    /// `x` with an accent, so the two stay two glyphs. The mark may be of another script
    /// than its letter, or come from another face: still one letter. And letters that a
    /// face draws as one glyph are still several: Calibri has one for `ffi`, and the
    /// spacing of all three stands after it.
    #[test]
    fn a_loose_accent_is_spaced_with_its_letter() {
        for family in ["Segoe UI", "Arial", "Georgia", "Calibri"] {
            let faces = Resolved::new(&parse_font_spec(family)).expect("face");
            for (text, letters) in [("x\u{301}s", 2), ("xs", 2), ("e\u{301}s", 2), ("ffi", 3), ("\u{5e9}\u{5b8}\u{5dc}", 2),
                ("a\u{93e}s", 2), ("\u{5d0}\u{93e}\u{5d1}", 2), ("x\u{20d7}s", 2), ("1\u{fe0f}\u{20e3}2", 2),
                ("\u{1f469}\u{200d}\u{1f4bb}!", 2), ("\u{1f469}\u{1f3fd}\u{200d}\u{2764}\u{fe0f}\u{200d}\u{1f468}", 1)] {
                let set = |spacing: f64| -> (Vec<u16>, Vec<f32>) {
                    let runs = faces.set(text, 16.0, spacing).unwrap();
                    (runs.iter().flat_map(|(_, p)| p.glyphs.clone()).collect(), runs.iter().flat_map(|(_, p)| p.advances.clone()).collect())
                };
                let ((glyphs, plain), (same, spaced)) = (set(0.0), set(3.0));
                // Spacing takes a face's own ligature apart (row 716): Calibri's one glyph is
                // three, and there is no pair of glyphs to compare.
                if text == "ffi" && glyphs.len() == 1 {
                    assert_eq!(same.len(), 3, "{family} {text}");
                    continue;
                }
                assert_eq!(glyphs, same, "{family} {text}");
                let more: Vec<f32> = spaced.iter().zip(&plain).map(|(a, b)| a - b).collect();
                assert!((more.iter().sum::<f32>() - 3.0 * letters as f32).abs() < 1e-3, "{family} {text}: {more:?}");
                if text.starts_with('x') && more.len() == 3 {
                    assert!(more[0].abs() < 1e-3 && (more[1] - 3.0).abs() < 1e-3, "{family}: the accent stands off its letter: {more:?}");
                }
            }
        }
    }

    /// What draws nothing, alone and between two letters, spaced: no crash, whether the
    /// face makes a glyph of it or none.
    #[test]
    fn a_character_that_draws_nothing_can_be_spaced() {
        let quiet = (0..0x20).chain(0x7f..0xa0).chain([0xad, 0x34f, 0x61c, 0x17b4, 0x17b5, 0x180e]).chain(0x200b..=0x200f)
            .chain(0x2028..=0x202e).chain(0x2060..=0x206f).chain(0xfe00..=0xfe0f).chain([0xfeff, 0xfffc]).chain(0xfff9..=0xfffb)
            .chain([0xe0001, 0xe0020, 0xe0100]);
        for family in ["Segoe UI", "Arial", "Segoe UI Emoji"] {
            let faces = Resolved::new(&parse_font_spec(family)).expect("face");
            for c in quiet.clone().filter_map(char::from_u32) {
                for text in [c.to_string(), format!("a{c}b"), format!("{c}{c}")] {
                    let set = faces.set(&text, 16.0, 3.0).unwrap_or_else(|e| panic!("{family} {text:?}: {e}"));
                    assert!(set.iter().all(|(_, p)| p.glyphs.len() == p.advances.len()), "{family} {text:?}");
                }
            }
        }
    }

    /// ⭐ ROW 609, THE TWIN OF THE WEB'S `a_kerned_line_is_laid_out_as_it_is_drawn`. A
    /// line is measured whole, its pairs as close as the face sets them, as wide as
    /// DirectWrite's own layout of it (an oracle that is not this file's code); and each
    /// letter of it is laid out where it is drawn: the line up to it, less the letter
    /// alone. Before, every letter took its own advance, and the line was the sum.
    #[test]
    fn a_kerned_line_is_laid_out_as_it_is_drawn() {
        let words = "AVATAR Type To We";
        for family in ["Arial", "Segoe UI"] {
            let measure = try_advance_of(family, 24.0).expect(family);
            let alone: f64 = words.chars().map(|c| measure(&c.to_string())).sum();
            let (whole, theirs) = (measure(words), fallback_tests::laid_out(family, 24.0, words));
            assert!(alone > whole + 3.0, "{family} sets its pairs closer: {alone:.3} alone, {whole:.3} whole");
            assert!((whole - theirs).abs() < 0.01, "{family}: measured {whole:.3}, DirectWrite lays it out {theirs:.3}");
        }
        let mut e = crate::geometry::element::TextElem::from_string(
            2.0, 2.0, words, "Arial", 24.0, "normal", "normal", "none", 0.0, 0.0, None, None, Default::default());
        e.fill = Some(crate::geometry::element::Fill { color: crate::geometry::element::Color::BLACK, opacity: 1.0 });
        let measure = try_advance_of("normal normal Arial", 24.0).expect("Arial");
        let chars: Vec<char> = words.chars().collect();
        let glyphs = crate::algorithms::text_runs::layout_as_drawn(&e, &crate::text_measure::face_measurer).glyphs;
        let wrong: Vec<(char, f64)> = glyphs.iter().enumerate().filter(|(i, g)| {
            let upto: String = chars[..=*i].iter().collect();
            (g.x - (measure(&upto) - measure(&chars[*i].to_string()))).abs() > 0.01
        }).map(|(i, g)| (chars[i], g.x)).collect();
        assert!(glyphs.len() == chars.len() && wrong.is_empty(), "{} glyphs; wrong: {wrong:?}", glyphs.len());
    }

    /// Spacing takes the ligatures away and nothing else: in a word that has none, each
    /// glyph, its kerning and the place of its marks are those of the unspaced word.
    #[test]
    fn spacing_keeps_kerning_marks_and_alternates() {
        let mut wrong = Vec::new();
        for family in ["Segoe UI", "Arial", "Georgia", "Calibri", "Cambria", "Palatino Linotype", "Gabriola"] {
            let faces = Resolved::new(&parse_font_spec(family)).expect("face");
            for text in ["AVATo.", "x\u{301}\u{323}s", "Yo\u{308}g", "q\u{323}\u{302}", "\u{5e9}\u{5b8}\u{5dc}", "\u{915}\u{94d}\u{937}\u{93f}"] {
                let set = |spacing: f64| -> (Vec<u16>, Vec<f32>, Vec<(f32, f32)>) {
                    let runs = faces.set(text, 40.0, spacing).unwrap();
                    (runs.iter().flat_map(|(_, p)| p.glyphs.clone()).collect(), runs.iter().flat_map(|(_, p)| p.advances.clone()).collect(),
                        runs.iter().flat_map(|(_, p)| p.offsets.iter().map(|o| (o.advanceOffset, o.ascenderOffset)).collect::<Vec<_>>()).collect())
                };
                let ((glyphs, plain, at), (same, spaced, moved)) = (set(0.0), set(5.0));
                let more: Vec<f32> = spaced.iter().zip(&plain).map(|(a, b)| a - b).collect();
                if glyphs != same || at != moved || more.iter().any(|m| m.abs() > 1e-3 && (m - 5.0).abs() > 1e-3) {
                    wrong.push(format!("{family} {text}: glyphs {}, offsets {}, {more:?}", glyphs == same, at == moved));
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
    }

    /// ⭐ ROW 716 (Windows half): spaced text disables optional ligatures (`liga`, `clig`,
    /// `dlig`, `hlig`) in DirectWrite shaping so `ffi` / `fi` in Calibri, Candara,
    /// Constantia, Corbel, Gabriola, and Palatino Linotype break into 3 / 2 separate glyphs
    /// (matching Chrome 159 and CoreText), while unspaced text keeps its ligatures and
    /// joined cursive scripts (whose `after` is all 0.0) stay untouched.
    #[test]
    fn spaced_ligatures_break_apart_while_unspaced_stay_joined() {
        for family in ["Calibri", "Candara", "Constantia", "Corbel", "Gabriola", "Palatino Linotype"] {
            let faces = Resolved::new(&parse_font_spec(family)).expect(family);
            for (word, want_spaced_glyphs) in [("ffi", 3usize), ("fi", 2usize)] {
                let plain = faces.set(word, 40.0, 0.0).expect("unspaced");
                let plain_glyphs: usize = plain.iter().map(|(_, p)| p.glyphs.len()).sum();
                assert_eq!(
                    plain_glyphs, 1,
                    "{family} {word} unspaced must stay a single ligature glyph (got {plain_glyphs})"
                );

                let spaced = faces.set(word, 40.0, 5.0).expect("spaced");
                let spaced_glyphs: usize = spaced.iter().map(|(_, p)| p.glyphs.len()).sum();
                assert_eq!(
                    spaced_glyphs, want_spaced_glyphs,
                    "{family} {word} spaced by 5 must break into {want_spaced_glyphs} glyphs (got {spaced_glyphs})"
                );

                let spaced_adv: f64 = spaced.iter().flat_map(|(_, p)| &p.advances).map(|&a| a as f64).sum();
                let plain_adv: f64 = plain.iter().flat_map(|(_, p)| &p.advances).map(|&a| a as f64).sum();
                assert!(
                    spaced_adv > plain_adv + (want_spaced_glyphs as f64 - 0.5) * 5.0,
                    "{family} {word} spaced advance {spaced_adv:.2} too narrow vs unspaced {plain_adv:.2}"
                );
                for (_, p) in &spaced {
                    assert!(
                        p.advances.iter().all(|&a| a > 5.0),
                        "{family} {word} every separated glyph must carry its own advance + spacing: {:?}",
                        p.advances
                    );
                }
            }
        }

        // Mixed joined-script + Latin: spacing breaks `ffi` into 3 glyphs while leaving
        // the Arabic script run (`after == 0.0`) with its exact unspaced glyphs and advances.
        let faces = Resolved::new(&parse_font_spec("Calibri")).expect("Calibri");
        let ar_plain = faces.set("سلام", 40.0, 0.0).expect("arabic plain");
        let ar_spaced = faces.set("سلام", 40.0, 5.0).expect("arabic spaced");
        assert_eq!(ar_plain.len(), ar_spaced.len());
        for ((_, a), (_, b)) in ar_plain.iter().zip(&ar_spaced) {
            assert_eq!(a.glyphs, b.glyphs, "Arabic glyphs must not change when spaced");
            assert_eq!(a.advances, b.advances, "Arabic advances must not change when spaced");
        }
    }
}

#[cfg(test)]
mod shorthand_tests {
    use super::*;

    /// ⭐ THE 0-vs-615 TABLE, KEPT AS A FIXTURE.
    ///
    /// The measurement that opened row DA: the same call, one field changed.
    /// `"normal normal sans-serif"` is what the seam actually sends and it drew
    /// **zero** pixels; `"sans-serif"` drew **615**. Both must now resolve to the
    /// same family, which is the whole of the fix.
    #[test]
    fn the_shorthand_and_the_bare_family_resolve_alike() {
        let bare = parse_font_spec("sans-serif");
        let shorthand = parse_font_spec("normal normal sans-serif");
        assert_eq!(bare.family, "Segoe UI");
        assert_eq!(shorthand.family, bare.family,
                   "the seam sends the shorthand; it must reach the same family as \
                    the bare form, or text draws nothing at all");
        assert_eq!(shorthand.weight, bare.weight);
        assert_eq!(shorthand.style, bare.style);
    }

    /// ⛔ THE FAMILY IS THE TAIL, NOT THE LAST WORD. A multi-word family is the
    /// case a naive `split_whitespace().last()` gets wrong, and it gets it wrong
    /// SILENTLY on a system where the last word happens to name a real family.
    #[test]
    fn a_multi_word_family_survives_the_parse() {
        assert_eq!(parse_font_spec("normal normal Times New Roman").family, "Times New Roman");
        assert_eq!(parse_font_spec("italic bold Segoe UI").family, "Segoe UI");
        assert_eq!(parse_font_spec("serif").family, "Times New Roman", "generics still map");
    }

    /// Style and weight are HONOURED, not dropped. Dropping them rendered a bold
    /// document in regular here and bold everywhere else.
    #[test]
    fn style_and_weight_are_parsed_not_discarded() {
        let b = parse_font_spec("normal bold Arial");
        assert_eq!(b.weight, DWRITE_FONT_WEIGHT_BOLD);
        assert_eq!(b.style, DWRITE_FONT_STYLE_NORMAL);

        let i = parse_font_spec("italic normal Arial");
        assert_eq!(i.style, DWRITE_FONT_STYLE_ITALIC);
        assert_eq!(i.weight, DWRITE_FONT_WEIGHT_NORMAL);

        let both = parse_font_spec("oblique 700 Arial");
        assert_eq!(both.style, DWRITE_FONT_STYLE_OBLIQUE);
        assert_eq!(both.weight, DWRITE_FONT_WEIGHT(700),
                   "a numeric CSS weight IS DirectWrite's enum value; no table is invented");
    }

    /// ⛔ A FAMILY THAT LOOKS LIKE A KEYWORD IS STILL A FAMILY when it is the
    /// only token. Consuming it would leave an EMPTY family, which resolves to
    /// nothing and draws nothing — the failure this whole row is about, reached
    /// through the parser instead of through the caller.
    #[test]
    fn a_lone_keyword_is_a_family_not_a_modifier() {
        assert_eq!(parse_font_spec("bold").family, "bold");
        assert_eq!(parse_font_spec("bold").weight, DWRITE_FONT_WEIGHT_NORMAL);
        assert!(!parse_font_spec("normal normal sans-serif").family.is_empty());
    }
}

#[cfg(test)]
mod pixel_tests {
    use super::*;
    use crate::geometry::element::Color;
    use crate::painter::direct2d::device::HeadlessTarget;
    use crate::painter::direct2d::painter::Direct2DPainter;
    use crate::painter::{Brush, Painter, TextRun};

    const W: u32 = 220;
    const H: u32 = 60;

    fn render(font: &str, text: &str) -> Vec<u8> {
        let t = HeadlessTarget::new(W, H).expect("target");
        unsafe {
            t.target().BeginDraw();
            t.target().Clear(None);
            let mut p = Direct2DPainter::new(t.target());
            p.draw_text_run(
                &TextRun::FastRun {
                    font: font.into(), size: 32.0, text: text.into(),
                    letter_spacing: 0.0, x: 4.0, y: 44.0,
                },
                &Brush::Solid(Color::new(0.0, 0.0, 0.0, 1.0)),
                1.0,
            );
            let _ = t.target().EndDraw(None, None);
        }
        t.read_bgra().expect("readback")
    }

    fn ink(font: &str, text: &str) -> usize {
        render(font, text).chunks_exact(4).filter(|px| px[3] > 32).count()
    }

    /// The x of the right-most inked column: where the pen ended up.
    fn right_edge(font: &str, text: &str) -> u32 {
        let buf = render(font, text);
        (0..W)
            .filter(|x| (0..H).any(|y| buf[(((y * W + x) * 4) + 3) as usize] > 32))
            .max()
            .unwrap_or(0)
    }

    /// ⭐ THE ROW-DA MEASUREMENT, NOW AN ARM. The shorthand the seam sends must
    /// put ink on a surface. Before the parser it put down ZERO.
    #[test]
    fn the_seams_own_font_string_puts_ink_on_the_surface() {
        let n = ink("normal normal sans-serif", "Hello");
        assert!(n > 100,
                "the shorthand the seam actually sends inked {n} pixels -- 0 means the \
                 family did not resolve and text is silently absent");
    }

    /// A family the machine does not have inks what the default face inks, and
    /// a family it has inks something else: the control that the first is not
    /// every family's answer.
    #[test]
    fn a_family_the_machine_lacks_inks_in_the_default_face() {
        let default = ink("sans-serif", "Hello");
        assert_eq!(ink("No Such Family At All 12345", "Hello"), default);
        assert_ne!(ink("Times New Roman", "Hello"), default);
    }

    /// WEIGHT REACHES THE GLYPHS. Bold is not merely parsed — it is a different
    /// face, and a different face inks a different number of pixels.
    #[test]
    fn bold_reaches_directwrite_and_changes_the_pixels() {
        let regular = ink("normal normal sans-serif", "Hello");
        let bold = ink("normal bold sans-serif", "Hello");
        assert!(regular > 100 && bold > 100, "both must draw: {regular} / {bold}");
        assert!(bold > regular,
                "bold must ink MORE than regular ({bold} vs {regular}) -- equal means the \
                 weight was parsed and then dropped before GetFirstMatchingFont");
    }

    /// STYLE REACHES THE GLYPHS too, by the same argument.
    #[test]
    fn italic_reaches_directwrite_and_changes_the_pixels() {
        let upright = ink("normal normal sans-serif", "Hello");
        let italic = ink("italic normal sans-serif", "Hello");
        assert!(upright > 100 && italic > 100, "both draw: {upright} / {italic}");
        assert_ne!(upright, italic,
                   "italic must differ from upright -- identical means the style was \
                    parsed and then dropped");
    }

    /// ⛔ RUNS OF SPACES MUST ADVANCE THE PEN — the `xml:space="preserve"` arm.
    ///
    /// Its own test because `text_xml_space_preserve.svg` is one of the four
    /// documents this row flips, and whitespace is exactly what a glyph pipeline
    /// drops without noticing: **spaces ink no pixels**, so the ink COUNT cannot
    /// see them. Only the position of what follows can, which is why this
    /// measures the right edge instead.
    #[test]
    fn preserved_runs_of_spaces_advance_the_pen() {
        let narrow = right_edge("normal normal sans-serif", "A B");
        let wide = right_edge("normal normal sans-serif", "A   B");
        assert!(narrow > 0 && wide > 0, "both must draw: {narrow} / {wide}");
        assert!(wide > narrow,
                "three preserved spaces must push the 'B' further right than one \
                 ({wide} vs {narrow}) -- equal means the run was collapsed");
    }
}

/// A closure giving the exact advance width of a string in `font` at `size`,
/// or `None` when the face cannot be resolved.
///
/// ⭐ ROW DR: THE METRICS WERE ALWAYS HERE — this is the exposure, not new
/// capability. `advances_from_directwrite` (now [`placed`]) has computed exact per-glyph
/// advances from the font's design metrics since B1; nothing outside this
/// module could reach them, so every painter-generic caller fell back to
/// `text_measure`'s 0.55-per-character stub.
///
/// ⛔ THE FACE IS RESOLVED ONCE, NOT PER CALL. A measurer is asked for every
/// tspan and, on a path, for every GLYPH; resolving the family inside the
/// closure would put a system-font-collection lookup in that loop. It also
/// makes the failure happen at the right moment: a face that cannot be made is
/// `None` HERE, before a caller has committed to laying anything out.
///
/// A letter the face has not is measured in the face it is drawn in ([`Resolved`]),
/// asked once for each letter while the measurer lives.
pub fn try_advance_of(font: &str, size: f64) -> Option<impl Fn(&str) -> f64 + 'static> {
    let faces = Resolved::new(&parse_font_spec(font)).ok()?;
    Some(move |text: &str| {
        if text.is_empty() {
            return 0.0;
        }
        // letter_spacing 0.0: tracking is one of the four features row DA left
        // on legacy, so a measurer that added it would be answering about a
        // route nothing takes.
        let Ok(runs) = faces.set(text, size, 0.0) else { return 0.0 };
        runs.iter().flat_map(|(_, p)| &p.advances).map(|x| *x as f64).sum()
    })
}

/// ⭐ ROW 611: A LETTER THE TEXT'S OWN FACE HAS NOT IS DRAWN, MEASURED AND PRINTED IN
/// THE FACE THAT HAS IT, never as the own face's box and never as a page's question
/// mark. Georgia has no Han letters; the face DirectWrite gives them depends on the
/// machine's locale, so no arm names it: each asks the face [`Resolved`] found, and
/// the measuring arm asks DirectWrite's own text layout, which is not this file's code.
#[cfg(test)]
mod fallback_tests {
    use super::*;
    use crate::geometry::element::Color;
    use crate::painter::direct2d::device::HeadlessTarget;
    use crate::painter::direct2d::painter::Direct2DPainter;
    use crate::painter::{Brush, Painter, TextRun};
    use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS;

    const HAN: &str = "日本語";
    /// A letter no face has: the last of the private planes.
    const NONE: &str = "\u{10FFFD}\u{10FFFD}\u{10FFFD}";
    const W: u32 = 260;
    const H: u32 = 60;

    fn render(font: &str, text: &str) -> Vec<u8> {
        let t = HeadlessTarget::new(W, H).expect("target");
        unsafe {
            t.target().BeginDraw();
            t.target().Clear(None);
            let mut p = Direct2DPainter::new(t.target());
            p.draw_text_run(
                &TextRun::FastRun { font: font.into(), size: 32.0, text: text.into(), letter_spacing: 0.0, x: 4.0, y: 44.0 },
                &Brush::Solid(Color::new(0.0, 0.0, 0.0, 1.0)),
                1.0,
            );
            let _ = t.target().EndDraw(None, None);
        }
        t.read_bgra().expect("readback")
    }

    fn ink(px: &[u8]) -> usize {
        px.chunks_exact(4).filter(|px| px[3] > 32).count()
    }

    /// The family the fallback gives a letter of Georgia's.
    fn fallback(c: char) -> String {
        let r = Resolved::new(&parse_font_spec("Georgia")).expect("Georgia");
        r.family_of(c).unwrap_or_else(|| panic!("no face of this machine draws {c:?} for Georgia"))
    }

    /// The width DirectWrite's own layout gives a line, its fallback and all, in this
    /// machine's locale.
    pub(super) fn laid_out(family: &str, size: f32, text: &str) -> f64 {
        let (f, name, locale) = (factory().unwrap(), utf16(family), user_locale());
        let units: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let mut coll = None;
            f.GetSystemFontCollection(&mut coll, false).unwrap();
            let format = f.CreateTextFormat(PCWSTR(name.as_ptr()), coll.as_ref(), DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, PCWSTR(locale.as_ptr())).unwrap();
            let layout = f.CreateTextLayout(&units, &format, 10_000.0, 1_000.0).unwrap();
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).unwrap();
            m.widthIncludingTrailingWhitespace as f64
        }
    }

    /// The line is as wide as DirectWrite lays it out. ⛔ NOT IN GEORGIA ALONE: its box
    /// is one em, as wide as a Han letter, so three boxes measured 300.000 and passed
    /// for the letters (CI, 12-19, the first red of this arm was its control). Consolas'
    /// box is narrower, and there the boxes cannot pass.
    #[test]
    fn a_letter_its_face_has_not_is_measured_as_directwrite_lays_it_out() {
        for family in ["Georgia", "Consolas"] {
            let m = try_advance_of(family, 100.0).expect(family);
            let (ours, theirs) = (m(HAN), laid_out(family, 100.0, HAN));
            assert!((ours - theirs).abs() < 0.01, "{HAN} in {family} measures {ours:.3}; DirectWrite lays it out {theirs:.3} wide");
        }
        let (boxes, theirs) = (try_advance_of("Consolas", 100.0).expect("Consolas")(NONE), laid_out("Consolas", 100.0, HAN));
        assert!((boxes - theirs).abs() > 1.0, "three boxes of Consolas ({boxes:.3}) must not already be {theirs:.3}, or this cannot tell");
    }

    /// A line of both is the sum of its parts: the second face starts where the first ends.
    #[test]
    fn a_line_of_two_faces_is_measured_by_its_parts() {
        let m = try_advance_of("Georgia", 100.0).expect("Georgia");
        let (latin, han, both) = (m("Ab"), m(HAN), m("Ab日本語"));
        assert!((both - (latin + han)).abs() < 1e-3, "Ab {latin:.3} + {HAN} {han:.3} != {both:.3}");
    }

    /// The letters are the very pixels of the face that has them, and not the boxes.
    #[test]
    fn a_letter_its_face_has_not_is_drawn_in_the_face_that_has_it() {
        let family = fallback('日');
        assert_ne!(family, "Georgia");
        let (in_georgia, in_its_own) = (render("Georgia", HAN), render(&family, HAN));
        assert!(ink(&in_georgia) > 100, "{HAN} in Georgia inked {}", ink(&in_georgia));
        assert!(in_georgia == in_its_own, "{HAN} in Georgia is not as {family} draws it");
        assert!(in_georgia != render("Georgia", NONE), "{HAN} in Georgia is three boxes");
        assert!(render("Georgia", "Ab") != render(&family, "Ab"), "Georgia and {family} must differ for this to tell");
    }

    /// The fallback's scale is not applied ([`Resolved`]), so it had better be 1.
    #[test]
    fn the_systems_fallback_scales_no_letter() {
        let r = Resolved::new(&parse_font_spec("Georgia")).expect("Georgia");
        for c in HAN.chars().chain(['ж', 'é']) {
            if let Some((_, scale)) = r.map(c) {
                assert_eq!(scale, 1.0, "{c:?}");
            }
        }
        assert!(r.map('日').is_some(), "the fallback was asked for nothing");
    }

    /// A page holds the own face for its letters and the other for its own, printing
    /// only those, with the glyphs and widths the drawing has.
    #[test]
    fn a_page_is_given_the_face_of_each_letter() {
        let letters: BTreeSet<char> = "Ab 日本語".chars().collect();
        let faces = printed_faces_of("Georgia", &letters);
        let [own, other] = &faces[..] else { panic!("{} faces", faces.len()) };
        assert!(own.only.is_none());
        assert_eq!(other.only, Some(HAN.chars().collect()));
        let r = Resolved::new(&parse_font_spec("Georgia")).expect("Georgia");
        let wide = try_advance_of(&fallback('日'), 1000.0).expect("a measurer");
        for c in HAN.chars() {
            let (i, g) = r.glyph(c);
            assert!(i > 0 && g != 0, "{c}: font {i}, glyph {g}");
            assert_eq!((own.glyph(c), other.glyph(c)), (None, Some(g)), "{c}");
            let (of_file, of_screen) = (other.file.advance(g), wide(&c.to_string()));
            assert!((of_file - of_screen).abs() < 0.01, "{c} is {of_file}, drawn {of_screen}");
        }
        for c in ['A', 'b'] {
            assert!(own.glyph(c).is_some() && other.glyph(c).is_none(), "{c}");
        }
        assert_eq!(printed_faces("Georgia").len(), 1, "with no letters asked, the own face alone");
    }

    /// So the exported page holds both faces, each cut to its letters.
    #[test]
    fn an_exported_page_holds_the_face_of_each_letter() {
        let doc = crate::geometry::svg::svg_to_document(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><text x=\"20\" y=\"60\" font-family=\"Georgia\" font-size=\"40\">Жук 日本語</text></svg>");
        let said = String::from_utf8_lossy(&crate::geometry::pdf::document_to_pdf(&doc)).into_owned();
        let other = printed_faces_of("Georgia", &HAN.chars().collect())[1].file.name();
        assert_eq!(
            (said.matches("/FontFile").count(), said.matches("+Georgia /Encoding").count(), said.matches(&format!("+{other} /Encoding")).count()),
            (2, 1, 1), "{other}: {said}");
    }
}

#[cfg(test)]
mod measurer_tests {
    use super::*;
    use crate::text_measure::{make_measurer, try_make_measurer};

    /// ⭐ ROW DR's ADVANCE TABLE, PINNED — `"Hello Path"` at 21.3333, the exact
    /// content and size of `text_path_basic.svg`.
    ///
    /// ⛔ THE ASSERTION IS THE CUMULATIVE PEN, NOT THE PER-GLYPH WIDTH, because
    /// that is what text-on-path actually uses: each glyph is placed at the
    /// ACCUMULATED offset, so an error there compounds and — on a curve — lands
    /// every later glyph at a wrong point AND a wrong tangent angle.
    ///
    /// Row DQ measured the stub drifting **20.590 units** by glyph ten. The row
    /// sets the bar at **≤ 1 px at glyph ten**; the real measurer must be
    /// exactly DirectWrite's own sum, so the tolerance here is arithmetic
    /// slack, not a fudge factor.
    #[test]
    fn the_hello_path_advance_table_drifts_under_one_pixel_at_glyph_ten() {
        let font = "normal normal sans-serif";
        let size = 21.3333_f64;
        let m = try_make_measurer(font, size).expect("sans-serif must resolve");

        // The pen, accumulated per character exactly as the text-on-path walk
        // does it.
        let mut pen = 0.0_f64;
        let mut widths = Vec::new();
        for ch in "Hello Path".chars() {
            let w = m(&ch.to_string());
            widths.push(w);
            pen += w;
        }
        assert_eq!(widths.len(), 10, "ten glyphs");

        // The whole run measured in ONE call must equal the sum of the parts:
        // a measurer that disagreed with itself would place glyphs one way and
        // size the run another.
        let whole = m("Hello Path");
        assert!((whole - pen).abs() <= 1.0,
                "per-glyph pen {pen:.3} and whole-run {whole:.3} disagree by more \
                 than a pixel at glyph ten");

        // ⛔ AND IT MUST NOT BE THE STUB. That is the entire point of the row:
        // the stub answers 11.733 for EVERY character, so its pen reaches
        // 117.333 where the real one reaches ~97.
        let stub_pen: f64 = "Hello Path".chars().map(|c| make_measurer(font, size)(&c.to_string())).sum();
        assert!((stub_pen - pen).abs() > 15.0,
                "the real pen {pen:.3} must differ sharply from the stub's \
                 {stub_pen:.3} -- equal means try_make_measurer fell back");

        // ⛔ AND IT MUST BE GLYPH-AWARE, which is the property the stub lacks by
        // construction. 'l' is a narrow glyph and 'H' a wide one; the stub gives
        // them the same number.
        let narrow = m("l");
        let wide = m("H");
        assert!(wide > narrow * 2.0,
                "'H' ({wide:.3}) must be far wider than 'l' ({narrow:.3}) -- equal \
                 or close means the measurer is counting characters, not glyphs");
    }

    /// A family the machine lacks is measured by the face it is DRAWN in, the
    /// default one, never by the 0.55-per-char stub (`make_measurer`), which
    /// lays text out against metrics belonging to no font at all.
    #[test]
    fn a_family_the_machine_lacks_is_measured_by_the_default_face() {
        let width = |font: &str| try_make_measurer(font, 16.0).expect("a measurer")("iiiiMMMM");
        assert_eq!(width("No Such Family At All 12345"), width("sans-serif"));
        assert!(try_make_measurer("normal normal sans-serif", 16.0).is_some(),
                "the seam's own CSS shorthand must resolve (row DA)");
        assert!(try_make_measurer("serif", 16.0).is_some(), "a bare generic too");
    }

    /// ⭐ THE PER-RUN RIGHT-EDGE ARM row DR names — the segmented case.
    ///
    /// Two runs laid end to end: the second starts where the first ends. With
    /// real metrics `"iiii"` advances 15.5 at 16pt; with the stub, 35.2. The
    /// arm asserts the SECOND RUN'S ORIGIN, because that is what a segmented
    /// walk computes and what an ink count cannot see — two runs at the wrong
    /// offsets ink almost exactly as many pixels as two at the right ones.
    #[test]
    fn the_per_run_right_edge_is_the_real_advance_not_the_stub() {
        let font = "normal normal sans-serif";
        let m = try_make_measurer(font, 16.0).expect("resolve");

        let narrow = m("iiii");
        let wide = m("MMMM");
        // The stub gives BOTH 35.200. Real advances differ by ~3.7x.
        assert!(wide > narrow * 3.0,
                "'MMMM' ({wide:.3}) must be far wider than 'iiii' ({narrow:.3}); \
                 the stub returns 35.200 for both");
        // And the second run's origin is the first run's advance -- stated as
        // the quantity the walk actually uses.
        let second_origin = narrow;
        assert!((second_origin - 35.2).abs() > 10.0,
                "the second run must start at the REAL advance ({second_origin:.3}), \
                 not the stub's 35.2");
    }
}
