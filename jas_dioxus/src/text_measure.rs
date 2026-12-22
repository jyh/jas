//! Text measurement helpers used by the text editor, the renderer and
//! `Element::bounds`.
//!
//! Builds a `Box<dyn Fn(&str) -> f64>` measurer for a given font, backed by
//! a hidden `<canvas>` in the browser. When no DOM is available — cargo tests
//! on the host, and every native build — falls back to a deterministic stub.
//!
//! AT THE CRATE ROOT, and NOT gated behind `feature = "web"`. It used to live
//! in `tools`, which is web-gated because it imports `web_sys`, while being the
//! ONLY definition of the shared character-width law. `Element::bounds` could
//! not reach it in a native build and carried a second, DIVERGENT arm instead
//! (see the CHARWIDTH note in `geometry::element`). `tools::text_measure`
//! re-exports everything here, so existing call sites are unchanged.

#[cfg(all(target_arch = "wasm32", feature = "web"))]
use wasm_bindgen::JsCast;

/// Build the CSS font shorthand used by canvas `set_font`.
pub fn font_string(style: &str, weight: &str, size: f64, family: &str) -> String {
    let families: Vec<_> = family.split(',').map(css_family).collect();
    format!("{style} {weight} {size}px {}", families.join(","))
}

/// A family as CSS reads it: as it is where each of its words may stand bare, which one
/// that begins with a digit may not, and else quoted. None at all is the plain one.
fn css_family(family: &str) -> std::borrow::Cow<'_, str> {
    let name = family.trim();
    if name.is_empty() { return "sans-serif".into(); }
    let quoted = ['"', '\''].iter().any(|q| name.len() > 1 && name.starts_with(*q) && name.ends_with(*q) && name.matches(*q).count() == 2);
    let bare = |word: &str| {
        let letter = |c: char| c.is_alphabetic() || c == '_' || !c.is_ascii();
        word.strip_prefix('-').unwrap_or(word).starts_with(letter) && word.chars().all(|c| letter(c) || c.is_ascii_digit() || c == '-')
    };
    if quoted || name.split_whitespace().all(bare) { return family.into(); }
    let space = if family.starts_with(' ') { " " } else { "" };
    format!("{space}\"{}\"", name.replace(['"', '\\'], "")).into()
}

/// Approximate fallback when no DOM is available (cargo test on the host).
fn fallback_width(font_size: f64) -> impl Fn(&str) -> f64 {
    let per_char = font_size * 0.55;
    move |s: &str| s.chars().count() as f64 * per_char
}

// The font the hidden canvas was last given.
#[cfg(all(target_arch = "wasm32", feature = "web"))]
thread_local!(static SAID: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });

/// Return a measurer that reports pixel widths for the supplied font.
///
/// Reuses a single hidden `<canvas>` element appended to `<body>` (created
/// lazily on first use). Falls back to a stub if there is no `window`.
pub fn make_measurer(font: &str, font_size: f64) -> Box<dyn Fn(&str) -> f64> {
    #[cfg(not(all(target_arch = "wasm32", feature = "web")))]
    {
        let _ = font;
        Box::new(fallback_width(font_size))
    }
    #[cfg(all(target_arch = "wasm32", feature = "web"))]
    {
    let Some(window) = web_sys::window() else {
        return Box::new(fallback_width(font_size));
    };
    let Some(doc) = window.document() else {
        return Box::new(fallback_width(font_size));
    };
    let canvas: web_sys::HtmlCanvasElement = match doc.get_element_by_id("jas-text-measure") {
        Some(el) => el.unchecked_into(),
        None => {
            let el = match doc.create_element("canvas") {
                Ok(e) => e,
                Err(_) => return Box::new(fallback_width(font_size)),
            };
            let canvas: web_sys::HtmlCanvasElement = el.unchecked_into();
            canvas.set_id("jas-text-measure");
            SAID.with_borrow_mut(String::clear);
            // Hide it.
            if let Some(style) = canvas.get_attribute("style") {
                let _ = style; // not used
            }
            canvas
                .set_attribute("style", "display:none;position:absolute;top:-9999px")
                .ok();
            if let Some(body) = doc.body() {
                body.append_child(&canvas).ok();
            }
            canvas
        }
    };
    let ctx: web_sys::CanvasRenderingContext2d = match canvas.get_context("2d") {
        Ok(Some(c)) => c.unchecked_into(),
        _ => return Box::new(fallback_width(font_size)),
    };
    let font = font.to_string();
    Box::new(move |s: &str| {
        // One canvas serves every measurer, and several are in hand at once.
        SAID.with_borrow_mut(|said| if *said != font {
            ctx.set_font(&font);
            said.clone_from(&font);
        });
        ctx.measure_text(s)
            .map(|m: web_sys::TextMetrics| m.width())
            .unwrap_or(0.0)
    })
    }
}

/// A measurer that answers from REAL font metrics, or `None` when the face
/// cannot be resolved.
///
/// ⭐ ROW DR (2026-09-02). [`make_measurer`] above always answers: in the
/// browser from a hidden canvas, and on every native build from a **stub** —
/// `font_size × 0.55` per character. Row DQ measured what that costs the
/// moment anything POSITIONS text by it:
///
/// | string @16 | stub | DirectWrite | error |
/// |---|---|---|---|
/// | `"iiii"` | 35.200 | 15.500 | **+127.1 %** |
/// | `"MMMM"` | 35.200 | 57.469 | **−38.7 %** |
///
/// The stub is **width-blind by construction** (it counts characters) and
/// weight-blind besides. Segmented text advances the pen by it between tspans,
/// and text-on-path advances by it between GLYPHS, where the error compounds —
/// 20.590 units of drift by the tenth glyph of `"Hello Path"`, 11 % of the
/// path, placing every glyph at a wrong point AND a wrong tangent angle.
///
/// ⛔ IT RETURNS `Option`, AND THAT IS THE "FAIL CLOSED" HALF OF THE ROW.
/// [`make_measurer`] answers 0.55-per-char for a family that does not exist —
/// a confident wrong number. A caller that POSITIONS by it would lay text out
/// against metrics belonging to no font at all. `None` lets the caller refuse
/// the element instead, which is what every other seam in this lane does with
/// a capability it cannot honour.
///
/// ⚠️ IT IS NOT A REPLACEMENT FOR [`make_measurer`]. That function keeps its
/// signature and its callers (the web walk, `Element::bounds`, the text
/// pipeline), where a total function over an approximate answer is the right
/// shape. This one is for the callers that must be RIGHT or refuse.
///
/// While a page is printed ([`on_a_page`]) there is always one, as a page is never
/// refused for a text.
pub fn try_make_measurer(font: &str, font_size: f64) -> Option<Box<dyn Fn(&str) -> f64 + 'static>> {
    #[cfg(all(feature = "d2d", windows))]
    if let Some(advance) = crate::painter::direct2d::text::try_advance_of(font, font_size) {
        return Some(Box::new(advance));
    }
    PAGE.get().map(|measurer| measurer(font, font_size))
}

/// Makes the measurer of a run's font, `<style> <weight> <family>`, at a size.
pub type PageMeasurer = fn(&str, f64) -> Box<dyn Fn(&str) -> f64>;

thread_local!(static PAGE: std::cell::Cell<Option<PageMeasurer>> = const { std::cell::Cell::new(None) });

/// Run `draw` with a measurer for every face: the platform's own, or where it has
/// none `measurer`.
pub fn on_a_page<R>(measurer: PageMeasurer, draw: impl FnOnce() -> R) -> R {
    struct Back(Option<PageMeasurer>);
    impl Drop for Back {
        fn drop(&mut self) { PAGE.set(self.0); }
    }
    let _back = Back(PAGE.replace(Some(measurer)));
    draw()
}

/// The page's measurer: in the browser the canvas's, so that lines end where they
/// do on the screen; elsewhere the widths of the face the page prints in.
pub fn page_measurer(font: &str, font_size: f64) -> Box<dyn Fn(&str) -> f64> {
    #[cfg(all(target_arch = "wasm32", feature = "web"))]
    if web_sys::window().is_some() {
        let [style, weight, family] = crate::geometry::pdf_faces::parts(font);
        return make_measurer(&font_string(style, weight, font_size, family), font_size);
    }
    let face = crate::geometry::pdf_faces::nearest(font);
    Box::new(move |s| face.width(s, font_size))
}

/// The measurer a face of a text is laid out by: the platform's own, or the
/// canvas's.
pub fn face_measurer(f: &crate::algorithms::text_runs::RunFace) -> Box<dyn Fn(&str) -> f64> {
    try_make_measurer(&format!("{} {} {}", f.style, f.weight, f.family), f.size)
        .unwrap_or_else(|| make_measurer(&font_string(f.style, f.weight, f.size, f.family), f.size))
}

#[cfg(test)]
pub type TextOutliner = fn(&str, f64, &str, f64, f64, f64) -> Option<Vec<crate::geometry::element::PathCommand>>;

#[cfg(test)]
thread_local!(static TEST_OUTLINER: std::cell::Cell<Option<TextOutliner>> = const { std::cell::Cell::new(None) });

/// Install a synthetic text-run outliner for host tests of the painter lowering.
#[cfg(test)]
pub fn with_test_outliner<R>(outliner: TextOutliner, draw: impl FnOnce() -> R) -> R {
    struct Back(Option<TextOutliner>);
    impl Drop for Back {
        fn drop(&mut self) { TEST_OUTLINER.set(self.0); }
    }
    let _back = Back(TEST_OUTLINER.replace(Some(outliner)));
    draw()
}

/// Whether this platform can outline a text run into vector paths (DirectWrite
/// on Windows, or an installed test outliner on host).
pub fn can_outline_text() -> bool {
    #[cfg(all(feature = "d2d", windows))]
    {
        true
    }
    #[cfg(not(all(feature = "d2d", windows)))]
    {
        #[cfg(test)]
        if TEST_OUTLINER.get().is_some() {
            return true;
        }
        false
    }
}

/// Whether the letters of a text can be stroked: by their outlines, or on a page, which
/// strokes the letters themselves (row 678).
pub fn can_stroke_text() -> bool {
    can_outline_text() || PAGE.get().is_some()
}

/// Extract vector path commands for a text run at its baseline origin `(x, y)`,
/// used by the painter lowering for stroked text (row 578).
pub fn try_text_run_outline(
    font: &str,
    size: f64,
    text: &str,
    letter_spacing: f64,
    x: f64,
    y: f64,
) -> Option<Vec<crate::geometry::element::PathCommand>> {
    #[cfg(test)]
    if let Some(f) = TEST_OUTLINER.get() {
        return f(font, size, text, letter_spacing, x, y);
    }
    #[cfg(all(feature = "d2d", windows))]
    {
        return crate::painter::direct2d::text::glyph_run_outline(
            font, size, text, letter_spacing, x, y,
        );
    }
    #[cfg(not(all(feature = "d2d", windows)))]
    {
        let _ = (font, size, text, letter_spacing, x, y);
        None
    }
}

/// A face of wider capitals that sets every two letters of the alphabet closer, for a
/// test to lend ([`on_a_page`]): a host has none of its own.
#[cfg(test)]
pub fn kerning_measurer(_font: &str, size: f64) -> Box<dyn Fn(&str) -> f64> {
    Box::new(move |s| {
        let letters: Vec<bool> = s.chars().map(char::is_alphabetic).collect();
        (letters.len() as f64 * 0.55 + s.chars().filter(|c| c.is_uppercase()).count() as f64 * 0.1) * size - letters.windows(2).filter(|w| w[0] && w[1]).count() as f64 * 0.05 * size
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_string_concatenates_components() {
        assert_eq!(
            font_string("italic", "bold", 16.0, "sans-serif"),
            "italic bold 16px sans-serif"
        );
    }

    /// A canvas passes over a font it cannot read and goes on with the one before, so a
    /// name that CSS does not read bare is quoted: `Bodoni 72` drew at the size and in
    /// the face of whatever came before it.
    #[test]
    fn a_family_is_written_so_that_css_reads_it() {
        for (family, want) in [
            ("Bodoni 72", "\"Bodoni 72\""), ("Zapf Dingbats, sans-serif", "Zapf Dingbats, sans-serif"), ("'Open Sans',Arial", "'Open Sans',Arial"),
            ("Arial, 3270 Nerd", "Arial, \"3270 Nerd\""), ("游ゴシック", "游ゴシック"), ("-apple-system", "-apple-system"), ("B&H \"Lucida\"", "\"B&H Lucida\""),
            ("-9", "\"-9\""), ("", "sans-serif"),
        ] { assert_eq!(font_string("normal", "bold", 20.0, family), format!("normal bold 20px {want}"), "{family}"); }
    }

    #[test]
    fn fallback_returns_positive_widths() {
        let m = fallback_width(16.0);
        assert!(m("a") > 0.0);
        assert!(m("ab") > m("a"));
        assert_eq!(m(""), 0.0);
    }

    /// A page has a measurer for every face, and gives back what was there, also when
    /// the drawing of it fails.
    #[test]
    fn a_page_lends_its_measurer_and_takes_it_back() {
        let of = |font: &str| try_make_measurer(font, 10.0).map(|m| m("ab"));
        let before = of("normal normal No Such Face");
        let there = on_a_page(page_measurer, || of("normal normal No Such Face"));
        assert!(there.is_some_and(|w| w > 0.0), "{there:?}");
        assert!(std::panic::catch_unwind(|| on_a_page(page_measurer, || panic!("in the middle"))).is_err());
        assert_eq!(of("normal normal No Such Face"), before);
    }

    #[test]
    fn make_measurer_in_test_env_uses_fallback() {
        // No DOM in cargo test → make_measurer falls back to stub.
        let m = make_measurer("16px sans", 16.0);
        assert!(m("hello") > 0.0);
    }
}
