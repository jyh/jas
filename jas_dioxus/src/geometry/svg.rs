//! SVG import and export.
//!
//! Internal coordinates are in points (pt). SVG coordinates are in pixels (px).
//! Conversion factor: 96/72 (CSS px per pt at 96 DPI).

mod color4;
mod foreign;
mod kept;
mod lines;

use std::collections::HashMap;
use std::rc::Rc;

use crate::document::document::Document;
use crate::geometry::element::*;
use crate::geometry::normalize::{normalize_document, normalize_stroke, dedupe_element_ids};

const PT_TO_PX: f64 = 96.0 / 72.0;
const PX_TO_PT: f64 = 72.0 / 96.0;

fn px(v: f64) -> f64 {
    v * PT_TO_PX
}

thread_local! {
    /// Points per USER UNIT for the import in progress. It is `PX_TO_PT`
    /// unless the root `<svg>` sizes a `viewBox` in real units (see
    /// [`root_user_unit_pt`]), and it is set only for the duration of
    /// [`try_svg_to_document`] by [`UserUnitScope`].
    static USER_UNIT_PT: std::cell::Cell<f64> = const { std::cell::Cell::new(PX_TO_PT) };
    /// Default `stroke-miterlimit` when an imported stroke omits the attribute
    /// (row 589): 4.0 per SVG 1.1 §11.4 / SVG 2 §13.5 for foreign files, 10.0
    /// for old files saved by this app before `stroke-miterlimit` was always
    /// emitted. Bound only for the duration of [`try_svg_to_document`] by
    /// [`DefaultMiterScope`].
    static DEFAULT_MITER_LIMIT: std::cell::Cell<f64> = const { std::cell::Cell::new(4.0) };
}

fn default_miter_limit() -> f64 {
    DEFAULT_MITER_LIMIT.with(|c| c.get())
}

struct DefaultMiterScope(f64);

impl DefaultMiterScope {
    fn enter(limit: f64) -> Self {
        DefaultMiterScope(DEFAULT_MITER_LIMIT.with(|c| c.replace(limit)))
    }
}

impl Drop for DefaultMiterScope {
    fn drop(&mut self) {
        DEFAULT_MITER_LIMIT.with(|c| c.set(self.0));
    }
}

/// Whether `root` was written by an older version of this app, where an
/// omitted `stroke-miterlimit` meant 10 rather than SVG's 4 (row 589).
/// Inspects the parsed XML DOM (tags and attributes), never raw substring
/// search, so comments and text nodes cannot trigger a false match:
///   1. Declares or uses `urn:jas:1` (`xmlns:jas`, `jas:*`, `urn:jas:1:*`)
///      or any `data-jas-*` attribute; OR
///   2. Uses Inkscape layer markup (`xmlns:inkscape` + `<g inkscape:groupmode="layer">`)
///      with NONE of Inkscape's own generator attributes (`inkscape:version`,
///      `sodipodi:docname`).
fn is_old_jas_svg(root: &XmlNode) -> bool {
    let mut has_jas = false;
    let mut has_ink_ns = false;
    let mut has_ink_layer = false;
    let mut has_ink_meta = false;

    let mut stack: Vec<&XmlNode> = vec![root];
    while let Some(node) = stack.pop() {
        if node.tag.starts_with("jas:") {
            has_jas = true;
        }
        let is_g = strip_ns(&node.tag) == "g";
        for (k, v) in &node.attrs {
            if (k.starts_with("xmlns:") && v == JAS_NS)
                || k.starts_with("jas:")
                || k.starts_with("urn:jas:1:")
                || k.starts_with("data-jas-")
            {
                has_jas = true;
            }
            if k.starts_with("xmlns:") && v == INKSCAPE_NS {
                has_ink_ns = true;
            }
            if k == "inkscape:version" || k == "sodipodi:docname" {
                has_ink_meta = true;
            }
            if is_g && k == "inkscape:groupmode" && v == "layer" {
                has_ink_layer = true;
            }
        }
        for child in &node.children {
            stack.push(child);
        }
    }
    has_jas || (has_ink_ns && has_ink_layer && !has_ink_meta)
}

/// A user-unit length from the file, in pt. Every length the importer reads
/// goes through here, so the root's unit reaches all of them at once.
fn pt(v: f64) -> f64 {
    v * USER_UNIT_PT.with(|c| c.get())
}

/// Sets the import's user unit and restores the previous one on drop, so a
/// nested or panicking import cannot leak its scale into the next one.
struct UserUnitScope(f64);

impl UserUnitScope {
    fn enter(pt_per_unit: f64) -> Self {
        UserUnitScope(USER_UNIT_PT.with(|c| c.replace(pt_per_unit)))
    }
}

impl Drop for UserUnitScope {
    fn drop(&mut self) {
        USER_UNIT_PT.with(|c| c.set(self.0));
    }
}

/// An absolute SVG length (`2in`, `25.4mm`, `72pt`, `96px`, `96`) in CSS px.
/// `None` for relative units (`%`, `em`, `ex`) and anything unparseable:
/// those say nothing about paper size.
fn absolute_length_px(s: &str) -> Option<f64> {
    foreign::length(s, f64::NAN, f64::NAN, f64::NAN).filter(|v| v.is_finite())
}

/// The four numbers of a `viewBox`, or `None` when it cannot be read. Between
/// two numbers stands white space with at most one comma in it, or nothing
/// where the next number can only be the next number (`0-5`). Any other thing
/// in it, a fifth number too, makes the whole box unreadable, and so does a
/// size below zero: a browser draws as if there were no box. A browser draws
/// nothing at all in a box of size zero; an editor opens what is in it.
pub(super) fn parse_view_box(v: &str) -> Option<[f64; 4]> {
    let mut left = foreign::Numbers::new(trim_svg_ws(v));
    let mut nums = [0.0f64; 4];
    for (i, n) in nums.iter_mut().enumerate() {
        if i > 0 { left.one_comma(); }
        *n = left.next_here()?;
    }
    (left.is_done() && nums[2] > 0.0 && nums[3] > 0.0).then_some(nums)
}

/// Computed root `<svg>` font-size in CSS px (default 16 px, matching Chrome).
fn root_font_px(root: &XmlNode) -> f64 {
    let Some(raw) = root.attrs.get("font-size") else {
        return 16.0;
    };
    let (init_vw, init_vh) = foreign::root_viewport_size(&root.attrs, 16.0);
    foreign::font_size_vp(raw, 16.0, 16.0, init_vw, init_vh)
        .filter(|v| v.is_finite())
        .unwrap_or(16.0)
}

/// Concrete root `<svg>` width/height length in CSS px (absolute, font-relative,
/// or `calc()` thereof; rejects `%`, viewport-relative units, and negative values).
fn root_length_px(s: &str, root_font: f64) -> Option<f64> {
    foreign::length(s, f64::NAN, root_font, root_font).filter(|v| v.is_finite() && *v >= 0.0)
}

/// Points per user unit, from the root `<svg>`'s `width`/`height` over its
/// `viewBox` (SVG 1.1 §7.7). With no `viewBox`, user units are px whatever
/// the root size says. With both axes sized, the default
/// `preserveAspectRatio` (`xMidYMid meet`) fits the viewBox INSIDE the
/// viewport, so the smaller axis scale wins.
///
/// Only the SCALE is taken. The viewBox origin is a window onto user space,
/// not a shift of it: coordinates keep their values, which is also what
/// jas's own writer relies on (it emits a viewBox whose origin is the
/// drawing's bounds and whose size equals the unitless root size, k = 1 px).
fn root_user_unit_pt(root: &XmlNode) -> f64 {
    let Some(vb) = root.attrs.get("viewBox").and_then(|v| parse_view_box(v)) else {
        return PX_TO_PT;
    };
    let root_font = root_font_px(root);
    let sx = root.attrs.get("width").and_then(|w| root_length_px(w, root_font)).map(|w| w / vb[2]);
    let sy = root.attrs.get("height").and_then(|h| root_length_px(h, root_font)).map(|h| h / vb[3]);
    let px_per_unit = match (sx, sy) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) | (None, Some(a)) => a,
        (None, None) => 1.0,
    };
    if px_per_unit.is_finite() && px_per_unit > 0.0 { px_per_unit * PX_TO_PT } else { PX_TO_PT }
}

/// The workspace-private stroke PROFILE attributes: the brush slug, its
/// per-instance overrides, and the variable-width points.
///
/// SVG is this app's SAVE format (`menu_bar`'s `"save"` arm writes
/// `document_to_svg`), so an attribute the writer omits is artwork the artist
/// loses on save. The reader already accepted `jas:stroke-brush` and the writer
/// never wrote it — an asymmetry that made the round trip lossy in one
/// direction only. Width points were carried by neither side.
///
/// `jas:width-points` is a space-separated list of `t,left,right` triples,
/// each number through the same `fmt` as every other coordinate (so it
/// inherits the four-decimal floor rather than inventing a second precision
/// rule — see BOARD-the-four-decimal-floor). Emitted ONLY when non-default, so
/// existing files stay byte-identical.
fn width_points_value(pts: &[crate::geometry::element::StrokeWidthPoint]) -> String {
    pts.iter()
        .map(|p| format!("{},{},{}", fmt(p.t), fmt(p.width_left), fmt(p.width_right)))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_width_points(s: &str) -> Vec<crate::geometry::element::StrokeWidthPoint> {
    use crate::geometry::element::StrokeWidthPoint;
    s.split([' ', '\t', '\n', '\x0C', '\r'])
        .filter(|t| !t.is_empty())
        .filter_map(|triple| {
            let mut it = triple.split(',');
            let t = parse_svg_number_strict(it.next()?)?;
            let width_left = parse_svg_number_strict(it.next()?)?;
            let width_right = parse_svg_number_strict(it.next()?)?;
            // A trailing field means a newer writer; refuse the row rather
            // than silently reading three of four.
            if it.next().is_some() {
                return None;
            }
            Some(StrokeWidthPoint { t, width_left, width_right })
        })
        .collect()
}

fn stroke_profile_attrs(
    width_points: &[crate::geometry::element::StrokeWidthPoint],
    stroke_brush: &Option<String>,
    stroke_brush_overrides: &Option<String>,
) -> String {
    let mut s = String::new();
    if !width_points.is_empty() {
        s += &format!(" jas:width-points=\"{}\"", width_points_value(width_points));
    }
    if let Some(b) = stroke_brush.as_deref().filter(|b| !b.is_empty()) {
        s += &format!(" jas:stroke-brush=\"{}\"", escape_xml(b));
    }
    if let Some(o) = stroke_brush_overrides.as_deref().filter(|o| !o.is_empty()) {
        s += &format!(" jas:stroke-brush-overrides=\"{}\"", escape_xml(o));
    }
    s
}

/// FLOATSPELL — the one spelling of a FULL-PRECISION f64 both ports must write.
///
/// RULED 2026-08-05 (council; the ruling's substance is inlined below): the
/// transform matrix carries full precision while positions and radii stay at
/// 4 dp. "Full precision" has no single spelling, and the two ports do not
/// agree on one — Rust's `Display` writes `1e-7` as `0.0000001` where Swift
/// writes `1e-07`, and Swift gives integral values a trailing `.0` that Rust
/// omits. **The 4 dp floor was accidentally shielding us from this**, because
/// `{:.4}` is fixed-notation in both languages; removing the floor without
/// fixing the spelling would make the two ports write DIFFERENT FILES for the
/// same document.
///
/// The rule: the shortest decimal that round-trips, in FIXED notation, never
/// exponent, no trailing `.0`. Rust's `Display` already satisfies it — this
/// function exists to NAME the contract and give the cross-language corpus
/// (`test_fixtures/algorithms/float_format.json`) something to bind to, so a
/// future formatting change reds instead of silently diverging from Swift.
/// Twin: `fmtFull` in JasSwift/Sources/Geometry/Svg.swift.
pub fn fmt_full(v: f64) -> String {
    format!("{}", v)
}

fn fmt(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0');
    let s = s.trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

/// THE MATRIX-ENTRY SPELLING RULE (JYH, R2, 2026-07-31). Print `v` so that
/// reading it back yields the SAME f64, bit for bit:
///
///   1. NO EXPONENT NOTATION, ever — positional digits at any magnitude.
///   2. EXACTLY ONE decimal point, always present.
///   3. Shortest digit string that round-trips, with trailing fraction
///      zeros stripped down to — but not past — ONE digit (`1` → `1.0`).
///   4. `-0.0` keeps its sign: `-0.0`.
///
/// SPELLED IDENTICALLY IN JasSwift — `fmtMatrixEntry` in
/// `JasSwift/Sources/Geometry/Svg.swift`. The two comments cross-reference
/// each other; neither may move without the other. The literal bytes are
/// pinned by `matrix_entry_spelling_matches_the_shared_vector_table`, whose
/// comment also names the ONE BAND where the two ports are not yet known to
/// agree: JasSwift reaches rule 3 by searching for the fewest DECIMAL
/// PLACES that round-trip, which is the same function as fewest
/// SIGNIFICANT DIGITS only below |v| ≈ 1e11 — far above any real multiplier,
/// but not proven, and so not claimed.
///
/// # Why matrix entries and not positions
///
/// `a`/`b`/`c`/`d` are MULTIPLIERS. 1e-4 of a multiplier is not 1e-4 of
/// anything — it is 1e-4 × whatever it multiplies, so 0.15pt on a 5000pt
/// element. Rotate 30°: `a = cos30 = 0.8660254037844387` printed at 4dp is
/// `0.866`, and the reopened matrix has `a² + b² = 0.999956` — NO LONGER
/// ORTHONORMAL, a 2.2e-5 shrink with a shear baked in. It COMPOUNDS,
/// because every later transform composes onto the drifted one
/// (`op_apply.rs`, `matrix.multiply(&current)`): rotate a logo, save,
/// reopen, rotate back, and it does not land on its guides.
///
/// A POSITION at 4dp is 0.0001pt, far below what any artist or renderer
/// resolves. Same quantizer, two entirely different meanings — which is
/// why `x`, `y`, `cx`, `rx`, path coordinates and the matrix's OWN
/// TRANSLATION `e`/`f` all still go through [`fmt`]. `e`/`f` are positions
/// that happen to live in a matrix; they are also the only two entries that
/// cross the pt↔px conversion, which is not exactly invertible (`fl(4/3)`
/// then ×0.75 loses an ulp for ~18% of values), so full precision would buy
/// them long noisy digit strings and still not bit-exact reloading. At 4dp
/// they SETTLE on the first save and never move again —
/// `a_reopened_matrix_is_bit_identical_on_every_later_save_and_reopen`.
///
/// # Why this exact spelling, and not something simpler
///
/// Three cheaper spellings were measured and rejected:
///
/// * A LONG FIXED PRECISION (`{:.17}`) breaks BOTH ports' readers —
///   serde_json and JSONSerialization each mis-round 19-significant-digit
///   literals by one ulp. Precision is not the same thing as fidelity.
/// * A BARE `format!("{}")` diverges from Swift in BYTES while agreeing in
///   VALUE, which is the worst of both: "shortest round-trip" is spelled
///   three ways. Rust's `Display` never uses exponent notation and never
///   appends `.0`; Swift's `.description` and Python's `repr` do both,
///   outside roughly [1e-4, 1e16). `1e-5` is `0.00001` in Rust and `1e-05`
///   in Swift. Rules 1 and 2 exist to pin the intersection: rule 1 is what
///   Rust already does and Swift must be told to do, rule 2 is what Swift
///   already does and Rust must be told to do.
/// * A NAIVE `{}` also regresses `-0.0` to `-0`; rule 2 restores the sign
///   AND the point in one move.
///
/// THE SURFACE IS DELIBERATELY NARROW — matrix multipliers only, the two
/// `matrix(...)` writers below and nothing else. That narrowness is the
/// whole reason this is safe. Applying it corpus-wide would make
/// byte-level float formatting a cross-language contract in the very layer
/// that exists to detect contract breaks. DO NOT WIDEN IT.
///
/// Non-finite entries are excluded and keep their pre-existing behaviour
/// ([`fmt`], which yields `NaN`/`inf`): SVG's number grammar cannot express
/// them at any precision, and inventing a shared spelling for them would
/// add a cross-port contract without adding a representable value. (This
/// said `parse_transform` DROPS such a matrix on reload. It never did: f64's
/// `FromStr` reads `NaN` and `inf`, so the matrix reloads with its
/// non-finite entry, in the old parser and the list parser alike; Swift's
/// `Double(_:)` reads them too. Measured 2026-09-26; not pinned by an arm,
/// for the contract reason above.) A subnormal
/// entry expands to ~330 positional characters; that is a bounded cost on a
/// matrix already too singular to invert.
fn fmt_matrix_entry(v: f64) -> String {
    if !v.is_finite() {
        return fmt(v);
    }
    // Rust's `Display` for f64 is already rules 1 and 3: positional at
    // every magnitude, and the shortest digit string that round-trips
    // (so never a trailing fraction zero). Rule 2 is the one addition.
    let mut s = format!("{}", v);
    if !s.contains('.') {
        s.push_str(".0");
    }
    s
}

/// The `matrix(a,b,c,d,e,f)` value shared by the two writers that emit one —
/// the standard `transform` attribute and the Symbols P4 private
/// `data-jas-instance-transform`. ONE function, so the multipliers cannot
/// gain precision at one site and silently keep 4dp at the other; see
/// [`fmt_matrix_entry`] for why the six entries split two ways.
fn matrix_value(t: &Transform) -> String {
    format!(
        "matrix({},{},{},{},{},{})",
        fmt_matrix_entry(t.a), fmt_matrix_entry(t.b),
        fmt_matrix_entry(t.c), fmt_matrix_entry(t.d),
        fmt(px(t.e)), fmt(px(t.f))
    )
}

fn color_str(c: &Color) -> String {
    let (rv, gv, bv, a) = c.to_rgba();
    let r = (rv * 255.0).round() as u8;
    let g = (gv * 255.0).round() as u8;
    let b = (bv * 255.0).round() as u8;
    if a < 1.0 {
        let fa = fmt(a);
        if fa != "1" {
            return format!("rgba({},{},{},{})", r, g, b, fa);
        }
    }
    format!("rgb({},{},{})", r, g, b)
}

fn has_fill_opacity(fill: &Option<Fill>) -> bool {
    matches!(fill, Some(f) if f.opacity < 1.0 && fmt(f.opacity) != "1")
}

fn fill_attrs(fill: &Option<Fill>) -> String {
    match fill {
        None => " fill=\"none\"".to_string(),
        Some(f) => {
            let mut s = format!(" fill=\"{}\"", color_str(&f.color));
            if f.opacity < 1.0 {
                let fo = fmt(f.opacity);
                if fo != "1" {
                    s.push_str(&format!(" fill-opacity=\"{}\"", fo));
                }
            }
            s
        }
    }
}

fn stroke_attrs(stroke: &Option<Stroke>) -> String {
    match stroke {
        None => " stroke=\"none\"".to_string(),
        Some(s) => {
            let mut parts = vec![format!(" stroke=\"{}\"", color_str(&s.color))];
            parts.push(format!(" stroke-width=\"{}\"", fmt(px(s.width))));
            match s.linecap {
                LineCap::Round => parts.push(" stroke-linecap=\"round\"".to_string()),
                LineCap::Square => parts.push(" stroke-linecap=\"square\"".to_string()),
                _ => {}
            }
            match s.linejoin {
                LineJoin::Round => parts.push(" stroke-linejoin=\"round\"".to_string()),
                LineJoin::Bevel => parts.push(" stroke-linejoin=\"bevel\"".to_string()),
                _ => {}
            }
            if s.opacity < 1.0 {
                let so = fmt(s.opacity);
                if so != "1" {
                    parts.push(format!(" stroke-opacity=\"{}\"", so));
                }
            }
            // STANDARD SVG presentation attributes. Dash lengths ride the same
            // pt→px conversion as `stroke-width`; `stroke-miterlimit` is a
            // ratio and is unitless. SVG defaults an omitted
            // `stroke-miterlimit` to 4 while this app defaults strokes to 10,
            // so `stroke-miterlimit` is always emitted explicitly (row 589):
            // Chrome and other viewers then keep our sharp corners (10), and a
            // 4 imported from another program round-trips as 4 rather than
            // hitting the old-jas default (10).
            if s.dash_len > 0 {
                let vals: Vec<String> = s.dash_array().iter()
                    .map(|v| fmt(px(*v)))
                    .collect();
                parts.push(format!(" stroke-dasharray=\"{}\"", vals.join(",")));
            }
            if s.dash_offset != 0.0 && s.dash_offset.is_finite() {
                let doff = fmt(px(s.dash_offset));
                if doff != "0" && doff != "-0" {
                    parts.push(format!(" stroke-dashoffset=\"{}\"", doff));
                }
            }
            parts.push(format!(" stroke-miterlimit=\"{}\"", fmt(s.miter_limit)));
            // Custom workspace-private attribute — see DASH_ALIGN.md
            // §Persistence. Identity-omitted when false; round-trips
            // through jas-authored files; ignored on import from
            // non-jas SVG.
            if s.dash_align_anchors {
                parts.push(" data-jas-dash-align-anchors=\"true\"".to_string());
            }
            // Arrowheads — workspace-private, in the `jas:` namespace declared on
            // the root <svg> (see JAS_NS). Each attr is identity-omitted at its
            // default so a plain stroke stays byte-clean; parsed back by
            // parse_stroke, ignored on import from non-jas SVG.
            if s.start_arrow != Arrowhead::None {
                parts.push(format!(" jas:start-arrow=\"{}\"", s.start_arrow.as_str()));
            }
            if s.end_arrow != Arrowhead::None {
                parts.push(format!(" jas:end-arrow=\"{}\"", s.end_arrow.as_str()));
            }
            if s.start_arrow_scale != 100.0 {
                parts.push(format!(" jas:start-arrow-scale=\"{}\"", fmt(s.start_arrow_scale)));
            }
            if s.end_arrow_scale != 100.0 {
                parts.push(format!(" jas:end-arrow-scale=\"{}\"", fmt(s.end_arrow_scale)));
            }
            if s.arrow_align == ArrowAlign::CenterAtEnd {
                parts.push(" jas:arrow-align=\"center_at_end\"".to_string());
            }
            // SVG draws every stroke on the middle of its path and has no
            // word for a stroke inside or outside it.
            match s.align {
                StrokeAlign::Center => {}
                StrokeAlign::Inside => parts.push(" jas:stroke-align=\"inside\"".to_string()),
                StrokeAlign::Outside => parts.push(" jas:stroke-align=\"outside\"".to_string()),
            }
            parts.join("")
        }
    }
}

fn transform_attr(t: &Option<Transform>) -> String {
    match t {
        None => String::new(),
        Some(t) => format!(" transform=\"{}\"", matrix_value(t)),
    }
}

fn opacity_attr(opacity: f64) -> String {
    if opacity >= 1.0 {
        return String::new();
    }
    let op = fmt(opacity);
    if op == "1" {
        String::new()
    } else {
        format!(" opacity=\"{}\"", op)
    }
}

/// Inkscape-compatible label attribute for the user-visible element
/// name. We use inkscape:label rather than a <title> child because
/// our writers emit self-closing tags for shapes; switching every
/// writer to open/close just to host a child would be intrusive.
/// Reader accepts both inkscape:label and a <title> child for
/// interop with tools that round-trip through one or the other.
fn name_attr(name: &Option<String>) -> String {
    match name {
        None => String::new(),
        Some(n) if n.is_empty() => String::new(),
        Some(n) => format!(" inkscape:label=\"{}\"", escape_xml(n)),
    }
}

/// The `jas:tool-origin` attribute identifying the tool that produced this
/// element (BLOB_BRUSH_TOOL.md §Fill and stroke). `parse_common` has always
/// READ this attribute for every element; until CODECSAT nothing wrote it, so
/// Rust dropped it at the SVG boundary while JasSwift's `<path>` writer
/// carried it. Written for `<path>` only, which is where Blob Brush commits
/// and where JasSwift both writes and reads it — widening the attribute to
/// every element kind would put Rust ahead of the other port's reader and is a
/// design question, not a repair.
fn tool_origin_attr(origin: &Option<String>) -> String {
    match origin {
        None => String::new(),
        Some(s) if s.is_empty() => String::new(),
        Some(s) => format!(" jas:tool-origin=\"{}\"", escape_xml(s)),
    }
}

/// The standard SVG `id` attribute for an element's stable identity, followed
/// by the workspace-private `jas:locked` flag.
///
/// `id` is emitted ONLY when set (Some/non-empty) and `jas:locked` ONLY when
/// true, so an id-less unlocked element serializes byte-identically to before —
/// keeping the SVG fixtures and the cross-language test_json comparison green.
/// Measured when `jas:locked` was added (LOCKSVG, 2026-07-28): 0 of the
/// elements across the 60 SVG fixtures carry `locked = true`, so the
/// conditional attribute moved ZERO goldens. Same convention as
/// `fill-rule="evenodd"`, `data-jas-dash-align-anchors` and the five arrowhead
/// attributes.
///
/// WHY THE TWO FIELDS SHARE ONE HELPER, and it is not tidiness. `element_svg`
/// hand-inlines its attribute lists in sixteen arms, so an attribute added
/// per-arm is added SIXTEEN TIMES and a missed arm is a silent drop that no
/// compiler can see — the omission class `common_attrs` was created to
/// close for opacity/transform/id, and the one JasSwift keeps re-learning
/// (`project_swift_copy_site_omission_class`). `id_attr` was already called by
/// EVERY arm, so widening its signature makes the COMPILER enumerate the
/// sixteen sites instead of a human. Mirrors JasSwift's `idLockAttrs`.
///
/// `urn:jas:1` is the namespace, not `sodipodi:insensitive` or `data-locked`:
/// it is where the sibling CommonProps field `tool_origin` already lives
/// (`jas:tool-origin`, written below and read by `parse_common`), and JasSwift
/// declares `xmlns:jas` by matching the ` jas:` PREFIX in its emitted body, so
/// a new `jas:`-namespaced attribute is covered by that guard automatically.
/// An attribute in any other prefix would need its own declaration trigger, and
/// forgetting one makes Foundation reject the WHOLE document.
/// The Opacity panel's two page-level blending flags, as workspace-private
/// attributes on a `<g>`. Written ONLY when true, so an ordinary group or
/// layer serializes byte-identically to before and no shipped golden moved
/// (measured: 0 of the containers across the SVG fixtures carry either flag).
///
/// WHY A `jas:` EXTENSION AND NOT A STANDARD ATTRIBUTE. There is no standard
/// one. CSS `isolation: isolate` is the nearest thing to isolated blending,
/// but it is a RENDERING property a jas file would then be promising to
/// honour, and neither port's renderer implements either flag yet
/// (transcripts/OPACITY.md marks both `pending_renderer`); knockout groups are
/// a PDF transparency-group concept with no SVG analogue at all. So this is
/// exactly the shape `jas:locked` landed in one day earlier -- a
/// workspace-private boolean in the `urn:jas:1` namespace, alongside the
/// sibling `jas:tool-origin`. Emitting a standard property we do not honour
/// would be the guess the Preservation Law forbids; dropping the value
/// silently was the defect. Mirrors JasSwift's `containerBlendAttrs`.
fn container_blend_attrs(isolated_blending: bool, knockout_group: bool) -> String {
    let mut s = String::new();
    if isolated_blending {
        s.push_str(" jas:isolated-blending=\"true\"");
    }
    if knockout_group {
        s.push_str(" jas:knockout-group=\"true\"");
    }
    s
}

/// A layer's own colour (STATUS-jas row 53(b)) as `jas:layer-color`, only
/// when it has one. Other SVG editors ignore the attribute, so the colour
/// survives a jas round trip and not a foreign save. Mirrors the reference
/// `_layer_color_attr` and JasSwift's `layerColorAttr`.
fn layer_color_attr(color: &Option<String>) -> String {
    match color {
        Some(c) => format!(" jas:layer-color=\"{}\"", escape_xml(c)),
        None => String::new(),
    }
}

fn id_lock_attrs(id: &Option<String>, locked: bool) -> String {
    let id_part = match id {
        None => String::new(),
        Some(s) if s.is_empty() => String::new(),
        Some(s) => format!(" id=\"{}\"", escape_xml(s)),
    };
    if locked {
        format!("{} jas:locked=\"true\"", id_part)
    } else {
        id_part
    }
}

/// The opacity+transform+id attribute tail shared by the text family
/// (Text/TextPath) and live elements. These writers hand-inline their many
/// type-specific attributes, and historically forgot the common ones — Text
/// dropped both `id` and `transform`, TextPath dropped `id`. Funnelling the
/// common tail through one helper (mirroring `test_json`'s `common_fields`)
/// means no future edit to these arms can silently drop one again. Each
/// sub-helper emits nothing for an unset value, so id-/transform-less elements
/// stay byte-identical to the pre-helper output and the fixtures remain green.
///
/// The name is in it: ANY ELEMENT CARRIES A NAME. The text family and the live
/// arms each wrote this tail without one, in both active ports alike, so a
/// named text or compound came back from a save unnamed. `name_attr` emits
/// nothing for `None`.
fn common_attrs(c: &CommonProps) -> String {
    format!(
        "{}{}{}{}",
        opacity_attr(c.opacity),
        transform_attr(&c.transform),
        id_lock_attrs(&c.id, c.locked),
        name_attr(&c.name),
    )
}

fn path_data(commands: &[PathCommand]) -> String {
    let mut parts = Vec::new();
    for cmd in commands {
        match cmd {
            PathCommand::MoveTo { x, y } => {
                parts.push(format!("M{},{}", fmt(px(*x)), fmt(px(*y))));
            }
            PathCommand::LineTo { x, y } => {
                parts.push(format!("L{},{}", fmt(px(*x)), fmt(px(*y))));
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                parts.push(format!(
                    "C{},{} {},{} {},{}",
                    fmt(px(*x1)), fmt(px(*y1)),
                    fmt(px(*x2)), fmt(px(*y2)),
                    fmt(px(*x)), fmt(px(*y))
                ));
            }
            PathCommand::SmoothCurveTo { x2, y2, x, y } => {
                parts.push(format!(
                    "S{},{} {},{}",
                    fmt(px(*x2)), fmt(px(*y2)),
                    fmt(px(*x)), fmt(px(*y))
                ));
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                parts.push(format!(
                    "Q{},{} {},{}",
                    fmt(px(*x1)), fmt(px(*y1)),
                    fmt(px(*x)), fmt(px(*y))
                ));
            }
            PathCommand::SmoothQuadTo { x, y } => {
                parts.push(format!("T{},{}", fmt(px(*x)), fmt(px(*y))));
            }
            PathCommand::ArcTo { rx, ry, x_rotation, large_arc, sweep, x, y } => {
                let la = if *large_arc { 1 } else { 0 };
                let sw = if *sweep { 1 } else { 0 };
                parts.push(format!(
                    "A{},{} {} {},{} {},{}",
                    fmt(px(*rx)), fmt(px(*ry)),
                    fmt(*x_rotation), la, sw,
                    fmt(px(*x)), fmt(px(*y))
                ));
            }
            PathCommand::ClosePath => {
                parts.push("Z".to_string());
            }
        }
    }
    parts.join(" ")
}

/// The `#id` of a saved link, such that [`link_fragment_id`] (and a browser)
/// reads the id back: a `%` before two hex digits would be decoded, and a space
/// at the end would be trimmed. Every other id is written as it is.
fn link_to(target: &str) -> String {
    let mut link = String::with_capacity(target.len() + 1);
    for (i, c) in target.char_indices() {
        link.push(c);
        let next = target.as_bytes().get(i + 1..i + 3);
        if c == '%' && next.is_some_and(|two| two.iter().all(u8::is_ascii_hexdigit)) {
            link.push_str("25");
        }
    }
    // XML reads a tab or a line end in an id as a space.
    if link.ends_with([' ', '\t', '\n', '\r']) {
        link.pop();
        link.push_str("%20");
    }
    format!("#{}", escape_xml(&link))
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // A character no file can hold is left out: with it the saved
            // drawing would not open again.
            c if is_xml_char(c as u32) => out.push(c),
            _ => {}
        }
    }
    out
}

/// A standard `<linearGradient>` / `<radialGradient>` read from the file
/// (I1b-2): its geometry attributes as written, and its stops resolved.
#[derive(Clone)]
struct StdGradientDef {
    radial: bool,
    user_space: bool,
    attrs: HashMap<String, String>,
    stops: Vec<GradientStop>,
}

thread_local! {
    /// The standard gradients of the import in progress, by `id`. Set only for
    /// the duration of [`try_svg_to_document`] by [`StdGradientScope`], exactly
    /// as [`USER_UNIT_PT`] is, so one import cannot leak into the next.
    static STD_GRADIENTS: std::cell::RefCell<HashMap<String, StdGradientDef>> =
        std::cell::RefCell::new(HashMap::new());
}

struct StdGradientScope(HashMap<String, StdGradientDef>);

impl StdGradientScope {
    fn enter(root: &XmlNode) -> Self {
        let mut found = HashMap::new();
        collect_std_gradients(root, None, &mut found);
        resolve_std_gradient_hrefs(&mut found);
        StdGradientScope(STD_GRADIENTS.with(|c| c.replace(found)))
    }
}

impl Drop for StdGradientScope {
    fn drop(&mut self) {
        STD_GRADIENTS.with(|c| *c.borrow_mut() = std::mem::take(&mut self.0));
    }
}

/// The gradient attributes an `href` passes down (SVG 1.1 §13.2.2 and §13.2.3):
/// every one the referencing gradient does not set itself.
const STD_GRADIENT_INHERITED: &[&str] = &[
    "x1", "y1", "x2", "y2", "cx", "cy", "r", "fx", "fy",
    "gradientUnits", "gradientTransform", "spreadMethod",
];

/// I1b-3: resolve `href` / `xlink:href` between standard gradients, the shape
/// Inkscape writes for nearly every gradient (a stops-only gradient, and one
/// that hrefs it and carries the coordinates). A gradient with no stops of its
/// own takes the nearest referenced gradient's stops, and each inheritable
/// attribute it does not set comes from the nearest referenced gradient that
/// does. A radial may take a linear's stops. The walk follows the chain from
/// the ORIGINAL definitions, stops at a missing target, and refuses to revisit
/// a gradient, so a cycle ends rather than hangs; a gradient still without
/// stops paints nothing, as before.
fn resolve_std_gradient_hrefs(found: &mut HashMap<String, StdGradientDef>) {
    let href_of = |d: &StdGradientDef| -> Option<String> {
        svg_href_in(&d.attrs).and_then(link_fragment_id)
    };
    let mut resolved: Vec<(String, StdGradientDef)> = Vec::new();
    for (id, own) in found.iter() {
        let mut attrs = own.attrs.clone();
        let mut stops = own.stops.clone();
        let mut seen = std::collections::HashSet::from([id.clone()]);
        let mut next = href_of(own);
        while let Some(target) = next {
            if !seen.insert(target.clone()) {
                break; // a cycle
            }
            let Some(anc) = found.get(&target) else { break };
            for k in STD_GRADIENT_INHERITED {
                if !attrs.contains_key(*k) {
                    if let Some(v) = anc.attrs.get(*k) {
                        attrs.insert((*k).to_string(), v.clone());
                    }
                }
            }
            if stops.is_empty() {
                stops = anc.stops.clone();
            }
            next = href_of(anc);
        }
        let user_space = attrs.get("gradientUnits").map(String::as_str) == Some("userSpaceOnUse");
        resolved.push((id.clone(), StdGradientDef { radial: own.radial, user_space, attrs, stops }));
    }
    found.extend(resolved);
}

fn color_rgb_alpha(c: Color) -> (Color, f64) {
    let (r, g, b, a) = c.to_rgba();
    (Color::rgb(r, g, b), a.clamp(0.0, 1.0))
}

fn node_current_color(node: &XmlNode, inherited: Option<color4::CssColor>) -> Option<color4::CssColor> {
    let Some(raw) = node.attrs.get("color").map(|s| trim_svg_ws(s)) else {
        return inherited;
    };
    if raw.eq_ignore_ascii_case("initial") {
        return None;
    }
    if raw.eq_ignore_ascii_case("inherit")
        || raw.eq_ignore_ascii_case("unset")
        || raw.eq_ignore_ascii_case("revert")
        || raw.eq_ignore_ascii_case("currentcolor")
    {
        return inherited;
    }
    if raw.eq_ignore_ascii_case("transparent") {
        return Some(color4::parse_css_color4_raw("transparent", None).unwrap());
    }
    color4::parse_css_color4_raw(raw, Some(inherited.unwrap_or(color4::BLACK_CSS))).or(inherited)
}

#[derive(Clone)]
enum StopColorVal {
    Fixed(Color, f64),
    Expr(String),
}

fn node_stop_opacity(node: &XmlNode, parent_so: f64) -> f64 {
    let Some(raw) = node.attrs.get("stop-opacity") else {
        return 1.0;
    };
    let t = trim_svg_ws(raw);
    if t.eq_ignore_ascii_case("inherit") {
        return parent_so;
    }
    if t.eq_ignore_ascii_case("initial")
        || t.eq_ignore_ascii_case("unset")
        || t.eq_ignore_ascii_case("revert")
    {
        return 1.0;
    }
    parse_css_alpha(t).map(|v| v.clamp(0.0, 1.0)).unwrap_or(1.0)
}

/// The computed `stop-color`; `Expr` holds a color expression using `currentColor`, which goes down
/// to what inherits it unresolved so the stop's own `color` answers it.
fn node_stop_color(node: &XmlNode, parent_sc: &StopColorVal) -> StopColorVal {
    let Some(raw) = node.attrs.get("stop-color") else {
        return StopColorVal::Fixed(Color::BLACK, 1.0);
    };
    let s = trim_svg_ws(raw);
    if s.eq_ignore_ascii_case("inherit") {
        return parent_sc.clone();
    }
    if s.eq_ignore_ascii_case("initial")
        || s.eq_ignore_ascii_case("unset")
        || s.eq_ignore_ascii_case("revert")
    {
        return StopColorVal::Fixed(Color::BLACK, 1.0);
    }
    if s.eq_ignore_ascii_case("transparent") {
        return StopColorVal::Fixed(Color::BLACK, 0.0);
    }
    if color4::color_uses_current_color(s) && is_valid_color_value(s) {
        return StopColorVal::Expr(s.to_string());
    }
    let (c, a) = parse_color(s).map(color_rgb_alpha).unwrap_or((Color::BLACK, 1.0));
    StopColorVal::Fixed(c, a)
}

fn collect_std_gradients(
    root: &XmlNode,
    init_color: Option<color4::CssColor>,
    out: &mut HashMap<String, StdGradientDef>,
) {
    let black_stop = (Color::BLACK, 1.0);
    let mut stack: Vec<(&XmlNode, Option<color4::CssColor>, f64, StopColorVal)> =
        vec![(root, init_color, 1.0, StopColorVal::Fixed(Color::BLACK, 1.0))];
    while let Some((node, inherited_color, parent_so, parent_sc)) = stack.pop() {
        let here_color = node_current_color(node, inherited_color);
        let here_so = node_stop_opacity(node, parent_so);
        let here_sc = node_stop_color(node, &parent_sc);
        let tag = strip_ns(&node.tag);
        if tag == "linearGradient" || tag == "radialGradient" {
            if let Some(id) = node.attrs.get("id") {
                let mut prev_off = 0.0_f64;
                let stops = node.children.iter()
                    .filter(|c| strip_ns(&c.tag) == "stop")
                    .map(|c| {
                        let raw = c.attrs.get("offset").map(String::as_str).unwrap_or("0");
                        let offset = parse_svg_number_or_pct(raw).unwrap_or(0.0).clamp(0.0, 1.0).max(prev_off);
                        prev_off = offset;
                        let stop_cur = node_current_color(c, here_color);
                        let (color, color_alpha) = match node_stop_color(c, &here_sc) {
                            StopColorVal::Fixed(col, a) => (col, a),
                            StopColorVal::Expr(expr) => color4::parse_css_color4_with_current(
                                &expr,
                                true,
                                Some(stop_cur.unwrap_or(color4::BLACK_CSS)),
                            )
                            .map(color_rgb_alpha)
                            .unwrap_or(black_stop),
                        };
                        let opacity = node_stop_opacity(c, here_so) * color_alpha;
                        GradientStop { color, opacity: opacity * 100.0, location: offset * 100.0,
                                       midpoint_to_next: 50.0 }
                    })
                    .collect();
                out.insert(id.clone(), StdGradientDef {
                    radial: tag == "radialGradient",
                    user_space: node.attrs.get("gradientUnits").map(String::as_str) == Some("userSpaceOnUse"),
                    attrs: node.attrs.clone(),
                    stops,
                });
            }
        }
        for c in node.children.iter().rev() {
            stack.push((c, here_color, here_so, here_sc.clone()));
        }
    }
}

/// Parse a leading CSS `url(...)` token (case-insensitive, quoted or unquoted).
/// Returns `(url_head, url, fallback_rest)`, the address with its escapes read and the
/// spaces round it gone, or `None`. The end of the value closes what is still open, as in
/// CSS.
pub(super) fn split_paint_url(v: &str) -> Option<(&str, String, &str)> {
    let t = trim_svg_ws(v);
    let b = t.as_bytes();
    let n = b.len();
    if n < 5 || !b[..4].eq_ignore_ascii_case(b"url(") {
        return None;
    }
    let mut i = 4;
    while i < n && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0C) {
        i += 1;
    }
    let mut buf = String::new();
    if i < n && matches!(b[i], b'\'' | b'"') {
        let q = b[i];
        i += 1;
        while i < n {
            let byte = b[i];
            if byte == q {
                i += 1;
                break;
            }
            if byte == b'\\' {
                if i + 1 >= n {
                    i = n;
                } else if let Some((ch, next)) = css_decode_escape(t, i) {
                    buf.push(ch);
                    i = next;
                } else {
                    // A line end behind a backslash is not in the string.
                    i = skip_css_escape(t, i);
                }
            } else if matches!(byte, b'\n' | b'\r' | 0x0C) {
                return None;
            } else {
                let ch = t[i..].chars().next()?;
                buf.push(ch);
                i += ch.len_utf8();
            }
        }
    } else {
        while i < n && b[i] != b')' && !matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0C) {
            if matches!(b[i], b'\'' | b'"' | b'(') {
                return None;
            }
            if b[i] == b'\\' {
                let (ch, next) = css_decode_escape(t, i)?;
                buf.push(ch);
                i = next;
            } else {
                let ch = t[i..].chars().next()?;
                buf.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    while i < n && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0C) {
        i += 1;
    }
    if i < n && b[i] != b')' {
        return None;
    }
    let end = (i + 1).min(n);
    Some((&t[..end], trim_svg_ws(&buf).to_string(), trim_svg_ws(&t[end..])))
}

/// Decode a same-document SVG/CSS link URL (`#id`) to its target element id.
///
/// Mirrors WHATWG URL fragment parsing + Blink's `DecodeURLEscapeSequences`
/// (Row 768): ASCII tabs and newlines (`\t`, `\n`, `\r`) are stripped from the
/// URL, leading/trailing SVG whitespace is trimmed, one leading `#` is removed,
/// valid `%XX` hex escapes are percent-decoded on UTF-8 bytes (broken `%`
/// sequences stay literal), and the byte buffer is decoded as strict UTF-8 with
/// ISO-8859-1 fallback. Returns `None` when there is no leading `#` or the
/// fragment is empty.
pub(super) fn link_fragment_id(raw: &str) -> Option<String> {
    let cleaned: String = raw.chars().filter(|&c| c != '\t' && c != '\n' && c != '\r').collect();
    let s = trim_svg_ws(&cleaned);
    let frag = s.strip_prefix('#')?;
    if frag.is_empty() {
        return None;
    }
    let hex_val = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'A'..=b'F' => Some(b - b'A' + 10),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        }
    };
    let bs = frag.as_bytes();
    let mut out = Vec::with_capacity(bs.len());
    let mut i = 0;
    while i < bs.len() {
        if bs[i] == b'%' && i + 2 < bs.len() {
            if let (Some(h1), Some(h2)) = (hex_val(bs[i + 1]), hex_val(bs[i + 2])) {
                out.push((h1 << 4) | h2);
                i += 3;
                continue;
            }
        }
        out.push(bs[i]);
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(decoded) => Some(decoded),
        Err(e) => Some(e.into_bytes().into_iter().map(|b| b as char).collect()),
    }
}

/// The `id` in a paint value of the form `url(#id)` or `url(#id) <fallback>`.
fn paint_url_id(v: &str) -> Option<String> {
    let (_, raw_url, _) = split_paint_url(v)?;
    link_fragment_id(&raw_url)
}

fn paint_fallback(v: &str) -> &str {
    split_paint_url(v).map(|(_, _, rest)| rest).unwrap_or("")
}

/// A standard gradient as the jas gradient that PAINTS THE SAME RAMP on
/// `bbox` (I1b-2, Row 606). The painter resolves a jas linear gradient as a
/// ramp from `centre - hd*u` to `centre + hd*u` (hd = half the bbox diagonal).
/// For linear gradients, both `gradientUnits="objectBoundingBox"` (whose box
/// mapping `B` stretches a diagonal non-uniformly on non-square shapes) and
/// `gradientTransform` compose into one 2D affine map `A` from gradient space
/// into user pt space. Iso-colour bands perpendicular to `v = P1 - P0` map to
/// `t = A_lin * (-v_y, v_x)`; the user-space ramp direction `u` is the unit
/// normal to `t` oriented so `(A(P1) - A(P0)) · u > 0`, and the ramp spans
/// `[A(P0)·u, A(P1)·u]`. That span is the ramp of a square box of side
/// `span/sqrt(2)` centred on `(A(P0) + A(P1))/2`, so
/// `gradient_remap::remap_linear_stops` re-expresses the stops on the element's
/// own box, clipping with interpolated end colours.
/// In `userSpaceOnUse`, `%` lengths (including omitted SVG defaults `x1=0%`,
/// `y1=0%`, `x2=100%`, `y2=0%`, `r=50%`) resolve against the SVG viewport.
/// RADIAL keeps its centre, its focus, and the oval that its transform and the
/// box make of its circle (GRADIENT.md, *Where a radial stands*). `href`
/// inheritance is resolved before this runs (I1b-3,
/// `resolve_std_gradient_hrefs`). `spreadMethod` is kept for both kinds
/// ([`crate::algorithms::gradient_spread::spread_linear`]).
enum StdGradientPaint {
    /// Non-invertible `gradientTransform` or empty `objectBoundingBox`: paint
    /// server cannot apply; keep any trailing `url(#id) <fallback>` colour or
    /// paint nothing.
    Fallback,
    /// Zero stops: paint server applies as transparent/none, overriding any
    /// trailing fallback colour.
    Empty,
    /// Single stop, or zero-length vector / non-positive radius (`pad` -> last
    /// stop; `repeat`/`reflect` -> unpremultiplied ramp average over `[0, 1]`).
    Solid(Color, f64),
    /// Non-degenerate multi-stop ramp queried without a bounding box (`<text>`,
    /// `<tspan>`, `<textPath>`, row 677): first stop colour + opacity.
    FirstStop(Color, f64),
    /// Non-degenerate multi-stop `Gradient` for a shape's bounding box.
    Gradient(Gradient),
}

/// Whether `elem`'s unstroked geometric `objectBoundingBox` has zero width or
/// height (SVG 2 / Chrome 159: `objectBoundingBox` gradients cannot apply to
/// flat shapes and fall back to the paint's fallback colour, row 740).
fn has_empty_object_bbox(elem: &Element) -> bool {
    match elem {
        Element::Rect(e) => e.width <= 0.0 || e.height <= 0.0,
        Element::Ellipse(e) => e.rx <= 0.0 || e.ry <= 0.0,
        Element::Line(e) => (e.x2 - e.x1).abs() <= 0.0 || (e.y2 - e.y1).abs() <= 0.0,
        Element::Polyline(e) => {
            if e.points.is_empty() { return true; }
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &(x, y) in &e.points {
                if x < min_x { min_x = x; }
                if x > max_x { max_x = x; }
                if y < min_y { min_y = y; }
                if y > max_y { max_y = y; }
            }
            (max_x - min_x) <= 0.0 || (max_y - min_y) <= 0.0
        }
        Element::Polygon(e) => {
            if e.points.is_empty() { return true; }
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &(x, y) in &e.points {
                if x < min_x { min_x = x; }
                if x > max_x { max_x = x; }
                if y < min_y { min_y = y; }
                if y > max_y { max_y = y; }
            }
            (max_x - min_x) <= 0.0 || (max_y - min_y) <= 0.0
        }
        Element::Path(e) => {
            let (_, _, pw, ph) = crate::geometry::element::path_bounds(&e.d);
            pw <= 0.0 || ph <= 0.0
        }
        Element::Text(_)
        | Element::TextPath(_)
        | Element::Group(_)
        | Element::Layer(_)
        | Element::Live(_) => false,
    }
}

/// Unpremultiplied per-channel trapezoidal average of a gradient ramp over
/// `[0, 1]` (Chrome 159 / Skia rule for `spreadMethod="repeat"|"reflect"` on a
/// zero-length linear vector or zero/negative-radius radial gradient, row 740).
fn std_gradient_average_solid(stops: &[GradientStop]) -> (Color, f64) {
    let mut pts: Vec<(f64, f64, f64, f64, f64)> = Vec::with_capacity(stops.len());
    let mut prev_t = 0.0_f64;
    for s in stops {
        let (r, g, b, _) = s.color.to_rgba();
        let a = s.opacity / 100.0;
        let t = (s.location / 100.0).max(prev_t).clamp(0.0, 1.0);
        prev_t = t;
        pts.push((t, r, g, b, a));
    }
    let (t0, r0, g0, b0, a0) = pts[0];
    let (mut sr, mut sg, mut sb, mut sa) = (t0 * r0, t0 * g0, t0 * b0, t0 * a0);
    for w in pts.windows(2) {
        let (ta, ra, ga, ba, aa) = w[0];
        let (tb, rb, gb, bb, ab) = w[1];
        let dt = tb - ta;
        sr += dt * 0.5 * (ra + rb);
        sg += dt * 0.5 * (ga + gb);
        sb += dt * 0.5 * (ba + bb);
        sa += dt * 0.5 * (aa + ab);
    }
    let (tl, rl, gl, bl, al) = *pts.last().unwrap();
    let tail = 1.0 - tl;
    sr += tail * rl;
    sg += tail * gl;
    sb += tail * bl;
    sa += tail * al;
    (Color::rgb(sr, sg, sb), sa)
}

/// Single reader for standard SVG gradients shared by shapes and text
/// (I1b-2, Row 606, Row 677, Row 740).
fn resolve_std_gradient(
    def: &StdGradientDef,
    bbox: Option<(f64, f64, f64, f64)>,
    empty_obb: bool,
) -> StdGradientPaint {
    if !def.user_space && empty_obb {
        return StdGradientPaint::Fallback;
    }
    let own = def.attrs.get("gradientTransform")
        .and_then(|v| parse_transform_str(v, def.user_space))
        .unwrap_or(Transform::IDENTITY);
    if (own.a * own.d - own.b * own.c).abs() <= 1e-12 {
        return StdGradientPaint::Fallback;
    }
    if def.stops.is_empty() {
        return StdGradientPaint::Empty;
    }
    if def.stops.len() == 1 {
        let s = def.stops[0];
        return StdGradientPaint::Solid(s.color, s.opacity / 100.0);
    }
    // The exact word, as in a browser: anything else is a pad.
    let spread = match def.attrs.get("spreadMethod").map(|v| &**v) {
        Some("reflect") => SpreadMethod::Reflect,
        Some("repeat") => SpreadMethod::Repeat,
        _ => SpreadMethod::Pad,
    };
    // `foreign::settle_place` made each one a number.
    let said = |k: &str| def.attrs.get(k).and_then(|v| parse_svg_number_strict(v))
        .map(|v| if def.user_space { pt(v) } else { v });
    let at = |k: &str| said(k).unwrap_or(0.0);
    let degenerate_solid = || -> StdGradientPaint {
        if spread == SpreadMethod::Pad {
            let last = *def.stops.last().unwrap();
            StdGradientPaint::Solid(last.color, last.opacity / 100.0)
        } else {
            let (c, a) = std_gradient_average_solid(&def.stops);
            StdGradientPaint::Solid(c, a)
        }
    };
    if !def.radial {
        let (gx0, gy0, gx1, gy1) = (at("x1"), at("y1"), at("x2"), at("y2"));
        let vx = gx1 - gx0;
        let vy = gy1 - gy0;
        if vx * vx + vy * vy <= 0.0 {
            return degenerate_solid();
        }
        let Some(bbox) = bbox else {
            let first = def.stops[0];
            return StdGradientPaint::FirstStop(first.color, first.opacity / 100.0);
        };
        let (bx, by, bw, bh) = bbox;
        let a = if def.user_space {
            own
        } else {
            Transform { a: bw, b: 0.0, c: 0.0, d: bh, e: bx, f: by }.multiply(&own)
        };
        let q0 = a.apply_point(gx0, gy0);
        let q1 = a.apply_point(gx1, gy1);
        let det = a.a * a.d - a.b * a.c;
        let (ux, uy) = if det.abs() > 1e-12 {
            let tx = -a.a * vy + a.c * vx;
            let ty = -a.b * vy + a.d * vx;
            let tlen = tx.hypot(ty);
            if tlen <= 1e-12 {
                return StdGradientPaint::Fallback;
            }
            let sign = if det < 0.0 { -1.0 } else { 1.0 };
            (sign * ty / tlen, sign * -tx / tlen)
        } else {
            let dx = q1.0 - q0.0;
            let dy = q1.1 - q0.1;
            let d = dx.hypot(dy);
            if d <= 0.0 {
                return StdGradientPaint::Fallback;
            }
            (dx / d, dy / d)
        };
        let s0 = q0.0 * ux + q0.1 * uy;
        let s1 = q1.0 * ux + q1.1 * uy;
        let span = s1 - s0;
        if !(span > 0.0 && span.is_finite()) {
            return StdGradientPaint::Fallback;
        }
        // `+ 0.0` normalizes -0.0 to +0.0 before atan2 so horizontal gradients
        // yield 0.0 (right) or +180.0 (left) deterministically across ports.
        let angle = (-uy + 0.0).atan2(ux).to_degrees() + 0.0;
        let side = span / std::f64::consts::SQRT_2;
        let mid_x = (q0.0 + q1.0) / 2.0;
        let mid_y = (q0.1 + q1.1) / 2.0;
        let parent = (mid_x - side / 2.0, mid_y - side / 2.0, side, side);
        let half_line = bw.hypot(bh) / 2.0;
        let quantize_stop = |s: &GradientStop| {
            let (r, g, b, _) = s.color.to_rgba();
            let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
            GradientStop { color: Color::rgb(q(r), q(g), q(b)), ..*s }
        };
        let q_stops: Vec<GradientStop> = def.stops.iter().map(quantize_stop).collect();
        let (placed, spread_method) = if spread == SpreadMethod::Pad || half_line <= 0.0 {
            (crate::algorithms::gradient_remap::remap_linear_stops(&q_stops, angle, parent, bbox), SpreadMethod::Pad)
        } else {
            let centre = (bx + bw / 2.0) * ux + (by + bh / 2.0) * uy;
            let at = |s: f64| 50.0 * ((s - centre) / half_line + 1.0);
            crate::algorithms::gradient_spread::spread_linear(&q_stops, spread, at(s0), at(s1))
        };
        let stops = placed
            .into_iter()
            .map(|s| GradientStop { location: (s.location * 1e9).round() / 1e9, ..s })
            .collect();
        // The remap's arithmetic depends on where the shape sits, so one
        // gradient on same-sized shapes came back with locations differing in
        // the last bits (flask STATUS §530) and read as a mixed selection.
        // Snapped to 1e-9 percent, far below anything a painter resolves.
        return StdGradientPaint::Gradient(Gradient { gtype: GradientType::Linear, angle, stops, spread_method, ..Gradient::default() });
    }
    // The file's circle; `m` below lays it on the page: a gradient's own
    // transform, and the shape's box where the circle is said in parts of it.
    let (cx, cy, r) = (at("cx"), at("cy"), at("r"));
    let (fx, fy) = (said("fx").unwrap_or(cx), said("fy").unwrap_or(cy));
    if r <= 0.0 {
        return degenerate_solid();
    }
    let Some((bx, by, bw, bh)) = bbox else {
        let first = def.stops[0];
        return StdGradientPaint::FirstStop(first.color, first.opacity / 100.0);
    };
    let m = if def.user_space {
        own
    } else {
        Transform { a: bw, b: 0.0, c: 0.0, d: bh, e: bx, f: by }.multiply(&own)
    };
    let q_stops: Vec<GradientStop> = def.stops.iter().map(|s| {
        let (r, g, b, _) = s.color.to_rgba();
        let q = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
        GradientStop { color: Color::rgb(q(r), q(g), q(b)), ..*s }
    }).collect();
    let mut g = Gradient { gtype: GradientType::Radial, stops: q_stops, spread_method: spread, ..Gradient::default() };
    // One length of a radial that goes on ends at its last stop.
    if spread != SpreadMethod::Pad && let Some(&last) = g.stops.last() && last.location < 100.0 {
        g.stops.push(GradientStop { location: 100.0, ..last });
    }
    let half = bw.max(bh) / 2.0;
    // The circle's image is an oval, and the colours depend on that oval and on
    // where the focus goes (GRADIENT.md, *Where a radial stands*).
    let (first, second, turn) = oval_axes(&m, r);
    if half > 0.0 && first > 0.0 && first.is_finite() {
        // No upper bound: a letter under a gradient as wide as the page has many
        // times its own size.
        g.radius = 100.0 * first / half;
        g.aspect_ratio = (100.0 * second / first).clamp(0.01, 100.0);
        // Snapped, so that a circle is one whatever its matrix was made of.
        if g.aspect_ratio > 100.0 - 1e-6 { g.aspect_ratio = 100.0 } else { g.angle = turn }
    }
    let part = |v: f64, at: f64, len: f64| if len > 0.0 { ((v - at) / len * 1e9).round() / 1e9 } else { 0.5 };
    let c = m.apply_point(cx, cy);
    (g.center_x, g.center_y) = (part(c.0, bx, bw), part(c.1, by, bh));
    if (fx, fy) != (cx, cy) {
        let f = m.apply_point(fx, fy);
        (g.focus_x, g.focus_y) = (Some(part(f.0, bx, bw)), Some(part(f.1, by, bh)));
    }
    StdGradientPaint::Gradient(g)
}

/// The half-axes of the oval that `m` makes of a circle of radius `r`, the
/// longer first, and how the longer one is turned: degrees, counter-clockwise,
/// more than -90 and at most 90.
fn oval_axes(m: &Transform, r: f64) -> (f64, f64, f64) {
    // m mᵀ is the oval's quadratic form; its eigenvalues are the squares.
    let (p, q, s) = (m.a * m.a + m.c * m.c, m.b * m.b + m.d * m.d, m.a * m.b + m.c * m.d);
    let (mid, off) = ((p + q) / 2.0, ((p - q) / 2.0).hypot(s));
    let det = (m.a * m.d - m.b * m.c).abs();
    let first = (mid + off).sqrt();
    let turn = -(0.5 * (2.0 * s).atan2(p - q)).to_degrees();
    (first * r, if first > 0.0 { det / first * r } else { 0.0 }, if turn <= -90.0 { turn + 180.0 } else { turn } + 0.0)
}

struct ExportDefsState {
    defs: Vec<String>,
    grad_seq: usize,
    mask_seq: usize,
}

thread_local! {
    /// The standard gradient and `<mask>` elements the export in progress has
    /// written, so `document_to_svg` can put them in a `<defs>` (I1b-2b, row
    /// 607). `None` outside an export, so a bare `element_svg` call writes no
    /// `url(#…)` it could not define.
    static EXPORT_DEFS: std::cell::RefCell<Option<ExportDefsState>> = const { std::cell::RefCell::new(None) };
}

struct ExportDefsScope(Option<ExportDefsState>);

impl ExportDefsScope {
    fn enter() -> Self {
        ExportDefsScope(EXPORT_DEFS.with(|c| c.replace(Some(ExportDefsState { defs: Vec::new(), grad_seq: 0, mask_seq: 0 }))))
    }
    fn take(&self) -> Vec<String> {
        EXPORT_DEFS.with(|c| c.borrow_mut().as_mut().map(|s| std::mem::take(&mut s.defs)).unwrap_or_default())
    }
}

impl Drop for ExportDefsScope {
    fn drop(&mut self) {
        EXPORT_DEFS.with(|c| *c.borrow_mut() = self.0.take());
    }
}

/// A jas gradient as the standard SVG element that paints the same ramp on
/// `bbox` (pt), or `None` for a freeform gradient or fewer than two stops,
/// which the painter does not draw either. The geometry is the painter's
/// (`element_render::resolve_gradient`): linear from `centre - hd*u` to
/// `centre + hd*u`, radial by [`Gradient::place_on`],
/// in the element's own user space. A stop's opacity is the painter's too:
/// the stop's `opacity` when it is not 100, else the colour's alpha.
/// Coordinates are written at full precision, because the importer inverts
/// them and four decimals would move the angle.
fn standard_gradient_xml(id: &str, g: &Gradient, bbox: (f64, f64, f64, f64)) -> Option<String> {
    // Re-read `g` through the exact 6dp `jas:*-gradient` JSON form that sits
    // beside this `<defs>` element so save 1's `<stop offset>` and geometry
    // match save 2 byte for byte.
    let saved_g = serde_json::from_str::<serde_json::Value>(
        &crate::geometry::test_json::gradient_json(g),
    )
    .ok()
    .and_then(|v| crate::geometry::test_json::parse_gradient(&v));
    let g = saved_g.as_deref().unwrap_or(g);
    if g.stops.len() < 2 || g.gtype == GradientType::Freeform {
        return None;
    }
    let (bx, by, bw, bh) = bbox;
    let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
    // Of one that goes on, the file says one length: a linear's from its first stop
    // to its last, a radial's from its focus to its last.
    let linear = g.gtype == GradientType::Linear;
    let ends = (if linear { g.stops[0].location } else { 0.0 }, g.stops[g.stops.len() - 1].location);
    let (spread, from, to) = match g.spread_method {
        SpreadMethod::Pad => ("", 0.0, 1.0),
        _ if ends.1 - ends.0 <= 0.0 => ("", 0.0, 1.0),
        SpreadMethod::Reflect => (" spreadMethod=\"reflect\"", ends.0 / 100.0, ends.1 / 100.0),
        SpreadMethod::Repeat => (" spreadMethod=\"repeat\"", ends.0 / 100.0, ends.1 / 100.0),
    };
    let open = match g.gtype {
        GradientType::Linear => {
            let hd = (bw * bw + bh * bh).sqrt() / 2.0;
            let rad = g.angle.to_radians();
            let (dx, dy) = (rad.cos() * hd, -rad.sin() * hd);
            let at = |t: f64| (cx + (2.0 * t - 1.0) * dx, cy + (2.0 * t - 1.0) * dy);
            let ((x1, y1), (x2, y2)) = (at(from), at(to));
            format!("<linearGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"{spread}>",
                    id, fmt_full(px(x1)), fmt_full(px(y1)), fmt_full(px(x2)), fmt_full(px(y2)))
        }
        _ => {
            let place = g.place_on(bbox);
            // An oval is said as a circle on the origin of its own frame.
            let (at, focus, frame) = match place.frame().and_then(|m| Some((m, m.inverse()?))) {
                Some((m, back)) => ((0.0, 0.0), back.apply_point(place.focus.0, place.focus.1),
                    format!(" gradientTransform=\"matrix({} {} {} {} {} {})\"", fmt_full(m.a), fmt_full(m.b), fmt_full(m.c), fmt_full(m.d), fmt_full(px(m.e)), fmt_full(px(m.f)))),
                None => (place.center, place.focus, String::new()),
            };
            // The circle at a part of the way from the focus out: its centre is on
            // the line between the two.
            let centre = (focus.0 + (at.0 - focus.0) * to, focus.1 + (at.1 - focus.1) * to);
            let focus = if g.focus_x.is_some() || g.focus_y.is_some() {
                format!(" fx=\"{}\" fy=\"{}\"", fmt_full(px(focus.0)), fmt_full(px(focus.1)))
            } else {
                String::new()
            };
            format!("<radialGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\"{focus}{frame}{spread}>",
                    id, fmt_full(px(centre.0)), fmt_full(px(centre.1)), fmt_full(px(place.first * to)))
        }
    };
    let mut xml = format!("    {open}\n");
    for st in &g.stops {
        let (r, gr, b, a) = st.color.to_rgba();
        let alpha = if st.opacity == 100.0 { a } else { st.opacity / 100.0 };
        let mut stop = format!("      <stop offset=\"{}\" stop-color=\"rgb({},{},{})\"",
                               fmt_full((st.location / 100.0 - from) / (to - from)),
                               (r * 255.0).round() as u8, (gr * 255.0).round() as u8, (b * 255.0).round() as u8);
        if alpha < 1.0 {
            stop += &format!(" stop-opacity=\"{}\"", fmt_full(alpha));
        }
        xml += &stop;
        xml += "/>\n";
    }
    xml += if g.gtype == GradientType::Linear { "    </linearGradient>" } else { "    </radialGradient>" };
    Some(xml)
}

/// Point the opening tag's `key` paint at `url(#id)`, keeping the colour as
/// SVG's fallback (`none` becomes the bare url, because SVG's fallback paint
/// cannot be `none` and the jas element has no fill to keep).
fn point_paint_at(out: &str, key: &str, id: &str) -> String {
    let tag_end = out.find('>').unwrap_or(out.len());
    let needle = format!(" {key}=\"");
    let Some(i) = out[..tag_end].find(&needle) else { return out.to_string() };
    let v0 = i + needle.len();
    let Some(len) = out[v0..].find('"') else { return out.to_string() };
    let val = &out[v0..v0 + len];
    let paint = if val == "none" { format!("url(#{id})") } else { format!("url(#{id}) {val}") };
    format!("{}{}{}", &out[..v0], paint, &out[v0 + len..])
}

/// During an export, write each of the element's linear or radial gradients
/// as a standard element and point its paint at it (I1b-2b).
fn add_standard_gradients(elem: &Element, out: String) -> String {
    let active = EXPORT_DEFS.with(|c| c.borrow().is_some());
    // The box is asked of a copy of the element, a group's children with it, so
    // only for an element that has a gradient.
    if !active || (elem.fill_gradient().is_none() && elem.stroke_gradient().is_none()) {
        return out;
    }
    let q_elem = quantize_elem_for_svg_bounds(elem);
    let bbox = crate::painter::element_render::gradient_bbox(&q_elem);
    let mut out = out;
    for (key, g) in [("fill", elem.fill_gradient()), ("stroke", elem.stroke_gradient())] {
        let Some(g) = g else { continue };
        let id = EXPORT_DEFS.with(|c| {
            let mut b = c.borrow_mut();
            let s = b.as_mut().unwrap();
            s.grad_seq += 1;
            format!("jas-g{}", s.grad_seq)
        });
        let Some(xml) = standard_gradient_xml(&id, g, bbox) else { continue };
        EXPORT_DEFS.with(|c| c.borrow_mut().as_mut().map(|d| d.defs.push(xml)));
        out = point_paint_at(&out, key, &id);
    }
    out
}

fn is_identity_transform(t: &Transform) -> bool {
    (t.a - 1.0).abs() < 1e-9
        && t.b.abs() < 1e-9
        && t.c.abs() < 1e-9
        && (t.d - 1.0).abs() < 1e-9
        && t.e.abs() < 1e-9
        && t.f.abs() < 1e-9
}

fn invert_svg_transform(t: &Transform) -> Option<Transform> {
    let det = t.a * t.d - t.b * t.c;
    if det.abs() <= 1e-12 {
        return None;
    }
    Some(Transform {
        a: t.d / det,
        b: -t.b / det,
        c: -t.c / det,
        d: t.a / det,
        e: (t.c * t.f - t.d * t.e) / det,
        f: (t.b * t.e - t.a * t.f) / det,
    })
}

fn transform_aabb(b: (f64, f64, f64, f64), tf: Option<&Transform>) -> (f64, f64, f64, f64) {
    let (bx, by, bw, bh) = b;
    let Some(t) = tf else {
        return (bx, by, bw.max(0.0), bh.max(0.0));
    };
    let corners = [
        (bx, by),
        (bx + bw, by),
        (bx, by + bh),
        (bx + bw, by + bh),
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in corners {
        let wx = t.a * x + t.c * y + t.e;
        let wy = t.b * x + t.d * y + t.f;
        min_x = min_x.min(wx);
        min_y = min_y.min(wy);
        max_x = max_x.max(wx);
        max_y = max_y.max(wy);
    }
    (min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
}

fn union_bbox(acc: Option<(f64, f64, f64, f64)>, b: (f64, f64, f64, f64)) -> Option<(f64, f64, f64, f64)> {
    if !(b.2 > 0.0 && b.3 > 0.0) {
        return acc;
    }
    match acc {
        None => Some(b),
        Some((ax, ay, aw, ah)) => {
            let x0 = ax.min(b.0);
            let y0 = ay.min(b.1);
            let x1 = (ax + aw).max(b.0 + b.2);
            let y1 = (ay + ah).max(b.1 + b.3);
            Some((x0, y0, x1 - x0, y1 - y0))
        }
    }
}

/// Extra stroke padding needed when `gradient_bbox` returns unstroked bounds.
fn mask_stroke_pad(elem: &Element) -> f64 {
    match elem {
        Element::Rect(e) => e.stroke.as_ref().map_or(0.0, |s| s.width * 2.0),
        Element::Ellipse(e) => e.stroke.as_ref().map_or(0.0, |s| s.width * 2.0),
        Element::Polygon(e) => e.stroke.as_ref().map_or(0.0, |s| s.width * 2.0),
        Element::Polyline(e) => e.stroke.as_ref().map_or(0.0, |s| s.width * 2.0),
        Element::Group(g) => g.children.iter().map(|c| mask_stroke_pad(c)).fold(0.0, f64::max),
        Element::Layer(l) => l.children.iter().map(|c| mask_stroke_pad(c)).fold(0.0, f64::max),
        Element::Line(_) | Element::Path(_) | Element::Text(_) | Element::TextPath(_) | Element::Live(_) => 0.0,
    }
}

/// During an export, emit `elem.common().mask` as a `<mask id="jas-mN">` in
/// `<defs>` and return the attribute (` mask="url(#jas-mN)"` when enabled, or
/// ` jas:mask="url(#jas-mN)"` when disabled so other programs do not apply a
/// disabled mask). Row 607 PR A + row 564 PR B:
/// - `clip=true, invert=false` (`LuminanceClipIn`): standard SVG luminance mask.
/// - `invert=true` (`AlphaClipOut`): white ground + black-from-alpha `<filter>`.
/// - `clip=false, invert=false` (`AlphaRevealOutsideBbox`): white ground +
///   black reveal-bbox hole + white-from-alpha `<filter>`.
/// - `linked=false`: wrap subtree in `<g transform="inv(E)*U" data-jas-mask-helper="unlink">`
///   so foreign viewers undo the element's own transform.
fn export_mask_attr(elem: &Element) -> String {
    let Some(mask) = elem.common().mask.as_deref() else {
        return String::new();
    };
    let seq = EXPORT_DEFS.with(|c| {
        let mut b = c.borrow_mut();
        let s = b.as_mut()?;
        s.mask_seq += 1;
        Some(s.mask_seq)
    });
    let Some(seq) = seq else {
        return String::new();
    };
    let id = format!("jas-m{seq}");

    // Compensating local transform for masks:
    // - The `<g>` of a Scale Strokes ON `TransformedElem` wears W·M, while the
    //   painter draws its mask under W (linked) or U (unlinked).
    // - Linked: M^-1 when under W·M, else None.
    // - Unlinked: inv(E) * U where E = W·M (under_matrix) or W.
    let own_tf = elem.common().transform.as_ref();
    let under_matrix = match elem {
        Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) if t.scale_strokes => Some(&t.matrix),
        _ => None,
    };
    let elem_tf_owned: Option<Transform> = match (own_tf, under_matrix) {
        (Some(w), Some(m)) => Some(w.multiply(m)),
        (None, Some(m)) => Some(*m),
        (Some(w), None) => Some(*w),
        (None, None) => None,
    };
    let elem_tf = elem_tf_owned.as_ref();
    let undo_tf: Option<Transform> = if mask.linked {
        under_matrix
            .and_then(invert_svg_transform)
            .filter(|t| !is_identity_transform(t))
    } else {
        let raw = match elem_tf {
            Some(e) => invert_svg_transform(e).map(|e_inv| match &mask.unlink_transform {
                Some(ut) => mul_svg_transform(&e_inv, ut),
                None => e_inv,
            }),
            None => mask.unlink_transform,
        };
        raw.filter(|t| !is_identity_transform(t))
    };

    // Element local visual bbox (inflated for unstroked gradient_bbox primitives),
    // resolving live copies and scaled wrappers into what `<g>` actually draws.
    let seen = kept::drawn_inside(elem);
    let (mut ex, mut ey, mut ew, mut eh) = crate::painter::element_render::gradient_bbox(&seen);
    let pad = mask_stroke_pad(&seen);
    if pad > 0.0 && ew >= 0.0 && eh >= 0.0 {
        ex -= pad;
        ey -= pad;
        ew += pad * 2.0;
        eh += pad * 2.0;
    }

    // Mask subtree local bbox (through undo * subtree.transform).
    let sub_local_tf = match (&undo_tf, mask.subtree.common().transform.as_ref()) {
        (Some(u), Some(s)) => Some(mul_svg_transform(u, s)),
        (Some(u), None) => Some(*u),
        (None, Some(s)) => Some(*s),
        (None, None) => None,
    };
    let sub_bounds = mask.subtree.bounds();
    let mask_local_box = transform_aabb(sub_bounds, sub_local_tf.as_ref());

    // For non-clipping, non-inverted masks (`AlphaRevealOutsideBbox`), compute
    // the parent-space reveal bbox and project it back into the element's local
    // coordinate space so Chrome cuts the exact same reveal box even under rotation.
    let mut reveal_box_local: Option<(f64, f64, f64, f64)> = None;
    let mut reveal_hole_xml: Option<String> = None;
    if !mask.clip && !mask.invert {
        let mask_xf = if mask.linked { own_tf } else { mask.unlink_transform.as_ref() };
        let (pbx, pby, pbw, pbh) = crate::geometry::element::mask_reveal_box(
            sub_bounds,
            mask.subtree.common().transform.as_ref(),
            mask_xf,
        );
        if pbw > 0.0 && pbh > 0.0 {
            if let Some(e) = elem_tf {
                if let Some(e_inv) = invert_svg_transform(e) {
                    let corners = [
                        (pbx, pby),
                        (pbx + pbw, pby),
                        (pbx + pbw, pby + pbh),
                        (pbx, pby + pbh),
                    ];
                    let mapped: [(f64, f64); 4] = corners.map(|(x, y)| (
                        e_inv.a * x + e_inv.c * y + e_inv.e,
                        e_inv.b * x + e_inv.d * y + e_inv.f,
                    ));
                    let min_x = mapped.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
                    let min_y = mapped.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                    let max_x = mapped.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
                    let max_y = mapped.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
                    reveal_box_local = Some((min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0)));
                    if e.b.abs() < 1e-9 && e.c.abs() < 1e-9 {
                        reveal_hole_xml = Some(format!(
                            "      <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"rgb(0,0,0)\" stroke=\"none\" data-jas-mask-helper=\"bbox\"/>",
                            fmt(px(min_x)), fmt(px(min_y)), fmt(px((max_x - min_x).max(0.0))), fmt(px((max_y - min_y).max(0.0))),
                        ));
                    } else {
                        let pts = mapped
                            .iter()
                            .map(|(x, y)| format!("{},{}", fmt(px(*x)), fmt(px(*y))))
                            .collect::<Vec<_>>()
                            .join(" ");
                        reveal_hole_xml = Some(format!(
                            "      <polygon points=\"{pts}\" fill=\"rgb(0,0,0)\" stroke=\"none\" data-jas-mask-helper=\"bbox\"/>"
                        ));
                    }
                }
            } else {
                reveal_box_local = Some((pbx, pby, pbw, pbh));
                reveal_hole_xml = Some(format!(
                    "      <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"rgb(0,0,0)\" stroke=\"none\" data-jas-mask-helper=\"bbox\"/>",
                    fmt(px(pbx)), fmt(px(pby)), fmt(px(pbw)), fmt(px(pbh)),
                ));
            }
        }
    }

    let mut acc = union_bbox(None, (ex, ey, ew, eh));
    acc = union_bbox(acc, mask_local_box);
    if let Some(rb) = reveal_box_local {
        acc = union_bbox(acc, rb);
    }
    let (ux, uy, uw, uh) = acc.unwrap_or((0.0, 0.0, 1.0, 1.0));

    let needs_filter = mask.invert || !mask.clip;
    let sub_indent = match (needs_filter, undo_tf.is_some()) {
        (false, false) => "      ",
        (true, false) | (false, true) => "        ",
        (true, true) => "          ",
    };
    let mut inner = element_svg(&mask.subtree, sub_indent);
    if let Some(u) = &undo_tf {
        let g_indent = if needs_filter { "        " } else { "      " };
        inner = format!(
            "{g_indent}<g transform=\"{}\" data-jas-mask-helper=\"unlink\">\n{inner}\n{g_indent}</g>",
            matrix_value(u),
        );
    }

    let mut filter_xml: Option<String> = None;
    let body = if needs_filter {
        let fid = format!("jas-mf{seq}");
        let values = if mask.invert {
            "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0"
        } else {
            "0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0"
        };
        filter_xml = Some(format!(
            "    <filter id=\"{fid}\" filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" color-interpolation-filters=\"sRGB\"><feColorMatrix type=\"matrix\" values=\"{values}\"/></filter>",
            fmt(px(ux)), fmt(px(uy)), fmt(px(uw)), fmt(px(uh)),
        ));
        let ground = format!(
            "      <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"rgb(255,255,255)\" stroke=\"none\" data-jas-mask-helper=\"ground\"/>",
            fmt(px(ux)), fmt(px(uy)), fmt(px(uw)), fmt(px(uh)),
        );
        let wrapped = format!(
            "      <g filter=\"url(#{fid})\" data-jas-mask-helper=\"subtree\">\n{inner}\n      </g>"
        );
        if let Some(hole) = reveal_hole_xml {
            format!("{ground}\n{hole}\n{wrapped}")
        } else {
            format!("{ground}\n{wrapped}")
        }
    } else {
        inner
    };

    let mut jas_attrs = String::new();
    if !mask.clip {
        jas_attrs.push_str(" jas:clip=\"false\"");
    }
    if mask.invert {
        jas_attrs.push_str(" jas:invert=\"true\"");
    }
    if mask.disabled {
        jas_attrs.push_str(" jas:disabled=\"true\"");
    }
    if !mask.linked {
        jas_attrs.push_str(" jas:linked=\"false\"");
    }
    if let Some(t) = &mask.unlink_transform {
        jas_attrs.push_str(&format!(" jas:unlink-transform=\"{}\"", matrix_value(t)));
    }
    let xml = format!(
        "    <mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" maskContentUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{jas_attrs}>\n{body}\n    </mask>",
        fmt(px(ux)), fmt(px(uy)), fmt(px(uw)), fmt(px(uh)),
    );
    EXPORT_DEFS.with(|c| {
        if let Some(d) = c.borrow_mut().as_mut() {
            if let Some(fx) = filter_xml {
                d.defs.push(fx);
            }
            d.defs.push(xml);
        }
    });
    if mask.disabled {
        format!(" jas:mask=\"url(#{id})\"")
    } else {
        format!(" mask=\"url(#{id})\"")
    }
}

/// An element's gradients as `jas:fill-gradient` / `jas:stroke-gradient` (I1b-1).
///
/// The value is the canonical test-JSON gradient (`test_json::gradient_json`),
/// the one form both ports already write byte-identically and parse. Standard
/// SVG gradients cannot carry `midpoint_to_next`, `aspect_ratio`, `method`,
/// `dither`, `stroke_sub_mode` or a freeform gradient's nodes, and a round trip
/// may not narrow anything, so this attribute is the record. A stop colour is
/// written as test-JSON's colour OBJECT, not hex, for the reason that file
/// gives: hex is the narrower of the two ports' colour models.
fn gradient_attrs(elem: &Element) -> String {
    let mut s = String::new();
    if let Some(g) = elem.fill_gradient() {
        s += &format!(" jas:fill-gradient=\"{}\"",
                      escape_xml(&crate::geometry::test_json::gradient_json(g)));
    }
    if let Some(g) = elem.stroke_gradient() {
        s += &format!(" jas:stroke-gradient=\"{}\"",
                      escape_xml(&crate::geometry::test_json::gradient_json(g)));
    }
    s
}

/// The inverse of [`gradient_attrs`]: an attribute that does not parse is
/// ignored, as every other unreadable `jas:` attribute is.
fn apply_gradient_attrs(node: &XmlNode, elem: Element) -> Element {
    let read = |key: &str| {
        node.attrs.get(key)
            .and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok())
            .and_then(|v| crate::geometry::test_json::parse_gradient(&v))
    };
    let standard = |key: &str, elem: &Element, text_no_slot: bool| -> Option<(StdGradientPaint, &str)> {
        let raw = node.attrs.get(key)?;
        let id = paint_url_id(raw)?;
        let def = STD_GRADIENTS.with(|c| c.borrow().get(id.as_str()).cloned())?;
        if text_no_slot {
            return Some((resolve_std_gradient(&def, None, false), raw.as_str()));
        }
        let bbox = crate::painter::element_render::gradient_bbox(elem);
        let empty_obb = has_empty_object_bbox(elem);
        Some((resolve_std_gradient(&def, Some(bbox), empty_obb), raw.as_str()))
    };
    let mut elem = elem;
    let is_text = matches!(elem, Element::Text(_) | Element::TextPath(_));
    if let Some(g) = read("jas:fill-gradient") {
        elem = crate::geometry::element::with_fill_gradient(&elem, Some(g));
    } else if !is_text && let Some((paint, _)) = standard("fill", &elem, false) {
        match paint {
            StdGradientPaint::Gradient(g) => {
                // The fade of a fill lives on the Fill, which a gradient without a
                // fallback colour does not have: it gets the solid under a gradient,
                // the colour of the first stop (GRADIENT.md, Demotion to solid).
                let opacity = get_f(node, "fill-opacity", 1.0);
                if elem.fill().is_none() && opacity < 1.0 {
                    let fill = g.stops.first().map(|s| Fill { color: s.color, opacity });
                    elem = crate::geometry::element::with_fill(&elem, fill);
                }
                elem = crate::geometry::element::with_fill_gradient(&elem, Some(Box::new(g)));
            }
            StdGradientPaint::Solid(color, stop_alpha) | StdGradientPaint::FirstStop(color, stop_alpha) => {
                let opacity = get_f(node, "fill-opacity", 1.0) * stop_alpha;
                elem = crate::geometry::element::with_fill(&elem, Some(Fill { color, opacity }));
            }
            StdGradientPaint::Empty => {
                elem = crate::geometry::element::with_fill(&elem, None);
            }
            StdGradientPaint::Fallback => {}
        }
    }
    if let Some(g) = read("jas:stroke-gradient") {
        elem = crate::geometry::element::with_stroke_gradient(&elem, Some(g));
    } else if !is_text && let Some((paint, raw)) = standard("stroke", &elem, false) {
        match paint {
            StdGradientPaint::Gradient(g) => {
                elem = crate::geometry::element::with_stroke_gradient(&elem, Some(Box::new(g)));
            }
            StdGradientPaint::Solid(color, stop_alpha) | StdGradientPaint::FirstStop(color, stop_alpha) => {
                if let Some(st) = elem.stroke().cloned() {
                    let opacity = st.opacity * stop_alpha;
                    elem = crate::geometry::element::with_stroke(&elem, Some(Stroke { color, opacity, ..st }));
                }
            }
            StdGradientPaint::Empty => {
                elem = crate::geometry::element::with_stroke(&elem, None);
            }
            StdGradientPaint::Fallback => {
                let fb = paint_fallback(raw);
                let has_fb = !fb.is_empty() && !fb.eq_ignore_ascii_case("none") && parse_color(fb).is_some();
                if !has_fb {
                    elem = crate::geometry::element::with_stroke(&elem, None);
                }
            }
        }
    }
    elem
}

/// One element's SVG together with the standard gradients it paints with, for
/// a STANDALONE thumbnail (the Layers row, `element_preview`): the same scope
/// `document_to_svg` opens, so the fill points at a `<linearGradient>` the
/// caller puts in a `<defs>`. Twin of Swift's `elementSvgWithDefs`.
pub fn element_svg_with_defs(elem: &Element, indent: &str) -> (String, Vec<String>) {
    let defs = ExportDefsScope::enter();
    let body = element_svg(elem, indent);
    (body, defs.take())
}

pub fn element_svg(elem: &Element, indent: &str) -> String {
    let mut out = element_svg_body(elem, indent);
    // A leaf's body ends in a newline and its container joins with one, so
    // the newline is dropped here, once, for every element: no blank line
    // after an element, as JasSwift's `documentToSvg` writes.
    if out.ends_with('\n') {
        out.pop();
    }
    let gradients = gradient_attrs(elem);
    if !gradients.is_empty() {
        out = add_standard_gradients(elem, out);
    }
    // Inserted right after the tag name, in both ports, so the two writers
    // agree on where the attribute sits.
    let open = indent.len() + 1;
    let name_end = out[open..]
        .find(|c: char| !c.is_ascii_alphanumeric())
        .map_or(out.len(), |i| open + i);
    let mask_attr = export_mask_attr(elem);
    let out = kept::say_blend(elem, out, name_end);
    format!("{}{}{}{}{}", &out[..name_end], kept::attrs(elem), mask_attr, gradients, &out[name_end..])
}

fn element_svg_body(elem: &Element, indent: &str) -> String {
    match elem {
        Element::Line(e) => {
            // A Line carries a width profile (the Width tool and the
            // eyedropper both write one) and no stroke brush, so the profile
            // helper is called with the brush pair absent.
            format!(
                "{}<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"{}{}{}{}{}{}/>\n",
                indent,
                fmt(px(e.x1)), fmt(px(e.y1)), fmt(px(e.x2)), fmt(px(e.y2)),
                stroke_attrs(&e.stroke),
                opacity_attr(e.common.opacity),
                transform_attr(&e.common.transform),
                id_lock_attrs(&e.common.id, e.common.locked),
                name_attr(&e.common.name),
                stroke_profile_attrs(&e.width_points, &None, &None),
            )
        }
        Element::Rect(e) => {
            // Both or neither: a reader takes one alone for both.
            let rx_text = fmt(px(e.rx));
            let ry_text = fmt(px(e.ry));
            let rxy = if rx_text != "0" || ry_text != "0" {
                format!(" rx=\"{}\" ry=\"{}\"", rx_text, ry_text)
            } else {
                String::new()
            };
            format!(
                "{}<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{}{}{}{}{}{}{}/>\n",
                indent,
                fmt(px(e.x)), fmt(px(e.y)), fmt(px(e.width)), fmt(px(e.height)),
                rxy,
                fill_attrs(&e.fill), stroke_attrs(&e.stroke),
                opacity_attr(e.common.opacity), transform_attr(&e.common.transform),
                id_lock_attrs(&e.common.id, e.common.locked),
                name_attr(&e.common.name),
            )
        }
        Element::Ellipse(e) => {
            // THE TAG IS RE-DERIVED, not stored. Equal radii emit `<circle>`,
            // so a file's `<circle>` elements survive a round trip even though
            // the model no longer has a circle kind.
            //
            // THE TAG IS DECIDED FROM THE VALUES AS THEY WILL BE PRINTED, so
            // the export is SELF-CONSISTENT: what we write is what we would
            // read back. `fmt` prints four decimals, and an exact `rx == ry`
            // test asked a question the file cannot answer -- radii differing
            // below that precision (rx=5.00001, ry=5.00002) both print "5", so
            // the element went out as `<ellipse rx="5" ry="5">`, a file that
            // reopens EXACTLY round. The tag flipped to `<circle>` on the very
            // next save, and the derived type token
            // (`algorithms::layers_filter::type_value`) and the auto-generated
            // label flipped with it. Comparing the PRINTED strings settles both
            // directions at once: the `<circle>` we write re-reads round, and
            // an `<ellipse>` we write re-reads squashed. JasSwift's
            // `Sources/Geometry/Svg.swift` spells this the same way.
            //
            // THE MIRROR IS A REWRITE WE ACCEPT: an author's deliberate
            // `<ellipse rx="5" ry="5">` comes back out as `<circle>`. That is
            // the price of one kind, and it is pinned by
            // `round_ellipses_serialize_as_circle_and_squashed_ones_do_not`
            // so it stays a decision rather than a surprise.
            //
            // The transform is NOT consulted. It is emitted as its own
            // attribute and survives either tag, and a `<circle transform>`
            // re-reads to exactly what was written.
            let common_attrs = format!(
                "{}{}{}{}{}{}",
                fill_attrs(&e.fill), stroke_attrs(&e.stroke),
                opacity_attr(e.common.opacity), transform_attr(&e.common.transform),
                id_lock_attrs(&e.common.id, e.common.locked),
                name_attr(&e.common.name),
            );
            // The very strings the attributes will carry, so the tag cannot
            // disagree with the numbers beside it.
            let rx_txt = fmt(px(e.rx));
            let ry_txt = fmt(px(e.ry));
            if rx_txt == ry_txt {
                format!(
                    "{}<circle cx=\"{}\" cy=\"{}\" r=\"{}\"{}/>\n",
                    indent, fmt(px(e.cx)), fmt(px(e.cy)), rx_txt, common_attrs,
                )
            } else {
                format!(
                    "{}<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"{}/>\n",
                    indent, fmt(px(e.cx)), fmt(px(e.cy)),
                    rx_txt, ry_txt, common_attrs,
                )
            }
        }
        Element::Polyline(e) => {
            let ps: String = e.points.iter()
                .map(|(x, y)| format!("{},{}", fmt(px(*x)), fmt(px(*y))))
                .collect::<Vec<_>>()
                .join(" ");
            format!(
                "{}<polyline points=\"{}\"{}{}{}{}{}{}/>\n",
                indent, ps,
                fill_attrs(&e.fill), stroke_attrs(&e.stroke),
                opacity_attr(e.common.opacity), transform_attr(&e.common.transform),
                id_lock_attrs(&e.common.id, e.common.locked),
                name_attr(&e.common.name),
            )
        }
        Element::Polygon(e) => {
            let ps: String = e.points.iter()
                .map(|(x, y)| format!("{},{}", fmt(px(*x)), fmt(px(*y))))
                .collect::<Vec<_>>()
                .join(" ");
            format!(
                "{}<polygon points=\"{}\"{}{}{}{}{}{}/>\n",
                indent, ps,
                fill_attrs(&e.fill), stroke_attrs(&e.stroke),
                opacity_attr(e.common.opacity), transform_attr(&e.common.transform),
                id_lock_attrs(&e.common.id, e.common.locked),
                name_attr(&e.common.name),
            )
        }
        Element::Path(e) => {
            let fr_attr = match e.fill_rule {
                crate::geometry::element::FillRule::EvenOdd => " fill-rule=\"evenodd\"",
                crate::geometry::element::FillRule::NonZero => "",
            };
            format!(
                "{}<path d=\"{}\"{}{}{}{}{}{}{}{}{}/>\n",
                indent,
                path_data(&e.d),
                fill_attrs(&e.fill), stroke_attrs(&e.stroke), fr_attr,
                opacity_attr(e.common.opacity), transform_attr(&e.common.transform),
                tool_origin_attr(&e.common.tool_origin),
                id_lock_attrs(&e.common.id, e.common.locked),
                name_attr(&e.common.name),
                stroke_profile_attrs(
                    &e.width_points, &e.stroke_brush, &e.stroke_brush_overrides,
                ),
            )
        }
        Element::Text(e) => {
            let mut area_attrs = String::new();
            if e.width > 0.0 && e.height > 0.0 {
                area_attrs = format!(
                    " style=\"inline-size: {}px; white-space: pre-wrap;\" jas:box-height=\"{}\"",
                    fmt(px(e.width)), fmt(px(e.height))
                );
            }
            let fw_attr = if e.font_weight != "normal" {
                format!(" font-weight=\"{}\"", escape_xml(&e.font_weight))
            } else { String::new() };
            let fst_attr = if e.font_style != "normal" {
                format!(" font-style=\"{}\"", escape_xml(&e.font_style))
            } else { String::new() };
            let td_attr = if e.text_decoration != "none" && !e.text_decoration.is_empty()
                && !says_line_in_ranges(&e.text_decoration, &e.tspans) {
                format!(" text-decoration=\"{}\"", escape_xml(&e.text_decoration))
            } else { String::new() };
            let tt_attr = if !e.text_transform.is_empty() {
                format!(" text-transform=\"{}\"", escape_xml(&e.text_transform))
            } else { String::new() };
            let fv_attr = if !e.font_variant.is_empty() {
                format!(" font-variant=\"{}\"", escape_xml(&e.font_variant))
            } else { String::new() };
            let bs_attr = if !e.baseline_shift.is_empty() {
                format!(" baseline-shift=\"{}\"", escape_xml(&e.baseline_shift))
            } else { String::new() };
            let lh_attr = if !e.line_height.is_empty() {
                format!(" line-height=\"{}\"", escape_xml(&e.line_height))
            } else { String::new() };
            let ls_attr = if !e.letter_spacing.is_empty() {
                format!(" letter-spacing=\"{}\"", escape_xml(&e.letter_spacing))
            } else { String::new() };
            let lang_attr = if !e.xml_lang.is_empty() {
                format!(" xml:lang=\"{}\"", escape_xml(&e.xml_lang))
            } else { String::new() };
            let aa_attr = if !e.aa_mode.is_empty() {
                format!(" jas:aa-mode=\"{}\"", escape_xml(&e.aa_mode))
            } else { String::new() };
            let rotate_attr = if !e.rotate.is_empty() {
                format!(" rotate=\"{}\"", escape_xml(&e.rotate))
            } else { String::new() };
            let hs_attr = if !e.horizontal_scale.is_empty() {
                format!(" horizontal-scale=\"{}\"", escape_xml(&e.horizontal_scale))
            } else { String::new() };
            let vs_attr = if !e.vertical_scale.is_empty() {
                format!(" vertical-scale=\"{}\"", escape_xml(&e.vertical_scale))
            } else { String::new() };
            let kern_attr = if !e.kerning.is_empty() {
                format!(" jas:kerning-mode=\"{}\"", escape_xml(&e.kerning))
            } else { String::new() };
            // `text-anchor` rides the same trailing slot as the kerning mode:
            // both are emitted only when set, so a file without either is
            // byte-identical to what this writer produced before.
            let kern_attr = if e.text_anchor.is_empty() {
                kern_attr
            } else {
                format!(" text-anchor=\"{}\"{}", escape_xml(&e.text_anchor), kern_attr)
            };
            let svg_y = e.y + e.font_size * 0.8;
            let is_flat = e.tspans.len() == 1 && e.tspans[0].has_no_overrides();
            let mut placed = lines::place(e, svg_y);
            let mut words = |t: &crate::geometry::tspan::Tspan| placed.as_mut().map_or_else(|| escape_xml(&t.content), |p| p.write(&t.content));
            let parent_translucent = has_fill_opacity(&e.fill);
            // A flat text has no tspan of its own (TSPAN.md SVG serialization).
            let body = if is_flat {
                words(&e.tspans[0])
            } else {
                join_ranges(&e.text_decoration, &e.tspans, |t| { let w = words(t); tspan_svg_around(t, &w, parent_translucent, e.stroke.as_ref()) })
            };
            // Spaces a reader would fold are kept by saying so.
            let mut space_attr = String::new();
            if !is_flat || placed.is_some() || folds(&e.content()) { space_attr.push_str(" xml:space=\"preserve\""); }
            if placed.is_some() { space_attr.push_str(&format!(" {}=\"placed\"", lines::MARK)); }
            format!(
                "{}<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\"{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}>{}</text>\n",
                indent,
                fmt(px(e.x)), fmt(px(svg_y)),
                escape_xml(&family_to_css(&e.font_family)), fmt(px(e.font_size)),
                fw_attr, fst_attr, td_attr, tt_attr, fv_attr, bs_attr,
                lh_attr, ls_attr, lang_attr, aa_attr,
                rotate_attr, hs_attr, vs_attr, kern_attr,
                area_attrs,
                fill_attrs(&e.fill), stroke_attrs(&e.stroke),
                common_attrs(&e.common),
                space_attr, body,
            )
        }
        Element::TextPath(e) => {
            let offset_pct = fmt(e.start_offset * 100.0);
            let offset_attr = if e.start_offset.abs() > 1e-12 && offset_pct != "0" && offset_pct != "-0" {
                format!(" startOffset=\"{offset_pct}%\"")
            } else { String::new() };
            let fw_attr = if e.font_weight != "normal" {
                format!(" font-weight=\"{}\"", escape_xml(&e.font_weight))
            } else { String::new() };
            let fst_attr = if e.font_style != "normal" {
                format!(" font-style=\"{}\"", escape_xml(&e.font_style))
            } else { String::new() };
            let td_attr = if e.text_decoration != "none" && !e.text_decoration.is_empty()
                && !says_line_in_ranges(&e.text_decoration, &e.tspans) {
                format!(" text-decoration=\"{}\"", escape_xml(&e.text_decoration))
            } else { String::new() };
            let tt_attr = if !e.text_transform.is_empty() {
                format!(" text-transform=\"{}\"", escape_xml(&e.text_transform))
            } else { String::new() };
            let fv_attr = if !e.font_variant.is_empty() {
                format!(" font-variant=\"{}\"", escape_xml(&e.font_variant))
            } else { String::new() };
            let bs_attr = if !e.baseline_shift.is_empty() {
                format!(" baseline-shift=\"{}\"", escape_xml(&e.baseline_shift))
            } else { String::new() };
            let lh_attr = if !e.line_height.is_empty() {
                format!(" line-height=\"{}\"", escape_xml(&e.line_height))
            } else { String::new() };
            let ls_attr = if !e.letter_spacing.is_empty() {
                format!(" letter-spacing=\"{}\"", escape_xml(&e.letter_spacing))
            } else { String::new() };
            let lang_attr = if !e.xml_lang.is_empty() {
                format!(" xml:lang=\"{}\"", escape_xml(&e.xml_lang))
            } else { String::new() };
            let aa_attr = if !e.aa_mode.is_empty() {
                format!(" jas:aa-mode=\"{}\"", escape_xml(&e.aa_mode))
            } else { String::new() };
            let rotate_attr = if !e.rotate.is_empty() {
                format!(" rotate=\"{}\"", escape_xml(&e.rotate))
            } else { String::new() };
            let hs_attr = if !e.horizontal_scale.is_empty() {
                format!(" horizontal-scale=\"{}\"", escape_xml(&e.horizontal_scale))
            } else { String::new() };
            let vs_attr = if !e.vertical_scale.is_empty() {
                format!(" vertical-scale=\"{}\"", escape_xml(&e.vertical_scale))
            } else { String::new() };
            let kern_attr = if !e.kerning.is_empty() {
                format!(" jas:kerning-mode=\"{}\"", escape_xml(&e.kerning))
            } else { String::new() };
            let kern_attr = if e.text_anchor.is_empty() {
                kern_attr
            } else {
                format!(" text-anchor=\"{}\"{}", escape_xml(&e.text_anchor), kern_attr)
            };
            let parent_translucent = has_fill_opacity(&e.fill);
            let is_flat = e.tspans.len() == 1 && e.tspans[0].has_no_overrides();
            let (space_attr, body) = if is_flat {
                let text = e.content();
                let sp = if folds(&text) { " xml:space=\"preserve\"".to_string() } else { String::new() };
                (sp, escape_xml(&text))
            } else {
                (
                    " xml:space=\"preserve\"".to_string(),
                    join_ranges(&e.text_decoration, &e.tspans, |t| tspan_svg_in(t, parent_translucent, e.stroke.as_ref())),
                )
            };
            format!(
                "{}<text{}{} font-family=\"{}\" font-size=\"{}\"{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}><textPath path=\"{}\"{}{}>{}</textPath></text>\n",
                indent,
                fill_attrs(&e.fill), stroke_attrs(&e.stroke),
                escape_xml(&family_to_css(&e.font_family)), fmt(px(e.font_size)),
                fw_attr, fst_attr, td_attr, tt_attr, fv_attr, bs_attr,
                lh_attr, ls_attr, lang_attr, aa_attr,
                rotate_attr, hs_attr, vs_attr, kern_attr,
                common_attrs(&e.common),
                path_data(&e.d), offset_attr, space_attr,
                body,
            )
        }
        Element::Layer(e) => {
            // inkscape:groupmode="layer" lets the parser distinguish
            // a Layer from a named Group (both carry inkscape:label).
            let mut lines = vec![format!(
                "{}<g inkscape:groupmode=\"layer\"{}{}{}{}{}{}>",
                indent, id_lock_attrs(&e.common.id, e.common.locked), name_attr(&e.common.name),
                opacity_attr(e.common.opacity), transform_attr(&e.common.transform),
                container_blend_attrs(e.isolated_blending, e.knockout_group),
                layer_color_attr(&e.color),
            )];
            let child_indent = format!("{}  ", indent);
            for child in &e.children {
                lines.push(element_svg(child, &child_indent));
            }
            lines.push(format!("{}</g>", indent));
            lines.join("\n")
        }
        Element::Group(e) => {
            let mut lines = vec![format!(
                "{}<g{}{}{}{}{}>",
                indent, id_lock_attrs(&e.common.id, e.common.locked), name_attr(&e.common.name),
                opacity_attr(e.common.opacity), transform_attr(&e.common.transform),
                container_blend_attrs(e.isolated_blending, e.knockout_group),
            )];
            let child_indent = format!("{}  ", indent);
            for child in &e.children {
                lines.push(element_svg(child, &child_indent));
            }
            lines.push(format!("{}</g>", indent));
            lines.join("\n")
        }
        // Live elements (phase 1): emit as a group of operands so SVG
        // export remains lossless-ish. Phase 2 will replace this with
        // the evaluated geometry once the boolean pipeline is wired.
        Element::Live(v) => match v {
            crate::geometry::live::LiveVariant::CompoundShape(cs) => {
                let op = match cs.operation {
                    crate::geometry::live::CompoundOperation::Union => "union",
                    crate::geometry::live::CompoundOperation::SubtractFront => "subtract_front",
                    crate::geometry::live::CompoundOperation::Intersection => "intersection",
                    crate::geometry::live::CompoundOperation::Exclude => "exclude",
                };
                // The wrapper's own paint (BOOLEAN.md: a compound "carries
                // paint of its own on the wrapper"). Written only when present,
                // so an unpainted compound's markup is unchanged.
                let mut paint = String::new();
                if cs.fill.is_some() { paint.push_str(&fill_attrs(&cs.fill)); }
                if cs.stroke.is_some() { paint.push_str(&stroke_attrs(&cs.stroke)); }
                let mut lines = vec![format!(
                    "{}<g data-jas-live=\"compound_shape\" data-jas-operation=\"{}\" data-jas-schema=\"{}\"{}{}>",
                    indent,
                    op,
                    crate::geometry::live::COMPOUND_SCHEMA,
                    paint,
                    common_attrs(&cs.common),
                )];
                let child_indent = format!("{}  ", indent);
                for child in &cs.operands {
                    lines.push(element_svg(child, &child_indent));
                }
                lines.push(format!("{}</g>", indent));
                lines.join("\n")
            }
            crate::geometry::live::LiveVariant::Reference(r) => {
                // A reference is native SVG <use href="#id"> (Phase 2). Its own
                // id/opacity/transform ride the common attrs; the target is the
                // href. Any <use> imports back as a live reference (F-svg-use).
                //
                // Symbols P4 (SYMBOLS.md §4 / Fork F2): the instance `transform`
                // field is distinct from common.transform (which rides the
                // <use transform=...> attr via common_attrs_no_name). It is
                // emitted as data-jas-instance-transform in the same matrix
                // format as transform_attr, and ONLY when set so existing <use>
                // fixtures stay byte-identical.
                if let Some(copy) = kept::painted_copy(r, &common_attrs(&r.common), indent) {
                    return copy;
                }
                let inst_xform = match &r.transform {
                    None => String::new(),
                    Some(t) => format!(
                        " data-jas-instance-transform=\"{}\"", matrix_value(t)
                    ),
                };
                format!(
                    "{}<use href=\"{}\"{}{}/>",
                    indent,
                    link_to(&r.target.0),
                    common_attrs(&r.common),
                    inst_xform,
                )
            }
            crate::geometry::live::LiveVariant::Recorded(rec) => {
                kept::recorded(rec, &common_attrs(&rec.common), indent)
            }
            crate::geometry::live::LiveVariant::Generated(ge) => {
                kept::generated(ge, &common_attrs(&ge.common), indent)
            }
            crate::geometry::live::LiveVariant::Transformed(t) => {
                if !t.scale_strokes {
                    // Row 594: Scale Strokes OFF writes the drawn (mapped)
                    // geometry for foreign viewers with ONLY `t.common.transform`
                    // (W) on `<g>` (never M), and keeps `t.child` hidden in
                    // `<g display="none" data-jas-transformed-source="true">`.
                    return kept::transformed_off(t, &common_attrs(&t.common), indent);
                }
                // Scale Strokes ON exports as a data-jas-live group around its
                // child, with W·M as a standard `transform`, so a foreign
                // viewer draws ON exactly. `data-jas-matrix` (M) and
                // `data-jas-own-transform` (W, when set) carry the split.
                let child_indent = format!("{}  ", indent);
                let outer = match t.common.transform {
                    Some(c) => c.multiply(&t.matrix),
                    None => t.matrix,
                };
                let own = match &t.common.transform {
                    Some(w) => format!(" data-jas-own-transform=\"{}\"", matrix_value(w)),
                    None => String::new(),
                };
                let common = CommonProps { transform: Some(outer), ..t.common.clone() };
                format!(
                    "{}<g data-jas-live=\"transformed\" data-jas-scale-strokes=\"true\" data-jas-matrix=\"{}\"{}{}>\n{}\n{}</g>",
                    indent,
                    matrix_value(&t.matrix),
                    own,
                    common_attrs(&common),
                    element_svg(&t.child, &child_indent),
                    indent,
                )
            }
        },
    }
}

const INKSCAPE_NS: &str = "http://www.inkscape.org/namespaces/inkscape";
const SODIPODI_NS: &str = "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd";
const SODIPODI_LEGACY_NS: &str = "http://sodipodi.sourceforge.net/DTD/sodipodi-0.0.dtd";
const JAS_NS: &str = "urn:jas:1";
const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";
pub(super) const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
pub(super) const XLINK_HREF_ATTR: &str = "{http://www.w3.org/1999/xlink}href";

/// Return `href` or canonical XLink `href` (namespace URI
/// `http://www.w3.org/1999/xlink`), with unprefixed `href` taking precedence
/// even when empty (SVG 2 / row 798 / rows 869, 882 MED-3).
pub(super) fn svg_href_in(attrs: &HashMap<String, String>) -> Option<&str> {
    attrs
        .get("href")
        .or_else(|| attrs.get(XLINK_HREF_ATTR))
        .map(String::as_str)
}

/// Whether every element under `root` keeps the rules of XML Namespaces 1.0
/// (row 892): no prefix is bound to the empty name, `xml` and `xmlns` and
/// their two names belong to each other alone, no element has the prefix
/// `xmlns`, and no element gives one attribute twice under two prefixes (an
/// undeclared prefix has the name it would be mended to, row 860).
///
/// On the way an XLink `href`, whatever its prefix, is renamed to
/// `XLINK_HREF_ATTR`, so that every reader asks for it by its namespace and
/// it survives a copy of the tree (rows 869, 882 MED-3).
fn validate_namespaces_and_resolve_xlink(root: &mut XmlNode) -> bool {
    let mut stack: Vec<(&mut XmlNode, XmlNsMap)> = vec![(root, XmlNsMap::default())];
    while let Some((node, above)) = stack.pop() {
        if node.tag.starts_with("xmlns:") {
            return false;
        }
        for (k, v) in &node.attrs {
            let reserved = v == XML_NS || v == XMLNS_NS;
            let ok = match k.split_once(':') {
                None => k != "xmlns" || !reserved,
                Some(("xmlns", "xml")) => v == XML_NS,
                Some(("xmlns", pfx)) => pfx != "xmlns" && !v.is_empty() && !reserved,
                Some(_) => true,
            };
            if !ok {
                return false;
            }
        }
        let ns_map = xml_ns_inside(node, &above);
        let mut names: Vec<(std::borrow::Cow<'_, str>, &str)> = Vec::new();
        let mut xlink_href: Option<String> = None;
        for k in node.attrs.keys() {
            let Some((pfx, local)) = k.split_once(':') else { continue };
            let ns = match pfx {
                "xmlns" | "xml" => continue,
                _ => match ns_map.get(pfx) {
                    Some(uri) => std::borrow::Cow::Borrowed(uri.as_str()),
                    None => std::borrow::Cow::Owned(undeclared_prefix_uri(pfx)),
                },
            };
            if local == "href" && ns == XLINK_NS {
                xlink_href = Some(k.clone());
            }
            names.push((ns, local));
        }
        names.sort_unstable();
        if names.windows(2).any(|w| w[0] == w[1]) {
            return false;
        }
        if let Some(v) = xlink_href.and_then(|k| node.attrs.remove(&k)) {
            node.attrs.insert(XLINK_HREF_ATTR.to_string(), v);
        }
        for c in &mut node.children {
            stack.push((c, std::rc::Rc::clone(&ns_map)));
        }
    }
    true
}

fn q_pt(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    fmt(px(v)).parse::<f64>().unwrap_or(px(v)) * PX_TO_PT
}

fn q_transform(t: Option<Transform>) -> Option<Transform> {
    t.map(|m| Transform { e: q_pt(m.e), f: q_pt(m.f), ..m })
}

fn q_stroke(s: Option<Stroke>) -> Option<Stroke> {
    s.map(|mut st| {
        st.width = q_pt(st.width);
        st
    })
}

fn q_path_cmds(cmds: &[PathCommand]) -> Vec<PathCommand> {
    cmds.iter()
        .map(|c| match *c {
            PathCommand::MoveTo { x, y } => PathCommand::MoveTo { x: q_pt(x), y: q_pt(y) },
            PathCommand::LineTo { x, y } => PathCommand::LineTo { x: q_pt(x), y: q_pt(y) },
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => PathCommand::CurveTo {
                x1: q_pt(x1), y1: q_pt(y1), x2: q_pt(x2), y2: q_pt(y2), x: q_pt(x), y: q_pt(y),
            },
            PathCommand::SmoothCurveTo { x2, y2, x, y } => PathCommand::SmoothCurveTo {
                x2: q_pt(x2), y2: q_pt(y2), x: q_pt(x), y: q_pt(y),
            },
            PathCommand::QuadTo { x1, y1, x, y } => PathCommand::QuadTo {
                x1: q_pt(x1), y1: q_pt(y1), x: q_pt(x), y: q_pt(y),
            },
            PathCommand::SmoothQuadTo { x, y } => PathCommand::SmoothQuadTo { x: q_pt(x), y: q_pt(y) },
            PathCommand::ArcTo { rx, ry, x_rotation, large_arc, sweep, x, y } => PathCommand::ArcTo {
                rx: q_pt(rx),
                ry: q_pt(ry),
                x_rotation: if x_rotation.is_finite() {
                    fmt(x_rotation).parse::<f64>().unwrap_or(x_rotation)
                } else {
                    x_rotation
                },
                large_arc,
                sweep,
                x: q_pt(x),
                y: q_pt(y),
            },
            PathCommand::ClosePath => PathCommand::ClosePath,
        })
        .collect()
}

fn quantize_elem_for_svg_bounds(root: &Element) -> Element {
    enum Frame<'a> {
        Visit(&'a Element),
        RebuildGroup(&'a GroupElem, usize),
        RebuildLayer(&'a LayerElem, usize),
        RebuildCompound(&'a crate::geometry::live::CompoundShape, usize),
        RebuildTransformed(&'a crate::geometry::live::TransformedElem),
    }
    let mut stack = vec![Frame::Visit(root)];
    let mut done: Vec<Element> = Vec::new();
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Visit(el) => match el {
                Element::Line(e) => {
                    let mut c = e.clone();
                    c.x1 = q_pt(c.x1);
                    c.y1 = q_pt(c.y1);
                    c.x2 = q_pt(c.x2);
                    c.y2 = q_pt(c.y2);
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::Line(c));
                }
                Element::Rect(e) => {
                    let mut c = e.clone();
                    c.x = q_pt(c.x);
                    c.y = q_pt(c.y);
                    c.width = q_pt(c.width);
                    c.height = q_pt(c.height);
                    c.rx = q_pt(c.rx);
                    c.ry = q_pt(c.ry);
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::Rect(c));
                }
                Element::Ellipse(e) => {
                    let mut c = e.clone();
                    c.cx = q_pt(c.cx);
                    c.cy = q_pt(c.cy);
                    c.rx = q_pt(c.rx);
                    c.ry = q_pt(c.ry);
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::Ellipse(c));
                }
                Element::Polyline(e) => {
                    let mut c = e.clone();
                    c.points = c.points.iter().map(|&(x, y)| (q_pt(x), q_pt(y))).collect();
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::Polyline(c));
                }
                Element::Polygon(e) => {
                    let mut c = e.clone();
                    c.points = c.points.iter().map(|&(x, y)| (q_pt(x), q_pt(y))).collect();
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::Polygon(c));
                }
                Element::Path(e) => {
                    let mut c = e.clone();
                    c.d = q_path_cmds(&c.d);
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::Path(c));
                }
                Element::Text(e) => {
                    let mut c = e.clone();
                    let q_fs = q_pt(c.font_size);
                    let q_y = q_pt(c.y + c.font_size * 0.8) - q_fs * 0.8;
                    c.x = q_pt(c.x);
                    c.y = q_y;
                    c.font_size = q_fs;
                    c.width = q_pt(c.width);
                    for ts in &mut c.tspans {
                        ts.font_size = ts.font_size.map(q_pt);
                    }
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::Text(c));
                }
                Element::TextPath(e) => {
                    let mut c = e.clone();
                    c.d = q_path_cmds(&c.d);
                    c.font_size = q_pt(c.font_size);
                    for ts in &mut c.tspans {
                        ts.font_size = ts.font_size.map(q_pt);
                    }
                    c.stroke = q_stroke(c.stroke);
                    c.common.transform = q_transform(c.common.transform);
                    done.push(Element::TextPath(c));
                }
                Element::Group(g) => {
                    stack.push(Frame::RebuildGroup(g, g.children.len()));
                    for ch in g.children.iter().rev() {
                        stack.push(Frame::Visit(ch));
                    }
                }
                Element::Layer(l) => {
                    stack.push(Frame::RebuildLayer(l, l.children.len()));
                    for ch in l.children.iter().rev() {
                        stack.push(Frame::Visit(ch));
                    }
                }
                Element::Live(lv) => match lv {
                    crate::geometry::live::LiveVariant::CompoundShape(cs) => {
                        stack.push(Frame::RebuildCompound(cs, cs.operands.len()));
                        for op in cs.operands.iter().rev() {
                            stack.push(Frame::Visit(op));
                        }
                    }
                    crate::geometry::live::LiveVariant::Transformed(t) => {
                        stack.push(Frame::RebuildTransformed(t));
                        stack.push(Frame::Visit(&t.child));
                    }
                    crate::geometry::live::LiveVariant::Reference(r) => {
                        let mut c = r.clone();
                        c.common.transform = q_transform(c.common.transform);
                        c.transform = q_transform(c.transform);
                        done.push(Element::Live(crate::geometry::live::LiveVariant::Reference(c)));
                    }
                    crate::geometry::live::LiveVariant::Recorded(r) => {
                        let mut c = r.clone();
                        c.common.transform = q_transform(c.common.transform);
                        done.push(Element::Live(crate::geometry::live::LiveVariant::Recorded(c)));
                    }
                    crate::geometry::live::LiveVariant::Generated(g) => {
                        let mut c = g.clone();
                        c.common.transform = q_transform(c.common.transform);
                        done.push(Element::Live(crate::geometry::live::LiveVariant::Generated(c)));
                    }
                },
            },
            Frame::RebuildGroup(g, n) => {
                let start = done.len() - n;
                let children: Vec<std::rc::Rc<Element>> =
                    done.drain(start..).map(std::rc::Rc::new).collect();
                let mut c = g.clone();
                c.children = children;
                c.common.transform = q_transform(c.common.transform);
                done.push(Element::Group(c));
            }
            Frame::RebuildLayer(l, n) => {
                let start = done.len() - n;
                let children: Vec<std::rc::Rc<Element>> =
                    done.drain(start..).map(std::rc::Rc::new).collect();
                let mut c = l.clone();
                c.children = children;
                c.common.transform = q_transform(c.common.transform);
                done.push(Element::Layer(c));
            }
            Frame::RebuildCompound(cs, n) => {
                let start = done.len() - n;
                let operands: Vec<std::rc::Rc<Element>> =
                    done.drain(start..).map(std::rc::Rc::new).collect();
                let mut c = cs.clone();
                c.operands = operands;
                c.common.transform = q_transform(c.common.transform);
                done.push(Element::Live(crate::geometry::live::LiveVariant::CompoundShape(c)));
            }
            Frame::RebuildTransformed(t) => {
                let child = done.pop().unwrap();
                let mut c = t.clone();
                c.child = std::rc::Rc::new(child);
                c.matrix = Transform { e: q_pt(c.matrix.e), f: q_pt(c.matrix.f), ..c.matrix };
                c.common.transform = q_transform(c.common.transform);
                done.push(Element::Live(crate::geometry::live::LiveVariant::Transformed(c)));
            }
        }
    }
    done.pop().unwrap()
}

fn quantize_doc_for_svg_bounds(doc: &Document) -> Document {
    let mut out = doc.clone();
    out.layers = doc.layers.iter().map(quantize_elem_for_svg_bounds).collect();
    if !doc.symbols.is_empty() {
        out.symbols = doc.symbols.iter().map(quantize_elem_for_svg_bounds).collect();
    }
    out
}

/// Convert a Document to an SVG string.
pub fn document_to_svg(doc: &Document) -> String {
    use crate::document::document_setup::DocumentSetup;
    use crate::document::print_preferences::PrintPreferences;

    let _originals = kept::OriginalsScope::enter(doc);

    let (bx, by, bw, bh) = quantize_doc_for_svg_bounds(doc).bounds();
    let vb = format!(
        "{} {} {} {}",
        fmt(px(bx)), fmt(px(by)), fmt(px(bw)), fmt(px(bh))
    );
    let mut lines = vec![
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>".to_string(),
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"{}\" xmlns:sodipodi=\"{}\" xmlns:jas=\"{}\" viewBox=\"{}\" width=\"{}\" height=\"{}\">",
            INKSCAPE_NS, SODIPODI_NS, JAS_NS, vb, fmt(px(bw)), fmt(px(bh))
        ),
    ];
    // Artboard persistence: SVG itself has no artboards concept, so
    // we use Inkscape's <sodipodi:namedview> + <inkscape:page>
    // convention. Renders correctly in Inkscape (their "pages" are
    // our artboards) and lets us round-trip artboard geometry +
    // names + ids without losing data on save/reopen. The same
    // namedview also hosts <jas:document-setup> /
    // <jas:print-preferences> when those differ from defaults
    // (PRINT.md §Phase 2).
    let setup_default = doc.document_setup == DocumentSetup::default();
    let prefs_default = doc.print_preferences == PrintPreferences::default();
    let want_namedview =
        !doc.artboards.is_empty() || !setup_default || !prefs_default || !artboard_options_attrs(&doc.artboard_options).is_empty();
    if want_namedview {
        lines.push(format!("  <sodipodi:namedview id=\"namedview1\"{}>", artboard_options_attrs(&doc.artboard_options)));
        for ab in &doc.artboards {
            lines.push(format!(
                "    <inkscape:page x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" id=\"{}\" inkscape:label=\"{}\"{}/>",
                fmt(px(ab.x)), fmt(px(ab.y)),
                fmt(px(ab.width)), fmt(px(ab.height)),
                escape_xml(&ab.id),
                escape_xml(&ab.name),
                artboard_attrs(ab),
            ));
        }
        if !setup_default {
            lines.push(document_setup_to_xml(&doc.document_setup, "    "));
        }
        if !prefs_default {
            lines.push(print_preferences_to_xml(&doc.print_preferences, "    "));
        }
        lines.push("  </sodipodi:namedview>".to_string());
    }
    // Symbols (master store, SYMBOLS.md §5 / Fork S3): masters serialize
    // inside a single <defs> block (each as its normal element SVG, carrying
    // its id), placed before the layer content so the standard SVG
    // non-rendered-definition mechanism applies. Emitted only when the store
    // is non-empty (so existing fixtures stay byte-identical), sorted by id
    // (the §2 deterministic-order rule). Instances ride the existing
    // <use href="#id"> path in the layer tree. On import, <defs> children
    // become doc.symbols (see svg_to_document).
    let defs = ExportDefsScope::enter();
    if !doc.symbols.is_empty() {
        let mut sorted: Vec<&Element> = doc.symbols.iter().collect();
        sorted.sort_by(|a, b| {
            a.common().id.as_deref().unwrap_or("")
                .cmp(b.common().id.as_deref().unwrap_or(""))
        });
        lines.push("  <defs>".to_string());
        for master in sorted {
            lines.push(element_svg(master, "    "));
        }
        lines.push("  </defs>".to_string());
    }
    let at = lines.len();
    for layer in &doc.layers {
        lines.push(element_svg(layer, "  "));
    }
    // The standard gradients and <mask> defs the document referred to (I1b-2b,
    // row 607), written ahead of the layers. Empty for a plain document, so its
    // SVG is byte-identical to before.
    let exported_defs = defs.take();
    if !exported_defs.is_empty() {
        let mut block = vec!["  <defs>".to_string()];
        block.extend(exported_defs);
        block.push("  </defs>".to_string());
        lines.splice(at..at, block);
    }
    lines.push("</svg>".to_string());
    // The namespaces a document USES, as JasSwift's `documentToSvg` declares
    // them: `sodipodi` only with a namedview, `jas` with a namedview or any
    // ` jas:` attribute in the body (an undeclared prefix makes a strict XML
    // parser refuse the whole file). A plain document declares neither, so
    // the two writers' bytes agree (the copy-payload corpus pins it).
    let has_jas_attr = lines[2..].iter().any(|l| l.contains(" jas:"));
    if !want_namedview {
        lines[1] = lines[1].replacen(&format!(" xmlns:sodipodi=\"{}\"", SODIPODI_NS), "", 1);
        if !has_jas_attr {
            lines[1] = lines[1].replacen(&format!(" xmlns:jas=\"{}\"", JAS_NS), "", 1);
        }
    }
    lines.join("\n")
}

// ---------------------------------------------------------------------------
// SVG Import: simple XML parser (no external crate)
// ---------------------------------------------------------------------------

/// Minimal XML element for SVG parsing.
#[derive(Debug)]
struct XmlNode {
    tag: String,
    attrs: HashMap<String, String>,
    children: Vec<XmlNode>,
    text: String,
}

impl Clone for XmlNode {
    fn clone(&self) -> Self {
        struct Frame<'a> {
            tag: String,
            attrs: HashMap<String, String>,
            text: String,
            remaining: std::slice::Iter<'a, XmlNode>,
            children: Vec<XmlNode>,
        }
        let mut stack = vec![Frame {
            tag: self.tag.clone(),
            attrs: self.attrs.clone(),
            text: self.text.clone(),
            remaining: self.children.iter(),
            children: Vec::with_capacity(self.children.len()),
        }];
        while let Some(top) = stack.last_mut() {
            if let Some(c) = top.remaining.next() {
                stack.push(Frame {
                    tag: c.tag.clone(),
                    attrs: c.attrs.clone(),
                    text: c.text.clone(),
                    remaining: c.children.iter(),
                    children: Vec::with_capacity(c.children.len()),
                });
            } else {
                let done = stack.pop().unwrap();
                let built = XmlNode {
                    tag: done.tag,
                    attrs: done.attrs,
                    children: done.children,
                    text: done.text,
                };
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(built);
                } else {
                    return built;
                }
            }
        }
        unreachable!()
    }
}

impl Drop for XmlNode {
    fn drop(&mut self) {
        if self.children.is_empty() {
            return;
        }
        let mut stack = std::mem::take(&mut self.children);
        while let Some(mut node) = stack.pop() {
            stack.append(&mut node.children);
        }
    }
}

/// XML 1.0 §2.3 whitespace (`S ::= (#x20 | #x9 | #xD | #xA)+`).
const XML_WS: &[char] = &[' ', '\t', '\n', '\r'];

/// XML 1.0 §2.2 `Char` production.
fn is_xml_char(c: u32) -> bool {
    matches!(c, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
}

/// XML 1.0 §2.3 `NameStartChar` production.
fn is_xml_name_start(c: char) -> bool {
    c == ':'
        || c == '_'
        || c.is_ascii_alphabetic()
        || matches!(
            c as u32,
            0xC0..=0xD6
                | 0xD8..=0xF6
                | 0xF8..=0x2FF
                | 0x370..=0x37D
                | 0x37F..=0x1FFF
                | 0x200C..=0x200D
                | 0x2070..=0x218F
                | 0x2C00..=0x2FEF
                | 0x3001..=0xD7FF
                | 0xF900..=0xFDCF
                | 0xFDF0..=0xFFFD
                | 0x10000..=0xEFFFF
        )
}

/// XML 1.0 §2.3 `NameChar` production.
fn is_xml_name_char(c: char) -> bool {
    is_xml_name_start(c)
        || c == '-'
        || c == '.'
        || c.is_ascii_digit()
        || matches!(c as u32, 0xB7 | 0x0300..=0x036F | 0x203F..=0x2040)
}

/// Whether `s` is a valid non-empty XML Namespaces 1.0 `NCName` (`Name` with no `:`).
fn is_valid_xml_ncname(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c != ':' && is_xml_name_start(c))
        && chars.all(|c| c != ':' && is_xml_name_char(c))
}

/// Whether `s` is a valid XML Namespaces 1.0 `QName` (`NCName` or `NCName ':' NCName`).
fn is_valid_xml_qname(s: &str) -> bool {
    match s.split_once(':') {
        Some((prefix, local)) => is_valid_xml_ncname(prefix) && is_valid_xml_ncname(local),
        None => is_valid_xml_ncname(s),
    }
}

/// Whether what follows the root element is valid XML `Misc*` (whitespace,
/// comments, and processing instructions other than `xml`).
fn is_valid_epilog(mut rest: &str) -> bool {
    loop {
        rest = rest.trim_start_matches(XML_WS);
        if rest.is_empty() {
            return true;
        }
        if let Some(after) = rest.strip_prefix("<!--") {
            let Some(end) = after.find("-->") else { return false };
            let body = &after[..end];
            if body.contains("--") || body.ends_with('-') {
                return false;
            }
            rest = &after[end + 3..];
        } else if let Some(after) = rest.strip_prefix("<?") {
            let Some(end) = after.find("?>") else { return false };
            let body = &after[..end];
            let target_end = body.find(XML_WS).unwrap_or(body.len());
            let target = &body[..target_end];
            if !is_valid_xml_ncname(target) || target.eq_ignore_ascii_case("xml") {
                return false;
            }
            rest = &after[end + 2..];
        } else {
            return false;
        }
    }
}

/// Parse a minimal subset of XML sufficient for SVG import.
/// Enforces XML 1.0 well-formedness (unique attributes, matching end tags,
/// quoted values, valid entity/character references, no truncated tags or
/// trailing junk), plus comments, processing instructions and a DOCTYPE
/// whose own entities are put in place of their names.
fn parse_xml(input: &str) -> Option<XmlNode> {
    // A character no XML file can hold is left out: this app saved such files
    // itself until 2026-12-24, and the drawing around it is whole.
    let held: String;
    let input = if input.chars().all(|c| is_xml_char(c as u32)) { input } else {
        held = input.chars().filter(|&c| is_xml_char(c as u32)).collect();
        &held
    };
    // Every line end is one line feed (XML 1.0 §2.11).
    let one_line_end = input.contains('\r').then(|| input.replace("\r\n", "\n").replace('\r', "\n"));
    let mut entities: Vec<(String, String)> = Vec::new();
    let rest = after_prolog(one_line_end.as_deref().unwrap_or(input), &mut entities)?;
    if entities.is_empty() {
        let (mut root, trailing) = parse_xml_node(rest, false)?;
        if !is_valid_epilog(trailing) || !validate_namespaces_and_resolve_xlink(&mut root) {
            return None;
        }
        return Some(root);
    }
    let body = expand_entities(rest, &entities)?;
    let (mut root, trailing) = parse_xml_node(&body, false)?;
    if !is_valid_epilog(trailing) || !validate_namespaces_and_resolve_xlink(&mut root) {
        return None;
    }
    Some(root)
}

/// What follows the comments, instructions and DOCTYPE before a root.
fn after_prolog<'a>(input: &'a str, entities: &mut Vec<(String, String)>) -> Option<&'a str> {
    let mut rest = input.strip_prefix('\u{feff}').unwrap_or(input);
    let mut at_start = true;
    let mut seen_doctype = false;
    loop {
        let trimmed = rest.trim_start_matches(XML_WS);
        if trimmed.len() != rest.len() {
            at_start = false;
            rest = trimmed;
        }
        if let Some(after) = rest.strip_prefix("<!--") {
            let end = after.find("-->")?;
            let body = &after[..end];
            if body.contains("--") || body.ends_with('-') {
                return None;
            }
            rest = &after[end + 3..];
            at_start = false;
        } else if let Some(after) = rest.strip_prefix("<?") {
            let end = after.find("?>")?;
            let body = &after[..end];
            let target_end = body.find(XML_WS).unwrap_or(body.len());
            let target = &body[..target_end];
            if !is_valid_xml_ncname(target) {
                return None;
            }
            if target.eq_ignore_ascii_case("xml") && (!at_start || target != "xml") {
                return None;
            }
            rest = &after[end + 2..];
            at_start = false;
        } else if let Some(after_kw) = rest.strip_prefix("<!DOCTYPE") {
            if seen_doctype || !after_kw.starts_with(XML_WS) {
                return None;
            }
            seen_doctype = true;
            rest = parse_doctype(rest, entities)?;
            at_start = false;
        } else {
            return Some(rest);
        }
    }
}

/// Skip comments, instructions and `<!...>` declarations before the root element
/// without enforcing XML 1.0 prolog well-formedness (which `parse_xml` checks).
/// Used only by [`begins_an_svg`] so a clipboard payload with a malformed prolog
/// before `<svg>` still enters the SVG path and is refused with a notice rather
/// than pasted as raw markup text (row 862).
fn skip_prolog_lenient(input: &str) -> Option<&str> {
    let mut rest = input.strip_prefix('\u{feff}').unwrap_or(input);
    loop {
        rest = rest.trim_start_matches(XML_WS);
        if let Some(after) = rest.strip_prefix("<!--") {
            let end = after.find("-->")?;
            rest = &after[end + 3..];
        } else if let Some(after) = rest.strip_prefix("<?") {
            let end = after.find("?>")?;
            rest = &after[end + 2..];
        } else if let Some(after) = rest.strip_prefix("<!") {
            let mut r = after;
            let mut inside = false;
            loop {
                let at = r.find(['"', '\'', '<', '>', '[', ']'])?;
                let here = &r[at..];
                r = &here[1..];
                match here.as_bytes()[0] {
                    q @ (b'"' | b'\'') => r = &r[r.find(q as char)? + 1..],
                    b'[' => inside = true,
                    b']' => inside = false,
                    b'>' if !inside => {
                        rest = r;
                        break;
                    }
                    b'<' => {
                        if let Some(c) = here.strip_prefix("<!--") {
                            r = &c[c.find("-->")? + 3..];
                        }
                    }
                    _ => {}
                }
            }
        } else {
            return Some(rest);
        }
    }
}

/// Whether the first element of `text` is an `<svg>`, whatever a program puts
/// before it. A web page is not one, whatever it holds.
pub fn begins_an_svg(text: &str) -> bool {
    skip_prolog_lenient(text).and_then(|rest| parse_tag_name(rest.strip_prefix('<')?))
        .is_some_and(|(tag, _)| strip_ns(&tag) == "svg")
}

/// Skip `<!DOCTYPE ... [ ... ]>`, keeping each `<!ENTITY name "value">` of its
/// internal subset. A quoted `>` or `]`, and one in a comment, ends nothing.
fn parse_doctype<'a>(input: &'a str, entities: &mut Vec<(String, String)>) -> Option<&'a str> {
    let mut rest = &input[2..];
    let mut inside = false;
    loop {
        let at = rest.find(['"', '\'', '<', '>', '[', ']'])?;
        let here = &rest[at..];
        rest = &here[1..];
        match here.as_bytes()[0] {
            q @ (b'"' | b'\'') => rest = &rest[rest.find(q as char)? + 1..],
            b'[' => inside = true,
            b']' => inside = false,
            b'>' if !inside => return Some(rest),
            b'<' => {
                if let Some(after) = here.strip_prefix("<!--") {
                    let end = after.find("-->")?;
                    let body = &after[..end];
                    if body.contains("--") || body.ends_with('-') {
                        return None;
                    }
                    rest = &after[end + 3..];
                } else if let Some(after) = here.strip_prefix("<!ENTITY") {
                    let after = after.trim_start_matches(XML_WS);
                    let end = after.find(|c: char| c.is_ascii_whitespace())?;
                    let value = after[end..].trim_start_matches(XML_WS);
                    // A parameter entity (`%`) and an external one (`SYSTEM`)
                    // put nothing in the document.
                    if let Some(q) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                        let close = value[1..].find(q)? + 1;
                        entities.push((after[..end].to_string(), value[1..close].to_string()));
                        rest = &value[close + 1..];
                    }
                }
            }
            _ => {}
        }
    }
}

/// `&name;` as the DOCTYPE defines it. An entity may use one defined before it.
/// `None` when the whole would grow past any drawing's size: a few lines can
/// ask for gigabytes.
fn expand_entities(body: &str, entities: &[(String, String)]) -> Option<String> {
    const ROOM: usize = 16 << 20;
    let put = |text: &str, known: &[(String, String)]| -> Option<String> {
        let mut out = text.to_string();
        for (name, value) in known {
            let needle = format!("&{name};");
            let times = out.matches(&needle).count();
            if times.checked_mul(value.len())? > ROOM { return None; }
            if times > 0 { out = out.replace(&needle, value); }
        }
        Some(out)
    };
    let mut known: Vec<(String, String)> = Vec::new();
    for (name, value) in entities {
        let value = put(value, &known)?;
        known.push((name.clone(), value));
    }
    put(body, &known)
}

/// One element, and what follows it. `in_text` inside a `<text>`, where the
/// spaces between elements are letters and the order of letters and elements
/// is the reading order: each piece of text there is also a child, tagged
/// [`foreign::TEXT`], in its place.
///
/// Iterative (explicit heap stack) so arbitrarily deep SVG trees (e.g. 10,000
/// nested `<g>` elements, row 615) parse without overflowing the call stack.
fn parse_xml_node(input: &str, initial_in_text: bool) -> Option<(XmlNode, &str)> {
    struct Frame {
        node: XmlNode,
        in_text: bool,
    }

    fn say(node: &mut XmlNode, in_text: bool, text: &str) {
        node.text.push_str(text);
        if !in_text || text.is_empty() {
            return;
        }
        match node.children.last_mut() {
            Some(last) if last.tag == foreign::TEXT => last.text.push_str(text),
            _ => node.children.push(XmlNode {
                tag: foreign::TEXT.to_string(),
                attrs: HashMap::new(),
                children: Vec::new(),
                text: text.to_string(),
            }),
        }
    }

    if !input.starts_with('<') {
        return None;
    }
    let (tag, after_tag) = parse_tag_name(&input[1..])?;
    let (attrs, mut rest, self_closing) = parse_attributes(after_tag)?;
    let root = XmlNode { tag, attrs, children: Vec::new(), text: String::new() };
    if self_closing {
        return Some((root, rest));
    }
    let root_in_text = initial_in_text || strip_ns(&root.tag) == "text";
    let mut stack = vec![Frame { node: root, in_text: root_in_text }];

    loop {
        let in_text = stack.last().unwrap().in_text;
        // Skip a run of only whitespace before a tag (indentation), but keep
        // it when text follows: it is the start of the text, and a tspan's
        // leading space is content (`<tspan> world</tspan>`). Trimming it
        // here made a range-styled word lose the space before it. Inside a
        // text it is kept always: the space between two tspans, or all of one,
        // is the space between two words.
        let trimmed = rest.trim_start_matches(XML_WS);
        if trimmed.is_empty() || (trimmed.starts_with('<') && !in_text) {
            rest = trimmed;
        }
        if rest.is_empty() {
            return None;
        }
        // Check for closing tag (XML 1.0 §3.1: `</Name S?>`, exact match)
        if let Some(after_slash) = rest.strip_prefix("</") {
            let pos = after_slash.find('>')?;
            let close_name = after_slash[..pos].trim_end_matches(XML_WS);
            let finished = stack.pop().unwrap().node;
            if close_name != finished.tag {
                return None;
            }
            rest = &after_slash[pos + 1..];
            if let Some(parent) = stack.last_mut() {
                parent.node.children.push(finished);
                continue;
            }
            return Some((finished, rest));
        }
        // Check for comment (XML 1.0 §2.5: no `--` or trailing `-` in body)
        if let Some(after) = rest.strip_prefix("<!--") {
            let pos = after.find("-->")?;
            let body = &after[..pos];
            if body.contains("--") || body.ends_with('-') {
                return None;
            }
            rest = &after[pos + 3..];
            continue;
        }
        // CDATA is character data, taken verbatim (no entity unescaping). A
        // `<style>` sheet commonly wraps itself in one; read as a child
        // element it failed to parse and ended the PARENT, so the rest of the
        // document imported as nothing at all.
        if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let pos = after.find("]]>")?;
            let top = stack.last_mut().unwrap();
            say(&mut top.node, top.in_text, &after[..pos]);
            rest = &after[pos + 3..];
            continue;
        }
        // A processing instruction says nothing to a drawing (XML 1.0 §2.6:
        // target must be a valid Name and not case-insensitively `xml`).
        if let Some(after) = rest.strip_prefix("<?") {
            let pos = after.find("?>")?;
            let body = &after[..pos];
            let target_end = body.find(XML_WS).unwrap_or(body.len());
            let target = &body[..target_end];
            if !is_valid_xml_ncname(target) || target.eq_ignore_ascii_case("xml") {
                return None;
            }
            rest = &after[pos + 2..];
            continue;
        }
        // Parse child element
        if rest.starts_with('<') {
            let (ctag, after_ctag) = parse_tag_name(&rest[1..])?;
            let (cattrs, after_cattrs, c_self_closing) = parse_attributes(after_ctag)?;
            let child = XmlNode { tag: ctag, attrs: cattrs, children: Vec::new(), text: String::new() };
            rest = after_cattrs;
            if c_self_closing {
                stack.last_mut().unwrap().node.children.push(child);
            } else {
                let c_in_text = in_text || strip_ns(&child.tag) == "text";
                stack.push(Frame { node: child, in_text: c_in_text });
            }
            continue;
        }
        // Text content (XML 1.0 §2.4: `]]>` forbidden in character data;
        // every `&` must be a valid entity or character reference)
        let end = rest.find('<').unwrap_or(rest.len());
        let raw_text = &rest[..end];
        if raw_text.contains("]]>") {
            return None;
        }
        let decoded = unescape_xml(raw_text)?;
        let top = stack.last_mut().unwrap();
        say(&mut top.node, top.in_text, &decoded);
        rest = &rest[end..];
    }
}

/// Maximum `<g>` nesting depth kept on SVG import (row 615).
/// Deeper groups are opened into their parent right after `parse_xml` so every
/// downstream pass (CSS, foreign settling, gradient collection, element parsing,
/// document walks, Canvas/PDF stacks, and recursive `Element` drop) never sees
/// more than 64 levels.
const MAX_GROUP_DEPTH: usize = 64;

/// Box-safety bound on total nodes cloned into `<defs>` when preserving `<use>`
/// target ids of opened deep groups (matches `foreign::USE_ROOM`).
const FLATTEN_USE_CLONE_LIMIT: usize = 100_000;

/// Inherited SVG presentation attributes carried from an opened `<g>` to kept
/// children that do not set the attribute themselves.
const FLATTEN_INHERITED_ATTRS: &[&str] = &[
    "fill", "fill-opacity", "fill-rule",
    "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
    "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset",
    "color",
    "font-family", "font-size", "font-weight", "font-style", "font-variant",
    "text-transform", "text-anchor", "text-decoration", "letter-spacing", "line-height",
    "dominant-baseline", "direction",
    "visibility",
];

fn is_non_visual_tag(tag: &str) -> bool {
    matches!(
        tag,
        "defs" | "style" | "title" | "desc" | "metadata" | "script" | "namedview"
            | "linearGradient" | "radialGradient" | "stop"
            | "clipPath" | "mask" | "filter" | "pattern" | "marker"
    )
}

#[derive(Clone, Copy, Debug, Default)]
struct FlattenOutcome {
    flattened: bool,
    dropped_clip: bool,
    dropped_mask: bool,
    dropped_filter: bool,
}

fn is_deep_container(local: &str, depth: usize, in_text: bool) -> bool {
    local == "g" || (!in_text && local == "a") || local == "switch" || (local == "svg" && depth > 0)
}

fn is_tier1_container_attrs(local: &str, attrs: &HashMap<String, String>) -> bool {
    match local {
        "g" | "switch" => attrs
            .keys()
            .all(|k| k == "transform" || k == "xmlns" || k.starts_with("xmlns:")),
        "a" => attrs.keys().all(|k| {
            k == "transform"
                || k == "href"
                || k == XLINK_HREF_ATTR
                || k == "target"
                || k == "xmlns"
                || k.starts_with("xmlns:")
        }),
        _ => false,
    }
}

fn attr_or_style_prop<'a>(
    attrs: &'a HashMap<String, String>,
    style_map: &'a Option<HashMap<String, String>>,
    name: &str,
) -> Option<&'a str> {
    if let Some(sm) = style_map {
        if let Some(v) = sm.get(name) {
            return Some(v.as_str());
        }
    }
    attrs.get(name).map(|s| s.as_str())
}

fn has_non_none_prop(
    attrs: &HashMap<String, String>,
    style_map: &Option<HashMap<String, String>>,
    name: &str,
) -> Option<String> {
    let raw = trim_svg_ws(attr_or_style_prop(attrs, style_map, name)?);
    if raw.is_empty() || raw.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(raw.to_string())
    }
}

/// Whether a drawing in a drawing is cut at its edges: unless it says `visible`,
/// or `auto`, which a browser draws whole too.
fn nested_svg_clips(attrs: &HashMap<String, String>, style_map: &Option<HashMap<String, String>>) -> bool {
    let ov = attr_or_style_prop(attrs, style_map, "overflow").map(trim_svg_ws);
    !ov.is_some_and(|v| v.eq_ignore_ascii_case("visible") || v.eq_ignore_ascii_case("auto"))
}

fn parse_inline_style_map(style: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for item in split_css_declarations(style) {
        let Some((k, v)) = item.split_once(':') else { continue };
        let k = trim_svg_ws(k).to_ascii_lowercase();
        let (v, _) = strip_top_level_important(trim_svg_ws(v));
        if !k.is_empty() && !v.is_empty() {
            map.insert(k, v.to_string());
        }
    }
    map
}

fn strip_style_prop(style: &str, prop: &str) -> String {
    let mut kept = Vec::new();
    for item in split_css_declarations(style) {
        let trimmed = trim_svg_ws(&item);
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, _)) = trimmed.split_once(':') {
            if trim_svg_ws(k).eq_ignore_ascii_case(prop) {
                continue;
            }
        }
        kept.push(trimmed.to_string());
    }
    kept.join("; ")
}

fn parse_flatten_opacity(s: &str) -> Option<f64> {
    parse_svg_number_or_pct(s).map(|v| v.clamp(0.0, 1.0))
}

fn has_deep_group(root: &XmlNode) -> bool {
    let mut stack: Vec<(&XmlNode, usize, bool)> = vec![(root, 0, false)];
    while let Some((node, depth, in_text)) = stack.pop() {
        let local = strip_ns(&node.tag);
        if depth > MAX_GROUP_DEPTH && is_deep_container(local, depth, in_text) {
            return true;
        }
        let child_in_text = in_text || local == "text";
        for child in &node.children {
            stack.push((child, depth + 1, child_in_text));
        }
    }
    false
}

/// Flatten container elements (`<g>`, `<a>`, `<switch>`, nested `<svg>`) nested
/// deeper than [`MAX_GROUP_DEPTH`] (64) (rows 615, 617, 618). Runs after
/// iterative CSS application so `class` rules are already materialized.
///
/// Priority:
/// 1. Open lossless Tier-1 containers (`<g>`/`<switch>` with `transform` alone,
///    `<a>` with hyperlink/`transform` alone) anywhere in a deep branch.
/// 2. Open unprotected containers (no `clip-path`, `mask`, `filter`, `class`,
///    and not a clipping nested `<svg>`) anywhere in a deep branch.
/// 3. Only if a branch still exceeds 64, open remaining containers from depth
///    65 downward (carrying `clip-path` onto a lone un-transformed child when
///    possible, otherwise flagging the dropped clip/mask/filter in the outcome).
pub(super) fn flatten_deep_groups(root: &mut XmlNode) -> FlattenOutcome {
    if !has_deep_group(root) {
        return FlattenOutcome::default();
    }

    struct FlatNode {
        tag: String,
        local: String,
        attrs: HashMap<String, String>,
        text: String,
        parent: Option<usize>,
        children: Vec<usize>,
        depth: usize,
        is_container: bool,
        is_tier1: bool,
        has_protected: bool,
        svg_vp_tf: Option<String>,
        svg_clips: bool,
        /// The size of its letters, NaN where only a `use` tells.
        font: f64,
        open: bool,
    }

    struct UndoOpened {
        transform_count: usize,
        pushed_attrs: Vec<&'static str>,
        prev_opacity: f64,
        had_display_none: bool,
        prev_clip_path: Option<String>,
    }

    struct Carry {
        transforms: Vec<String>,
        inherited: HashMap<&'static str, Vec<String>>,
        opacity: f64,
        display_none_depth: usize,
        clip_path: Option<String>,
    }

    impl Carry {
        fn new() -> Self {
            Self {
                transforms: Vec::new(),
                inherited: HashMap::new(),
                opacity: 1.0,
                display_none_depth: 0,
                clip_path: None,
            }
        }

        fn is_empty(&self) -> bool {
            self.transforms.is_empty()
                && self.inherited.values().all(|v| v.is_empty())
                && self.opacity >= 1.0
                && self.display_none_depth == 0
                && self.clip_path.is_none()
        }

        fn push_opened(
            &mut self,
            node: &FlatNode,
            nodes: &[FlatNode],
            root_font: f64,
            root_vw: f64,
            root_vh: f64,
            outcome: &mut FlattenOutcome,
        ) -> UndoOpened {
            let attrs = &node.attrs;
            let style_map = attrs.get("style").map(|s| parse_inline_style_map(s));

            let mut transform_count = 0usize;
            if let Some(t) = attrs.get("transform").map(|s| trim_svg_ws(s)).filter(|s| !s.is_empty()) {
                self.transforms.push(t.to_string());
                transform_count += 1;
            }
            if let Some(vp_tf) = &node.svg_vp_tf {
                self.transforms.push(vp_tf.clone());
                transform_count += 1;
            }

            let mut pushed_attrs = Vec::new();
            for &attr in FLATTEN_INHERITED_ATTRS {
                if let Some(v) = attr_or_style_prop(attrs, &style_map, attr)
                    .map(trim_svg_ws)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("inherit"))
                {
                    self.inherited.entry(attr).or_default().push(foreign::carried(attr, v, node.font, root_font, root_vw, root_vh));
                    pushed_attrs.push(attr);
                }
            }

            let prev_opacity = self.opacity;
            if let Some(op_s) = attr_or_style_prop(attrs, &style_map, "opacity") {
                if let Some(op) = parse_flatten_opacity(op_s) {
                    // Multiplying opacity when opening a group is exact for a single child
                    // and not for siblings that lie over one another; the Row 552 notice covers it.
                    self.opacity *= op;
                }
            }

            let mut had_display_none = false;
            if attr_or_style_prop(attrs, &style_map, "display")
                .is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none"))
            {
                self.display_none_depth += 1;
                had_display_none = true;
            }

            if node.svg_clips {
                outcome.dropped_clip = true;
            }
            if has_non_none_prop(attrs, &style_map, "mask").is_some() {
                outcome.dropped_mask = true;
            }
            if has_non_none_prop(attrs, &style_map, "filter").is_some() {
                outcome.dropped_filter = true;
            }

            let prev_clip_path = self.clip_path.clone();
            let my_clip = has_non_none_prop(attrs, &style_map, "clip-path");
            let visual_children: Vec<usize> = node
                .children
                .iter()
                .copied()
                .filter(|&c| !is_non_visual_tag(&nodes[c].local))
                .collect();
            let has_own_tf = transform_count > 0;

            // If an outer opened group handed us a clip-path, check whether it
            // can still cross this opened group (same coordinate space & lone child).
            if let Some(outer_cp) = prev_clip_path.as_deref() {
                if has_own_tf || visual_children.len() != 1 {
                    outcome.dropped_clip = true;
                    self.clip_path = None;
                } else if let Some(mc) = my_clip.as_deref() {
                    if mc != outer_cp {
                        outcome.dropped_clip = true;
                        self.clip_path = None;
                    }
                }
            }

            if let Some(mc) = my_clip {
                if visual_children.len() == 1 {
                    let lone = &nodes[visual_children[0]];
                    let lone_has_tf = lone
                        .attrs
                        .get("transform")
                        .is_some_and(|s| !trim_svg_ws(s).is_empty())
                        || lone.svg_vp_tf.is_some();
                    if lone_has_tf {
                        outcome.dropped_clip = true;
                    } else if self.clip_path.is_none() {
                        self.clip_path = Some(mc);
                    }
                } else if !visual_children.is_empty() {
                    outcome.dropped_clip = true;
                }
            }

            UndoOpened {
                transform_count,
                pushed_attrs,
                prev_opacity,
                had_display_none,
                prev_clip_path,
            }
        }

        fn pop_opened(&mut self, undo: UndoOpened) {
            for _ in 0..undo.transform_count {
                self.transforms.pop();
            }
            for attr in undo.pushed_attrs {
                if let Some(v) = self.inherited.get_mut(attr) {
                    v.pop();
                }
            }
            self.opacity = undo.prev_opacity;
            if undo.had_display_none {
                self.display_none_depth = self.display_none_depth.saturating_sub(1);
            }
            self.clip_path = undo.prev_clip_path;
        }

        fn apply_to(&self, attrs: &mut HashMap<String, String>, font: f64, root_font: f64, root_vw: f64, root_vh: f64, outcome: &mut FlattenOutcome) {
            if self.is_empty() {
                return;
            }
            if self.inherited.get("font-size").is_some_and(|s| !s.is_empty()) {
                if let Some(own) = attrs.get_mut("font-size") {
                    *own = foreign::carried("font-size", own, font, root_font, root_vw, root_vh);
                }
            }
            let had_own_tf = attrs.get("transform").is_some_and(|s| !trim_svg_ws(s).is_empty());
            if !self.transforms.is_empty() {
                let mut combined = self.transforms.join(" ");
                if let Some(own) = attrs.get("transform").map(|s| trim_svg_ws(s)).filter(|s| !s.is_empty()) {
                    combined.push(' ');
                    combined.push_str(own);
                }
                attrs.insert("transform".to_string(), combined);
            }
            for (&attr, stack) in &self.inherited {
                if let Some(val) = stack.last() {
                    let missing_or_inherit = match attrs.get(attr) {
                        None => true,
                        Some(cur) => trim_svg_ws(cur).is_empty() || trim_svg_ws(cur).eq_ignore_ascii_case("inherit"),
                    };
                    if missing_or_inherit {
                        attrs.insert(attr.to_string(), val.clone());
                    }
                }
            }
            if self.display_none_depth > 0 {
                attrs.insert("display".to_string(), "none".to_string());
            }
            if self.opacity < 1.0 {
                let mut own_op = 1.0;
                let mut from_style = false;
                if let Some(style) = attrs.get("style") {
                    let sm = parse_inline_style_map(style);
                    if let Some(op_s) = sm.get("opacity") {
                        if let Some(v) = parse_flatten_opacity(op_s) {
                            own_op = v;
                            from_style = true;
                        }
                    }
                }
                if !from_style {
                    if let Some(op_s) = attrs.get("opacity") {
                        if let Some(v) = parse_flatten_opacity(op_s) {
                            own_op = v;
                        }
                    }
                } else if let Some(style) = attrs.get("style").cloned() {
                    let cleaned = strip_style_prop(&style, "opacity");
                    if cleaned.is_empty() {
                        attrs.remove("style");
                    } else {
                        attrs.insert("style".to_string(), cleaned);
                    }
                }
                // Multiplying opacity when opening a group is exact for a single child
                // and not for siblings that lie over one another; the Row 552 notice covers it.
                let combined = (self.opacity * own_op).clamp(0.0, 1.0);
                attrs.insert("opacity".to_string(), combined.to_string());
            }
            if let Some(cp) = &self.clip_path {
                let style_map = attrs.get("style").map(|s| parse_inline_style_map(s));
                let existing = has_non_none_prop(attrs, &style_map, "clip-path");
                if had_own_tf {
                    outcome.dropped_clip = true;
                } else if let Some(ex) = existing {
                    if ex != *cp {
                        outcome.dropped_clip = true;
                    }
                } else {
                    attrs.insert("clip-path".to_string(), cp.clone());
                }
            }
        }
    }

    // 1. Move XmlNode tree into flat pre-order arena (parent index < child index).
    let (init_vw, init_vh) = foreign::root_viewport_size(&root.attrs, 16.0);
    let root_font = foreign::own_size(&root.attrs, 16.0, 16.0, init_vw, init_vh);
    let (root_vw, root_vh) = foreign::root_viewport_size(&root.attrs, root_font);
    let root_vp = match foreign::view_box(root) {
        Some([_, _, w, h]) => (w, h),
        None => (
            root.attrs.get("width").and_then(|v| foreign::length_vp(v, 300.0, root_font, root_font, root_vw, root_vh, true)).unwrap_or(300.0),
            root.attrs.get("height").and_then(|v| foreign::length_vp(v, 150.0, root_font, root_font, root_vw, root_vh, true)).unwrap_or(150.0),
        ),
    };
    let owned_root = std::mem::replace(
        root,
        XmlNode { tag: String::new(), attrs: HashMap::new(), children: Vec::new(), text: String::new() },
    );
    let mut nodes: Vec<FlatNode> = Vec::new();
    let mut use_targets: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut extract_stack: Vec<(Option<usize>, XmlNode, usize, bool, f64, f64, f64)> =
        vec![(None, owned_root, 0, false, root_vp.0, root_vp.1, root_font)];
    while let Some((parent_idx, mut node, depth, in_text, vp_w, vp_h, mut font)) = extract_stack.pop() {
        let idx = nodes.len();
        if let Some(p) = parent_idx {
            nodes[p].children.push(idx);
        }
        let local = strip_ns(&node.tag).to_string();
        let is_container = is_deep_container(&local, depth, in_text);
        let style_map = node.attrs.get("style").map(|s| parse_inline_style_map(s));

        if depth > 0 {
            if matches!(local.as_str(), "defs" | "symbol") { font = f64::NAN; }
            font = foreign::own_size(&node.attrs, font, root_font, root_vw, root_vh);
        }
        let (svg_vp_tf, child_vp_w, child_vp_h, svg_clips) = if local == "svg" && depth > 0 {
            let known = if font.is_finite() { font } else { root_font };
            let (tf, cw, ch, _) = foreign::inner_svg_viewport(&node.attrs, vp_w, vp_h, known, root_font, root_vw, root_vh);
            (tf, cw, ch, nested_svg_clips(&node.attrs, &style_map))
        } else {
            (None, vp_w, vp_h, false)
        };

        let is_tier1 = is_container && is_tier1_container_attrs(&local, &node.attrs);
        let svg_needs_use_font = local == "svg" && depth > 0 && !font.is_finite();
        let has_protected = is_container
            && (has_non_none_prop(&node.attrs, &style_map, "clip-path").is_some()
                || has_non_none_prop(&node.attrs, &style_map, "mask").is_some()
                || has_non_none_prop(&node.attrs, &style_map, "filter").is_some()
                || node.attrs.get("class").is_some_and(|s| !trim_svg_ws(s).is_empty())
                || svg_clips
                || svg_needs_use_font);

        if local == "use" {
            if let Some(tid) = svg_href_in(&node.attrs).and_then(link_fragment_id) {
                use_targets.insert(tid);
            }
        }

        let mut children_nodes = std::mem::take(&mut node.children);
        // For <switch>, keep only the single chosen child (`first_drawn`) right
        // here so unchosen branches never inflate depth or get opened into it.
        if local == "switch" {
            if let Some(chosen_i) = foreign::first_drawn(&children_nodes) {
                let chosen = children_nodes.swap_remove(chosen_i);
                children_nodes.clear();
                children_nodes.push(chosen);
            } else {
                children_nodes.clear();
            }
        }
        let child_in_text = in_text || local == "text";
        let tag = std::mem::take(&mut node.tag);
        let attrs = std::mem::take(&mut node.attrs);
        let text = std::mem::take(&mut node.text);
        nodes.push(FlatNode {
            tag,
            local,
            attrs,
            text,
            parent: parent_idx,
            children: Vec::with_capacity(children_nodes.len()),
            depth,
            is_container,
            is_tier1,
            has_protected,
            svg_vp_tf,
            svg_clips,
            font,
            open: false,
        });
        for child in children_nodes.into_iter().rev() {
            extract_stack.push((Some(idx), child, depth + 1, child_in_text, child_vp_w, child_vp_h, font));
        }
    }

    let n = nodes.len();

    // 2. Pass 1 (Tier 1, bottom-up): open lossless containers anywhere in a deep
    //    branch first, stopping as soon as the branch drops to <= 64.
    let mut subtree_max = vec![0usize; n];
    for i in (0..n).rev() {
        let mut max_child = 0usize;
        for &c in &nodes[i].children {
            max_child = max_child.max(subtree_max[c]);
        }
        let m = if nodes[i].is_container { max_child.max(nodes[i].depth) } else { max_child };
        if nodes[i].is_tier1 && m > MAX_GROUP_DEPTH {
            nodes[i].open = true;
            subtree_max[i] = max_child.saturating_sub(1);
        } else {
            subtree_max[i] = m;
        }
    }

    // 3. Pass 2 (Tier 2, bottom-up): open unprotected containers (no clip-path,
    //    mask, filter, class, or nested-svg clip) anywhere in a deep branch.
    let mut kept_depth = vec![0usize; n];
    for i in 0..n {
        let child_depth = if nodes[i].open { kept_depth[i] } else { kept_depth[i] + 1 };
        for &c in &nodes[i].children {
            kept_depth[c] = child_depth;
        }
    }
    let mut subtree_max2 = vec![0usize; n];
    for i in (0..n).rev() {
        let mut max_child = 0usize;
        for &c in &nodes[i].children {
            max_child = max_child.max(subtree_max2[c]);
        }
        if nodes[i].open {
            subtree_max2[i] = max_child;
        } else {
            let m = if nodes[i].is_container { max_child.max(kept_depth[i]) } else { max_child };
            if nodes[i].is_container && !nodes[i].has_protected && m > MAX_GROUP_DEPTH {
                nodes[i].open = true;
                subtree_max2[i] = max_child.saturating_sub(1);
            } else {
                subtree_max2[i] = m;
            }
        }
    }

    // 4. Pass 3 (Tier 3, top-down): if any branch still exceeds 64, open
    //    remaining containers from depth 65 downward.
    for d in &mut kept_depth {
        *d = 0;
    }
    for i in 0..n {
        if !nodes[i].open && nodes[i].is_container && kept_depth[i] > MAX_GROUP_DEPTH {
            nodes[i].open = true;
        }
        let child_depth = if nodes[i].open { kept_depth[i] } else { kept_depth[i] + 1 };
        for &c in &nodes[i].children {
            kept_depth[c] = child_depth;
        }
    }

    let any_opened = nodes.iter().any(|nd| nd.open);
    if !any_opened {
        // Restore root without rewriting when pruning unchosen <switch> branches
        // already brought the depth under the cap.
    }

    // Helper: iteratively build a flattened XmlNode subtree rooted at `start_idx`
    // (treating `start_idx` itself as kept).
    fn build_flattened_subtree(
        nodes: &[FlatNode],
        root_font: f64,
        root_vw: f64,
        root_vh: f64,
        start_idx: usize,
        strip_descendant_ids: bool,
        budget: &mut usize,
        outcome: &mut FlattenOutcome,
    ) -> Option<XmlNode> {
        enum Step {
            Enter(usize),
            ExitKept { prev_carry: Carry },
            ExitOpened { undo: UndoOpened },
        }

        let mut carry = Carry::new();
        let mut out_stack: Vec<XmlNode> = Vec::new();
        let mut work: Vec<Step> = vec![Step::Enter(start_idx)];

        while let Some(step) = work.pop() {
            match step {
                Step::Enter(idx) => {
                    let is_root = idx == start_idx;
                    if !is_root && nodes[idx].open {
                        let undo = carry.push_opened(&nodes[idx], nodes, root_font, root_vw, root_vh, outcome);
                        work.push(Step::ExitOpened { undo });
                        for &c in nodes[idx].children.iter().rev() {
                            work.push(Step::Enter(c));
                        }
                    } else {
                        if *budget == 0 {
                            return None;
                        }
                        *budget -= 1;
                        let mut attrs = nodes[idx].attrs.clone();
                        let mut tag = nodes[idx].tag.clone();
                        if is_root && start_idx > 0 && nodes[idx].open {
                            tag = "g".to_string();
                            if let Some(vp_tf) = &nodes[idx].svg_vp_tf {
                                let outer = attrs.get("transform").map(|t| format!("{t} ")).unwrap_or_default();
                                attrs.insert("transform".to_string(), format!("{outer}{vp_tf}"));
                            }
                        }
                        if !is_root {
                            if strip_descendant_ids {
                                attrs.remove("id");
                            }
                            if !is_non_visual_tag(&nodes[idx].local) {
                                carry.apply_to(&mut attrs, nodes[idx].font, root_font, root_vw, root_vh, outcome);
                            }
                        }
                        let prev_carry = std::mem::replace(&mut carry, Carry::new());
                        out_stack.push(XmlNode {
                            tag,
                            attrs,
                            children: Vec::new(),
                            text: nodes[idx].text.clone(),
                        });
                        work.push(Step::ExitKept { prev_carry });
                        for &c in nodes[idx].children.iter().rev() {
                            work.push(Step::Enter(c));
                        }
                    }
                }
                Step::ExitOpened { undo } => {
                    carry.pop_opened(undo);
                }
                Step::ExitKept { prev_carry } => {
                    carry = prev_carry;
                    let finished = out_stack.pop().unwrap();
                    if let Some(parent) = out_stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        return Some(finished);
                    }
                }
            }
        }
        None
    }

    // 5. Stash opened containers — and kept nodes whose immediate parent is
    //    opened (so step 6 will apply ancestor carry onto the live copy) —
    //    whenever their id is referenced by any <use> (Row 724).
    let mut stashed_defs: Vec<XmlNode> = Vec::new();
    let mut clone_budget = FLATTEN_USE_CLONE_LIMIT;
    let mut dummy_outcome = FlattenOutcome::default();
    if !use_targets.is_empty() {
        for i in 1..n {
            if nodes[i].open || nodes[i].parent.is_some_and(|p| nodes[p].open) {
                if let Some(id) = nodes[i].attrs.get("id") {
                    if use_targets.contains(id) {
                        if let Some(cloned) =
                            build_flattened_subtree(&nodes, root_font, root_vw, root_vh, i, true, &mut clone_budget, &mut dummy_outcome)
                        {
                            stashed_defs.push(cloned);
                        }
                    }
                }
            }
        }
    }

    // 6. Rebuild the live tree (root is always index 0, never opened).
    let mut outcome = FlattenOutcome {
        flattened: any_opened,
        ..FlattenOutcome::default()
    };
    let mut live_budget = usize::MAX;
    let mut rebuilt =
        build_flattened_subtree(&nodes, root_font, root_vw, root_vh, 0, false, &mut live_budget, &mut outcome).unwrap();

    // 7. Attach stashed <use> target groups to a <defs> at index 0 so
    //    `open_uses` resolves them before any mutated live element carrying
    //    the same id.
    if !stashed_defs.is_empty() {
        if rebuilt.children.first().is_some_and(|c| strip_ns(&c.tag) == "defs") {
            rebuilt.children[0].children.extend(stashed_defs);
        } else {
            rebuilt.children.insert(
                0,
                XmlNode {
                    tag: "defs".to_string(),
                    attrs: HashMap::new(),
                    children: stashed_defs,
                    text: String::new(),
                },
            );
        }
    }

    *root = rebuilt;
    outcome
}

fn parse_tag_name(input: &str) -> Option<(String, &str)> {
    let end = input.find(|c: char| XML_WS.contains(&c) || c == '/' || c == '>')?;
    let tag = &input[..end];
    if !is_valid_xml_qname(tag) {
        return None;
    }
    Some((tag.to_string(), &input[end..]))
}

fn parse_attributes(mut input: &str) -> Option<(HashMap<String, String>, &str, bool)> {
    let mut attrs = HashMap::new();
    loop {
        let had_ws = input.starts_with(XML_WS);
        input = input.trim_start_matches(XML_WS);
        if let Some(rest) = input.strip_prefix("/>") {
            return Some((attrs, rest, true));
        }
        if let Some(rest) = input.strip_prefix('>') {
            return Some((attrs, rest, false));
        }
        // XML 1.0 §3.1: whitespace is required before every attribute.
        if !had_ws {
            return None;
        }
        // Parse attribute name (valid XML Namespaces 1.0 QName, plus the
        // pre-2026-10-15 legacy `urn:jas:1:<NCName>` spelling this app wrote,
        // matching Swift `normalizeLegacyJasAttributes`).
        let name_end = input.find(|c: char| !is_xml_name_char(c)).unwrap_or(input.len());
        let name = &input[..name_end];
        if !is_valid_xml_qname(name)
            && !name.strip_prefix("urn:jas:1:").is_some_and(is_valid_xml_ncname)
        {
            return None;
        }
        input = input[name_end..].trim_start_matches(XML_WS);
        input = input.strip_prefix('=')?;
        input = input.trim_start_matches(XML_WS);
        // Parse quoted attribute value
        let quote = *input.as_bytes().first()?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let q = quote as char;
        input = &input[1..];
        let end = input.find(q)?;
        let raw_val = &input[..end];
        // XML 1.0 §3.1 WFC: No `<` in Attribute Values.
        if raw_val.contains('<') {
            return None;
        }
        // A line end or tab in a value is a space (XML 1.0 §3.3.3).
        let value = unescape_xml(&raw_val.replace(['\n', '\t', '\r'], " "))?;
        input = &input[end + 1..];
        // XML 1.0 §3.1 WFC: Unique Att Spec — duplicate attribute name is ill-formed.
        if attrs.insert(name.to_string(), value).is_some() {
            return None;
        }
    }
}

/// Each `&...;` once, left to right: a name XML defines, or a character by its
/// number. What it puts in is never read again (`&amp;lt;` is `&lt;`, four
/// letters a person typed). Returns `None` on any bare `&`, unknown entity,
/// malformed numeric reference, or disallowed XML 1.0 character (XML 1.0 §2.2, §4.1).
fn unescape_xml(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';')?;
        let body = &rest[1..end];
        let c = match body {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            n => {
                let n = n.strip_prefix('#')?;
                let code = match n.strip_prefix('x') {
                    Some(hex) if !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        u32::from_str_radix(hex, 16).ok()?
                    }
                    Some(_) => return None,
                    None if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                        // XML decimal character reference (`&#10;`), integer Unicode scalar value.
                        n.parse::<u32>().ok()?
                    }
                    None => return None,
                };
                if !is_xml_char(code) {
                    return None;
                }
                char::from_u32(code)?
            }
        };
        out.push(c);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

// ---------------------------------------------------------------------------
// SVG element parsing
// ---------------------------------------------------------------------------

/// Whether a reader that keeps no spaces would draw `s` otherwise: it folds a
/// run of them to one, drops those at either end, and has no tab and no line end.
fn folds(s: &str) -> bool {
    s.starts_with(' ') || s.ends_with(' ') || s.contains("  ") || s.contains('\t')
        || s.contains('\n') || s.contains('\r')
}

/// A range's own stroke as attributes: its paint, and each property in which it
/// differs from what it would inherit, even at SVG's initial value (TSPAN.md).
fn tspan_stroke_attrs(
    stroke: &Option<crate::geometry::tspan::TspanStroke>,
    parent_stroke: Option<&Stroke>,
) -> String {
    let Some(st) = stroke else { return String::new() };
    let s = match st {
        crate::geometry::tspan::TspanStroke::None => return " stroke=\"none\"".to_string(),
        crate::geometry::tspan::TspanStroke::Paint(s) => s,
    };
    let mut out = format!(" stroke=\"{}\"", color_str(&s.color));
    let op_str = |op: f64| -> String {
        if op < 1.0 {
            let v = fmt(op);
            if v != "1" {
                return v;
            }
        }
        "1".to_string()
    };
    let dash_str = |st: &Stroke| -> String {
        if st.dash_len > 0 {
            st.dash_array().iter().map(|v| fmt(px(*v))).collect::<Vec<_>>().join(",")
        } else {
            "none".to_string()
        }
    };
    let doff_str = |v: f64| -> String {
        if v != 0.0 && v.is_finite() {
            let d = fmt(px(v));
            if d != "0" && d != "-0" {
                return d;
            }
        }
        "0".to_string()
    };
    let sw = fmt(px(s.width));
    let inh_sw = parent_stroke.map(|p| fmt(px(p.width))).unwrap_or_else(|| "1".to_string());
    if sw != inh_sw {
        out.push_str(&format!(" stroke-width=\"{sw}\""));
    }
    let inh_lc = parent_stroke.map(|p| p.linecap).unwrap_or(LineCap::Butt);
    if s.linecap != inh_lc {
        let lc_s = match s.linecap {
            LineCap::Butt => "butt",
            LineCap::Round => "round",
            LineCap::Square => "square",
        };
        out.push_str(&format!(" stroke-linecap=\"{lc_s}\""));
    }
    let inh_lj = parent_stroke.map(|p| p.linejoin).unwrap_or(LineJoin::Miter);
    if s.linejoin != inh_lj {
        let lj_s = match s.linejoin {
            LineJoin::Miter => "miter",
            LineJoin::Round => "round",
            LineJoin::Bevel => "bevel",
        };
        out.push_str(&format!(" stroke-linejoin=\"{lj_s}\""));
    }
    let so = op_str(s.opacity);
    let inh_so = parent_stroke.map(|p| op_str(p.opacity)).unwrap_or_else(|| "1".to_string());
    if so != inh_so {
        out.push_str(&format!(" stroke-opacity=\"{so}\""));
    }
    let sd = dash_str(s);
    let inh_sd = parent_stroke.map(dash_str).unwrap_or_else(|| "none".to_string());
    if sd != inh_sd {
        out.push_str(&format!(" stroke-dasharray=\"{sd}\""));
    }
    let sdo = doff_str(s.dash_offset);
    let inh_sdo = parent_stroke.map(|p| doff_str(p.dash_offset)).unwrap_or_else(|| "0".to_string());
    if sdo != inh_sdo {
        out.push_str(&format!(" stroke-dashoffset=\"{sdo}\""));
    }
    let sm = fmt(s.miter_limit);
    let inh_sm = parent_stroke.map(|p| fmt(p.miter_limit)).unwrap_or_else(|| "4".to_string());
    if parent_stroke.is_none() || sm != inh_sm {
        out.push_str(&format!(" stroke-miterlimit=\"{sm}\""));
    }
    let inh_daa = parent_stroke.map(|p| p.dash_align_anchors).unwrap_or(false);
    if s.dash_align_anchors != inh_daa {
        out.push_str(if s.dash_align_anchors {
            " data-jas-dash-align-anchors=\"true\""
        } else {
            " data-jas-dash-align-anchors=\"false\""
        });
    }
    let inh_al = parent_stroke.map(|p| p.align).unwrap_or(StrokeAlign::Center);
    if s.align != inh_al {
        let al_s = match s.align {
            StrokeAlign::Center => "center",
            StrokeAlign::Inside => "inside",
            StrokeAlign::Outside => "outside",
        };
        out.push_str(&format!(" jas:stroke-align=\"{al_s}\""));
    }
    out
}

/// Emit a single Tspan as an SVG `<tspan ...>content</tspan>` element.
/// Only overridden attributes are emitted (inherited values are absent).
fn tspan_svg(t: &crate::geometry::tspan::Tspan) -> String {
    tspan_svg_in(t, false, None)
}

/// Whether the line of a whole text is said round its ranges and not by the text
/// (TSPAN.md): SVG draws a text's line under every letter, also under a range that
/// says another or none.
fn says_line_in_ranges(line: &str, tspans: &[crate::geometry::tspan::Tspan]) -> bool {
    line != "none" && !line.is_empty() && tspans.iter().any(|t| t.text_decoration.is_some())
}

/// The ranges as `write` writes each. Where the text's `line` is said in them, each
/// row of them that says none of its own is in one tspan with that line, which so
/// keeps the text's colour. [`foreign`] gives it back to the text.
fn join_ranges(line: &str, tspans: &[crate::geometry::tspan::Tspan], mut write: impl FnMut(&crate::geometry::tspan::Tspan) -> String) -> String {
    let said = says_line_in_ranges(line, tspans);
    let (mut out, mut inside) = (String::new(), false);
    for t in tspans {
        if said && t.text_decoration.is_none() != inside {
            inside = !inside;
            out.push_str(&if inside { format!("<tspan text-decoration=\"{}\">", escape_xml(line)) } else { "</tspan>".to_string() });
        }
        out.push_str(&write(t));
    }
    if inside { out.push_str("</tspan>"); }
    out
}

/// [`tspan_svg`] inside its text: whether the parent `<text>` emits a non-1
/// `fill-opacity`, and the stroke the range would inherit from it (TSPAN.md
/// SVG serialization).
fn tspan_svg_in(
    t: &crate::geometry::tspan::Tspan,
    parent_translucent: bool,
    parent_stroke: Option<&Stroke>,
) -> String {
    tspan_svg_around(t, &escape_xml(&t.content), parent_translucent, parent_stroke)
}

/// [`tspan_svg`] around its content already written as XML.
fn tspan_svg_around(
    t: &crate::geometry::tspan::Tspan,
    body: &str,
    parent_translucent: bool,
    parent_stroke: Option<&Stroke>,
) -> String {
    let mut attrs = String::new();
    match &t.fill {
        None => {}
        Some(crate::geometry::tspan::TspanFill::None) => {
            attrs.push_str(" fill=\"none\"");
        }
        Some(crate::geometry::tspan::TspanFill::Paint(f)) => {
            attrs.push_str(&format!(" fill=\"{}\"", color_str(&f.color)));
            let fo = if f.opacity < 1.0 { Some(fmt(f.opacity)) } else { None };
            if let Some(fo) = fo.filter(|s| s != "1") {
                attrs.push_str(&format!(" fill-opacity=\"{}\"", fo));
            } else if parent_translucent {
                attrs.push_str(" fill-opacity=\"1\"");
            }
        }
    }
    if t.stroke.is_some() {
        attrs.push_str(&tspan_stroke_attrs(&t.stroke, parent_stroke));
    }
    if let Some(v) = &t.font_family {
        attrs.push_str(&format!(" font-family=\"{}\"", escape_xml(&family_to_css(v))));
    }
    if let Some(v) = t.font_size {
        attrs.push_str(&format!(" font-size=\"{}\"", fmt(px(v))));
    }
    if let Some(v) = &t.font_weight {
        attrs.push_str(&format!(" font-weight=\"{}\"", escape_xml(v)));
    }
    if let Some(v) = &t.font_style {
        attrs.push_str(&format!(" font-style=\"{}\"", escape_xml(v)));
    }
    if let Some(v) = &t.text_decoration {
        let joined = if v.is_empty() {
            "none".to_string()
        } else {
            v.join(" ")
        };
        attrs.push_str(&format!(
            " text-decoration=\"{}\"",
            escape_xml(&joined)
        ));
    }
    // Per-tspan rotation. Our model stores a single f64 per tspan, so
    // per-glyph varying rotations require each glyph to live in its
    // own tspan (enforced by the Touch Type tool). SVG's multi-value
    // `rotate="a1 a2 …"` form is handled on the parse side by
    // splitting the tspan into one per glyph — see [`parse_tspan`].
    if let Some(v) = t.rotate {
        attrs.push_str(&format!(" rotate=\"{}\"", fmt(v)));
    }
    // The per-range character attributes. Each length carries the model's
    // unit, which SVG reads as written and which reopens exactly: a baseline
    // shift in pt (+ is up), tracking and a dx in em; leading is a
    // multiplier, as CSS's unitless `line-height` is.
    if let Some(v) = t.baseline_shift {
        attrs.push_str(&format!(" baseline-shift=\"{}pt\"", fmt(v)));
    }
    if let Some(v) = t.dx {
        attrs.push_str(&format!(" dx=\"{}em\"", fmt(v)));
    }
    if let Some(v) = t.letter_spacing {
        attrs.push_str(&format!(" letter-spacing=\"{}em\"", fmt(v)));
    }
    if let Some(v) = t.line_height {
        attrs.push_str(&format!(" line-height=\"{}\"", fmt(v)));
    }
    for (name, v) in [
        ("font-variant", &t.font_variant),
        ("text-transform", &t.text_transform),
        ("text-rendering", &t.text_rendering),
        ("xml:lang", &t.xml_lang),
        ("jas:style-name", &t.style_name),
        ("jas:aa-mode", &t.jas_aa_mode),
        ("jas:kerning-mode", &t.jas_kerning_mode),
    ] {
        if let Some(v) = v {
            attrs.push_str(&format!(" {}=\"{}\"", name, escape_xml(v)));
        }
    }
    if let Some(v) = t.jas_fractional_widths {
        attrs.push_str(&format!(" jas:fractional-widths=\"{}\"", v));
    }
    if let Some(v) = t.jas_no_break {
        attrs.push_str(&format!(" jas:no-break=\"{}\"", v));
    }
    attrs.push_str(&transform_attr(&t.transform));
    if let Some(v) = &t.jas_role {
        attrs.push_str(&format!(" jas:role=\"{}\"", escape_xml(v)));
    }
    if let Some(v) = t.jas_left_indent {
        attrs.push_str(&format!(" jas:left-indent=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_right_indent {
        attrs.push_str(&format!(" jas:right-indent=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_hyphenate {
        attrs.push_str(&format!(" jas:hyphenate=\"{}\"", v));
    }
    if let Some(v) = t.jas_hanging_punctuation {
        attrs.push_str(&format!(" jas:hanging-punctuation=\"{}\"", v));
    }
    if let Some(v) = &t.jas_list_style {
        attrs.push_str(&format!(" jas:list-style=\"{}\"", escape_xml(v)));
    }
    if let Some(v) = &t.text_align {
        attrs.push_str(&format!(" text-align=\"{}\"", escape_xml(v)));
    }
    if let Some(v) = &t.text_align_last {
        attrs.push_str(&format!(" text-align-last=\"{}\"", escape_xml(v)));
    }
    if let Some(v) = t.text_indent {
        attrs.push_str(&format!(" text-indent=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_space_before {
        attrs.push_str(&format!(" jas:space-before=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_space_after {
        attrs.push_str(&format!(" jas:space-after=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_word_spacing_min {
        attrs.push_str(&format!(" jas:word-spacing-min=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_word_spacing_desired {
        attrs.push_str(&format!(" jas:word-spacing-desired=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_word_spacing_max {
        attrs.push_str(&format!(" jas:word-spacing-max=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_letter_spacing_min {
        attrs.push_str(&format!(" jas:letter-spacing-min=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_letter_spacing_desired {
        attrs.push_str(&format!(" jas:letter-spacing-desired=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_letter_spacing_max {
        attrs.push_str(&format!(" jas:letter-spacing-max=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_glyph_scaling_min {
        attrs.push_str(&format!(" jas:glyph-scaling-min=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_glyph_scaling_desired {
        attrs.push_str(&format!(" jas:glyph-scaling-desired=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_glyph_scaling_max {
        attrs.push_str(&format!(" jas:glyph-scaling-max=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_auto_leading {
        attrs.push_str(&format!(" jas:auto-leading=\"{}\"", fmt(v)));
    }
    if let Some(v) = &t.jas_single_word_justify {
        attrs.push_str(&format!(" jas:single-word-justify=\"{}\"", escape_xml(v)));
    }
    if let Some(v) = t.jas_hyphenate_min_word {
        attrs.push_str(&format!(" jas:hyphenate-min-word=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_hyphenate_min_before {
        attrs.push_str(&format!(" jas:hyphenate-min-before=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_hyphenate_min_after {
        attrs.push_str(&format!(" jas:hyphenate-min-after=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_hyphenate_limit {
        attrs.push_str(&format!(" jas:hyphenate-limit=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_hyphenate_zone {
        attrs.push_str(&format!(" jas:hyphenate-zone=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_hyphenate_bias {
        attrs.push_str(&format!(" jas:hyphenate-bias=\"{}\"", fmt(v)));
    }
    if let Some(v) = t.jas_hyphenate_capitalized {
        attrs.push_str(&format!(" jas:hyphenate-capitalized=\"{}\"", v));
    }
    format!("<tspan{}>{}</tspan>", attrs, body)
}

/// The clipboard's `image/svg+xml` form of a tspan list (TSPAN.md "Cut /
/// copy"): the same tspans serialized per the SVG serialization rules, each
/// exactly as [`tspan_svg`] writes it into a document, in a `<text>` root that
/// declares the `jas:` prefix those attributes use. Parent attributes are left
/// to the receiver, which decides how to apply them.
pub fn tspans_to_svg_fragment(tspans: &[crate::geometry::tspan::Tspan]) -> String {
    let body: String = tspans.iter().map(tspan_svg).collect();
    format!(
        r#"<text xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" xml:space="preserve">{body}</text>"#
    )
}

/// Read an `image/svg+xml` clipboard fragment as the document reader reads a
/// file: the first `<text>` at or under the root, its `<tspan>` children
/// through [`parse_tspan`] (so a bare length is in user units, px), with
/// fresh ids from 0. `None` when there is no `<text>` or it has no `<tspan>`.
pub fn tspans_from_svg_fragment(svg: &str) -> Option<Vec<crate::geometry::tspan::Tspan>> {
    fn find_text(root: &XmlNode) -> Option<&XmlNode> {
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            if strip_ns(&n.tag) == "text" {
                return Some(n);
            }
            for c in n.children.iter().rev() {
                stack.push(c);
            }
        }
        None
    }
    let root = parse_xml(svg)?;
    let text = find_text(&root)?;
    let tspans: Vec<_> = text
        .children
        .iter()
        .filter(|c| strip_ns(&c.tag) == "tspan")
        .flat_map(|c| parse_tspan(c, None))
        .enumerate()
        .map(|(idx, mut t)| { t.id = idx as u32; t })
        .collect();
    if tspans.is_empty() { None } else { Some(tspans) }
}

/// A jas attribute by its local name: `jas:<name>` (written since 2026-10-15,
/// a valid QName under the declared `xmlns:jas`), else `urn:jas:1:<name>`
/// (the spelling every earlier file carries), so old files still read.
fn jas_attr<'a>(attrs: &'a HashMap<String, String>, name: &str) -> Option<&'a String> {
    attrs.get(&format!("jas:{name}")).or_else(|| attrs.get(&format!("urn:jas:1:{name}")))
}

/// Parse an SVG `<tspan>` child node into one or more Tspans.
///
/// Returns a `Vec` so SVG's multi-value `rotate="a b c …"` syntax can
/// be expanded into one tspan per glyph (each carrying its own rotate
/// angle). The single-value case returns a one-element vec. Ids are
/// left at `0`; the caller assigns fresh sequential ids across the
/// whole tspan list.
/// A tspan's own baseline shift in pt (+ is up): `3.5pt` as `tspan_svg`
/// writes it, or a bare number in user units (px), as another application
/// writes it. A keyword or a percentage is not a tspan's numeric shift.
fn tspan_baseline_shift(s: &str) -> Option<f64> {
    let s = trim_svg_ws(s);
    match s.strip_suffix("pt") {
        Some(v) => parse_svg_number(v),
        None => match s.strip_suffix("px") {
            Some(v) => parse_svg_number(v).map(pt),
            None => parse_svg_number_strict(s).map(pt),
        },
    }
}

/// A length in em (`0.1em`), the unit tracking and a dx are stored in.
fn em_value(s: &str) -> Option<f64> {
    parse_svg_number(trim_svg_ws(s).strip_suffix("em")?)
}

fn parse_tspan_fill(node: &XmlNode) -> Option<crate::geometry::tspan::TspanFill> {
    let val = node.attrs.get("fill")?;
    if matches!(trim_svg_ws(val).to_ascii_lowercase().as_str(), "none" | "transparent") {
        return Some(crate::geometry::tspan::TspanFill::None);
    }
    if let Some(fill) = parse_text_fill(node) {
        return Some(crate::geometry::tspan::TspanFill::Paint(fill));
    }
    if paint_url_id(val).is_some() && is_valid_paint_value(val) {
        return Some(crate::geometry::tspan::TspanFill::None);
    }
    None
}

fn parse_text_stroke(node: &XmlNode) -> Option<Stroke> {
    let val = node.attrs.get("stroke")?;
    if trim_svg_ws(val).eq_ignore_ascii_case("none") {
        return None;
    }
    let mut stop_alpha = 1.0f64;
    let color = if let Some(gid) = paint_url_id(val) {
        if let Some(def) = STD_GRADIENTS.with(|c| c.borrow().get(&gid).cloned()) {
            match resolve_std_gradient(&def, None, false) {
                StdGradientPaint::Solid(c, sa) | StdGradientPaint::FirstStop(c, sa) => {
                    stop_alpha = sa;
                    c
                }
                StdGradientPaint::Empty => return None,
                StdGradientPaint::Fallback | StdGradientPaint::Gradient(_) => {
                    let fb = val.find(')').map(|end| trim_svg_ws(&val[end + 1..])).unwrap_or("");
                    if fb.is_empty() || fb.eq_ignore_ascii_case("none") {
                        return None;
                    }
                    parse_color(fb)?
                }
            }
        } else {
            let fb = val.find(')').map(|end| trim_svg_ws(&val[end + 1..])).unwrap_or("");
            if fb.is_empty() || fb.eq_ignore_ascii_case("none") {
                return None;
            }
            parse_color(fb)?
        }
    } else {
        parse_color(val)?
    };
    let mut st = parse_stroke(node)?;
    st.color = color;
    st.opacity *= stop_alpha;
    Some(st)
}

fn parse_tspan_stroke(node: &XmlNode, parent_stroke: Option<&Stroke>) -> Option<crate::geometry::tspan::TspanStroke> {
    const ATTRS: &[&str] = &[
        "stroke", "stroke-width", "stroke-opacity", "stroke-linecap",
        "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray",
        "stroke-dashoffset", "data-jas-dash-align-anchors",
    ];
    let has_any = ATTRS.iter().any(|k| node.attrs.contains_key(*k))
        || jas_attr(&node.attrs, "stroke-align").is_some();
    if !has_any {
        return None;
    }
    let mut stop_alpha = 1.0f64;
    let color = if let Some(val) = node.attrs.get("stroke") {
        if matches!(trim_svg_ws(val).to_ascii_lowercase().as_str(), "none" | "transparent") {
            return Some(crate::geometry::tspan::TspanStroke::None);
        }
        if let Some(gid) = paint_url_id(val) {
            if let Some(def) = STD_GRADIENTS.with(|c| c.borrow().get(&gid).cloned()) {
                match resolve_std_gradient(&def, None, false) {
                    StdGradientPaint::Solid(c, sa) | StdGradientPaint::FirstStop(c, sa) => {
                        stop_alpha = sa;
                        c
                    }
                    StdGradientPaint::Empty => {
                        return parent_stroke.map(|_| crate::geometry::tspan::TspanStroke::None);
                    }
                    StdGradientPaint::Fallback | StdGradientPaint::Gradient(_) => {
                        let fb = val.find(')').map(|end| trim_svg_ws(&val[end + 1..])).unwrap_or("");
                        match (!fb.is_empty() && !fb.eq_ignore_ascii_case("none")).then(|| parse_color(fb)).flatten() {
                            Some(c) => c,
                            None => return parent_stroke.map(|_| crate::geometry::tspan::TspanStroke::None),
                        }
                    }
                }
            } else {
                let fb = val.find(')').map(|end| trim_svg_ws(&val[end + 1..])).unwrap_or("");
                match (!fb.is_empty() && !fb.eq_ignore_ascii_case("none")).then(|| parse_color(fb)).flatten() {
                    Some(c) => c,
                    None => {
                        if is_valid_paint_value(val) {
                            return parent_stroke.map(|_| crate::geometry::tspan::TspanStroke::None);
                        }
                        parent_stroke?.color
                    }
                }
            }
        } else {
            match parse_color(val) {
                Some(c) => c,
                None => parent_stroke?.color,
            }
        }
    } else {
        parent_stroke?.color
    };

    let width = if node.attrs.contains_key("stroke-width") {
        pt(get_f(node, "stroke-width", 1.0))
    } else {
        parent_stroke.map(|p| p.width).unwrap_or_else(|| pt(1.0))
    };
    let linecap = if let Some(v) = node.attrs.get("stroke-linecap") {
        match v.as_str() {
            "round" => LineCap::Round,
            "square" => LineCap::Square,
            _ => LineCap::Butt,
        }
    } else {
        parent_stroke.map(|p| p.linecap).unwrap_or(LineCap::Butt)
    };
    let linejoin = if let Some(v) = node.attrs.get("stroke-linejoin") {
        match v.as_str() {
            "round" => LineJoin::Round,
            "bevel" => LineJoin::Bevel,
            _ => LineJoin::Miter,
        }
    } else {
        parent_stroke.map(|p| p.linejoin).unwrap_or(LineJoin::Miter)
    };
    let base_op = if node.attrs.contains_key("stroke-opacity") {
        get_f(node, "stroke-opacity", 1.0)
    } else {
        parent_stroke.map(|p| p.opacity).unwrap_or(1.0)
    };
    let opacity = base_op * stop_alpha;
    let (dash_pattern, dash_len) = if let Some(raw) = node.attrs.get("stroke-dasharray") {
        let mut arr = [0.0f64; 6];
        let mut n = 0usize;
        if !trim_svg_ws(raw).eq_ignore_ascii_case("none")
            && let Some(toks) = split_comma_wsp(raw)
        {
            for tok in toks {
                match parse_svg_number_strict(tok) {
                    Some(v) => {
                        if n < 6 {
                            arr[n] = pt(v);
                            n += 1;
                        }
                    }
                    None => { n = 0; break; }
                }
            }
        }
        (arr, n as u8)
    } else if let Some(p) = parent_stroke {
        (p.dash_pattern, p.dash_len)
    } else {
        ([0.0; 6], 0)
    };
    let dash_offset = if node.attrs.contains_key("stroke-dashoffset") {
        let raw = get_f(node, "stroke-dashoffset", 0.0);
        if raw.is_finite() && raw != 0.0 { pt(raw) } else { 0.0 }
    } else {
        parent_stroke.map(|p| p.dash_offset).unwrap_or(0.0)
    };
    let miter_limit = if node.attrs.contains_key("stroke-miterlimit") {
        get_f(node, "stroke-miterlimit", default_miter_limit())
    } else {
        parent_stroke.map(|p| p.miter_limit).unwrap_or_else(default_miter_limit)
    };
    let dash_align_anchors = if let Some(v) = node.attrs.get("data-jas-dash-align-anchors") {
        let s = trim_svg_ws(v);
        s == "true" || s == "1"
    } else {
        parent_stroke.map(|p| p.dash_align_anchors).unwrap_or(false)
    };
    let align = if let Some(v) = jas_attr(&node.attrs, "stroke-align") {
        match v.as_str() {
            "inside" => StrokeAlign::Inside,
            "outside" => StrokeAlign::Outside,
            _ => StrokeAlign::Center,
        }
    } else {
        parent_stroke.map(|p| p.align).unwrap_or(StrokeAlign::Center)
    };
    let resolved = Stroke {
        color,
        width,
        linecap,
        linejoin,
        miter_limit,
        align,
        dash_pattern,
        dash_len,
        dash_offset,
        dash_align_anchors,
        start_arrow: Arrowhead::None,
        end_arrow: Arrowhead::None,
        start_arrow_scale: 100.0,
        end_arrow_scale: 100.0,
        arrow_align: ArrowAlign::TipAtEnd,
        opacity,
    };
    if parent_stroke.is_some_and(|p| normalize_stroke(p) == normalize_stroke(&resolved)) {
        return None;
    }
    Some(crate::geometry::tspan::TspanStroke::Paint(resolved))
}

fn parse_tspan(node: &XmlNode, parent_stroke: Option<&Stroke>) -> Vec<crate::geometry::tspan::Tspan> {
    use crate::geometry::tspan::Tspan;
    let base = Tspan {
        id: 0,
        content: node.text.clone(),
        fill: parse_tspan_fill(node),
        stroke: parse_tspan_stroke(node, parent_stroke),
        font_family: node.attrs.get("font-family").map(|v| family_from_css(v)),
        font_size: node
            .attrs
            .get("font-size")
            .and_then(|s| absolute_length_px(s))
            .map(pt),
        font_weight: node.attrs.get("font-weight").cloned(),
        font_style: node.attrs.get("font-style").cloned(),
        text_decoration: node.attrs.get("text-decoration").map(|s| {
            let mut parts: Vec<String> = s
                .split_ascii_whitespace()
                .filter(|x| *x != "none" && !x.is_empty())
                .map(String::from)
                .collect();
            parts.sort();
            parts
        }),
        // The per-range character attributes, as `tspan_svg` writes them.
        baseline_shift: node.attrs.get("baseline-shift").and_then(|s| tspan_baseline_shift(s)),
        dx: node.attrs.get("dx").and_then(|s| em_value(s)),
        letter_spacing: node.attrs.get("letter-spacing").and_then(|s| em_value(s)),
        line_height: node.attrs.get("line-height").and_then(|s| parse_svg_number(s)),
        font_variant: node.attrs.get("font-variant").cloned(),
        text_transform: node.attrs.get("text-transform").cloned(),
        text_rendering: node.attrs.get("text-rendering").cloned(),
        xml_lang: node.attrs.get("xml:lang").cloned(),
        style_name: jas_attr(&node.attrs, "style-name").cloned(),
        jas_aa_mode: jas_attr(&node.attrs, "aa-mode").cloned(),
        jas_kerning_mode: jas_attr(&node.attrs, "kerning-mode").cloned(),
        jas_fractional_widths: jas_attr(&node.attrs, "fractional-widths").map(|v| v == "true"),
        jas_no_break: jas_attr(&node.attrs, "no-break").map(|v| v == "true"),
        transform: parse_transform(node),
        jas_role: jas_attr(&node.attrs, "role").cloned(),
        jas_left_indent: jas_attr(&node.attrs, "left-indent")
            .and_then(|s| parse_svg_number(s)),
        jas_right_indent: jas_attr(&node.attrs, "right-indent")
            .and_then(|s| parse_svg_number(s)),
        jas_hyphenate: jas_attr(&node.attrs, "hyphenate")
            .map(|v| v == "true"),
        jas_hanging_punctuation: jas_attr(&node.attrs, "hanging-punctuation")
            .map(|v| v == "true"),
        jas_list_style: jas_attr(&node.attrs, "list-style").cloned(),
        text_align: node.attrs.get("text-align").cloned(),
        text_align_last: node.attrs.get("text-align-last").cloned(),
        text_indent: node.attrs.get("text-indent")
            .and_then(|s| parse_svg_number(s)),
        jas_space_before: jas_attr(&node.attrs, "space-before")
            .and_then(|s| parse_svg_number(s)),
        jas_space_after: jas_attr(&node.attrs, "space-after")
            .and_then(|s| parse_svg_number(s)),
        jas_word_spacing_min: jas_attr(&node.attrs, "word-spacing-min")
            .and_then(|s| parse_svg_number(s)),
        jas_word_spacing_desired: jas_attr(&node.attrs, "word-spacing-desired")
            .and_then(|s| parse_svg_number(s)),
        jas_word_spacing_max: jas_attr(&node.attrs, "word-spacing-max")
            .and_then(|s| parse_svg_number(s)),
        jas_letter_spacing_min: jas_attr(&node.attrs, "letter-spacing-min")
            .and_then(|s| parse_svg_number(s)),
        jas_letter_spacing_desired: jas_attr(&node.attrs, "letter-spacing-desired")
            .and_then(|s| parse_svg_number(s)),
        jas_letter_spacing_max: jas_attr(&node.attrs, "letter-spacing-max")
            .and_then(|s| parse_svg_number(s)),
        jas_glyph_scaling_min: jas_attr(&node.attrs, "glyph-scaling-min")
            .and_then(|s| parse_svg_number(s)),
        jas_glyph_scaling_desired: jas_attr(&node.attrs, "glyph-scaling-desired")
            .and_then(|s| parse_svg_number(s)),
        jas_glyph_scaling_max: jas_attr(&node.attrs, "glyph-scaling-max")
            .and_then(|s| parse_svg_number(s)),
        jas_auto_leading: jas_attr(&node.attrs, "auto-leading")
            .and_then(|s| parse_svg_number(s)),
        jas_single_word_justify: jas_attr(&node.attrs, "single-word-justify").cloned(),
        jas_hyphenate_min_word: jas_attr(&node.attrs, "hyphenate-min-word")
            .and_then(|s| parse_svg_number(s)),
        jas_hyphenate_min_before: jas_attr(&node.attrs, "hyphenate-min-before")
            .and_then(|s| parse_svg_number(s)),
        jas_hyphenate_min_after: jas_attr(&node.attrs, "hyphenate-min-after")
            .and_then(|s| parse_svg_number(s)),
        jas_hyphenate_limit: jas_attr(&node.attrs, "hyphenate-limit")
            .and_then(|s| parse_svg_number(s)),
        jas_hyphenate_zone: jas_attr(&node.attrs, "hyphenate-zone")
            .and_then(|s| parse_svg_number(s)),
        jas_hyphenate_bias: jas_attr(&node.attrs, "hyphenate-bias")
            .and_then(|s| parse_svg_number(s)),
        jas_hyphenate_capitalized: jas_attr(&node.attrs, "hyphenate-capitalized")
            .map(|v| v == "true"),
        ..Tspan::default_tspan()
    };
    // Multi-value rotate: SVG allows `rotate="a1 a2 a3 …"` (whitespace,
    // single commas, or packed signed numbers like `20-40`) on a tspan,
    // where each angle applies to the corresponding glyph. Any invalid token
    // or stray comma drops the whole list.
    let rotate_vals: Vec<f64> = node
        .attrs
        .get("rotate")
        .and_then(|s| parse_svg_number_list(s))
        .unwrap_or_default();
    let chars: Vec<char> = base.content.chars().collect();
    match rotate_vals.len() {
        0 => vec![base],
        1 => {
            let mut t = base;
            t.rotate = Some(rotate_vals[0]);
            vec![t]
        }
        _ if chars.len() <= 1 => {
            // Multi-value but content is at most one char — first
            // angle applies; extras are harmless.
            let mut t = base;
            t.rotate = Some(rotate_vals[0]);
            vec![t]
        }
        _ => {
            // Split the tspan into one per glyph. Each inherits
            // the base's override fields and gets the matching
            // rotate angle; the last angle is reused for any
            // trailing glyphs past the end of the list (per SVG).
            let last_angle = *rotate_vals
                .last()
                .expect("unreachable: match arms above cover len 0 and 1");
            chars
                .into_iter()
                .enumerate()
                .map(|(i, c)| {
                    let mut t = base.clone();
                    t.content = c.to_string();
                    t.rotate = Some(*rotate_vals.get(i).unwrap_or(&last_angle));
                    t
                })
                .collect()
        }
    }
}

fn strip_ns(tag: &str) -> &str {
    if let Some(pos) = tag.rfind('}') {
        &tag[pos + 1..]
    } else if let Some(pos) = tag.find(':') {
        &tag[pos + 1..]
    } else {
        tag
    }
}

/// SVG/CSS ASCII whitespace: space, tab, line feed, form feed, carriage return.
/// Non-ASCII whitespace (e.g. U+00A0) makes a number unreadable in Chrome.
pub(super) const SVG_WS: &[char] = &[' ', '\t', '\n', '\x0C', '\r'];

pub(super) fn trim_svg_ws(s: &str) -> &str {
    s.trim_matches(SVG_WS)
}

/// Parse an untrimmed SVG/CSS finite ASCII number (`[+-]?([0-9]+(\.[0-9]+)?|\.[0-9]+)([eE][+-]?[0-9]+)?`).
/// A point wants a digit after it: `5.` is no number to a browser. The readers that find a
/// number inside a list or before a unit take the point too, and end here.
/// Rejects surrounding whitespace, underscores, non-ASCII digits, `NaN`, and `±inf`.
pub(super) fn parse_svg_number_strict(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int_start = i;
    while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
    let mut any = i > int_start;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
        if i == frac_start { return None; }
        any = true;
    }
    if !any { return None; }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) { i += 1; }
        let exp_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
        if i == exp_start { return None; }
    }
    if i != b.len() { return None; }
    // The single `f64::parse` backing the unified SVG number parser (above loop validates ASCII syntax).
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Parse an SVG numeric attribute string: trims SVG ASCII whitespace ONLY and
/// applies [`parse_svg_number_strict`].
pub(super) fn parse_svg_number(s: &str) -> Option<f64> {
    parse_svg_number_strict(trim_svg_ws(s))
}

/// Parse an SVG number or percentage (`50%` → `0.5`). Space before `%` (`50 %`)
/// is rejected because the prefix is parsed without re-trimming.
pub(super) fn parse_svg_number_or_pct(s: &str) -> Option<f64> {
    let t = trim_svg_ws(s);
    if let Some(p) = t.strip_suffix('%') {
        parse_svg_number_strict(p).map(|v| v / 100.0)
    } else {
        parse_svg_number_strict(t)
    }
}

/// The number `name` says. `inf` and `nan` are rejected, and only SVG ASCII
/// whitespace around the number is stripped.
fn get_f(node: &XmlNode, name: &str, default: f64) -> f64 {
    node.attrs.get(name)
        .and_then(|s| parse_svg_number(s))
        .unwrap_or(default)
}

fn get_s<'a>(node: &'a XmlNode, name: &str, default: &'a str) -> &'a str {
    node.attrs.get(name).map(|s| s.as_str()).unwrap_or(default)
}

/// Split an SVG comma-or-whitespace separated token list (`stroke-dasharray`),
/// refusing leading, trailing, or consecutive commas (`10,,5`, `10,5,`, `,10,5`),
/// while keeping parenthesized expressions like `calc(10px + 5px)` intact.
pub(super) fn split_comma_wsp(raw: &str) -> Option<Vec<&str>> {
    let mut s = trim_svg_ws(raw);
    if s.is_empty() {
        return Some(Vec::new());
    }
    if s.starts_with(',') {
        return None;
    }
    let mut out = Vec::new();
    while !s.is_empty() {
        let mut depth = 0usize;
        let mut end = s.len();
        for (idx, b) in s.bytes().enumerate() {
            if b == b'(' {
                depth += 1;
            } else if b == b')' {
                if depth == 0 {
                    return None;
                }
                depth -= 1;
            } else if depth == 0 && (b == b',' || matches!(b, b' ' | b'\t' | b'\n' | 0x0C | b'\r')) {
                end = idx;
                break;
            }
        }
        if depth != 0 || end == 0 {
            return None;
        }
        out.push(&s[..end]);
        s = trim_svg_ws(&s[end..]);
        if s.is_empty() {
            break;
        }
        if let Some(after) = s.strip_prefix(',') {
            s = trim_svg_ws(after);
            if s.is_empty() || s.starts_with(',') {
                return None;
            }
        }
    }
    Some(out)
}

/// Parse an SVG `<list-of-numbers>` (`rotate`, etc.): whitespace, single comma
/// with optional surrounding whitespace, or packed numbers (`20-40`, `.5.5`).
/// Refuses leading/trailing/consecutive commas and any non-numeric token.
fn parse_svg_number_list(raw: &str) -> Option<Vec<f64>> {
    let mut s = trim_svg_ws(raw);
    if s.is_empty() {
        return Some(Vec::new());
    }
    if s.starts_with(',') {
        return None;
    }
    let mut out = Vec::new();
    while !s.is_empty() {
        let b = s.as_bytes();
        let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
        let int_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
        let mut any = i > int_start;
        if b.get(i) == Some(&b'.') {
            i += 1;
            let frac_start = i;
            while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
            any |= i > frac_start;
        }
        if !any {
            return None;
        }
        if matches!(b.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(b.get(j), Some(b'+' | b'-')) { j += 1; }
            let exp_start = j;
            while b.get(j).is_some_and(u8::is_ascii_digit) { j += 1; }
            if j > exp_start { i = j; }
        }
        let v = parse_svg_number_strict(&s[..i])?;
        out.push(v);
        s = trim_svg_ws(&s[i..]);
        if s.is_empty() {
            break;
        }
        if let Some(after) = s.strip_prefix(',') {
            s = trim_svg_ws(after);
            // One comma after the last number is no harm to a browser.
            if s.starts_with(',') {
                return None;
            }
        }
    }
    Some(out)
}

fn parse_color(s: &str) -> Option<Color> {
    color4::parse_css_color4(s)
}

fn is_css_wide_keyword(s: &str) -> bool {
    matches!(trim_svg_ws(s).to_ascii_lowercase().as_str(), "inherit" | "initial" | "unset" | "revert")
}

/// Whether `s` is a valid CSS `color` value (not an unknown name).
pub(super) fn is_valid_color_value(s: &str) -> bool {
    color4::parse_css_color4_raw(s, Some(color4::BLACK_CSS)).is_some()
}

/// Whether `s` is a valid SVG `fill`/`stroke` paint value.
pub(super) fn is_valid_paint_value(s: &str) -> bool {
    let t = trim_svg_ws(s);
    if t.eq_ignore_ascii_case("none") {
        return true;
    }
    if t.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("url(")) {
        let Some((_, _, rest)) = split_paint_url(t) else { return false };
        return rest.is_empty()
            || rest.eq_ignore_ascii_case("none")
            || is_valid_color_value(rest);
    }
    is_valid_color_value(t)
}

/// Text elements (`<text>`, `<tspan>`, `<textPath>`) do not carry a
/// `fill_gradient` in the model; ask the same standard-gradient reader as
/// shapes so degenerate gradients resolve in one place (rows 677, 740).
fn parse_text_fill(node: &XmlNode) -> Option<Fill> {
    let val = node.attrs.get("fill")?;
    if trim_svg_ws(val).eq_ignore_ascii_case("none") {
        return None;
    }
    if let Some(gid) = paint_url_id(val)
        && let Some(def) = STD_GRADIENTS.with(|c| c.borrow().get(gid.as_str()).cloned())
    {
        match resolve_std_gradient(&def, None, false) {
            StdGradientPaint::Solid(color, stop_alpha) | StdGradientPaint::FirstStop(color, stop_alpha) => {
                let opacity = get_f(node, "fill-opacity", 1.0) * stop_alpha;
                return Some(Fill { color, opacity });
            }
            StdGradientPaint::Empty => return None,
            StdGradientPaint::Fallback | StdGradientPaint::Gradient(_) => {}
        }
    }
    parse_fill(node)
}

fn parse_fill(node: &XmlNode) -> Option<Fill> {
    let val = node.attrs.get("fill")?;
    if trim_svg_ws(val).eq_ignore_ascii_case("none") {
        return None;
    }
    let opacity = get_f(node, "fill-opacity", 1.0);
    // `url(#g) <colour>`: the colour is SVG's fallback paint and is the
    // element's own fill; a bare `url(#g)` has none (I1b-2).
    let val = match paint_url_id(val) {
        Some(_) => paint_fallback(val),
        None => val.as_str(),
    };
    Some(Fill { color: parse_color(val)?, opacity })
}

fn parse_stroke(node: &XmlNode) -> Option<Stroke> {
    let val = node.attrs.get("stroke")?;
    if trim_svg_ws(val).eq_ignore_ascii_case("none") {
        return None;
    }
    // `url(#g) <colour>` strokes with a gradient whose WIDTH, caps and joins
    // live on the Stroke, so a bare `url(#g)` still yields one: its colour is
    // the fallback when given, else black (I1b-2).
    let color = match paint_url_id(val) {
        Some(_) => parse_color(paint_fallback(val)).unwrap_or(Color::BLACK),
        None => parse_color(val)?,
    };
    let width = pt(get_f(node, "stroke-width", 1.0));
    let lc = match get_s(node, "stroke-linecap", "butt") {
        "round" => LineCap::Round,
        "square" => LineCap::Square,
        _ => LineCap::Butt,
    };
    let lj = match get_s(node, "stroke-linejoin", "miter") {
        "round" => LineJoin::Round,
        "bevel" => LineJoin::Bevel,
        _ => LineJoin::Miter,
    };
    let opacity = get_f(node, "stroke-opacity", 1.0);
    // `stroke-dasharray` accepts commas, whitespace, or both as separators
    // (SVG 1.1 "list of lengths"), and `none` for no dashing. Values arrive in
    // px and are stored in pt. The model holds at most SIX, so a longer list
    // from a foreign file is TRUNCATED rather than silently reinterpreted —
    // mirrored in JasSwift so the two ports keep the same ceiling.
    let (dash_pattern, dash_len) = {
        let mut arr = [0.0f64; 6];
        let mut n = 0usize;
        let raw = get_s(node, "stroke-dasharray", "");
        if !trim_svg_ws(raw).eq_ignore_ascii_case("none")
            && let Some(toks) = split_comma_wsp(raw)
        {
            for tok in toks {
                match parse_svg_number_strict(tok) {
                    Some(v) => {
                        if n < 6 {
                            arr[n] = pt(v);
                            n += 1;
                        }
                    }
                    None => { n = 0; break; }
                }
            }
        }
        (arr, n as u8)
    };
    let dash_offset = match parse_svg_number(get_s(node, "stroke-dashoffset", "")) {
        Some(v) if v != 0.0 => pt(v),
        _ => 0.0,
    };
    let miter_limit = get_f(node, "stroke-miterlimit", default_miter_limit());
    let dash_align_anchors = matches!(
        trim_svg_ws(get_s(node, "data-jas-dash-align-anchors", "")),
        "true" | "1"
    );
    // Arrowheads — round-tripped from the `jas:` namespace (see stroke_attr).
    // Each defaults to its identity value when the attr is absent (plain SVG).
    let start_arrow = Arrowhead::from_str(get_s(node, "jas:start-arrow", "none"));
    let end_arrow = Arrowhead::from_str(get_s(node, "jas:end-arrow", "none"));
    let start_arrow_scale = get_f(node, "jas:start-arrow-scale", 100.0);
    let end_arrow_scale = get_f(node, "jas:end-arrow-scale", 100.0);
    let arrow_align = match get_s(node, "jas:arrow-align", "tip_at_end") {
        "center_at_end" => ArrowAlign::CenterAtEnd,
        _ => ArrowAlign::TipAtEnd,
    };
    let align = match get_s(node, "jas:stroke-align", "") {
        "inside" => StrokeAlign::Inside,
        "outside" => StrokeAlign::Outside,
        _ => StrokeAlign::Center,
    };
    Some(Stroke { color, width, linecap: lc, linejoin: lj, miter_limit, align, dash_pattern, dash_len, dash_offset, dash_align_anchors, start_arrow, end_arrow, start_arrow_scale, end_arrow_scale, arrow_align, opacity })
}

/// A `transform` attribute: a LIST of functions (SVG 1.1 §7.6), composed so
/// the RIGHTMOST applies first — `translate(10,0) rotate(90)` rotates, then
/// translates. Every function SVG defines is read: `matrix`, `translate`,
/// `scale`, `rotate` (with its optional centre), `skewX`, `skewY`. Lengths
/// (translations, the rotate centre, the matrix's e/f) are user units and go
/// through [`pt`]; the rest are unitless.
///
/// A list with any function this cannot read imports as NO transform rather
/// than as the part it could read, which would place the element somewhere
/// the file never put it.
fn parse_transform(node: &XmlNode) -> Option<Transform> {
    parse_transform_str(node.attrs.get("transform")?, true)
}

fn parse_transform_str(val: &str, scale_lengths: bool) -> Option<Transform> {
    // `None` until the first function, which is then taken AS IS: composing
    // it onto the identity would compute `1*(-0) + 0*1 = +0` and lose the
    // sign of a zero entry, and a saved matrix must reopen bit-exactly.
    let len = |v: f64| if scale_lengths { pt(v) } else { v };
    let mut acc: Option<Transform> = None;
    let mut rest = trim_svg_ws(val);
    while !rest.is_empty() {
        if acc.is_some() {
            let after_ws = rest.trim_start_matches(SVG_WS);
            rest = after_ws.strip_prefix(',').unwrap_or(after_ws).trim_start_matches(SVG_WS);
        }
        let open = rest.find('(')?;
        let name = rest[..open].trim_end_matches(SVG_WS);
        let close = rest[open..].find(')')? + open;
        let args = foreign::Numbers::new(&rest[open + 1..close]).all()?;
        let f = match (name, args.as_slice()) {
            ("matrix", [a, b, c, d, e, f]) => Transform { a: *a, b: *b, c: *c, d: *d, e: len(*e), f: len(*f) },
            ("translate", [tx]) => Transform::translate(len(*tx), 0.0),
            ("translate", [tx, ty]) => Transform::translate(len(*tx), len(*ty)),
            ("scale", [sx]) => Transform::scale(*sx, *sx),
            ("scale", [sx, sy]) => Transform::scale(*sx, *sy),
            ("rotate", [a]) => Transform::rotate(*a),
            ("rotate", [a, cx, cy]) => Transform::rotate(*a).around_point(len(*cx), len(*cy)),
            ("skewX", [a]) => Transform::shear(a.to_radians().tan(), 0.0),
            ("skewY", [a]) => Transform::shear(0.0, a.to_radians().tan()),
            _ => return None,
        };
        acc = Some(match acc {
            None => f,
            Some(a) => a.multiply(&f),
        });
        rest = &rest[close + 1..];
    }
    acc
}

/// Whether a saved compound shape says it was written under the schema in which
/// its operands are drawn through their own transforms. An absent or unreadable
/// `data-jas-schema` is an old file.
fn says_current_compound_schema(node: &XmlNode) -> bool {
    // Integer schema version counter, not an SVG floating-point attribute.
    node.attrs.get("data-jas-schema").and_then(|v| v.parse::<u32>().ok())
        .is_some_and(|v| v >= crate::geometry::live::COMPOUND_SCHEMA)
}

/// Parse a `matrix(a,b,c,d,e,f)` value from the named attribute, returning
/// `None` when the attribute is absent or malformed. Used for the Symbols P4
/// instance transform (data-jas-instance-transform); e/f are converted from px
/// to pt to match the common transform attr (SYMBOLS.md §4 / Fork F2).
fn parse_matrix_attr(node: &XmlNode, attr: &str) -> Option<Transform> {
    let val = trim_svg_ws(node.attrs.get(attr)?);
    let inner = val.strip_prefix("matrix(")?.strip_suffix(')')?;
    let parts = foreign::Numbers::new(inner).all()?;
    let [a, b, c, d, e, f] = parts.as_slice() else { return None; };
    Some(Transform { a: *a, b: *b, c: *c, d: *d, e: pt(*e), f: pt(*f) })
}

fn parse_opacity(node: &XmlNode) -> f64 {
    get_f(node, "opacity", 1.0)
}

fn parse_common(node: &XmlNode) -> CommonProps {
    CommonProps {
        opacity: parse_opacity(node),
        mode: kept::blend_mode(node),
        transform: parse_transform(node),
        // LOCKSVG (2026-07-28): the workspace-private lock flag, written by
        // `id_lock_attrs` above. It was hard-coded `false` here from the day
        // this function was written, which is why locking a layer, saving and
        // reopening lost the protection entirely — and why every SVG-seeded
        // fixture in the shared corpus was blind to lock as a precondition.
        // Only the exact string "true" locks: a foreign or malformed value
        // must not silently protect artwork the artist never protected.
        locked: node.attrs.get("jas:locked").map(|v| v == "true").unwrap_or(false),
        visibility: kept::visibility(node),
        mask: None,
        tool_origin: node.attrs.get("jas:tool-origin").cloned(),
        // User-visible name. Read inkscape:label attribute first
        // (matches what we write); fall back to a <title> child for
        // interop with tools that round-trip via the standard
        // accessibility element. LYR-091 enabler.
        name: node.attrs.get("inkscape:label").cloned()
            .or_else(|| node.children.iter()
                .find(|c| c.tag == "title")
                .map(|c| c.text.clone()))
            .filter(|s| !s.is_empty()),
        // Stable identity. Read the standard SVG `id` attribute (what
        // our writer emits via id_attr); absent -> None. Reading a
        // foreign id is fine. Mirrors the inkscape:label name read above.
        id: node.attrs.get("id").cloned().filter(|s| !s.is_empty()),
    }
}

fn parse_points(s: &str) -> Vec<(f64, f64)> {
    foreign::Numbers::new(s).points_list().chunks_exact(2).map(|p| (pt(p[0]), pt(p[1]))).collect()
}

// ---------------------------------------------------------------------------
// Path d-attribute parser (SVG 2 section 9.3.9)
// ---------------------------------------------------------------------------

/// Byte cursor for SVG 2 path data. Matches browser error handling: a path must
/// begin with `M`/`m`, and parsing stops at the first syntax fault while
/// keeping every complete segment parsed before it.
struct PathCursor<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> PathCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self { b: s.as_bytes(), i: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn is_wsp(c: u8) -> bool {
        matches!(c, b' ' | b'\t' | b'\n' | 0x0C | b'\r')
    }

    fn skip_wsp(&mut self) {
        while self.i < self.b.len() && Self::is_wsp(self.b[self.i]) {
            self.i += 1;
        }
    }

    fn skip_comma_wsp(&mut self) {
        self.skip_wsp();
        if self.peek() == Some(b',') {
            self.i += 1;
            self.skip_wsp();
        }
    }

    fn next_num(&mut self) -> Option<f64> {
        let start = self.i;
        if matches!(self.peek(), Some(b'+' | b'-')) {
            self.i += 1;
        }
        let int_start = self.i;
        while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
            self.i += 1;
        }
        let has_int = self.i > int_start;
        if self.peek() == Some(b'.') {
            self.i += 1;
            let frac_start = self.i;
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i == frac_start {
                return None;
            }
        } else if !has_int {
            return None;
        }
        // Chrome's SVG number parser only enters the exponent branch when a
        // character follows `e`/`E` (so `L79 76e` at EOF keeps `76` and stops
        // at `e`, whereas `L79 76e V7` stops before the `L`).
        if self.i + 1 < self.b.len() && matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            let exp_start = self.i;
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i == exp_start {
                return None;
            }
        }
        let s = std::str::from_utf8(&self.b[start..self.i]).ok()?;
        // Path `d` cursor: ASCII digits/dot/exponent already validated above, plus finite & f32 range check below.
        let v: f64 = s.parse().ok()?;
        if !v.is_finite() || !(v as f32).is_finite() {
            return None;
        }
        self.skip_comma_wsp();
        Some(v)
    }

    /// An arc flag is a single `'0'` or `'1'` digit (`a2 2 0 012 2`).
    fn next_flag(&mut self) -> Option<bool> {
        let flag = match self.peek() {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return None,
        };
        self.i += 1;
        self.skip_comma_wsp();
        Some(flag)
    }
}

fn is_path_cmd(c: u8) -> bool {
    matches!(
        c,
        b'M' | b'm' | b'L' | b'l' | b'H' | b'h' | b'V' | b'v'
            | b'C' | b'c' | b'S' | b's' | b'Q' | b'q' | b'T' | b't'
            | b'A' | b'a' | b'Z' | b'z'
    )
}

/// Reverse plain-segment path geometry for SVG 2 `<textPath side="right">`:
/// reverse every subpath's segments and emit subpaths in reverse order so text
/// flows from the end to the start (`parse_path_d` expands S/T/A via
/// `plain_segments`).
pub(super) fn reverse_path_commands(cmds: &[PathCommand]) -> Vec<PathCommand> {
    struct Subpath {
        start: (f64, f64),
        end: (f64, f64),
        segs: Vec<((f64, f64), PathCommand)>,
        closed: bool,
    }
    let mut subpaths: Vec<Subpath> = Vec::new();
    let (mut cur_x, mut cur_y) = (0.0, 0.0);
    let (mut start_x, mut start_y) = (0.0, 0.0);
    let mut has_subpath = false;
    let mut cur_segs: Vec<((f64, f64), PathCommand)> = Vec::new();

    let flush = |closed: bool,
                 has_subpath: &mut bool,
                 cur_segs: &mut Vec<((f64, f64), PathCommand)>,
                 subpaths: &mut Vec<Subpath>,
                 start_x: f64,
                 start_y: f64,
                 cur_x: f64,
                 cur_y: f64| {
        if *has_subpath {
            subpaths.push(Subpath {
                start: (start_x, start_y),
                end: (cur_x, cur_y),
                segs: std::mem::take(cur_segs),
                closed,
            });
            *has_subpath = false;
        }
    };

    for cmd in cmds {
        match *cmd {
            PathCommand::MoveTo { x, y } => {
                flush(false, &mut has_subpath, &mut cur_segs, &mut subpaths, start_x, start_y, cur_x, cur_y);
                cur_x = x;
                cur_y = y;
                start_x = x;
                start_y = y;
                has_subpath = true;
            }
            PathCommand::LineTo { x, y }
            | PathCommand::CurveTo { x, y, .. }
            | PathCommand::QuadTo { x, y, .. } => {
                if !has_subpath {
                    start_x = cur_x;
                    start_y = cur_y;
                    has_subpath = true;
                }
                cur_segs.push(((cur_x, cur_y), cmd.clone()));
                cur_x = x;
                cur_y = y;
            }
            PathCommand::ClosePath => {
                if has_subpath {
                    if (cur_x - start_x).abs() > 1e-9 || (cur_y - start_y).abs() > 1e-9 {
                        cur_segs.push(((cur_x, cur_y), PathCommand::LineTo { x: start_x, y: start_y }));
                    }
                    cur_x = start_x;
                    cur_y = start_y;
                    flush(true, &mut has_subpath, &mut cur_segs, &mut subpaths, start_x, start_y, cur_x, cur_y);
                }
            }
            _ => {}
        }
    }
    flush(false, &mut has_subpath, &mut cur_segs, &mut subpaths, start_x, start_y, cur_x, cur_y);

    if subpaths.iter().any(|sp| !sp.segs.is_empty()) {
        subpaths.retain(|sp| !sp.segs.is_empty());
    }

    let mut out = Vec::with_capacity(cmds.len());
    for sp in subpaths.into_iter().rev() {
        let (mx, my) = if sp.closed { sp.start } else { sp.end };
        out.push(PathCommand::MoveTo { x: mx, y: my });
        for ((p0x, p0y), seg) in sp.segs.into_iter().rev() {
            match seg {
                PathCommand::LineTo { .. } => out.push(PathCommand::LineTo { x: p0x, y: p0y }),
                PathCommand::CurveTo { x1, y1, x2, y2, .. } => {
                    out.push(PathCommand::CurveTo { x1: x2, y1: y2, x2: x1, y2: y1, x: p0x, y: p0y });
                }
                PathCommand::QuadTo { x1, y1, .. } => {
                    out.push(PathCommand::QuadTo { x1, y1, x: p0x, y: p0y });
                }
                _ => {}
            }
        }
        if sp.closed {
            out.push(PathCommand::ClosePath);
        }
    }
    out
}

fn parse_path_d(d: &str) -> Vec<PathCommand> {
    read_path_d(d).0
}

/// The segments before the first fault, and whether there is no fault: the text is
/// one whole path, or no text at all.
fn read_path_d(d: &str) -> (Vec<PathCommand>, bool) {
    let mut cur = PathCursor::new(d);
    cur.skip_wsp();
    if !matches!(cur.peek(), Some(b'M' | b'm')) {
        return (Vec::new(), cur.peek().is_none());
    }

    let mut commands = Vec::new();
    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;
    let mut start_x = 0.0_f64;
    let mut start_y = 0.0_f64;
    let mut cmd: u8 = 0;
    let mut read = 0; // where the last whole segment ends

    while let Some(c) = cur.peek() {
        if is_path_cmd(c) {
            cmd = c;
            cur.i += 1;
            cur.skip_wsp();
        } else if matches!(cmd, 0 | b'Z' | b'z') {
            break;
        }

        match cmd {
            b'Z' | b'z' => {
                commands.push(PathCommand::ClosePath);
                cur_x = start_x;
                cur_y = start_y;
            }
            b'M' => {
                let (Some(x), Some(y)) = (cur.next_num(), cur.next_num()) else { break };
                commands.push(PathCommand::MoveTo { x: pt(x), y: pt(y) });
                cur_x = x; cur_y = y;
                start_x = x; start_y = y;
                cmd = b'L'; // implicit lineto after moveto
            }
            b'm' => {
                let (Some(dx), Some(dy)) = (cur.next_num(), cur.next_num()) else { break };
                let (x, y) = (cur_x + dx, cur_y + dy);
                commands.push(PathCommand::MoveTo { x: pt(x), y: pt(y) });
                cur_x = x; cur_y = y;
                start_x = x; start_y = y;
                cmd = b'l';
            }
            b'L' => {
                let (Some(x), Some(y)) = (cur.next_num(), cur.next_num()) else { break };
                commands.push(PathCommand::LineTo { x: pt(x), y: pt(y) });
                cur_x = x; cur_y = y;
            }
            b'l' => {
                let (Some(dx), Some(dy)) = (cur.next_num(), cur.next_num()) else { break };
                let (x, y) = (cur_x + dx, cur_y + dy);
                commands.push(PathCommand::LineTo { x: pt(x), y: pt(y) });
                cur_x = x; cur_y = y;
            }
            b'H' => {
                let Some(x) = cur.next_num() else { break };
                commands.push(PathCommand::LineTo { x: pt(x), y: pt(cur_y) });
                cur_x = x;
            }
            b'h' => {
                let Some(dx) = cur.next_num() else { break };
                let x = cur_x + dx;
                commands.push(PathCommand::LineTo { x: pt(x), y: pt(cur_y) });
                cur_x = x;
            }
            b'V' => {
                let Some(y) = cur.next_num() else { break };
                commands.push(PathCommand::LineTo { x: pt(cur_x), y: pt(y) });
                cur_y = y;
            }
            b'v' => {
                let Some(dy) = cur.next_num() else { break };
                let y = cur_y + dy;
                commands.push(PathCommand::LineTo { x: pt(cur_x), y: pt(y) });
                cur_y = y;
            }
            b'C' => {
                let Some(x1) = cur.next_num() else { break };
                let Some(y1) = cur.next_num() else { break };
                let Some(x2) = cur.next_num() else { break };
                let Some(y2) = cur.next_num() else { break };
                let Some(x) = cur.next_num() else { break };
                let Some(y) = cur.next_num() else { break };
                commands.push(PathCommand::CurveTo {
                    x1: pt(x1), y1: pt(y1), x2: pt(x2), y2: pt(y2), x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            b'c' => {
                let Some(dx1) = cur.next_num() else { break };
                let Some(dy1) = cur.next_num() else { break };
                let Some(dx2) = cur.next_num() else { break };
                let Some(dy2) = cur.next_num() else { break };
                let Some(dx) = cur.next_num() else { break };
                let Some(dy) = cur.next_num() else { break };
                let (x1, y1) = (cur_x + dx1, cur_y + dy1);
                let (x2, y2) = (cur_x + dx2, cur_y + dy2);
                let (x, y) = (cur_x + dx, cur_y + dy);
                commands.push(PathCommand::CurveTo {
                    x1: pt(x1), y1: pt(y1), x2: pt(x2), y2: pt(y2), x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            b'S' => {
                let Some(x2) = cur.next_num() else { break };
                let Some(y2) = cur.next_num() else { break };
                let Some(x) = cur.next_num() else { break };
                let Some(y) = cur.next_num() else { break };
                commands.push(PathCommand::SmoothCurveTo {
                    x2: pt(x2), y2: pt(y2), x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            b's' => {
                let Some(dx2) = cur.next_num() else { break };
                let Some(dy2) = cur.next_num() else { break };
                let Some(dx) = cur.next_num() else { break };
                let Some(dy) = cur.next_num() else { break };
                let (x2, y2) = (cur_x + dx2, cur_y + dy2);
                let (x, y) = (cur_x + dx, cur_y + dy);
                commands.push(PathCommand::SmoothCurveTo {
                    x2: pt(x2), y2: pt(y2), x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            b'Q' => {
                let Some(x1) = cur.next_num() else { break };
                let Some(y1) = cur.next_num() else { break };
                let Some(x) = cur.next_num() else { break };
                let Some(y) = cur.next_num() else { break };
                commands.push(PathCommand::QuadTo {
                    x1: pt(x1), y1: pt(y1), x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            b'q' => {
                let Some(dx1) = cur.next_num() else { break };
                let Some(dy1) = cur.next_num() else { break };
                let Some(dx) = cur.next_num() else { break };
                let Some(dy) = cur.next_num() else { break };
                let (x1, y1) = (cur_x + dx1, cur_y + dy1);
                let (x, y) = (cur_x + dx, cur_y + dy);
                commands.push(PathCommand::QuadTo {
                    x1: pt(x1), y1: pt(y1), x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            b'T' => {
                let (Some(x), Some(y)) = (cur.next_num(), cur.next_num()) else { break };
                commands.push(PathCommand::SmoothQuadTo { x: pt(x), y: pt(y) });
                cur_x = x; cur_y = y;
            }
            b't' => {
                let (Some(dx), Some(dy)) = (cur.next_num(), cur.next_num()) else { break };
                let (x, y) = (cur_x + dx, cur_y + dy);
                commands.push(PathCommand::SmoothQuadTo { x: pt(x), y: pt(y) });
                cur_x = x; cur_y = y;
            }
            b'A' => {
                let Some(rx) = cur.next_num() else { break };
                let Some(ry) = cur.next_num() else { break };
                let Some(rotation) = cur.next_num() else { break };
                let Some(large_arc) = cur.next_flag() else { break };
                let Some(sweep) = cur.next_flag() else { break };
                let Some(x) = cur.next_num() else { break };
                let Some(y) = cur.next_num() else { break };
                commands.push(PathCommand::ArcTo {
                    rx: pt(rx), ry: pt(ry), x_rotation: rotation,
                    large_arc, sweep, x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            b'a' => {
                let Some(rx) = cur.next_num() else { break };
                let Some(ry) = cur.next_num() else { break };
                let Some(rotation) = cur.next_num() else { break };
                let Some(large_arc) = cur.next_flag() else { break };
                let Some(sweep) = cur.next_flag() else { break };
                let Some(dx) = cur.next_num() else { break };
                let Some(dy) = cur.next_num() else { break };
                let (x, y) = (cur_x + dx, cur_y + dy);
                commands.push(PathCommand::ArcTo {
                    rx: pt(rx), ry: pt(ry), x_rotation: rotation,
                    large_arc, sweep, x: pt(x), y: pt(y),
                });
                cur_x = x; cur_y = y;
            }
            _ => break,
        }
        read = cur.i;
    }
    (crate::geometry::path_ops::plain_segments(&commands), read == d.len())
}

// ---------------------------------------------------------------------------
// Parse SVG element tree to Document elements
// ---------------------------------------------------------------------------

/// The model's spelling of an SVG `text-anchor`: `middle` and `end` are kept,
/// and `start`, an absent attribute or anything unknown is the empty default,
/// so a file that says `start` reads exactly like one that says nothing.
fn text_anchor_from_attr(v: &str) -> String {
    match trim_svg_ws(v) {
        "middle" => "middle".to_string(),
        "end" => "end".to_string(),
        _ => String::new(),
    }
}

#[derive(Default)]
struct SvgMaskDefs {
    clip_paths: HashMap<String, XmlNode>,
    saved_masks: HashMap<String, XmlNode>,
    visiting_clips: Vec<String>,
    visiting_masks: Vec<String>,
}

thread_local! {
    static SVG_MASK_DEFS: std::cell::RefCell<SvgMaskDefs> = std::cell::RefCell::new(SvgMaskDefs::default());
}

struct SvgMasksScope(SvgMaskDefs);

impl SvgMasksScope {
    fn enter(root: &XmlNode) -> Self {
        let mut defs = SvgMaskDefs::default();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            let tag = strip_ns(&node.tag);
            if let Some(id) = node.attrs.get("id").filter(|s| !s.is_empty()) {
                if tag == "clipPath" {
                    defs.clip_paths.entry(id.clone()).or_insert_with(|| node.clone());
                } else if tag == "mask" {
                    defs.saved_masks.entry(id.clone()).or_insert_with(|| node.clone());
                }
            }
            for child in node.children.iter().rev() {
                stack.push(child);
            }
        }
        SvgMasksScope(SVG_MASK_DEFS.with(|c| c.replace(defs)))
    }
}

impl Drop for SvgMasksScope {
    fn drop(&mut self) {
        let prev = std::mem::take(&mut self.0);
        SVG_MASK_DEFS.with(|c| *c.borrow_mut() = prev);
    }
}

fn is_jas_saved_mask(node: &XmlNode) -> bool {
    node.attrs.get("id").is_some_and(|id| id.starts_with("jas-m"))
        || jas_attr(&node.attrs, "clip").is_some()
        || jas_attr(&node.attrs, "invert").is_some()
        || jas_attr(&node.attrs, "disabled").is_some()
        || jas_attr(&node.attrs, "linked").is_some()
        || jas_attr(&node.attrs, "unlink-transform").is_some()
}

fn mul_svg_transform(p: &Transform, q: &Transform) -> Transform {
    Transform {
        a: p.a * q.a + p.c * q.b,
        b: p.b * q.a + p.d * q.b,
        c: p.a * q.c + p.c * q.d,
        d: p.b * q.c + p.d * q.d,
        e: p.a * q.e + p.c * q.f + p.e,
        f: p.b * q.e + p.d * q.f + p.f,
    }
}

/// Convert a parsed shape inside `<clipPath>` into white opaque fill-only
/// mask artwork carrying `clip_rule` on `fill_rule` (converting evenodd
/// polygons/polylines to closed paths since only PathElem carries `fill_rule`).
fn normalize_clip_element(elem: Element, clip_rule_evenodd: bool) -> Element {
    let white_fill = Some(Fill::new(Color::new(1.0, 1.0, 1.0, 1.0)));
    let fill_rule = if clip_rule_evenodd { FillRule::EvenOdd } else { FillRule::NonZero };
    let clean_common = |mut c: CommonProps| -> CommonProps {
        c.opacity = 1.0;
        c.mode = BlendMode::Normal;
        c.visibility = Visibility::Preview;
        c.id = None;
        c
    };
    match elem {
        Element::Group(g) => Element::Group(GroupElem {
            children: g
                .children
                .into_iter()
                .map(|c| Rc::new(normalize_clip_element((*c).clone(), clip_rule_evenodd)))
                .collect(),
            common: clean_common(g.common),
            isolated_blending: false,
            knockout_group: false,
        }),
        Element::Layer(l) => Element::Group(GroupElem {
            children: l
                .children
                .into_iter()
                .map(|c| Rc::new(normalize_clip_element((*c).clone(), clip_rule_evenodd)))
                .collect(),
            common: clean_common(l.common),
            isolated_blending: false,
            knockout_group: false,
        }),
        Element::Rect(mut r) => {
            r.fill = white_fill;
            r.stroke = None;
            r.fill_gradient = None;
            r.stroke_gradient = None;
            r.common = clean_common(r.common);
            Element::Rect(r)
        }
        Element::Ellipse(mut e) => {
            e.fill = white_fill;
            e.stroke = None;
            e.fill_gradient = None;
            e.stroke_gradient = None;
            e.common = clean_common(e.common);
            Element::Ellipse(e)
        }
        Element::Path(mut p) => {
            p.fill = white_fill;
            p.stroke = None;
            p.fill_gradient = None;
            p.stroke_gradient = None;
            p.fill_rule = fill_rule;
            p.common = clean_common(p.common);
            Element::Path(p)
        }
        Element::Polygon(mut pg) => {
            let common = clean_common(pg.common);
            if clip_rule_evenodd {
                let mut d = Vec::with_capacity(pg.points.len() + 1);
                for (i, &(x, y)) in pg.points.iter().enumerate() {
                    if i == 0 {
                        d.push(PathCommand::MoveTo { x, y });
                    } else {
                        d.push(PathCommand::LineTo { x, y });
                    }
                }
                if !d.is_empty() {
                    d.push(PathCommand::ClosePath);
                }
                Element::Path(PathElem {
                    d,
                    fill: white_fill,
                    stroke: None,
                    width_points: Vec::new(),
                    common,
                    fill_gradient: None,
                    stroke_gradient: None,
                    stroke_brush: None,
                    stroke_brush_overrides: None,
                    fill_rule: FillRule::EvenOdd,
                })
            } else {
                pg.fill = white_fill;
                pg.stroke = None;
                pg.fill_gradient = None;
                pg.stroke_gradient = None;
                pg.common = common;
                Element::Polygon(pg)
            }
        }
        Element::Polyline(mut pl) => {
            let common = clean_common(pl.common);
            if clip_rule_evenodd {
                let mut d = Vec::with_capacity(pl.points.len() + 1);
                for (i, &(x, y)) in pl.points.iter().enumerate() {
                    if i == 0 {
                        d.push(PathCommand::MoveTo { x, y });
                    } else {
                        d.push(PathCommand::LineTo { x, y });
                    }
                }
                if !d.is_empty() {
                    d.push(PathCommand::ClosePath);
                }
                Element::Path(PathElem {
                    d,
                    fill: white_fill,
                    stroke: None,
                    width_points: Vec::new(),
                    common,
                    fill_gradient: None,
                    stroke_gradient: None,
                    stroke_brush: None,
                    stroke_brush_overrides: None,
                    fill_rule: FillRule::EvenOdd,
                })
            } else {
                pl.fill = white_fill;
                pl.stroke = None;
                pl.fill_gradient = None;
                pl.stroke_gradient = None;
                pl.common = common;
                Element::Polyline(pl)
            }
        }
        Element::Text(mut t) => {
            t.fill = white_fill;
            t.stroke = None;
            for ts in &mut t.tspans {
                ts.fill = None;
                ts.stroke = None;
            }
            t.common = clean_common(t.common);
            Element::Text(t)
        }
        Element::TextPath(mut tp) => {
            tp.fill = white_fill;
            tp.stroke = None;
            for ts in &mut tp.tspans {
                ts.fill = None;
                ts.stroke = None;
            }
            tp.common = clean_common(tp.common);
            Element::TextPath(tp)
        }
        Element::Line(mut l) => {
            l.stroke = None;
            l.stroke_gradient = None;
            l.common = clean_common(l.common);
            Element::Line(l)
        }
        Element::Live(mut lv) => {
            match &mut lv {
                crate::geometry::live::LiveVariant::CompoundShape(cs) => {
                    cs.fill = white_fill;
                    cs.stroke = None;
                }
                crate::geometry::live::LiveVariant::Reference(r) => {
                    r.fill = white_fill;
                    r.stroke = None;
                }
                crate::geometry::live::LiveVariant::Recorded(rec) => {
                    rec.fill = white_fill;
                    rec.stroke = None;
                }
                crate::geometry::live::LiveVariant::Generated(ge) => {
                    ge.fill = white_fill;
                    ge.stroke = None;
                }
                crate::geometry::live::LiveVariant::Transformed(t) => {
                    t.child = Rc::new(normalize_clip_element((*t.child).clone(), clip_rule_evenodd));
                }
            }
            *crate::geometry::live::LiveElement::common_mut(&mut lv) =
                clean_common(crate::geometry::live::LiveElement::common(&lv).clone());
            Element::Live(lv)
        }
    }
}

fn resolve_clip_path(clip_id: &str, target: &Element) -> Option<Mask> {
    let cp_node = SVG_MASK_DEFS.with(|c| {
        let mut d = c.borrow_mut();
        if d.visiting_clips.iter().any(|x| x == clip_id) {
            return None;
        }
        let n = d.clip_paths.get(clip_id).cloned()?;
        d.visiting_clips.push(clip_id.to_string());
        Some(n)
    })?;

    struct PopGuard;
    impl Drop for PopGuard {
        fn drop(&mut self) {
            SVG_MASK_DEFS.with(|c| { c.borrow_mut().visiting_clips.pop(); });
        }
    }
    let _pop = PopGuard;

    let obb = cp_node.attrs.get("clipPathUnits").is_some_and(|v| v == "objectBoundingBox");
    let cp_tf = parse_transform(&cp_node);
    let group_tf = if obb {
        let (bx, by, bw, bh) = crate::painter::element_render::gradient_bbox(target);
        if !(bw > 0.0 && bh > 0.0) {
            return Some(Mask {
                subtree: Box::new(Element::Group(GroupElem {
                    children: Vec::new(),
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })),
                clip: true,
                invert: false,
                disabled: false,
                linked: true,
                unlink_transform: None,
            });
        }
        let box_tf = Transform { a: bw, b: 0.0, c: 0.0, d: bh, e: bx, f: by };
        // Chrome verified: transform="T" on an objectBoundingBox <clipPath>
        // applies in user space outside the OBB box map (T * B).
        Some(match cp_tf {
            Some(t) => mul_svg_transform(&t, &box_tf),
            None => box_tf,
        })
    } else {
        cp_tf
    };

    let parent_clip_rule = cp_node.attrs.get("clip-rule").map(|s| trim_svg_ws(s)).unwrap_or("nonzero");
    let shapes: Vec<Element> = {
        let _obb_unit = obb.then(|| UserUnitScope::enter(1.0));
        let mut out = Vec::new();
        for child in &cp_node.children {
            if child.attrs.contains_key(foreign::CLIP_SKIP) {
                continue;
            }
            if child.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none")) {
                continue;
            }
            if child
                .attrs
                .get("visibility")
                .is_some_and(|v| matches!(trim_svg_ws(v), "hidden" | "collapse"))
            {
                continue;
            }
            let rule_node = if strip_ns(&child.tag) == "g" && child.children.len() == 1 {
                &child.children[0]
            } else {
                child
            };
            let c_rule = rule_node
                .attrs
                .get("clip-rule")
                .map(|s| trim_svg_ws(s))
                .filter(|s| s.eq_ignore_ascii_case("evenodd") || s.eq_ignore_ascii_case("nonzero"))
                .unwrap_or(parent_clip_rule);
            let evenodd = c_rule.eq_ignore_ascii_case("evenodd");
            if let Some(parsed) = parse_element(child) {
                if parsed.visibility() == Visibility::Invisible {
                    continue;
                }
                out.push(normalize_clip_element(parsed, evenodd));
            }
        }
        out
    };

    let mut subtree = if group_tf.is_some() || shapes.len() != 1 {
        Element::Group(GroupElem {
            children: shapes.into_iter().map(Rc::new).collect(),
            common: CommonProps { transform: group_tf, ..CommonProps::default() },
            isolated_blending: false,
            knockout_group: false,
        })
    } else {
        shapes.into_iter().next().unwrap()
    };

    // Clip-of-a-clip: `<clipPath id="c2" clip-path="url(#c1)">` intersects c2 with c1.
    if let Some(parent_cid) = cp_node.attrs.get("clip-path").and_then(|v| paint_url_id(v)) {
        if let Some(parent_mask) = resolve_clip_path(parent_cid.as_str(), target) {
            subtree.common_mut().mask = Some(Box::new(parent_mask));
        }
    }

    Some(Mask {
        subtree: Box::new(subtree),
        clip: true,
        invert: false,
        disabled: false,
        linked: true,
        unlink_transform: None,
    })
}

/// Recolor a mask subtree to white while keeping each leaf's alpha/opacity
/// (for SVG 2 `mask-type="alpha"` so luminance == alpha with no new model field).
fn recolor_alpha_mask_element(elem: Element) -> Element {
    let whiten_fill = |f: Fill| -> Fill {
        let (_, _, _, a) = f.color.to_rgba();
        Fill { color: Color::new(1.0, 1.0, 1.0, a), opacity: f.opacity }
    };
    let whiten_stroke = |mut s: Stroke| -> Stroke {
        let (_, _, _, a) = s.color.to_rgba();
        s.color = Color::new(1.0, 1.0, 1.0, a);
        s
    };
    match elem {
        Element::Group(mut g) => {
            g.children = g.children.into_iter().map(|c| Rc::new(recolor_alpha_mask_element((*c).clone()))).collect();
            Element::Group(g)
        }
        Element::Layer(mut l) => {
            l.children = l.children.into_iter().map(|c| Rc::new(recolor_alpha_mask_element((*c).clone()))).collect();
            Element::Layer(l)
        }
        Element::Rect(mut r) => {
            r.fill = r.fill.map(whiten_fill);
            r.stroke = r.stroke.map(whiten_stroke);
            r.fill_gradient = None;
            r.stroke_gradient = None;
            Element::Rect(r)
        }
        Element::Ellipse(mut e) => {
            e.fill = e.fill.map(whiten_fill);
            e.stroke = e.stroke.map(whiten_stroke);
            e.fill_gradient = None;
            e.stroke_gradient = None;
            Element::Ellipse(e)
        }
        Element::Path(mut p) => {
            p.fill = p.fill.map(whiten_fill);
            p.stroke = p.stroke.map(whiten_stroke);
            p.fill_gradient = None;
            p.stroke_gradient = None;
            Element::Path(p)
        }
        Element::Polygon(mut pg) => {
            pg.fill = pg.fill.map(whiten_fill);
            pg.stroke = pg.stroke.map(whiten_stroke);
            pg.fill_gradient = None;
            pg.stroke_gradient = None;
            Element::Polygon(pg)
        }
        Element::Polyline(mut pl) => {
            pl.fill = pl.fill.map(whiten_fill);
            pl.stroke = pl.stroke.map(whiten_stroke);
            pl.fill_gradient = None;
            pl.stroke_gradient = None;
            Element::Polyline(pl)
        }
        Element::Line(mut l) => {
            l.stroke = l.stroke.map(whiten_stroke);
            l.stroke_gradient = None;
            Element::Line(l)
        }
        Element::Text(mut t) => {
            t.fill = t.fill.map(whiten_fill);
            t.stroke = t.stroke.map(whiten_stroke);
            for ts in &mut t.tspans {
                if let Some(crate::geometry::tspan::TspanFill::Paint(f)) = ts.fill {
                    ts.fill = Some(crate::geometry::tspan::TspanFill::Paint(whiten_fill(f)));
                }
                if let Some(crate::geometry::tspan::TspanStroke::Paint(s)) = ts.stroke {
                    ts.stroke = Some(crate::geometry::tspan::TspanStroke::Paint(whiten_stroke(s)));
                }
            }
            Element::Text(t)
        }
        Element::TextPath(mut tp) => {
            tp.fill = tp.fill.map(whiten_fill);
            tp.stroke = tp.stroke.map(whiten_stroke);
            for ts in &mut tp.tspans {
                if let Some(crate::geometry::tspan::TspanFill::Paint(f)) = ts.fill {
                    ts.fill = Some(crate::geometry::tspan::TspanFill::Paint(whiten_fill(f)));
                }
                if let Some(crate::geometry::tspan::TspanStroke::Paint(s)) = ts.stroke {
                    ts.stroke = Some(crate::geometry::tspan::TspanStroke::Paint(whiten_stroke(s)));
                }
            }
            Element::TextPath(tp)
        }
        Element::Live(lv) => Element::Live(lv),
    }
}

fn mask_has_alpha_type(node: &XmlNode) -> bool {
    if node.attrs.get("mask-type").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("alpha")) {
        return true;
    }
    if let Some(style) = node.attrs.get("style") {
        for decl in split_css_declarations(style) {
            if let Some((k, v)) = decl.split_once(':') {
                if trim_svg_ws(k).eq_ignore_ascii_case("mask-type")
                    && trim_svg_ws(v).eq_ignore_ascii_case("alpha")
                {
                    return true;
                }
            }
        }
    }
    false
}

fn resolve_mask_crop_rect(m_node: &XmlNode, target: &Element) -> Option<(f64, f64, f64, f64)> {
    let has_explicit = ["x", "y", "width", "height"].iter().any(|k| m_node.attrs.contains_key(*k));
    if !has_explicit {
        return None;
    }
    let usu = m_node.attrs.get("maskUnits").is_some_and(|v| v == "userSpaceOnUse");
    // `foreign::settle_place` made each one a number.
    let [x, y, w, h] = ["x", "y", "width", "height"]
        .map(|k| m_node.attrs.get(k).and_then(|v| parse_svg_number_strict(v)).unwrap_or(0.0));
    let (rx, ry, rw, rh) = if usu {
        (pt(x), pt(y), pt(w), pt(h))
    } else {
        let (bx, by, bw, bh) = crate::painter::element_render::gradient_bbox(target);
        (bx + x * bw, by + y * bh, w * bw, h * bh)
    };
    if rw >= 0.0 && rh >= 0.0 { Some((rx, ry, rw, rh)) } else { None }
}

fn transformed_element_bounds(elem: &Element) -> (f64, f64, f64, f64) {
    let (bx, by, bw, bh) = elem.bounds();
    match elem.common().transform {
        Some(t) => {
            let corners = [(bx, by), (bx + bw, by), (bx, by + bh), (bx + bw, by + bh)];
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for (x, y) in corners {
                let wx = t.a * x + t.c * y + t.e;
                let wy = t.b * x + t.d * y + t.f;
                x0 = x0.min(wx); y0 = y0.min(wy);
                x1 = x1.max(wx); y1 = y1.max(wy);
            }
            (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
        }
        None => (bx, by, bw.max(0.0), bh.max(0.0)),
    }
}

fn resolve_mask_node(mask_id: &str, target: &Element, force_disabled: bool) -> Option<Mask> {
    let m_node = SVG_MASK_DEFS.with(|c| {
        let mut d = c.borrow_mut();
        if d.visiting_masks.iter().any(|x| x == mask_id) {
            return None;
        }
        let n = d.saved_masks.get(mask_id).cloned()?;
        d.visiting_masks.push(mask_id.to_string());
        Some(n)
    })?;

    struct PopGuard;
    impl Drop for PopGuard {
        fn drop(&mut self) {
            SVG_MASK_DEFS.with(|c| { c.borrow_mut().visiting_masks.pop(); });
        }
    }
    let _pop = PopGuard;

    if force_disabled || is_jas_saved_mask(&m_node) {
        let clip = jas_attr(&m_node.attrs, "clip").map(|s| trim_svg_ws(s)) != Some("false");
        let invert = jas_attr(&m_node.attrs, "invert").map(|s| trim_svg_ws(s)) == Some("true");
        let disabled = force_disabled || jas_attr(&m_node.attrs, "disabled").map(|s| trim_svg_ws(s)) == Some("true");
        let linked = jas_attr(&m_node.attrs, "linked").map(|s| trim_svg_ws(s)) != Some("false");
        let unlink_transform = parse_matrix_attr(&m_node, "jas:unlink-transform")
            .or_else(|| parse_matrix_attr(&m_node, "urn:jas:1:unlink-transform"));

        fn collect_jas_mask_children(node: &XmlNode, out: &mut Vec<Element>) {
            for child in &node.children {
                match child.attrs.get("data-jas-mask-helper").map(|s| trim_svg_ws(s)) {
                    Some("ground" | "bbox") => continue,
                    Some("subtree" | "unlink") => collect_jas_mask_children(child, out),
                    _ => {
                        if let Some(e) = parse_element(child) {
                            out.push(e);
                        }
                    }
                }
            }
        }
        let mut children: Vec<Element> = Vec::new();
        collect_jas_mask_children(&m_node, &mut children);
        let subtree = if children.len() == 1 {
            children.into_iter().next().unwrap()
        } else {
            Element::Group(GroupElem {
                children: children.into_iter().map(Rc::new).collect(),
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
            })
        };
        return Some(Mask { subtree: Box::new(subtree), clip, invert, disabled, linked, unlink_transform });
    }

    // External SVG `<mask>` (row 607 PR B). Per SVG 1.1 §14.4 (and verified in
    // Chrome), `<mask>` itself does not take a `transform` attribute; child
    // elements inside `<mask>` carry their own transforms.
    let obb = m_node.attrs.get("maskContentUnits").is_some_and(|v| v == "objectBoundingBox");
    let group_tf = if obb {
        let (bx, by, bw, bh) = crate::painter::element_render::gradient_bbox(target);
        if !(bw > 0.0 && bh > 0.0) {
            return Some(Mask {
                subtree: Box::new(Element::Group(GroupElem {
                    children: Vec::new(),
                    common: CommonProps::default(),
                    isolated_blending: false,
                    knockout_group: false,
                })),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            });
        }
        Some(Transform { a: bw, b: 0.0, c: 0.0, d: bh, e: bx, f: by })
    } else {
        None
    };

    let alpha_type = mask_has_alpha_type(&m_node);
    let children: Vec<Element> = {
        let _obb_unit = obb.then(|| UserUnitScope::enter(1.0));
        let mut out = Vec::new();
        for child in &m_node.children {
            if child.attrs.get("display").is_some_and(|v| trim_svg_ws(v).eq_ignore_ascii_case("none")) {
                continue;
            }
            if child.attrs.get("visibility").is_some_and(|v| matches!(trim_svg_ws(v), "hidden" | "collapse")) {
                continue;
            }
            if let Some(parsed) = parse_element(child) {
                if parsed.visibility() == Visibility::Invisible {
                    continue;
                }
                out.push(if alpha_type { recolor_alpha_mask_element(parsed) } else { parsed });
            }
        }
        out
    };

    let mut subtree = if group_tf.is_some() || children.len() != 1 {
        Element::Group(GroupElem {
            children: children.into_iter().map(Rc::new).collect(),
            common: CommonProps { transform: group_tf, ..CommonProps::default() },
            isolated_blending: false,
            knockout_group: false,
        })
    } else {
        children.into_iter().next().unwrap()
    };

    if let Some((rx, ry, rw, rh)) = resolve_mask_crop_rect(&m_node, target) {
        let (sx, sy, sw, sh) = transformed_element_bounds(&subtree);
        if rx > sx + 1e-3 || ry > sy + 1e-3 || rx + rw < sx + sw - 1e-3 || ry + rh < sy + sh - 1e-3 {
            let crop_mask = Mask {
                subtree: Box::new(Element::Rect(RectElem {
                    x: rx, y: ry, width: rw, height: rh, rx: 0.0, ry: 0.0,
                    fill: Some(Fill::new(Color::new(1.0, 1.0, 1.0, 1.0))),
                    stroke: None, fill_gradient: None, stroke_gradient: None,
                    common: CommonProps::default(),
                })),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            };
            if subtree.common().mask.is_some() {
                subtree = Element::Group(GroupElem {
                    children: vec![Rc::new(subtree)],
                    common: CommonProps { mask: Some(Box::new(crop_mask)), ..CommonProps::default() },
                    isolated_blending: false,
                    knockout_group: false,
                });
            } else {
                subtree.common_mut().mask = Some(Box::new(crop_mask));
            }
        }
    }

    Some(Mask { subtree: Box::new(subtree), clip: true, invert: false, disabled: false, linked: true, unlink_transform: None })
}

fn max_transform_scale(tf: Option<Transform>) -> f64 {
    match tf {
        Some(t) => t.a.hypot(t.b).max(t.c.hypot(t.d)),
        None => 1.0,
    }
}

fn max_stroke_pad(elem: &Element) -> f64 {
    let own_pad = elem
        .stroke()
        .map(|s| {
            let half = s.width * 0.5;
            match s.linejoin {
                LineJoin::Miter => half * s.miter_limit.max(1.0),
                LineJoin::Round | LineJoin::Bevel => half,
            }
        })
        .unwrap_or(0.0);
    let child_pad = match elem {
        Element::Group(g) => g.children.iter().map(|c| max_stroke_pad(c)).fold(0.0, f64::max),
        Element::Layer(l) => l.children.iter().map(|c| max_stroke_pad(c)).fold(0.0, f64::max),
        Element::Live(super::live::LiveVariant::Transformed(t)) => {
            max_stroke_pad(&t.child) * max_transform_scale(Some(t.matrix))
        }
        Element::Line(_)
        | Element::Rect(_)
        | Element::Ellipse(_)
        | Element::Polyline(_)
        | Element::Polygon(_)
        | Element::Path(_)
        | Element::Text(_)
        | Element::TextPath(_)
        | Element::Live(_) => 0.0,
    };
    own_pad.max(child_pad) * max_transform_scale(elem.common().transform)
}

fn element_fits_in_rect(elem: &Element, rx: f64, ry: f64, rw: f64, rh: f64) -> bool {
    let child_fits = |c: &Element| -> bool {
        let (x, y, w, h) = transformed_element_bounds(c);
        let pad = max_stroke_pad(c);
        x.is_finite()
            && y.is_finite()
            && w.is_finite()
            && h.is_finite()
            && x - pad >= rx
            && y - pad >= ry
            && x + w + pad <= rx + rw
            && y + h + pad <= ry + rh
    };
    match elem {
        Element::Group(g) => g.children.iter().all(|c| child_fits(c)),
        Element::Layer(l) => l.children.iter().all(|c| child_fits(c)),
        _ => child_fits(elem),
    }
}

fn soft_symbol_crosses_viewport(node: &XmlNode, wide: f64, tall: f64) -> bool {
    let Some(elem) = parse_element(node) else {
        return false;
    };
    !element_fits_in_rect(&elem, 0.0, 0.0, pt(wide), pt(tall))
}

fn resolve_vp_clip(node: &XmlNode) -> Option<Mask> {
    let raw = node.attrs.get(foreign::VP_CLIP).map(|s| trim_svg_ws(s))?;
    if raw == "empty" {
        return Some(Mask {
            subtree: Box::new(Element::Group(GroupElem {
                children: Vec::new(),
                common: CommonProps::default(),
                isolated_blending: false,
                knockout_group: false,
            })),
            clip: true,
            invert: false,
            disabled: false,
            linked: true,
            unlink_transform: None,
        });
    }
    let mut parts = raw.split([' ', '\t', '\n', '\x0C', '\r']).filter(|t| !t.is_empty());
    let (cx, cy, cw, ch) = (
        parse_svg_number_strict(parts.next()?)?,
        parse_svg_number_strict(parts.next()?)?,
        parse_svg_number_strict(parts.next()?)?,
        parse_svg_number_strict(parts.next()?)?,
    );
    if parts.next().is_some() || !(cw > 0.0 && ch > 0.0) {
        return None;
    }
    Some(Mask {
        subtree: Box::new(Element::Rect(RectElem {
            x: pt(cx),
            y: pt(cy),
            width: pt(cw),
            height: pt(ch),
            rx: 0.0,
            ry: 0.0,
            fill: Some(Fill::new(Color::new(1.0, 1.0, 1.0, 1.0))),
            stroke: None,
            fill_gradient: None,
            stroke_gradient: None,
            common: CommonProps::default(),
        })),
        clip: true,
        invert: false,
        disabled: false,
        linked: true,
        unlink_transform: None,
    })
}

fn apply_clip_and_mask_attrs(node: &XmlNode, mut elem: Element) -> Element {
    let explicit_clip = node
        .attrs
        .get("clip-path")
        .and_then(|v| paint_url_id(v))
        .and_then(|id| resolve_clip_path(id.as_str(), &elem));

    let clip_mask = match (resolve_vp_clip(node), explicit_clip) {
        (Some(mut vp), Some(ex)) => {
            vp.subtree.common_mut().mask = Some(Box::new(ex));
            Some(vp)
        }
        (vp, ex) => vp.or(ex),
    };

    let saved_mask = if let Some(id) = jas_attr(&node.attrs, "mask").and_then(|v| paint_url_id(v)) {
        resolve_mask_node(id.as_str(), &elem, true)
    } else if let Some(id) = node.attrs.get("mask").and_then(|v| paint_url_id(v)) {
        resolve_mask_node(id.as_str(), &elem, false)
    } else {
        None
    };

    match (clip_mask, saved_mask) {
        (Some(cm), Some(sm)) => {
            // Both clip-path and mask on one element: inner element keeps its id
            // and wears the clip-path; outer Group has id=None and wears the mask,
            // transform, opacity, blend mode, and visibility (SVG §14.4 order).
            let outer_tf = elem.common().transform;
            let outer_op = elem.common().opacity;
            let outer_mode = elem.common().mode;
            let outer_vis = elem.common().visibility;
            {
                let c = elem.common_mut();
                c.transform = None;
                c.opacity = 1.0;
                c.mode = BlendMode::Normal;
                c.visibility = Visibility::Preview;
                c.mask = Some(Box::new(cm));
            }
            Element::Group(GroupElem {
                children: vec![Rc::new(elem)],
                common: CommonProps {
                    id: None,
                    name: None,
                    transform: outer_tf,
                    opacity: outer_op,
                    mode: outer_mode,
                    visibility: outer_vis,
                    mask: Some(Box::new(sm)),
                    locked: false,
                    tool_origin: None,
                },
                isolated_blending: false,
                knockout_group: false,
            })
        }
        (Some(cm), None) => {
            elem.common_mut().mask = Some(Box::new(cm));
            elem
        }
        (None, Some(sm)) => {
            elem.common_mut().mask = Some(Box::new(sm));
            elem
        }
        (None, None) => elem,
    }
}

fn parse_element(root: &XmlNode) -> Option<Element> {
    if strip_ns(&root.tag) != "g" {
        return parse_element_body(root)
            .map(|e| apply_gradient_attrs(root, e))
            .map(|e| apply_clip_and_mask_attrs(root, e));
    }

    enum GroupKind {
        Normal,
        TransformedSource,
    }

    struct GFrame<'a> {
        node: &'a XmlNode,
        common: CommonProps,
        kind: GroupKind,
        remaining: std::slice::Iter<'a, XmlNode>,
        children: Vec<Rc<Element>>,
        worn_as_saved: Vec<Option<Transform>>,
    }

    fn hoist_transformed_child_id(common: &mut CommonProps, child: &mut Rc<Element>) {
        if common.id.is_none() && child.common().id.is_some() {
            common.id = Rc::make_mut(child).common_mut().id.take();
        }
    }

    fn finish_group(frame: GFrame<'_>) -> Option<Element> {
        let node = frame.node;
        let common = frame.common;
        let mut children = frame.children;
        let worn_as_saved = frame.worn_as_saved;
        let raw = match frame.kind {
            GroupKind::TransformedSource => {
                if children.len() == 1 {
                    let matrix = parse_matrix_attr(node, "data-jas-matrix")
                        .or(common.transform)
                        .unwrap_or(Transform::IDENTITY);
                    let own = parse_matrix_attr(node, "data-jas-own-transform").or(common.transform);
                    let scale_strokes = node.attrs.get("data-jas-scale-strokes").map(|v| v == "true").unwrap_or(false);
                    let mut child = children.remove(0);
                    let mut wrap_common = CommonProps { transform: own, ..common };
                    hoist_transformed_child_id(&mut wrap_common, &mut child);
                    let mut t = crate::geometry::live::TransformedElem::new(child, matrix, scale_strokes);
                    t.common = wrap_common;
                    Some(Element::Live(crate::geometry::live::LiveVariant::Transformed(t)))
                } else {
                    None
                }
            }
            GroupKind::Normal => {
                if node.attrs.get("data-jas-live").map(|s| s.as_str()) == Some("compound_shape") {
                    let operation = match node.attrs.get("data-jas-operation").map(|s| s.as_str()) {
                        Some("subtract_front") => crate::geometry::live::CompoundOperation::SubtractFront,
                        Some("intersection") => crate::geometry::live::CompoundOperation::Intersection,
                        Some("exclude") => crate::geometry::live::CompoundOperation::Exclude,
                        _ => crate::geometry::live::CompoundOperation::Union,
                    };
                    let mut common = common;
                    if !says_current_compound_schema(node) {
                        common.transform = crate::geometry::live::without_carried_transform(
                            common.transform, &worn_as_saved);
                    }
                    Some(Element::Live(crate::geometry::live::LiveVariant::CompoundShape(
                        crate::geometry::live::CompoundShape {
                            operation, operands: children,
                            fill: parse_fill(node), stroke: parse_stroke(node), common,
                        },
                    )))
                } else if node.attrs.get("data-jas-live").map(|s| s.as_str()) == Some("transformed")
                    && children.len() == 1
                {
                    let (matrix, own) = match parse_matrix_attr(node, "data-jas-matrix") {
                        Some(m) => (m, parse_matrix_attr(node, "data-jas-own-transform")),
                        None => (common.transform.unwrap_or(Transform::IDENTITY), None),
                    };
                    let scale_strokes = node.attrs.get("data-jas-scale-strokes").map(|v| v == "true").unwrap_or(false);
                    let mut child = children.remove(0);
                    let mut wrap_common = CommonProps { transform: own, ..common };
                    hoist_transformed_child_id(&mut wrap_common, &mut child);
                    let mut t = crate::geometry::live::TransformedElem::new(child, matrix, scale_strokes);
                    t.common = wrap_common;
                    Some(Element::Live(crate::geometry::live::LiveVariant::Transformed(t)))
                } else {
                    let group_mode = node.attrs.get("inkscape:groupmode").cloned();
                    let iso = node.attrs.get("jas:isolated-blending").map(|v| v == "true").unwrap_or(false);
                    let ko = node.attrs.get("jas:knockout-group").map(|v| v == "true").unwrap_or(false);
                    if group_mode.as_deref() == Some("layer") {
                        Some(Element::Layer(LayerElem {
                            children, common, isolated_blending: iso, knockout_group: ko,
                            color: normalize_layer_color(
                                node.attrs.get("jas:layer-color").map(|s| s.as_str())),
                        }))
                    } else {
                        Some(Element::Group(GroupElem {
                            children, common, isolated_blending: iso, knockout_group: ko,
                        }))
                    }
                }
            }
        };
        raw.map(|e| apply_gradient_attrs(node, e))
            .map(|e| apply_clip_and_mask_attrs(node, e))
    }

    fn start_group<'a>(node: &'a XmlNode) -> Result<GFrame<'a>, Option<Element>> {
        let common = parse_common(node);
        if let Some(live) = kept::live(node, &common) {
            return Err(Some(live)
                .map(|e| apply_gradient_attrs(node, e))
                .map(|e| apply_clip_and_mask_attrs(node, e)));
        }
        if node.attrs.get("data-jas-live").map(|s| s.as_str()) == Some("transformed") {
            if let Some(src_group) = node.children.iter().find(|c| {
                strip_ns(&c.tag) == "g" && c.attrs.get("data-jas-transformed-source").map(|s| s.as_str()) == Some("true")
            }) {
                // Only use the transformed-source fast path when the source group
                // parses to a single element; otherwise fall back to normal children.
                if src_group.children.len() == 1 {
                    return Ok(GFrame {
                        node,
                        common,
                        kind: GroupKind::TransformedSource,
                        remaining: src_group.children.iter(),
                        children: Vec::with_capacity(1),
                        worn_as_saved: Vec::new(),
                    });
                }
                let src_children: Vec<Rc<Element>> = src_group.children.iter()
                    .filter_map(|c| parse_element(c).map(Rc::new))
                    .collect();
                if src_children.len() == 1 {
                    let mut src_children = src_children;
                    let matrix = parse_matrix_attr(node, "data-jas-matrix")
                        .or(common.transform)
                        .unwrap_or(Transform::IDENTITY);
                    let own = parse_matrix_attr(node, "data-jas-own-transform").or(common.transform);
                    let scale_strokes = node.attrs.get("data-jas-scale-strokes").map(|v| v == "true").unwrap_or(false);
                    let mut child = src_children.remove(0);
                    let mut wrap_common = CommonProps { transform: own, ..common };
                    hoist_transformed_child_id(&mut wrap_common, &mut child);
                    let mut t = crate::geometry::live::TransformedElem::new(child, matrix, scale_strokes);
                    t.common = wrap_common;
                    return Err(Some(Element::Live(crate::geometry::live::LiveVariant::Transformed(t)))
                        .map(|e| apply_gradient_attrs(node, e))
                        .map(|e| apply_clip_and_mask_attrs(node, e)));
                }
            }
        }
        Ok(GFrame {
            node,
            common,
            kind: GroupKind::Normal,
            remaining: node.children.iter(),
            children: Vec::new(),
            worn_as_saved: Vec::new(),
        })
    }

    let first = match start_group(root) {
        Ok(f) => f,
        Err(done) => return done,
    };
    let mut stack = vec![first];
    while let Some(top) = stack.last_mut() {
        if let Some(child) = top.remaining.next() {
            if strip_ns(&child.tag) == "g" {
                match start_group(child) {
                    Ok(frame) => stack.push(frame),
                    Err(Some(elem)) => {
                        top.worn_as_saved.push(match &elem {
                            Element::Live(crate::geometry::live::LiveVariant::CompoundShape(_)) => parse_transform(child),
                            _ => elem.transform().copied(),
                        });
                        top.children.push(Rc::new(elem));
                    }
                    Err(None) => {}
                }
            } else if let Some(elem) = parse_element_body(child)
                .map(|e| apply_gradient_attrs(child, e))
                .map(|e| apply_clip_and_mask_attrs(child, e))
            {
                top.worn_as_saved.push(match &elem {
                    Element::Live(crate::geometry::live::LiveVariant::CompoundShape(_)) => parse_transform(child),
                    _ => elem.transform().copied(),
                });
                top.children.push(Rc::new(elem));
            }
        } else {
            let done = stack.pop().unwrap();
            let child_node = done.node;
            let built = match finish_group(done) {
                Some(e) => Some(e),
                None if matches!(child_node.attrs.get("data-jas-live").map(|s| s.as_str()), Some("transformed")) => {
                    // TransformedSource produced != 1 child; retry as normal group.
                    stack.push(GFrame {
                        node: child_node,
                        common: parse_common(child_node),
                        kind: GroupKind::Normal,
                        remaining: child_node.children.iter(),
                        children: Vec::new(),
                        worn_as_saved: Vec::new(),
                    });
                    continue;
                }
                None => None,
            };
            if let Some(parent) = stack.last_mut() {
                if let Some(elem) = built {
                    parent.worn_as_saved.push(match &elem {
                        Element::Live(crate::geometry::live::LiveVariant::CompoundShape(_)) => parse_transform(child_node),
                        _ => elem.transform().copied(),
                    });
                    parent.children.push(Rc::new(elem));
                }
            } else {
                return built;
            }
        }
    }
    None
}

#[inline(never)]
fn parse_element_body(node: &XmlNode) -> Option<Element> {
    let tag = strip_ns(&node.tag);
    let common = parse_common(node);

    match tag {
        "line" => Some(Element::Line(LineElem {
            x1: pt(get_f(node, "x1", 0.0)),
            y1: pt(get_f(node, "y1", 0.0)),
            x2: pt(get_f(node, "x2", 0.0)),
            y2: pt(get_f(node, "y2", 0.0)),
            stroke: parse_stroke(node),
            width_points: parse_width_points(get_s(node, "jas:width-points", "")),
            common,
                    stroke_gradient: None,
        })),
        "rect" => Some(Element::Rect(RectElem {
            x: pt(get_f(node, "x", 0.0)),
            y: pt(get_f(node, "y", 0.0)),
            width: pt(get_f(node, "width", 0.0)),
            height: pt(get_f(node, "height", 0.0)),
            rx: pt(get_f(node, "rx", 0.0)),
            ry: pt(get_f(node, "ry", 0.0)),
            fill: parse_fill(node),
            stroke: parse_stroke(node),
            common,
                    fill_gradient: None,
            stroke_gradient: None,
        })),
        // ONE ROUND KIND (JYH, 2026-07-30). `<circle r>` is an ellipse whose
        // radii are equal. Keeping a separate kind made the type PROVENANCE
        // rather than geometry -- `apply_scale` composes a matrix onto
        // common.transform and never touches radii, so a `circle` stayed typed
        // `circle` while drawn as an egg. The tag is re-derived on the way out,
        // so `<circle>` still round-trips.
        "circle" => {
            let r = pt(get_f(node, "r", 0.0));
            Some(Element::Ellipse(EllipseElem {
                cx: pt(get_f(node, "cx", 0.0)),
                cy: pt(get_f(node, "cy", 0.0)),
                rx: r,
                ry: r,
                fill: parse_fill(node),
                stroke: parse_stroke(node),
                common,
                fill_gradient: None,
                stroke_gradient: None,
            }))
        }
        "ellipse" => Some(Element::Ellipse(EllipseElem {
            cx: pt(get_f(node, "cx", 0.0)),
            cy: pt(get_f(node, "cy", 0.0)),
            rx: pt(get_f(node, "rx", 0.0)),
            ry: pt(get_f(node, "ry", 0.0)),
            fill: parse_fill(node),
            stroke: parse_stroke(node),
            common,
                    fill_gradient: None,
            stroke_gradient: None,
        })),
        "polyline" => {
            let pts = parse_points(get_s(node, "points", ""));
            Some(Element::Polyline(PolylineElem {
                points: pts,
                fill: parse_fill(node),
                stroke: parse_stroke(node),
                common,
                            fill_gradient: None,
                stroke_gradient: None,
            }))
        }
        "polygon" => {
            let pts = parse_points(get_s(node, "points", ""));
            Some(Element::Polygon(PolygonElem {
                points: pts,
                fill: parse_fill(node),
                stroke: parse_stroke(node),
                common,
                            fill_gradient: None,
                stroke_gradient: None,
            }))
        }
        "path" => {
            let d = parse_path_d(get_s(node, "d", ""));
            Some(Element::Path(PathElem {
                d,
                fill: parse_fill(node),
                stroke: parse_stroke(node),
                width_points: parse_width_points(get_s(node, "jas:width-points", "")),
                common,
                            fill_gradient: None,
                stroke_gradient: None,
                stroke_brush: {
                    let s = get_s(node, "jas:stroke-brush", "");
                    if s.is_empty() { None } else { Some(s.to_string()) }
                },
                stroke_brush_overrides: {
                    let s = get_s(node, "jas:stroke-brush-overrides", "");
                    if s.is_empty() { None } else { Some(s.to_string()) }
                },
                fill_rule: {
                    match get_s(node, "fill-rule", "") {
                        "evenodd" => crate::geometry::element::FillRule::EvenOdd,
                        _ => crate::geometry::element::FillRule::NonZero,
                    }
                },
            }))
        }
        "text" => {
            let ff = family_from_css(get_s(node, "font-family", "sans-serif"));
            // A CSS px is one user unit, so `16px` and `12pt` read as `16`
            // does; a relative size (`em`, `%`) keeps the default.
            let fs = pt(node.attrs.get("font-size").and_then(|s| absolute_length_px(s)).unwrap_or(16.0));
            let fw = get_s(node, "font-weight", "normal").to_string();
            let fst = get_s(node, "font-style", "normal").to_string();
            let td = get_s(node, "text-decoration", "none").to_string();
            let tt = get_s(node, "text-transform", "").to_string();
            let fv = get_s(node, "font-variant", "").to_string();
            let bs = get_s(node, "baseline-shift", "").to_string();
            let lh = get_s(node, "line-height", "").to_string();
            let ls = get_s(node, "letter-spacing", "").to_string();
            let lang = node.attrs.get("xml:lang")
                .or_else(|| node.attrs.get("lang"))
                .cloned()
                .unwrap_or_default();
            let aa = jas_attr(&node.attrs, "aa-mode")
                .cloned()
                .unwrap_or_default();
            let rotate = get_s(node, "rotate", "").to_string();
            let h_scale = get_s(node, "horizontal-scale", "").to_string();
            let v_scale = get_s(node, "vertical-scale", "").to_string();
            let kerning = jas_attr(&node.attrs, "kerning-mode")
                .cloned()
                .unwrap_or_default();

            // Check for textPath child
            for child in &node.children {
                let ctag = strip_ns(&child.tag);
                if ctag == "textPath" {
                    let mut d = text_path_commands(child);
                    if child.attrs.get("side").map(String::as_str) == Some("right") && !d.is_empty() {
                        d = reverse_path_commands(&d);
                    }
                    // A share of the path's length. This app writes a percentage;
                    // a file may say how far along, in user units, scaled by the
                    // referenced path's `pathLength` when present.
                    let offset_str = trim_svg_ws(get_s(child, "startOffset", "0"));
                    let mut total_len: Option<f64> = None;
                    let mut start_offset = match offset_str.strip_suffix('%') {
                        Some(share) => parse_svg_number_strict(share).unwrap_or(0.0) / 100.0,
                        None => {
                            let along_u = absolute_length_px(offset_str).unwrap_or(0.0);
                            match child.attrs.get(foreign::TEXTPATH_PATH_LENGTH_ATTR) {
                                Some(raw_pl) => match parse_svg_number_strict(trim_svg_ws(raw_pl)) {
                                    Some(pl) if pl.is_finite() && pl > 0.0 => {
                                        let all = crate::geometry::measure::path_length(&d);
                                        total_len = Some(all);
                                        if all > 0.0 {
                                            let off = along_u / pl;
                                            if !off.is_finite() { return None; }
                                            off
                                        } else {
                                            0.0
                                        }
                                    }
                                    Some(pl) if pl.is_finite() && pl < 0.0 => {
                                        let along = pt(along_u);
                                        let all = crate::geometry::measure::path_length(&d);
                                        total_len = Some(all);
                                        if all > 0.0 { along / all } else { 0.0 }
                                    }
                                    _ => {
                                        if along_u != 0.0 { return None; }
                                        0.0
                                    }
                                },
                                None => {
                                    let along = pt(along_u);
                                    let all = crate::geometry::measure::path_length(&d);
                                    total_len = Some(all);
                                    if all > 0.0 { along / all } else { 0.0 }
                                }
                            }
                        }
                    };
                    if let Some(extra_raw) = child.attrs.get(foreign::TEXTPATH_EXTRA_OFFSET_ATTR)
                        && let Some(extra_px) = parse_svg_number_strict(trim_svg_ws(extra_raw))
                        && extra_px.is_finite()
                        && extra_px != 0.0
                    {
                        let all = total_len.unwrap_or_else(|| crate::geometry::measure::path_length(&d));
                        if all > 0.0 {
                            start_offset += pt(extra_px) / all;
                        }
                    }
                    // TextPath can host tspan children; if any are present,
                    // build the tspan list from them. Otherwise fall back to
                    // the child's flat text as a single default tspan.
                    let tp_tspan_children: Vec<&XmlNode> = child
                        .children
                        .iter()
                        .filter(|c| strip_ns(&c.tag) == "tspan")
                        .collect();
                    let tp_stroke = parse_text_stroke(node);
                    let tspans = if tp_tspan_children.is_empty() {
                        vec![crate::geometry::tspan::Tspan {
                            content: child.text.clone(),
                            ..crate::geometry::tspan::Tspan::default_tspan()
                        }]
                    } else {
                        tp_tspan_children
                            .iter()
                            .enumerate()
                            .flat_map(|(_, c)| parse_tspan(c, tp_stroke.as_ref()))
                            .enumerate()
                            .map(|(idx, mut t)| { t.id = idx as u32; t })
                            .collect()
                    };
                    return Some(Element::TextPath(TextPathElem {
                        d,
                        tspans,
                        start_offset,
                        font_family: ff,
                        font_size: fs,
                        font_weight: fw,
                        font_style: fst,
                        text_decoration: td,
                        text_transform: tt.clone(),
                        font_variant: fv.clone(),
                        baseline_shift: bs.clone(),
                        line_height: lh.clone(),
                        letter_spacing: ls.clone(),
                        xml_lang: lang.clone(),
                        aa_mode: aa.clone(),
                        rotate: rotate.clone(),
                        horizontal_scale: h_scale.clone(),
                        vertical_scale: v_scale.clone(),
                        kerning: kerning.clone(),
                        text_anchor: text_anchor_from_attr(get_s(node, "text-anchor", "")),
                        fill: parse_text_fill(node),
                        stroke: tp_stroke,
                        common,
                    }));
                }
            }

            // Tspan children of a <text> element — if present, they are the
            // authoritative content; node.text (the inter-tspan whitespace
            // that XML collected into one field) is discarded.
            let text_stroke = parse_text_stroke(node);
            let text_tspan_children: Vec<&XmlNode> = node
                .children
                .iter()
                .filter(|c| strip_ns(&c.tag) == "tspan")
                .collect();
            let tspans: Vec<crate::geometry::tspan::Tspan> = if text_tspan_children.is_empty() {
                vec![crate::geometry::tspan::Tspan {
                    content: node.text.clone(),
                    ..crate::geometry::tspan::Tspan::default_tspan()
                }]
            } else {
                text_tspan_children
                    .iter()
                    .flat_map(|c| parse_tspan(c, text_stroke.as_ref()))
                    .enumerate()
                    .map(|(idx, mut t)| { t.id = idx as u32; t })
                    .collect()
            };
            let content: String = tspans.iter().map(|t| t.content.as_str()).collect();
            let mut tw = 0.0;
            if let Some(style) = node.attrs.get("style")
                && let Some(pos) = style.find("inline-size:") {
                    let rest = trim_svg_ws(&style[pos + 12..]);
                    let num_len = rest.bytes().take_while(|b| b.is_ascii_digit() || *b == b'.').count();
                    if rest[num_len..].starts_with("px")
                        && let Some(v) = parse_svg_number_strict(&rest[..num_len]) {
                            tw = pt(v);
                        }
                }
            let said = jas_attr(&node.attrs, "box-height").and_then(|h| parse_svg_number(h)).filter(|h| *h > 0.0);
            let th = if tw > 0.0 && let Some(h) = said { pt(h) } else if tw > 0.0 {
                // A file that does not say it (none did before 2026-12-18, nor
                // does another program's) gets room for its letters.
                let lines = (content.chars().count() as f64 * fs * super::element::APPROX_CHAR_WIDTH_FACTOR / tw).ceil().max(1.0);
                lines * fs * 1.2
            } else { 0.0 };

            // SVG `y` is the baseline of the first line; convert it to
            // the layout-box top by subtracting the ascent (0.8 * fs).
            let svg_y = pt(get_f(node, "y", 0.0));
            Some(Element::Text(TextElem {
                x: pt(get_f(node, "x", 0.0)),
                y: svg_y - fs * 0.8,
                tspans,
                font_family: ff,
                font_size: fs,
                font_weight: fw,
                font_style: fst,
                text_decoration: td,
                text_transform: tt,
                font_variant: fv,
                baseline_shift: bs,
                line_height: lh,
                letter_spacing: ls,
                xml_lang: lang,
                aa_mode: aa,
                rotate,
                horizontal_scale: h_scale,
                vertical_scale: v_scale,
                kerning,
                text_anchor: text_anchor_from_attr(get_s(node, "text-anchor", "")),
                width: tw,
                height: th,
                fill: parse_text_fill(node),
                stroke: text_stroke,
                common,
            }))
        }
        // Containers (<g>) are dispatched in parse_element -> parse_group_element
        // before reaching parse_element_body so recursive group frames stay small.
        "use" => {
            // Native SVG <use href="#id"> imports as a live reference
            // (F-svg-use: any <use> becomes a reference). The reference's own
            // id/opacity/transform came from `common`; href is the target.
            let target = svg_href_in(&node.attrs)
                .and_then(link_fragment_id)
                .unwrap_or_default();
            let mut re = crate::geometry::live::ReferenceElem::new(
                crate::geometry::live::ElementRef(target),
                common,
            );
            // Symbols P4: the instance `transform` field rides
            // data-jas-instance-transform (same matrix format as the common
            // transform attr; e/f are px on the wire, pt in the model).
            re.transform = parse_matrix_attr(node, "data-jas-instance-transform");
            Some(Element::Live(crate::geometry::live::LiveVariant::Reference(re)))
        }
        _ => None,
    }
}

/// Parse an SVG string and return a Document.
///
/// ⚠️ A PARSE FAILURE IS INDISTINGUISHABLE FROM AN EMPTY DRAWING HERE — both
/// give `Document::default()`. That is tolerable for the callers this has
/// always had (importers that already validated their input, and tests), and it
/// is NOT tolerable at a boundary, where "the file is malformed" and "the file
/// is blank" are different things to tell a user. Use
/// [`try_svg_to_document`] where the difference matters.
// ---------------------------------------------------------------------------
// CSS at import (G1): a style sheet and inline `style`
// ---------------------------------------------------------------------------
//
// The cascade runs ONCE, on the XML tree, before any element is read: every
// winning declaration is written into the element's attribute map, so each
// reader below sees exactly the value a presentation attribute would have
// held, and nothing about how it got there. Mirrored in JasSwift's
// `applyStyleSheet`; the shared vector is `test_fixtures/svg/css_class_paint.svg`
// against its attribute-only twin.
//
// WHAT IS HONOURED
// * The text of every `<style>` element, anywhere in the file, in document
//   order (CDATA or not). `/* comments */` are removed first.
// * A selector of type names (`rect`), classes (`.a`), ids (`#a`) and `*`, alone
//   or together (`g.a.b`), inside one another (`.a rect`) or directly inside
//   (`.a > rect`), alone or in a comma list. Its specificity is CSS's: ids, then
//   classes, then types.
// * The inline `style` attribute.
// * Precedence, lowest first: presentation attribute < sheet rule < inline
//   style < sheet `!important` < inline `!important`. Within a tier the higher
//   specificity wins, then the later rule, then the later declaration.
// * PRESENTATION properties (`PRESENTATION_PROPERTIES`) and SVG 2 geometry
//   properties (`GEOMETRY_PROPERTIES`: `x`, `y`, `width`, `height`, `cx`, `cy`,
//   `r`, `rx`, `ry`, `d` scoped to the elements SVG 2 defines them on); a
//   stylesheet still cannot set `transform` or non-CSS attributes like `points`.
//
// WHAT IS NOT, deliberately, and silently skipped rule by rule: a selector by
// attribute, state (`:hover`), sibling (`+`, `~`) or namespace; at-rules
// (`@media`, `@import`, `@font-face`, their blocks included). A skipped selector
// in a comma list does not void its siblings.
// A class on a `<g>` reaches the `<g>`'s own attributes, exactly as an
// attribute on the `<g>` would; [`foreign::settle`] then takes it to the shapes.

/// SVG 1.1's presentation attributes (§M.2), plus the CSS text properties this
/// codec reads as attributes on text (`text-align`, `text-align-last`,
/// `text-indent`, `text-transform`, `line-height`).
const PRESENTATION_PROPERTIES: &[&str] = &[
    "alignment-baseline", "baseline-shift", "clip", "clip-path", "clip-rule",
    "color", "color-interpolation", "color-interpolation-filters",
    "color-profile", "color-rendering", "cursor", "direction", "display",
    "dominant-baseline", "enable-background", "fill", "fill-opacity",
    "fill-rule", "filter", "flood-color", "flood-opacity",
    "font-family", "font-size", "font-size-adjust", "font-stretch",
    "font-style", "font-variant", "font-weight",
    "glyph-orientation-horizontal", "glyph-orientation-vertical",
    "image-rendering", "kerning", "letter-spacing", "lighting-color",
    "marker", "marker-end", "marker-mid", "marker-start", "mask", "opacity",
    "overflow", "paint-order", "pointer-events", "shape-rendering", "stop-color",
    "stop-opacity", "stroke", "stroke-dasharray", "stroke-dashoffset",
    "stroke-linecap", "stroke-linejoin", "stroke-miterlimit",
    "stroke-opacity", "stroke-width", "text-anchor", "text-decoration",
    "text-decoration-line",
    "text-rendering", "unicode-bidi", "visibility", "word-spacing",
    "writing-mode",
    "line-height", "text-align", "text-align-last", "text-indent",
    "text-transform",
    // CSS alone has it, so only a `style` or a sheet can say it.
    "mix-blend-mode",
    "transform", "transform-origin", "transform-box",
    "translate", "rotate", "scale",
];

/// SVG 2 geometry properties (§4.2): scoped to the elements that carry them and
/// validated as CSS lengths (or `path("...")` / `none` for `d`) before winning
/// the cascade. Mirrors Swift `geometryProperties` and Python `_CSS_GEOMETRY_PROPERTIES`.
const GEOMETRY_PROPERTIES: &[&str] = &[
    "x", "y", "width", "height", "cx", "cy", "r", "rx", "ry", "d",
];

/// As Chrome has it: of a drawing only the outermost takes its size from CSS (one inside
/// another keeps its attributes), and of a use only the place.
fn css_geometry_applies(tag: &str, prop: &str, outermost: bool) -> bool {
    match prop {
        "width" | "height" if tag == "svg" => outermost,
        "x" | "y" if tag == "use" => true,
        "x" | "y" | "width" | "height" => matches!(tag, "rect" | "image" | "foreignObject"),
        "cx" | "cy" => matches!(tag, "circle" | "ellipse"),
        "r" => tag == "circle",
        "rx" | "ry" => matches!(tag, "rect" | "ellipse"),
        "d" => tag == "path",
        _ => false,
    }
}

/// Unwrap a CSS `d` geometry property (`path('...')`, `path("...")`, or `none`).
/// Returns `None` for invalid CSS values (e.g. unquoted path strings) so lower
/// cascade tiers and presentation attributes remain intact. A path that is not whole
/// is one of them: the attribute keeps what stands before a fault, CSS refuses it all.
fn parse_css_path_d(raw: &str) -> Option<String> {
    let s = trim_svg_ws(raw);
    if s.eq_ignore_ascii_case("none") {
        return Some(String::new());
    }
    // `get`: the file's own words may be of any script, and 5 bytes may end inside a letter.
    if !s.get(..5).is_some_and(|start| start.eq_ignore_ascii_case("path(")) || !s.ends_with(')') {
        return None;
    }
    let inner = trim_svg_ws(&s[5..s.len() - 1]);
    let bytes = inner.as_bytes();
    if bytes.len() < 2 { return None; }
    let quote = bytes[0];
    if (quote != b'\'' && quote != b'"') || bytes[bytes.len() - 1] != quote {
        return None;
    }
    let qchar = quote as char;
    let body = &inner[1..inner.len() - 1];
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let esc = chars.next()?;
            if let Some(first) = esc.to_digit(16) {
                // One to six hex digits, and one white space after them, name a letter by its number.
                let mut code = first;
                for _ in 0..5 {
                    let Some(d) = chars.peek().and_then(|c| c.to_digit(16)) else { break };
                    code = code * 16 + d;
                    chars.next();
                }
                if chars.next_if_eq(&'\r').is_some() {
                    chars.next_if_eq(&'\n');
                } else {
                    chars.next_if(|c| matches!(c, ' ' | '\t' | '\n' | '\x0C'));
                }
                out.push(char::from_u32(code)?);
            } else if matches!(esc, '\n' | '\x0C' | '\r') {
                // A line end after the backslash is dropped.
                if esc == '\r' { chars.next_if_eq(&'\n'); }
            } else {
                out.push(esc);
            }
        } else if c == qchar || matches!(c, '\n' | '\r' | '\x0C') {
            return None;
        } else {
            out.push(c);
        }
    }
    read_path_d(&out).1.then_some(out)
}

/// The path that a `<textPath>` runs along, with the `transform` of the path it names.
fn text_path_commands(node: &XmlNode) -> Vec<PathCommand> {
    let d = parse_path_d(node.attrs.get("path").or_else(|| node.attrs.get("d")).map_or("", String::as_str));
    match node.attrs.get(foreign::TEXTPATH_TRANSFORM_ATTR).and_then(|v| parse_transform_str(v, true)) {
        Some(tf) if !d.is_empty() && [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f].iter().all(|v| v.is_finite()) => {
            crate::geometry::transformed::map_path_commands(&d, &tf)
        }
        _ => d,
    }
}

/// Validate a CSS geometry length (number with optional unit directly attached,
/// or a valid `calc(...)` expression). Rejects bare negative values when
/// `non_negative` is true; negative `calc(...)` results clamp to 0 at use time.
fn is_valid_css_geometry_length(raw: &str, non_negative: bool, calc_allow_unitless: bool) -> bool {
    let s = trim_svg_ws(raw);
    if foreign::is_css_calc(s) {
        return foreign::eval_css_calc(
            s,
            foreign::CalcMode::Length,
            100.0,
            16.0,
            16.0,
            100.0,
            100.0,
            calc_allow_unitless,
            true,
            false,
        )
        .is_some();
    }
    let b = s.as_bytes();
    let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let int_start = i;
    while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
    let mut any = i > int_start;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1; }
        any |= i > frac_start;
    }
    if !any { return false; }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) { j += 1; }
        let exp_start = j;
        while b.get(j).is_some_and(u8::is_ascii_digit) { j += 1; }
        if j > exp_start { i = j; }
    }
    let Some(v) = parse_svg_number_strict(&s[..i]) else { return false };
    if non_negative && v < 0.0 { return false; }
    let unit = &s[i..];
    matches!(
        unit.to_ascii_lowercase().as_str(),
        "" | "px" | "in" | "cm" | "mm" | "q" | "pt" | "pc" | "%"
            | "em" | "rem" | "ex" | "rex" | "ch" | "rch" | "ic" | "ric" | "lh" | "rlh" | "cap" | "rcap"
            | "vw" | "vh" | "vi" | "vb" | "vmin" | "vmax"
            | "svw" | "svh" | "svi" | "svb" | "svmin" | "svmax"
            | "lvw" | "lvh" | "lvi" | "lvb" | "lvmin" | "lvmax"
            | "dvw" | "dvh" | "dvi" | "dvb" | "dvmin" | "dvmax"
            | "cqw" | "cqh" | "cqi" | "cqb" | "cqmin" | "cqmax"
    )
}

/// Validate and normalize one CSS geometry property value for `node.attrs`.
fn resolve_css_geometry_value(prop: &str, raw: &str, parent_geom: &HashMap<String, String>) -> Option<String> {
    let s = trim_svg_ws(raw);
    let low = s.to_ascii_lowercase();
    if low == "inherit" {
        if let Some(inherited) = parent_geom.get(prop) {
            return Some(inherited.clone());
        }
        return Some(match prop { "d" => "", "x" | "y" | "cx" | "cy" | "r" => "0", _ => "auto" }.to_string());
    }
    // None of the ten is handed down, so `unset` and `revert` are the initial value too.
    if matches!(low.as_str(), "initial" | "unset" | "revert") {
        return Some(match prop { "d" => "", "x" | "y" | "cx" | "cy" | "r" => "0", _ => "auto" }.to_string());
    }
    if prop == "d" {
        return parse_css_path_d(s);
    }
    if matches!(prop, "width" | "height" | "rx" | "ry") && low == "auto" {
        return Some("auto".to_string());
    }
    let non_negative = matches!(prop, "width" | "height" | "r" | "rx" | "ry");
    let calc_allow_unitless = !matches!(prop, "width" | "height");
    if is_valid_css_geometry_length(s, non_negative, calc_allow_unitless) {
        Some(s.to_string())
    } else {
        None
    }
}

struct CssDecl {
    prop: String,
    value: String,
    important: bool,
}

#[derive(Clone)]
struct CssScope {
    implicit_nid: Option<usize>,
    start_arms: Option<Vec<Vec<CssStep>>>,
    end_arms: Option<Vec<Vec<CssStep>>>,
}

/// One selector with its rule's declarations. `order` is the rule's position in
/// the concatenated sheet.
struct CssRule {
    steps: Vec<CssStep>,
    /// CSS's specificity: ids, then classes, then types.
    weight: usize,
    decls: std::rc::Rc<Vec<CssDecl>>,
    order: usize,
    layer_id: usize,
    scope_chain: std::rc::Rc<Vec<CssScope>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum CssComb {
    #[default]
    Descendant,
    Child,
    Adjacent,
    GeneralSibling,
}

#[derive(Clone, PartialEq, Eq, Default)]
enum CssNsFilter {
    #[default]
    Any,
    None,
    Uri(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CssAttrOp {
    Exists,
    Eq,
    Includes,
    DashMatch,
    Prefix,
    Suffix,
    Substring,
}

#[derive(Clone)]
struct CssAttrMatcher {
    ns: CssNsFilter,
    name: String,
    op: CssAttrOp,
    value: String,
    ci: bool,
}

#[derive(Clone)]
enum CssPseudo {
    Root,
    Scope,
    WhereScope,
    NeverMatch,
    Empty,
    FirstChild,
    LastChild,
    OnlyChild,
    FirstOfType,
    LastOfType,
    OnlyOfType,
    NthChild(i32, i32, Option<Vec<Vec<CssStep>>>),
    NthLastChild(i32, i32, Option<Vec<Vec<CssStep>>>),
    NthOfType(i32, i32),
    NthLastOfType(i32, i32),
    Not(std::rc::Rc<Vec<Vec<CssStep>>>),
    Is(std::rc::Rc<Vec<Vec<CssStep>>>),
    Has(Vec<(CssComb, Vec<CssStep>)>),
    Lang(Vec<String>),
}

/// What an element must be: `svg|rect.a#b[k=v]:not(.q)`. `*` asks nothing.
#[derive(Default, Clone)]
struct CssStep {
    comb: CssComb,
    ns: CssNsFilter,
    tag: Option<String>,
    ids: Vec<String>,
    classes: Vec<String>,
    attrs: Vec<CssAttrMatcher>,
    pseudos: Vec<CssPseudo>,
}

/// Pre-order DOM snapshot node for CSS selector matching.
struct CssNode {
    tag: String,
    ns: String,
    id: Option<String>,
    classes: Vec<String>,
    attrs: HashMap<(String, String), String>,
    parent: Option<usize>,
    children: Vec<usize>,
    child_index: usize,
    type_index: usize,
    type_count: usize,
    has_non_empty_text: bool,
    lang: Option<String>,
    is_shadow: bool,
}

#[derive(Default)]
struct CssMatchCache {
    of_map: HashMap<(Option<usize>, usize, Option<usize>), HashMap<usize, (usize, usize)>>,
    has_tilde: HashMap<(usize, usize, usize, Option<usize>), isize>,
    is_map: HashMap<(usize, usize, Option<usize>), bool>,
    not_map: HashMap<(usize, usize, Option<usize>), bool>,
    scope_in: HashMap<(usize, usize, usize, Option<usize>), bool>,
}

fn css_an_plus_b_matches(a: i32, b: i32, pos_1based: i32) -> bool {
    if a <= -1_073_741_824 || a >= 1_073_741_824 || b <= -1_073_741_824 || b >= 1_073_741_824 {
        return false;
    }
    if a == 0 {
        return pos_1based == b;
    }
    let diff = i64::from(pos_1based) - i64::from(b);
    let a64 = i64::from(a);
    diff % a64 == 0 && if a > 0 { diff >= 0 } else { diff <= 0 }
}

fn css_attr_val_matches(got_raw: &str, m: &CssAttrMatcher) -> bool {
    if m.op == CssAttrOp::Exists {
        return true;
    }
    let (got_buf, want_buf);
    let (got, want): (&str, &str) = if m.ci {
        got_buf = got_raw.to_ascii_lowercase();
        want_buf = m.value.to_ascii_lowercase();
        (&got_buf, &want_buf)
    } else {
        (got_raw, m.value.as_str())
    };
    match m.op {
        CssAttrOp::Exists => true,
        CssAttrOp::Eq => got == want,
        CssAttrOp::Includes => {
            !want.is_empty()
                && !want.chars().any(is_svg_ws_char)
                && got.split(is_svg_ws_char).any(|w| !w.is_empty() && w == want)
        }
        CssAttrOp::DashMatch => {
            got == want || (got.starts_with(want) && got.as_bytes().get(want.len()) == Some(&b'-'))
        }
        CssAttrOp::Prefix => !want.is_empty() && got.starts_with(want),
        CssAttrOp::Suffix => !want.is_empty() && got.ends_with(want),
        CssAttrOp::Substring => !want.is_empty() && got.contains(want),
    }
}

fn css_attr_matches(attrs: &HashMap<(String, String), String>, m: &CssAttrMatcher) -> bool {
    match &m.ns {
        CssNsFilter::None => attrs
            .get(&(String::new(), m.name.clone()))
            .is_some_and(|got| css_attr_val_matches(got, m)),
        CssNsFilter::Uri(u) => attrs
            .get(&(u.clone(), m.name.clone()))
            .is_some_and(|got| css_attr_val_matches(got, m)),
        CssNsFilter::Any => attrs
            .iter()
            .any(|((_, loc), got)| loc == &m.name && css_attr_val_matches(got, m)),
    }
}

fn css_prev_sibling(dom: &[CssNode], nid: usize) -> Option<usize> {
    let p = dom[nid].parent?;
    let idx = dom[nid].child_index;
    (idx > 0).then(|| dom[p].children[idx - 1])
}

fn css_step_matches_dom(
    step: &CssStep,
    dom: &[CssNode],
    nid: usize,
    cache: &mut CssMatchCache,
    scope_root: Option<usize>,
) -> bool {
    let node = &dom[nid];
    match &step.ns {
        CssNsFilter::Any => {}
        CssNsFilter::None => if !node.ns.is_empty() { return false; },
        CssNsFilter::Uri(u) => if &node.ns != u { return false; },
    }
    if step.tag.as_ref().is_some_and(|t| t != &node.tag) { return false; }
    if !step.ids.iter().all(|i| Some(i) == node.id.as_ref()) { return false; }
    if !step.classes.iter().all(|c| node.classes.contains(c)) { return false; }
    if !step.attrs.iter().all(|am| css_attr_matches(&node.attrs, am)) { return false; }
    let root_only = [nid];
    let siblings = |n: &CssNode| -> (&[usize], usize) {
        if let Some(p) = n.parent { (&dom[p].children, n.child_index) } else { (&root_only, 0) }
    };
    for ps in &step.pseudos {
        match ps {
            CssPseudo::Root => if node.parent.is_some() || node.is_shadow { return false; },
            CssPseudo::Scope | CssPseudo::WhereScope => match scope_root {
                None => if node.parent.is_some() || node.is_shadow { return false; },
                Some(sr) => if nid != sr { return false; },
            },
            CssPseudo::NeverMatch => return false,
            CssPseudo::Empty => if !node.children.is_empty() || node.has_non_empty_text { return false; },
            CssPseudo::FirstChild => if siblings(node).1 != 0 { return false; },
            CssPseudo::LastChild => {
                let (sibs, idx) = siblings(node);
                if idx + 1 != sibs.len() { return false; }
            }
            CssPseudo::OnlyChild => if siblings(node).0.len() != 1 { return false; },
            CssPseudo::FirstOfType => if node.type_index != 0 { return false; },
            CssPseudo::LastOfType => if node.type_index + 1 != node.type_count { return false; },
            CssPseudo::OnlyOfType => if node.type_count != 1 { return false; },
            CssPseudo::NthOfType(a, b) => {
                if !css_an_plus_b_matches(*a, *b, (node.type_index + 1) as i32) { return false; }
            }
            CssPseudo::NthLastOfType(a, b) => {
                if !css_an_plus_b_matches(*a, *b, (node.type_count - node.type_index) as i32) { return false; }
            }
            CssPseudo::NthChild(a, b, of_sels) | CssPseudo::NthLastChild(a, b, of_sels) => {
                let is_last = matches!(ps, CssPseudo::NthLastChild(_, _, _));
                let (sibs, idx) = siblings(node);
                if let Some(sels) = of_sels {
                    let ck = (node.parent, sels.as_ptr() as usize, scope_root);
                    if !cache.of_map.contains_key(&ck) {
                        let mut matched: Vec<usize> = Vec::new();
                        for &sib in sibs {
                            if sels.iter().any(|s| css_selects_dom(s, dom, sib, None, cache, scope_root)) {
                                matched.push(sib);
                            }
                        }
                        let total = matched.len();
                        let map: HashMap<usize, (usize, usize)> = matched
                            .into_iter()
                            .enumerate()
                            .map(|(pos, s)| (s, (pos, total)))
                            .collect();
                        cache.of_map.insert(ck, map);
                    }
                    let Some(&(pos, total)) = cache.of_map.get(&ck).and_then(|m| m.get(&nid)) else {
                        return false;
                    };
                    let pos_1 = if is_last { total - pos } else { pos + 1 };
                    if !css_an_plus_b_matches(*a, *b, pos_1 as i32) { return false; }
                } else {
                    let pos_1 = if is_last { sibs.len() - idx } else { idx + 1 };
                    if !css_an_plus_b_matches(*a, *b, pos_1 as i32) { return false; }
                }
            }
            CssPseudo::Not(arms) => {
                let ck = (std::rc::Rc::as_ptr(arms) as usize, nid, scope_root);
                let hit = if let Some(&v) = cache.not_map.get(&ck) {
                    v
                } else {
                    let v = arms.iter().any(|arm| css_selects_dom(arm, dom, nid, None, cache, scope_root));
                    cache.not_map.insert(ck, v);
                    v
                };
                if hit { return false; }
            }
            CssPseudo::Is(arms) => {
                let ck = (std::rc::Rc::as_ptr(arms) as usize, nid, scope_root);
                let hit = if let Some(&v) = cache.is_map.get(&ck) {
                    v
                } else {
                    let v = arms.iter().any(|arm| css_selects_dom(arm, dom, nid, None, cache, scope_root));
                    cache.is_map.insert(ck, v);
                    v
                };
                if !hit { return false; }
            }
            CssPseudo::Has(rel_list) => {
                if !css_has_matches_dom(rel_list, dom, nid, cache, scope_root) { return false; }
            }
            CssPseudo::Lang(langs) => {
                let Some(lang) = node.lang.as_deref() else { return false };
                let ll = lang.to_ascii_lowercase();
                if !langs.iter().any(|rng| {
                    ll == *rng || (ll.starts_with(rng.as_str()) && ll.as_bytes().get(rng.len()) == Some(&b'-'))
                }) {
                    return false;
                }
            }
        }
    }
    true
}

/// Iterative right-to-left frontier matcher over `steps` against `dom[nid]`.
/// Each combinator step visits every candidate ancestor/sibling at most once,
/// keeping matching O(N) per step with zero recursion (row 741).
fn css_selects_dom(
    steps: &[CssStep],
    dom: &[CssNode],
    nid: usize,
    anchor: Option<(CssComb, usize)>,
    cache: &mut CssMatchCache,
    scope_root: Option<usize>,
) -> bool {
    if steps.is_empty() { return true; }
    let last_idx = steps.len() - 1;
    if !css_step_matches_dom(&steps[last_idx], dom, nid, cache, scope_root) {
        return false;
    }
    let mut cur_set: Vec<usize> = vec![nid];
    for step_idx in (1..=last_idx).rev() {
        let comb = steps[step_idx].comb;
        let prev_step = &steps[step_idx - 1];
        let mut next_set: Vec<usize> = Vec::new();
        let mut visited: std::collections::HashSet<usize> = std::collections::HashSet::new();
        match comb {
            CssComb::Child => {
                for &cur in &cur_set {
                    if let Some(p) = dom[cur].parent && visited.insert(p)
                        && css_step_matches_dom(prev_step, dom, p, cache, scope_root)
                    {
                        next_set.push(p);
                    }
                }
            }
            CssComb::Descendant => {
                for &cur in &cur_set {
                    let mut p = dom[cur].parent;
                    while let Some(pid) = p {
                        if !visited.insert(pid) { break; }
                        if css_step_matches_dom(prev_step, dom, pid, cache, scope_root) {
                            next_set.push(pid);
                        }
                        p = dom[pid].parent;
                    }
                }
            }
            CssComb::Adjacent => {
                for &cur in &cur_set {
                    if let Some(prev) = css_prev_sibling(dom, cur) && visited.insert(prev)
                        && css_step_matches_dom(prev_step, dom, prev, cache, scope_root)
                    {
                        next_set.push(prev);
                    }
                }
            }
            CssComb::GeneralSibling => {
                for &cur in &cur_set {
                    let mut prev = css_prev_sibling(dom, cur);
                    while let Some(sid) = prev {
                        if !visited.insert(sid) { break; }
                        if css_step_matches_dom(prev_step, dom, sid, cache, scope_root) {
                            next_set.push(sid);
                        }
                        prev = css_prev_sibling(dom, sid);
                    }
                }
            }
        }
        if next_set.is_empty() {
            return false;
        }
        cur_set = next_set;
    }
    let Some((lead, a_nid)) = anchor else { return true };
    match lead {
        CssComb::Child => cur_set.iter().any(|&cur| dom[cur].parent == Some(a_nid)),
        CssComb::Descendant => {
            let mut visited: std::collections::HashSet<usize> = std::collections::HashSet::new();
            for &cur in &cur_set {
                let mut p = dom[cur].parent;
                while let Some(pid) = p {
                    if pid == a_nid { return true; }
                    if !visited.insert(pid) { break; }
                    p = dom[pid].parent;
                }
            }
            false
        }
        CssComb::Adjacent => cur_set.iter().any(|&cur| css_prev_sibling(dom, cur) == Some(a_nid)),
        CssComb::GeneralSibling => {
            let mut visited: std::collections::HashSet<usize> = std::collections::HashSet::new();
            for &cur in &cur_set {
                let mut prev = css_prev_sibling(dom, cur);
                while let Some(sid) = prev {
                    if sid == a_nid { return true; }
                    if !visited.insert(sid) { break; }
                    prev = css_prev_sibling(dom, sid);
                }
            }
            false
        }
    }
}

fn css_has_matches_dom(
    rel_list: &[(CssComb, Vec<CssStep>)],
    dom: &[CssNode],
    anchor_nid: usize,
    cache: &mut CssMatchCache,
    scope_root: Option<usize>,
) -> bool {
    for (arm_idx, (lead, steps)) in rel_list.iter().enumerate() {
        if steps.is_empty() { continue; }
        match *lead {
            CssComb::Child if steps.len() == 1 => {
                for &c in &dom[anchor_nid].children {
                    if css_selects_dom(steps, dom, c, Some((*lead, anchor_nid)), cache, scope_root) {
                        return true;
                    }
                }
            }
            CssComb::Descendant | CssComb::Child => {
                let mut stk: Vec<usize> = dom[anchor_nid].children.iter().rev().copied().collect();
                while let Some(cand) = stk.pop() {
                    if css_selects_dom(steps, dom, cand, Some((*lead, anchor_nid)), cache, scope_root) {
                        return true;
                    }
                    stk.extend(dom[cand].children.iter().rev().copied());
                }
            }
            CssComb::Adjacent | CssComb::GeneralSibling => {
                let Some(p) = dom[anchor_nid].parent else { continue };
                let sibs = &dom[p].children;
                let idx = dom[anchor_nid].child_index;
                if idx + 1 >= sibs.len() { continue; }
                if steps.len() == 1 {
                    if *lead == CssComb::Adjacent {
                        if css_selects_dom(steps, dom, sibs[idx + 1], Some((*lead, anchor_nid)), cache, scope_root) {
                            return true;
                        }
                    } else {
                        let ck = (p, rel_list.as_ptr() as usize, arm_idx, scope_root);
                        let max_idx = if let Some(&cached) = cache.has_tilde.get(&ck) {
                            cached
                        } else {
                            let mut found = -1isize;
                            for si in (0..sibs.len()).rev() {
                                if css_step_matches_dom(&steps[0], dom, sibs[si], cache, scope_root) {
                                    found = si as isize;
                                    break;
                                }
                            }
                            cache.has_tilde.insert(ck, found);
                            found
                        };
                        if (idx as isize) < max_idx {
                            return true;
                        }
                    }
                } else {
                    let mut stk: Vec<usize> = sibs[idx + 1..].iter().rev().copied().collect();
                    while let Some(cand) = stk.pop() {
                        if css_selects_dom(steps, dom, cand, Some((*lead, anchor_nid)), cache, scope_root) {
                            return true;
                        }
                        stk.extend(dom[cand].children.iter().rev().copied());
                    }
                }
            }
        }
    }
    false
}

/// Synthetic namespace URI for an undeclared XML prefix (row 870), matching
/// Python `_undeclared_prefix_uri` and Swift `undeclaredPrefixUri` so an
/// undeclared prefix never collapses into the null namespace (`""`) for CSS.
fn undeclared_prefix_uri(pfx: &str) -> String {
    match pfx {
        "xlink" => "http://www.w3.org/1999/xlink".to_string(),
        "svg" => SVG_NS.to_string(),
        "jas" => JAS_NS.to_string(),
        "inkscape" => INKSCAPE_NS.to_string(),
        "sodipodi" => SODIPODI_NS.to_string(),
        _ => {
            let mut out = String::from("urn:undeclared:");
            for &b in pfx.as_bytes() {
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                    out.push(b as char);
                } else {
                    use std::fmt::Write;
                    let _ = write!(out, "%{b:02X}");
                }
            }
            out
        }
    }
}

fn build_css_dom(root: &XmlNode) -> Vec<CssNode> {
    let mut dom: Vec<CssNode> = Vec::new();
    let mut stack: Vec<(&XmlNode, Option<usize>, XmlNsMap, Option<String>)> =
        vec![(root, None, XmlNsMap::default(), None)];
    while let Some((node, parent_id, above, inh_lang)) = stack.pop() {
        let ns_map = xml_ns_inside(node, &above);
        let (ns, local) = if let Some(rest) = node.tag.strip_prefix('{')
            && let Some(end_ns) = rest.find('}')
        {
            (rest[..end_ns].to_string(), rest[end_ns + 1..].to_string())
        } else if let Some((pfx, loc)) = node.tag.split_once(':') {
            let tag_ns = ns_map
                .get(pfx)
                .filter(|u| !u.is_empty())
                .cloned()
                .unwrap_or_else(|| undeclared_prefix_uri(pfx));
            (tag_ns, loc.to_string())
        } else {
            (xml_ns_of(&node.tag, &ns_map).unwrap_or_default().to_string(), node.tag.clone())
        };
        let mut attrs: HashMap<(String, String), String> = HashMap::new();
        let mut own_lang: Option<String> = None;
        for (k, v) in &node.attrs {
            if k == "xmlns" || k.starts_with("xmlns:") {
                continue;
            }
            if let Some(rest) = k.strip_prefix('{')
                && let Some(end_k) = rest.find('}')
            {
                let a_ns = rest[..end_k].to_string();
                let a_loc = rest[end_k + 1..].to_string();
                if a_ns == "http://www.w3.org/XML/1998/namespace" && a_loc == "lang" {
                    own_lang = Some(v.clone());
                }
                attrs.insert((a_ns, a_loc), v.clone());
            } else if let Some(colon) = k.find(':') {
                let pfx = &k[..colon];
                let a_loc = k[colon + 1..].to_string();
                let a_ns = if pfx == "xml" {
                    "http://www.w3.org/XML/1998/namespace".to_string()
                } else {
                    ns_map
                        .get(pfx)
                        .filter(|u| !u.is_empty())
                        .cloned()
                        .unwrap_or_else(|| undeclared_prefix_uri(pfx))
                };
                if a_ns == "http://www.w3.org/XML/1998/namespace" && a_loc == "lang" {
                    own_lang = Some(v.clone());
                }
                attrs.insert((a_ns, a_loc), v.clone());
            } else {
                if k == "lang" && own_lang.is_none() {
                    own_lang = Some(v.clone());
                }
                attrs.insert((String::new(), k.clone()), v.clone());
            }
        }
        let id = attrs.get(&(String::new(), "id".to_string())).cloned();
        let classes = attrs
            .get(&(String::new(), "class".to_string()))
            .map(|c| c.split(is_svg_ws_char).filter(|s| !s.is_empty()).map(String::from).collect())
            .unwrap_or_default();
        let lang = own_lang.or(inh_lang);
        let nid = dom.len();
        let child_index = if let Some(pid) = parent_id {
            let idx = dom[pid].children.len();
            dom[pid].children.push(nid);
            idx
        } else {
            0
        };
        dom.push(CssNode {
            tag: local,
            ns,
            id,
            classes,
            attrs,
            parent: parent_id,
            children: Vec::new(),
            child_index,
            type_index: 0,
            type_count: 1,
            has_non_empty_text: !node.text.is_empty(),
            lang: lang.clone(),
            is_shadow: false,
        });
        for ch in node.children.iter().rev() {
            stack.push((ch, Some(nid), std::rc::Rc::clone(&ns_map), lang.clone()));
        }
    }
    let dom_len = dom.len();
    for i in 0..dom_len {
        let kids = dom[i].children.clone();
        if !kids.is_empty() {
            let mut counts: HashMap<(String, String), usize> = HashMap::new();
            for &cid in &kids {
                let key = (dom[cid].ns.clone(), dom[cid].tag.clone());
                let idx_t = *counts.get(&key).unwrap_or(&0);
                dom[cid].type_index = idx_t;
                counts.insert(key, idx_t + 1);
            }
            for &cid in &kids {
                let key = (dom[cid].ns.clone(), dom[cid].tag.clone());
                dom[cid].type_count = counts[&key];
            }
        }
    }
    dom
}

/// Byte index just past a CSS quoted string starting at `s[start]` (`'` or `"`).
/// Follows CSS Syntax 3 §4.3.5: backslash escapes the next char (or CRLF);
/// an unescaped line end terminates a `<bad-string-token>` before the line end;
/// EOF closes the string.
fn css_string_end(s: &str, start: usize) -> usize {
    let b = s.as_bytes();
    let quote = b[start];
    let mut i = start + 1;
    let n = b.len();
    while i < n {
        match b[i] {
            b'\\' => {
                if i + 1 < n {
                    if b[i + 1] == b'\r' && i + 2 < n && b[i + 2] == b'\n' {
                        i += 3;
                    } else if let Some(ch) = s[i + 1..].chars().next() {
                        i += 1 + ch.len_utf8();
                    } else {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
            c if c == quote => return i + 1,
            b'\n' | b'\r' | b'\x0C' => return i,
            _ => i += 1,
        }
    }
    n
}

fn is_css_tok_sep(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0C' | b'\r' | 0x01)
}

fn trim_css_tok_sep(s: &str) -> &str {
    s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r' | '\x01'))
}

fn strip_css_comments(s: &str) -> String {
    if !s.contains("/*") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let n = b.len();
    let is_prev_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c >= 0x80;
    let is_nxt_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'\\' || c == b'(' || c == b'%' || c >= 0x80;
    let mut i = 0;
    let mut copy_from = 0;
    while i < n {
        if b[i] == b'\'' || b[i] == b'"' {
            i = css_string_end(s, i);
        } else if (b[i] == b'u' || b[i] == b'U') && let Some(u_end) = css_unquoted_url_end(s, i) {
            i = u_end;
        } else if b[i] == b'/' && i + 1 < n && b[i + 1] == b'*' {
            out.push_str(&s[copy_from..i]);
            let prev_ok = i > 0 && is_prev_word(b[i - 1]);
            match s[i + 2..].find("*/") {
                Some(end) => {
                    i = i + 2 + end + 2;
                    if prev_ok && i < n && is_nxt_word(b[i]) {
                        out.push('\x01');
                    }
                    copy_from = i;
                }
                None => return out,
            }
        } else {
            i += 1;
        }
    }
    out.push_str(&s[copy_from..]);
    out
}

/// Advance `i` past a CSS backslash escape at `bytes[i] == b'\\'`
/// (handling `\r\n` as a single newline per CSS Syntax 3 §3.3, and keeping
/// UTF-8 char boundaries intact).
fn skip_css_escape(s: &str, i: usize) -> usize {
    let b = s.as_bytes();
    if i + 2 < b.len() && b[i + 1] == b'\r' && b[i + 2] == b'\n' {
        i + 3
    } else if i + 1 < b.len() {
        i + 1 + s[i + 1..].chars().next().map_or(0, char::len_utf8)
    } else {
        b.len()
    }
}

/// CSS Syntax Level 3 EOF auto-closing of unclosed strings, unquoted `url(...)`,
/// and open `(`, `[`, `{` delimiters on a comment-stripped CSS string.
fn css_close_open_eof(s: &str) -> String {
    let b = s.as_bytes();
    let n = b.len();
    if b.last() != Some(&b'\\') && !b.iter().any(|&c| matches!(c, b'(' | b'[' | b'{' | b'\'' | b'"')) {
        return s.to_string();
    }
    let mut stack: Vec<u8> = Vec::new();
    let mut unclosed_quote: Option<u8> = None;
    let mut drop_trailing_bs = false;
    let mut replace_trailing_bs = false;
    let mut unclosed_url = false;
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == b'\\' {
            if i + 1 >= n {
                replace_trailing_bs = true;
                break;
            }
            i = skip_css_escape(s, i);
            continue;
        }
        if c == b'\'' || c == b'"' {
            let q = c;
            let mut j = i + 1;
            let mut closed = false;
            while j < n {
                let ch = b[j];
                if ch == b'\\' {
                    if j + 1 >= n {
                        drop_trailing_bs = true;
                        j = n;
                        break;
                    }
                    if matches!(b[j + 1], b'\n' | b'\r' | b'\x0c') {
                        if b[j + 1] == b'\r' && j + 2 < n && b[j + 2] == b'\n' {
                            j += 3;
                        } else {
                            j += 2;
                        }
                    } else if b[j + 1].is_ascii_hexdigit() {
                        let mut k = j + 1;
                        let lim = n.min(j + 7);
                        while k < lim && b[k].is_ascii_hexdigit() {
                            k += 1;
                        }
                        if k < n && matches!(b[k], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c') {
                            if b[k] == b'\r' && k + 1 < n && b[k + 1] == b'\n' {
                                k += 2;
                            } else {
                                k += 1;
                            }
                        }
                        j = k;
                    } else {
                        j = skip_css_escape(s, j);
                    }
                } else if ch == q {
                    j += 1;
                    closed = true;
                    break;
                } else if matches!(ch, b'\n' | b'\r' | b'\x0c') {
                    closed = true;
                    break;
                } else {
                    j += 1;
                }
            }
            if !closed {
                unclosed_quote = Some(q);
                break;
            }
            i = j;
            continue;
        }
        if (c == b'u' || c == b'U')
            && i + 4 <= n
            && b[i + 3] == b'('
            && s[i..i + 3].eq_ignore_ascii_case("url")
        {
            let prev_ok = i == 0 || {
                let pc = s[..i].chars().next_back().unwrap();
                !is_css_ident_char(pc) && !matches!(pc, '\\' | '#' | '@')
            };
            if prev_ok {
                match css_scan_unquoted_url(s, i + 3) {
                    Err(()) => {
                        let mut j = i + 4;
                        while j < n {
                            if b[j] == b'\\' {
                                j = skip_css_escape(s, j);
                            } else if b[j] == b')' {
                                j += 1;
                                break;
                            } else {
                                j += 1;
                            }
                        }
                        i = j;
                        continue;
                    }
                    Ok(Some(ue)) => {
                        if ue == n && b[n - 1] != b')' {
                            unclosed_url = true;
                            break;
                        }
                        i = ue;
                        continue;
                    }
                    Ok(None) => {}
                }
            }
            stack.push(b')');
            i += 4;
            continue;
        }
        match c {
            b'(' => stack.push(b')'),
            b'[' => stack.push(b']'),
            b'{' => stack.push(b'}'),
            b')' | b']' | b'}' => {
                if stack.last() == Some(&c) {
                    stack.pop();
                }
            }
            _ => {}
        }
        i += 1;
    }
    if unclosed_quote.is_none() && !unclosed_url && stack.is_empty() && !replace_trailing_bs {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + stack.len() + 4);
    if drop_trailing_bs {
        out.push_str(&s[..n - 1]);
    } else if replace_trailing_bs {
        out.push_str(&s[..n - 1]);
        out.push('\u{FFFD}');
    } else {
        out.push_str(s);
    }
    if let Some(q) = unclosed_quote {
        out.push(q as char);
    }
    if unclosed_url {
        out.push(')');
    }
    for &ch in stack.iter().rev() {
        out.push(ch as char);
    }
    out
}

/// Split a CSS declaration list on `;` outside quoted strings, escapes, unquoted `url()`,
/// and balanced delimiters (`()`, `[]`, `{}`).
fn split_css_declarations(body: &str) -> Vec<String> {
    let clean = strip_css_comments(body);
    let b = clean.as_bytes();
    let n = b.len();
    let mut items = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut stack: Vec<u8> = Vec::new();
    while i < n {
        if (b[i] == b'u' || b[i] == b'U') && let Some(u_end) = css_unquoted_url_end(&clean, i) {
            i = u_end;
            continue;
        }
        match b[i] {
            b'\\' => i = skip_css_escape(&clean, i),
            b'\'' | b'"' => i = css_string_end(&clean, i),
            b'(' => { stack.push(b')'); i += 1; }
            b'[' => { stack.push(b']'); i += 1; }
            b'{' => { stack.push(b'}'); i += 1; }
            b')' | b']' | b'}' => {
                if stack.last() == Some(&b[i]) {
                    stack.pop();
                }
                i += 1;
            }
            b';' if stack.is_empty() => {
                items.push(clean[start..i].to_string());
                start = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    items.push(clean[start..].to_string());
    items
}

/// Strip trailing `!important` only when `!` is at top level (outside quotes,
/// escapes, CDO tokens, unquoted `url()`, and balanced delimiters).
fn strip_top_level_important(value: &str) -> (&str, bool) {
    if !value.contains('!') {
        return (value, false);
    }
    let b = value.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut last_bang: Option<usize> = None;
    while i < n {
        if (b[i] == b'u' || b[i] == b'U') && let Some(u_end) = css_unquoted_url_end(value, i) {
            i = u_end;
            continue;
        }
        match b[i] {
            b'\\' => i = skip_css_escape(value, i),
            b'\'' | b'"' => i = css_string_end(value, i),
            b'<' if i + 4 <= n && &b[i..i + 4] == b"<!--" => i += 4,
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            b'{' => { brace += 1; i += 1; }
            b'}' => { brace = brace.saturating_sub(1); i += 1; }
            b'!' if paren == 0 && bracket == 0 && brace == 0 => { last_bang = Some(i); i += 1; }
            _ => i += 1,
        }
    }
    if let Some(bang) = last_bang
        && trim_svg_ws(&value[bang + 1..]).eq_ignore_ascii_case("important")
    {
        return (trim_svg_ws(&value[..bang]), true);
    }
    (value, false)
}

fn css_decode_escape(s: &str, pos: usize) -> Option<(char, usize)> {
    let b = s.as_bytes();
    let n = b.len();
    let i = pos + 1;
    if i >= n {
        return Some(('\u{FFFD}', n));
    }
    if matches!(b[i], b'\n' | b'\r' | b'\x0C') {
        return None;
    }
    if b[i].is_ascii_hexdigit() {
        let end = (i + 6).min(n);
        let mut j = i;
        while j < end && b[j].is_ascii_hexdigit() {
            j += 1;
        }
        let code = u32::from_str_radix(&s[i..j], 16).ok()?;
        if j < n {
            if b[j] == b'\r' && j + 1 < n && b[j + 1] == b'\n' {
                j += 2;
            } else if matches!(b[j], b' ' | b'\t' | b'\n' | b'\r' | b'\x0C') {
                j += 1;
            }
        }
        let ch = if code == 0 || code > 0x10_FFFF {
            '\u{FFFD}'
        } else {
            char::from_u32(code).unwrap_or('\u{FFFD}')
        };
        return Some((ch, j));
    }
    let ch = s[i..].chars().next()?;
    Some((ch, i + ch.len_utf8()))
}

fn css_parse_ident_at(s: &str, pos: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = pos;
    if i >= n { return None; }
    let mut out = String::new();
    let is_start = |c: char| c.is_ascii_alphabetic() || c == '_' || (c as u32) >= 0x80;
    let is_cont = |c: char| is_start(c) || c.is_ascii_digit() || c == '-';
    if b[i] == b'-' {
        out.push('-');
        i += 1;
        if i >= n { return None; }
        if b[i] == b'-' {
            out.push('-');
            i += 1;
        } else if b[i] == b'\\' {
            let (ch, nxt) = css_decode_escape(s, i)?;
            out.push(ch);
            i = nxt;
        } else {
            let ch = s[i..].chars().next()?;
            if !is_start(ch) { return None; }
            out.push(ch);
            i += ch.len_utf8();
        }
    } else if b[i] == b'\\' {
        let (ch, nxt) = css_decode_escape(s, i)?;
        out.push(ch);
        i = nxt;
    } else {
        let ch = s[i..].chars().next()?;
        if !is_start(ch) { return None; }
        out.push(ch);
        i += ch.len_utf8();
    }
    while i < n {
        if b[i] == b'\\' {
            let (ch, nxt) = css_decode_escape(s, i)?;
            out.push(ch);
            i = nxt;
        } else {
            let ch = s[i..].chars().next()?;
            if is_cont(ch) {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }
    Some((out, i))
}

fn css_parse_string_at(s: &str, pos: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let n = b.len();
    if pos >= n || !matches!(b[pos], b'\'' | b'"') { return None; }
    let quote = b[pos];
    let mut i = pos + 1;
    let mut out = String::new();
    while i < n {
        if b[i] == quote {
            return Some((out, i + 1));
        }
        if matches!(b[i], b'\n' | b'\r' | b'\x0C') {
            return None;
        }
        if b[i] == b'\\' {
            if i + 1 < n && matches!(b[i + 1], b'\n' | b'\r' | b'\x0C') {
                if b[i + 1] == b'\r' && i + 2 < n && b[i + 2] == b'\n' {
                    i += 3;
                } else {
                    i += 2;
                }
                continue;
            }
            let (ch, nxt) = css_decode_escape(s, i)?;
            out.push(ch);
            i = nxt;
        } else {
            let ch = s[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Some((out, n))
}

fn css_unescape_prop_name(raw: &str) -> String {
    let s = trim_svg_ws(raw);
    if !s.contains('\\') {
        return s.to_ascii_lowercase();
    }
    if let Some((ident, end)) = css_parse_ident_at(s, 0)
        && end == s.len()
    {
        return ident.to_ascii_lowercase();
    }
    s.to_ascii_lowercase()
}

/// Validate an unquoted `url(...)` token starting at `lparen` (`b'('`).
/// Returns `Ok(Some(end))` for a valid unquoted URL, `Ok(None)` if quoted `url('...')`,
/// or `Err(())` for `<bad-url-token>`.
fn css_scan_unquoted_url(val: &str, lparen: usize) -> Result<Option<usize>, ()> {
    let b = val.as_bytes();
    let n = b.len();
    let mut j = lparen + 1;
    while j < n && matches!(b[j], b' ' | b'\t' | b'\n' | b'\x0C' | b'\r') { j += 1; }
    if j < n && matches!(b[j], b'\'' | b'"') {
        return Ok(None);
    }
    while j < n && b[j] != b')' && !matches!(b[j], b' ' | b'\t' | b'\n' | b'\x0C' | b'\r') {
        let ch = b[j];
        if matches!(ch, b'\'' | b'"' | b'(' | 0x00..=0x08 | 0x0B | 0x0E..=0x1F | 0x7F) {
            return Err(());
        }
        if ch == b'\\' {
            if j + 1 >= n || matches!(b[j + 1], b'\n' | b'\r' | b'\x0C') {
                return Err(());
            }
            j = skip_css_escape(val, j);
        } else {
            j += 1;
        }
    }
    while j < n && matches!(b[j], b' ' | b'\t' | b'\n' | b'\x0C' | b'\r') { j += 1; }
    if j < n && b[j] != b')' {
        return Err(());
    }
    Ok(Some(if j < n { j + 1 } else { n }))
}

fn css_custom_prop_value_valid(val: &str) -> bool {
    css_validate_var_syntax(val)
}

fn css_is_valid_custom_prop_name(raw: &str) -> Option<String> {
    let s = trim_css_tok_sep(raw);
    if s.len() <= 2 { return None; }
    if !s.contains('\\') && s.starts_with("--")
        && s[2..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Some(s.to_string());
    }
    let (ident, end) = css_parse_ident_at(s, 0)?;
    if end != s.len() { return None; }
    if ident.starts_with("--") && ident.len() > 2 { Some(ident) } else { None }
}

/// `prop: value; ...` — the body of a rule, or an inline `style`. Keeps presentation,
/// geometry, and custom (`--*`) properties.
fn parse_css_declarations(body: &str) -> Vec<CssDecl> {
    let mut out = Vec::new();
    for item in split_css_declarations(body) {
        let Some(colon) = item.find(':') else { continue };
        let raw_prop = &item[..colon];
        if let Some(cname) = css_is_valid_custom_prop_name(raw_prop) {
            let (value, important) = strip_top_level_important(trim_svg_ws(&item[colon + 1..]));
            if css_validate_var_syntax(value) {
                out.push(CssDecl { prop: cname, value: value.to_string(), important });
            }
            continue;
        }
        let prop = css_unescape_prop_name(raw_prop);
        let (value, important) = strip_top_level_important(trim_svg_ws(&item[colon + 1..]));
        if value.is_empty()
            || (prop != "font"
                && !PRESENTATION_PROPERTIES.contains(&prop.as_str())
                && !GEOMETRY_PROPERTIES.contains(&prop.as_str()))
        {
            continue;
        }
        out.push(CssDecl { prop, value: value.to_string(), important });
    }
    out
}

fn split_css_selector_list(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            b',' if paren == 0 && bracket == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    out.push(&s[start..]);
    out
}

fn find_css_matching_paren(s: &str, open: usize) -> Option<usize> {
    let b = s.as_bytes();
    let n = b.len();
    let mut depth = 1usize;
    let mut i = open + 1;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { depth += 1; i += 1; }
            b')' => {
                depth -= 1;
                if depth == 0 { return Some(i); }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn css_decode_escapes_in_text(s: &str) -> Option<String> {
    if !s.contains('\\') {
        return Some(s.to_string());
    }
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0;
    while i < n {
        if b[i] == b'\\' {
            let (ch, nxt) = css_decode_escape(s, i)?;
            out.push(ch);
            i = nxt;
        } else {
            let ch = s[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    Some(out)
}

fn parse_clamped_i32(t: &str) -> Option<i32> {
    if t.is_empty() { return None; }
    let (neg, rest) = if let Some(r) = t.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = t.strip_prefix('+') {
        (false, r)
    } else {
        (false, t)
    };
    if rest.is_empty() || !rest.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut acc: i64 = 0;
    for &ch in rest.as_bytes() {
        acc = acc.saturating_mul(10).saturating_add(i64::from(ch - b'0'));
        if acc > 2_147_483_648 {
            acc = 2_147_483_648;
        }
    }
    if neg {
        Some((-acc).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
    } else {
        Some(acc.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
    }
}

fn parse_an_plus_b(raw: &str) -> Option<(i32, i32)> {
    let dec = css_decode_escapes_in_text(trim_svg_ws(raw))?;
    let s = trim_svg_ws(&dec).to_ascii_lowercase();
    if s.is_empty() { return None; }
    if s == "odd" { return Some((2, 1)); }
    if s == "even" { return Some((2, 0)); }
    let Some(ni) = s.find('n') else {
        return Some((0, parse_clamped_i32(&s)?));
    };
    let a = match &s[..ni] {
        "" | "+" => 1,
        "-" => -1,
        other => parse_clamped_i32(other)?,
    };
    let after_n = &s[ni + 1..];
    let b_str = trim_svg_ws(after_n);
    if b_str.is_empty() {
        return Some((a, 0));
    }
    let (neg, rest) = if let Some(r) = b_str.strip_prefix('+') {
        (false, trim_svg_ws(r))
    } else if let Some(r) = b_str.strip_prefix('-') {
        (true, trim_svg_ws(r))
    } else {
        return None;
    };
    if rest.is_empty() || !rest.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if neg && after_n.starts_with('-') && !after_n.chars().any(is_svg_ws_char) {
        if rest.parse::<i32>().is_err() {
            return None;
        }
    }
    let signed_str = if neg { format!("-{rest}") } else { rest.to_string() };
    let b_val = parse_clamped_i32(&signed_str)?;
    Some((a, b_val))
}

fn split_nth_of_clause(arg: &str) -> (&str, Option<&str>) {
    let b = arg.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let is_ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\x0C' | b'\r');
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(arg, i),
            b'\'' | b'"' => i = css_string_end(arg, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            _ if paren == 0 && bracket == 0 && i > 0 && is_ws(b[i - 1])
                && i + 2 < n && &arg.as_bytes()[i..i + 2] == b"of"
                && arg[i + 2..].chars().next().is_some_and(|ch| !is_css_ident_char(ch)) =>
            {
                return (&arg[..i], Some(&arg[i + 2..]));
            }
            _ => i += 1,
        }
    }
    (arg, None)
}

fn parse_css_attr_matcher(
    s: &str,
    pos: usize,
    namespaces: &HashMap<String, String>,
) -> Option<(CssAttrMatcher, usize)> {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = pos + 1;
    let is_ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\x0C' | b'\r');
    while i < n && is_ws(b[i]) { i += 1; }
    let (ns, name, mut i) = if i + 1 < n && b[i] == b'*' && b[i + 1] == b'|' {
        let (nm, nxt) = css_parse_ident_at(s, i + 2)?;
        (CssNsFilter::Any, nm, nxt)
    } else if i < n && b[i] == b'|' {
        let (nm, nxt) = css_parse_ident_at(s, i + 1)?;
        (CssNsFilter::None, nm, nxt)
    } else {
        let (first, nxt) = css_parse_ident_at(s, i)?;
        if nxt < n && b[nxt] == b'|' && (nxt + 1 >= n || b[nxt + 1] != b'=') {
            let uri = namespaces.get(&first)?;
            let (nm, nxt2) = css_parse_ident_at(s, nxt + 1)?;
            (CssNsFilter::Uri(uri.clone()), nm, nxt2)
        } else {
            (CssNsFilter::None, first, nxt)
        }
    };
    while i < n && is_ws(b[i]) { i += 1; }
    if i < n && b[i] == b']' {
        return Some((CssAttrMatcher { ns, name, op: CssAttrOp::Exists, value: String::new(), ci: false }, i + 1));
    }
    if i >= n { return None; }
    let op = if b[i] == b'=' {
        i += 1;
        CssAttrOp::Eq
    } else if i + 1 < n && b[i + 1] == b'=' {
        let op = match b[i] {
            b'~' => CssAttrOp::Includes,
            b'|' => CssAttrOp::DashMatch,
            b'^' => CssAttrOp::Prefix,
            b'$' => CssAttrOp::Suffix,
            b'*' => CssAttrOp::Substring,
            _ => return None,
        };
        i += 2;
        op
    } else {
        return None;
    };
    while i < n && is_ws(b[i]) { i += 1; }
    if i >= n { return None; }
    let (value, mut i) = if matches!(b[i], b'\'' | b'"') {
        css_parse_string_at(s, i)?
    } else {
        css_parse_ident_at(s, i)?
    };
    while i < n && is_ws(b[i]) { i += 1; }
    let mut ci = false;
    if i < n && matches!(b[i], b'i' | b'I') {
        ci = true;
        i += 1;
        while i < n && is_ws(b[i]) { i += 1; }
    }
    if i < n && b[i] == b']' {
        return Some((CssAttrMatcher { ns, name, op, value, ci }, i + 1));
    }
    None
}

/// A selector's steps, its specificity weight, and its leading combinator (for `:has()`).
fn is_std_css_pseudo_element(s: &str) -> bool {
    s.starts_with("-webkit-")
        || matches!(
            s,
            "before" | "after" | "first-line" | "first-letter" | "selection"
                | "marker" | "placeholder" | "backdrop" | "file-selector-button"
                | "target-text" | "spelling-error" | "grammar-error"
                | "view-transition" | "cue" | "search-text" | "scroll-marker"
                | "details-content" | "picker-icon" | "checkmark" | "column"
                | "scroll-marker-group"
        )
}

fn is_func_css_pseudo_element(s: &str) -> bool {
    matches!(
        s,
        "part" | "slotted" | "highlight" | "view-transition-group"
            | "view-transition-old" | "view-transition-new" | "view-transition-image-pair"
            | "picker" | "scroll-button" | "cue"
    )
}

fn is_legacy_single_colon_pseudo_element(s: &str) -> bool {
    matches!(s, "before" | "after" | "first-line" | "first-letter")
}

fn is_static_false_css_pseudo_class(s: &str) -> bool {
    matches!(
        s,
        "hover" | "active" | "focus" | "focus-visible" | "focus-within"
            | "visited" | "target" | "checked" | "disabled" | "enabled" | "link"
            | "any-link" | "indeterminate" | "placeholder-shown" | "default"
            | "valid" | "invalid" | "in-range" | "out-of-range" | "required"
            | "optional" | "autofill" | "fullscreen" | "modal"
            | "read-only" | "read-write" | "target-current" | "user-valid" | "user-invalid"
            | "popover-open" | "open" | "playing" | "paused" | "muted" | "seeking"
            | "buffering" | "stalled" | "volume-locked" | "picture-in-picture"
            | "host" | "past" | "current" | "future"
            | "-webkit-any-link" | "-webkit-autofill" | "-webkit-full-screen" | "-webkit-drag"
            | "window-inactive" | "horizontal" | "vertical"
            | "active-view-transition" | "corner-present"
    )
}

#[allow(clippy::too_many_arguments)]
fn parse_selector_ext(
    sel: &str,
    namespaces: &HashMap<String, String>,
    allow_leading_combinator: bool,
    depth: usize,
    in_has: bool,
    in_is_or_has: bool,
    forbid_pseudo_elem: bool,
    parent: Option<(&std::rc::Rc<Vec<Vec<CssStep>>>, usize)>,
    mut flags: Option<&mut [bool; 3]>,
    forgiving: bool,
) -> Option<(Vec<CssStep>, usize, CssComb)> {
    if depth > 16 { return None; }
    let s = trim_svg_ws(sel);
    if s.is_empty() { return None; }
    let b = s.as_bytes();
    let n = b.len();
    let is_ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\x0C' | b'\r');
    let mut i = 0usize;
    let mut lead_comb = CssComb::Descendant;
    if allow_leading_combinator && matches!(b[i], b'>' | b'+' | b'~') {
        lead_comb = match b[i] {
            b'>' => CssComb::Child,
            b'+' => CssComb::Adjacent,
            _ => CssComb::GeneralSibling,
        };
        if let Some(ref mut fl) = flags { fl[2] = true; }
        i += 1;
        while i < n && is_ws(b[i]) { i += 1; }
        if i >= n { return None; }
    }
    let mut steps = Vec::new();
    let mut weight = 0usize;
    loop {
        let mut step = CssStep::default();
        if !in_is_or_has && let Some(u) = namespaces.get("") {
            step.ns = CssNsFilter::Uri(u.clone());
        }
        let mut explicit_type_or_ns = false;
        if !steps.is_empty() && matches!(b[i], b'>' | b'+' | b'~') {
            step.comb = match b[i] {
                b'>' => CssComb::Child,
                b'+' => CssComb::Adjacent,
                _ => CssComb::GeneralSibling,
            };
            i += 1;
            while i < n && is_ws(b[i]) { i += 1; }
            if i >= n { return None; }
        }
        let start_i = i;
        if i < n && b[i] == b'|' {
            step.ns = CssNsFilter::None;
            explicit_type_or_ns = true;
            i += 1;
            if i < n && b[i] == b'*' {
                i += 1;
            } else {
                let (tag, nxt) = css_parse_ident_at(s, i)?;
                step.tag = Some(tag);
                weight += 1;
                i = nxt;
            }
        } else if i + 1 < n && b[i] == b'*' && b[i + 1] == b'|' {
            step.ns = CssNsFilter::Any;
            explicit_type_or_ns = true;
            i += 2;
            if i < n && b[i] == b'*' {
                i += 1;
            } else {
                let (tag, nxt) = css_parse_ident_at(s, i)?;
                step.tag = Some(tag);
                weight += 1;
                i = nxt;
            }
        } else if i < n && b[i] == b'*' {
            if let Some(u) = namespaces.get("") {
                step.ns = CssNsFilter::Uri(u.clone());
            }
            explicit_type_or_ns = true;
            i += 1;
        } else if let Some((ident, nxt)) = css_parse_ident_at(s, i) {
            explicit_type_or_ns = true;
            if nxt < n && b[nxt] == b'|' {
                let uri = namespaces.get(&ident)?;
                step.ns = CssNsFilter::Uri(uri.clone());
                i = nxt + 1;
                if i < n && b[i] == b'*' {
                    i += 1;
                } else {
                    let (tag, nxt2) = css_parse_ident_at(s, i)?;
                    step.tag = Some(tag);
                    weight += 1;
                    i = nxt2;
                }
            } else {
                if let Some(u) = namespaces.get("") {
                    step.ns = CssNsFilter::Uri(u.clone());
                }
                step.tag = Some(ident);
                weight += 1;
                i = nxt;
            }
        }
        let mut saw_pseudo_elem = false;
        while i < n {
            if saw_pseudo_elem {
                if b[i] == b':' && i + 1 < n && b[i + 1] == b':' {
                    if let Some((pn, nxt)) = css_parse_ident_at(s, i + 2)
                        && pn.eq_ignore_ascii_case("marker")
                        && !(nxt < n && b[nxt] == b'(')
                    {
                        i = nxt;
                        weight += 1;
                        continue;
                    }
                } else if b[i] == b':' {
                    if let Some((pn, nxt)) = css_parse_ident_at(s, i + 1)
                        && (pn.eq_ignore_ascii_case("is") || pn.eq_ignore_ascii_case("where"))
                        && nxt < n && b[nxt] == b'('
                    {
                        let close_p = find_css_matching_paren(s, nxt)?;
                        i = close_p + 1;
                        continue;
                    }
                }
                return None;
            }
            match b[i] {
                b'&' => {
                    if !explicit_type_or_ns {
                        step.ns = CssNsFilter::Any;
                    }
                    i += 1;
                    if let Some(ref mut fl) = flags { fl[0] = true; }
                    if let Some((p_steps, p_weight)) = parent {
                        step.pseudos.push(CssPseudo::Is(std::rc::Rc::clone(p_steps)));
                        weight += p_weight;
                    } else {
                        step.pseudos.push(CssPseudo::WhereScope);
                    }
                }
                b'.' => {
                    let (cls, nxt) = css_parse_ident_at(s, i + 1)?;
                    step.classes.push(cls);
                    weight += 1_000;
                    i = nxt;
                }
                b'#' => {
                    let (nid, nxt) = css_parse_ident_at(s, i + 1)?;
                    step.ids.push(nid);
                    weight += 1_000_000;
                    i = nxt;
                }
                b'[' => {
                    let (am, nxt) = parse_css_attr_matcher(s, i, namespaces)?;
                    step.attrs.push(am);
                    weight += 1_000;
                    i = nxt;
                }
                b':' => {
                    if i + 1 < n && b[i + 1] == b':' {
                        if forbid_pseudo_elem { return None; }
                        let (pname, nxt) = css_parse_ident_at(s, i + 2)?;
                        let plow_pe = pname.to_ascii_lowercase();
                        if nxt < n && b[nxt] == b'(' {
                            if !is_func_css_pseudo_element(&plow_pe) { return None; }
                            let close_p = find_css_matching_paren(s, nxt)?;
                            if trim_svg_ws(&s[nxt + 1..close_p]).is_empty() { return None; }
                            i = close_p + 1;
                        } else {
                            if !is_std_css_pseudo_element(&plow_pe) { return None; }
                            i = nxt;
                        }
                        step.pseudos.push(CssPseudo::NeverMatch);
                        weight += 1;
                        saw_pseudo_elem = true;
                        continue;
                    }
                    let (pname, nxt) = css_parse_ident_at(s, i + 1)?;
                    let plow = pname.to_ascii_lowercase();
                    if nxt < n && b[nxt] == b'(' {
                        let close_p = find_css_matching_paren(s, nxt)?;
                        let arg = &s[nxt + 1..close_p];
                        i = close_p + 1;
                        match plow.as_str() {
                            "not" => {
                                let mut arms = Vec::new();
                                let mut max_w = 0;
                                for arm in split_css_selector_list(arg) {
                                    let (st, w, _) = parse_selector_ext(arm, namespaces, false, depth + 1, in_has, in_is_or_has, true, parent, flags.as_deref_mut(), forgiving)?;
                                    arms.push(st);
                                    max_w = max_w.max(w);
                                }
                                if arms.is_empty() { return None; }
                                step.pseudos.push(CssPseudo::Not(std::rc::Rc::new(arms)));
                                weight += max_w;
                            }
                            "is" | "where" => {
                                let mut arms = Vec::new();
                                let mut max_w = 0;
                                for arm in split_css_selector_list(arg) {
                                    if let Some((st, w, _)) = parse_selector_ext(arm, namespaces, false, depth + 1, in_has, true, true, parent, flags.as_deref_mut(), forgiving) {
                                        arms.push(st);
                                        max_w = max_w.max(w);
                                    } else if !forgiving {
                                        return None;
                                    }
                                }
                                if !forgiving && arms.is_empty() { return None; }
                                step.pseudos.push(CssPseudo::Is(std::rc::Rc::new(arms)));
                                if plow == "is" { weight += max_w; }
                            }
                            "-webkit-any" => {
                                let mut arms = Vec::new();
                                for arm in split_css_selector_list(arg) {
                                    let (st, _, _) = parse_selector_ext(arm, namespaces, false, depth + 1, true, in_is_or_has, true, parent, flags.as_deref_mut(), forgiving)?;
                                    if st.len() != 1 { return None; }
                                    arms.push(st);
                                }
                                if arms.is_empty() { return None; }
                                step.pseudos.push(CssPseudo::Is(std::rc::Rc::new(arms)));
                                weight += 1_000;
                            }
                            "has" => {
                                if in_has { return None; }
                                let mut rel = Vec::new();
                                let mut max_w = 0;
                                for arm in split_css_selector_list(arg) {
                                    let (st, w, lc) = parse_selector_ext(arm, namespaces, true, depth + 1, true, true, true, parent, flags.as_deref_mut(), forgiving)?;
                                    rel.push((lc, st));
                                    max_w = max_w.max(w);
                                }
                                if rel.is_empty() { return None; }
                                step.pseudos.push(CssPseudo::Has(rel));
                                weight += max_w;
                            }
                            "nth-child" | "nth-last-child" => {
                                let (ab_raw, of_raw) = split_nth_of_clause(arg);
                                let (a, b_val) = parse_an_plus_b(ab_raw)?;
                                let mut of_w = 0;
                                let of_sels = if let Some(of_s) = of_raw {
                                    let mut list = Vec::new();
                                    for arm in split_css_selector_list(of_s) {
                                        let (st, w, _) = parse_selector_ext(arm, namespaces, false, depth + 1, in_has, in_is_or_has, forbid_pseudo_elem, parent, flags.as_deref_mut(), forgiving)?;
                                        list.push(st);
                                        of_w = of_w.max(w);
                                    }
                                    if list.is_empty() { return None; }
                                    Some(list)
                                } else {
                                    None
                                };
                                step.pseudos.push(if plow == "nth-child" {
                                    CssPseudo::NthChild(a, b_val, of_sels)
                                } else {
                                    CssPseudo::NthLastChild(a, b_val, of_sels)
                                });
                                weight += 1_000 + of_w;
                            }
                            "nth-of-type" => {
                                let (a, b_val) = parse_an_plus_b(arg)?;
                                step.pseudos.push(CssPseudo::NthOfType(a, b_val));
                                weight += 1_000;
                            }
                            "nth-last-of-type" => {
                                let (a, b_val) = parse_an_plus_b(arg)?;
                                step.pseudos.push(CssPseudo::NthLastOfType(a, b_val));
                                weight += 1_000;
                            }
                            "lang" => {
                                let t = trim_svg_ws(arg);
                                if t.is_empty() { return None; }
                                let (val, end) = css_parse_ident_at(t, 0)?;
                                if end != t.len() { return None; }
                                step.pseudos.push(CssPseudo::Lang(vec![val.to_ascii_lowercase()]));
                                weight += 1_000;
                            }
                            "dir" => {
                                let t = trim_svg_ws(arg);
                                if t.is_empty() { return None; }
                                let (val, end) = css_parse_ident_at(t, 0)?;
                                if end != t.len() { return None; }
                                if !val.eq_ignore_ascii_case("ltr") {
                                    step.pseudos.push(CssPseudo::NeverMatch);
                                }
                                weight += 1_000;
                            }
                            "host" | "host-context" => {
                                let (st, w, _) = parse_selector_ext(arg, namespaces, false, depth + 1, true, in_is_or_has, true, parent, flags.as_deref_mut(), forgiving)?;
                                if st.len() != 1 { return None; }
                                step.pseudos.push(CssPseudo::NeverMatch);
                                weight += 1_000 + w;
                            }
                            "state" | "active-view-transition-type" => {
                                let t = trim_svg_ws(arg);
                                if t.is_empty() { return None; }
                                let (_, end) = css_parse_ident_at(t, 0)?;
                                if end != t.len() { return None; }
                                step.pseudos.push(CssPseudo::NeverMatch);
                                weight += 1_000;
                            }
                            _ => return None,
                        }
                    } else {
                        i = nxt;
                        match plow.as_str() {
                            "root" => {
                                step.pseudos.push(CssPseudo::Root);
                                weight += 1_000;
                            }
                            "scope" => {
                                step.pseudos.push(CssPseudo::Scope);
                                weight += 1_000;
                                if let Some(ref mut fl) = flags { fl[1] = true; }
                            }
                            "defined" => {
                                weight += 1_000;
                            }
                            "empty" => { step.pseudos.push(CssPseudo::Empty); weight += 1_000; }
                            "first-child" => { step.pseudos.push(CssPseudo::FirstChild); weight += 1_000; }
                            "last-child" => { step.pseudos.push(CssPseudo::LastChild); weight += 1_000; }
                            "only-child" => { step.pseudos.push(CssPseudo::OnlyChild); weight += 1_000; }
                            "first-of-type" => { step.pseudos.push(CssPseudo::FirstOfType); weight += 1_000; }
                            "last-of-type" => { step.pseudos.push(CssPseudo::LastOfType); weight += 1_000; }
                            "only-of-type" => { step.pseudos.push(CssPseudo::OnlyOfType); weight += 1_000; }
                            p if is_static_false_css_pseudo_class(p) => {
                                step.pseudos.push(CssPseudo::NeverMatch);
                                weight += 1_000;
                            }
                            p if !forbid_pseudo_elem && is_legacy_single_colon_pseudo_element(p) => {
                                step.pseudos.push(CssPseudo::NeverMatch);
                                weight += 1;
                                saw_pseudo_elem = true;
                            }
                            _ => return None,
                        }
                    }
                }
                _ => break,
            }
        }
        if i == start_i { return None; }
        steps.push(step);
        let ws_start = i;
        while i < n && is_ws(b[i]) { i += 1; }
        if i >= n { return Some((steps, weight, lead_comb)); }
        if saw_pseudo_elem { return None; }
        if i == ws_start && !matches!(b[i], b'>' | b'+' | b'~') { return None; }
    }
}

fn parse_namespace_at_rule(rest: &str) -> (Option<(String, String)>, &str) {
    let b = rest.as_bytes();
    let n = b.len();
    let mut i = 10;
    while i < n && is_css_tok_sep(b[i]) { i += 1; }
    let mut prefix = String::new();
    let is_url = |p: usize| p + 4 <= n && b[p..p + 4].eq_ignore_ascii_case(b"url(");
    if i < n && !matches!(b[i], b'\'' | b'"') && !is_url(i) {
        let Some((pfx, nxt)) = css_parse_ident_at(rest, i) else {
            return (None, skip_at_rule(rest).0);
        };
        prefix = pfx;
        i = nxt;
        while i < n && is_css_tok_sep(b[i]) { i += 1; }
    }
    let mut uri: Option<String> = None;
    if i < n && matches!(b[i], b'\'' | b'"') {
        if let Some((u, nxt)) = css_parse_string_at(rest, i) {
            uri = Some(u);
            i = nxt;
        }
    } else if is_url(i) {
        if let Some(close_p) = find_css_matching_paren(rest, i + 3) {
            let inner = trim_css_tok_sep(&rest[i + 4..close_p]);
            if !inner.is_empty() && matches!(inner.as_bytes()[0], b'\'' | b'"') {
                if let Some((u, end)) = css_parse_string_at(inner, 0)
                    && end == inner.len()
                {
                    uri = Some(u);
                }
            } else {
                uri = css_decode_escapes_in_text(inner);
            }
            i = close_p + 1;
        }
    }
    while i < n && is_css_tok_sep(b[i]) { i += 1; }
    if let Some(u) = uri && i < n && b[i] == b';' {
        return (Some((prefix, u)), &rest[i + 1..]);
    }
    (None, skip_at_rule(rest).0)
}

/// If `s[i..]` starts an unquoted CSS `url(...)` token (not preceded by an
/// ident char and not immediately followed by a quote), consume through the
/// first unescaped `)` (or EOF) per CSS Syntax 3 `<url-token>`/`<bad-url-token>`.
fn css_unquoted_url_end(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let n = b.len();
    if i + 4 > n || !b[i..i + 4].eq_ignore_ascii_case(b"url(") {
        return None;
    }
    if i > 0 {
        let prev = s[..i].chars().next_back()?;
        if is_css_ident_char(prev) || matches!(prev, '\\' | '#' | '@') {
            return None;
        }
    }
    let mut j = i + 4;
    while j < n && matches!(b[j], b' ' | b'\t' | b'\n' | b'\x0C' | b'\r') {
        j += 1;
    }
    if j < n && matches!(b[j], b'\'' | b'"') {
        return None;
    }
    while j < n {
        match b[j] {
            b'\\' => j = skip_css_escape(s, j),
            b')' => return Some(j + 1),
            _ => j += 1,
        }
    }
    Some(n)
}

/// Find matching `}` for `s[open] == '{'`, skipping quoted strings, escapes,
/// and nested `{...}` / `(...)` / `[...]` blocks per CSS Syntax Level 3.
/// Returns `(body_end, next_start)`. Unclosed blocks auto-close at EOF.
fn find_css_block_end(s: &str, open: usize) -> (usize, usize) {
    let b = s.as_bytes();
    let n = b.len();
    let mut stack: Vec<u8> = vec![b'}'];
    let mut i = open + 1;
    while i < n {
        if (b[i] == b'u' || b[i] == b'U') && let Some(u_end) = css_unquoted_url_end(s, i) {
            i = u_end;
            continue;
        }
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { stack.push(b')'); i += 1; }
            b'[' => { stack.push(b']'); i += 1; }
            b'{' => { stack.push(b'}'); i += 1; }
            b')' | b']' | b'}' => {
                if stack.last() == Some(&b[i]) {
                    stack.pop();
                    if stack.is_empty() {
                        return (i, i + 1);
                    }
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    (n, n)
}

/// Skip one at-rule starting at `s[0] == '@'`: through top-level `;` or balanced `{...}`.
/// Returns `(tail, had_block)`.
fn skip_at_rule(s: &str) -> (&str, bool) {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 1;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    while i < n {
        if let Some(u_end) = css_unquoted_url_end(s, i) {
            i = u_end;
            continue;
        }
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            b';' if paren == 0 && bracket == 0 => return (&s[i + 1..], false),
            b'{' if paren == 0 && bracket == 0 => {
                let (_, next) = find_css_block_end(s, i);
                return (&s[next..], true);
            }
            _ => i += 1,
        }
    }
    ("", false)
}

fn is_block_at_rule_forbidding_late_ns(name: &str) -> bool {
    matches!(
        name,
        "media" | "supports" | "font-face" | "keyframes" | "-webkit-keyframes"
            | "page" | "container" | "scope" | "starting-style" | "property"
            | "counter-style" | "font-feature-values" | "font-palette-values" | "layer"
    )
}

struct CssPropertyDef {
    syntax: String,
    inherits: bool,
    initial_value: Option<String>,
}

const CSS_VAR_MAX_BYTES: usize = 65536;

fn css_has_relative_length_unit(s: &str) -> bool {
    css_has_unit(s, |u| matches!(
        u,
        "em" | "rem" | "ex" | "rex" | "cap" | "rcap" | "ch" | "rch" | "ic" | "ric" | "lh" | "rlh"
        | "cqw" | "cqh" | "cqi" | "cqb" | "cqmin" | "cqmax"
    ))
}

/// Whether `s` holds a number whose unit, in small letters, is one of those wanted.
fn css_has_unit(s: &str, want: impl Fn(&str) -> bool) -> bool {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if b[i].is_ascii_digit() || (b[i] == b'.' && i + 1 < n && b[i + 1].is_ascii_digit()) {
            while i < n && (b[i].is_ascii_digit() || b[i] == b'.') { i += 1; }
            if i < n && (b[i] == b'e' || b[i] == b'E') {
                let mut j = i + 1;
                if j < n && (b[j] == b'+' || b[j] == b'-') { j += 1; }
                if j < n && b[j].is_ascii_digit() {
                    i = j;
                    while i < n && b[i].is_ascii_digit() { i += 1; }
                }
            }
            let u_start = i;
            while i < n && b[i].is_ascii_alphabetic() { i += 1; }
            if i > u_start {
                let u = s[u_start..i].to_ascii_lowercase();
                if want(&u) {
                    return true;
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

fn css_wide_keyword(val: &str) -> Option<&'static str> {
    // The bound is the word's, however many spaces stand about it.
    let s = trim_svg_ws(val);
    if s.is_empty() || s.len() > 128 { return None; }
    let canon = |raw: &str| -> Option<&'static str> {
        if raw.eq_ignore_ascii_case("initial") { Some("initial") }
        else if raw.eq_ignore_ascii_case("inherit") { Some("inherit") }
        else if raw.eq_ignore_ascii_case("unset") { Some("unset") }
        else if raw.eq_ignore_ascii_case("revert") { Some("revert") }
        else if raw.eq_ignore_ascii_case("revert-layer") { Some("revert-layer") }
        else { None }
    };
    if !s.contains('\\') {
        return if s.len() <= 12 { canon(s) } else { None };
    }
    let (ident, end) = css_parse_ident_at(s, 0)?;
    if end != s.len() { return None; }
    canon(&ident)
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum SubstFnKind {
    Var,
    Env,
    Attr,
}

fn css_token_glue_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '#' | '.' | '+' | '%') || !c.is_ascii()
}

fn css_find_subst_open(s: &str, start: usize, end: usize) -> Option<(usize, usize, SubstFnKind)> {
    let b = s.as_bytes();
    let n = end.min(b.len());
    let mut i = start;
    while i < n {
        let c = b[i];
        if c == b'\'' || c == b'"' {
            i = css_string_end(s, i);
            continue;
        }
        let prev_ok = i == start
            || s[..i].chars().next_back().is_none_or(|ch| !is_css_ident_char(ch) && !matches!(ch, '\\' | '#' | '@'));
        if prev_ok {
            if (c == b'v' || c == b'V') && i + 4 <= n && b[i + 3] == b'(' && b[i..i + 3].eq_ignore_ascii_case(b"var") {
                return Some((i, i + 3, SubstFnKind::Var));
            }
            if (c == b'e' || c == b'E') && i + 4 <= n && b[i + 3] == b'(' && b[i..i + 3].eq_ignore_ascii_case(b"env") {
                return Some((i, i + 3, SubstFnKind::Env));
            }
            if (c == b'a' || c == b'A') && i + 5 <= n && b[i + 4] == b'(' && b[i..i + 4].eq_ignore_ascii_case(b"attr") {
                return Some((i, i + 4, SubstFnKind::Attr));
            }
            if (c == b'u' || c == b'U') && i + 4 <= n && b[i + 3] == b'(' && b[i..i + 3].eq_ignore_ascii_case(b"url") {
                let mut j = i + 4;
                while j < n && matches!(b[j], b' ' | b'\t' | b'\n' | b'\x0C' | b'\r') { j += 1; }
                if j < n && b[j] != b'\'' && b[j] != b'"' {
                    i = css_unquoted_url_end(s, i).unwrap_or(n).min(n);
                    continue;
                }
                i += 4;
                continue;
            }
            if (c == b'\\' && i + 1 < n && !matches!(b[i + 1], b'\n' | b'\r' | b'\x0C'))
                || (c != b'\\' && s[i..n].chars().next().is_some_and(is_css_ident_start))
            {
                let mut j = i;
                let mut has_esc = false;
                while j < n {
                    if b[j] == b'\\' {
                        if j + 1 < n && matches!(b[j + 1], b'\n' | b'\r' | b'\x0C') {
                            break;
                        }
                        has_esc = true;
                        j = skip_css_escape(s, j);
                    } else if let Some(ch) = s[j..n].chars().next() && is_css_ident_char(ch) {
                        j += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if has_esc && j < n && b[j] == b'(' && let Some((ident, iend)) = css_parse_ident_at(s, i) && iend == j {
                    if ident.eq_ignore_ascii_case("var") { return Some((i, j, SubstFnKind::Var)); }
                    if ident.eq_ignore_ascii_case("env") { return Some((i, j, SubstFnKind::Env)); }
                    if ident.eq_ignore_ascii_case("attr") { return Some((i, j, SubstFnKind::Attr)); }
                    if ident.eq_ignore_ascii_case("url") {
                        let mut k = j + 1;
                        while k < n && matches!(b[k], b' ' | b'\t' | b'\n' | b'\x0C' | b'\r') { k += 1; }
                        if k < n && b[k] != b'\'' && b[k] != b'"' {
                            i = find_css_matching_paren(s, j).map_or(n, |p| (p + 1).min(n));
                            continue;
                        }
                    }
                }
                i = j.max(i + 1);
                continue;
            }
        }
        if c == b'\\' {
            i = skip_css_escape(s, i);
        } else if c >= 0x80 {
            i += s[i..n].chars().next().map_or(1, char::len_utf8);
        } else {
            i += 1;
        }
    }
    None
}

fn css_has_var(s: &str) -> bool {
    css_find_subst_open(s, 0, s.len()).is_some()
}

fn css_find_top_level_comma(s: &str, lo: usize, hi: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = lo;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    while i < hi {
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            b'{' => { brace += 1; i += 1; }
            b'}' => { brace = brace.saturating_sub(1); i += 1; }
            b',' if paren == 0 && bracket == 0 && brace == 0 => return Some(i),
            _ => i += 1,
        }
    }
    None
}

fn css_split_var_args(inner: &str) -> (&str, Option<&str>) {
    match css_find_top_level_comma(inner, 0, inner.len()) {
        Some(c) => (&inner[..c], Some(&inner[c + 1..])),
        None => (inner, None),
    }
}

/// Single-pass O(n) iterative validator for CSS custom property values and
/// every nested `var(...)`/`env(...)`/`attr(...)` call (rejecting top-level
/// `;`/`!` inside the value and inside any fallback, bad strings, bad unquoted
/// URLs, and unbalanced delimiters).
fn css_validate_var_syntax(s: &str) -> bool {
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Ctx {
        Paren,
        Bracket,
        Brace,
        VarName(usize),
        EnvName(usize),
        Attr(usize),
        Fb,
    }
    let b = s.as_bytes();
    let n = b.len();
    let mut ctx: Vec<Ctx> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let c = b[i];
        let top = ctx.last().copied();
        let in_fn_name = matches!(top, Some(Ctx::VarName(_) | Ctx::EnvName(_)));
        if c == b',' {
            match top {
                Some(Ctx::VarName(st)) => {
                    if css_is_valid_custom_prop_name(&s[st..i]).is_none() { return false; }
                    *ctx.last_mut().unwrap() = Ctx::Fb;
                    i += 1;
                    continue;
                }
                Some(Ctx::EnvName(st)) => {
                    let t = trim_svg_ws(&s[st..i]);
                    if t.is_empty() || css_parse_ident_at(t, 0).is_none_or(|(_, e)| e != t.len()) {
                        return false;
                    }
                    *ctx.last_mut().unwrap() = Ctx::Fb;
                    i += 1;
                    continue;
                }
                _ => {}
            }
        }
        if c == b'\\' {
            let prev_ok = i == 0
                || s[..i].chars().next_back().is_none_or(|ch| !is_css_ident_char(ch) && !matches!(ch, '\\' | '#' | '@'));
            if prev_ok && i + 1 < n && !matches!(b[i + 1], b'\n' | b'\r' | b'\x0C')
                && let Some((ident, lp)) = css_parse_ident_at(s, i)
                && lp < n && b[lp] == b'('
            {
                if ident.eq_ignore_ascii_case("url") {
                    match css_scan_unquoted_url(s, lp) {
                        Err(()) => return false,
                        Ok(Some(u_end)) => { i = u_end; continue; }
                        Ok(None) => {}
                    }
                } else if !in_fn_name {
                    if ident.eq_ignore_ascii_case("var") { ctx.push(Ctx::VarName(lp + 1)); i = lp + 1; continue; }
                    if ident.eq_ignore_ascii_case("env") { ctx.push(Ctx::EnvName(lp + 1)); i = lp + 1; continue; }
                    if ident.eq_ignore_ascii_case("attr") { ctx.push(Ctx::Attr(lp + 1)); i = lp + 1; continue; }
                }
            }
            i = skip_css_escape(s, i);
            continue;
        }
        if c == b'\'' || c == b'"' {
            let q = c;
            let mut j = i + 1;
            while j < n {
                if b[j] == b'\\' { j = skip_css_escape(s, j); }
                else if b[j] == q { j += 1; break; }
                else if matches!(b[j], b'\n' | b'\r' | b'\x0C') { return false; }
                else { j += 1; }
            }
            i = j;
            continue;
        }
        if c == b'<' && i + 4 <= n && &b[i..i + 4] == b"<!--" {
            i += 4;
            continue;
        }
        if (c == b'u' || c == b'U') && i + 4 <= n && b[i + 3] == b'(' && b[i..i + 3].eq_ignore_ascii_case(b"url") {
            let prev_ok = i == 0
                || s[..i].chars().next_back().is_none_or(|ch| !is_css_ident_char(ch) && !matches!(ch, '\\' | '#' | '@'));
            if prev_ok {
                match css_scan_unquoted_url(s, i + 3) {
                    Err(()) => return false,
                    Ok(Some(u_end)) => { i = u_end; continue; }
                    Ok(None) => {}
                }
            }
            ctx.push(Ctx::Paren);
            i += 4;
            continue;
        }
        if !in_fn_name {
            let prev_ok = i == 0
                || s[..i].chars().next_back().is_none_or(|ch| !is_css_ident_char(ch) && !matches!(ch, '\\' | '#' | '@'));
            if prev_ok {
                if (c == b'v' || c == b'V') && i + 4 <= n && b[i + 3] == b'(' && b[i..i + 3].eq_ignore_ascii_case(b"var") {
                    ctx.push(Ctx::VarName(i + 4));
                    i += 4;
                    continue;
                }
                if (c == b'e' || c == b'E') && i + 4 <= n && b[i + 3] == b'(' && b[i..i + 3].eq_ignore_ascii_case(b"env") {
                    ctx.push(Ctx::EnvName(i + 4));
                    i += 4;
                    continue;
                }
                if (c == b'a' || c == b'A') && i + 5 <= n && b[i + 4] == b'(' && b[i..i + 4].eq_ignore_ascii_case(b"attr") {
                    ctx.push(Ctx::Attr(i + 5));
                    i += 5;
                    continue;
                }
                if s[i..].chars().next().is_some_and(is_css_ident_start) {
                    let mut j = i;
                    let mut has_esc = false;
                    while j < n {
                        if b[j] == b'\\' {
                            if j + 1 < n && matches!(b[j + 1], b'\n' | b'\r' | b'\x0C') { break; }
                            has_esc = true;
                            j = skip_css_escape(s, j);
                        }
                        else if let Some(ch) = s[j..].chars().next() && is_css_ident_char(ch) { j += ch.len_utf8(); }
                        else { break; }
                    }
                    if has_esc && j < n && b[j] == b'(' && let Some((ident, iend)) = css_parse_ident_at(s, i) && iend == j {
                        if ident.eq_ignore_ascii_case("url") {
                            match css_scan_unquoted_url(s, j) {
                                Err(()) => return false,
                                Ok(Some(u_end)) => { i = u_end; continue; }
                                Ok(None) => {}
                            }
                        } else if ident.eq_ignore_ascii_case("var") {
                            ctx.push(Ctx::VarName(j + 1)); i = j + 1; continue;
                        } else if ident.eq_ignore_ascii_case("env") {
                            ctx.push(Ctx::EnvName(j + 1)); i = j + 1; continue;
                        } else if ident.eq_ignore_ascii_case("attr") {
                            ctx.push(Ctx::Attr(j + 1)); i = j + 1; continue;
                        }
                    }
                    i = j.max(i + 1);
                    continue;
                }
            }
        }
        match c {
            b'(' => { ctx.push(Ctx::Paren); i += 1; }
            b')' => {
                match ctx.pop() {
                    None | Some(Ctx::Bracket | Ctx::Brace) => return false,
                    Some(Ctx::VarName(st)) => {
                        if css_is_valid_custom_prop_name(&s[st..i]).is_none() { return false; }
                    }
                    Some(Ctx::EnvName(st)) => {
                        let t = trim_svg_ws(&s[st..i]);
                        if t.is_empty() || css_parse_ident_at(t, 0).is_none_or(|(_, e)| e != t.len()) {
                            return false;
                        }
                    }
                    Some(Ctx::Attr(st)) => {
                        if trim_svg_ws(&s[st..i]).is_empty() { return false; }
                    }
                    Some(Ctx::Paren | Ctx::Fb) => {}
                }
                i += 1;
            }
            b'[' => { ctx.push(Ctx::Bracket); i += 1; }
            b']' => { if ctx.pop() != Some(Ctx::Bracket) { return false; } i += 1; }
            b'{' => { ctx.push(Ctx::Brace); i += 1; }
            b'}' => { if ctx.pop() != Some(Ctx::Brace) { return false; } i += 1; }
            b';' | b'!' if top.is_none() || top == Some(Ctx::Fb) => return false,
            _ if c >= 0x80 => i += s[i..].chars().next().map_or(1, char::len_utf8),
            _ => i += 1,
        }
    }
    ctx.is_empty()
}

fn css_is_valid_property_syntax(syntax: &str) -> bool {
    let syn = trim_svg_ws(syntax);
    if syn.is_empty() { return false; }
    if syn == "*" { return true; }
    for alt_raw in syn.split('|') {
        let alt = trim_svg_ws(alt_raw);
        if alt.is_empty() { return false; }
        let base = if let Some(b) = alt.strip_suffix('+').or_else(|| alt.strip_suffix('#')) {
            if b.is_empty() || b.ends_with('+') || b.ends_with('#') || b.chars().last().is_some_and(is_svg_ws_char) {
                return false;
            }
            if b == "<transform-list>" { return false; }
            b
        } else {
            alt
        };
        if base.starts_with('<') && base.ends_with('>') {
            if !matches!(
                base,
                "<length>" | "<number>" | "<percentage>" | "<length-percentage>"
                    | "<color>" | "<image>" | "<url>" | "<integer>" | "<angle>" | "<time>"
                    | "<resolution>" | "<transform-list>" | "<transform-function>" | "<custom-ident>"
            ) {
                return false;
            }
        } else {
            let Some((ident, end)) = css_parse_ident_at(base, 0) else { return false; };
            if end != base.len() { return false; }
            let low = ident.to_ascii_lowercase();
            if matches!(low.as_str(), "initial" | "inherit" | "unset" | "revert" | "revert-layer" | "default") {
                return false;
            }
        }
    }
    true
}

fn css_property_atom_matches(item: &str, comp: &str, initial: bool) -> bool {
    let s = trim_svg_ws(item);
    if s.is_empty() || css_wide_keyword(s).is_some() { return false; }
    let low = s.to_ascii_lowercase();
    match comp {
        "<color>" => is_valid_color_value(s),
        "<length>" => {
            if (initial && css_has_relative_length_unit(s)) || s.contains('%') { return false; }
            if !foreign::is_css_calc(s) {
                let Some((v, unit)) = foreign::split_css_number_and_unit(s) else { return false; };
                if unit.is_empty() && v != 0.0 { return false; }
            }
            is_valid_css_geometry_length(s, false, false)
        }
        "<length-percentage>" => {
            if initial && css_has_relative_length_unit(s) { return false; }
            if !foreign::is_css_calc(s) {
                let Some((v, unit)) = foreign::split_css_number_and_unit(s) else { return false; };
                if unit.is_empty() && v != 0.0 { return false; }
            }
            is_valid_css_geometry_length(s, false, false)
        }
        "<percentage>" => s.strip_suffix('%').is_some_and(|p| parse_svg_number_strict(p).is_some()),
        "<number>" => parse_svg_number_strict(s).is_some(),
        "<integer>" => {
            let t = s.strip_prefix('+').or_else(|| s.strip_prefix('-')).unwrap_or(s);
            !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit())
        }
        "<angle>" => {
            if !foreign::is_css_calc(s) {
                let Some((_, unit)) = foreign::split_css_number_and_unit(s) else { return false; };
                if unit.is_empty() { return false; }
            }
            foreign::parse_css_angle_deg(s).is_some()
        }
        "<string>" => s.len() >= 2 && matches!(s.as_bytes()[0], b'\'' | b'"') && css_string_end(s, 0) == s.len(),
        "<url>" => s.len() >= 4 && s.as_bytes()[..4].eq_ignore_ascii_case(b"url(") && find_css_matching_paren(s, 3) == Some(s.len() - 1),
        "<transform-list>" => low != "none" && foreign::is_valid_css_transform(s),
        "<transform-function>" => {
            if low == "none" || !foreign::is_valid_css_transform(s) { return false; }
            s.find('(').is_some_and(|op| op > 0 && find_css_matching_paren(s, op) == Some(s.len() - 1))
        }
        "<custom-ident>" => css_parse_ident_at(s, 0).is_some_and(|(_, end)| end == s.len()) && low != "default",
        _ => s == comp,
    }
}

fn css_property_value_matches_syntax(val: &str, syntax: &str, initial: bool) -> bool {
    let syn = trim_svg_ws(syntax);
    if syn.is_empty() { return false; }
    if syn == "*" { return true; }
    let s = trim_svg_ws(val);
    if s.is_empty() { return false; }
    for alt_raw in syn.split('|') {
        let alt = trim_svg_ws(alt_raw);
        if alt.is_empty() { continue; }
        if let Some(base) = alt.strip_suffix('+') {
            let parts: Vec<&str> = s.split(is_svg_ws_char).filter(|p| !p.is_empty()).collect();
            if !parts.is_empty() && parts.iter().all(|p| css_property_atom_matches(p, base, initial)) {
                return true;
            }
        } else if let Some(base) = alt.strip_suffix('#') {
            let parts = split_css_selector_list(s);
            if !parts.is_empty() && parts.iter().all(|p| css_property_atom_matches(p, base, initial)) {
                return true;
            }
        } else if css_property_atom_matches(s, alt, initial) {
            return true;
        }
    }
    false
}

fn css_absolutize_registered_length(
    val: &str,
    syntax: &str,
    my_font: f64,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
) -> Option<String> {
    if !syntax.contains("<length") { return None; }
    let s = trim_svg_ws(val);
    if s.is_empty() || !css_has_relative_length_unit(s) || s.contains('%') { return None; }
    if css_property_atom_matches(s, "<length>", false) {
        let px = foreign::length_vp(s, f64::NAN, my_font, root_font, root_vw, root_vh, false)?;
        return Some(format!("{px}px"));
    }
    None
}

fn parse_property_rule_body(prelude: &str, body: &str) -> Option<(String, CssPropertyDef)> {
    let prop_name = css_is_valid_custom_prop_name(prelude)?;
    let mut syntax: Option<String> = None;
    let mut inherits: Option<bool> = None;
    let mut initial_value: Option<String> = None;
    for item in split_css_declarations(body) {
        let Some(colon) = item.find(':') else { continue };
        let dname = css_unescape_prop_name(&item[..colon]);
        let (dval, imp) = strip_top_level_important(trim_svg_ws(&item[colon + 1..]));
        if imp { continue; }
        match dname.as_str() {
            "syntax" => {
                if !dval.is_empty() && matches!(dval.as_bytes()[0], b'\'' | b'"')
                    && let Some((sv, end)) = css_parse_string_at(dval, 0)
                    && end == dval.len()
                    && css_is_valid_property_syntax(trim_svg_ws(&sv))
                {
                    syntax = Some(trim_svg_ws(&sv).to_string());
                }
            }
            "inherits" => {
                if dval.eq_ignore_ascii_case("true") { inherits = Some(true); }
                else if dval.eq_ignore_ascii_case("false") { inherits = Some(false); }
            }
            "initial-value" => {
                // A value that breaks the grammar is no declaration, so an earlier one stands;
                // a good one that holds a `var()` stands and undoes the rule.
                if css_custom_prop_value_valid(dval) && (!css_has_var(dval) || css_validate_var_syntax(dval)) {
                    initial_value = Some(dval.to_string());
                }
            }
            _ => {}
        }
    }
    let (Some(syn), Some(inh)) = (syntax, inherits) else { return None; };
    if let Some(ref iv) = initial_value && (css_has_var(iv) || css_wide_keyword(iv).is_some()) {
        return None;
    }
    if syn != "*" {
        let Some(ref iv) = initial_value else { return None; };
        if !css_property_value_matches_syntax(iv, &syn, true) { return None; }
    }
    Some((prop_name, CssPropertyDef { syntax: syn, inherits: inh, initial_value }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CssTri {
    True,
    False,
    Unknown,
}

fn tri_not(v: CssTri) -> CssTri {
    match v {
        CssTri::True => CssTri::False,
        CssTri::False => CssTri::True,
        CssTri::Unknown => CssTri::Unknown,
    }
}

fn tri_and(a: CssTri, b: CssTri) -> CssTri {
    if a == CssTri::False || b == CssTri::False {
        CssTri::False
    } else if a == CssTri::True && b == CssTri::True {
        CssTri::True
    } else {
        CssTri::Unknown
    }
}

fn tri_or(a: CssTri, b: CssTri) -> CssTri {
    if a == CssTri::True || b == CssTri::True {
        CssTri::True
    } else if a == CssTri::False && b == CssTri::False {
        CssTri::False
    } else {
        CssTri::Unknown
    }
}

fn split_css_top_level(s: &str, sep: u8) -> Vec<&str> {
    let b = s.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            c if c == sep && paren == 0 && bracket == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    out.push(&s[start..]);
    out
}

fn css_media_parse_length(raw: &str, root_vw: f64, root_vh: f64) -> Option<f64> {
    let s = trim_css_tok_sep(raw);
    if s.is_empty() { return None; }
    if let Some(bare) = parse_svg_number_strict(s) {
        return if bare == 0.0 { Some(0.0) } else { None };
    }
    if s.contains('%') { return None; }
    foreign::length_vp(s, f64::NAN, 16.0, 16.0, root_vw, root_vh, false)
}

fn css_media_parse_ratio(raw: &str) -> Option<f64> {
    let s = trim_css_tok_sep(raw);
    if s.is_empty() { return None; }
    let parts = split_css_top_level(s, b'/');
    if parts.len() == 1 {
        let v = parse_svg_number_strict(trim_css_tok_sep(parts[0]))?;
        return (v >= 0.0).then_some(v);
    }
    if parts.len() == 2 {
        let a = parse_svg_number_strict(trim_css_tok_sep(parts[0]))?;
        let b = parse_svg_number_strict(trim_css_tok_sep(parts[1]))?;
        if a < 0.0 || b < 0.0 { return None; }
        if b == 0.0 {
            return (a > 0.0).then_some(f64::INFINITY);
        }
        return Some(a / b);
    }
    None
}

fn css_media_parse_resolution_dpi(raw: &str) -> Option<f64> {
    let s = trim_css_tok_sep(raw).to_ascii_lowercase();
    for (unit, scale) in [("dppx", 96.0), ("dpcm", 2.54), ("dpi", 1.0), ("x", 96.0)] {
        if let Some(num_s) = s.strip_suffix(unit) {
            let num = parse_svg_number_strict(num_s)?;
            return (num >= 0.0).then_some(num * scale);
        }
    }
    None
}

fn css_media_parse_int(raw: &str) -> Option<f64> {
    let mut s = trim_css_tok_sep(raw);
    if s.is_empty() { return None; }
    let mut sign = 1.0;
    if let Some(rest) = s.strip_prefix('+') {
        s = rest;
    } else if let Some(rest) = s.strip_prefix('-') {
        sign = -1.0;
        s = rest;
    }
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) { return None; }
    s.parse::<u64>().ok().map(|v| sign * (v as f64))
}

fn css_media_parse_bool_int(raw: &str) -> Option<f64> {
    let v = css_media_parse_int(raw)?;
    if v == 0.0 { Some(0.0) } else if v == 1.0 { Some(1.0) } else { None }
}

fn css_media_parse_nonneg_num(raw: &str) -> Option<f64> {
    let v = parse_svg_number_strict(trim_css_tok_sep(raw))?;
    (v >= 0.0).then_some(v)
}

fn css_media_compare(lhs: f64, op: &str, rhs: f64) -> bool {
    if lhs.is_infinite() || rhs.is_infinite() {
        return match op {
            "=" => lhs == rhs,
            "<" => lhs < rhs,
            "<=" => lhs <= rhs,
            ">" => lhs > rhs,
            ">=" => lhs >= rhs,
            _ => false,
        };
    }
    let eps = 1e-9;
    match op {
        "=" => (lhs - rhs).abs() <= eps,
        "<" => lhs < rhs - eps,
        "<=" => lhs <= rhs + eps,
        ">" => lhs > rhs + eps,
        ">=" => lhs >= rhs - eps,
        _ => false,
    }
}

fn css_media_feature_value(fname: &str, root_vw: f64, root_vh: f64) -> Option<(f64, u8)> {
    match fname {
        "width" | "device-width" => Some((root_vw, 0)),
        "height" | "device-height" => Some((root_vh, 0)),
        "aspect-ratio" | "device-aspect-ratio" => Some((if root_vh > 0.0 { root_vw / root_vh } else { f64::INFINITY }, 1)),
        "resolution" => Some((96.0, 2)),
        "color" => Some((8.0, 3)),
        "monochrome" | "color-index" => Some((0.0, 3)),
        "horizontal-viewport-segments" | "vertical-viewport-segments" => Some((1.0, 3)),
        _ => None,
    }
}

fn css_media_parse_feat_rhs(kind: u8, raw: &str, root_vw: f64, root_vh: f64) -> Option<f64> {
    match kind {
        0 => css_media_parse_length(raw, root_vw, root_vh),
        1 => css_media_parse_ratio(raw),
        2 => css_media_parse_resolution_dpi(raw),
        3 => css_media_parse_int(raw),
        _ => None,
    }
}

fn css_media_eval_feature(inner: &str, root_vw: f64, root_vh: f64) -> CssTri {
    let s = trim_css_tok_sep(inner);
    if s.is_empty() { return CssTri::False; }
    let b = s.as_bytes();
    let n = b.len();
    // 1. Plain `name : value`
    let mut colon = None;
    let mut i = 0usize;
    let mut paren = 0usize;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b':' if paren == 0 => { colon = Some(i); break; }
            _ => i += 1,
        }
    }
    if let Some(cidx) = colon {
        let raw_name = trim_css_tok_sep(&s[..cidx]);
        let raw_val = trim_css_tok_sep(&s[cidx + 1..]);
        let Some((ident, end)) = css_parse_ident_at(raw_name, 0) else { return CssTri::False; };
        if end != raw_name.len() || raw_val.is_empty() { return CssTri::False; }
        let fname = ident.to_ascii_lowercase();
        if matches!(fname.as_str(), "-webkit-device-pixel-ratio" | "-webkit-min-device-pixel-ratio" | "-webkit-max-device-pixel-ratio") {
            let op = match fname.as_str() {
                "-webkit-min-device-pixel-ratio" => ">=",
                "-webkit-max-device-pixel-ratio" => "<=",
                _ => "=",
            };
            let Some(rhs) = css_media_parse_nonneg_num(raw_val) else { return CssTri::False; };
            return if css_media_compare(1.0, op, rhs) { CssTri::True } else { CssTri::False };
        }
        let (op, base) = if let Some(rest) = fname.strip_prefix("min-") {
            (">=", rest)
        } else if let Some(rest) = fname.strip_prefix("max-") {
            ("<=", rest)
        } else {
            ("=", fname.as_str())
        };
        if let Some((actual, kind)) = css_media_feature_value(base, root_vw, root_vh) {
            let Some(rhs) = css_media_parse_feat_rhs(kind, raw_val, root_vw, root_vh) else {
                return CssTri::False;
            };
            return if css_media_compare(actual, op, rhs) { CssTri::True } else { CssTri::False };
        }
        if op != "=" { return CssTri::Unknown; }
        if fname == "grid" {
            return if css_media_parse_bool_int(raw_val) == Some(0.0) { CssTri::True } else { CssTri::False };
        }
        if fname == "-webkit-transform-3d" {
            return if css_media_parse_bool_int(raw_val) == Some(1.0) { CssTri::True } else { CssTri::False };
        }
        let vlow = raw_val.to_ascii_lowercase();
        return match fname.as_str() {
            "orientation" => match vlow.as_str() {
                "portrait" => if root_vh >= root_vw { CssTri::True } else { CssTri::False },
                "landscape" => if root_vw > root_vh { CssTri::True } else { CssTri::False },
                _ => CssTri::False,
            },
            "prefers-color-scheme" => if vlow == "light" { CssTri::True } else { CssTri::False },
            "prefers-reduced-motion" | "prefers-contrast" | "prefers-reduced-transparency" => {
                if vlow == "no-preference" { CssTri::True } else { CssTri::False }
            }
            "forced-colors" => if vlow == "none" { CssTri::True } else { CssTri::False },
            "color-gamut" => if vlow == "srgb" { CssTri::True } else { CssTri::False },
            "dynamic-range" => if vlow == "standard" { CssTri::True } else { CssTri::False },
            "scripting" => if vlow == "enabled" { CssTri::True } else { CssTri::False },
            "update" => if vlow == "fast" { CssTri::True } else { CssTri::False },
            "overflow-block" | "overflow-inline" => if vlow == "scroll" { CssTri::True } else { CssTri::False },
            "display-mode" => if vlow == "browser" { CssTri::True } else { CssTri::False },
            "device-posture" => if vlow == "continuous" { CssTri::True } else { CssTri::False },
            _ => CssTri::Unknown,
        };
    }

    // 2. Range `a op b` or `a op1 b op2 c`
    let mut ops: Vec<(usize, usize, &str)> = Vec::new();
    i = 0;
    paren = 0;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'<' | b'>' | b'=' if paren == 0 => {
                if matches!(b[i], b'<' | b'>') && i + 1 < n && b[i + 1] == b'=' {
                    ops.push((i, i + 2, &s[i..i + 2]));
                    i += 2;
                } else {
                    ops.push((i, i + 1, &s[i..i + 1]));
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    if !ops.is_empty() {
        if ops.len() == 1 {
            let (o0, o1, op) = ops[0];
            let lhs_s = trim_css_tok_sep(&s[..o0]);
            let rhs_s = trim_css_tok_sep(&s[o1..]);
            if lhs_s.is_empty() || rhs_s.is_empty() { return CssTri::False; }
            if let Some((ident, end)) = css_parse_ident_at(lhs_s, 0) && end == lhs_s.len() {
                let Some((actual, kind)) = css_media_feature_value(&ident.to_ascii_lowercase(), root_vw, root_vh) else {
                    return CssTri::Unknown;
                };
                let Some(rhs) = css_media_parse_feat_rhs(kind, rhs_s, root_vw, root_vh) else {
                    return CssTri::False;
                };
                return if css_media_compare(actual, op, rhs) { CssTri::True } else { CssTri::False };
            }
            if let Some((ident, end)) = css_parse_ident_at(rhs_s, 0) && end == rhs_s.len() {
                let Some((actual, kind)) = css_media_feature_value(&ident.to_ascii_lowercase(), root_vw, root_vh) else {
                    return CssTri::Unknown;
                };
                let Some(lhs) = css_media_parse_feat_rhs(kind, lhs_s, root_vw, root_vh) else {
                    return CssTri::False;
                };
                return if css_media_compare(lhs, op, actual) { CssTri::True } else { CssTri::False };
            }
            return CssTri::False;
        }
        if ops.len() == 2 {
            let (a0, a1, op1) = ops[0];
            let (b0, b1, op2) = ops[1];
            let dir_ok = (matches!(op1, "<" | "<=") && matches!(op2, "<" | "<="))
                || (matches!(op1, ">" | ">=") && matches!(op2, ">" | ">="));
            if !dir_ok { return CssTri::False; }
            let v1_s = trim_css_tok_sep(&s[..a0]);
            let mid_s = trim_css_tok_sep(&s[a1..b0]);
            let v2_s = trim_css_tok_sep(&s[b1..]);
            let Some((ident, end)) = css_parse_ident_at(mid_s, 0) else { return CssTri::False; };
            if end != mid_s.len() { return CssTri::False; }
            let Some((actual, kind)) = css_media_feature_value(&ident.to_ascii_lowercase(), root_vw, root_vh) else {
                return CssTri::Unknown;
            };
            let Some(v1) = css_media_parse_feat_rhs(kind, v1_s, root_vw, root_vh) else { return CssTri::False; };
            let Some(v2) = css_media_parse_feat_rhs(kind, v2_s, root_vw, root_vh) else { return CssTri::False; };
            return if css_media_compare(v1, op1, actual) && css_media_compare(actual, op2, v2) {
                CssTri::True
            } else {
                CssTri::False
            };
        }
        return CssTri::False;
    }

    // 3. Boolean feature
    let Some((ident, end)) = css_parse_ident_at(s, 0) else { return CssTri::False; };
    if end != s.len() { return CssTri::False; }
    match ident.to_ascii_lowercase().as_str() {
        "width" | "device-width" => if root_vw > 0.0 { CssTri::True } else { CssTri::False },
        "height" | "device-height" => if root_vh > 0.0 { CssTri::True } else { CssTri::False },
        "aspect-ratio" | "device-aspect-ratio" => if root_vw > 0.0 && root_vh > 0.0 { CssTri::True } else { CssTri::False },
        "orientation" | "resolution" | "prefers-color-scheme"
            | "color" | "-webkit-device-pixel-ratio" | "-webkit-transform-3d"
            | "color-gamut" | "dynamic-range" | "scripting" | "update"
            | "overflow-block" | "overflow-inline" | "display-mode"
            | "horizontal-viewport-segments" | "vertical-viewport-segments" | "device-posture" => CssTri::True,
        "monochrome" | "prefers-reduced-motion" | "color-index" | "grid"
            | "prefers-contrast" | "prefers-reduced-transparency" | "forced-colors" => CssTri::False,
        _ => CssTri::Unknown,
    }
}

fn css_has_top_level_logic_kw(s: &str) -> bool {
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    let mut paren = 0usize;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            c if paren == 0 && !is_css_tok_sep(c) => {
                if let Some((kw, nxt)) = css_parse_ident_at(s, i) {
                    if kw.eq_ignore_ascii_case("and") || kw.eq_ignore_ascii_case("or") {
                        let before_ok = i == 0 || is_css_tok_sep(b[i - 1]) || b[i - 1] == b')';
                        let after_ok = nxt < n && is_css_tok_sep(b[nxt]);
                        if before_ok && after_ok { return true; }
                    }
                    i = nxt;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    false
}

fn css_media_eval_in_parens(s: &str, open: usize, root_vw: f64, root_vh: f64, depth: usize) -> Option<(CssTri, usize)> {
    let b = s.as_bytes();
    let n = b.len();
    if open >= n { return None; }
    if b[open] == b'(' {
        let close = find_css_matching_paren(s, open)?;
        let inner = trim_css_tok_sep(&s[open + 1..close]);
        if inner.is_empty() { return Some((CssTri::False, close + 1)); }
        let mut is_cond = inner.starts_with('(') || css_has_top_level_logic_kw(inner);
        if !is_cond && let Some((kw, nxt)) = css_parse_ident_at(inner, 0) && nxt < inner.len() {
            if kw.eq_ignore_ascii_case("not") && is_css_tok_sep(inner.as_bytes()[nxt]) {
                is_cond = true;
            } else if inner.as_bytes()[nxt] == b'(' {
                is_cond = true;
            }
        }
        let val = if is_cond {
            css_media_eval_condition(inner, root_vw, root_vh, true, depth + 1)
        } else {
            css_media_eval_feature(inner, root_vw, root_vh)
        };
        return Some((val, close + 1));
    }
    if let Some((_, nxt)) = css_parse_ident_at(s, open) && nxt < n && b[nxt] == b'(' {
        let close = find_css_matching_paren(s, nxt)?;
        return Some((CssTri::Unknown, close + 1));
    }
    None
}

fn css_substitute_vars<F>(
    raw: &str,
    lookup: &F,
    depth: usize,
    budget: &mut usize,
) -> Option<String>
where
    F: Fn(&str) -> Option<std::rc::Rc<str>>,
{
    if depth > 64 { return None; }
    let mut out = String::new();
    let mut after_var = false;
    let append_piece = |out: &mut String, budget: &mut usize, piece: &str, separate: bool| -> bool {
        if piece.is_empty() { return true; }
        if separate
            && let (Some(lc), Some(fc)) = (out.chars().next_back(), piece.chars().next())
            && css_token_glue_char(lc)
            && css_token_glue_char(fc)
        {
            if *budget == 0 { return false; }
            *budget -= 1;
            out.push(' ');
        }
        if piece.len() > *budget { return false; }
        *budget -= piece.len();
        out.push_str(piece);
        true
    };
    let mut pos = 0usize;
    let n = raw.len();
    while pos < n {
        let Some((v_idx, lparen, kind)) = css_find_subst_open(raw, pos, n) else {
            if !append_piece(&mut out, budget, &raw[pos..], after_var) { return None; }
            break;
        };
        if v_idx > pos && !append_piece(&mut out, budget, &raw[pos..v_idx], after_var) {
            return None;
        }
        let close_p = find_css_matching_paren(raw, lparen)?;
        let inner = &raw[lparen + 1..close_p];
        match kind {
            SubstFnKind::Attr => return None,
            SubstFnKind::Env => {
                let (_, fallback) = css_split_var_args(inner);
                let fb = fallback?;
                let sub = css_substitute_vars(fb, lookup, depth + 1, budget)?;
                if !append_piece(&mut out, budget, &sub, true) { return None; }
            }
            SubstFnKind::Var => {
                let (raw_name, fallback) = css_split_var_args(inner);
                let cname = css_is_valid_custom_prop_name(raw_name)?;
                if let Some(val) = lookup(&cname) {
                    if !append_piece(&mut out, budget, &val, true) { return None; }
                } else {
                    let fb = fallback?;
                    let sub = css_substitute_vars(fb, lookup, depth + 1, budget)?;
                    if !append_piece(&mut out, budget, &sub, true) { return None; }
                }
            }
        }
        after_var = true;
        pos = close_p + 1;
    }
    Some(out)
}

fn css_media_eval_condition(s: &str, root_vw: f64, root_vh: f64, allow_or: bool, depth: usize) -> CssTri {
    if depth > 32 { return CssTri::False; }
    let t = trim_css_tok_sep(s);
    if t.is_empty() { return CssTri::False; }
    let b = t.as_bytes();
    let n = b.len();
    if let Some((kw, nxt)) = css_parse_ident_at(t, 0)
        && kw.eq_ignore_ascii_case("not")
        && nxt < n
        && is_css_tok_sep(b[nxt])
    {
        let mut j = nxt;
        while j < n && is_css_tok_sep(b[j]) { j += 1; }
        let Some((val, end)) = css_media_eval_in_parens(t, j, root_vw, root_vh, depth) else {
            return CssTri::False;
        };
        if !trim_css_tok_sep(&t[end..]).is_empty() { return CssTri::False; }
        return tri_not(val);
    }
    let Some((mut acc, mut pos)) = css_media_eval_in_parens(t, 0, root_vw, root_vh, depth) else {
        return CssTri::False;
    };
    let mut op_kind: Option<bool> = None; // Some(true)=and, Some(false)=or
    loop {
        while pos < n && is_css_tok_sep(b[pos]) { pos += 1; }
        if pos >= n { return acc; }
        let Some((kw, nxt)) = css_parse_ident_at(t, pos) else { return CssTri::False; };
        let is_and = if kw.eq_ignore_ascii_case("and") {
            true
        } else if kw.eq_ignore_ascii_case("or") {
            if !allow_or { return CssTri::False; }
            false
        } else {
            return CssTri::False;
        };
        if let Some(prev) = op_kind && prev != is_and { return CssTri::False; }
        op_kind = Some(is_and);
        pos = nxt;
        if pos >= n || !is_css_tok_sep(b[pos]) { return CssTri::False; }
        while pos < n && is_css_tok_sep(b[pos]) { pos += 1; }
        let Some((v2, end)) = css_media_eval_in_parens(t, pos, root_vw, root_vh, depth) else {
            return CssTri::False;
        };
        pos = end;
        acc = if is_and { tri_and(acc, v2) } else { tri_or(acc, v2) };
    }
}

fn css_media_eval_single_query(q: &str, root_vw: f64, root_vh: f64) -> CssTri {
    let t = trim_css_tok_sep(q);
    if t.is_empty() { return CssTri::False; }
    let b = t.as_bytes();
    let n = b.len();
    if b[0] == b'(' {
        return css_media_eval_condition(t, root_vw, root_vh, true, 0);
    }
    let Some((w1, mut pos)) = css_parse_ident_at(t, 0) else { return CssTri::False; };
    if pos < n && b[pos] == b'(' {
        return css_media_eval_condition(t, root_vw, root_vh, true, 0);
    }
    let w1_low = w1.to_ascii_lowercase();
    let mut is_not = false;
    let mtype = if w1_low == "not" {
        let mut j = pos;
        while j < n && is_css_tok_sep(b[j]) { j += 1; }
        if j == pos || j >= n { return CssTri::False; }
        if b[j] == b'(' {
            return css_media_eval_condition(t, root_vw, root_vh, true, 0);
        }
        let Some((w2, nxt)) = css_parse_ident_at(t, j) else { return CssTri::False; };
        if nxt < n && b[nxt] == b'(' {
            return css_media_eval_condition(t, root_vw, root_vh, true, 0);
        }
        is_not = true;
        pos = nxt;
        w2.to_ascii_lowercase()
    } else if w1_low == "only" {
        let mut j = pos;
        while j < n && is_css_tok_sep(b[j]) { j += 1; }
        if j == pos || j >= n { return CssTri::False; }
        let Some((w2, nxt)) = css_parse_ident_at(t, j) else { return CssTri::False; };
        pos = nxt;
        w2.to_ascii_lowercase()
    } else {
        w1_low
    };
    if matches!(mtype.as_str(), "only" | "not" | "and" | "or" | "layer") {
        return CssTri::False;
    }
    let mut res = if matches!(mtype.as_str(), "all" | "screen") { CssTri::True } else { CssTri::False };
    let sep_start = pos;
    while pos < n && is_css_tok_sep(b[pos]) { pos += 1; }
    if pos < n {
        if pos == sep_start { return CssTri::False; }
        let Some((kw, nxt)) = css_parse_ident_at(t, pos) else { return CssTri::False; };
        if !kw.eq_ignore_ascii_case("and") { return CssTri::False; }
        let mut j = nxt;
        if j >= n || !is_css_tok_sep(b[j]) { return CssTri::False; }
        while j < n && is_css_tok_sep(b[j]) { j += 1; }
        if j >= n { return CssTri::False; }
        let cond = css_media_eval_condition(&t[j..], root_vw, root_vh, false, 0);
        res = tri_and(res, cond);
    }
    if is_not { tri_not(res) } else { res }
}

fn eval_css_media_query_list(text: &str, root_vw: f64, root_vh: f64) -> bool {
    let stripped = css_close_open_eof(&strip_css_comments(text));
    let s = trim_css_tok_sep(&stripped);
    if s.is_empty() { return true; }
    split_css_top_level(s, b',').into_iter().any(|arm| css_media_eval_single_query(arm, root_vw, root_vh) == CssTri::True)
}

fn is_css_supports_unit_required_length_prop(prop: &str) -> bool {
    matches!(prop, "width" | "height" | "font-size" | "letter-spacing" | "word-spacing")
}

fn is_css_supports_extra_property(prop: &str) -> bool {
    matches!(
        prop,
        "margin" | "margin-top" | "margin-right" | "margin-bottom" | "margin-left"
            | "padding" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left"
            | "border" | "border-width" | "border-style" | "border-color" | "border-radius"
            | "background" | "background-color" | "background-image" | "background-position" | "background-size"
            | "position" | "top" | "right" | "bottom" | "left" | "inset" | "z-index"
            | "gap" | "row-gap" | "column-gap" | "grid" | "grid-template-columns" | "grid-template-rows"
            | "flex" | "flex-direction" | "flex-wrap" | "align-items" | "justify-content"
            | "overflow" | "overflow-x" | "overflow-y" | "box-sizing" | "box-shadow" | "outline"
            | "animation" | "animation-name" | "animation-duration" | "transition"
            | "font" | "line-height" | "text-align" | "white-space" | "cursor" | "pointer-events" | "user-select"
            | "vector-effect" | "shape-rendering" | "text-rendering" | "image-rendering"
            | "color-interpolation" | "color-interpolation-filters"
            | "mask" | "clip-path" | "filter" | "backdrop-filter" | "isolation" | "will-change" | "contain"
            | "aspect-ratio" | "container" | "container-type" | "container-name" | "content"
            | "appearance" | "accent-color" | "color-scheme"
            | "-webkit-transform" | "-webkit-filter" | "-webkit-clip-path" | "-webkit-mask" | "-webkit-appearance"
    )
}

fn is_css_supports_font_tech(tech: &str) -> bool {
    matches!(
        tech,
        "features-opentype" | "features-aat" | "features-graphite"
            | "color-colrv0" | "color-colrv1" | "color-svg" | "color-sbix" | "color-cbdt"
            | "variations" | "palettes" | "incremental"
    )
}

fn is_css_supports_font_format(fmt: &str) -> bool {
    matches!(fmt, "collection" | "opentype" | "truetype" | "woff" | "woff2")
}

fn is_css_supports_at_rule(name: &str) -> bool {
    matches!(
        name,
        "media" | "supports" | "layer" | "scope" | "namespace" | "keyframes" | "-webkit-keyframes"
            | "font-face" | "page" | "container" | "property" | "counter-style" | "starting-style"
            | "font-palette-values" | "font-feature-values" | "view-transition" | "position-try"
            | "import" | "charset"
    )
}

fn css_value_has_valid_var(val: &str) -> bool {
    if !css_custom_prop_value_valid(val) { return false; }
    let b = val.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    let mut found = false;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(val, i),
            b'\'' | b'"' => i = css_string_end(val, i),
            _ if i + 4 <= n && b[i..i + 4].eq_ignore_ascii_case(b"var(")
                && (i == 0 || val[..i].chars().next_back().is_none_or(|ch| !is_css_ident_char(ch) && ch != '\\')) =>
            {
                let Some(close_p) = find_css_matching_paren(val, i + 3) else { return false; };
                let inner = &val[i + 4..close_p];
                let ib = inner.as_bytes();
                let m = ib.len();
                let mut j = 0usize;
                while j < m && is_css_tok_sep(ib[j]) { j += 1; }
                let Some((ident, nxt)) = css_parse_ident_at(inner, j) else { return false; };
                if !ident.starts_with("--") || ident.len() <= 2 { return false; }
                let mut k = nxt;
                while k < m && is_css_tok_sep(ib[k]) { k += 1; }
                if k < m && ib[k] != b',' { return false; }
                found = true;
                i = close_p + 1;
            }
            _ => i += 1,
        }
    }
    found
}

fn eval_css_supports_decl(inner: &str) -> bool {
    let b = inner.as_bytes();
    let n = b.len();
    let mut colon = None;
    let mut i = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    while i < n {
        match b[i] {
            b'\\' => i = skip_css_escape(inner, i),
            b'\'' | b'"' => i = css_string_end(inner, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            b':' if paren == 0 && bracket == 0 => { colon = Some(i); break; }
            _ => i += 1,
        }
    }
    let Some(cidx) = colon else { return false; };
    let raw_prop = trim_css_tok_sep(&inner[..cidx]);
    if raw_prop.is_empty() { return false; }
    let Some((prop_ident, end)) = css_parse_ident_at(raw_prop, 0) else { return false; };
    if end != raw_prop.len() { return false; }
    let (val, _) = strip_top_level_important(trim_css_tok_sep(&inner[cidx + 1..]));
    if prop_ident.starts_with("--") {
        return prop_ident.len() > 2 && css_custom_prop_value_valid(val);
    }
    if val.is_empty() { return false; }
    let prop = prop_ident.to_ascii_lowercase();
    let vlow = val.to_ascii_lowercase();
    let is_wide = matches!(vlow.as_str(), "inherit" | "initial" | "unset" | "revert" | "revert-layer");
    if prop == "all" { return is_wide || css_value_has_valid_var(val); }
    let is_geom = GEOMETRY_PROPERTIES.contains(&prop.as_str());
    let is_pres = PRESENTATION_PROPERTIES.contains(&prop.as_str());
    let is_extra = is_css_supports_extra_property(&prop);
    if !is_geom && !is_pres && !is_extra { return false; }
    if is_wide || css_value_has_valid_var(val) { return true; }
    if is_css_supports_unit_required_length_prop(&prop)
        && parse_svg_number_strict(val).is_some_and(|bare| bare != 0.0)
    {
        return false;
    }
    if is_geom {
        let empty = HashMap::new();
        return resolve_css_geometry_value(&prop, val, &empty).is_some();
    }
    if is_extra {
        if prop == "-webkit-transform" {
            return foreign::is_valid_css_transform(val);
        }
        return css_custom_prop_value_valid(val);
    }
    match prop.as_str() {
        "transform" => foreign::is_valid_css_transform(val),
        "transform-origin" => foreign::is_valid_css_transform_origin(val),
        "transform-box" => foreign::is_valid_css_transform_box(val),
        "translate" => foreign::is_valid_css_translate(val),
        "rotate" => foreign::is_valid_css_rotate(val),
        "scale" => foreign::is_valid_css_scale(val),
        _ => normalize_css_presentation_value(&prop, val, true, true).is_some(),
    }
}

fn css_supports_eval_in_parens(s: &str, pos: usize, namespaces: &HashMap<String, String>, depth: usize) -> Option<(bool, usize)> {
    let b = s.as_bytes();
    let n = b.len();
    if pos >= n { return None; }
    if b[pos] == b'(' {
        let close = find_css_matching_paren(s, pos)?;
        let inner = trim_css_tok_sep(&s[pos + 1..close]);
        if inner.is_empty() { return Some((false, close + 1)); }
        let mut is_cond = inner.starts_with('(') || css_has_top_level_logic_kw(inner);
        if !is_cond && let Some((kw, nxt)) = css_parse_ident_at(inner, 0) && nxt < inner.len() {
            if kw.eq_ignore_ascii_case("not") && is_css_tok_sep(inner.as_bytes()[nxt]) {
                is_cond = true;
            } else if inner.as_bytes()[nxt] == b'(' {
                is_cond = true;
            }
        }
        let val = if is_cond {
            eval_css_supports_condition(inner, namespaces, depth + 1)
        } else {
            eval_css_supports_decl(inner)
        };
        return Some((val, close + 1));
    }
    if let Some((kw, nxt)) = css_parse_ident_at(s, pos) && nxt < n && b[nxt] == b'(' {
        let close = find_css_matching_paren(s, nxt)?;
        let raw_arg = &s[nxt + 1..close];
        let arg = trim_css_tok_sep(raw_arg);
        let fn_low = kw.to_ascii_lowercase();
        let ok = match fn_low.as_str() {
            "selector" => parse_selector_ext(raw_arg, namespaces, false, 0, false, false, false, None, None, false).is_some(),
            "font-tech" => is_css_supports_font_tech(&arg.to_ascii_lowercase()),
            "font-format" => {
                if !arg.is_empty() && matches!(arg.as_bytes()[0], b'\'' | b'"') {
                    css_parse_string_at(arg, 0)
                        .is_some_and(|(fmt, end)| trim_css_tok_sep(&arg[end..]).is_empty() && is_css_supports_font_format(&fmt.to_ascii_lowercase()))
                } else {
                    is_css_supports_font_format(&arg.to_ascii_lowercase())
                }
            }
            "at-rule" => {
                arg.starts_with('@')
                    && css_parse_ident_at(arg, 1)
                        .is_some_and(|(nm, end)| end == arg.len() && is_css_supports_at_rule(&nm.to_ascii_lowercase()))
            }
            _ => false,
        };
        return Some((ok, close + 1));
    }
    None
}

fn eval_css_supports_condition(text: &str, namespaces: &HashMap<String, String>, depth: usize) -> bool {
    if depth > 32 { return false; }
    let t = trim_css_tok_sep(text);
    if t.is_empty() { return false; }
    let b = t.as_bytes();
    let n = b.len();
    if let Some((kw, nxt)) = css_parse_ident_at(t, 0)
        && kw.eq_ignore_ascii_case("not")
        && nxt < n
        && is_css_tok_sep(b[nxt])
    {
        let mut j = nxt;
        while j < n && is_css_tok_sep(b[j]) { j += 1; }
        let Some((val, end)) = css_supports_eval_in_parens(t, j, namespaces, depth) else { return false; };
        if !trim_css_tok_sep(&t[end..]).is_empty() { return false; }
        return !val;
    }
    let Some((mut acc, mut pos)) = css_supports_eval_in_parens(t, 0, namespaces, depth) else { return false; };
    let mut op_kind: Option<bool> = None;
    loop {
        while pos < n && is_css_tok_sep(b[pos]) { pos += 1; }
        if pos >= n { return acc; }
        let Some((kw, nxt)) = css_parse_ident_at(t, pos) else { return false; };
        let is_and = if kw.eq_ignore_ascii_case("and") {
            true
        } else if kw.eq_ignore_ascii_case("or") {
            false
        } else {
            return false;
        };
        if let Some(prev) = op_kind && prev != is_and { return false; }
        op_kind = Some(is_and);
        pos = nxt;
        if pos >= n || !is_css_tok_sep(b[pos]) { return false; }
        while pos < n && is_css_tok_sep(b[pos]) { pos += 1; }
        let Some((v2, end)) = css_supports_eval_in_parens(t, pos, namespaces, depth) else { return false; };
        pos = end;
        acc = if is_and { acc && v2 } else { acc || v2 };
    }
}

struct CssLayerTree {
    children: Vec<Vec<usize>>,
    named: Vec<HashMap<String, usize>>,
}

impl CssLayerTree {
    fn new() -> Self {
        Self { children: vec![Vec::new()], named: vec![HashMap::new()] }
    }

    fn ensure_path(&mut self, parent_id: usize, parts: &[String]) -> usize {
        let mut cur = parent_id;
        for p in parts {
            if let Some(&nxt) = self.named[cur].get(p) {
                cur = nxt;
            } else {
                let nxt = self.children.len();
                self.children.push(Vec::new());
                self.named.push(HashMap::new());
                self.children[cur].push(nxt);
                self.named[cur].insert(p.clone(), nxt);
                cur = nxt;
            }
        }
        cur
    }

    fn new_anon(&mut self, parent_id: usize) -> usize {
        let nid = self.children.len();
        self.children.push(Vec::new());
        self.named.push(HashMap::new());
        self.children[parent_id].push(nid);
        nid
    }

    fn compute_ranks(&self) -> Vec<usize> {
        let mut ranks = vec![0usize; self.children.len()];
        let mut next_rank = 0usize;
        let mut stack: Vec<(usize, bool)> = vec![(0, false)];
        while let Some((node, expanded)) = stack.pop() {
            if expanded {
                ranks[node] = next_rank;
                next_rank += 1;
            } else {
                stack.push((node, true));
                for &ch in self.children[node].iter().rev() {
                    stack.push((ch, false));
                }
            }
        }
        ranks
    }
}

fn parse_css_layer_name(raw: &str) -> Option<Vec<String>> {
    let s = trim_css_tok_sep(raw);
    if s.is_empty() { return None; }
    let b = s.as_bytes();
    let n = b.len();
    let mut parts = Vec::new();
    let mut i = 0usize;
    loop {
        let (ident, nxt) = css_parse_ident_at(s, i)?;
        parts.push(ident);
        i = nxt;
        if i >= n { return Some(parts); }
        if b[i] != b'.' { return None; }
        i += 1;
    }
}

fn make_css_where_scope_step(comb: CssComb) -> CssStep {
    CssStep {
        comb,
        ns: CssNsFilter::Any,
        tag: None,
        ids: Vec::new(),
        classes: Vec::new(),
        attrs: Vec::new(),
        pseudos: vec![CssPseudo::WhereScope],
    }
}

fn make_css_is_parent_step(parent_steps: std::rc::Rc<Vec<Vec<CssStep>>>, comb: CssComb) -> CssStep {
    CssStep {
        comb,
        ns: CssNsFilter::Any,
        tag: None,
        ids: Vec::new(),
        classes: Vec::new(),
        attrs: Vec::new(),
        pseudos: vec![CssPseudo::Is(parent_steps)],
    }
}

fn parse_css_scope_prelude(
    prelude: &str,
    namespaces: &HashMap<String, String>,
    parent_arms: Option<&[(Vec<CssStep>, usize)]>,
    in_scope_ctx: bool,
    style_parent_nid: Option<usize>,
) -> Option<CssScope> {
    let s = trim_css_tok_sep(prelude);
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0usize;

    let mut implicit_nid = None;
    let mut start_arms = None;
    if i < n && b[i] == b'(' {
        let close_p = find_css_matching_paren(s, i)?;
        let start_raw = &s[i + 1..close_p];
        let parsed_start = parse_css_selector_list_in_ctx(start_raw, namespaces, parent_arms, in_scope_ctx)?;
        start_arms = Some(parsed_start.into_iter().map(|(st, _)| st).collect());
        i = close_p + 1;
        while i < n && is_css_tok_sep(b[i]) { i += 1; }
    } else {
        implicit_nid = Some(style_parent_nid.unwrap_or(0));
    }

    let mut end_arms = None;
    if i < n {
        let (kw, nxt) = css_parse_ident_at(s, i)?;
        if !kw.eq_ignore_ascii_case("to") { return None; }
        i = nxt;
        if i >= n || !is_css_tok_sep(b[i]) { return None; }
        while i < n && is_css_tok_sep(b[i]) { i += 1; }
        if i >= n || b[i] != b'(' { return None; }
        let close_p = find_css_matching_paren(s, i)?;
        let end_raw = &s[i + 1..close_p];
        i = close_p + 1;
        if !trim_css_tok_sep(&s[i..]).is_empty() { return None; }
        let mut e_arms = Vec::new();
        for arm in split_css_selector_list(end_raw) {
            let mut fl = [false; 3];
            let (mut st, _, lc) = parse_selector_ext(arm, namespaces, true, 0, false, false, false, None, Some(&mut fl), true)?;
            if fl[2] {
                st[0].comb = lc;
                st.insert(0, make_css_where_scope_step(CssComb::Descendant));
            } else if !fl[0] && !fl[1] {
                st[0].comb = CssComb::Descendant;
                st.insert(0, make_css_where_scope_step(CssComb::Descendant));
            }
            e_arms.push(st);
        }
        if e_arms.is_empty() { return None; }
        end_arms = Some(e_arms);
    }
    Some(CssScope { implicit_nid, start_arms, end_arms })
}

fn css_scope_root_matches_start(
    scope: &CssScope,
    dom: &[CssNode],
    root_nid: usize,
    outer_scope_root: Option<usize>,
    cache: &mut CssMatchCache,
) -> bool {
    if let Some(ref start_arms) = scope.start_arms {
        start_arms.iter().any(|arm| css_selects_dom(arm, dom, root_nid, None, cache, outer_scope_root))
    } else {
        !dom[root_nid].is_shadow && scope.implicit_nid == Some(root_nid)
    }
}

fn css_scope_not_limited(
    scope: &CssScope,
    dom: &[CssNode],
    target_nid: usize,
    root_nid: usize,
    cache: &mut CssMatchCache,
) -> bool {
    let Some(ref end_arms) = scope.end_arms else { return true; };
    let mut cur = Some(target_nid);
    while let Some(c) = cur {
        for e_arm in end_arms {
            if css_selects_dom(e_arm, dom, c, None, cache, Some(root_nid)) {
                return false;
            }
        }
        if c == root_nid { break; }
        cur = dom[c].parent;
    }
    true
}

fn css_in_scope_chain_at(
    sc_ptr: usize,
    scope_chain: &[CssScope],
    has_end_prefix: &[bool],
    idx: usize,
    dom: &[CssNode],
    target: usize,
    r: usize,
    cache: &mut CssMatchCache,
) -> bool {
    let t_key = if has_end_prefix[idx] { Some(target) } else { None };
    let ck = (sc_ptr, idx, r, t_key);
    if let Some(&v) = cache.scope_in.get(&ck) {
        return v;
    }
    let sc = &scope_chain[idx];
    let mut ok = false;
    if css_scope_not_limited(sc, dom, target, r, cache) {
        if idx == 0 {
            ok = css_scope_root_matches_start(sc, dom, r, None, cache);
        } else {
            let mut outer_r = Some(r);
            while let Some(or_nid) = outer_r {
                if css_scope_root_matches_start(sc, dom, r, Some(or_nid), cache)
                    && css_in_scope_chain_at(sc_ptr, scope_chain, has_end_prefix, idx - 1, dom, target, or_nid, cache)
                {
                    ok = true;
                    break;
                }
                outer_r = dom[or_nid].parent;
            }
        }
    }
    cache.scope_in.insert(ck, ok);
    ok
}

fn css_match_scoped_rule(
    steps: &[CssStep],
    scope_chain: &std::rc::Rc<Vec<CssScope>>,
    dom: &[CssNode],
    nid: usize,
    cache: &mut CssMatchCache,
) -> Option<usize> {
    let sc_ptr = std::rc::Rc::as_ptr(scope_chain) as usize;
    let mut has_end_prefix = Vec::with_capacity(scope_chain.len());
    let mut any_end = false;
    for sc in scope_chain.iter() {
        if sc.end_arms.is_some() { any_end = true; }
        has_end_prefix.push(any_end);
    }
    let last_idx = scope_chain.len() - 1;
    let mut r = Some(nid);
    let mut dist = 0usize;
    while let Some(rn) = r {
        if css_in_scope_chain_at(sc_ptr, scope_chain, &has_end_prefix, last_idx, dom, nid, rn, cache)
            && css_selects_dom(steps, dom, nid, None, cache, Some(rn))
        {
            return Some(dist);
        }
        r = dom[rn].parent;
        dist += 1;
    }
    None
}

fn parse_css_selector_list_in_ctx(
    selectors: &str,
    namespaces: &HashMap<String, String>,
    parent_arms: Option<&[(Vec<CssStep>, usize)]>,
    in_scope_ctx: bool,
) -> Option<Vec<(Vec<CssStep>, usize)>> {
    let p_steps_rc: Option<std::rc::Rc<Vec<Vec<CssStep>>>> = parent_arms
        .map(|a| std::rc::Rc::new(a.iter().map(|(st, _)| st.clone()).collect()));
    let p_weight = parent_arms
        .and_then(|a| a.iter().map(|(_, w)| *w).max())
        .unwrap_or(0);
    let parent_opt = p_steps_rc.as_ref().map(|rc| (rc, p_weight));
    let allow_lead = parent_arms.is_some() || in_scope_ctx;
    let mut parsed_arms = Vec::new();
    for sel in split_css_selector_list(selectors) {
        let mut fl = [false; 3];
        let (mut steps, mut weight, lc) = parse_selector_ext(
            sel, namespaces, allow_lead, 0, false, false, false, parent_opt, Some(&mut fl), true,
        )?;
        if let Some(ref p_rc) = p_steps_rc {
            if fl[2] {
                steps[0].comb = lc;
                steps.insert(0, make_css_is_parent_step(std::rc::Rc::clone(p_rc), CssComb::Descendant));
                weight += p_weight;
            } else if !fl[0] {
                steps[0].comb = CssComb::Descendant;
                steps.insert(0, make_css_is_parent_step(std::rc::Rc::clone(p_rc), CssComb::Descendant));
                weight += p_weight;
            }
        } else if in_scope_ctx {
            if fl[2] {
                steps[0].comb = lc;
                steps.insert(0, make_css_where_scope_step(CssComb::Descendant));
            } else if !fl[0] && !fl[1] {
                steps[0].comb = CssComb::Descendant;
                steps.insert(0, make_css_where_scope_step(CssComb::Descendant));
            }
        }
        parsed_arms.push((steps, weight));
    }
    (!parsed_arms.is_empty()).then_some(parsed_arms)
}

fn scan_css_at_rule(s: &str, start: usize) -> (String, usize, &str, Option<(usize, usize)>, bool) {
    let b = s.as_bytes();
    let n = b.len();
    let Some((at_id, mut i)) = css_parse_ident_at(s, start + 1) else {
        return (String::new(), n, "", None, false);
    };
    let at_name = at_id.to_ascii_lowercase();
    let prelude_start = i;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    while i < n {
        if let Some(u_end) = css_unquoted_url_end(s, i) {
            i = u_end;
            continue;
        }
        match b[i] {
            b'\\' => i = skip_css_escape(s, i),
            b'\'' | b'"' => i = css_string_end(s, i),
            b'(' => { paren += 1; i += 1; }
            b')' => { paren = paren.saturating_sub(1); i += 1; }
            b'[' => { bracket += 1; i += 1; }
            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
            b';' if paren == 0 && bracket == 0 => {
                return (at_name, i + 1, &s[prelude_start..i], None, false);
            }
            b'{' if paren == 0 && bracket == 0 => {
                let (close_idx, nxt) = find_css_block_end(s, i);
                return (at_name, nxt, &s[prelude_start..i], Some((i, close_idx)), true);
            }
            _ => i += 1,
        }
    }
    (at_name, n, &s[prelude_start..], None, false)
}

const CSS_IMPORT_MAX_DEPTH: usize = 16;
const CSS_IMPORT_MAX_COUNT: usize = 64;
const CSS_IMPORT_MAX_BYTES: usize = 262_144;

struct CssImportState {
    depth: usize,
    count: usize,
    bytes: usize,
    has_external: bool,
}

enum CssImportLayer {
    None,
    Anon,
    Named(Vec<String>),
}

fn css_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'A'..=b'F' => Some(b - b'A' + 10),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

fn css_forgiving_base64_decode(data: &[u8]) -> Option<Vec<u8>> {
    let mut cleaned: Vec<u8> = data
        .iter()
        .copied()
        .filter(|&b| !matches!(b, b'\t' | b'\n' | 0x0C | b'\r' | b' '))
        .collect();
    if cleaned.len() % 4 == 0 {
        if cleaned.last() == Some(&b'=') {
            cleaned.pop();
            if cleaned.last() == Some(&b'=') {
                cleaned.pop();
            }
        }
    }
    let n = cleaned.len();
    if n % 4 == 1 {
        return None;
    }
    let mut sextets = Vec::with_capacity(n);
    for b in cleaned {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        sextets.push(v);
    }
    let mut out = Vec::with_capacity((n * 3) / 4);
    let mut i = 0;
    while i + 4 <= n {
        let v = ((sextets[i] as u32) << 18)
            | ((sextets[i + 1] as u32) << 12)
            | ((sextets[i + 2] as u32) << 6)
            | (sextets[i + 3] as u32);
        out.push(((v >> 16) & 0xFF) as u8);
        out.push(((v >> 8) & 0xFF) as u8);
        out.push((v & 0xFF) as u8);
        i += 4;
    }
    match n - i {
        2 => {
            out.push((sextets[i] << 2) | (sextets[i + 1] >> 4));
        }
        3 => {
            out.push((sextets[i] << 2) | (sextets[i + 1] >> 4));
            out.push(((sextets[i + 1] & 0x0F) << 4) | (sextets[i + 2] >> 2));
        }
        _ => {}
    }
    Some(out)
}

fn decode_css_data_url(url: &str) -> Option<String> {
    let mut u = trim_svg_ws(url);
    if u.len() < 5 || !u.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
        return None;
    }
    if let Some(hash_idx) = u.find('#') {
        u = &u[..hash_idx];
    }
    let rest = &u[5..];
    let comma = rest.find(',')?;
    let meta = &rest[..comma];
    let payload = &rest[comma + 1..];
    let parts: Vec<&str> = meta.split(';').collect();
    if !trim_svg_ws(parts[0]).eq_ignore_ascii_case("text/css") {
        return None;
    }
    let is_base64 = parts.len() > 1
        && trim_svg_ws(parts[parts.len() - 1]).eq_ignore_ascii_case("base64");
    let pb = payload.as_bytes();
    let mut raw = Vec::with_capacity(pb.len());
    let mut i = 0;
    while i < pb.len() {
        if pb[i] == b'%' && i + 2 < pb.len() {
            if let (Some(hi), Some(lo)) = (css_hex_nibble(pb[i + 1]), css_hex_nibble(pb[i + 2])) {
                raw.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        raw.push(pb[i]);
        i += 1;
    }
    if is_base64 {
        raw = css_forgiving_base64_decode(&raw)?;
    }
    // A byte order mark says how the sheet is encoded and is no part of it.
    let sheet = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw);
    Some(String::from_utf8_lossy(sheet).into_owned())
}

fn parse_css_import_url(prelude: &str, mut pos: usize) -> Option<(String, usize)> {
    let b = prelude.as_bytes();
    let n = b.len();
    while pos < n && is_css_tok_sep(b[pos]) {
        pos += 1;
    }
    if pos >= n {
        return None;
    }
    if matches!(b[pos], b'\'' | b'"') {
        return css_parse_string_at(prelude, pos);
    }
    let (ident, id_end) = css_parse_ident_at(prelude, pos)?;
    if !ident.eq_ignore_ascii_case("url") || id_end >= n || b[id_end] != b'(' {
        return None;
    }
    let mut j = id_end + 1;
    while j < n && is_css_tok_sep(b[j]) {
        j += 1;
    }
    if j < n && matches!(b[j], b'\'' | b'"') {
        let (url_str, mut k) = css_parse_string_at(prelude, j)?;
        while k < n && is_css_tok_sep(b[k]) {
            k += 1;
        }
        if k >= n || b[k] != b')' {
            return None;
        }
        return Some((url_str, k + 1));
    }
    let mut k = j;
    while k < n {
        match b[k] {
            b'\\' => {
                if k + 1 < n && matches!(b[k + 1], b'\n' | b'\r' | 0x0C) {
                    return None;
                }
                k = skip_css_escape(prelude, k);
            }
            b'\'' | b'"' | b'(' => return None,
            b')' => break,
            c if is_css_tok_sep(c) => break,
            _ => k += 1,
        }
    }
    let raw_url = &prelude[j..k];
    while k < n && is_css_tok_sep(b[k]) {
        k += 1;
    }
    if k >= n || b[k] != b')' {
        return None;
    }
    let dec = css_decode_escapes_in_text(raw_url)?;
    Some((dec, k + 1))
}

fn parse_css_import_prelude(
    prelude: &str,
    namespaces: &HashMap<String, String>,
    root_vw: f64,
    root_vh: f64,
) -> Option<(String, CssImportLayer, bool)> {
    let (url_str, mut pos) = parse_css_import_url(prelude, 0)?;
    let b = prelude.as_bytes();
    let n = b.len();
    while pos < n && is_css_tok_sep(b[pos]) {
        pos += 1;
    }
    let mut layer_spec = CssImportLayer::None;
    if pos < n {
        if let Some((ident, id_end)) = css_parse_ident_at(prelude, pos) {
            if ident.eq_ignore_ascii_case("layer") {
                if id_end < n && b[id_end] == b'(' {
                    let close_p = find_css_matching_paren(prelude, id_end)?;
                    let inner = trim_css_tok_sep(&prelude[id_end + 1..close_p]);
                    if inner.is_empty() || inner.contains(',') {
                        return None;
                    }
                    let pn = parse_css_layer_name(inner)?;
                    layer_spec = CssImportLayer::Named(pn);
                    pos = close_p + 1;
                } else {
                    layer_spec = CssImportLayer::Anon;
                    pos = id_end;
                }
                while pos < n && is_css_tok_sep(b[pos]) {
                    pos += 1;
                }
            }
        }
    }
    let mut supports_ok = true;
    if pos < n {
        if let Some((ident, id_end)) = css_parse_ident_at(prelude, pos) {
            if ident.eq_ignore_ascii_case("supports") && id_end < n && b[id_end] == b'(' {
                let (ok, nxt) = css_supports_eval_in_parens(prelude, id_end, namespaces, 0)?;
                supports_ok = ok;
                pos = nxt;
                while pos < n && is_css_tok_sep(b[pos]) {
                    pos += 1;
                }
            }
        }
    }
    let media_str = trim_css_tok_sep(&prelude[pos..]);
    let media_ok = if media_str.is_empty() {
        true
    } else {
        eval_css_media_query_list(media_str, root_vw, root_vh)
    };
    Some((url_str, layer_spec, supports_ok && media_ok))
}

#[allow(clippy::too_many_arguments)]
fn parse_css_block(
    s: &str,
    rules: &mut Vec<CssRule>,
    order: &mut usize,
    layers: &mut CssLayerTree,
    namespaces: &mut HashMap<String, String>,
    prop_defs_raw: &mut Vec<(String, CssPropertyDef, usize, usize)>,
    root_vw: f64,
    root_vh: f64,
    style_parent_nid: Option<usize>,
    is_top_level: bool,
    parent_arms: Option<&[(Vec<CssStep>, usize)]>,
    in_scope_ctx: bool,
    allow_decls: bool,
    layer_id: usize,
    scope_chain: &std::rc::Rc<Vec<CssScope>>,
    depth: usize,
    import_state: &mut CssImportState,
) {
    if depth > 32 { return; }
    let b = s.as_bytes();
    let n = b.len();
    let is_ws = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\x0C' | b'\r');
    let mut pos = 0usize;
    let mut saw_valid_rule = false;
    let mut saw_namespace = false;
    let mut pending_decls: Vec<CssDecl> = Vec::new();
    let in_decl_block = allow_decls;

    let flush_pending = |pending: &mut Vec<CssDecl>, rules: &mut Vec<CssRule>, order: &mut usize| {
        if pending.is_empty() { return; }
        let decls = std::rc::Rc::new(std::mem::take(pending));
        if let Some(p_arms) = parent_arms {
            for (steps, weight) in p_arms {
                rules.push(CssRule {
                    steps: steps.clone(),
                    weight: *weight,
                    decls: decls.clone(),
                    order: *order,
                    layer_id,
                    scope_chain: std::rc::Rc::clone(scope_chain),
                });
            }
        } else if in_scope_ctx {
            rules.push(CssRule {
                steps: vec![make_css_where_scope_step(CssComb::Descendant)],
                weight: 0,
                decls,
                order: *order,
                layer_id,
                scope_chain: std::rc::Rc::clone(scope_chain),
            });
        }
        *order += 1;
    };

    while pos < n {
        loop {
            while pos < n && is_css_tok_sep(b[pos]) { pos += 1; }
            if is_top_level && s[pos..].starts_with("<!--") {
                pos += 4;
            } else if is_top_level && s[pos..].starts_with("-->") {
                pos += 3;
            } else if in_decl_block && pos < n && b[pos] == b';' {
                pos += 1;
            } else {
                break;
            }
        }
        if pos >= n { break; }
        if b[pos] == b'@' && let Some((at_id, _)) = css_parse_ident_at(s, pos + 1) {
            let at_name_peek = at_id.to_ascii_lowercase();
            if is_top_level
                && at_name_peek == "namespace"
                && pos + 10 <= n
                && b[pos..pos + 10].eq_ignore_ascii_case(b"@namespace")
                && (pos + 10 == n || is_css_tok_sep(b[pos + 10]) || matches!(b[pos + 10], b'\'' | b'"'))
            {
                let (entry, tail) = parse_namespace_at_rule(&s[pos..]);
                if let Some((pfx, uri)) = entry && !saw_valid_rule {
                    namespaces.insert(pfx, uri);
                    saw_namespace = true;
                }
                pos = n - tail.len();
                continue;
            }
            let (at_name, next_pos, prelude, span_opt, had_block) = scan_css_at_rule(s, pos);
            if !had_block {
                if at_name == "layer" {
                    let raw_names = split_css_top_level(prelude, b',');
                    let parsed: Option<Vec<Vec<String>>> = raw_names.into_iter().map(parse_css_layer_name).collect();
                    if let Some(names) = parsed && !names.is_empty() {
                        for pn in names {
                            layers.ensure_path(layer_id, &pn);
                        }
                    }
                } else if at_name == "import" && is_top_level && !saw_valid_rule && !saw_namespace {
                    if let Some((url_str, layer_spec, active)) =
                        parse_css_import_prelude(prelude, namespaces, root_vw, root_vh)
                    {
                        if active {
                            let imp_layer = match layer_spec {
                                CssImportLayer::None => layer_id,
                                CssImportLayer::Anon => layers.new_anon(layer_id),
                                CssImportLayer::Named(pn) => layers.ensure_path(layer_id, &pn),
                            };
                            let u_trim = trim_svg_ws(&url_str);
                            if u_trim.len() >= 5 && u_trim.as_bytes()[..5].eq_ignore_ascii_case(b"data:") {
                                if let Some(decoded) = decode_css_data_url(u_trim) {
                                    let d_bytes = decoded.len();
                                    if import_state.depth < CSS_IMPORT_MAX_DEPTH
                                        && import_state.count < CSS_IMPORT_MAX_COUNT
                                        && import_state.bytes + d_bytes <= CSS_IMPORT_MAX_BYTES
                                    {
                                        import_state.depth += 1;
                                        import_state.count += 1;
                                        import_state.bytes += d_bytes;
                                        let inner_stripped = css_close_open_eof(&strip_css_comments(&decoded));
                                        let mut inner_ns: HashMap<String, String> = HashMap::new();
                                        let empty_scopes = std::rc::Rc::new(Vec::new());
                                        parse_css_block(
                                            &inner_stripped, rules, order, layers, &mut inner_ns,
                                            prop_defs_raw, root_vw, root_vh, style_parent_nid,
                                            true, None, false, false, imp_layer, &empty_scopes,
                                            depth + 1, import_state,
                                        );
                                        import_state.depth -= 1;
                                    }
                                }
                            } else if !u_trim.is_empty() {
                                import_state.has_external = true;
                            }
                        }
                    }
                }
                pos = next_pos;
                continue;
            }
            flush_pending(&mut pending_decls, rules, order);
            if is_top_level && is_block_at_rule_forbidding_late_ns(&at_name) {
                saw_valid_rule = true;
            }
            let (open_idx, close_idx) = span_opt.unwrap();
            let inner_body = &s[open_idx + 1..close_idx];
            match at_name.as_str() {
                "property" => {
                    if parent_arms.is_none()
                        && let Some((pname, pdef)) = parse_property_rule_body(prelude, inner_body)
                    {
                        prop_defs_raw.push((pname, pdef, layer_id, *order));
                        *order += 1;
                    }
                }
                "media" => {
                    if eval_css_media_query_list(prelude, root_vw, root_vh) {
                        parse_css_block(
                            inner_body, rules, order, layers, namespaces, prop_defs_raw, root_vw, root_vh, style_parent_nid,
                            false, parent_arms, in_scope_ctx, parent_arms.is_some(), layer_id, scope_chain, depth + 1, import_state,
                        );
                    }
                }
                "supports" => {
                    if eval_css_supports_condition(prelude, namespaces, 0) {
                        parse_css_block(
                            inner_body, rules, order, layers, namespaces, prop_defs_raw, root_vw, root_vh, style_parent_nid,
                            false, parent_arms, in_scope_ctx, parent_arms.is_some(), layer_id, scope_chain, depth + 1, import_state,
                        );
                    }
                }
                "layer" => {
                    let tp = trim_css_tok_sep(prelude);
                    let sub_layer = if tp.is_empty() {
                        Some(layers.new_anon(layer_id))
                    } else if !tp.contains(',') {
                        parse_css_layer_name(tp).map(|pn| layers.ensure_path(layer_id, &pn))
                    } else {
                        None
                    };
                    if let Some(sl) = sub_layer {
                        parse_css_block(
                            inner_body, rules, order, layers, namespaces, prop_defs_raw, root_vw, root_vh, style_parent_nid,
                            false, parent_arms, in_scope_ctx, parent_arms.is_some(), sl, scope_chain, depth + 1, import_state,
                        );
                    }
                }
                "scope" => {
                    let sc_parent_arms = if !scope_chain.is_empty() { None } else { parent_arms };
                    let sc_in_scope = !scope_chain.is_empty() || in_scope_ctx;
                    if let Some(sc) = parse_css_scope_prelude(prelude, namespaces, sc_parent_arms, sc_in_scope, style_parent_nid) {
                        let mut next_vec = (**scope_chain).clone();
                        next_vec.push(sc);
                        let next_chain = std::rc::Rc::new(next_vec);
                        parse_css_block(
                            inner_body, rules, order, layers, namespaces, prop_defs_raw, root_vw, root_vh, style_parent_nid,
                            false, None, true, true, layer_id, &next_chain, depth + 1, import_state,
                        );
                    }
                }
                _ => {}
            }
            pos = next_pos;
            continue;
        }

        if in_decl_block {
            if (s[pos..].starts_with("--") || b[pos] == b'\\')
                && let Some((ident, mut j)) = css_parse_ident_at(s, pos)
                && ident.starts_with("--")
                && ident.len() > 2
            {
                while j < n && is_css_tok_sep(b[j]) { j += 1; }
                if j < n && b[j] == b':' {
                    let mut i = j + 1;
                    let mut paren = 0usize;
                    let mut bracket = 0usize;
                    let mut brace = 0usize;
                    let mut decl_end = n;
                    while i < n {
                        if let Some(u_end) = css_unquoted_url_end(s, i) {
                            i = u_end;
                            continue;
                        }
                        match b[i] {
                            b'\\' => i = skip_css_escape(s, i),
                            b'\'' | b'"' => i = css_string_end(s, i),
                            b'(' => { paren += 1; i += 1; }
                            b')' => { paren = paren.saturating_sub(1); i += 1; }
                            b'[' => { bracket += 1; i += 1; }
                            b']' => { bracket = bracket.saturating_sub(1); i += 1; }
                            b'{' => { brace += 1; i += 1; }
                            b'}' => { brace = brace.saturating_sub(1); i += 1; }
                            b';' if paren == 0 && bracket == 0 && brace == 0 => { decl_end = i; i += 1; break; }
                            _ => i += 1,
                        }
                    }
                    pending_decls.extend(parse_css_declarations(&s[pos..decl_end]));
                    pos = i;
                    continue;
                }
            }
            let mut i = pos;
            let mut paren = 0usize;
            let mut bracket = 0usize;
            let mut hit_open = None;
            let mut hit_semi = None;
            while i < n {
                if let Some(u_end) = css_unquoted_url_end(s, i) {
                    i = u_end;
                    continue;
                }
                match b[i] {
                    b'\\' => i = skip_css_escape(s, i),
                    b'\'' | b'"' => i = css_string_end(s, i),
                    b'(' => { paren += 1; i += 1; }
                    b')' => { paren = paren.saturating_sub(1); i += 1; }
                    b'[' => { bracket += 1; i += 1; }
                    b']' => { bracket = bracket.saturating_sub(1); i += 1; }
                    b';' if paren == 0 && bracket == 0 => { hit_semi = Some(i); break; }
                    b'{' if paren == 0 && bracket == 0 => { hit_open = Some(i); break; }
                    _ => i += 1,
                }
            }
            if let Some(open_idx) = hit_open {
                flush_pending(&mut pending_decls, rules, order);
                let (close_idx, next_pos) = find_css_block_end(s, open_idx);
                let selectors = &s[pos..open_idx];
                let body = &s[open_idx + 1..close_idx];
                if let Some(nested_arms) = parse_css_selector_list_in_ctx(selectors, namespaces, parent_arms, in_scope_ctx) {
                    parse_css_block(
                        body, rules, order, layers, namespaces, prop_defs_raw, root_vw, root_vh, style_parent_nid,
                        false, Some(&nested_arms), false, true, layer_id, scope_chain, depth + 1, import_state,
                    );
                }
                pos = next_pos;
                continue;
            }
            let decl_end = hit_semi.unwrap_or(n);
            pending_decls.extend(parse_css_declarations(&s[pos..decl_end]));
            pos = hit_semi.map_or(n, |si| si + 1);
            continue;
        }

        let mut i = pos;
        let mut open = None;
        let mut paren = 0usize;
        let mut bracket = 0usize;
        while i < n {
            if let Some(u_end) = css_unquoted_url_end(s, i) {
                i = u_end;
                continue;
            }
            match b[i] {
                b'\\' => i = skip_css_escape(s, i),
                b'\'' | b'"' => i = css_string_end(s, i),
                b'(' => { paren += 1; i += 1; }
                b')' => { paren = paren.saturating_sub(1); i += 1; }
                b'[' => { bracket += 1; i += 1; }
                b']' => { bracket = bracket.saturating_sub(1); i += 1; }
                b'{' if paren == 0 && bracket == 0 => { open = Some(i); break; }
                _ => i += 1,
            }
        }
        let Some(open_idx) = open else { break };
        let (close_idx, next_pos) = find_css_block_end(s, open_idx);
        let selectors = &s[pos..open_idx];
        let body = &s[open_idx + 1..close_idx];
        if let Some(parsed_arms) = parse_css_selector_list_in_ctx(selectors, namespaces, None, in_scope_ctx) {
            saw_valid_rule = true;
            parse_css_block(
                body, rules, order, layers, namespaces, prop_defs_raw, root_vw, root_vh, style_parent_nid,
                false, Some(&parsed_arms), false, true, layer_id, scope_chain, depth + 1, import_state,
            );
        } else {
            *order += 1;
        }
        pos = next_pos;
    }

    flush_pending(&mut pending_decls, rules, order);
}

#[allow(clippy::too_many_arguments)]
fn parse_stylesheet_into(
    text: &str,
    rules: &mut Vec<CssRule>,
    order: &mut usize,
    layers: &mut CssLayerTree,
    prop_defs_raw: &mut Vec<(String, CssPropertyDef, usize, usize)>,
    root_vw: f64,
    root_vh: f64,
    style_parent_nid: Option<usize>,
    import_state: &mut CssImportState,
) {
    let text = css_close_open_eof(&strip_css_comments(text));
    let mut namespaces: HashMap<String, String> = HashMap::new();
    let empty_scopes = std::rc::Rc::new(Vec::new());
    parse_css_block(
        &text, rules, order, layers, &mut namespaces, prop_defs_raw, root_vw, root_vh, style_parent_nid,
        true, None, false, false, 0, &empty_scopes, 0, import_state,
    );
}

fn is_svg_ws_char(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r')
}

fn parse_css_alpha(raw: &str) -> Option<f64> {
    foreign::parse_css_scale_arg(raw)
}

fn is_valid_css_dasharray(raw: &str) -> bool {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return false; }
    if s.eq_ignore_ascii_case("none") { return true; }
    let Some(toks) = split_comma_wsp(s) else { return false };
    !toks.is_empty() && toks.into_iter().all(|t| is_valid_css_geometry_length(t, true, true))
}

fn is_valid_css_font_weight(raw: &str) -> bool {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return false; }
    if matches!(s.to_ascii_lowercase().as_str(), "normal" | "bold" | "bolder" | "lighter") {
        return true;
    }
    parse_svg_number_strict(s).is_some_and(|v| (1.0..=1000.0).contains(&v))
}

fn parse_css_font_angle_deg(raw: &str) -> Option<f64> {
    let s = trim_svg_ws(raw);
    if s.is_empty() || parse_svg_number_strict(s).is_some() {
        return None;
    }
    foreign::parse_css_angle_deg(s)
}

fn is_valid_css_font_style(raw: &str) -> bool {
    let s = trim_svg_ws(raw);
    let low = s.to_ascii_lowercase();
    if matches!(low.as_str(), "normal" | "italic" | "oblique") {
        return true;
    }
    if low.starts_with("oblique") && s.as_bytes().get(7).is_some_and(|b| is_svg_ws_char(*b as char)) {
        return parse_css_font_angle_deg(&s[7..]).is_some_and(|a| (-90.0..=90.0).contains(&a));
    }
    false
}

fn is_valid_css_line_height(raw: &str) -> bool {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return false; }
    if s.eq_ignore_ascii_case("normal") { return true; }
    if foreign::is_css_calc(s) {
        if foreign::eval_css_calc(s, foreign::CalcMode::Number, 0.0, 16.0, 16.0, 300.0, 150.0, false, false, false).is_some() {
            return true;
        }
        return foreign::eval_css_calc(s, foreign::CalcMode::Length, 100.0, 16.0, 16.0, 100.0, 100.0, false, true, false).is_some();
    }
    if let Some(v) = parse_svg_number_strict(s) {
        return v >= 0.0;
    }
    is_valid_css_geometry_length(s, true, false)
}

const CSS_FONT_STRETCH_WORDS: &[&str] = &[
    "ultra-condensed", "extra-condensed", "condensed", "semi-condensed",
    "semi-expanded", "expanded", "extra-expanded", "ultra-expanded",
];
const CSS_FONT_LONGHANDS: [&str; 6] = [
    "font-style", "font-variant", "font-weight", "font-size", "line-height", "font-family",
];
const CSS_FONT_VAR_PREFIX: &str = "\0font:";

fn next_css_font_token(s: &str, mut i: usize) -> (&str, usize) {
    let b = s.as_bytes();
    let n = b.len();
    while i < n && is_svg_ws_char(b[i] as char) {
        i += 1;
    }
    let start = i;
    let mut depth = 0usize;
    while i < n {
        match b[i] {
            b'(' => depth += 1,
            b')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    i += 1;
                    break;
                }
            }
            c if depth == 0 && (is_svg_ws_char(c as char) || matches!(c, b'/' | b'"' | b'\'')) => break,
            _ => {}
        }
        i += 1;
    }
    (&s[start..i], i)
}

fn expand_css_font_shorthand(raw: &str) -> Option<[(&'static str, String); 6]> {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return None; }
    let low_all = s.to_ascii_lowercase();
    if matches!(low_all.as_str(), "inherit" | "initial" | "unset" | "revert") {
        return Some([
            ("font-style", low_all.clone()),
            ("font-variant", low_all.clone()),
            ("font-weight", low_all.clone()),
            ("font-size", low_all.clone()),
            ("line-height", low_all.clone()),
            ("font-family", low_all),
        ]);
    }
    let mut style = "normal".to_string();
    let mut variant = "initial".to_string();
    let mut weight = "normal".to_string();
    let mut seen_style = false;
    let mut seen_variant = false;
    let mut seen_weight = false;
    let mut seen_stretch = false;
    // Before the size: a style, a variant, a weight and a width, or `normal` for one.
    let mut words = 0usize;
    let b = s.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    let size_tok = loop {
        let (tok, next_i) = next_css_font_token(s, i);
        if tok.is_empty() { return None; }
        let low = tok.to_ascii_lowercase();
        if next_i < n && b[next_i] == b'/' {
            i = next_i;
            break tok;
        }
        match low.as_str() {
            "normal" => i = next_i,
            "italic" => {
                if seen_style { return None; }
                seen_style = true;
                style = "italic".to_string();
                i = next_i;
            }
            "oblique" => {
                if seen_style { return None; }
                seen_style = true;
                let (peek, peek_end) = next_css_font_token(s, next_i);
                if !peek.is_empty() && !(peek_end < n && b[peek_end] == b'/') {
                    if let Some(a) = parse_css_font_angle_deg(peek).filter(|a| (-90.0..=90.0).contains(a)) {
                        style = if a == 0.0 {
                            "normal".to_string()
                        } else {
                            format!("oblique {}", peek.to_ascii_lowercase())
                        };
                        i = peek_end;
                    } else {
                        style = "oblique".to_string();
                        i = next_i;
                    }
                } else {
                    style = "oblique".to_string();
                    i = next_i;
                }
            }
            "small-caps" => {
                if seen_variant { return None; }
                seen_variant = true;
                variant = "small-caps".to_string();
                i = next_i;
            }
            "bold" | "bolder" | "lighter" => {
                if seen_weight { return None; }
                seen_weight = true;
                weight = low;
                i = next_i;
            }
            _ if parse_svg_number_strict(tok).is_some_and(|wv| (1.0..=1000.0).contains(&wv)) => {
                if seen_weight { return None; }
                seen_weight = true;
                weight = tok.to_string();
                i = next_i;
            }
            _ if CSS_FONT_STRETCH_WORDS.contains(&low.as_str()) => {
                if seen_stretch { return None; }
                seen_stretch = true;
                i = next_i;
            }
            _ => {
                i = next_i;
                break tok;
            }
        }
        words += 1;
    };
    if words > 4 { return None; }
    let size_low = size_tok.to_ascii_lowercase();
    let size_norm = if matches!(
        size_low.as_str(),
        "xx-small" | "x-small" | "small" | "medium" | "large"
        | "x-large" | "xx-large" | "xxx-large" | "smaller" | "larger"
    ) {
        size_low
    } else {
        if parse_svg_number_strict(size_tok).is_some_and(|v| v != 0.0) {
            return None;
        }
        if !is_valid_css_geometry_length(size_tok, true, false) {
            return None;
        }
        size_tok.to_string()
    };
    while i < n && is_svg_ws_char(b[i] as char) {
        i += 1;
    }
    let mut line_norm = "initial".to_string();
    if i < n && b[i] == b'/' {
        i += 1;
        let (lh_tok, next_i) = next_css_font_token(s, i);
        i = next_i;
        if lh_tok.is_empty() { return None; }
        let lh_low = lh_tok.to_ascii_lowercase();
        if lh_low == "normal" {
            line_norm = "initial".to_string();
        } else if is_valid_css_line_height(lh_tok) {
            line_norm = lh_tok.to_string();
        } else {
            return None;
        }
    }
    let family = trim_svg_ws(&s[i..]);
    if family.is_empty() || !is_valid_css_font_family(family) {
        return None;
    }
    Some([
        ("font-style", style),
        ("font-variant", variant),
        ("font-weight", weight),
        ("font-size", size_norm),
        ("line-height", line_norm),
        ("font-family", family.to_string()),
    ])
}

fn split_css_ws_tokens(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        while i < n && is_svg_ws_char(b[i] as char) {
            i += 1;
        }
        if i >= n { break; }
        let start = i;
        let mut depth = 0usize;
        while i < n {
            match b[i] {
                b'(' => depth += 1,
                b')' if depth > 0 => depth -= 1,
                c if depth == 0 && is_svg_ws_char(c as char) => break,
                _ => {}
            }
            i += 1;
        }
        out.push(&s[start..i]);
    }
    out
}

/// Every length unit CSS has, for a value that is only asked whether CSS takes it.
const CSS_LENGTH_UNITS: &[&str] = &[
    "px", "in", "cm", "mm", "q", "pt", "pc", "%", "em", "rem", "ex", "rex", "ch", "rch", "ic", "ric", "lh", "rlh", "cap", "rcap",
    "vw", "vh", "vi", "vb", "vmin", "vmax", "svw", "svh", "svi", "svb", "svmin", "svmax", "lvw", "lvh", "lvi", "lvb", "lvmin", "lvmax",
    "dvw", "dvh", "dvi", "dvb", "dvmin", "dvmax", "cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax",
];

fn is_valid_css_decoration_thickness(tok: &str, is_css: bool) -> bool {
    let low = tok.to_ascii_lowercase();
    if matches!(low.as_str(), "auto" | "from-font") {
        return true;
    }
    let Some((v, unit)) = foreign::split_css_number_and_unit(tok) else { return false };
    // A bare number is a length in an SVG attribute, and in CSS only zero is.
    CSS_LENGTH_UNITS.contains(&unit.to_ascii_lowercase().as_str()) || (unit.is_empty() && (v == 0.0 || !is_css))
}

/// Parse CSS `text-decoration` shorthand (`<line> || <style> || <color> || <thickness>`),
/// returning canonical lowercase space-joined line words or `"none"`.
fn parse_css_text_decoration(raw: &str, is_css: bool) -> Option<String> {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return None; }
    let toks = split_css_ws_tokens(s);
    if toks.is_empty() { return None; }
    let mut has_none = false;
    let mut lines: Vec<&'static str> = Vec::new();
    let mut has_style = false;
    let mut has_thickness = false;
    let mut has_color = false;
    for tok in toks {
        let low = tok.to_ascii_lowercase();
        match low.as_str() {
            "none" => {
                if has_none || !lines.is_empty() { return None; }
                has_none = true;
            }
            "underline" | "overline" | "line-through" | "blink" => {
                let canon = match low.as_str() {
                    "underline" => "underline",
                    "overline" => "overline",
                    "line-through" => "line-through",
                    _ => "blink",
                };
                if has_none || lines.contains(&canon) { return None; }
                lines.push(canon);
            }
            "solid" | "double" | "dotted" | "dashed" | "wavy" => {
                if has_style { return None; }
                has_style = true;
            }
            _ if is_valid_css_decoration_thickness(tok, is_css) => {
                if has_thickness { return None; }
                has_thickness = true;
            }
            _ if low == "currentcolor" || is_valid_color_value(tok) => {
                if has_color { return None; }
                has_color = true;
            }
            _ => return None,
        }
    }
    Some(if lines.is_empty() { "none".to_string() } else { lines.join(" ") })
}

/// Parse CSS `text-decoration-line` (`none | [ underline || overline || line-through || blink ]`).
fn parse_css_text_decoration_line(raw: &str) -> Option<String> {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return None; }
    let toks = split_css_ws_tokens(s);
    if toks.is_empty() { return None; }
    if toks.len() == 1 && toks[0].eq_ignore_ascii_case("none") {
        return Some("none".to_string());
    }
    let mut lines: Vec<&'static str> = Vec::new();
    for tok in toks {
        let low = tok.to_ascii_lowercase();
        let canon = match low.as_str() {
            "underline" => "underline",
            "overline" => "overline",
            "line-through" => "line-through",
            "blink" => "blink",
            _ => return None,
        };
        if lines.contains(&canon) { return None; }
        lines.push(canon);
    }
    if lines.is_empty() { None } else { Some(lines.join(" ")) }
}

fn is_css_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || !c.is_ascii()
}

fn is_css_ident_char(c: char) -> bool {
    is_css_ident_start(c) || c.is_ascii_digit() || c == '-'
}

fn is_valid_css_ident(tok: &str) -> bool {
    let mut chars = tok.chars();
    let Some(first) = chars.next() else { return false };
    match first {
        '-' => {
            let Some(second) = chars.next() else { return false };
            match second {
                '-' => {}
                '\\' => {
                    let Some(esc) = chars.next() else { return false };
                    if matches!(esc, '\n' | '\r' | '\x0C') { return false; }
                }
                c if is_css_ident_start(c) => {}
                _ => return false,
            }
        }
        '\\' => {
            let Some(esc) = chars.next() else { return false };
            if matches!(esc, '\n' | '\r' | '\x0C') { return false; }
        }
        c if is_css_ident_start(c) => {}
        _ => return false,
    }
    while let Some(c) = chars.next() {
        if c == '\\' {
            let Some(esc) = chars.next() else { return false };
            if matches!(esc, '\n' | '\r' | '\x0C') { return false; }
        } else if !is_css_ident_char(c) {
            return false;
        }
    }
    true
}

/// The names of a family's list, each with the spaces around it. A comma inside a
/// name in quotes parts nothing, and a quote opens a string only where a name begins:
/// the apostrophe of a name saved bare is a letter of it.
fn family_items(families: &str) -> Vec<&str> {
    let b = families.as_bytes();
    let (mut items, mut start, mut i, mut fresh) = (vec![], 0, 0, true);
    while i < b.len() {
        match b[i] {
            b'\'' | b'"' if fresh => {
                i = css_string_end(families, i);
                fresh = false;
                continue;
            }
            b',' => {
                items.push(&families[start..i]);
                start = i + 1;
                fresh = true;
            }
            c if !is_svg_ws_char(c as char) => fresh = false,
            _ => {}
        }
        i += 1;
    }
    items.push(&families[start..]);
    items
}

/// A family as a file says it (row 707): a name that CSS cannot take bare
/// (`Source Sans 3`, `.SF NS`, `inherit`) stands in quotes, for a browser refuses the
/// whole list otherwise and draws its default face. The others stand as they are.
fn family_to_css(families: &str) -> String {
    let said = |item: &str| {
        let name = trim_svg_ws(item);
        if name.is_empty() || is_valid_css_font_family(name) { return item.to_string(); }
        let quote = if name.contains('\'') && !name.contains('"') { '"' } else { '\'' };
        let mut quoted = String::from(quote);
        for c in name.chars() {
            if c == '\\' || c == quote { quoted.push('\\'); }
            quoted.push(c);
        }
        quoted.push(quote);
        item.replacen(name, &quoted, 1)
    };
    family_items(families).into_iter().map(said).collect::<Vec<_>>().join(",")
}

/// The family that [`family_to_css`] said: quotes come off a name that could not stand
/// without them. They stay on any other (`'Arial'` is the file's own choice, `'serif'`
/// a face of that name), and round a comma, which would make it two.
fn family_from_css(families: &str) -> String {
    let bare = |said: &str| -> Option<String> {
        let quote = said.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        let mut inside = said.strip_prefix(quote)?.strip_suffix(quote)?.chars();
        let mut name = String::new();
        while let Some(c) = inside.next() {
            if c == quote { return None; }
            name.push(if c == '\\' { inside.next().filter(|c| matches!(c, '\\' | '\'' | '"'))? } else { c });
        }
        let two = name.contains(',') || name != trim_svg_ws(&name) || name.is_empty() || name.starts_with(['\'', '"']);
        (!two && !is_valid_css_font_family(&name)).then_some(name)
    };
    let read = |item: &str| {
        let said = trim_svg_ws(item);
        bare(said).map_or_else(|| item.to_string(), |name| item.replacen(said, &name, 1))
    };
    family_items(families).into_iter().map(read).collect::<Vec<_>>().join(",")
}

fn is_valid_css_font_family(raw: &str) -> bool {
    let s = trim_svg_ws(raw);
    if s.is_empty() { return false; }
    let b = s.as_bytes();
    let n = b.len();
    let mut items: Vec<&str> = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < n {
        match b[i] {
            b'\'' | b'"' => {
                let end = css_string_end(s, i);
                if end < n && matches!(b[end], b'\n' | b'\r' | b'\x0C') {
                    return false;
                }
                i = end;
            }
            b',' => {
                items.push(&s[start..i]);
                start = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    items.push(&s[start..]);
    for item in items {
        let t = trim_svg_ws(item);
        if t.is_empty() { return false; }
        let tb = t.as_bytes();
        if tb[0] == b'\'' || tb[0] == b'"' {
            let end = css_string_end(t, 0);
            if end < tb.len() && matches!(tb[end], b'\n' | b'\r' | b'\x0C') {
                return false;
            }
            if !trim_svg_ws(&t[end..]).is_empty() {
                return false;
            }
        } else {
            if t.contains('\'') || t.contains('"') {
                return false;
            }
            let toks: Vec<&str> = t.split(is_svg_ws_char).filter(|w| !w.is_empty()).collect();
            if toks.is_empty() { return false; }
            if toks.len() == 1
                && matches!(
                    toks[0].to_ascii_lowercase().as_str(),
                    "initial" | "inherit" | "unset" | "revert" | "revert-layer" | "default"
                )
            {
                return false;
            }
            if toks.len() > 1
                && matches!(
                    toks[0].to_ascii_lowercase().as_str(),
                    "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy"
                        | "system-ui" | "math" | "-webkit-body"
                )
            {
                return false;
            }
            if !toks.into_iter().all(is_valid_css_ident) {
                return false;
            }
        }
    }
    true
}

/// Decodes the escapes of a CSS value inside its words, so that `\72 ed` is
/// `red` and `#\66 00` is `#f00` (CSS Syntax 3 §4.3.7). A string and an
/// unquoted `url()` stay as they are, and so does an escape that would not be a
/// letter of a word: a sign, or a digit where a word can not hold one (first,
/// after a first `-`, or in a number).
fn css_unescape_words(s: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-' || !c.is_ascii();
    let mut out = String::with_capacity(s.len());
    // Where the word that `out` ends with begins.
    let mut run = 0;
    let mut i = 0;
    while let Some(c) = s[i..].chars().next() {
        let mut end = i + c.len_utf8();
        if c == '\'' || c == '"' {
            end = css_string_end(s, i);
        } else if let Some(e) = css_unquoted_url_end(s, i) {
            end = e;
        } else if c == '\\' && let Some((ch, next)) = css_decode_escape(s, i) {
            let said = &out[run..];
            let number = said.trim_start_matches('-').starts_with(|c: char| c.is_ascii_digit());
            let no_digit = !out[..run].ends_with('#') && (said.is_empty() || said == "-" || number);
            if word(ch) && !(ch.is_ascii_digit() && no_digit) {
                out.push(ch);
                i = next;
                continue;
            }
            end = next;
        }
        out.push_str(&s[i..end]);
        if end > i + c.len_utf8() || !word(c) {
            run = out.len();
        }
        i = end;
    }
    out
}

/// Validate and normalize one CSS/SVG presentation property value against Chrome's
/// grammar (Row 702). Lowercases accepted keywords while preserving family names,
/// URLs, and IDs. For the SVG `font-family` attribute (`is_css == false`), any
/// non-blank value is preserved so files saved by our apps with unquoted names
/// like `Source Sans 3` or `.SF NS` reopen with their font intact.
fn normalize_css_presentation_value(prop: &str, raw: &str, allow_css_wide: bool, is_css: bool) -> Option<String> {
    let s_raw = trim_svg_ws(raw);
    if s_raw.is_empty() { return None; }
    let unescaped;
    let s = if prop != "font-family" && s_raw.contains('\\') {
        unescaped = css_unescape_words(s_raw);
        unescaped.as_str()
    } else {
        s_raw
    };
    let low = s.to_ascii_lowercase();
    if allow_css_wide && matches!(low.as_str(), "inherit" | "initial" | "unset" | "revert") {
        return Some(low);
    }
    match prop {
        "fill" | "stroke" => is_valid_paint_value(s).then(|| s.to_string()),
        "color" | "stop-color" | "flood-color" | "lighting-color" => is_valid_color_value(s).then(|| s.to_string()),
        "transform" => foreign::is_valid_css_transform(s).then(|| s.to_string()),
        "transform-origin" => foreign::is_valid_css_transform_origin(s).then(|| s.to_string()),
        "transform-box" => foreign::is_valid_css_transform_box(s).then_some(low),
        "translate" => foreign::is_valid_css_translate(s).then(|| s.to_string()),
        "rotate" => foreign::is_valid_css_rotate(s).then(|| s.to_string()),
        "scale" => foreign::is_valid_css_scale(s).then(|| s.to_string()),
        "opacity" | "fill-opacity" | "stroke-opacity" | "stop-opacity" | "flood-opacity" => {
            let v = parse_css_alpha(s)?;
            let clamped = v.clamp(0.0, 1.0);
            if clamped != v || parse_svg_number_strict(s).is_none() {
                Some(clamped.to_string())
            } else {
                Some(s.to_string())
            }
        }
        "stroke-width" => is_valid_css_geometry_length(s, true, true).then(|| s.to_string()),
        "stroke-dashoffset" => is_valid_css_geometry_length(s, false, true).then(|| s.to_string()),
        "stroke-miterlimit" => parse_svg_number_strict(s).filter(|&v| v >= 0.0).map(|_| s.to_string()),
        "stroke-dasharray" => {
            if low == "none" { Some("none".to_string()) }
            else { is_valid_css_dasharray(s).then(|| s.to_string()) }
        }
        "stroke-linecap" => matches!(low.as_str(), "butt" | "round" | "square").then_some(low),
        "stroke-linejoin" => matches!(low.as_str(), "miter" | "round" | "bevel").then_some(low),
        "fill-rule" | "clip-rule" => matches!(low.as_str(), "nonzero" | "evenodd").then_some(low),
        "font-size" => {
            if matches!(
                low.as_str(),
                "xx-small" | "x-small" | "small" | "medium" | "large"
                    | "x-large" | "xx-large" | "xxx-large" | "smaller" | "larger"
            ) {
                Some(low)
            } else {
                is_valid_css_geometry_length(s, true, true).then(|| s.to_string())
            }
        }
        "font-weight" => is_valid_css_font_weight(s).then_some(low),
        "font-style" => {
            if !is_valid_css_font_style(s) {
                None
            } else if low.starts_with("oblique")
                && s.as_bytes().get(7).is_some_and(|b| is_svg_ws_char(*b as char))
                && parse_css_font_angle_deg(&s[7..]) == Some(0.0)
            {
                Some("normal".to_string())
            } else {
                Some(low)
            }
        }
        "line-height" => {
            if low == "normal" { Some("normal".to_string()) }
            else { is_valid_css_line_height(s).then(|| s.to_string()) }
        }
        "letter-spacing" | "word-spacing" => {
            if low == "normal" { Some("normal".to_string()) }
            else { is_valid_css_geometry_length(s, false, true).then(|| s.to_string()) }
        }
        "text-anchor" => matches!(low.as_str(), "start" | "middle" | "end").then_some(low),
        "direction" => matches!(low.as_str(), "ltr" | "rtl").then_some(low),
        "text-decoration" => parse_css_text_decoration(s, is_css),
        "text-decoration-line" => parse_css_text_decoration_line(s),
        "font-variant" => matches!(
            low.as_str(),
            "normal" | "none" | "small-caps" | "all-small-caps"
                | "petite-caps" | "all-petite-caps" | "unicase" | "titling-caps"
        ).then_some(low),
        "baseline-shift" => {
            if matches!(low.as_str(), "baseline" | "sub" | "super") { Some(low) }
            else { is_valid_css_geometry_length(s, false, true).then(|| s.to_string()) }
        }
        "dominant-baseline" => matches!(
            low.as_str(),
            "auto" | "alphabetic" | "ideographic" | "middle" | "central" | "mathematical"
                | "hanging" | "use-script" | "no-change" | "reset-size"
                | "text-before-edge" | "text-after-edge"
        ).then_some(low),
        "font-family" => {
            if !is_css { Some(s.to_string()) }
            else { is_valid_css_font_family(s).then(|| s.to_string()) }
        }
        "display" => matches!(
            low.as_str(),
            "inline" | "block" | "list-item" | "inline-block" | "table" | "inline-table"
                | "table-row-group" | "table-header-group" | "table-footer-group" | "table-row"
                | "table-column-group" | "table-column" | "table-cell" | "table-caption"
                | "none" | "flex" | "inline-flex" | "grid" | "inline-grid" | "contents" | "flow-root"
        ).then_some(low),
        "visibility" => matches!(low.as_str(), "visible" | "hidden" | "collapse").then_some(low),
        "mix-blend-mode" => matches!(
            low.as_str(),
            "normal" | "multiply" | "screen" | "overlay" | "darken" | "lighten"
                | "color-dodge" | "color-burn" | "hard-light" | "soft-light" | "difference"
                | "exclusion" | "hue" | "saturation" | "color" | "luminosity"
        ).then_some(low),
        "writing-mode" => matches!(
            low.as_str(),
            "horizontal-tb" | "vertical-rl" | "vertical-lr" | "lr" | "lr-tb" | "rl" | "rl-tb" | "tb" | "tb-rl"
        ).then_some(low),
        "paint-order" => normalize_css_paint_order(s),
        _ => Some(s.to_string()),
    }
}

/// Validate SVG 2 `paint-order` (`normal | [ fill || stroke || markers ]`),
/// normalizing to `"stroke"` when stroke precedes fill and `"normal"` otherwise.
fn normalize_css_paint_order(raw: &str) -> Option<String> {
    let low = raw.to_ascii_lowercase();
    if low == "normal" {
        return Some("normal".to_string());
    }
    let mut seen: Vec<&str> = Vec::with_capacity(3);
    for tok in low.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0C')).filter(|t| !t.is_empty()) {
        if !matches!(tok, "fill" | "stroke" | "markers") || seen.contains(&tok) {
            return None;
        }
        seen.push(tok);
    }
    if seen.is_empty() {
        return None;
    }
    for k in ["fill", "stroke", "markers"] {
        if !seen.contains(&k) {
            seen.push(k);
        }
    }
    let s_pos = seen.iter().position(|&k| k == "stroke").unwrap();
    let f_pos = seen.iter().position(|&k| k == "fill").unwrap();
    Some(if s_pos < f_pos { "stroke" } else { "normal" }.to_string())
}

type XmlNsMap = std::rc::Rc<HashMap<String, String>>;

/// The namespaces in force inside `node`: those above it, and those it declares.
/// The one with no prefix stands under `""`.
fn xml_ns_inside(node: &XmlNode, above: &XmlNsMap) -> XmlNsMap {
    let mut map = std::rc::Rc::clone(above);
    if node.attrs.keys().any(|k| k == "xmlns" || k.starts_with("xmlns:")) {
        let own = std::rc::Rc::make_mut(&mut map);
        for (k, v) in &node.attrs {
            if k == "xmlns" {
                own.insert(String::new(), v.clone());
            } else if let Some(prefix) = k.strip_prefix("xmlns:") {
                own.insert(prefix.to_string(), v.clone());
            }
        }
    }
    map
}

/// The namespace of a tag; `None` for a prefix nobody declares.
fn xml_ns_of<'a>(tag: &str, map: &'a XmlNsMap) -> Option<&'a str> {
    match tag.split_once(':') {
        Some((prefix, _)) => map.get(prefix).map(String::as_str),
        None => Some(map.get("").map(String::as_str).unwrap_or("")),
    }
}

fn collect_style_sheets<'a>(
    root: &'a XmlNode,
    root_vw: f64,
    root_vh: f64,
    out: &mut Vec<(&'a str, Option<usize>)>,
) {
    let root_map = xml_ns_inside(root, &XmlNsMap::default());
    let root_ns = xml_ns_of(&root.tag, &root_map).map(String::from);
    let mut stack: Vec<(&XmlNode, Option<usize>, XmlNsMap)> = vec![(root, None, root_map)];
    let mut nid_counter = 0usize;
    while let Some((node, parent_nid, map)) = stack.pop() {
        let cur_nid = nid_counter;
        nid_counter += 1;
        if strip_ns(&node.tag) == "style" {
            let ns = xml_ns_of(&node.tag, &map);
            // A page's own `<style>` counts in a drawing too, as in a browser.
            if ns == root_ns.as_deref() || matches!(ns, Some(SVG_NS | XHTML_NS)) {
                let type_ok = match node.attrs.get("type") {
                    None => true,
                    Some(t) => t.is_empty() || t.eq_ignore_ascii_case("text/css"),
                };
                let media_ok = match node.attrs.get("media") {
                    None => true,
                    Some(m) => trim_svg_ws(m).is_empty() || eval_css_media_query_list(m, root_vw, root_vh),
                };
                if type_ok && media_ok {
                    out.push((&node.text, parent_nid));
                }
            }
        }
        for child in node.children.iter().rev() {
            stack.push((child, Some(cur_nid), xml_ns_inside(child, &map)));
        }
    }
}

/// What a browser does not draw waits here, the root's first child, until the uses are opened.
const UNDRAWN_TAG: &str = "jas-undrawn";
const UNDRAWN_ATTR: &str = "data-jas-undrawn";

/// Take out of the tree what a browser does not draw: elements of another language
/// (outside SVG/jas/sodipodi/inkscape) and drawn elements whose conditions are not met.
/// A `<use>` or a text path still finds by its name what is inside one, so each is kept
/// in a holder until `foreign::settle` has opened the uses; a name belongs to the first
/// in the page that has it, drawn or not.
fn set_aside_undrawn(root: &mut XmlNode) {
    let root_map = xml_ns_inside(root, &XmlNsMap::default());
    let root_ns = xml_ns_of(&root.tag, &root_map).map(String::from);
    let allowed = |ns: Option<&str>| {
        ns == root_ns.as_deref()
            || matches!(ns, Some(SVG_NS | JAS_NS | SODIPODI_NS | SODIPODI_LEGACY_NS | INKSCAPE_NS))
    };
    enum Step {
        /// The last: whether something round it is not drawn.
        Enter(XmlNode, XmlNsMap, bool),
        /// Whether what ends here is not drawn.
        Leave(bool),
    }
    let mut holder: Vec<XmlNode> = Vec::new();
    let mut names: std::collections::HashSet<String> = root.attrs.get("id").cloned().into_iter().collect();
    let mut open: Vec<XmlNode> = Vec::new();
    let mut work: Vec<Step> = Vec::new();
    for child in std::mem::take(&mut root.children).into_iter().rev() {
        work.push(Step::Enter(child, std::rc::Rc::clone(&root_map), false));
    }
    while let Some(step) = work.pop() {
        match step {
            Step::Enter(mut node, above, aside) => {
                if node.tag == foreign::TEXT || strip_ns(&node.tag) == "namedview" {
                    let beside = &mut open.last_mut().unwrap_or(&mut *root).children;
                    match beside.last_mut() {
                        // Letters on both sides of what was taken out are one piece.
                        Some(before) if node.tag == foreign::TEXT && before.tag == foreign::TEXT => before.text.push_str(&node.text),
                        _ => beside.push(node),
                    }
                    continue;
                }
                let map = xml_ns_inside(&node, &above);
                let other = !allowed(xml_ns_of(&node.tag, &map));
                let undrawn = other || !foreign::conditions_met(&node);
                let aside = aside || undrawn;
                let mut id = node.attrs.get("id").cloned();
                if id.as_ref().is_some_and(|id| !names.insert(id.clone())) && aside {
                    node.attrs.remove("id");
                    id = None;
                }
                if other {
                    // Nothing it says is SVG but its name.
                    node.tag = UNDRAWN_TAG.into();
                    node.attrs.clear();
                    node.attrs.extend(id.map(|id| ("id".to_string(), id)));
                }
                if undrawn {
                    node.attrs.insert(UNDRAWN_ATTR.into(), String::new());
                }
                work.push(Step::Leave(undrawn));
                for child in std::mem::take(&mut node.children).into_iter().rev() {
                    work.push(Step::Enter(child, std::rc::Rc::clone(&map), aside));
                }
                open.push(node);
            }
            Step::Leave(undrawn) => {
                if let Some(done) = open.pop() {
                    if undrawn {
                        holder.push(done);
                    } else {
                        open.last_mut().unwrap_or(&mut *root).children.push(done);
                    }
                }
            }
        }
    }
    if !holder.is_empty() {
        root.children.insert(
            0,
            XmlNode { tag: UNDRAWN_TAG.into(), attrs: HashMap::new(), children: holder, text: String::new() },
        );
    }
}

struct CustomEnv {
    parent: Option<std::rc::Rc<CustomEnv>>,
    own: HashMap<String, Option<std::rc::Rc<str>>>,
    depth: usize,
    /// `own` holds a name that does not inherit.
    ends: bool,
}

struct PropLookup<'a> {
    prop_defs: &'a HashMap<String, CssPropertyDef>,
    initials: HashMap<&'a str, std::rc::Rc<str>>,
    non_inheriting: std::collections::HashSet<&'a str>,
}

impl<'a> PropLookup<'a> {
    fn new(prop_defs: &'a HashMap<String, CssPropertyDef>) -> Self {
        let mut initials = HashMap::new();
        let mut non_inheriting = std::collections::HashSet::new();
        for (k, d) in prop_defs {
            if let Some(ref iv) = d.initial_value {
                initials.insert(k.as_str(), std::rc::Rc::<str>::from(iv.as_str()));
            }
            if !d.inherits {
                non_inheriting.insert(k.as_str());
            }
        }
        Self { prop_defs, initials, non_inheriting }
    }

    fn get_computed(&self, env: Option<&CustomEnv>, k: &str) -> Option<std::rc::Rc<str>> {
        let mut cur = env;
        while let Some(e) = cur {
            if let Some(v) = e.own.get(k) {
                return v.clone();
            }
            if self.non_inheriting.contains(k) {
                return self.initials.get(k).cloned();
            }
            cur = e.parent.as_deref();
        }
        self.initials.get(k).cloned()
    }

    fn inherited_or_initial(&self, parent: Option<&CustomEnv>, k: &str) -> Option<std::rc::Rc<str>> {
        if self.non_inheriting.contains(k) || parent.is_none() {
            return self.initials.get(k).cloned();
        }
        self.get_computed(parent, k)
    }
}

const CSS_USE_DATA_ATTR: &str = "_css_use_id";
const CSS_USE_ENV_ATTR: &str = "_css_use_env";
const CSS_USE_VARS_ATTR: &str = "_css_use_vars";
const CSS_USE_ORIG_ATTR: &str = "_css_use_orig";

fn css_rule_is_context_dependent(rule: &CssRule) -> bool {
    if !rule.scope_chain.is_empty() || rule.steps.len() > 1 {
        return true;
    }
    let Some(first) = rule.steps.first() else { return false };
    let mut stack: Vec<&CssStep> = vec![first];
    // A nested rule holds the selector around it once for each `&`, so what is shared is read once.
    let mut seen = std::collections::HashSet::new();
    while let Some(st) = stack.pop() {
        for ps in &st.pseudos {
            match ps {
                CssPseudo::FirstChild
                | CssPseudo::LastChild
                | CssPseudo::OnlyChild
                | CssPseudo::FirstOfType
                | CssPseudo::LastOfType
                | CssPseudo::OnlyOfType
                | CssPseudo::NthOfType(_, _)
                | CssPseudo::NthLastOfType(_, _)
                | CssPseudo::NthChild(_, _, _)
                | CssPseudo::NthLastChild(_, _, _)
                | CssPseudo::Has(_)
                | CssPseudo::Lang(_) => return true,
                CssPseudo::Not(arms) | CssPseudo::Is(arms) => {
                    if !seen.insert(std::rc::Rc::as_ptr(arms)) {
                        continue;
                    }
                    for arm in arms.iter() {
                        if arm.len() > 1 {
                            return true;
                        }
                        if let Some(s0) = arm.first() {
                            stack.push(s0);
                        }
                    }
                }
                CssPseudo::Root
                | CssPseudo::Scope
                | CssPseudo::WhereScope
                | CssPseudo::Empty
                | CssPseudo::NeverMatch => {}
            }
        }
    }
    false
}

fn css_rule_has_lang(rule: &CssRule) -> bool {
    let mut stack: Vec<&CssStep> = rule.steps.iter().collect();
    for sc in rule.scope_chain.iter() {
        if let Some(arms) = &sc.start_arms {
            for arm in arms {
                stack.extend(arm.iter());
            }
        }
        if let Some(arms) = &sc.end_arms {
            for arm in arms {
                stack.extend(arm.iter());
            }
        }
    }
    let mut seen = std::collections::HashSet::new(); // what is shared is read once, as above
    while let Some(st) = stack.pop() {
        for ps in &st.pseudos {
            match ps {
                CssPseudo::Lang(_) => return true,
                CssPseudo::Not(arms) | CssPseudo::Is(arms) => {
                    if !seen.insert(std::rc::Rc::as_ptr(arms)) {
                        continue;
                    }
                    for arm in arms.iter() {
                        stack.extend(arm.iter());
                    }
                }
                CssPseudo::Has(arms) => {
                    for (_, arm) in arms {
                        stack.extend(arm.iter());
                    }
                }
                CssPseudo::NthChild(_, _, Some(arms)) | CssPseudo::NthLastChild(_, _, Some(arms)) => {
                    for arm in arms {
                        stack.extend(arm.iter());
                    }
                }
                _ => {}
            }
        }
    }
    false
}

struct CssOrigSnapshot {
    tag: String,
    ns: String,
    id: Option<String>,
    classes: Vec<String>,
    css_attrs: HashMap<(String, String), String>,
    own_lang: Option<String>,
    has_non_empty_text: bool,
    attrs: HashMap<String, String>,
}

struct CssUseNodeData {
    custom_names: Vec<String>,
    custom_vals: Vec<String>,
    pending_vars: Vec<(String, String)>,
    rl_custom: HashMap<String, Vec<CssCand>>,
    rl_std: Vec<(String, Option<String>, Vec<CssCand>)>,
}

struct CssUseEnv {
    custom: Option<std::rc::Rc<CustomEnv>>,
    font: f64,
    geom: HashMap<String, String>,
    lang: Option<String>,
}

pub(super) struct CssUseContext {
    prop_defs: HashMap<String, CssPropertyDef>,
    max_layer_rank: usize,
    root_font: f64,
    root_vw: f64,
    root_vh: f64,
    records: Vec<CssUseNodeData>,
    use_envs: Vec<CssUseEnv>,
    pub(super) has_ctx_rules: bool,
    any_doc_revert_layer: bool,
    rules: Vec<CssRule>,
    layer_ranks: Vec<usize>,
    orig_snapshots: Vec<CssOrigSnapshot>,
}

fn css_validate_std_prop(prop: &str, value: &str, parent_geom: &HashMap<String, String>) -> Option<(&'static str, String)> {
    if GEOMETRY_PROPERTIES.contains(&prop) {
        let norm = resolve_css_geometry_value(prop, value, parent_geom)?;
        let k = *GEOMETRY_PROPERTIES.iter().find(|&&p| p == prop)?;
        return Some((k, norm));
    }
    let norm = normalize_css_presentation_value(prop, value, true, true)?;
    let k = *PRESENTATION_PROPERTIES.iter().find(|&&p| p == prop)?;
    Some((k, norm))
}

fn css_iacvt_value(prop: &str) -> String {
    if GEOMETRY_PROPERTIES.contains(&prop) {
        return match prop { "d" => "", "x" | "y" | "cx" | "cy" | "r" => "0", _ => "auto" }.to_string();
    }
    "unset".to_string()
}

/// The layer an element hands its children. A name that does not inherit ends at the
/// next element, so one that says nothing itself still puts an empty layer over it.
fn css_push_custom_env(
    parent_custom: &Option<std::rc::Rc<CustomEnv>>,
    own_resolved: Option<HashMap<String, Option<std::rc::Rc<str>>>>,
    props: &PropLookup<'_>,
) -> Option<std::rc::Rc<CustomEnv>> {
    let own = match own_resolved {
        Some(own) => own,
        None if parent_custom.as_ref().is_some_and(|p| p.ends) => HashMap::new(),
        None => return parent_custom.clone(),
    };
    let ends = own.keys().any(|k| props.non_inheriting.contains(k.as_str()));
    let p_depth = parent_custom.as_ref().map_or(0, |p| p.depth + 1);
    if p_depth >= 32 {
        let mut chain: Vec<&CustomEnv> = Vec::new();
        let mut cur = parent_custom.as_deref();
        while let Some(e) = cur {
            chain.push(e);
            cur = e.parent.as_deref();
        }
        let mut flat: HashMap<String, Option<std::rc::Rc<str>>> = HashMap::new();
        for e in chain.into_iter().rev() {
            for (ck, cv) in &e.own {
                if !props.non_inheriting.contains(ck.as_str()) {
                    flat.insert(ck.clone(), cv.clone());
                }
            }
        }
        flat.extend(own);
        Some(std::rc::Rc::new(CustomEnv { parent: None, own: flat, depth: 0, ends }))
    } else {
        Some(std::rc::Rc::new(CustomEnv { parent: parent_custom.clone(), own, depth: p_depth, ends }))
    }
}

/// `(tier, layer, …)`: tier 4 an important style, 3 an important rule, 2 a style, 1 a rule.
type CssCascadeKey = (u8, usize, usize, usize, usize, usize);
/// One declaration of a property: its key, its value, and whether that holds a `var()`.
type CssCand = (CssCascadeKey, String, bool);

/// One property's declarations on one element, strongest first, and what
/// `revert-layer` has put out of them.
struct CssDeclared<'a> {
    cands: Vec<&'a CssCand>,
    at: usize,
    max_layer_rank: usize,
    tiers_out: [bool; 5],
    layers_from: usize,
}

impl<'a> CssDeclared<'a> {
    fn new(cands: &'a [CssCand], max_layer_rank: usize) -> Self {
        let mut cands: Vec<&CssCand> = cands.iter().collect();
        cands.sort_by(|a, b| b.0.cmp(&a.0));
        Self { cands, at: 0, max_layer_rank, tiers_out: [false; 5], layers_from: max_layer_rank + 1 }
    }

    /// The strongest declaration that is still in.
    fn standing(&mut self) -> Option<&'a CssCand> {
        while let Some(&cand) = self.cands.get(self.at) {
            let (tier, layer) = (cand.0.0, cand.0.1);
            if !self.tiers_out[tier as usize] && (tier != 1 || layer < self.layers_from) {
                return Some(cand);
            }
            self.at += 1;
        }
        None
    }

    /// Put out the layer of the standing one, its important and its plain
    /// declarations: a style is a layer of its own, above every rule.
    fn roll_back(&mut self) {
        let Some(&(key, ..)) = self.cands.get(self.at) else { return };
        let (tier, layer) = (key.0, key.1);
        self.at += 1;
        if tier != 1 {
            self.tiers_out[tier as usize] = true;
            self.tiers_out[2] = true;
        }
        match tier {
            1 => self.layers_from = self.layers_from.min(layer),
            3 => self.layers_from = self.layers_from.min(self.max_layer_rank - layer),
            _ => {}
        }
    }
}

/// What a value with its variables in comes to for a property.
fn css_std_value(prop: &str, substituted: Option<String>, parent_geom: &HashMap<String, String>) -> String {
    substituted
        .and_then(|sv| css_validate_std_prop(prop, &sv, parent_geom).map(|(_, n)| n))
        .unwrap_or_else(|| css_iacvt_value(prop))
}

/// Resolve a pending `var(...)` value for `prop`, including `font` shorthand
/// pending-substitution values tagged with `CSS_FONT_VAR_PREFIX`.
fn css_resolve_var_std(
    prop: &str,
    raw_v: &str,
    get_custom: &impl Fn(&str) -> Option<std::rc::Rc<str>>,
    parent_geom: &HashMap<String, String>,
) -> String {
    if let Some(shorthand_raw) = raw_v.strip_prefix(CSS_FONT_VAR_PREFIX) {
        let mut budget = CSS_VAR_MAX_BYTES;
        let sub = css_substitute_vars(shorthand_raw, get_custom, 0, &mut budget);
        if let Some(expanded) = sub.as_deref().and_then(expand_css_font_shorthand) {
            for (lp, lv) in expanded {
                if lp == prop {
                    return lv;
                }
            }
        }
        return css_iacvt_value(prop);
    }
    let mut budget = CSS_VAR_MAX_BYTES;
    let sub = css_substitute_vars(raw_v, get_custom, 0, &mut budget);
    css_std_value(prop, sub, parent_geom)
}

/// The declaration of a property that wins, `revert-layer` followed down the
/// cascade; `None` when every one is rolled back.
fn css_pick_declared(
    prop: &str,
    cands: &[CssCand],
    max_layer_rank: usize,
    get_custom: &impl Fn(&str) -> Option<std::rc::Rc<str>>,
    parent_geom: &HashMap<String, String>,
) -> Option<(CssCascadeKey, String)> {
    let mut declared = CssDeclared::new(cands, max_layer_rank);
    while let Some((key, value, is_var)) = declared.standing() {
        if *is_var {
            if let Some(shorthand_raw) = value.strip_prefix(CSS_FONT_VAR_PREFIX) {
                let mut budget = CSS_VAR_MAX_BYTES;
                let sub = css_substitute_vars(shorthand_raw, get_custom, 0, &mut budget);
                if sub.as_deref().and_then(css_wide_keyword) != Some("revert-layer") {
                    if let Some(expanded) = sub.as_deref().and_then(expand_css_font_shorthand) {
                        for (lp, lv) in expanded {
                            if lp == prop {
                                return Some((*key, lv));
                            }
                        }
                    }
                    return Some((*key, css_iacvt_value(prop)));
                }
            } else {
                let mut budget = CSS_VAR_MAX_BYTES;
                let sub = css_substitute_vars(value, get_custom, 0, &mut budget);
                if sub.as_deref().and_then(css_wide_keyword) != Some("revert-layer") {
                    return Some((*key, css_std_value(prop, sub, parent_geom)));
                }
            }
        } else if value != "revert-layer" {
            return Some((*key, value.clone()));
        }
        declared.roll_back();
    }
    None
}

/// What a copy takes for a property of which a declaration may roll back: the one that
/// wins here, or, with every one rolled back, the attribute the element was written
/// with; `None` when it has neither, or the attribute stands as it is.
fn css_rolled_in_copy(
    node: &mut XmlNode,
    (prop, own_attr, cands): &(String, Option<String>, Vec<CssCand>),
    max_layer_rank: usize,
    get_custom: &impl Fn(&str) -> Option<std::rc::Rc<str>>,
    parent_geom: &HashMap<String, String>,
) -> Option<String> {
    if let Some((_, value)) = css_pick_declared(prop, cands, max_layer_rank, get_custom, parent_geom) {
        return Some(value);
    }
    css_clear_prop_attr(node, prop);
    let own_attr = own_attr.as_ref()?;
    let raw = css_close_open_eof(&strip_css_comments(own_attr));
    if !css_has_var(&raw) || !css_validate_var_syntax(&raw) {
        node.attrs.insert(prop.clone(), own_attr.clone());
        return None;
    }
    let mut budget = CSS_VAR_MAX_BYTES;
    let sub = css_substitute_vars(&raw, get_custom, 0, &mut budget);
    Some(css_std_value(prop, sub, parent_geom))
}

/// The custom properties of an element of which a declaration may roll back.
fn css_eval_rolling(
    cands: &HashMap<String, Vec<CssCand>>,
    max_layer_rank: usize,
    parent_custom: &Option<std::rc::Rc<CustomEnv>>,
    props: &PropLookup<'_>,
) -> HashMap<String, Option<std::rc::Rc<str>>> {
    let names: Vec<String> = cands.keys().cloned().collect();
    let mut declared: Vec<CssDeclared<'_>> =
        cands.values().map(|cs| CssDeclared::new(cs, max_layer_rank)).collect();
    let raw_vals = declared.iter_mut().map(|d| d.standing().map_or("", |c| c.1.as_str())).collect();
    css_eval_custom_props(&names, raw_vals, parent_custom, props, Some(declared))
}

/// An element's own custom properties, each asked after those it names (Tarjan's walk).
/// With `declared` (one for each name), a property that comes out as `revert-layer` takes
/// its next declaration down the cascade and is asked again, before any other that names it.
fn css_eval_custom_props<'a>(
    names: &[String],
    mut raw_vals: Vec<&'a str>,
    parent_custom: &Option<std::rc::Rc<CustomEnv>>,
    props: &PropLookup<'_>,
    mut declared: Option<Vec<CssDeclared<'a>>>,
) -> HashMap<String, Option<std::rc::Rc<str>>> {
    let v_count = names.len();
    let mut idx_of: HashMap<&str, usize> = HashMap::with_capacity(v_count);
    for (i, nm) in names.iter().enumerate() {
        idx_of.insert(nm.as_str(), i);
    }
    let substitutes = |rv: &str| css_wide_keyword(rv).is_none() && css_has_var(rv);
    let mut has_subst: Vec<bool> = raw_vals.iter().map(|rv| substitutes(rv)).collect();

    let mut resolved: HashMap<String, Option<std::rc::Rc<str>>> = HashMap::with_capacity(v_count);
    let parent_ref = parent_custom.as_deref();

    // Settles one property; gives the declaration to ask next when it rolled back and has one.
    let mut eval_acyclic = |u: usize,
                            raw_v: &str,
                            has_subst: bool,
                            resolved: &mut HashMap<String, Option<std::rc::Rc<str>>>|
     -> Option<&'a str> {
        let cname = names[u].as_str();
        let pdef = props.prop_defs.get(cname);
        let sub;
        let value = if has_subst {
            let mut budget = CSS_VAR_MAX_BYTES;
            let lookup = |dep: &str| match resolved.get(dep) {
                Some(v) => v.clone(),
                None => props.inherited_or_initial(parent_ref, dep),
            };
            sub = css_substitute_vars(raw_v, &lookup, 0, &mut budget);
            sub.as_deref()
        } else {
            Some(raw_v)
        };
        let wide = value.and_then(css_wide_keyword);
        if wide == Some("revert-layer") && let Some(d) = declared.as_mut().map(|d| &mut d[u]) {
            d.roll_back();
            if let Some(below) = d.standing() {
                return Some(below.1.as_str());
            }
        }
        let out_v: Option<std::rc::Rc<str>> = match (wide, value) {
            (Some("initial"), _) => pdef.and_then(|d| d.initial_value.as_deref()).map(std::rc::Rc::from),
            (Some("inherit"), _) => props.get_computed(parent_ref, cname),
            (None, None) if pdef.is_none_or(|d| d.syntax == "*") => None,
            (None, Some(v)) if pdef.is_none_or(|d| css_property_value_matches_syntax(v, &d.syntax, false)) => {
                Some(std::rc::Rc::from(v))
            }
            _ => props.inherited_or_initial(parent_ref, cname),
        };
        resolved.insert(names[u].clone(), out_v);
        None
    };

    struct TarjanFrame {
        u: usize,
        spans: Vec<(usize, usize, usize)>,
        waiting: Option<(usize, Option<(usize, usize)>, usize)>,
    }
    let ask = |u: usize, rv: &str, has_subst: bool| TarjanFrame {
        u,
        spans: if has_subst { vec![(0, rv.len(), 0)] } else { Vec::new() },
        waiting: None,
    };

    let mut index_arr: Vec<isize> = vec![-1; v_count];
    let mut lowlink: Vec<isize> = vec![0; v_count];
    let mut on_stack: Vec<bool> = vec![false; v_count];
    let mut self_loop: Vec<bool> = vec![false; v_count];
    let mut t_stack: Vec<usize> = Vec::new();
    let mut next_index: isize = 0;

    for start_u in 0..v_count {
        if index_arr[start_u] != -1 { continue; }
        index_arr[start_u] = next_index;
        lowlink[start_u] = next_index;
        next_index += 1;
        t_stack.push(start_u);
        on_stack[start_u] = true;
        let mut call_st: Vec<TarjanFrame> = vec![ask(start_u, raw_vals[start_u], has_subst[start_u])];

        while let Some(frame) = call_st.last_mut() {
            let u = frame.u;
            if let Some((w, fb, fb_depth)) = frame.waiting.take() {
                if lowlink[w] < lowlink[u] {
                    lowlink[u] = lowlink[w];
                }
                if let Some((fb_lo, fb_hi)) = fb
                    && fb_depth <= 64
                    && !on_stack[w]
                    && resolved.get(names[w].as_str()).is_none_or(|v| v.is_none())
                {
                    frame.spans.push((fb_lo, fb_hi, fb_depth));
                }
            }
            let mut child_to_push: Option<usize> = None;
            let rv = raw_vals[u];
            while let Some((lo, hi, cur_depth)) = frame.spans.pop() {
                let Some((_, lparen, kind)) = css_find_subst_open(rv, lo, hi) else { continue; };
                let Some(close_p) = find_css_matching_paren(rv, lparen) else { continue; };
                if close_p >= hi { continue; }
                if close_p + 1 < hi {
                    frame.spans.push((close_p + 1, hi, cur_depth));
                }
                let inner_lo = lparen + 1;
                match kind {
                    SubstFnKind::Var => {
                        let comma = css_find_top_level_comma(rv, inner_lo, close_p);
                        let raw_name = match comma {
                            Some(c) => &rv[inner_lo..c],
                            None => &rv[inner_lo..close_p],
                        };
                        let fb = comma.map(|c| (c + 1, close_p));
                        let Some(dep) = css_is_valid_custom_prop_name(raw_name) else { continue; };
                        if let Some(&w) = idx_of.get(dep.as_str()) {
                            if w == u {
                                self_loop[u] = true;
                            } else if index_arr[w] == -1 {
                                index_arr[w] = next_index;
                                lowlink[w] = next_index;
                                next_index += 1;
                                t_stack.push(w);
                                on_stack[w] = true;
                                frame.waiting = Some((w, fb, cur_depth + 1));
                                child_to_push = Some(w);
                                break;
                            } else if on_stack[w] {
                                if index_arr[w] < lowlink[u] {
                                    lowlink[u] = index_arr[w];
                                }
                            } else if let Some((fl, fh)) = fb
                                && cur_depth < 64
                                && resolved.get(names[w].as_str()).is_none_or(|v| v.is_none())
                            {
                                frame.spans.push((fl, fh, cur_depth + 1));
                            }
                        } else if let Some((fl, fh)) = fb
                            && cur_depth < 64
                            && props.inherited_or_initial(parent_ref, &dep).is_none()
                        {
                            frame.spans.push((fl, fh, cur_depth + 1));
                        }
                    }
                    SubstFnKind::Env => {
                        if let Some(c) = css_find_top_level_comma(rv, inner_lo, close_p) && cur_depth < 64 {
                            frame.spans.push((c + 1, close_p, cur_depth + 1));
                        }
                    }
                    SubstFnKind::Attr => {}
                }
            }
            if let Some(w) = child_to_push {
                call_st.push(ask(w, raw_vals[w], has_subst[w]));
            } else {
                call_st.pop();
                if lowlink[u] == index_arr[u] {
                    let mut comp: Vec<usize> = Vec::new();
                    loop {
                        let w = t_stack.pop().unwrap();
                        on_stack[w] = false;
                        comp.push(w);
                        if w == u { break; }
                    }
                    if comp.len() > 1 || self_loop[u] {
                        for cu in comp {
                            let cname = names[cu].as_str();
                            let val = if let Some(d) = props.prop_defs.get(cname) && d.syntax != "*" {
                                props.inherited_or_initial(parent_ref, cname)
                            } else {
                                None
                            };
                            resolved.insert(names[cu].clone(), val);
                        }
                    } else if let Some(below) = eval_acyclic(u, raw_vals[u], has_subst[u], &mut resolved) {
                        raw_vals[u] = below;
                        has_subst[u] = substitutes(below);
                        lowlink[u] = index_arr[u];
                        t_stack.push(u);
                        on_stack[u] = true;
                        call_st.push(ask(u, below, has_subst[u]));
                    }
                }
            }
        }
    }
    resolved
}

fn css_clear_prop_attr(node: &mut XmlNode, prop: &str) {
    let key = match prop {
        "transform" => foreign::CSS_TRANSFORM_ATTR,
        "transform-origin" => foreign::CSS_TRANSFORM_ORIGIN_ATTR,
        "transform-box" => foreign::CSS_TRANSFORM_BOX_ATTR,
        "translate" => foreign::CSS_TRANSLATE_ATTR,
        "rotate" => foreign::CSS_ROTATE_ATTR,
        "scale" => foreign::CSS_SCALE_ATTR,
        _ => prop,
    };
    node.attrs.remove(key);
}

fn css_write_prop_attr(node: &mut XmlNode, tag: &str, outermost: bool, prop: String, value: String) {
    if GEOMETRY_PROPERTIES.contains(&prop.as_str()) {
        if css_geometry_applies(tag, &prop, outermost) {
            node.attrs.insert(prop, value);
        }
    } else {
        let dest = match prop.as_str() {
            "transform" => foreign::CSS_TRANSFORM_ATTR.to_string(),
            "transform-origin" => foreign::CSS_TRANSFORM_ORIGIN_ATTR.to_string(),
            "transform-box" => foreign::CSS_TRANSFORM_BOX_ATTR.to_string(),
            "translate" => foreign::CSS_TRANSLATE_ATTR.to_string(),
            "rotate" => foreign::CSS_ROTATE_ATTR.to_string(),
            "scale" => foreign::CSS_SCALE_ATTR.to_string(),
            _ => prop,
        };
        node.attrs.insert(dest, value);
    }
}


struct PreCssDecl {
    prop: String,
    norm: String,
    tier: u8,
    l_key: usize,
    idx: usize,
    needs_parent_geom: bool,
    is_custom: bool,
    is_var: bool,
}

struct PreCssRule<'a> {
    steps: &'a [CssStep],
    weight: usize,
    decls: Vec<PreCssDecl>,
    order: usize,
    scope_chain: &'a std::rc::Rc<Vec<CssScope>>,
    is_ctx: bool,
}

fn prenormalize_css_rule_decls(prop: &str, value: &str) -> Vec<(String, String, bool, bool, bool)> {
    if prop == "font" {
        if css_has_var(value) {
            if !css_validate_var_syntax(value) { return Vec::new(); }
            let tagged = format!("{CSS_FONT_VAR_PREFIX}{value}");
            return CSS_FONT_LONGHANDS.iter().map(|&p| (p.to_string(), tagged.clone(), false, false, true)).collect();
        }
        let trimmed = trim_svg_ws(value);
        if trimmed.eq_ignore_ascii_case("revert-layer") {
            return CSS_FONT_LONGHANDS.iter().map(|&p| (p.to_string(), "revert-layer".to_string(), false, false, false)).collect();
        }
        let Some(expanded) = expand_css_font_shorthand(value) else { return Vec::new() };
        return expanded.into_iter().map(|(p, v)| (p.to_string(), v, false, false, false)).collect();
    }
    if prop.starts_with("--") {
        return vec![(prop.to_string(), value.to_string(), false, true, false)];
    }
    let dest = if prop == "text-decoration-line" { "text-decoration" } else { prop };
    if css_has_var(value) {
        if !css_validate_var_syntax(value) { return Vec::new(); }
        return vec![(dest.to_string(), value.to_string(), false, false, true)];
    }
    let trimmed = trim_svg_ws(value);
    if trimmed.eq_ignore_ascii_case("revert-layer") {
        return vec![(dest.to_string(), "revert-layer".to_string(), false, false, false)];
    }
    if GEOMETRY_PROPERTIES.contains(&prop) {
        if trimmed.eq_ignore_ascii_case("inherit") {
            return vec![(prop.to_string(), value.to_string(), true, false, false)];
        }
        let empty = HashMap::new();
        let Some(norm) = resolve_css_geometry_value(prop, value, &empty) else { return Vec::new() };
        return vec![(prop.to_string(), norm, false, false, false)];
    }
    let Some(n) = normalize_css_presentation_value(prop, value, true, true) else { return Vec::new() };
    vec![(dest.to_string(), n, false, false, false)]
}

#[allow(clippy::too_many_arguments)]
fn apply_css_node(
    node: &mut XmlNode,
    rules_by_tag: &HashMap<&str, Vec<PreCssRule<'_>>>,
    universal_rules: &[PreCssRule<'_>],
    has_active_rules: bool,
    max_layer_rank: usize,
    any_doc_revert_layer: bool,
    props: &PropLookup<'_>,
    dom: &[CssNode],
    nid: usize,
    css_cache: &mut CssMatchCache,
    outermost: bool,
    parent_geom: &HashMap<String, String>,
    parent_font: f64,
    parent_custom: &Option<std::rc::Rc<CustomEnv>>,
    root_font: &mut f64,
    root_vw: &mut f64,
    root_vh: &mut f64,
    has_use: bool,
    use_records: &mut Vec<CssUseNodeData>,
    use_envs: &mut Vec<CssUseEnv>,
    match_tag_override: Option<&str>,
    geom_tag_override: Option<&str>,
    mut ctx_matches_out: Option<&mut Vec<(usize, usize)>>,
) -> (HashMap<String, String>, f64, Option<std::rc::Rc<CustomEnv>>) {
    node.attrs.remove(CSS_USE_DATA_ATTR);
    node.attrs.remove(CSS_USE_ENV_ATTR);
    node.attrs.remove(CSS_USE_VARS_ATTR);
    let tag = match_tag_override.map_or_else(|| strip_ns(&node.tag).to_string(), str::to_string);
    let geom_tag = geom_tag_override.map_or_else(|| strip_ns(&node.tag).to_string(), str::to_string);
    let elem_rl = any_doc_revert_layer
        || node.attrs.get("style").is_some_and(|s| s.to_ascii_lowercase().contains("revert-layer") || s.contains('\\'));
    // (tier, layer_key, specificity, neg_proximity, rule order, declaration index) — the largest wins.
    let mut winners: HashMap<String, (CssCascadeKey, String)> = HashMap::new();
    let mut custom_raw: HashMap<String, (CssCascadeKey, String)> = HashMap::new();
    let mut pending_vars: HashMap<String, (CssCascadeKey, String)> = HashMap::new();
    let mut candidates: HashMap<String, Vec<CssCand>> = HashMap::new();
    let mut custom_cands: HashMap<String, Vec<CssCand>> = HashMap::new();

    let mut record_std = |dest: String, key: CssCascadeKey, val: String, is_var: bool| {
        if elem_rl {
            candidates.entry(dest).or_default().push((key, val, is_var));
            return;
        }
        let best_w = winners.get(&dest).map(|(k, _)| *k);
        let best_v = pending_vars.get(&dest).map(|(k, _)| *k);
        let best = match (best_w, best_v) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        if best.is_none_or(|b| key > b) {
            if is_var {
                winners.remove(&dest);
                pending_vars.insert(dest, (key, val));
            } else {
                pending_vars.remove(&dest);
                winners.insert(dest, (key, val));
            }
        }
    };

    let mut record_custom = |prop: String, key: CssCascadeKey, val: String| {
        if elem_rl {
            let is_var = css_has_var(&val);
            custom_cands.entry(prop).or_default().push((key, val, is_var));
            return;
        }
        if custom_raw.get(&prop).is_none_or(|(k, _)| key > *k) {
            custom_raw.insert(prop, (key, val));
        }
    };

    if has_active_rules {
        let tag_slice: &[PreCssRule<'_>] = rules_by_tag.get(tag.as_str()).map_or(&[], Vec::as_slice);
        for bucket in [tag_slice, universal_rules] {
            for rule in bucket {
                let neg_prox = if !rule.scope_chain.is_empty() {
                    let Some(prox) = css_match_scoped_rule(rule.steps, rule.scope_chain, dom, nid, css_cache) else {
                        continue;
                    };
                    1_000_000_000usize.saturating_sub(prox)
                } else {
                    if !css_selects_dom(rule.steps, dom, nid, None, css_cache, None) {
                        continue;
                    }
                    0
                };
                if rule.is_ctx
                    && let Some(out) = ctx_matches_out.as_deref_mut()
                {
                    out.push((rule.order, neg_prox));
                }
                for d in &rule.decls {
                    let key = (d.tier, d.l_key, rule.weight, neg_prox, rule.order, d.idx);
                    if d.is_custom {
                        record_custom(d.prop.clone(), key, d.norm.clone());
                    } else {
                        let val_use = if d.needs_parent_geom {
                            let Some(r) = resolve_css_geometry_value(&d.prop, &d.norm, parent_geom) else { continue; };
                            r
                        } else {
                            d.norm.clone()
                        };
                        record_std(d.prop.clone(), key, val_use, d.is_var);
                    }
                }
            }
        }
    }
    if let Some(style) = node.attrs.get("style").cloned() {
        let closed_style = css_close_open_eof(&strip_css_comments(&style));
        for (i, d) in parse_css_declarations(&closed_style).iter().enumerate() {
            let tier = if d.important { 4u8 } else { 2u8 };
            let key = (tier, 0, 0, 0, 0, i);
            for (dest, norm, needs_pg, is_custom, is_var) in prenormalize_css_rule_decls(&d.prop, &d.value) {
                if is_custom {
                    record_custom(dest, key, norm);
                    continue;
                }
                let norm_use = if needs_pg {
                    let Some(resolved) = resolve_css_geometry_value(&dest, &norm, parent_geom) else {
                        continue;
                    };
                    resolved
                } else {
                    norm
                };
                record_std(dest, key, norm_use, is_var);
            }
        }
        if closed_style != style {
            node.attrs.insert("style".to_string(), closed_style);
        }
    }

    let mut saved_rl_custom: HashMap<String, Vec<CssCand>> = HashMap::new();
    let mut saved_rl_std: Vec<(String, Option<String>, Vec<CssCand>)> = Vec::new();
    let mut saved_pending: Vec<(String, String)> = if has_use && !pending_vars.is_empty() {
        pending_vars.iter().map(|(d, (_, rv))| (d.clone(), rv.clone())).collect()
    } else {
        Vec::new()
    };

    // Compute this element's custom properties iteratively via demand-driven Tarjan SCC.
    let mut custom_names: Vec<String> = Vec::new();
    let mut custom_vals: Vec<String> = Vec::new();
    let mut own_resolved: Option<HashMap<String, Option<std::rc::Rc<str>>>> = None;
    if elem_rl && !custom_cands.is_empty() {
        own_resolved = Some(css_eval_rolling(&custom_cands, max_layer_rank, parent_custom, props));
        if has_use {
            saved_rl_custom = custom_cands;
        }
    } else if !custom_raw.is_empty() {
        custom_names.reserve(custom_raw.len());
        custom_vals.reserve(custom_raw.len());
        for (k, (_, v)) in custom_raw {
            custom_names.push(k);
            custom_vals.push(v);
        }
        let raw_vals = custom_vals.iter().map(String::as_str).collect();
        own_resolved = Some(css_eval_custom_props(&custom_names, raw_vals, parent_custom, props, None));
    }

    let lookup_my_custom = |name: &str, own_r: &Option<HashMap<String, Option<std::rc::Rc<str>>>>| -> Option<std::rc::Rc<str>> {
        if let Some(own) = own_r && let Some(v) = own.get(name) {
            return v.clone();
        }
        props.inherited_or_initial(parent_custom.as_deref(), name)
    };

    let resolve_std_cands = |prop: String,
                             cands: Vec<CssCand>,
                             own_attr: Option<String>,
                             own_r: &Option<HashMap<String, Option<std::rc::Rc<str>>>>,
                             winners: &mut HashMap<String, (CssCascadeKey, String)>,
                             saved_rl: &mut Vec<(String, Option<String>, Vec<CssCand>)>| {
        let get_custom = |nm: &str| lookup_my_custom(nm, own_r);
        if let Some(won) = css_pick_declared(&prop, &cands, max_layer_rank, &get_custom, parent_geom) {
            winners.insert(prop.clone(), won);
        }
        if has_use && cands.iter().any(|(_, _, is_var)| *is_var) {
            saved_rl.push((prop, own_attr, cands));
        }
    };

    // Resolve `font-size` first so registered `<length>` custom properties declared on
    // this element compute font-relative lengths against this element's font-size.
    if elem_rl && let Some(fs_cands) = candidates.remove("font-size") {
        let orig_fs = node.attrs.get("font-size").cloned();
        resolve_std_cands("font-size".to_string(), fs_cands, orig_fs, &own_resolved, &mut winners, &mut saved_rl_std);
    }
    if let Some((fs_key, fs_raw_v)) = pending_vars.remove("font-size") {
        let final_val = css_resolve_var_std("font-size", &fs_raw_v, &|nm| lookup_my_custom(nm, &own_resolved), parent_geom);
        winners.insert("font-size".to_string(), (fs_key, final_val));
    }
    if !winners.contains_key("font-size") && let Some(raw_fs) = node.attrs.get("font-size").cloned() {
        let attr_fs = strip_css_comments(&raw_fs);
        if css_has_var(&attr_fs) {
            let attr_fs = css_close_open_eof(&attr_fs);
            if css_validate_var_syntax(&attr_fs) {
                if has_use {
                    saved_pending.push(("font-size".to_string(), attr_fs.clone()));
                }
                let mut budget = CSS_VAR_MAX_BYTES;
                let sub = css_substitute_vars(&attr_fs, &|nm| lookup_my_custom(nm, &own_resolved), 0, &mut budget);
                let final_val = sub
                    .and_then(|sv| css_validate_std_prop("font-size", &sv, parent_geom).map(|(_, n)| n))
                    .unwrap_or_else(|| css_iacvt_value("font-size"));
                node.attrs.insert("font-size".to_string(), final_val);
            }
        }
    }

    // Compute this element's font-size so font-relative geometry lengths and registered `<length>`
    // custom properties resolve against the declarer's font-size (Chrome 159).
    let fs_raw = winners
        .get("font-size")
        .map(|(_, v)| v.as_str())
        .or_else(|| node.attrs.get("font-size").map(String::as_str));
    let my_font = if let Some(raw) = fs_raw {
        let low = trim_svg_ws(raw).to_ascii_lowercase();
        if matches!(low.as_str(), "inherit" | "unset" | "revert") {
            parent_font
        } else {
            foreign::font_size_vp(raw, parent_font, *root_font, *root_vw, *root_vh).unwrap_or(parent_font)
        }
    } else {
        parent_font
    };
    if outermost {
        *root_font = my_font;
    }

    // Absolutize font-relative `<length>` values on registered `@property` declarations
    // made on this element so children inherit the declarer's computed px length.
    if !props.prop_defs.is_empty() && let Some(ref mut own) = own_resolved {
        let (rf, rvw, rvh) = (*root_font, *root_vw, *root_vh);
        for (cname, slot) in own.iter_mut() {
            if let Some(ref cval) = *slot
                && let Some(pdef) = props.prop_defs.get(cname.as_str())
                && let Some(abs) = css_absolutize_registered_length(cval, &pdef.syntax, my_font, rf, rvw, rvh)
            {
                *slot = Some(std::rc::Rc::<str>::from(abs));
            }
        }
    }

    if elem_rl && !candidates.is_empty() {
        for (dest, cands) in candidates {
            let orig_val = node.attrs.get(&dest).cloned();
            resolve_std_cands(dest, cands, orig_val, &own_resolved, &mut winners, &mut saved_rl_std);
        }
    }
    if !pending_vars.is_empty() {
        for (dest, (key, raw_v)) in pending_vars {
            let final_val = css_resolve_var_std(&dest, &raw_v, &|nm| lookup_my_custom(nm, &own_resolved), parent_geom);
            winners.insert(dest, (key, final_val));
        }
    }

    let attr_keys: Vec<String> = node.attrs.keys().cloned().collect();
    for attr_k in attr_keys {
        if attr_k == "d"
            || winners.contains_key(&attr_k)
            || (!PRESENTATION_PROPERTIES.contains(&attr_k.as_str())
                && !GEOMETRY_PROPERTIES.contains(&attr_k.as_str()))
        {
            continue;
        }
        let Some(raw_attr_v) = node.attrs.get(&attr_k).cloned() else { continue };
        let attr_v = strip_css_comments(&raw_attr_v);
        if !css_has_var(&attr_v) {
            continue;
        }
        let attr_v = css_close_open_eof(&attr_v);
        if !css_validate_var_syntax(&attr_v) {
            continue;
        }
        if has_use {
            saved_pending.push((attr_k.clone(), attr_v.clone()));
        }
        let mut budget = CSS_VAR_MAX_BYTES;
        let sub = css_substitute_vars(&attr_v, &|nm| lookup_my_custom(nm, &own_resolved), 0, &mut budget);
        let final_val = sub
            .and_then(|sv| css_validate_std_prop(&attr_k, &sv, parent_geom).map(|(_, n)| n))
            .unwrap_or_else(|| css_iacvt_value(&attr_k));
        node.attrs.insert(attr_k, final_val);
    }

    let my_custom: Option<std::rc::Rc<CustomEnv>> = if node.children.is_empty() && !(has_use && tag == "use") {
        parent_custom.clone()
    } else {
        css_push_custom_env(parent_custom, own_resolved, props)
    };

    // A length that goes by the letters goes by those of the element that says it.
    let (font, vw, vh) = (*root_font, *root_vw, *root_vh);
    let handed_down = |prop: &str, value: &str| -> String {
        let low = value.to_ascii_lowercase();
        if prop != "d" && low != "auto" && (low.contains("em") || low.contains("ex") || low.contains("ch")) {
            let non_neg = matches!(prop, "width" | "height" | "r" | "rx" | "ry");
            if let Some(px) = foreign::length_vp(value, f64::NAN, my_font, font, vw, vh, non_neg) {
                return px.to_string();
            }
        }
        value.to_string()
    };

    // What an attribute says is handed down as what CSS says is. A drawing inside
    // the drawing hands down its place too, which CSS cannot move.
    let mut my_geom: HashMap<String, String> = HashMap::new();
    for &gprop in GEOMETRY_PROPERTIES {
        if css_geometry_applies(&geom_tag, gprop, outermost) || (geom_tag == "svg" && matches!(gprop, "x" | "y")) {
            if let Some(v) = node.attrs.get(gprop) {
                my_geom.insert(gprop.to_string(), handed_down(gprop, v));
            }
        }
    }

    for (prop, (_, value)) in winners {
        if GEOMETRY_PROPERTIES.contains(&prop.as_str()) {
            my_geom.insert(prop.clone(), handed_down(&prop, &value));
        }
        css_write_prop_attr(node, &geom_tag, outermost, prop, value);
    }
    if outermost {
        let (vw, vh) = foreign::root_viewport_size(&node.attrs, *root_font);
        *root_vw = vw;
        *root_vh = vh;
    }
    // A word of CSS is the same word in capitals.
    for p in ["display", "visibility", "mix-blend-mode"] {
        if let Some(v) = node.attrs.get_mut(p) { v.make_ascii_lowercase(); }
    }
    if has_use && (!custom_names.is_empty() || !saved_pending.is_empty() || !saved_rl_custom.is_empty() || !saved_rl_std.is_empty()) {
        let rid = use_records.len();
        let has_vars = !saved_pending.is_empty() || !saved_rl_std.is_empty();
        let has_disp = saved_pending.iter().any(|(p, _)| p == "display")
            || saved_rl_std.iter().any(|(p, _, _)| p == "display");
        use_records.push(CssUseNodeData {
            custom_names,
            custom_vals,
            pending_vars: saved_pending,
            rl_custom: saved_rl_custom,
            rl_std: saved_rl_std,
        });
        node.attrs.insert(CSS_USE_DATA_ATTR.to_string(), rid.to_string());
        if has_vars {
            node.attrs.insert(CSS_USE_VARS_ATTR.to_string(), if has_disp { "d" } else { "1" }.to_string());
        }
    }
    if has_use && tag == "use" {
        let eid = use_envs.len();
        let lang = dom.get(nid).and_then(|d| d.lang.clone());
        use_envs.push(CssUseEnv { custom: my_custom.clone(), font: my_font, geom: my_geom.clone(), lang });
        node.attrs.insert(CSS_USE_ENV_ATTR.to_string(), eid.to_string());
    }
    (my_geom, my_font, my_custom)
}

fn strip_css_use_env_attrs(root: &mut XmlNode) {
    let mut stack: Vec<&mut XmlNode> = vec![root];
    while let Some(n) = stack.pop() {
        n.attrs.remove(CSS_USE_ENV_ATTR);
        n.attrs.remove(CSS_USE_ORIG_ATTR);
        for c in &mut n.children {
            stack.push(c);
        }
    }
}

struct PreRulesBundle<'a> {
    rules_by_tag: HashMap<&'a str, Vec<PreCssRule<'a>>>,
    universal_rules: Vec<PreCssRule<'a>>,
    has_active_rules: bool,
    any_doc_revert_layer: bool,
    has_ctx_any: bool,
    ctx_disp_orders: std::collections::HashSet<usize>,
    has_lang_ctx: bool,
}

fn build_pre_rules<'a>(
    rules: &'a [CssRule],
    layer_ranks: &[usize],
    max_layer_rank: usize,
) -> PreRulesBundle<'a> {
    let mut any_doc_revert_layer = false;
    let mut rules_by_tag: HashMap<&'a str, Vec<PreCssRule<'a>>> = HashMap::new();
    let mut universal_rules: Vec<PreCssRule<'a>> = Vec::new();
    let mut has_ctx_any = false;
    let mut ctx_disp_orders: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut has_lang_ctx = false;
    let mut has_active_rules = false;
    for rule in rules {
        let l_rank = layer_ranks[rule.layer_id];
        let mut pre_decls = Vec::new();
        for (idx, d) in rule.decls.iter().enumerate() {
            for (dest, norm, needs_pg, is_custom, is_var) in prenormalize_css_rule_decls(&d.prop, &d.value) {
                if (!is_custom && !is_var && norm == "revert-layer")
                    || (is_custom && (norm.to_ascii_lowercase().contains("revert-layer") || norm.contains('\\')))
                    || (is_var && (norm.to_ascii_lowercase().contains("revert-layer") || norm.contains('\\')))
                {
                    any_doc_revert_layer = true;
                }
                let (tier, l_key) = if d.important {
                    (3u8, max_layer_rank - l_rank)
                } else {
                    (1u8, l_rank)
                };
                pre_decls.push(PreCssDecl {
                    prop: dest, norm, tier, l_key, idx,
                    needs_parent_geom: needs_pg, is_custom, is_var,
                });
            }
        }
        if pre_decls.is_empty() {
            continue;
        }
        has_active_rules = true;
        let is_ctx = css_rule_is_context_dependent(rule);
        if is_ctx {
            has_ctx_any = true;
            if pre_decls.iter().any(|d| d.prop == "display") {
                ctx_disp_orders.insert(rule.order);
            }
            if !has_lang_ctx && css_rule_has_lang(rule) {
                has_lang_ctx = true;
            }
        }
        let entry = PreCssRule {
            steps: &rule.steps,
            weight: rule.weight,
            decls: pre_decls,
            order: rule.order,
            scope_chain: &rule.scope_chain,
            is_ctx,
        };
        if let Some(last_tag) = rule.steps.last().and_then(|s| s.tag.as_deref()) {
            rules_by_tag.entry(last_tag).or_default().push(entry);
        } else {
            universal_rules.push(entry);
        }
    }
    PreRulesBundle {
        rules_by_tag,
        universal_rules,
        has_active_rules,
        any_doc_revert_layer,
        has_ctx_any,
        ctx_disp_orders,
        has_lang_ctx,
    }
}

fn use_node_href_id(node: &XmlNode) -> Option<String> {
    let raw = svg_href_in(&node.attrs)?;
    link_fragment_id(raw)
}

#[allow(clippy::too_many_arguments)]
fn compute_differing_use_targets(
    dom: &[CssNode],
    target_nids: &HashMap<String, usize>,
    use_target_langs: &HashMap<String, Vec<Option<String>>>,
    use_nid_target: &HashMap<usize, String>,
    rules_by_tag: &HashMap<&str, Vec<PreCssRule<'_>>>,
    universal_rules: &[PreCssRule<'_>],
    ctx_disp_orders: &std::collections::HashSet<usize>,
    light_ctx_matches: &[Vec<(usize, usize)>],
    has_lang_ctx: bool,
) -> HashMap<usize, u8> {
    let mut marks: HashMap<usize, u8> = HashMap::new();
    let mut budget: isize = (2 * dom.len()).max(64) as isize;
    let ctx_has_display = !ctx_disp_orders.is_empty();
    let mut sorted_targets: Vec<(&str, usize)> = target_nids.iter().map(|(k, &v)| (k.as_str(), v)).collect();
    sorted_targets.sort_unstable_by_key(|&(_, nid)| nid);

    let mut lang_marked: std::collections::HashSet<usize> = std::collections::HashSet::new();
    if has_lang_ctx {
        let xml_lang_key = ("http://www.w3.org/XML/1998/namespace".to_string(), "lang".to_string());
        let plain_lang_key = (String::new(), "lang".to_string());
        let mut lang_queue: Vec<usize> = Vec::new();
        for &(tid, t_nid) in &sorted_targets {
            let parent_lang = dom[t_nid].parent.and_then(|p| dom[p].lang.as_deref());
            if use_target_langs.get(tid).is_some_and(|ls| ls.iter().any(|ul| ul.as_deref() != parent_lang)) {
                marks.insert(t_nid, if ctx_has_display { 2 } else { 1 });
                lang_marked.insert(t_nid);
                lang_queue.push(t_nid);
            }
        }
        let mut lang_visited: std::collections::HashSet<usize> = std::collections::HashSet::new();
        while let Some(root_t_nid) = lang_queue.pop() {
            let mut desc_st: Vec<usize> = vec![root_t_nid];
            while let Some(cur_nid) = desc_st.pop() {
                if !lang_visited.insert(cur_nid) {
                    continue;
                }
                let cur_attrs = &dom[cur_nid].attrs;
                if cur_attrs.contains_key(&xml_lang_key) || cur_attrs.contains_key(&plain_lang_key) {
                    continue;
                }
                if let Some(inner_tid) = use_nid_target.get(&cur_nid)
                    && let Some(&inner_nid) = target_nids.get(inner_tid.as_str())
                    && lang_marked.insert(inner_nid)
                {
                    marks.insert(inner_nid, if ctx_has_display { 2 } else { 1 });
                    lang_queue.push(inner_nid);
                }
                for &ch_nid in dom[cur_nid].children.iter().rev() {
                    desc_st.push(ch_nid);
                }
            }
        }
    }

    for &(_tid, t_nid) in &sorted_targets {
        if lang_marked.contains(&t_nid) {
            continue;
        }
        let mut sub_orig: Vec<usize> = Vec::new();
        let mut mini_dom: Vec<CssNode> = Vec::new();
        let mut st: Vec<(usize, Option<usize>)> = vec![(t_nid, None)];
        let mut over_budget = false;
        while let Some((orig_nid, mini_parent)) = st.pop() {
            budget -= 1;
            if budget < 0 {
                over_budget = true;
                break;
            }
            let src = &dom[orig_nid];
            let s_nid = mini_dom.len();
            sub_orig.push(orig_nid);
            if let Some(mp) = mini_parent {
                mini_dom[mp].children.push(s_nid);
                mini_dom.push(CssNode {
                    tag: src.tag.clone(),
                    ns: src.ns.clone(),
                    id: src.id.clone(),
                    classes: src.classes.clone(),
                    attrs: src.attrs.clone(),
                    parent: Some(mp),
                    children: Vec::new(),
                    child_index: src.child_index,
                    type_index: src.type_index,
                    type_count: src.type_count,
                    has_non_empty_text: src.has_non_empty_text,
                    lang: src.lang.clone(),
                    is_shadow: true,
                });
            } else {
                mini_dom.push(CssNode {
                    tag: src.tag.clone(),
                    ns: src.ns.clone(),
                    id: src.id.clone(),
                    classes: src.classes.clone(),
                    attrs: src.attrs.clone(),
                    parent: None,
                    children: Vec::new(),
                    child_index: 0,
                    type_index: 0,
                    type_count: 1,
                    has_non_empty_text: src.has_non_empty_text,
                    lang: src.lang.clone(),
                    is_shadow: true,
                });
            }
            for &ch_nid in src.children.iter().rev() {
                st.push((ch_nid, Some(s_nid)));
            }
        }
        if over_budget {
            marks.insert(t_nid, if ctx_has_display { 2 } else { 1 });
            continue;
        }
        let mut mini_cache = CssMatchCache::default();
        for (s_nid, &orig_nid) in sub_orig.iter().enumerate() {
            let tag = mini_dom[s_nid].tag.as_str();
            let tag_slice: &[PreCssRule<'_>] = rules_by_tag.get(tag).map_or(&[], Vec::as_slice);
            let mut shadow_m: Vec<(usize, usize)> = Vec::new();
            for bucket in [tag_slice, universal_rules] {
                for rule in bucket {
                    if !rule.is_ctx {
                        continue;
                    }
                    if !rule.scope_chain.is_empty() {
                        let Some(prox) = css_match_scoped_rule(rule.steps, rule.scope_chain, &mini_dom, s_nid, &mut mini_cache) else {
                            continue;
                        };
                        shadow_m.push((rule.order, 1_000_000_000usize.saturating_sub(prox)));
                    } else if css_selects_dom(rule.steps, &mini_dom, s_nid, None, &mut mini_cache, None) {
                        shadow_m.push((rule.order, 0));
                    }
                }
            }
            let light_m = &light_ctx_matches[orig_nid];
            if shadow_m != *light_m {
                let mut flag = 1u8;
                if s_nid == 0 && !ctx_disp_orders.is_empty() {
                    let shadow_set: std::collections::HashSet<(usize, usize)> = shadow_m.iter().copied().collect();
                    let light_set: std::collections::HashSet<(usize, usize)> = light_m.iter().copied().collect();
                    if shadow_set.symmetric_difference(&light_set).any(|(r, _)| ctx_disp_orders.contains(r)) {
                        flag = 2;
                    }
                }
                marks.insert(t_nid, flag);
                break;
            }
        }
    }
    marks
}

fn apply_use_vars_marks(root: &mut XmlNode, marks: &HashMap<usize, u8>) {
    let mut stack: Vec<&mut XmlNode> = vec![root];
    let mut nid = 0usize;
    while let Some(node) = stack.pop() {
        if let Some(&flag) = marks.get(&nid) {
            if flag == 2 {
                node.attrs.insert(CSS_USE_VARS_ATTR.to_string(), "d".to_string());
            } else {
                node.attrs.entry(CSS_USE_VARS_ATTR.to_string()).or_insert_with(|| "1".to_string());
            }
        }
        nid += 1;
        for ch in node.children.iter_mut().rev() {
            stack.push(ch);
        }
    }
}

fn apply_css(
    root: &mut XmlNode,
    rules: Vec<CssRule>,
    layer_ranks: Vec<usize>,
    prop_defs: HashMap<String, CssPropertyDef>,
    record_use_vars: bool,
) -> Option<CssUseContext> {
    enum Step {
        Enter(XmlNode),
        Exit,
    }

    let mut has_use = false;
    let mut used_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    if record_use_vars {
        let mut scan: Vec<&XmlNode> = vec![root];
        while let Some(n) = scan.pop() {
            if strip_ns(&n.tag) == "use" {
                has_use = true;
                if let Some(tid) = use_node_href_id(n) {
                    used_ids.insert(tid);
                }
            }
            scan.extend(n.children.iter());
        }
    }

    let props = PropLookup::new(&prop_defs);
    let max_layer_rank = layer_ranks.first().copied().unwrap_or(0);
    let pre = build_pre_rules(&rules, &layer_ranks, max_layer_rank);
    let has_ctx_rules = !used_ids.is_empty() && pre.has_ctx_any;
    let dom = if pre.has_active_rules { build_css_dom(root) } else { Vec::new() };
    let mut css_cache = CssMatchCache::default();
    let mut dom_cursor = 0usize;
    let (mut root_vw, mut root_vh) = foreign::root_viewport_size(&root.attrs, 16.0);
    let mut root_font = 16.0;
    let empty_geom: HashMap<String, String> = HashMap::new();
    let empty_custom: Option<std::rc::Rc<CustomEnv>> = None;
    let mut geom_stack: Vec<HashMap<String, String>> = Vec::new();
    let mut font_stack: Vec<f64> = Vec::new();
    let mut custom_stack: Vec<Option<std::rc::Rc<CustomEnv>>> = Vec::new();
    let mut use_records: Vec<CssUseNodeData> = Vec::new();
    let mut use_envs: Vec<CssUseEnv> = Vec::new();
    let mut orig_snapshots: Vec<CssOrigSnapshot> = Vec::new();
    let mut light_ctx_matches: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut target_nids: HashMap<String, usize> = HashMap::new();
    let mut use_target_langs: HashMap<String, Vec<Option<String>>> = HashMap::new();
    let mut use_nid_target: HashMap<usize, String> = HashMap::new();

    let owned = std::mem::replace(
        root,
        XmlNode { tag: String::new(), attrs: HashMap::new(), children: Vec::new(), text: String::new() },
    );
    let mut out_stack: Vec<XmlNode> = Vec::new();
    let mut work: Vec<Step> = vec![Step::Enter(owned)];

    while let Some(step) = work.pop() {
        match step {
            Step::Enter(mut node) => {
                let outermost = out_stack.is_empty();
                let nid = dom_cursor;
                if !dom.is_empty() {
                    dom_cursor += 1;
                }
                node.attrs.remove(CSS_USE_ORIG_ATTR);
                let orig_oid = if has_ctx_rules && !outermost {
                    let d = &dom[nid];
                    let own_lang = d.attrs
                        .get(&("http://www.w3.org/XML/1998/namespace".to_string(), "lang".to_string()))
                        .or_else(|| d.attrs.get(&(String::new(), "lang".to_string())))
                        .cloned();
                    let oid = orig_snapshots.len();
                    orig_snapshots.push(CssOrigSnapshot {
                        tag: d.tag.clone(),
                        ns: d.ns.clone(),
                        id: d.id.clone(),
                        classes: d.classes.clone(),
                        css_attrs: d.attrs.clone(),
                        own_lang,
                        has_non_empty_text: d.has_non_empty_text,
                        attrs: node.attrs.clone(),
                    });
                    if let Some(el_id) = d.id.as_ref()
                        && used_ids.contains(el_id)
                    {
                        target_nids.entry(el_id.clone()).or_insert(nid);
                    }
                    Some(oid)
                } else {
                    None
                };
                if has_ctx_rules && pre.has_lang_ctx && strip_ns(&node.tag) == "use"
                    && let Some(tid) = use_node_href_id(&node)
                {
                    let ul = dom.get(nid).and_then(|d| d.lang.clone());
                    use_target_langs.entry(tid.clone()).or_default().push(ul);
                    use_nid_target.insert(nid, tid);
                }
                let parent_geom = geom_stack.last().unwrap_or(&empty_geom);
                let parent_font = font_stack.last().copied().unwrap_or(16.0);
                let parent_custom = custom_stack.last().unwrap_or(&empty_custom);
                let mut ctx_m: Vec<(usize, usize)> = Vec::new();
                let (my_geom, my_font, my_custom) = apply_css_node(
                    &mut node,
                    &pre.rules_by_tag,
                    &pre.universal_rules,
                    pre.has_active_rules,
                    max_layer_rank,
                    pre.any_doc_revert_layer,
                    &props,
                    &dom,
                    nid,
                    &mut css_cache,
                    outermost,
                    parent_geom,
                    parent_font,
                    parent_custom,
                    &mut root_font,
                    &mut root_vw,
                    &mut root_vh,
                    has_use,
                    &mut use_records,
                    &mut use_envs,
                    None,
                    None,
                    if has_ctx_rules { Some(&mut ctx_m) } else { None },
                );
                if has_ctx_rules {
                    light_ctx_matches.push(ctx_m);
                }
                if let Some(oid) = orig_oid {
                    node.attrs.insert(CSS_USE_ORIG_ATTR.to_string(), oid.to_string());
                }
                geom_stack.push(my_geom);
                font_stack.push(my_font);
                custom_stack.push(my_custom);
                let children = std::mem::take(&mut node.children);
                out_stack.push(node);
                work.push(Step::Exit);
                for child in children.into_iter().rev() {
                    work.push(Step::Enter(child));
                }
            }
            Step::Exit => {
                geom_stack.pop();
                font_stack.pop();
                custom_stack.pop();
                let finished = out_stack.pop().unwrap();
                if let Some(parent) = out_stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    *root = finished;
                    break;
                }
            }
        }
    }

    if has_ctx_rules && !target_nids.is_empty() {
        let marks = compute_differing_use_targets(
            &dom,
            &target_nids,
            &use_target_langs,
            &use_nid_target,
            &pre.rules_by_tag,
            &pre.universal_rules,
            &pre.ctx_disp_orders,
            &light_ctx_matches,
            pre.has_lang_ctx,
        );
        if !marks.is_empty() {
            apply_use_vars_marks(root, &marks);
        }
    }

    let any_doc_revert_layer = pre.any_doc_revert_layer;
    drop(pre);
    drop(props);
    if has_use && (!use_records.is_empty() || has_ctx_rules) {
        Some(CssUseContext {
            prop_defs,
            max_layer_rank,
            root_font,
            root_vw,
            root_vh,
            records: use_records,
            use_envs,
            has_ctx_rules,
            any_doc_revert_layer,
            rules: if has_ctx_rules { rules } else { Vec::new() },
            layer_ranks: if has_ctx_rules { layer_ranks } else { Vec::new() },
            orig_snapshots,
        })
    } else {
        if has_use && !use_envs.is_empty() {
            strip_css_use_env_attrs(root);
        }
        None
    }
}

fn build_shadow_css_dom(
    shadow_root: &XmlNode,
    orig_snapshots: &[CssOrigSnapshot],
    init_lang: Option<&str>,
) -> Vec<CssNode> {
    let mut dom: Vec<CssNode> = Vec::new();
    let mut stack: Vec<(&XmlNode, Option<usize>, Option<String>)> =
        vec![(shadow_root, None, init_lang.map(str::to_string))];
    while let Some((node, parent_id, inh_lang)) = stack.pop() {
        let snap = node.attrs.get(CSS_USE_ORIG_ATTR)
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|oid| orig_snapshots.get(oid));
        let (local, ns, id, classes, attrs, own_lang, has_text) = if let Some(sp) = snap {
            (
                sp.tag.clone(),
                sp.ns.clone(),
                sp.id.clone(),
                sp.classes.clone(),
                sp.css_attrs.clone(),
                sp.own_lang.clone(),
                sp.has_non_empty_text,
            )
        } else {
            let loc = strip_ns(&node.tag).to_string();
            (loc, String::new(), None, Vec::new(), HashMap::new(), None, !node.text.is_empty())
        };
        let lang = own_lang.or(inh_lang);
        let is_nested_use = node.attrs.contains_key(foreign::OPENED);
        let nid = dom.len();
        let child_index = if let Some(pid) = parent_id {
            let idx = dom[pid].children.len();
            dom[pid].children.push(nid);
            idx
        } else {
            0
        };
        dom.push(CssNode {
            tag: local,
            ns,
            id,
            classes,
            attrs,
            parent: parent_id,
            children: Vec::new(),
            child_index,
            type_index: 0,
            type_count: 1,
            has_non_empty_text: has_text,
            lang: lang.clone(),
            is_shadow: true,
        });
        if !is_nested_use {
            for ch in node.children.iter().rev() {
                stack.push((ch, Some(nid), lang.clone()));
            }
        }
    }
    let dom_len = dom.len();
    for i in 0..dom_len {
        let kids = dom[i].children.clone();
        if !kids.is_empty() {
            let mut counts: HashMap<(String, String), usize> = HashMap::new();
            for &cid in &kids {
                let key = (dom[cid].ns.clone(), dom[cid].tag.clone());
                let idx_t = *counts.get(&key).unwrap_or(&0);
                dom[cid].type_index = idx_t;
                counts.insert(key, idx_t + 1);
            }
            for &cid in &kids {
                let key = (dom[cid].ns.clone(), dom[cid].tag.clone());
                dom[cid].type_count = counts[&key];
            }
        }
    }
    dom
}

#[allow(clippy::too_many_arguments)]
fn reapply_shadow_root(
    shadow_root: &mut XmlNode,
    use_custom: &Option<std::rc::Rc<CustomEnv>>,
    use_font: f64,
    use_geom: &HashMap<String, String>,
    use_lang: Option<&str>,
    rules_by_tag: &HashMap<&str, Vec<PreCssRule<'_>>>,
    universal_rules: &[PreCssRule<'_>],
    has_active_rules: bool,
    props: &PropLookup<'_>,
    ctx: &CssUseContext,
) {
    enum SStep {
        Enter(XmlNode),
        Exit,
    }
    let sdom = build_shadow_css_dom(shadow_root, &ctx.orig_snapshots, use_lang);
    let mut scache = CssMatchCache::default();
    let mut dom_cursor = 0usize;
    let mut geom_stack: Vec<HashMap<String, String>> = vec![use_geom.clone()];
    let mut font_stack: Vec<f64> = vec![use_font];
    let mut custom_stack: Vec<Option<std::rc::Rc<CustomEnv>>> = vec![use_custom.clone()];
    let mut dummy_records: Vec<CssUseNodeData> = Vec::new();
    let mut dummy_envs: Vec<CssUseEnv> = Vec::new();
    let mut root_font = ctx.root_font;
    let mut root_vw = ctx.root_vw;
    let mut root_vh = ctx.root_vh;

    let owned = std::mem::replace(
        shadow_root,
        XmlNode { tag: String::new(), attrs: HashMap::new(), children: Vec::new(), text: String::new() },
    );
    let mut out_stack: Vec<XmlNode> = Vec::new();
    let mut work: Vec<SStep> = vec![SStep::Enter(owned)];

    while let Some(step) = work.pop() {
        match step {
            SStep::Enter(mut node) => {
                let nid = dom_cursor;
                dom_cursor += 1;
                let is_opened_use = node.attrs.contains_key(foreign::OPENED);
                let oid = node.attrs.remove(CSS_USE_ORIG_ATTR).and_then(|s| s.parse::<usize>().ok());
                node.attrs.remove(CSS_USE_ENV_ATTR);
                node.attrs.remove(CSS_USE_DATA_ATTR);
                node.attrs.remove(CSS_USE_VARS_ATTR);
                let orig_tag = if let Some(sp) = oid.and_then(|i| ctx.orig_snapshots.get(i)) {
                    let soft_vp = node.attrs.get(foreign::SOFT_VP_CLIP).cloned();
                    let tp_tf = node.attrs.get(foreign::TEXTPATH_TRANSFORM_ATTR).cloned();
                    let tp_pl = node.attrs.get(foreign::TEXTPATH_PATH_LENGTH_ATTR).cloned();
                    let tp_path = (sp.tag == "textPath").then(|| node.attrs.get("path").cloned()).flatten();
                    let boxed_wh = ((sp.tag == "symbol" || sp.tag == "svg") && strip_ns(&node.tag) == "svg")
                        .then(|| (node.attrs.get("width").cloned(), node.attrs.get("height").cloned()));
                    node.attrs.clear();
                    for (k, v) in &sp.attrs {
                        if !matches!(k.as_str(), "id" | CSS_USE_ENV_ATTR | CSS_USE_DATA_ATTR | CSS_USE_VARS_ATTR | CSS_USE_ORIG_ATTR) {
                            node.attrs.insert(k.clone(), v.clone());
                        }
                    }
                    if is_opened_use {
                        node.attrs.insert(foreign::OPENED.to_string(), String::new());
                        for p in ["href", XLINK_HREF_ATTR, "width", "height"] {
                            node.attrs.remove(p);
                        }
                    }
                    if let Some(v) = soft_vp { node.attrs.insert(foreign::SOFT_VP_CLIP.to_string(), v); }
                    if let Some(v) = tp_tf { node.attrs.insert(foreign::TEXTPATH_TRANSFORM_ATTR.to_string(), v); }
                    if let Some(v) = tp_pl { node.attrs.insert(foreign::TEXTPATH_PATH_LENGTH_ATTR.to_string(), v); }
                    if let Some(v) = tp_path { node.attrs.insert("path".to_string(), v); }
                    if let Some((bw, bh)) = boxed_wh {
                        if let Some(w) = bw { node.attrs.insert("width".to_string(), w); }
                        if let Some(h) = bh { node.attrs.insert("height".to_string(), h); }
                    }
                    sp.tag.clone()
                } else {
                    strip_ns(&node.tag).to_string()
                };
                let geom_tag = if is_opened_use { "use".to_string() } else { strip_ns(&node.tag).to_string() };
                let parent_geom = geom_stack.last().unwrap();
                let parent_font = *font_stack.last().unwrap();
                let parent_custom = custom_stack.last().unwrap();
                let (my_geom, my_font, my_custom) = apply_css_node(
                    &mut node,
                    rules_by_tag,
                    universal_rules,
                    has_active_rules,
                    ctx.max_layer_rank,
                    ctx.any_doc_revert_layer,
                    props,
                    &sdom,
                    nid,
                    &mut scache,
                    false,
                    parent_geom,
                    parent_font,
                    parent_custom,
                    &mut root_font,
                    &mut root_vw,
                    &mut root_vh,
                    false,
                    &mut dummy_records,
                    &mut dummy_envs,
                    Some(&orig_tag),
                    Some(&geom_tag),
                    None,
                );
                if is_opened_use {
                    let next_lang = sdom.get(nid).and_then(|d| d.lang.as_deref());
                    for ch in &mut node.children {
                        reapply_shadow_root(
                            ch, &my_custom, my_font, &my_geom, next_lang,
                            rules_by_tag, universal_rules, has_active_rules, props, ctx,
                        );
                    }
                    geom_stack.push(my_geom);
                    font_stack.push(my_font);
                    custom_stack.push(my_custom);
                    out_stack.push(node);
                    work.push(SStep::Exit);
                } else {
                    geom_stack.push(my_geom);
                    font_stack.push(my_font);
                    custom_stack.push(my_custom);
                    let children = std::mem::take(&mut node.children);
                    out_stack.push(node);
                    work.push(SStep::Exit);
                    for child in children.into_iter().rev() {
                        work.push(SStep::Enter(child));
                    }
                }
            }
            SStep::Exit => {
                geom_stack.pop();
                font_stack.pop();
                custom_stack.pop();
                let finished = out_stack.pop().unwrap();
                if let Some(parent) = out_stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    *shadow_root = finished;
                    return;
                }
            }
        }
    }
}

/// Re-resolve custom properties and `var(...)` inside opened `<use>` shadow
/// subtrees using each `<use>` element's own inherited custom property
/// environment (Row 777), and re-match context-dependent stylesheet selectors
/// inside each `<use>` shadow tree as a standalone tree (Row 790).
pub(super) fn reapply_css_vars_in_opened_uses(root: &mut XmlNode, ctx: &CssUseContext) {
    let props = PropLookup::new(&ctx.prop_defs);
    if ctx.has_ctx_rules {
        let pre = build_pre_rules(&ctx.rules, &ctx.layer_ranks, ctx.max_layer_rank);
        let mut scan: Vec<&mut XmlNode> = vec![root];
        while let Some(node) = scan.pop() {
            let env_id = node.attrs.remove(CSS_USE_ENV_ATTR).and_then(|s| s.parse::<usize>().ok());
            node.attrs.remove(CSS_USE_DATA_ATTR);
            node.attrs.remove(CSS_USE_VARS_ATTR);
            node.attrs.remove(CSS_USE_ORIG_ATTR);
            if node.attrs.contains_key(foreign::OPENED)
                && let Some(eid) = env_id
                && let Some(ue) = ctx.use_envs.get(eid)
            {
                for ch in &mut node.children {
                    reapply_shadow_root(
                        ch, &ue.custom, ue.font, &ue.geom, ue.lang.as_deref(),
                        &pre.rules_by_tag, &pre.universal_rules, pre.has_active_rules, &props, ctx,
                    );
                }
            } else {
                for ch in node.children.iter_mut().rev() {
                    scan.push(ch);
                }
            }
        }
        return;
    }

    enum Step {
        Enter(XmlNode),
        Exit(bool),
    }

    let mut geom_stack: Vec<HashMap<String, String>> = Vec::new();
    let mut font_stack: Vec<f64> = Vec::new();
    let mut custom_stack: Vec<Option<std::rc::Rc<CustomEnv>>> = Vec::new();

    let owned = std::mem::replace(
        root,
        XmlNode { tag: String::new(), attrs: HashMap::new(), children: Vec::new(), text: String::new() },
    );
    let mut out_stack: Vec<XmlNode> = Vec::new();
    let mut work: Vec<Step> = vec![Step::Enter(owned)];

    while let Some(step) = work.pop() {
        match step {
            Step::Enter(mut node) => {
                let env_id = node.attrs.remove(CSS_USE_ENV_ATTR).and_then(|s| s.parse::<usize>().ok());
                let data_id = node.attrs.remove(CSS_USE_DATA_ATTR).and_then(|s| s.parse::<usize>().ok());
                node.attrs.remove(CSS_USE_VARS_ATTR);
                node.attrs.remove(CSS_USE_ORIG_ATTR);

                let pushed = if custom_stack.is_empty() {
                    if node.attrs.contains_key(foreign::OPENED)
                        && let Some(eid) = env_id
                        && let Some(ue) = ctx.use_envs.get(eid)
                    {
                        geom_stack.push(ue.geom.clone());
                        font_stack.push(ue.font);
                        custom_stack.push(ue.custom.clone());
                        true
                    } else {
                        false
                    }
                } else {
                    let parent_geom = geom_stack.last().unwrap();
                    let parent_font = *font_stack.last().unwrap();
                    let parent_custom = custom_stack.last().unwrap();
                    let tag = strip_ns(&node.tag).to_string();
                    let geom_tag = if node.attrs.contains_key(foreign::OPENED) { "use" } else { tag.as_str() };

                    let rec = data_id.and_then(|rid| ctx.records.get(rid));
                    let mut own_resolved: Option<HashMap<String, Option<std::rc::Rc<str>>>> = rec.and_then(|r| {
                        if !r.rl_custom.is_empty() {
                            Some(css_eval_rolling(&r.rl_custom, ctx.max_layer_rank, parent_custom, &props))
                        } else if !r.custom_names.is_empty() {
                            let raw_vals = r.custom_vals.iter().map(String::as_str).collect();
                            Some(css_eval_custom_props(&r.custom_names, raw_vals, parent_custom, &props, None))
                        } else {
                            None
                        }
                    });

                    let lookup_my_custom = |name: &str, own_r: &Option<HashMap<String, Option<std::rc::Rc<str>>>>| -> Option<std::rc::Rc<str>> {
                        if let Some(own) = own_r && let Some(v) = own.get(name) {
                            return v.clone();
                        }
                        props.inherited_or_initial(parent_custom.as_deref(), name)
                    };

                    // A property that may roll back asks its attribute itself, so the same attribute
                    // among the pending ones is not asked again. `font-size` first: the lengths of
                    // the others go by it.
                    let rolled: &[(String, Option<String>, Vec<CssCand>)] = rec.map_or(&[], |r| &r.rl_std);
                    let pending: Vec<&(String, String)> = rec
                        .into_iter()
                        .flat_map(|r| &r.pending_vars)
                        .filter(|(dest, _)| rolled.iter().all(|(prop, ..)| prop != dest))
                        .collect();
                    for item in rolled.iter().filter(|(prop, ..)| prop == "font-size") {
                        let get_custom = |nm: &str| lookup_my_custom(nm, &own_resolved);
                        if let Some(value) =
                            css_rolled_in_copy(&mut node, item, ctx.max_layer_rank, &get_custom, parent_geom)
                        {
                            node.attrs.insert("font-size".to_string(), value);
                        }
                    }
                    for (dest, raw_v) in pending.iter().filter(|(dest, _)| dest == "font-size") {
                        let final_val = css_resolve_var_std(dest, raw_v, &|nm| lookup_my_custom(nm, &own_resolved), parent_geom);
                        node.attrs.insert(dest.clone(), final_val);
                    }

                    let my_font = if let Some(raw) = node.attrs.get("font-size").map(String::as_str) {
                        let low = trim_svg_ws(raw).to_ascii_lowercase();
                        if matches!(low.as_str(), "inherit" | "unset" | "revert") {
                            parent_font
                        } else {
                            foreign::font_size_vp(raw, parent_font, ctx.root_font, ctx.root_vw, ctx.root_vh)
                                .unwrap_or(parent_font)
                        }
                    } else {
                        parent_font
                    };

                    if !props.prop_defs.is_empty() && let Some(ref mut own) = own_resolved {
                        for (cname, slot) in own.iter_mut() {
                            if let Some(ref cval) = *slot
                                && let Some(pdef) = props.prop_defs.get(cname.as_str())
                                && let Some(abs) = css_absolutize_registered_length(
                                    cval, &pdef.syntax, my_font, ctx.root_font, ctx.root_vw, ctx.root_vh,
                                )
                            {
                                *slot = Some(std::rc::Rc::<str>::from(abs));
                            }
                        }
                    }

                    let handed_down = |prop: &str, value: &str| -> String {
                        let low = value.to_ascii_lowercase();
                        if prop != "d" && low != "auto" && (low.contains("em") || low.contains("ex") || low.contains("ch")) {
                            let non_neg = matches!(prop, "width" | "height" | "r" | "rx" | "ry");
                            if let Some(px) = foreign::length_vp(
                                value, f64::NAN, my_font, ctx.root_font, ctx.root_vw, ctx.root_vh, non_neg,
                            ) {
                                return px.to_string();
                            }
                        }
                        value.to_string()
                    };

                    let mut my_geom: HashMap<String, String> = HashMap::new();
                    for &gprop in GEOMETRY_PROPERTIES {
                        if css_geometry_applies(geom_tag, gprop, false) || (geom_tag == "svg" && matches!(gprop, "x" | "y")) {
                            if let Some(v) = node.attrs.get(gprop) {
                                my_geom.insert(gprop.to_string(), handed_down(gprop, v));
                            }
                        }
                    }

                    let get_custom = |nm: &str| lookup_my_custom(nm, &own_resolved);
                    for item in rolled.iter().filter(|(prop, ..)| prop != "font-size") {
                        let Some(value) =
                            css_rolled_in_copy(&mut node, item, ctx.max_layer_rank, &get_custom, parent_geom)
                        else {
                            continue;
                        };
                        if GEOMETRY_PROPERTIES.contains(&item.0.as_str()) {
                            my_geom.insert(item.0.clone(), handed_down(&item.0, &value));
                        }
                        css_write_prop_attr(&mut node, geom_tag, false, item.0.clone(), value);
                    }
                    for (dest, raw_v) in pending.iter().filter(|(dest, _)| dest != "font-size") {
                        let final_val = css_resolve_var_std(dest, raw_v, &get_custom, parent_geom);
                        if GEOMETRY_PROPERTIES.contains(&dest.as_str()) {
                            my_geom.insert(dest.clone(), handed_down(dest, &final_val));
                        }
                        css_write_prop_attr(&mut node, geom_tag, false, dest.clone(), final_val);
                    }

                    for p in ["display", "visibility", "mix-blend-mode"] {
                        if let Some(v) = node.attrs.get_mut(p) { v.make_ascii_lowercase(); }
                    }

                    let my_custom = if node.children.is_empty() {
                        parent_custom.clone()
                    } else {
                        css_push_custom_env(parent_custom, own_resolved, &props)
                    };
                    geom_stack.push(my_geom);
                    font_stack.push(my_font);
                    custom_stack.push(my_custom);
                    true
                };

                let children = std::mem::take(&mut node.children);
                out_stack.push(node);
                work.push(Step::Exit(pushed));
                for child in children.into_iter().rev() {
                    work.push(Step::Enter(child));
                }
            }
            Step::Exit(pushed) => {
                if pushed {
                    geom_stack.pop();
                    font_stack.pop();
                    custom_stack.pop();
                }
                let finished = out_stack.pop().unwrap();
                if let Some(parent) = out_stack.last_mut() {
                    parent.children.push(finished);
                } else {
                    *root = finished;
                    return;
                }
            }
        }
    }
}

/// Run the CSS cascade iteratively over the whole tree before flattening so
/// `class` rules are materialized before any deep container is opened.
fn apply_css_only(
    root: &mut XmlNode,
    record_use_vars: bool,
    has_external_import: Option<&mut bool>,
) -> Option<CssUseContext> {
    let (root_vw, root_vh) = foreign::root_viewport_size(&root.attrs, 16.0);
    let mut layers = CssLayerTree::new();
    let mut rules = Vec::new();
    let mut prop_defs_raw: Vec<(String, CssPropertyDef, usize, usize)> = Vec::new();
    let mut import_state = CssImportState {
        depth: 0,
        count: 0,
        bytes: 0,
        has_external: false,
    };
    let mut order = 0usize;
    {
        let mut sheets = Vec::new();
        collect_style_sheets(root, root_vw, root_vh, &mut sheets);
        for (sheet, style_parent_nid) in sheets {
            if !trim_svg_ws(sheet).is_empty() {
                parse_stylesheet_into(
                    sheet, &mut rules, &mut order, &mut layers, &mut prop_defs_raw,
                    root_vw, root_vh, style_parent_nid, &mut import_state,
                );
            }
        }
    }
    if let Some(flag) = has_external_import {
        *flag = import_state.has_external;
    }
    let layer_ranks = layers.compute_ranks();
    let mut prop_defs: HashMap<String, CssPropertyDef> = HashMap::new();
    if !prop_defs_raw.is_empty() {
        let mut best: HashMap<String, (usize, usize)> = HashMap::new();
        for (pname, pdef, lid, p_order) in prop_defs_raw {
            let pkey = (layer_ranks[lid], p_order);
            if best.get(&pname).is_none_or(|&prev| pkey > prev) {
                best.insert(pname.clone(), pkey);
                prop_defs.insert(pname, pdef);
            }
        }
    }
    apply_css(root, rules, layer_ranks, prop_defs, record_use_vars)
}

pub fn svg_to_document(svg: &str) -> Document {
    try_svg_to_document(svg).unwrap_or_default()
}

/// [`svg_to_document`], but `None` when the input is not parseable XML.
///
/// ⛔ THE DISTINCTION EXISTS BECAUSE A LOADER THAT CANNOT MAKE IT PRESENTS A
/// BLANK CANVAS AT SUCCESS. `parse_xml` is private and its `None` was being
/// swallowed one line later, so a native shell handed a truncated or non-XML
/// file would have opened an empty document and reported OK — the same
/// silent-success class the paint seam refuses at every other step.
///
/// It does NOT validate SVG beyond well-formedness: a well-formed XML file with
/// no drawable content legitimately yields an empty `Document`, and saying
/// otherwise would refuse real blank drawings.
pub fn try_svg_to_document(svg: &str) -> Option<Document> {
    try_svg_to_document_with_sheet(svg, false).map(|(doc, _)| doc)
}

fn try_svg_to_document_with_sheet(
    svg: &str,
    capture_sheet: bool,
) -> Option<(Document, Option<crate::document::artboard::Artboard>)> {
    let mut root = parse_xml(svg)?;
    let use_css_ctx = apply_css_only(&mut root, true, None);
    let old_jas = is_old_jas_svg(&root);
    set_aside_undrawn(&mut root);
    let defer_flatten = use_css_ctx.as_ref().is_some_and(|c| c.has_ctx_rules);
    if !defer_flatten {
        flatten_deep_groups(&mut root);
    }
    let _miter = DefaultMiterScope::enter(if old_jas { 10.0 } else { 4.0 });
    let root_unit = root_user_unit_pt(&root);
    let _unit = UserUnitScope::enter(root_unit);
    let sheet = if capture_sheet { root_sheet(&root) } else { None };
    foreign::settle(&mut root, root_unit, use_css_ctx.as_ref());
    // Row 574: `<use>` expansion during `foreign::settle` can compose shallow
    // definitions into >64 nested groups; flatten a second time (fast no-op
    // when depth <= 64).
    flatten_deep_groups(&mut root);
    let _gradients = StdGradientScope::enter(&root);
    let _masks = SvgMasksScope::enter(&root);
    let artboards = parse_artboards(&root);
    let artboard_options = parse_artboard_options(&root);
    let (document_setup, print_preferences) = parse_jas_print_blocks(&root);
    let mut layers: Vec<Element> = Vec::new();
    // Symbols (master store, SYMBOLS.md §5 / Fork S3): <defs> children parse
    // into doc.symbols (NOT into layers), so masters are never painted in
    // document order. Each <defs> child is its normal element (carrying its
    // id); instances ride the existing <use href="#id"> path in the layers.
    let mut symbols: Vec<Element> = Vec::new();
    // How many layers there were when the last of them was made, here, round an
    // element that had none.
    let mut wrapped_at = None;
    for child in &root.children {
        // Skip Inkscape's namedview block — it carries artboard
        // (page) metadata which has been pulled out above by
        // parse_artboards. parse_element returns None for it
        // anyway; this short-circuit just makes the intent explicit.
        if strip_ns(&child.tag) == "namedview" {
            continue;
        }
        // A <defs> block holds the master store: its element children become
        // doc.symbols, never layers.
        if strip_ns(&child.tag) == "defs" {
            for def in &child.children {
                // A master is named by its id. What another program keeps in
                // `<defs>` without one nothing can draw.
                if let Some(master) = parse_element(def).filter(|m| m.common().id.is_some()) {
                    symbols.push(master);
                }
            }
            continue;
        }
        let elem = match parse_element(child) {
            Some(e) => e,
            None => continue,
        };
        match &elem {
            Element::Layer(_) => {
                layers.push(elem);
            }
            Element::Group(g) if strip_ns(&child.tag) == "g" => {
                // Promote top-level <g> groups to layers (a synthetic Group
                // wrapping a standalone element that carries both clip-path
                // and mask stays a Group inside the default layer).
                layers.push(Element::Layer(LayerElem {
                    children: g.children.clone(),
                    common: g.common.clone(),
                    isolated_blending: g.isolated_blending,
                    knockout_group: g.knockout_group,
                    // A Group carries no colour; a promoted layer has none.
                    color: None,
                }));
            }
            _ => {
                // Wrap standalone elements in a default layer, those in a row
                // in one. A promoted group is not one: an element after it is
                // not in it, and wears none of its transform or opacity.
                if wrapped_at != Some(layers.len()) {
                    wrapped_at = Some(layers.len() + 1);
                    layers.push(Element::Layer(LayerElem {
                        children: vec![Rc::new(elem)],
                        common: CommonProps::default(),
                        isolated_blending: false,
                        knockout_group: false,
                        color: None,
                    }));
                } else if let Some(Element::Layer(le)) = layers.last_mut() {
                    le.children.push(Rc::new(elem));
                }
            }
        }
    }
    // The root's own opacity is over the drawing as one picture: on its one
    // layer, or on a layer round them all.
    let root_opacity = parse_opacity(&root).clamp(0.0, 1.0);
    if root_opacity < 1.0 {
        if let [Element::Layer(only)] = layers.as_mut_slice() {
            only.common.opacity *= root_opacity;
        } else if !layers.is_empty() {
            layers = vec![Element::Layer(LayerElem {
                children: layers.into_iter().map(Rc::new).collect(),
                common: CommonProps { opacity: root_opacity, ..CommonProps::default() },
                isolated_blending: false,
                knockout_group: false,
                color: None,
            })];
        }
    }
    // SVG has no artboards concept. Parsed SVG documents produce
    // an empty artboards list; native loaders enforce the
    // at-least-one invariant at app load time. See
    // ARTBOARDS.md §At-least-one-artboard invariant for the
    // load-time repair contract.
    if layers.is_empty() {
        let mut d = Document::default();
        d.symbols = symbols;
        d.artboards = artboards;
        d.artboard_options = artboard_options;
        d.document_setup = document_setup;
        d.print_preferences = print_preferences;
        // Some(...): a well-formed SVG with no drawable layers is an EMPTY
        // drawing, not a parse failure. Only `parse_xml` returning None is a
        // failure, and it is handled at the top.
        return Some((d, sheet));
    }
    let doc = Document {
        layers,
        symbols,
        selected_layer: 0,
        selection: Vec::new(),
        artboards,
        artboard_options,
        document_setup,
        print_preferences,
    };
    // Opacity normalization, then enforce the unique-id invariant
    // (first-pre-order-wins) so the live-reference index never collides.
    Some((dedupe_element_ids(&normalize_document(&doc)), sheet))
}

/// Parse <inkscape:page> children of any top-level
/// <sodipodi:namedview> block into Artboard structs. Per the
/// document_to_svg side, x/y/width/height are stored in px and
/// converted back to internal pt units here. Returns an empty
/// vec when no namedview / pages are present — callers (the open
/// path in clipboard.rs, session restore in session.rs) repair
/// the at-least-one-artboard invariant separately.
/// The document a person gets when they OPEN a drawing: [`svg_to_document`],
/// then, if the file declares no pages of its own, the sheet its root states
/// ([`root_sheet`]), then the at-least-one-artboard invariant (ARTBOARDS.md).
///
/// It is a separate entry point, not a change to the codec, on purpose: the
/// codec stays a faithful read of the file (the shared cross-language corpus
/// pins that no page appears where the file names none). Opening a file for a
/// person is where a stated paper size should become the page they print on,
/// and where a Letter default used to be invented instead.
pub fn open_svg_document(svg: &str) -> Document {
    if let Some((mut doc, sheet)) = try_svg_to_document_with_sheet(svg, true) {
        finalize_open_pages(&mut doc, sheet);
        doc
    } else {
        let mut doc = Document::default();
        finalize_open_pages(&mut doc, None);
        doc
    }
}

/// [`open_svg_document`] for a caller that must REFUSE a file it cannot read
/// (the native shell's `jas_load_svg`): `None` where [`try_svg_to_document`]
/// refuses, else the opened document with its pages. Until 2026-10-15 that
/// export read the codec alone, so every drawing opened on WinUI had NO
/// artboard and its Artboards panel drew no rows (flask STATUS § 313).
pub fn try_open_svg_document(svg: &str) -> Option<Document> {
    let (mut doc, sheet) = try_svg_to_document_with_sheet(svg, true)?;
    finalize_open_pages(&mut doc, sheet);
    Some(doc)
}

/// What File > Open does with a file's text: the document, with its pages, or,
/// for text that is not well-formed XML, the parameters of
/// `workspace/dialogs/open_refused_notice.yaml`. A refused file opens NO canvas:
/// an empty one under the file's own name looks like the drawing, and saving it
/// would put an empty drawing in its place.
pub fn open_svg_or_refuse(svg: &str, filename: &str) -> Result<Document, serde_json::Map<String, serde_json::Value>> {
    try_open_svg_document(svg)
        .ok_or_else(|| serde_json::Map::from_iter([("filename".to_string(), filename.into())]))
}

/// The pages a person gets on open: the root's stated sheet when the file
/// declares none, then the at-least-one-artboard invariant (ARTBOARDS.md).
fn finalize_open_pages(doc: &mut Document, sheet: Option<crate::document::artboard::Artboard>) {
    if doc.artboards.is_empty() {
        doc.artboards.extend(sheet);
    }
    crate::document::artboard::ensure_artboards_invariant(&mut doc.artboards, None);
}

const UNREAD_ORDER: &[&str] = &[
    "image",
    "clip_path",
    "mask",
    "filter",
    "pattern",
    "marker",
    "foreign_object",
    "animation",
    "deep_groups",
    "external_stylesheet",
];

fn unread_extract_url_id(val: &str) -> Option<String> {
    let trimmed = trim_svg_ws(val);
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let idx = lower.find("url(")?;
    if let Some((_, raw_url, _)) = split_paint_url(&trimmed[idx..]) {
        return link_fragment_id(&raw_url);
    }
    let rest = &trimmed[idx + 4..];
    let end = rest.find(')')?;
    let inner = trim_svg_ws(trim_svg_ws(&rest[..end]).trim_matches(|c| c == '"' || c == '\''));
    link_fragment_id(inner)
}

fn unread_has_url(val: Option<&str>) -> bool {
    let Some(v) = val else { return false };
    let low = trim_svg_ws(v).to_ascii_lowercase();
    !low.is_empty() && low != "none" && low.contains("url(")
}

fn unread_collect_defs<'a>(
    root: &'a XmlNode,
    pattern_ids: &mut std::collections::HashSet<&'a str>,
    by_id: &mut std::collections::HashMap<&'a str, &'a XmlNode>,
) -> usize {
    let mut stack = vec![root];
    let mut count = 0usize;
    while let Some(node) = stack.pop() {
        count += 1;
        if let Some(id) = node.attrs.get("id").map(|s| s.as_str()).filter(|s| !s.is_empty()) {
            by_id.insert(id, node);
            if strip_ns(&node.tag) == "pattern" {
                pattern_ids.insert(id);
            }
        }
        for child in node.children.iter().rev() {
            stack.push(child);
        }
    }
    count
}

fn unread_scan_iterative<'a>(
    root: &'a XmlNode,
    total_nodes: usize,
    pattern_ids: &std::collections::HashSet<&'a str>,
    by_id: &std::collections::HashMap<&'a str, &'a XmlNode>,
    found: &mut std::collections::HashSet<&'static str>,
) -> usize {
    let max_visits = total_nodes.saturating_mul(10).max(64);
    let mut visited_refs = std::collections::HashSet::new();
    let mut worklist: Vec<(&'a XmlNode, bool)> = vec![(root, false)];
    let mut visits = 0usize;

    while let Some((node, in_use_target)) = worklist.pop() {
        visits += 1;
        if visits > max_visits {
            break;
        }
        let tag = strip_ns(&node.tag);
        if !in_use_target
            && matches!(
                tag,
                "defs" | "clipPath" | "mask" | "filter" | "pattern" | "marker"
                    | "metadata" | "title" | "desc" | "style" | "script" | "namedview" | "symbol"
            )
        {
            continue;
        }
        match tag {
            "image" => { found.insert("image"); }
            "foreignObject" | "video" | "audio" => { found.insert("foreign_object"); }
            "animate" | "animateTransform" | "animateMotion" | "set" => { found.insert("animation"); }
            _ => {}
        }

        if unread_has_url(node.attrs.get("filter").map(|s| s.as_str())) {
            found.insert("filter");
        }
        for mk in ["marker", "marker-start", "marker-mid", "marker-end"] {
            if unread_has_url(node.attrs.get(mk).map(|s| s.as_str())) {
                found.insert("marker");
            }
        }
        for pk in ["fill", "stroke"] {
            if let Some(val) = node.attrs.get(pk) {
                if let Some(uid) = unread_extract_url_id(val) {
                    if pattern_ids.contains(uid.as_str()) {
                        found.insert("pattern");
                    }
                }
            }
        }

        for child in node.children.iter().rev() {
            worklist.push((child, false));
        }
        if tag == "use" {
            if let Some(tid) = svg_href_in(&node.attrs).and_then(link_fragment_id) {
                if let Some((&key, &target)) = by_id.get_key_value(tid.as_str()) {
                    if visited_refs.insert(key) {
                        worklist.push((target, true));
                    }
                }
            }
        }
    }
    visits
}

fn svg_unread_parts_counted(svg: &str) -> (Vec<&'static str>, usize, usize) {
    let Some(mut root) = parse_xml(svg) else {
        return (Vec::new(), 0, 0);
    };
    let mut has_external_import = false;
    let _ = apply_css_only(&mut root, false, Some(&mut has_external_import));
    let flat = flatten_deep_groups(&mut root);

    let mut pattern_ids = std::collections::HashSet::new();
    let mut by_id = std::collections::HashMap::new();
    let total_nodes = unread_collect_defs(&root, &mut pattern_ids, &mut by_id);

    let mut found = std::collections::HashSet::new();
    if has_external_import {
        found.insert("external_stylesheet");
    }
    if flat.flattened {
        found.insert("deep_groups");
    }
    if flat.dropped_clip {
        found.insert("clip_path");
    }
    if flat.dropped_mask {
        found.insert("mask");
    }
    if flat.dropped_filter {
        found.insert("filter");
    }
    let visits = unread_scan_iterative(&root, total_nodes, &pattern_ids, &by_id, &mut found);

    let parts = UNREAD_ORDER.iter().copied().filter(|k| found.contains(k)).collect();
    (parts, visits, total_nodes)
}

/// Return canonical unread feature keys actually used in the SVG drawing
/// (row 552, first half). Unused definitions inside `<defs>` are ignored.
/// Mirrors Swift `svgUnreadParts` and Python `svg_unread_parts`.
pub fn svg_unread_parts(svg: &str) -> Vec<&'static str> {
    svg_unread_parts_counted(svg).0
}

/// Parameters for `workspace/dialogs/open_unread_notice.yaml` when opening
/// `svg`, or `None` when nothing in the drawing was left out. `can_overwrite`
/// is true where File > Save overwrites the opened file on disk, and false
/// where saving makes a new file (the web downloads one).
pub fn svg_unread_notice_params(
    svg: &str,
    can_overwrite: bool,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let parts = svg_unread_parts(svg);
    if parts.is_empty() {
        return None;
    }
    let mut params = serde_json::Map::new();
    for &k in UNREAD_ORDER {
        params.insert(k.to_string(), serde_json::Value::Bool(parts.contains(&k)));
    }
    params.insert("can_overwrite".to_string(), serde_json::Value::Bool(can_overwrite));
    Some(params)
}

/// The page a file states on its root when it declares none of its own: the
/// `viewBox` window when there is one (at paper size, since [`pt`] already
/// carries the root's unit), else the root's absolute `width`/`height` at the
/// origin. `None` when the root states no size, so an unsized file keeps the
/// document's own default.
fn root_sheet(root: &XmlNode) -> Option<crate::document::artboard::Artboard> {
    use crate::document::artboard::{generate_artboard_id, Artboard};
    let (x, y, w, h) = if let Some(vb) = root.attrs.get("viewBox").and_then(|v| parse_view_box(v)) {
        (pt(vb[0]), pt(vb[1]), pt(vb[2]), pt(vb[3]))
    } else {
        // No viewBox: user units are px, so the size converts px -> pt.
        let root_font = root_font_px(root);
        let w = root_length_px(root.attrs.get("width")?, root_font)?;
        let h = root_length_px(root.attrs.get("height")?, root_font)?;
        (0.0, 0.0, w * PX_TO_PT, h * PX_TO_PT)
    };
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let mut ab = Artboard::default_with_id(generate_artboard_id(None));
    ab.x = x;
    ab.y = y;
    ab.width = w;
    ab.height = h;
    Some(ab)
}

/// What an artboard says that a page of Inkscape's does not, only where it is
/// not the default.
fn artboard_attrs(ab: &crate::document::artboard::Artboard) -> String {
    let mut s = String::new();
    if ab.fill != crate::document::artboard::ArtboardFill::Transparent {
        s += &format!(" jas:fill=\"{}\"", escape_xml(&ab.fill.as_canonical()));
    }
    for (on, name) in [(ab.show_center_mark, "center-mark"), (ab.show_cross_hairs, "cross-hairs"), (ab.show_video_safe_areas, "video-safe-areas")] {
        if on { s += &format!(" jas:{name}=\"true\""); }
    }
    if ab.video_ruler_pixel_aspect_ratio != 1.0 {
        s += &format!(" jas:video-ruler-pixel-aspect-ratio=\"{}\"", fmt(ab.video_ruler_pixel_aspect_ratio));
    }
    s
}

/// The two switches all the artboards share, both on until turned off.
fn artboard_options_attrs(o: &crate::document::artboard::ArtboardOptions) -> String {
    let mut s = String::new();
    if !o.fade_region_outside_artboard { s += " jas:fade-region-outside-artboard=\"false\""; }
    if !o.update_while_dragging { s += " jas:update-while-dragging=\"false\""; }
    s
}

fn parse_artboard_options(root: &XmlNode) -> crate::document::artboard::ArtboardOptions {
    let view = root.children.iter().find(|c| strip_ns(&c.tag) == "namedview");
    let on = |name: &str| view.is_none_or(|v| get_s(v, name, "") != "false");
    crate::document::artboard::ArtboardOptions {
        fade_region_outside_artboard: on("jas:fade-region-outside-artboard"),
        update_while_dragging: on("jas:update-while-dragging"),
    }
}

fn parse_artboards(root: &XmlNode) -> Vec<crate::document::artboard::Artboard> {
    use crate::document::artboard::{Artboard, ArtboardFill};
    let mut out = Vec::new();
    for child in &root.children {
        if strip_ns(&child.tag) != "namedview" { continue; }
        for page in &child.children {
            if strip_ns(&page.tag) != "page" { continue; }
            // inkscape:label carries the user-visible name; fall
            // back to the id if absent (older Inkscape files
            // sometimes omit the label).
            let label = page.attrs.get("inkscape:label")
                .or_else(|| page.attrs.get("label"))
                .cloned()
                .unwrap_or_default();
            let id = page.attrs.get("id").cloned().unwrap_or_default();
            let name = if label.is_empty() { id.clone() } else { label };
            out.push(Artboard {
                id,
                name,
                x: pt(get_f(page, "x", 0.0)),
                y: pt(get_f(page, "y", 0.0)),
                width: pt(get_f(page, "width", 0.0)),
                height: pt(get_f(page, "height", 0.0)),
                fill: page.attrs.get("jas:fill").map_or(ArtboardFill::Transparent, |f| ArtboardFill::from_canonical(f)),
                show_center_mark: get_s(page, "jas:center-mark", "") == "true",
                show_cross_hairs: get_s(page, "jas:cross-hairs", "") == "true",
                show_video_safe_areas: get_s(page, "jas:video-safe-areas", "") == "true",
                video_ruler_pixel_aspect_ratio: get_f(page, "jas:video-ruler-pixel-aspect-ratio", 1.0),
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// DocumentSetup + PrintPreferences serialization (PRINT.md §Phase 2)
//
// These live as <jas:document-setup> and <jas:print-preferences>
// children of the <sodipodi:namedview> block. Bleed values are stored
// as raw point values (no px conversion) to keep the on-disk numbers
// intelligible and stable across viewports — they're print-domain
// quantities, not canvas geometry.
// ---------------------------------------------------------------------------

fn bool_str(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

fn parse_bool(s: &str, default: bool) -> bool {
    match s {
        "true" | "1" | "yes" => true,
        "false" | "0" | "no" => false,
        _ => default,
    }
}

fn get_attr<'a>(node: &'a XmlNode, name: &str) -> Option<&'a str> {
    // Try the bare name first; fall back to a `jas:`-prefixed
    // variant for files written by namespace-aware writers.
    node.attrs.get(name).map(String::as_str)
        .or_else(|| node.attrs.get(&format!("jas:{}", name)).map(String::as_str))
}

fn document_setup_to_xml(
    s: &crate::document::document_setup::DocumentSetup,
    indent: &str,
) -> String {
    use crate::document::print_preferences::flattener_preset_str;
    format!(
        "{indent}<jas:document-setup bleed-top=\"{bt}\" bleed-right=\"{br}\" bleed-bottom=\"{bb}\" bleed-left=\"{bl}\" bleed-uniform=\"{bu}\" show-images-outline=\"{sio}\" highlight-substituted-glyphs=\"{hsg}\" grid-size=\"{gs}\" grid-color=\"{gc}\" paper-color=\"{pc}\" simulate-colored-paper=\"{scp}\" transparency-flattener-preset=\"{tfp}\" discard-white-overprint=\"{dwo}\"{page}/>",
        indent = indent,
        bt = fmt(s.bleed_top), br = fmt(s.bleed_right),
        bb = fmt(s.bleed_bottom), bl = fmt(s.bleed_left),
        bu = bool_str(s.bleed_uniform),
        sio = bool_str(s.show_images_outline),
        hsg = bool_str(s.highlight_substituted_glyphs),
        gs = fmt(s.grid_size),
        gc = escape_xml(&s.grid_color),
        pc = escape_xml(&s.paper_color),
        scp = bool_str(s.simulate_colored_paper),
        tfp = flattener_preset_str(&s.transparency_flattener_preset),
        dwo = bool_str(s.discard_white_overprint),
        // The page flags (row 192 A1) are written only when true, so every
        // document written before they existed keeps its bytes.
        page = format!("{}{}",
            if s.page_isolated_blending { " page-isolated-blending=\"true\"" } else { "" },
            if s.page_knockout_group { " page-knockout-group=\"true\"" } else { "" }),
    )
}

fn parse_document_setup(
    node: &XmlNode,
) -> crate::document::document_setup::DocumentSetup {
    use crate::document::document_setup::DocumentSetup;
    let d = DocumentSetup::default();
    DocumentSetup {
        bleed_top: get_attr(node, "bleed-top")
            .and_then(parse_svg_number).unwrap_or(d.bleed_top),
        bleed_right: get_attr(node, "bleed-right")
            .and_then(parse_svg_number).unwrap_or(d.bleed_right),
        bleed_bottom: get_attr(node, "bleed-bottom")
            .and_then(parse_svg_number).unwrap_or(d.bleed_bottom),
        bleed_left: get_attr(node, "bleed-left")
            .and_then(parse_svg_number).unwrap_or(d.bleed_left),
        bleed_uniform: get_attr(node, "bleed-uniform")
            .map(|s| parse_bool(s, d.bleed_uniform)).unwrap_or(d.bleed_uniform),
        show_images_outline: get_attr(node, "show-images-outline")
            .map(|s| parse_bool(s, d.show_images_outline)).unwrap_or(d.show_images_outline),
        highlight_substituted_glyphs: get_attr(node, "highlight-substituted-glyphs")
            .map(|s| parse_bool(s, d.highlight_substituted_glyphs)).unwrap_or(d.highlight_substituted_glyphs),
        grid_size: get_attr(node, "grid-size")
            .and_then(parse_svg_number).unwrap_or(d.grid_size),
        grid_color: get_attr(node, "grid-color")
            .map(str::to_string).unwrap_or(d.grid_color),
        paper_color: get_attr(node, "paper-color")
            .map(str::to_string).unwrap_or(d.paper_color),
        simulate_colored_paper: get_attr(node, "simulate-colored-paper")
            .map(|s| parse_bool(s, d.simulate_colored_paper))
            .unwrap_or(d.simulate_colored_paper),
        transparency_flattener_preset: get_attr(node, "transparency-flattener-preset")
            .and_then(crate::document::print_preferences::flattener_preset_from)
            .unwrap_or(d.transparency_flattener_preset),
        discard_white_overprint: get_attr(node, "discard-white-overprint")
            .map(|s| parse_bool(s, d.discard_white_overprint))
            .unwrap_or(d.discard_white_overprint),
        page_isolated_blending: get_attr(node, "page-isolated-blending")
            .map(|s| parse_bool(s, d.page_isolated_blending))
            .unwrap_or(d.page_isolated_blending),
        page_knockout_group: get_attr(node, "page-knockout-group")
            .map(|s| parse_bool(s, d.page_knockout_group))
            .unwrap_or(d.page_knockout_group),
    }
}

fn marks_and_bleed_to_xml(
    m: &crate::document::print_preferences::MarksAndBleed,
    indent: &str,
) -> String {
    use crate::document::print_preferences::printer_mark_type_str;
    format!(
        "{indent}<jas:marks-and-bleed all-printer-marks=\"{apm}\" trim-marks=\"{tm}\" registration-marks=\"{rm}\" color-bars=\"{cb}\" page-information=\"{pi}\" printer-mark-type=\"{pmt}\" trim-mark-weight=\"{tmw}\" mark-offset=\"{mo}\" use-document-bleed=\"{udb}\" bleed-top=\"{bt}\" bleed-right=\"{br}\" bleed-bottom=\"{bb}\" bleed-left=\"{bl}\"/>",
        indent = indent,
        apm = bool_str(m.all_printer_marks),
        tm = bool_str(m.trim_marks),
        rm = bool_str(m.registration_marks),
        cb = bool_str(m.color_bars),
        pi = bool_str(m.page_information),
        pmt = printer_mark_type_str(&m.printer_mark_type),
        tmw = fmt(m.trim_mark_weight),
        mo = fmt(m.mark_offset),
        udb = bool_str(m.use_document_bleed),
        bt = fmt(m.bleed_top), br = fmt(m.bleed_right),
        bb = fmt(m.bleed_bottom), bl = fmt(m.bleed_left),
    )
}

fn parse_marks_and_bleed(
    node: &XmlNode,
) -> crate::document::print_preferences::MarksAndBleed {
    use crate::document::print_preferences::{MarksAndBleed, printer_mark_type_from};
    let d = MarksAndBleed::default();
    MarksAndBleed {
        all_printer_marks: get_attr(node, "all-printer-marks")
            .map(|s| parse_bool(s, d.all_printer_marks)).unwrap_or(d.all_printer_marks),
        trim_marks: get_attr(node, "trim-marks")
            .map(|s| parse_bool(s, d.trim_marks)).unwrap_or(d.trim_marks),
        registration_marks: get_attr(node, "registration-marks")
            .map(|s| parse_bool(s, d.registration_marks)).unwrap_or(d.registration_marks),
        color_bars: get_attr(node, "color-bars")
            .map(|s| parse_bool(s, d.color_bars)).unwrap_or(d.color_bars),
        page_information: get_attr(node, "page-information")
            .map(|s| parse_bool(s, d.page_information)).unwrap_or(d.page_information),
        printer_mark_type: get_attr(node, "printer-mark-type")
            .and_then(printer_mark_type_from).unwrap_or(d.printer_mark_type),
        trim_mark_weight: get_attr(node, "trim-mark-weight")
            .and_then(parse_svg_number).unwrap_or(d.trim_mark_weight),
        mark_offset: get_attr(node, "mark-offset")
            .and_then(parse_svg_number).unwrap_or(d.mark_offset),
        use_document_bleed: get_attr(node, "use-document-bleed")
            .map(|s| parse_bool(s, d.use_document_bleed)).unwrap_or(d.use_document_bleed),
        bleed_top: get_attr(node, "bleed-top")
            .and_then(parse_svg_number).unwrap_or(d.bleed_top),
        bleed_right: get_attr(node, "bleed-right")
            .and_then(parse_svg_number).unwrap_or(d.bleed_right),
        bleed_bottom: get_attr(node, "bleed-bottom")
            .and_then(parse_svg_number).unwrap_or(d.bleed_bottom),
        bleed_left: get_attr(node, "bleed-left")
            .and_then(parse_svg_number).unwrap_or(d.bleed_left),
    }
}

fn ink_override_to_xml(
    ink: &crate::document::print_preferences::InkOverride,
    indent: &str,
) -> String {
    use crate::document::print_preferences::dot_shape_str;
    format!(
        "{indent}<jas:ink name=\"{name}\" print=\"{p}\" frequency=\"{f}\" angle=\"{a}\" dot-shape=\"{ds}\"/>",
        indent = indent,
        name = escape_xml(&ink.name),
        p = bool_str(ink.print),
        f = fmt(ink.frequency),
        a = fmt(ink.angle),
        ds = dot_shape_str(&ink.dot_shape),
    )
}

fn advanced_to_xml(
    a: &crate::document::print_preferences::Advanced,
    indent: &str,
) -> String {
    use crate::document::print_preferences::flattener_preset_str;
    format!(
        "{indent}<jas:advanced print-as-bitmap=\"{pab}\" overprint-flattener-preset=\"{ofp}\"/>",
        indent = indent,
        pab = bool_str(a.print_as_bitmap),
        ofp = flattener_preset_str(&a.overprint_flattener_preset),
    )
}

fn parse_advanced(
    node: &XmlNode,
) -> crate::document::print_preferences::Advanced {
    use crate::document::print_preferences::*;
    let d = Advanced::default();
    Advanced {
        print_as_bitmap: get_attr(node, "print-as-bitmap")
            .map(|s| parse_bool(s, d.print_as_bitmap)).unwrap_or(d.print_as_bitmap),
        overprint_flattener_preset: get_attr(node, "overprint-flattener-preset")
            .and_then(flattener_preset_from).unwrap_or(d.overprint_flattener_preset),
    }
}

fn color_management_to_xml(
    c: &crate::document::print_preferences::ColorManagement,
    indent: &str,
) -> String {
    use crate::document::print_preferences::*;
    format!(
        "{indent}<jas:color-management document-profile=\"{dp}\" color-handling=\"{ch}\" printer-profile=\"{pp}\" rendering-intent=\"{ri}\" preserve-rgb-numbers=\"{prn}\"/>",
        indent = indent,
        dp = escape_xml(&c.document_profile),
        ch = color_handling_str(&c.color_handling),
        pp = escape_xml(&c.printer_profile),
        ri = rendering_intent_str(&c.rendering_intent),
        prn = bool_str(c.preserve_rgb_numbers),
    )
}

fn parse_color_management(
    node: &XmlNode,
) -> crate::document::print_preferences::ColorManagement {
    use crate::document::print_preferences::*;
    let d = ColorManagement::default();
    ColorManagement {
        document_profile: get_attr(node, "document-profile")
            .map(str::to_string).unwrap_or(d.document_profile),
        color_handling: get_attr(node, "color-handling")
            .and_then(color_handling_from).unwrap_or(d.color_handling),
        printer_profile: get_attr(node, "printer-profile")
            .map(str::to_string).unwrap_or(d.printer_profile),
        rendering_intent: get_attr(node, "rendering-intent")
            .and_then(rendering_intent_from).unwrap_or(d.rendering_intent),
        preserve_rgb_numbers: get_attr(node, "preserve-rgb-numbers")
            .map(|s| parse_bool(s, d.preserve_rgb_numbers))
            .unwrap_or(d.preserve_rgb_numbers),
    }
}

fn graphics_to_xml(
    g: &crate::document::print_preferences::Graphics,
    indent: &str,
) -> String {
    use crate::document::print_preferences::*;
    format!(
        "{indent}<jas:graphics flatness=\"{fl}\" font-download=\"{fd}\" postscript-level=\"{pl}\" data-format=\"{df}\" compatible-gradient-printing=\"{cgp}\" raster-effects-resolution=\"{rer}\"/>",
        indent = indent,
        fl = fmt(g.flatness),
        fd = font_download_str(&g.font_download),
        pl = postscript_level_str(&g.postscript_level),
        df = data_format_str(&g.data_format),
        cgp = bool_str(g.compatible_gradient_printing),
        rer = fmt(g.raster_effects_resolution),
    )
}

fn parse_graphics(
    node: &XmlNode,
) -> crate::document::print_preferences::Graphics {
    use crate::document::print_preferences::*;
    let d = Graphics::default();
    Graphics {
        flatness: get_attr(node, "flatness")
            .and_then(parse_svg_number).unwrap_or(d.flatness),
        font_download: get_attr(node, "font-download")
            .and_then(font_download_from).unwrap_or(d.font_download),
        postscript_level: get_attr(node, "postscript-level")
            .and_then(postscript_level_from).unwrap_or(d.postscript_level),
        data_format: get_attr(node, "data-format")
            .and_then(data_format_from).unwrap_or(d.data_format),
        compatible_gradient_printing: get_attr(node, "compatible-gradient-printing")
            .map(|s| parse_bool(s, d.compatible_gradient_printing))
            .unwrap_or(d.compatible_gradient_printing),
        raster_effects_resolution: get_attr(node, "raster-effects-resolution")
            .and_then(parse_svg_number).unwrap_or(d.raster_effects_resolution),
    }
}

fn output_to_xml(
    o: &crate::document::print_preferences::Output,
    indent: &str,
) -> String {
    use crate::document::print_preferences::*;
    let inner = format!("{}  ", indent);
    let mut s = format!(
        "{indent}<jas:output mode=\"{m}\" emulsion=\"{e}\" image-polarity=\"{ip}\" printer-resolution=\"{pr}\" convert-spot-to-process=\"{csp}\" overprint-black=\"{ob}\">",
        indent = indent,
        m = output_mode_str(&o.mode),
        e = emulsion_str(&o.emulsion),
        ip = image_polarity_str(&o.image_polarity),
        pr = escape_xml(&o.printer_resolution),
        csp = bool_str(o.convert_spot_to_process),
        ob = bool_str(o.overprint_black),
    );
    for ink in &o.inks {
        s.push('\n');
        s.push_str(&ink_override_to_xml(ink, &inner));
    }
    s.push('\n');
    s.push_str(indent);
    s.push_str("</jas:output>");
    s
}

fn parse_ink_override(
    node: &XmlNode,
) -> crate::document::print_preferences::InkOverride {
    use crate::document::print_preferences::*;
    let d = InkOverride { name: String::new(), print: true, frequency: 75.0, angle: 45.0, dot_shape: DotShape::Round };
    InkOverride {
        name: get_attr(node, "name").map(str::to_string).unwrap_or(d.name),
        print: get_attr(node, "print")
            .map(|s| parse_bool(s, d.print)).unwrap_or(d.print),
        frequency: get_attr(node, "frequency")
            .and_then(parse_svg_number).unwrap_or(d.frequency),
        angle: get_attr(node, "angle")
            .and_then(parse_svg_number).unwrap_or(d.angle),
        dot_shape: get_attr(node, "dot-shape")
            .and_then(dot_shape_from).unwrap_or(d.dot_shape),
    }
}

fn parse_output(
    node: &XmlNode,
) -> crate::document::print_preferences::Output {
    use crate::document::print_preferences::*;
    let d = Output::default();
    let mut o = Output {
        mode: get_attr(node, "mode")
            .and_then(output_mode_from).unwrap_or(d.mode),
        emulsion: get_attr(node, "emulsion")
            .and_then(emulsion_from).unwrap_or(d.emulsion),
        image_polarity: get_attr(node, "image-polarity")
            .and_then(image_polarity_from).unwrap_or(d.image_polarity),
        printer_resolution: get_attr(node, "printer-resolution")
            .map(str::to_string).unwrap_or(d.printer_resolution),
        convert_spot_to_process: get_attr(node, "convert-spot-to-process")
            .map(|s| parse_bool(s, d.convert_spot_to_process))
            .unwrap_or(d.convert_spot_to_process),
        overprint_black: get_attr(node, "overprint-black")
            .map(|s| parse_bool(s, d.overprint_black))
            .unwrap_or(d.overprint_black),
        // Default to an empty list; populated below from <jas:ink>
        // children. Falls back to the CMYK defaults when no children
        // are present, so a missing <jas:output> in older files still
        // ends up with the standard four-row table.
        inks: Vec::new(),
    };
    for child in &node.children {
        if strip_ns(&child.tag) == "ink" {
            o.inks.push(parse_ink_override(child));
        }
    }
    if o.inks.is_empty() {
        o.inks = InkOverride::process_cmyk_defaults();
    }
    o
}

fn print_preferences_to_xml(
    p: &crate::document::print_preferences::PrintPreferences,
    indent: &str,
) -> String {
    use crate::document::print_preferences::*;
    let inner_indent = format!("{}  ", indent);
    let mut s = format!(
        "{indent}<jas:print-preferences preset-name=\"{pn}\" copies=\"{c}\" collate=\"{co}\" reverse-order=\"{ro}\" artboard-range-mode=\"{arm}\" artboard-range=\"{ar}\" ignore-artboards=\"{ia}\" skip-blank-artboards=\"{sba}\" media-size=\"{ms}\" media-width=\"{mw}\" media-height=\"{mh}\" orientation=\"{o}\" auto-rotate=\"{aro}\" transverse=\"{tv}\" print-layers=\"{pl}\" placement-x=\"{px}\" placement-y=\"{py}\" scaling-mode=\"{sm}\" custom-scale=\"{cs}\" tile-overlap-h=\"{toh}\" tile-overlap-v=\"{tov}\" tile-range=\"{tr}\"",
        indent = indent,
        pn = escape_xml(&p.preset_name),
        c = p.copies,
        co = bool_str(p.collate),
        ro = bool_str(p.reverse_order),
        arm = artboard_range_mode_str(&p.artboard_range_mode),
        ar = escape_xml(&p.artboard_range),
        ia = bool_str(p.ignore_artboards),
        sba = bool_str(p.skip_blank_artboards),
        ms = media_size_str(&p.media_size),
        mw = fmt(p.media_width), mh = fmt(p.media_height),
        o = orientation_str(&p.orientation),
        aro = bool_str(p.auto_rotate),
        tv = bool_str(p.transverse),
        pl = print_layers_str(&p.print_layers),
        px = fmt(p.placement_x), py = fmt(p.placement_y),
        sm = scaling_mode_str(&p.scaling_mode),
        cs = fmt(p.custom_scale),
        toh = fmt(p.tile_overlap_h), tov = fmt(p.tile_overlap_v),
        tr = escape_xml(&p.tile_range),
    );
    // printer-name is optional — emit only when set so the absent
    // case round-trips back to None instead of Some("").
    if let Some(name) = &p.printer_name {
        s.push_str(&format!(" printer-name=\"{}\"", escape_xml(name)));
    }
    s.push('>');
    s.push('\n');
    s.push_str(&marks_and_bleed_to_xml(&p.marks_and_bleed, &inner_indent));
    s.push('\n');
    s.push_str(&output_to_xml(&p.output, &inner_indent));
    s.push('\n');
    s.push_str(&graphics_to_xml(&p.graphics, &inner_indent));
    s.push('\n');
    s.push_str(&color_management_to_xml(&p.color_management, &inner_indent));
    s.push('\n');
    s.push_str(&advanced_to_xml(&p.advanced, &inner_indent));
    s.push('\n');
    s.push_str(indent);
    s.push_str("</jas:print-preferences>");
    s
}

fn parse_print_preferences(
    node: &XmlNode,
) -> crate::document::print_preferences::PrintPreferences {
    use crate::document::print_preferences::*;
    let d = PrintPreferences::default();
    let mut p = PrintPreferences {
        preset_name: get_attr(node, "preset-name")
            .map(str::to_string).unwrap_or(d.preset_name),
        printer_name: get_attr(node, "printer-name").map(str::to_string),
        copies: get_attr(node, "copies")
            // Integer print copy count (`u32`), not an SVG floating-point attribute.
            .and_then(|s| s.parse::<u32>().ok()).unwrap_or(d.copies),
        collate: get_attr(node, "collate")
            .map(|s| parse_bool(s, d.collate)).unwrap_or(d.collate),
        reverse_order: get_attr(node, "reverse-order")
            .map(|s| parse_bool(s, d.reverse_order)).unwrap_or(d.reverse_order),
        artboard_range_mode: get_attr(node, "artboard-range-mode")
            .and_then(artboard_range_mode_from).unwrap_or(d.artboard_range_mode),
        artboard_range: get_attr(node, "artboard-range")
            .map(str::to_string).unwrap_or(d.artboard_range),
        ignore_artboards: get_attr(node, "ignore-artboards")
            .map(|s| parse_bool(s, d.ignore_artboards)).unwrap_or(d.ignore_artboards),
        skip_blank_artboards: get_attr(node, "skip-blank-artboards")
            .map(|s| parse_bool(s, d.skip_blank_artboards)).unwrap_or(d.skip_blank_artboards),
        media_size: get_attr(node, "media-size")
            .and_then(media_size_from).unwrap_or(d.media_size),
        media_width: get_attr(node, "media-width")
            .and_then(parse_svg_number).unwrap_or(d.media_width),
        media_height: get_attr(node, "media-height")
            .and_then(parse_svg_number).unwrap_or(d.media_height),
        orientation: get_attr(node, "orientation")
            .and_then(orientation_from).unwrap_or(d.orientation),
        auto_rotate: get_attr(node, "auto-rotate")
            .map(|s| parse_bool(s, d.auto_rotate)).unwrap_or(d.auto_rotate),
        transverse: get_attr(node, "transverse")
            .map(|s| parse_bool(s, d.transverse)).unwrap_or(d.transverse),
        print_layers: get_attr(node, "print-layers")
            .and_then(print_layers_from).unwrap_or(d.print_layers),
        placement_x: get_attr(node, "placement-x")
            .and_then(parse_svg_number).unwrap_or(d.placement_x),
        placement_y: get_attr(node, "placement-y")
            .and_then(parse_svg_number).unwrap_or(d.placement_y),
        scaling_mode: get_attr(node, "scaling-mode")
            .and_then(scaling_mode_from).unwrap_or(d.scaling_mode),
        custom_scale: get_attr(node, "custom-scale")
            .and_then(parse_svg_number).unwrap_or(d.custom_scale),
        tile_overlap_h: get_attr(node, "tile-overlap-h")
            .and_then(parse_svg_number).unwrap_or(d.tile_overlap_h),
        tile_overlap_v: get_attr(node, "tile-overlap-v")
            .and_then(parse_svg_number).unwrap_or(d.tile_overlap_v),
        tile_range: get_attr(node, "tile-range")
            .map(str::to_string).unwrap_or(d.tile_range),
        marks_and_bleed: MarksAndBleed::default(),
        output: Output::default(),
        graphics: Graphics::default(),
        color_management: ColorManagement::default(),
        advanced: Advanced::default(),
    };
    for child in &node.children {
        match strip_ns(&child.tag) {
            "marks-and-bleed" => p.marks_and_bleed = parse_marks_and_bleed(child),
            "output" => p.output = parse_output(child),
            "graphics" => p.graphics = parse_graphics(child),
            "color-management" => p.color_management = parse_color_management(child),
            "advanced" => p.advanced = parse_advanced(child),
            _ => {}
        }
    }
    p
}

/// Walk the namedview block(s) for `<jas:document-setup>` and
/// `<jas:print-preferences>` children and return the parsed pair.
/// Missing children produce defaults — matching the writer's
/// "omit when default" behavior.
fn parse_jas_print_blocks(
    root: &XmlNode,
) -> (
    crate::document::document_setup::DocumentSetup,
    crate::document::print_preferences::PrintPreferences,
) {
    use crate::document::document_setup::DocumentSetup;
    use crate::document::print_preferences::PrintPreferences;
    let mut setup = DocumentSetup::default();
    let mut prefs = PrintPreferences::default();
    for child in &root.children {
        if strip_ns(&child.tag) != "namedview" { continue; }
        for sub in &child.children {
            match strip_ns(&sub.tag) {
                "document-setup" => setup = parse_document_setup(sub),
                "print-preferences" => prefs = parse_print_preferences(sub),
                _ => {}
            }
        }
    }
    (setup, prefs)
}

// ---------------------------------------------------------------------------
// Named colors (CSS Color 4, all 148 entries, sorted for binary search)
// ---------------------------------------------------------------------------

const NAMED_COLORS: &[(&str, (u8, u8, u8))] = &[
    ("aliceblue", (240, 248, 255)), ("antiquewhite", (250, 235, 215)), ("aqua", (0, 255, 255)),
    ("aquamarine", (127, 255, 212)), ("azure", (240, 255, 255)), ("beige", (245, 245, 220)),
    ("bisque", (255, 228, 196)), ("black", (0, 0, 0)), ("blanchedalmond", (255, 235, 205)),
    ("blue", (0, 0, 255)), ("blueviolet", (138, 43, 226)), ("brown", (165, 42, 42)),
    ("burlywood", (222, 184, 135)), ("cadetblue", (95, 158, 160)), ("chartreuse", (127, 255, 0)),
    ("chocolate", (210, 105, 30)), ("coral", (255, 127, 80)), ("cornflowerblue", (100, 149, 237)),
    ("cornsilk", (255, 248, 220)), ("crimson", (220, 20, 60)), ("cyan", (0, 255, 255)),
    ("darkblue", (0, 0, 139)), ("darkcyan", (0, 139, 139)), ("darkgoldenrod", (184, 134, 11)),
    ("darkgray", (169, 169, 169)), ("darkgreen", (0, 100, 0)), ("darkgrey", (169, 169, 169)),
    ("darkkhaki", (189, 183, 107)), ("darkmagenta", (139, 0, 139)),
    ("darkolivegreen", (85, 107, 47)), ("darkorange", (255, 140, 0)),
    ("darkorchid", (153, 50, 204)), ("darkred", (139, 0, 0)), ("darksalmon", (233, 150, 122)),
    ("darkseagreen", (143, 188, 143)), ("darkslateblue", (72, 61, 139)),
    ("darkslategray", (47, 79, 79)), ("darkslategrey", (47, 79, 79)),
    ("darkturquoise", (0, 206, 209)), ("darkviolet", (148, 0, 211)), ("deeppink", (255, 20, 147)),
    ("deepskyblue", (0, 191, 255)), ("dimgray", (105, 105, 105)), ("dimgrey", (105, 105, 105)),
    ("dodgerblue", (30, 144, 255)), ("firebrick", (178, 34, 34)), ("floralwhite", (255, 250, 240)),
    ("forestgreen", (34, 139, 34)), ("fuchsia", (255, 0, 255)), ("gainsboro", (220, 220, 220)),
    ("ghostwhite", (248, 248, 255)), ("gold", (255, 215, 0)), ("goldenrod", (218, 165, 32)),
    ("gray", (128, 128, 128)), ("green", (0, 128, 0)), ("greenyellow", (173, 255, 47)),
    ("grey", (128, 128, 128)), ("honeydew", (240, 255, 240)), ("hotpink", (255, 105, 180)),
    ("indianred", (205, 92, 92)), ("indigo", (75, 0, 130)), ("ivory", (255, 255, 240)),
    ("khaki", (240, 230, 140)), ("lavender", (230, 230, 250)), ("lavenderblush", (255, 240, 245)),
    ("lawngreen", (124, 252, 0)), ("lemonchiffon", (255, 250, 205)),
    ("lightblue", (173, 216, 230)), ("lightcoral", (240, 128, 128)),
    ("lightcyan", (224, 255, 255)), ("lightgoldenrodyellow", (250, 250, 210)),
    ("lightgray", (211, 211, 211)), ("lightgreen", (144, 238, 144)),
    ("lightgrey", (211, 211, 211)), ("lightpink", (255, 182, 193)),
    ("lightsalmon", (255, 160, 122)), ("lightseagreen", (32, 178, 170)),
    ("lightskyblue", (135, 206, 250)), ("lightslategray", (119, 136, 153)),
    ("lightslategrey", (119, 136, 153)), ("lightsteelblue", (176, 196, 222)),
    ("lightyellow", (255, 255, 224)), ("lime", (0, 255, 0)), ("limegreen", (50, 205, 50)),
    ("linen", (250, 240, 230)), ("magenta", (255, 0, 255)), ("maroon", (128, 0, 0)),
    ("mediumaquamarine", (102, 205, 170)), ("mediumblue", (0, 0, 205)),
    ("mediumorchid", (186, 85, 211)), ("mediumpurple", (147, 112, 219)),
    ("mediumseagreen", (60, 179, 113)), ("mediumslateblue", (123, 104, 238)),
    ("mediumspringgreen", (0, 250, 154)), ("mediumturquoise", (72, 209, 204)),
    ("mediumvioletred", (199, 21, 133)), ("midnightblue", (25, 25, 112)),
    ("mintcream", (245, 255, 250)), ("mistyrose", (255, 228, 225)), ("moccasin", (255, 228, 181)),
    ("navajowhite", (255, 222, 173)), ("navy", (0, 0, 128)), ("oldlace", (253, 245, 230)),
    ("olive", (128, 128, 0)), ("olivedrab", (107, 142, 35)), ("orange", (255, 165, 0)),
    ("orangered", (255, 69, 0)), ("orchid", (218, 112, 214)), ("palegoldenrod", (238, 232, 170)),
    ("palegreen", (152, 251, 152)), ("paleturquoise", (175, 238, 238)),
    ("palevioletred", (219, 112, 147)), ("papayawhip", (255, 239, 213)),
    ("peachpuff", (255, 218, 185)), ("peru", (205, 133, 63)), ("pink", (255, 192, 203)),
    ("plum", (221, 160, 221)), ("powderblue", (176, 224, 230)), ("purple", (128, 0, 128)),
    ("rebeccapurple", (102, 51, 153)), ("red", (255, 0, 0)), ("rosybrown", (188, 143, 143)),
    ("royalblue", (65, 105, 225)), ("saddlebrown", (139, 69, 19)), ("salmon", (250, 128, 114)),
    ("sandybrown", (244, 164, 96)), ("seagreen", (46, 139, 87)), ("seashell", (255, 245, 238)),
    ("sienna", (160, 82, 45)), ("silver", (192, 192, 192)), ("skyblue", (135, 206, 235)),
    ("slateblue", (106, 90, 205)), ("slategray", (112, 128, 144)), ("slategrey", (112, 128, 144)),
    ("snow", (255, 250, 250)), ("springgreen", (0, 255, 127)), ("steelblue", (70, 130, 180)),
    ("tan", (210, 180, 140)), ("teal", (0, 128, 128)), ("thistle", (216, 191, 216)),
    ("tomato", (255, 99, 71)), ("turquoise", (64, 224, 208)), ("violet", (238, 130, 238)),
    ("wheat", (245, 222, 179)), ("white", (255, 255, 255)), ("whitesmoke", (245, 245, 245)),
    ("yellow", (255, 255, 0)), ("yellowgreen", (154, 205, 50)),
];

fn lookup_named_color(name: &str) -> Option<(u8, u8, u8)> {
    NAMED_COLORS.binary_search_by_key(&name, |&(k, _)| k).ok().map(|i| NAMED_COLORS[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::element::*;

    /// The namespaces a document declares are the ones it USES, as JasSwift's
    /// writer declares them, and no element is followed by a blank line.
    /// Three shapes: a plain document (neither), a `jas:` attribute in the
    /// body (`jas` only), a namedview (both).
    #[test]
    fn a_document_declares_the_namespaces_it_uses_and_no_blank_lines() {
        const SODI: &str = "xmlns:sodipodi=";
        const JAS: &str = "xmlns:jas=";
        let rect = |x: f64| Element::Rect(RectElem {
            x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None, common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        });
        let mut plain = make_doc(vec![rect(0.0), rect(20.0)]);
        plain.artboards.clear();
        let svg = document_to_svg(&plain);
        assert!(!svg.contains(SODI) && !svg.contains(JAS), "{svg}");
        assert!(!svg.contains("\n\n"), "a blank line: {svg}");
        assert_eq!(svg.matches("<rect ").count(), 2, "{svg}");

        let mut stroke = Stroke::new(Color::rgb(0.0, 0.0, 0.0), 2.0);
        stroke.start_arrow = Arrowhead::SimpleArrow;
        let mut arrowed = make_doc(vec![Element::Line(LineElem {
            x1: 0.0, y1: 0.0, x2: 100.0, y2: 0.0, stroke: Some(stroke),
            width_points: vec![], common: CommonProps::default(), stroke_gradient: None,
        })]);
        arrowed.artboards.clear();
        let svg = document_to_svg(&arrowed);
        assert!(svg.contains(" jas:start-arrow=") && svg.contains(JAS) && !svg.contains(SODI), "{svg}");

        let paged = try_open_svg_document(&document_to_svg(&plain)).expect("opens");
        assert!(!paged.artboards.is_empty());
        let svg = document_to_svg(&paged);
        assert!(svg.contains("<sodipodi:namedview") && svg.contains(SODI) && svg.contains(JAS), "{svg}");
        assert!(!svg.contains("\n\n"), "a blank line: {svg}");
    }

    /// The shell's open (`jas_load_svg`) OPENS, it does not merely decode: a
    /// drawing that declares no page gets its root's sheet and at least one
    /// artboard, and a file the codec refuses is still refused (flask STATUS
    /// § 313: until 2026-10-15 WinUI opened every drawing with none).
    #[test]
    fn try_open_svg_document_has_pages_and_still_refuses() {
        let svg = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"),
            "/../test_fixtures/svg/complex_document.svg")).expect("fixture");
        assert!(try_svg_to_document(&svg).expect("decodes").artboards.is_empty(),
                "the control: the codec alone gives no page");
        let doc = try_open_svg_document(&svg).expect("opens");
        assert_eq!(doc.artboards.len(), 1, "opening gives the page");
        // Ids are minted per open, so compare the pages without them.
        let page = |a: &crate::document::artboard::Artboard| (a.name.clone(), a.x, a.y, a.width, a.height);
        assert_eq!(doc.artboards.iter().map(page).collect::<Vec<_>>(),
                   open_svg_document(&svg).artboards.iter().map(page).collect::<Vec<_>>(),
                   "the same pages as the app's open");
        assert!(try_open_svg_document("not xml at all").is_none(), "a bad file is still refused");
    }

    fn make_rect(x: f64, y: f64, w: f64, h: f64) -> Element {
        Element::Rect(RectElem {
            x, y, width: w, height: h, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })
    }

    fn make_line(x1: f64, y1: f64, x2: f64, y2: f64) -> Element {
        Element::Line(LineElem {
            x1, y1, x2, y2,
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            width_points: Vec::new(),
            common: CommonProps::default(),
                    stroke_gradient: None,
        })
    }

    fn make_circle(cx: f64, cy: f64, r: f64) -> Element {
        Element::Ellipse(EllipseElem {
            cx, cy, rx: r, ry: r,
            fill: Some(Fill::new(Color::rgb(0.0, 0.0, 1.0))),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })
    }

    fn make_doc(children: Vec<Element>) -> Document {
        Document {
            layers: vec![Element::Layer(LayerElem {
                children: children.into_iter().map(Rc::new).collect(),
                isolated_blending: false,
                knockout_group: false,
                common: CommonProps {
                    name: Some("Layer".to_string()),
                    ..Default::default()
                },
                color: None,
            })],
            selected_layer: 0,
            selection: vec![],
            ..Document::default()
        }
    }

    /// ⭐ I1b-1: a gradient survives SAVE (SVG) and reopen. The inputs are
    /// the two shapes a narrower wire form would lose: a FREEFORM gradient
    /// (standard SVG has no construct for its nodes) on the fill, and a stop
    /// whose colour is HSB and translucent (hex would flatten both) on the
    /// stroke. The survival fixture's saturated gradient is radial and rgb,
    /// so it cannot witness either.
    #[test]
    fn a_freeform_fill_and_an_hsb_stroke_stop_survive_the_svg_round_trip() {
        let mut hsb = Color::hsb(210.0, 0.5, 0.75);
        if let Color::Hsb { ref mut a, .. } = hsb { *a = 0.4 }
        let fill = Gradient {
            gtype: GradientType::Freeform,
            method: GradientMethod::Points,
            nodes: vec![
                GradientNode { x: 0.25, y: 0.5, color: Color::rgb(1.0, 0.5, 0.0), opacity: 80.0, spread: 30.0 },
                GradientNode { x: 0.75, y: 0.2, color: hsb, opacity: 100.0, spread: 10.0 },
            ],
            ..Gradient::default()
        };
        let stroke = Gradient {
            gtype: GradientType::Linear,
            angle: -30.0,
            aspect_ratio: 150.0,
            dither: true,
            stroke_sub_mode: StrokeSubMode::Across,
            stops: vec![
                GradientStop { color: hsb, opacity: 60.0, location: 0.0, midpoint_to_next: 35.0 },
                GradientStop { color: Color::BLACK, opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
            ],
            ..Gradient::default()
        };
        let mut rect = make_rect(10.0, 20.0, 30.0, 40.0);
        if let Element::Rect(r) = &mut rect {
            r.stroke = Some(Stroke::new(Color::BLACK, 2.0));
            r.fill_gradient = Some(Box::new(fill.clone()));
            r.stroke_gradient = Some(Box::new(stroke.clone()));
        }
        let svg = document_to_svg(&make_doc(vec![rect]));
        assert!(svg.contains("<rect jas:fill-gradient=\""), "the attribute sits after the tag name:\n{svg}");
        let back = svg_to_document(&svg);
        let Element::Layer(layer) = &back.layers[0] else { panic!("a layer") };
        let el = &layer.children[0];
        assert_eq!(el.fill_gradient(), Some(&fill), "the freeform fill came back equal");
        assert_eq!(el.stroke_gradient(), Some(&stroke), "the hsb stroke stop came back equal");
    }

    /// The colour a jas gradient paints at absolute position `x` along a
    /// LINEAR ramp at angle 0 on `bbox`, computed here from the painter's
    /// published geometry (ramp = centre ± half-diagonal), NOT by calling the
    /// importer's own helper: an oracle that shares the subject's code agrees
    /// by construction.
    fn jas_linear_r_at(g: &Gradient, bbox: (f64, f64, f64, f64), x: f64) -> f64 {
        let (bx, _, bw, bh) = bbox;
        let hd = (bw * bw + bh * bh).sqrt() / 2.0;
        let l = 50.0 * ((x - (bx + bw / 2.0)) / hd + 1.0);
        let r = |c: &Color| c.to_rgba().0;
        let st = &g.stops;
        if l <= st[0].location { return r(&st[0].color); }
        for w in st.windows(2) {
            if l <= w[1].location {
                let t = (l - w[0].location) / (w[1].location - w[0].location);
                return r(&w[0].color) + t * (r(&w[1].color) - r(&w[0].color));
            }
        }
        r(&st[st.len() - 1].color)
    }

    /// ⭐ I1b-2: a standard `<linearGradient>` in `<defs>`, referenced by
    /// `fill="url(#g)"`, imports as a jas gradient that PAINTS THE SAME RAMP:
    /// sampled at eleven points across the element, the red channel the jas
    /// gradient paints equals the one the SVG gradient paints there. The SVG
    /// vector runs edge to edge (objectBoundingBox), which is SHORTER than the
    /// jas ramp (the bbox diagonal), so a naive copy of the offsets would be
    /// visibly wrong. And the fallback colour after `url(#g)` is the element's
    /// own fill.
    /// One `<linearGradient>` filling shapes of the same size at different
    /// places imports as ONE gradient (flask STATUS §530): the remap's float
    /// noise (10.000000000000004 against 9.999999999999998) made two such
    /// shapes read as a mixed selection, whose edits then wrote the store's
    /// gradient over both. Imported stop locations are snapped.
    #[test]
    fn one_standard_gradient_on_same_sized_shapes_imports_as_one_gradient() {
        let rects: String = [(0.0, 0.0), (37.3, 11.1), (61.7, 52.9), (13.13, 70.07), (88.8, 3.3)].iter()
            .map(|(x, y)| format!(r#"<rect x="{x}" y="{y}" width="23.7" height="11.9" fill="url(#rb)"/>"#)).collect();
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 90" width="120" height="90">
          <defs><linearGradient id="rb" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stop-color="rgb(255,0,0)"/><stop offset="1" stop-color="rgb(0,0,255)"/>
          </linearGradient></defs><g>{rects}</g></svg>"##);
        let doc = svg_to_document(&svg);
        let mut gradients = Vec::new();
        for layer in &doc.layers {
            crate::geometry::element::for_each_paintable(layer, &mut |leaf| gradients.push(leaf.fill_gradient().cloned()));
        }
        assert_eq!(gradients.len(), 5);
        let first = gradients[0].clone().expect("a gradient");
        assert!(first.stops.len() >= 2);
        for (i, g) in gradients.iter().enumerate() {
            assert_eq!(g.as_ref(), Some(&first), "shape {i}'s gradient differs from shape 0's");
        }
    }

    #[test]
    fn a_standard_linear_gradient_imports_as_the_same_painted_ramp() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="96" height="96">
          <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stop-color="rgb(255,0,0)"/><stop offset="1" stop-color="rgb(0,0,255)"/>
          </linearGradient></defs>
          <g><rect x="0" y="0" width="96" height="48" fill="url(#g) rgb(0,255,0)"/></g></svg>"##;
        let doc = svg_to_document(svg);
        let Element::Layer(layer) = &doc.layers[0] else { panic!("a layer") };
        let el = &layer.children[0];
        let g = el.fill_gradient().expect("the url(#g) fill imports as a gradient");
        assert_eq!(g.gtype, GradientType::Linear);
        assert!(g.angle.abs() < 1e-9, "a left-to-right vector is angle 0: {}", g.angle);
        let Element::Rect(r) = &**el else { panic!("a rect") };
        assert_eq!(r.fill.as_ref().map(|f| f.color.to_rgba()), Some((0.0, 1.0, 0.0, 1.0)),
                   "the colour after url(#g) is the element's fill");
        let bbox = el.bounds();
        for k in 0..=10 {
            let t = k as f64 / 10.0;
            let x = bbox.0 + t * bbox.2;
            let want = 1.0 - t; // red falls linearly from the left edge to the right
            let got = jas_linear_r_at(g, bbox, x);
            assert!((got - want).abs() < 1e-9, "at t={t}: the jas ramp paints r={got}, the SVG ramp r={want}");
        }
    }

    /// I1b-2: the box a gradient is mapped onto is the one the PAINTER
    /// resolves it on, which for a Rect is its raw `(x, y, w, h)`, not its
    /// stroke-inflated `bounds()`. A stroked rect is the case that tells them
    /// apart; the unstroked arm above cannot.
    #[test]
    fn a_standard_linear_gradient_on_a_stroked_rect_maps_onto_the_painted_box() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="96" height="96">
          <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stop-color="rgb(255,0,0)"/><stop offset="1" stop-color="rgb(0,0,255)"/>
          </linearGradient></defs>
          <g><rect x="0" y="0" width="96" height="48" fill="url(#g)" stroke="black" stroke-width="16"/></g></svg>"##;
        let doc = svg_to_document(svg);
        let Element::Layer(layer) = &doc.layers[0] else { panic!("a layer") };
        let Element::Rect(r) = &*layer.children[0] else { panic!("a rect") };
        let g = r.fill_gradient.as_deref().expect("a gradient");
        let bbox = (r.x, r.y, r.width, r.height);
        for k in 0..=10 {
            let t = k as f64 / 10.0;
            let got = jas_linear_r_at(g, bbox, bbox.0 + t * bbox.2);
            assert!((got - (1.0 - t)).abs() < 1e-9, "at t={t}: r={got}, the SVG ramp paints {}", 1.0 - t);
        }
    }

    /// I1b-2: a bare `stroke="url(#g)"` keeps its Stroke (the width lives
    /// there) and gains a radial stroke gradient, re-centred, with the radius
    /// mapped to `radius` and the stops' offsets and opacities kept.
    #[test]
    fn a_standard_radial_stroke_gradient_imports_with_its_stroke() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="96" height="96">
          <defs><radialGradient id="r" cx="0.5" cy="0.5" r="0.25">
            <stop offset="20%" stop-color="#ff0000" stop-opacity="0.5"/><stop offset="100%" stop-color="#0000ff"/>
          </radialGradient></defs>
          <g><rect x="0" y="0" width="96" height="96" fill="none" stroke="url(#r)" stroke-width="8"/></g></svg>"##;
        let doc = svg_to_document(svg);
        let Element::Layer(layer) = &doc.layers[0] else { panic!("a layer") };
        let Element::Rect(r) = &*layer.children[0] else { panic!("a rect") };
        let s = r.stroke.as_ref().expect("a bare url(#r) stroke keeps its Stroke");
        assert!((s.width - 6.0).abs() < 1e-9, "8 px is 6 pt: {}", s.width);
        let g = r.stroke_gradient.as_deref().expect("and gains the gradient");
        assert_eq!(g.gtype, GradientType::Radial);
        // r = 0.25 of max(w, h) = a quarter of the box; the jas radius is
        // max(w, h)/2 * aspect/100, so aspect = 50.
        assert!((g.radius - 50.0).abs() < 1e-9, "radius {}", g.radius);
        assert_eq!(g.aspect_ratio, 100.0);
        assert_eq!(g.stops.len(), 2);
        assert!((g.stops[0].location - 20.0).abs() < 1e-9 && (g.stops[0].opacity - 50.0).abs() < 1e-9);
        assert!(r.fill.is_none() && r.fill_gradient.is_none(), "fill=none stays none");
    }

    /// I1b-3: the fill gradient of the FIRST rect of the first layer.
    fn first_rect_fill_gradient(svg: &str) -> Option<Gradient> {
        let doc = svg_to_document(svg);
        let Element::Layer(layer) = &doc.layers[0] else { panic!("a layer") };
        let Element::Rect(r) = &*layer.children[0] else { panic!("a rect") };
        r.fill_gradient.as_deref().cloned()
    }

    fn rect_with(defs: &str, fill: &str) -> String {
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100">
          <defs>{defs}</defs><g><rect x="10" y="20" width="100" height="50" fill="url(#{fill})"/></g></svg>"##)
    }

    const STOPS: &str = r##"<stop offset="0.2" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff" stop-opacity="0.5"/>"##;

    /// I1b-3: `href` inheritance (SVG 1.1 §13.2.2), the shape Inkscape writes
    /// for nearly every gradient: a stops-only gradient, and a second one that
    /// `xlink:href`s it and carries the coordinates. It must import EXACTLY as
    /// the same gradient written inline — the oracle is the inline form, never
    /// a hand-typed value. Before I1b-3 the href'd fill imported as NOTHING.
    #[test]
    fn an_href_gradient_imports_as_its_inline_equivalent() {
        let inline = rect_with(&format!(
            r##"<linearGradient id="g" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse">{STOPS}</linearGradient>"##), "g");
        let want = first_rect_fill_gradient(&inline).expect("the inline form imports a gradient");
        for (label, defs) in [
            ("xlink:href", format!(r##"<linearGradient id="base">{STOPS}</linearGradient>
              <linearGradient id="g" xlink:href="#base" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse"/>"##)),
            ("plain href (SVG 2)", format!(r##"<linearGradient id="base">{STOPS}</linearGradient>
              <linearGradient id="g" href="#base" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse"/>"##)),
            ("a two-hop chain", format!(r##"<linearGradient id="base">{STOPS}</linearGradient>
              <linearGradient id="mid" xlink:href="#base" gradientUnits="userSpaceOnUse"/>
              <linearGradient id="g" xlink:href="#mid" x1="10" y1="0" x2="110" y2="0"/>"##)),
            ("attributes inherited, stops own", format!(r##"<linearGradient id="base" x1="10" y1="0" x2="110" y2="0" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#00ff00"/><stop offset="1" stop-color="#00ff00"/></linearGradient>
              <linearGradient id="g" xlink:href="#base">{STOPS}</linearGradient>"##)),
        ] {
            let got = first_rect_fill_gradient(&rect_with(&defs, "g"));
            assert_eq!(got.as_ref(), Some(&want), "{label}: the href form must import as the inline form");
        }
        // A radial gradient may take a LINEAR gradient's stops (Inkscape does).
        let radial_inline = rect_with(&format!(r##"<radialGradient id="g" cx="0.5" cy="0.5" r="0.25">{STOPS}</radialGradient>"##), "g");
        let radial_href = rect_with(&format!(r##"<linearGradient id="base">{STOPS}</linearGradient>
              <radialGradient id="g" xlink:href="#base" cx="0.5" cy="0.5" r="0.25"/>"##), "g");
        let want_r = first_rect_fill_gradient(&radial_inline).expect("the inline radial imports");
        assert_eq!(want_r.gtype, GradientType::Radial);
        assert_eq!(first_rect_fill_gradient(&radial_href).as_ref(), Some(&want_r), "a radial takes a linear's stops");
    }

    /// I1b-3: an href CYCLE, or an href to nothing, imports without hanging or
    /// panicking, and a gradient left with no stops paints nothing, as before.
    #[test]
    fn an_href_cycle_or_dangling_href_imports_without_a_gradient() {
        let cycle = rect_with(r##"<linearGradient id="a" xlink:href="#b"/><linearGradient id="g" xlink:href="#a"/>
              <linearGradient id="b" xlink:href="#g"/>"##, "g");
        assert_eq!(first_rect_fill_gradient(&cycle), None);
        let dangling = rect_with(r##"<linearGradient id="g" xlink:href="#nowhere"/>"##, "g");
        assert_eq!(first_rect_fill_gradient(&dangling), None);
    }

    /// I1b-2: when an element carries BOTH a `jas:` gradient and a standard
    /// `url(#id)`, the jas attribute is the lossless record and wins.
    #[test]
    fn the_jas_gradient_attribute_wins_over_a_standard_url() {
        let jas = r#"{&quot;angle&quot;:90.0,&quot;aspect_ratio&quot;:100.0,&quot;dither&quot;:false,&quot;method&quot;:&quot;classic&quot;,&quot;nodes&quot;:[],&quot;stops&quot;:[{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.0,&quot;g&quot;:0.0,&quot;r&quot;:0.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:0.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0},{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:1.0,&quot;g&quot;:1.0,&quot;r&quot;:1.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:100.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0}],&quot;stroke_sub_mode&quot;:&quot;within&quot;,&quot;type&quot;:&quot;linear&quot;}"#;
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 96 96" width="96" height="96">
          <defs><linearGradient id="g"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient></defs>
          <g><rect jas:fill-gradient="{jas}" x="0" y="0" width="96" height="96" fill="url(#g) rgb(0,0,0)"/></g></svg>"##);
        let doc = svg_to_document(&svg);
        let Element::Layer(layer) = &doc.layers[0] else { panic!("a layer") };
        let g = layer.children[0].fill_gradient().expect("a gradient");
        assert!((g.angle - 90.0).abs() < 1e-9, "the jas attribute's angle, not the url's: {}", g.angle);
    }

    /// Drop every `jas:*-gradient` attribute, which is what an app that does
    /// not know the `jas:` namespace reads.
    fn without_jas_gradients(svg: &str) -> String {
        let mut out = String::new();
        let mut rest = svg;
        while let Some(i) = rest.find(" jas:").filter(|&i| rest[i..].starts_with(" jas:fill-gradient=\"")
                                                       || rest[i..].starts_with(" jas:stroke-gradient=\"")) {
            out.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            let q = after.find('"').unwrap();
            let close = after[q + 1..].find('"').unwrap();
            rest = &after[q + 1 + close + 1..];
        }
        out.push_str(rest);
        out
    }

    /// ⭐ I1b-2b: the SVG a jas gradient is saved as carries a STANDARD
    /// gradient beside the `jas:` record, so another app draws it. The oracle:
    /// strip the `jas:` attribute (what that app sees), re-import, and the
    /// standard element alone gives back the same angle and stops, because it
    /// was written at the exact ends of the ramp the painter draws. A stroked,
    /// non-square rect and an off-axis angle make the box and the projection
    /// both load-bearing.
    #[test]
    fn a_linear_gradient_is_saved_as_a_standard_one_another_app_can_draw() {
        let g = Gradient {
            gtype: GradientType::Linear,
            angle: 30.0,
            stops: vec![
                GradientStop { color: Color::rgb(1.0, 0.0, 0.0), opacity: 100.0, location: 20.0, midpoint_to_next: 50.0 },
                GradientStop { color: Color::rgb(0.0, 0.0, 1.0), opacity: 40.0, location: 80.0, midpoint_to_next: 50.0 },
            ],
            ..Gradient::default()
        };
        let mut rect = make_rect(10.0, 20.0, 60.0, 30.0);
        if let Element::Rect(r) = &mut rect {
            r.stroke = Some(Stroke::new(Color::BLACK, 6.0));
            r.fill_gradient = Some(Box::new(g.clone()));
        }
        let svg = document_to_svg(&make_doc(vec![rect]));
        assert!(svg.contains("<linearGradient id=\"jas-g1\""), "a standard element is written:\n{svg}");
        assert!(svg.contains("fill=\"url(#jas-g1) rgb(255,0,0)\""), "the fill refers to it, keeping its own colour:\n{svg}");
        let plain = without_jas_gradients(&svg);
        assert!(!plain.contains("jas:fill-gradient"), "the control: the jas record is gone");
        let back = svg_to_document(&plain);
        let Element::Layer(layer) = &back.layers[0] else { panic!("a layer") };
        let got = layer.children[0].fill_gradient().expect("the standard element alone imports");
        // TOLERANCE 1e-3: the root's own `viewBox`/`width` are written at four
        // decimals and the importer's user unit is derived from them, which
        // moves every re-imported length by ~5e-7 relative (measured: stop
        // locations off by 5e-5). That floor predates I1b and is not this
        // code's to fix; 1e-3 is twenty times above it and far below any
        // visible change.
        assert!((got.angle - 30.0).abs() < 1e-3, "angle {}", got.angle);
        let locs: Vec<f64> = got.stops.iter().map(|s| s.location).collect();
        // The remap pads FLAT end samples at 0 and 100 (the colour beyond a
        // ramp's last stop is that stop's), so the original stops are found
        // by location, and each padded end must equal its neighbour.
        for want in &g.stops {
            let hit = got.stops.iter().find(|s| (s.location - want.location).abs() < 1e-3)
                .unwrap_or_else(|| panic!("no stop at {} in {locs:?}", want.location));
            assert!((hit.opacity - want.opacity).abs() < 1e-3 && hit.color.to_rgba() == want.color.to_rgba());
        }
        let (first, last) = (&got.stops[0], &got.stops[got.stops.len() - 1]);
        assert!(first.color.to_rgba() == g.stops[0].color.to_rgba() && last.color.to_rgba() == g.stops[1].color.to_rgba(),
                "the padded ends are flat: {locs:?}");
    }

    /// `paint/radials.json`: what the importer keeps of a radial of another
    /// program, and that the file we write of it says the same radial again. The
    /// colours are read by `document::paint`'s `blend_corpus`.
    /// Reference twin: `workspace_interpreter/tests/test_radials_open.py`.
    /// Swift twin: `RadialFieldsTests.radialsOfOtherProgramsOpen`.
    #[test]
    fn radials_of_other_programs_open() {
        let raw = include_str!(concat!("../../../test_fixtures/", "paint/radials.json"));
        let cases = serde_json::from_str::<serde_json::Value>(raw).unwrap()["cases"].as_array().unwrap().clone();
        assert!(cases.len() >= 15, "the corpus shrank: {}", cases.len());
        let mut wrong = Vec::new();
        for c in &cases {
            let name = c["name"].as_str().unwrap();
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">{}</svg>", c["svg"].as_str().unwrap());
            let doc = svg_to_document(&svg);
            let again = svg_to_document(&without_jas_gradients(&document_to_svg(&doc)));
            for (from, doc) in [("the file", &doc), ("our own file of it", &again)] {
                let elem = &doc.layers[0].children().unwrap()[0];
                let g = if c["on"] == "stroke" { elem.stroke_gradient() } else { elem.fill_gradient() };
                let Some(g) = g else { wrong.push(format!("{name}, {from}: no gradient")); continue };
                let got = [("radius", Some(g.radius)), ("aspect_ratio", Some(g.aspect_ratio)), ("angle", Some(g.angle)),
                           ("center_x", Some(g.center_x)), ("center_y", Some(g.center_y)), ("focus_x", g.focus_x), ("focus_y", g.focus_y)];
                for (key, got) in got {
                    let want = c["fields"][key].as_f64();
                    if got.is_some() != want.is_some() || (got.unwrap_or(0.0) - want.unwrap_or(0.0)).abs() > 1e-3 {
                        wrong.push(format!("{name}, {from}: {key} is {got:?}, not {want:?}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// `paint/spreads.json`: what the importer keeps of a gradient of another
    /// program that repeats or reflects, and that the file we write of it says the
    /// same one again. The colours are read by `document::paint`'s `blend_corpus`.
    /// Reference twin: `workspace_interpreter/tests/test_spreads_open.py`.
    #[test]
    fn spreads_of_other_programs_open() {
        let raw = include_str!(concat!("../../../test_fixtures/", "paint/spreads.json"));
        let cases = serde_json::from_str::<serde_json::Value>(raw).unwrap()["cases"].as_array().unwrap().clone();
        assert!(cases.len() >= 19, "the corpus shrank: {}", cases.len());
        let mut wrong = Vec::new();
        for c in &cases {
            let (name, want) = (c["name"].as_str().unwrap(), &c["fields"]);
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\">{}</svg>", c["svg"].as_str().unwrap());
            let doc = svg_to_document(&svg);
            let again = svg_to_document(&without_jas_gradients(&document_to_svg(&doc)));
            for (from, doc) in [("the file", &doc), ("our own file of it", &again)] {
                let elem = &doc.layers[0].children().unwrap()[0];
                let g = if c["on"] == "stroke" { elem.stroke_gradient() } else { elem.fill_gradient() };
                let Some(g) = g else { wrong.push(format!("{name}, {from}: no gradient")); continue };
                let kinds = (serde_json::to_value(g.gtype).unwrap(), serde_json::to_value(g.spread_method).unwrap());
                if (&kinds.0, &kinds.1) != (&want["type"], &want["spread_method"]) {
                    wrong.push(format!("{name}, {from}: {kinds:?}, not {want}"));
                }
                let u8s = |c: Color| { let (r, g, b, _) = c.to_rgba(); [r, g, b].map(|v| (v * 255.0).round()) };
                let stops = want["stops"].as_array().unwrap();
                let near = |s: &GradientStop, w: &serde_json::Value| (s.location - w[0].as_f64().unwrap()).abs() < 1e-3
                    && u8s(s.color).iter().zip(u8s(Color::from_hex(w[1].as_str().unwrap()).unwrap())).all(|(a, b)| (a - b).abs() <= 1.0);
                if stops.len() != g.stops.len() || !g.stops.iter().zip(stops).all(|(s, w)| near(s, w)) {
                    wrong.push(format!("{name}, {from}: {:?}, not {stops:?}", g.stops.iter().map(|s| (s.location, u8s(s.color))).collect::<Vec<_>>()));
                }
                for (key, got) in [("angle", g.angle), ("radius", g.radius)] {
                    if want[key].as_f64().is_some_and(|w| (got - w).abs() > 1e-3) {
                        wrong.push(format!("{name}, {from}: {key} is {got}, not {}", want[key]));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// A radial of ours that repeats, its last stop at 80 and its focus moved: the
    /// file says one length of it, so its circle is that far out from the focus.
    #[test]
    fn a_repeated_radial_whose_last_stop_is_short_is_saved_as_one_length() {
        let stop = |location: f64, color: Color| GradientStop { color, opacity: 100.0, location, midpoint_to_next: 50.0 };
        let g = Gradient {
            gtype: GradientType::Radial, radius: 50.0, center_x: 0.5, center_y: 0.5, focus_x: Some(0.4), focus_y: Some(0.5),
            stops: vec![stop(0.0, Color::WHITE), stop(80.0, Color::BLACK)], spread_method: SpreadMethod::Repeat, ..Gradient::default()
        };
        let xml = standard_gradient_xml("g", &g, (0.0, 0.0, 75.0, 75.0)).expect("a radial");
        // The box is 100 pixels: focus 40, centre 50, radius 25. Four fifths of the way: centre 48, radius 20.
        for said in ["cx=\"48\"", "cy=\"50\"", "r=\"20\"", "fx=\"40\"", "spreadMethod=\"repeat\"", "offset=\"0\"", "offset=\"1\""] {
            assert!(xml.contains(said), "{said} in {xml}");
        }
    }

    /// I1b-2b: a radial gradient is saved centred on the painter's box with
    /// the radius the painter draws, so it re-imports with the same radius.
    /// It is on a STROKE, which is written `stroke="url(#…) <colour>"`.
    #[test]
    fn a_radial_stroke_gradient_is_saved_as_a_standard_one() {
        // A radius, an aspect ratio and both.
        for (radius, aspect_ratio) in [(70.0, 100.0), (100.0, 70.0), (80.0, 50.0)] {
        let g = Gradient {
            gtype: GradientType::Radial,
            radius,
            aspect_ratio,
            stops: vec![
                GradientStop { color: Color::rgb(0.0, 1.0, 0.0), opacity: 100.0, location: 0.0, midpoint_to_next: 50.0 },
                GradientStop { color: Color::rgb(1.0, 0.0, 1.0), opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
            ],
            ..Gradient::default()
        };
        let mut rect = make_rect(0.0, 0.0, 40.0, 20.0);
        if let Element::Rect(r) = &mut rect {
            r.fill = None;
            r.stroke = Some(Stroke::new(Color::BLACK, 2.0));
            r.stroke_gradient = Some(Box::new(g.clone()));
        }
        let svg = document_to_svg(&make_doc(vec![rect]));
        assert!(svg.contains("<radialGradient id=\"jas-g1\""), "{svg}");
        assert!(svg.contains("stroke=\"url(#jas-g1) rgb(0,0,0)\""), "{svg}");
        assert!(svg.contains("fill=\"none\""), "an unfilled rect stays unfilled: {svg}");
        let back = svg_to_document(&without_jas_gradients(&svg));
        let Element::Layer(layer) = &back.layers[0] else { panic!("a layer") };
        let got = layer.children[0].stroke_gradient().expect("a radial gradient");
        assert_eq!(got.gtype, GradientType::Radial);
        // 1e-3, for the root-precision floor the linear arm above documents.
        assert!((got.radius - radius).abs() < 1e-3, "radius {}, not {radius}", got.radius);
        assert!((got.aspect_ratio - aspect_ratio).abs() < 1e-3, "aspect {}, not {aspect_ratio}", got.aspect_ratio);
        }
    }

    /// The control for I1b-2b: a document with no gradient writes no standard
    /// gradient element and no `url(`, so every existing SVG is byte-identical.
    #[test]
    fn a_document_with_no_gradient_writes_no_standard_gradient() {
        let svg = document_to_svg(&make_doc(vec![make_rect(1.0, 2.0, 3.0, 4.0)]));
        assert!(!svg.contains("Gradient") && !svg.contains("url("), "{svg}");
    }

    /// The control: an element with no gradient writes no gradient attribute,
    /// so every existing SVG fixture is byte-identical.
    #[test]
    fn an_element_with_no_gradient_writes_no_gradient_attribute() {
        let svg = document_to_svg(&make_doc(vec![make_rect(1.0, 2.0, 3.0, 4.0)]));
        assert!(!svg.contains("-gradient="), "{svg}");
    }

    #[test]
    fn export_empty_document() {
        let doc = Document::default();
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn export_contains_rect() {
        let doc = make_doc(vec![make_rect(10.0, 20.0, 30.0, 40.0)]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<rect"));
    }

    #[test]
    fn export_contains_line() {
        let doc = make_doc(vec![make_line(0.0, 0.0, 50.0, 50.0)]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<line"));
    }

    #[test]
    fn export_contains_circle() {
        let doc = make_doc(vec![make_circle(50.0, 50.0, 20.0)]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<circle"));
    }

    #[test]
    fn export_rounded_rect_has_rx_ry() {
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 10.0, y: 20.0, width: 100.0, height: 50.0,
            rx: 10.0, ry: 10.0,
            fill: Some(Fill::new(Color::WHITE)),
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("rx=\""), "expected rx attribute in: {svg}");
        assert!(svg.contains("ry=\""), "expected ry attribute in: {svg}");
    }

    #[test]
    fn export_plain_rect_omits_rx_ry() {
        let doc = make_doc(vec![make_rect(10.0, 20.0, 30.0, 40.0)]);
        let svg = document_to_svg(&doc);
        assert!(!svg.contains("rx=\""), "plain rect should not emit rx: {svg}");
        assert!(!svg.contains("ry=\""), "plain rect should not emit ry: {svg}");
    }

    #[test]
    fn roundtrip_rounded_rect_preserves_rx_ry() {
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 10.0, y: 20.0, width: 100.0, height: 50.0,
            rx: 10.0, ry: 10.0,
            fill: Some(Fill::new(Color::WHITE)),
            stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Rect(r) = &*children[0] {
            assert!(r.rx > 0.0, "expected rx > 0 after roundtrip, got {}", r.rx);
            assert!(r.ry > 0.0, "expected ry > 0 after roundtrip, got {}", r.ry);
        } else {
            panic!("expected Rect, got {:?}", &*children[0]);
        }
    }

    /// BRUSHSAVE: SVG *is* the save format (menu_bar's `"save"` arm calls
    /// `document_to_svg` and downloads it), so anything the writer omits is
    /// artwork the artist loses on save. The reader already accepts
    /// `jas:stroke-brush`; the writer never emitted it, and neither side ever
    /// carried the variable-width profile.
    #[test]
    fn roundtrip_path_keeps_its_stroke_brush_and_width_profile() {
        use crate::geometry::element::{PathCommand, PathElem, StrokeWidthPoint};
        let path = Element::Path(PathElem {
            d: vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 30.0, y: 40.0 },
            ],
            fill: None,
            stroke: Some(Stroke::new(Color::BLACK, 2.0)),
            width_points: vec![
                StrokeWidthPoint { t: 0.25, width_left: 3.5, width_right: 1.25 },
                StrokeWidthPoint { t: 0.75, width_left: 2.0, width_right: 2.0 },
            ],
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
            stroke_brush: Some("default_brushes/flat_10".to_string()),
            stroke_brush_overrides: Some("{\"size\":4}".to_string()),
            fill_rule: crate::geometry::element::FillRule::NonZero,
        });
        let doc = make_doc(vec![path]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        let Element::Path(p) = &*children[0] else {
            panic!("expected Path, got {:?}", &*children[0]);
        };
        assert_eq!(
            p.stroke_brush.as_deref(),
            Some("default_brushes/flat_10"),
            "a brushed stroke must survive save-and-reopen"
        );
        assert_eq!(
            p.stroke_brush_overrides.as_deref(),
            Some("{\"size\":4}"),
            "and its per-instance overrides with it"
        );
        assert_eq!(
            p.width_points.len(),
            2,
            "a variable-width profile must survive save-and-reopen"
        );
        assert_eq!(p.width_points[0].t, 0.25);
        assert_eq!(p.width_points[0].width_left, 3.5);
        assert_eq!(p.width_points[0].width_right, 1.25);
        assert_eq!(p.width_points[1].width_left, 2.0);
    }

    /// ⛔ ALSO UNREGISTERED — no `#[test]`, so SVG rect round-tripping has never
    /// been exercised by this suite. Second of two found by the same sweep on
    /// 2026-08-27; see `mask_plan_clip_not_inverted_is_clip_in` in canvas/render.rs.
    #[test]
    fn roundtrip_rect() {
        let doc = make_doc(vec![make_rect(10.0, 20.0, 30.0, 40.0)]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        if let Element::Rect(r) = &*children[0] {
            // SVG uses pt-to-px conversion (96/72), check approximately
            assert!(r.width > 0.0);
            assert!(r.height > 0.0);
        } else {
            panic!("expected Rect, got {:?}", &*children[0]);
        }
    }

    #[test]
    fn roundtrip_line() {
        let doc = make_doc(vec![make_line(0.0, 0.0, 100.0, 100.0)]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        assert!(matches!(&*children[0], Element::Line(_)));
    }

    #[test]
    fn roundtrip_circle() {
        let doc = make_doc(vec![make_circle(50.0, 50.0, 20.0)]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        assert!(matches!(&*children[0], Element::Ellipse(_)));
    }

    #[test]
    fn roundtrip_multiple_elements() {
        let doc = make_doc(vec![
            make_rect(0.0, 0.0, 10.0, 10.0),
            make_line(0.0, 0.0, 50.0, 50.0),
            make_circle(30.0, 30.0, 15.0),
        ]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        assert_eq!(children.len(), 3);
    }

    #[test]
    fn roundtrip_group() {
        let g = Element::Group(GroupElem {
            children: vec![Rc::new(make_rect(0.0, 0.0, 10.0, 10.0)), Rc::new(make_line(0.0, 0.0, 5.0, 5.0))],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
        });
        let doc = make_doc(vec![g]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        assert!(matches!(&*children[0], Element::Group(_)));
        let group_children = children[0].children().unwrap();
        assert_eq!(group_children.len(), 2);
    }

    #[test]
    fn roundtrip_text_preserves_y_as_top() {
        // Internally `e.y` is the top of the layout box. Round-tripping
        // through SVG (which uses the baseline as `y`) must put us back
        // at the same top-of-box position.
        let t = TextElem::from_string(
            10.0, 20.0, "Hi",
            "sans-serif", 16.0,
            "normal", "normal", "none",
            0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None,
            CommonProps::default(),
        );
        let doc = make_doc(vec![Element::Text(t)]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Text(t2) = &*children[0] {
            assert!((t2.y - 20.0).abs() < 1e-3, "got y = {}", t2.y);
            assert!((t2.x - 10.0).abs() < 1e-3, "got x = {}", t2.x);
        } else {
            panic!("expected Text");
        }
        assert!(svg.contains("<text"));
    }

    #[test]
    fn import_minimal_svg() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="10" y="20" width="30" height="40"/></svg>"#;
        let doc = svg_to_document(svg);
        assert!(!doc.layers.is_empty());
        let children = doc.layers[0].children().unwrap();
        assert_eq!(children.len(), 1);
        assert!(matches!(&*children[0], Element::Rect(_)));
    }

    #[test]
    fn import_svg_with_fill() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="10" height="10" fill="red"/></svg>"#;
        let doc = svg_to_document(svg);
        let children = doc.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            assert!(r.fill.is_some());
            let c = r.fill.unwrap().color;
            let (rv, _, _, _) = c.to_rgba();
            assert!((rv - 1.0).abs() < 0.01);
        }
    }

    #[test]
    fn import_empty_svg() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#;
        let doc = svg_to_document(svg);
        assert_eq!(doc.layers.iter().map(|l| l.common().name.as_deref()).collect::<Vec<_>>(), [Some("Layer")]);
    }

    // -----------------------------------------------------------------------
    // Artboard round-trip via Inkscape's <sodipodi:namedview> +
    // <inkscape:page> convention. SVG itself has no artboards
    // concept; using Inkscape's convention keeps documents
    // interoperable with Inkscape and lets jas_dioxus reopen its
    // own saves without losing artboard geometry.
    // -----------------------------------------------------------------------

    #[test]
    fn export_writes_inkscape_pages_for_each_artboard() {
        use crate::document::artboard::{Artboard, ArtboardFill};
        let mut doc = Document::default();
        doc.artboards = vec![
            Artboard {
                id: "ab-a".into(), name: "Cover".into(),
                x: 0.0, y: 0.0, width: 612.0, height: 792.0,
                fill: ArtboardFill::Transparent,
                show_center_mark: false, show_cross_hairs: false,
                show_video_safe_areas: false,
                video_ruler_pixel_aspect_ratio: 1.0,
            },
            Artboard {
                id: "ab-b".into(), name: "Inside".into(),
                x: 700.0, y: 0.0, width: 612.0, height: 792.0,
                fill: ArtboardFill::Transparent,
                show_center_mark: false, show_cross_hairs: false,
                show_video_safe_areas: false,
                video_ruler_pixel_aspect_ratio: 1.0,
            },
        ];
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<sodipodi:namedview"),
                "missing namedview block:\n{svg}");
        // Two pages, both with their labels, in the SVG order.
        let pages: Vec<&str> = svg.matches("<inkscape:page").collect();
        assert_eq!(pages.len(), 2, "expected 2 pages, svg:\n{svg}");
        assert!(svg.contains("inkscape:label=\"Cover\""), "svg:\n{svg}");
        assert!(svg.contains("inkscape:label=\"Inside\""), "svg:\n{svg}");
    }

    #[test]
    fn round_trip_preserves_artboards_geometry_and_names() {
        use crate::document::artboard::{Artboard, ArtboardFill};
        let mut doc = Document::default();
        doc.artboards = vec![
            Artboard {
                id: "ab-a".into(), name: "Cover".into(),
                x: 0.0, y: 0.0, width: 612.0, height: 792.0,
                fill: ArtboardFill::Transparent,
                show_center_mark: false, show_cross_hairs: false,
                show_video_safe_areas: false,
                video_ruler_pixel_aspect_ratio: 1.0,
            },
            Artboard {
                id: "ab-b".into(), name: "Inside".into(),
                x: 700.0, y: 50.0, width: 400.0, height: 300.0,
                fill: ArtboardFill::Transparent,
                show_center_mark: false, show_cross_hairs: false,
                show_video_safe_areas: false,
                video_ruler_pixel_aspect_ratio: 1.0,
            },
        ];
        let svg = document_to_svg(&doc);
        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.artboards.len(), 2, "svg:\n{svg}");

        // Ordering preserved.
        let a = &parsed.artboards[0];
        let b = &parsed.artboards[1];
        assert_eq!(a.name, "Cover");
        assert_eq!(b.name, "Inside");

        // Geometry preserved within float tolerance (px<->pt round-trip).
        let close = |x: f64, y: f64| (x - y).abs() < 0.01;
        assert!(close(a.x, 0.0)   && close(a.y, 0.0));
        assert!(close(a.width, 612.0) && close(a.height, 792.0));
        assert!(close(b.x, 700.0) && close(b.y, 50.0));
        assert!(close(b.width, 400.0) && close(b.height, 300.0));

        // ids preserved (Inkscape uses `id="..."` on inkscape:page;
        // round-tripping it lets the at-least-one-artboard repair on
        // load skip when the saved file already provides one).
        assert_eq!(a.id, "ab-a");
        assert_eq!(b.id, "ab-b");
    }

    #[test]
    fn import_svg_without_namedview_yields_empty_artboards() {
        // Pre-existing contract: SVG without inkscape:page produces
        // a Document with empty artboards, deferring to the caller's
        // ensure_artboards_invariant repair. Don't break this.
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="10" height="10"/></svg>"#;
        let doc = svg_to_document(svg);
        assert!(doc.artboards.is_empty());
    }

    // -----------------------------------------------------------------------
    // Hex color parsing (4-digit and 8-digit)
    // -----------------------------------------------------------------------

    #[test]
    fn parse_color_4_digit_hex() {
        let c = parse_color("#F00A").unwrap();
        let (r, g, b, a) = c.to_rgba();
        assert!((r - 1.0).abs() < 0.01, "r={r}");
        assert!((g - 0.0).abs() < 0.01, "g={g}");
        assert!((b - 0.0).abs() < 0.01, "b={b}");
        // 0xAA / 255 ≈ 0.667
        assert!((a - 0.667).abs() < 0.01, "a={a}");
    }

    #[test]
    fn parse_color_8_digit_hex() {
        let c = parse_color("#FF000080").unwrap();
        let (r, g, b, a) = c.to_rgba();
        assert!((r - 1.0).abs() < 0.01, "r={r}");
        assert!((g - 0.0).abs() < 0.01, "g={g}");
        assert!((b - 0.0).abs() < 0.01, "b={b}");
        // 0x80 / 255 ≈ 0.502
        assert!((a - 0.502).abs() < 0.01, "a={a}");
    }

    /// Row 588: all 148 CSS Color 4 named colors and unknown-name/keyword paint
    /// inheritance, pinned against the shared Chrome-derived fixture.
    #[test]
    fn css_named_colors_and_unknown_paint_fixture() {
        let fixture: serde_json::Value = serde_json::from_str(
            include_str!(concat!("../../../test_fixtures/", "paint/named_colors.json")),
        ).unwrap();
        let colors = fixture["colors"].as_array().unwrap();
        assert_eq!(colors.len(), 148);

        let rgb_bytes = |c: Color| -> [u8; 3] {
            let (r, g, b, _) = c.to_rgba();
            [(r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8]
        };

        // One file with one square per name (16x10 grid).
        let mut rects = String::new();
        for (idx, entry) in colors.iter().enumerate() {
            let name = entry["name"].as_str().unwrap();
            let x = (idx % 16) * 16;
            let y = (idx / 16) * 16;
            rects.push_str(&format!(
                r#"<rect id="{name}" x="{x}" y="{y}" width="16" height="16" fill="{name}" stroke="{name}"/>"#
            ));
        }
        let grid_svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 160">{rects}</svg>"#
        );
        let grid_doc = svg_to_document(&grid_svg);
        let grid_elems = grid_doc.layers[0].children().unwrap();
        assert_eq!(grid_elems.len(), 148);
        for (elem, entry) in grid_elems.iter().zip(colors.iter()) {
            let name = entry["name"].as_str().unwrap();
            let want: [u8; 3] = [
                entry["rgb"][0].as_u64().unwrap() as u8,
                entry["rgb"][1].as_u64().unwrap() as u8,
                entry["rgb"][2].as_u64().unwrap() as u8,
            ];
            let Element::Rect(r) = &**elem else { panic!("expected rect for {name}") };
            let fill = r.fill.unwrap_or_else(|| panic!("fill vanished for named color '{name}'"));
            assert_eq!(rgb_bytes(fill.color), want, "fill rgb mismatch for '{name}'");
            let stroke = r.stroke.as_ref().unwrap_or_else(|| panic!("stroke vanished for named color '{name}'"));
            assert_eq!(rgb_bytes(stroke.color), want, "stroke rgb mismatch for '{name}'");
        }

        // Gradient stop-color uses the same table.
        let grad_doc = svg_to_document(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><linearGradient id="g"><stop offset="0" stop-color="cornflowerblue"/><stop offset="1" stop-color="rebeccapurple"/></linearGradient></defs><rect x="0" y="0" width="16" height="16" fill="url(#g)"/></svg>"#,
        );
        let Element::Rect(gr) = &*grad_doc.layers[0].children().unwrap()[0] else { panic!("expected rect") };
        let g = gr.fill_gradient.as_ref().expect("gradient parsed");
        assert!(g.stops.len() >= 2);
        assert_eq!(rgb_bytes(g.stops.first().unwrap().color), [100, 149, 237]);
        assert_eq!(rgb_bytes(g.stops.last().unwrap().color), [102, 51, 153]);

        fn find_in_elem<'a>(e: &'a Element, target: &str) -> Option<&'a Element> {
            if e.common().id.as_deref() == Some(target) {
                return Some(e);
            }
            if let Some(kids) = e.children() {
                for kid in kids {
                    if let Some(found) = find_in_elem(kid, target) {
                        return Some(found);
                    }
                }
            }
            None
        }
        fn find_in_doc<'a>(doc: &'a Document, target: &str) -> Option<&'a Element> {
            doc.layers.iter().find_map(|l| find_in_elem(l, target))
        }

        let cases = fixture["cases"].as_array().unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let cname = case["name"].as_str().unwrap();
            let doc = svg_to_document(case["svg"].as_str().unwrap());
            let elem = find_in_doc(&doc, "t")
                .unwrap_or_else(|| panic!("missing target rect in '{cname}'"));
            let Element::Rect(r) = elem else { panic!("expected rect in '{cname}'") };
            match case["fill"].as_array() {
                None => assert!(r.fill.is_none(), "{cname}: expected no fill, got {:?}", r.fill),
                Some(want) => {
                    let want = [want[0].as_u64().unwrap() as u8, want[1].as_u64().unwrap() as u8, want[2].as_u64().unwrap() as u8];
                    let fill = r.fill.unwrap_or_else(|| panic!("{cname}: fill vanished, expected {want:?}"));
                    assert_eq!(rgb_bytes(fill.color), want, "{cname}: fill rgb");
                }
            }
            match case["stroke"].as_array() {
                None => assert!(r.stroke.is_none(), "{cname}: expected no stroke, got {:?}", r.stroke),
                Some(want) => {
                    let want = [want[0].as_u64().unwrap() as u8, want[1].as_u64().unwrap() as u8, want[2].as_u64().unwrap() as u8];
                    let stroke = r.stroke.as_ref().unwrap_or_else(|| panic!("{cname}: stroke vanished, expected {want:?}"));
                    assert_eq!(rgb_bytes(stroke.color), want, "{cname}: stroke rgb");
                }
            }
        }

        // Gradient stop-color cases (transparent, currentColor, unknown, CSS4 names).
        let stop_cases = fixture["gradient_stops"].as_array().unwrap();
        assert!(!stop_cases.is_empty());
        for sc in stop_cases {
            let sname = sc["name"].as_str().unwrap();
            let doc = svg_to_document(sc["svg"].as_str().unwrap());
            let Element::Rect(gr) = find_in_doc(&doc, "t")
                .unwrap_or_else(|| panic!("missing target rect in '{sname}'"))
            else {
                panic!("expected rect in '{sname}'")
            };
            let g = gr.fill_gradient.as_ref().unwrap_or_else(|| panic!("{sname}: gradient missing"));
            let want_stops = sc["stops"].as_array().unwrap();
            assert_eq!(want_stops.len(), 2, "{sname}: fixture expects 2 endpoint stops");
            assert!(g.stops.len() >= 2, "{sname}: expected at least 2 stops, got {}", g.stops.len());
            for (idx, (got, want)) in [g.stops.first().unwrap(), g.stops.last().unwrap()]
                .into_iter()
                .zip(want_stops.iter())
                .enumerate()
            {
                let want_rgb = [
                    want["rgb"][0].as_u64().unwrap() as u8,
                    want["rgb"][1].as_u64().unwrap() as u8,
                    want["rgb"][2].as_u64().unwrap() as u8,
                ];
                let want_op = want["opacity"].as_f64().unwrap();
                assert_eq!(rgb_bytes(got.color), want_rgb, "{sname}[{idx}]: stop rgb");
                assert!(
                    (got.opacity - want_op).abs() < 1e-6,
                    "{sname}[{idx}]: stop opacity {}, expected {want_op}",
                    got.opacity,
                );
            }
        }

        // CSS stylesheet rule with an unknown color name is ignored, and an
        // invalid url() fallback leaves the inherited paint in force.
        for (label, body) in [
            ("stylesheet unknown", r#"<style>.bad { fill: notacolor; }</style><g fill="red"><rect id="t" x="0" y="0" width="16" height="16" class="bad"/></g>"#),
            ("url with invalid fallback", r#"<defs><linearGradient id="g"><stop offset="0" stop-color="blue"/></linearGradient></defs><g fill="red"><rect id="t" x="0" y="0" width="16" height="16" fill="url(#g) notacolor"/></g>"#),
        ] {
            let doc = svg_to_document(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg">{body}</svg>"#));
            let Element::Rect(r) = find_in_doc(&doc, "t").unwrap() else { panic!("{label}") };
            let fill = r.fill.unwrap_or_else(|| panic!("{label}: fill vanished"));
            assert_eq!(rgb_bytes(fill.color), [255, 0, 0], "{label}");
        }
    }

    // -----------------------------------------------------------------------
    // fill-opacity / stroke-opacity parsing
    // -----------------------------------------------------------------------

    #[test]
    fn import_fill_opacity() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="10" height="10" fill="red" fill-opacity="0.5"/></svg>"#;
        let doc = svg_to_document(svg);
        let children = doc.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            // After normalization, fill.opacity should be 0.5 (color was opaque)
            assert!((r.fill.unwrap().opacity - 0.5).abs() < 0.01);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn import_stroke_opacity() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect x="0" y="0" width="10" height="10" stroke="blue" stroke-width="2" stroke-opacity="0.3"/></svg>"#;
        let doc = svg_to_document(svg);
        let children = doc.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            assert!((r.stroke.unwrap().opacity - 0.3).abs() < 0.01);
        } else {
            panic!("expected Rect");
        }
    }

    // -----------------------------------------------------------------------
    // fill-opacity / stroke-opacity export
    // -----------------------------------------------------------------------

    #[test]
    fn export_fill_opacity() {
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::rgb(1.0, 0.0, 0.0), opacity: 0.5 }),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("fill-opacity=\"0.5\""), "svg={svg}");
    }

    #[test]
    fn export_stroke_opacity() {
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None,
            stroke: Some(Stroke { opacity: 0.4, ..Stroke::new(Color::BLACK, 1.0) }),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("stroke-opacity=\"0.4\""), "svg={svg}");
    }

    #[test]
    fn export_omits_opacity_when_one() {
        let doc = make_doc(vec![make_rect(0.0, 0.0, 10.0, 10.0)]);
        let svg = document_to_svg(&doc);
        assert!(!svg.contains("fill-opacity"), "svg={svg}");
        assert!(!svg.contains("stroke-opacity"), "svg={svg}");
    }

    // -----------------------------------------------------------------------
    // Normalizer
    // -----------------------------------------------------------------------

    #[test]
    fn normalize_extracts_fill_alpha() {
        use crate::geometry::normalize::normalize_document;
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::new(1.0, 0.0, 0.0, 0.5), opacity: 1.0 }),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })]);
        let doc2 = normalize_document(&doc);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            let f = r.fill.unwrap();
            assert!((f.opacity - 0.5).abs() < 1e-9, "fill opacity={}", f.opacity);
            assert!((f.color.alpha() - 1.0).abs() < 1e-9, "color alpha={}", f.color.alpha());
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn normalize_multiplies_existing() {
        use crate::geometry::normalize::normalize_document;
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::new(1.0, 0.0, 0.0, 0.5), opacity: 0.8 }),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })]);
        let doc2 = normalize_document(&doc);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            let f = r.fill.unwrap();
            assert!((f.opacity - 0.4).abs() < 1e-9, "fill opacity={}", f.opacity);
            assert!((f.color.alpha() - 1.0).abs() < 1e-9);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn normalize_stroke_alpha() {
        use crate::geometry::normalize::normalize_document;
        let doc = make_doc(vec![Element::Line(LineElem {
            x1: 0.0, y1: 0.0, x2: 10.0, y2: 10.0,
            stroke: Some(Stroke::new(Color::new(0.0, 0.0, 0.0, 0.25), 1.0)),
            width_points: Vec::new(),
            common: CommonProps::default(),
                    stroke_gradient: None,
        })]);
        let doc2 = normalize_document(&doc);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Line(e) = &*children[0] {
            let s = e.stroke.unwrap();
            assert!((s.opacity - 0.25).abs() < 1e-9, "stroke opacity={}", s.opacity);
            assert!((s.color.alpha() - 1.0).abs() < 1e-9);
        } else {
            panic!("expected Line");
        }
    }

    #[test]
    fn normalize_no_fill_unchanged() {
        use crate::geometry::normalize::normalize_document;
        let doc = make_doc(vec![make_line(0.0, 0.0, 10.0, 10.0)]);
        let doc2 = normalize_document(&doc);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Line(e) = &*children[0] {
            assert!(e.stroke.is_some());
            assert!((e.stroke.unwrap().opacity - 1.0).abs() < 1e-9);
        } else {
            panic!("expected Line");
        }
    }

    #[test]
    fn normalize_recursive() {
        use crate::geometry::normalize::normalize_document;
        let inner = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::new(1.0, 0.0, 0.0, 0.5), opacity: 1.0 }),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        });
        let group = Element::Group(GroupElem {
            children: vec![Rc::new(inner)],
            isolated_blending: false,
            knockout_group: false,
            common: CommonProps::default(),
        });
        let doc = make_doc(vec![group]);
        let doc2 = normalize_document(&doc);
        let layers = doc2.layers[0].children().unwrap();
        let group_children = layers[0].children().unwrap();
        if let Element::Rect(r) = &*group_children[0] {
            let f = r.fill.unwrap();
            assert!((f.opacity - 0.5).abs() < 1e-9);
            assert!((f.color.alpha() - 1.0).abs() < 1e-9);
        } else {
            panic!("expected Rect inside group");
        }
    }

    #[test]
    fn normalize_idempotent() {
        use crate::geometry::normalize::normalize_document;
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::new(1.0, 0.0, 0.0, 0.5), opacity: 0.8 }),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })]);
        let doc2 = normalize_document(&doc);
        let doc3 = normalize_document(&doc2);
        let c2 = doc2.layers[0].children().unwrap();
        let c3 = doc3.layers[0].children().unwrap();
        if let (Element::Rect(r2), Element::Rect(r3)) = (&*c2[0], &*c3[0]) {
            let f2 = r2.fill.unwrap();
            let f3 = r3.fill.unwrap();
            assert!((f2.opacity - f3.opacity).abs() < 1e-9);
            assert!((f2.color.alpha() - f3.color.alpha()).abs() < 1e-9);
        }
    }

    #[test]
    fn dash_align_anchors_roundtrips_when_true() {
        // DASH_ALIGN.md §Persistence — when true, emit
        // data-jas-dash-align-anchors="true". Reading it back must
        // produce a Stroke with dash_align_anchors = true.
        let mut stroke = Stroke::new(Color::rgb(0.0, 0.0, 0.0), 1.0);
        stroke.dash_align_anchors = true;
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 60.0, rx: 0.0, ry: 0.0,
            fill: None,
            stroke: Some(stroke),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(
            svg.contains("data-jas-dash-align-anchors=\"true\""),
            "expected attr in emitted SVG, got: {svg}",
        );
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.stroke.unwrap().dash_align_anchors, true);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn dash_align_anchors_omitted_when_false() {
        // DASH_ALIGN.md §Persistence — identity-omitted when false.
        let stroke = Stroke::new(Color::rgb(0.0, 0.0, 0.0), 1.0);
        // dash_align_anchors defaults to false from Stroke::new.
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 60.0, rx: 0.0, ry: 0.0,
            fill: None,
            stroke: Some(stroke),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(
            !svg.contains("data-jas-dash-align-anchors"),
            "attr must be omitted when false, got: {svg}",
        );
    }

    #[test]
    fn dash_offset_roundtrips_through_svg_binary_test_json_and_scaling() {
        use crate::geometry::binary::{binary_to_document, document_to_binary};
        use crate::geometry::test_json::{document_to_test_json, test_json_to_document};
        use crate::geometry::transformed::map_element_geometry;

        // Non-zero offset: emitted in SVG, test JSON, and binary (element 14).
        let mut stroke = Stroke::new(Color::rgb(0.0, 0.0, 0.0), 2.0);
        stroke.dash_pattern = [6.0, 3.0, 0.0, 0.0, 0.0, 0.0];
        stroke.dash_len = 2;
        stroke.dash_offset = -1.5;
        let rect = Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 60.0, rx: 0.0, ry: 0.0,
            fill: None,
            stroke: Some(stroke),
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
        });
        let doc = make_doc(vec![rect.clone()]);

        // SVG round-trip (-1.5 pt -> -2 px).
        let svg = document_to_svg(&doc);
        assert!(svg.contains("stroke-dashoffset=\"-2\""), "expected stroke-dashoffset in SVG: {svg}");
        let from_svg = svg_to_document(&svg);
        let Element::Rect(r_svg) = &*from_svg.layers[0].children().unwrap()[0] else { panic!("expected Rect"); };
        assert!((r_svg.stroke.unwrap().dash_offset - (-1.5)).abs() < 1e-9);

        // Test JSON round-trip.
        let json = document_to_test_json(&doc);
        assert!(json.contains("\"dash_offset\":-1.5"), "expected dash_offset in test_json: {json}");
        let from_json = test_json_to_document(&json);
        let Element::Rect(r_json) = &*from_json.layers[0].children().unwrap()[0] else { panic!("expected Rect"); };
        assert!((r_json.stroke.unwrap().dash_offset - (-1.5)).abs() < 1e-9);

        // Binary round-trip.
        let bin = document_to_binary(&doc, false);
        let from_bin = binary_to_document(&bin).unwrap();
        let Element::Rect(r_bin) = &*from_bin.layers[0].children().unwrap()[0] else { panic!("expected Rect"); };
        assert!((r_bin.stroke.unwrap().dash_offset - (-1.5)).abs() < 1e-9);

        // Identity omission when dash_offset == 0.0.
        let zero_doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 60.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: Some(Stroke::new(Color::BLACK, 1.0)),
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        })]);
        assert!(!document_to_svg(&zero_doc).contains("stroke-dashoffset"));
        assert!(!document_to_test_json(&zero_doc).contains("dash_offset"));

        // Foreign SVG: inherited from <g> and unit conversion (6pt == 8px -> 6pt).
        let foreign = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><g stroke="#000" stroke-dasharray="16" stroke-dashoffset="6pt"><line x1="0" y1="10" x2="80" y2="10"/></g></svg>"##;
        let from_foreign = svg_to_document(foreign);
        let Element::Line(l) = &*from_foreign.layers[0].children().unwrap()[0] else { panic!("expected Line"); };
        assert!((l.stroke.unwrap().dash_offset - 6.0).abs() < 1e-6);

        // Transformed scaling: child's own transform scales dash_offset by sqrt(|det|);
        // wrapper Scale-Strokes-OFF transform leaves dash_offset unchanged.
        let scale2 = Transform { a: 2.0, b: 0.0, c: 0.0, d: 2.0, e: 0.0, f: 0.0 };
        let mut scaled_child = rect.clone();
        scaled_child.common_mut().transform = Some(scale2);
        let mapped_own = map_element_geometry(&scaled_child, &Transform::IDENTITY);
        let Element::Rect(r_on) = mapped_own else { panic!("expected Rect"); };
        assert!((r_on.stroke.unwrap().dash_offset - (-3.0)).abs() < 1e-9);
        let mapped_off = map_element_geometry(&rect, &scale2);
        let Element::Rect(r_off) = mapped_off else { panic!("expected Rect"); };
        assert!((r_off.stroke.unwrap().dash_offset - (-1.5)).abs() < 1e-9);
    }

    #[test]
    fn dash_align_anchors_defaults_false_on_import() {
        // Plain SVG (no jas-specific attrs) must parse to
        // dash_align_anchors=false. This is the cross-tool round-trip
        // guarantee per DASH_ALIGN.md §Persistence.
        let svg = r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect x="0" y="0" width="100" height="60" stroke="black" stroke-width="1"/></svg>"#;
        let doc = svg_to_document(svg);
        let children = doc.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            assert_eq!(r.stroke.unwrap().dash_align_anchors, false);
        } else {
            panic!("expected Rect");
        }
    }

    #[test]
    fn arrowheads_roundtrip_on_line() {
        // ARROWFIX2 item 2 — all five arrow fields survive save->load on a line.
        let mut stroke = Stroke::new(Color::rgb(0.0, 0.0, 0.0), 2.0);
        stroke.start_arrow = Arrowhead::SimpleArrow;
        stroke.end_arrow = Arrowhead::Diamond;
        stroke.start_arrow_scale = 150.0;
        stroke.end_arrow_scale = 200.0;
        stroke.arrow_align = ArrowAlign::CenterAtEnd;
        let doc = make_doc(vec![Element::Line(LineElem {
            x1: 0.0, y1: 0.0, x2: 100.0, y2: 0.0,
            stroke: Some(stroke),
            width_points: vec![],
            common: CommonProps::default(),
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("jas:start-arrow=\"simple_arrow\""), "{svg}");
        assert!(svg.contains("jas:end-arrow=\"diamond\""), "{svg}");
        assert!(svg.contains("jas:start-arrow-scale=\"150\""), "{svg}");
        assert!(svg.contains("jas:end-arrow-scale=\"200\""), "{svg}");
        assert!(svg.contains("jas:arrow-align=\"center_at_end\""), "{svg}");
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Line(l) = &*children[0] {
            let s = l.stroke.unwrap();
            assert_eq!(s.start_arrow, Arrowhead::SimpleArrow);
            assert_eq!(s.end_arrow, Arrowhead::Diamond);
            assert_eq!(s.start_arrow_scale, 150.0);
            assert_eq!(s.end_arrow_scale, 200.0);
            assert_eq!(s.arrow_align, ArrowAlign::CenterAtEnd);
        } else {
            panic!("expected Line");
        }
    }

    #[test]
    fn arrowheads_roundtrip_on_path() {
        // A one-armed arrowed path: end arrow only, default scale + align, so
        // only jas:end-arrow is emitted.
        let mut stroke = Stroke::new(Color::rgb(0.0, 0.0, 0.0), 6.6667);
        stroke.end_arrow = Arrowhead::StealthArrow;
        let doc = make_doc(vec![Element::Path(PathElem {
            d: vec![PathCommand::MoveTo { x: 0.0, y: 0.0 },
                    PathCommand::CurveTo { x1: 0.0, y1: 40.0, x2: 40.0, y2: 40.0, x: 40.0, y: 0.0 }],
            fill: None,
            stroke: Some(stroke),
            width_points: vec![],
            common: CommonProps::default(),
            fill_gradient: None,
            stroke_gradient: None,
            fill_rule: FillRule::default(),
            stroke_brush: None,
            stroke_brush_overrides: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(svg.contains("jas:end-arrow=\"stealth_arrow\""), "{svg}");
        // Default scale/align stay omitted even on an armed stroke.
        assert!(!svg.contains("jas:start-arrow"), "{svg}");
        assert!(!svg.contains("jas:start-arrow-scale"), "{svg}");
        assert!(!svg.contains("jas:end-arrow-scale"), "{svg}");
        assert!(!svg.contains("jas:arrow-align"), "{svg}");
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Path(p) = &*children[0] {
            let s = p.stroke.unwrap();
            assert_eq!(s.start_arrow, Arrowhead::None);
            assert_eq!(s.end_arrow, Arrowhead::StealthArrow);
            assert_eq!(s.start_arrow_scale, 100.0);
            assert_eq!(s.end_arrow_scale, 100.0);
            assert_eq!(s.arrow_align, ArrowAlign::TipAtEnd);
        } else {
            panic!("expected Path");
        }
    }

    /// A Transformed wrapper ROUND-TRIPS through SVG, both Scale Strokes
    /// values, with its own transform W and its matrix M kept apart. The
    /// standard `transform` stays W·M, so a foreign viewer draws Scale Strokes
    /// ON exactly; `data-jas-matrix` (M) and `data-jas-own-transform` (W) carry
    /// the split, which a reader cannot recover from W·M alone and which the
    /// picture depends on under OFF (W scales the stroke, M does not).
    /// Coordinates are multiples of 3 pt, so the px wire values are exact.
    #[test]
    fn a_transformed_wrapper_round_trips_through_svg() {
        use crate::geometry::live::{LiveVariant, TransformedElem};
        for (own, scale_strokes) in [(Some(Transform::translate(6.0, 9.0)), false), (None, true)] {
            let child = Element::Rect(RectElem {
                x: 3.0, y: 3.0, width: 12.0, height: 12.0, rx: 0.0, ry: 0.0,
                fill: None, stroke: Some(Stroke::new(Color::rgb(0.0, 0.0, 0.0), 3.0)),
                common: CommonProps { id: Some("c".into()), ..CommonProps::default() },
                fill_gradient: None, stroke_gradient: None,
            });
            let mut w = TransformedElem::new(Rc::new(child), Transform::scale(2.0, 3.0), scale_strokes);
            w.common.transform = own;
            w.common.id = Some("w".into());
            let doc = make_doc(vec![Element::Live(LiveVariant::Transformed(w))]);
            let svg = document_to_svg(&doc);
            let open_tag = svg.lines().find(|l| l.contains("data-jas-live=\"transformed\"")).expect("transformed group");
            if scale_strokes {
                let outer = own.map_or(Transform::scale(2.0, 3.0), |o| o.multiply(&Transform::scale(2.0, 3.0)));
                assert!(open_tag.contains(&format!(" transform=\"{}\"", matrix_value(&outer))), "W·M for ON: {svg}");
            } else if let Some(w_xf) = own {
                assert!(open_tag.contains(&format!(" transform=\"{}\"", matrix_value(&w_xf))), "W alone for OFF: {svg}");
            } else {
                assert!(!open_tag.contains(" transform=\""), "no transform for OFF without own: {svg}");
            }
            assert_eq!(svg_to_document(&svg).layers, doc.layers, "round trip, own={own:?}: {svg}");
        }
    }

    /// A transformed group with NO split attributes (hand-written, or from an
    /// older writer) reads its `transform` as the operation's matrix, with no
    /// wrapper transform: the same picture.
    #[test]
    fn a_transformed_group_without_the_split_reads_its_transform_as_the_matrix() {
        use crate::geometry::live::LiveVariant;
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape">
  <g inkscape:groupmode="layer" inkscape:label="L">
    <g data-jas-live="transformed" data-jas-scale-strokes="false" transform="matrix(2,0,0,3,0,0)">
      <rect x="4" y="4" width="16" height="16"/>
    </g>
  </g>
</svg>"#;
        let doc = svg_to_document(svg);
        let Some(Element::Live(LiveVariant::Transformed(t))) = doc.get_element(&vec![0, 0]) else {
            panic!("a wrapper: {:?}", doc.get_element(&vec![0, 0]));
        };
        assert_eq!(t.matrix, Transform::scale(2.0, 3.0));
        assert_eq!(t.common.transform, None);
        assert!(!t.scale_strokes);
        assert!(matches!(&*t.child, Element::Rect(r) if (r.x, r.width) == (3.0, 12.0)));
    }

    /// Row 594: Scale Strokes OFF saves mapped geometry for foreign viewers
    /// (with only the wrapper's own transform W on `<g>`, never M) and hides
    /// the original child in `<g display="none" data-jas-transformed-source="true">`
    /// so opening restores the live TransformedElem whole with no duplicate ids.
    #[test]
    fn scale_strokes_off_saves_drawn_geometry_and_round_trips_whole() {
        use crate::geometry::live::{LiveVariant, ReferenceElem, TransformedElem};
        let child = Element::Rect(RectElem {
            x: 3.0, y: 3.0, width: 12.0, height: 12.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))),
            stroke: Some(Stroke::new(Color::rgb(0.0, 0.0, 0.0), 3.0)),
            common: CommonProps { id: Some("c".into()), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        });
        // 1. No own transform: outer <g> has NO transform attr; drawn rect has mapped coords (8,12,32,48 px) and unscaled stroke (4 px).
        let w = TransformedElem::new(Rc::new(child.clone()), Transform::scale(2.0, 3.0), false);
        let doc = make_doc(vec![Element::Live(LiveVariant::Transformed(w))]);
        let svg = document_to_svg(&doc);
        let open_tag = svg.lines().find(|l| l.contains("data-jas-live=\"transformed\"")).expect("transformed group");
        assert!(!open_tag.contains(" transform=\""), "OFF without own transform must not put M on transform: {svg}");
        assert!(svg.contains("<rect x=\"8\" y=\"12\" width=\"32\" height=\"48\""), "drawn rect must hold mapped geometry: {svg}");
        assert!(svg.contains("stroke-width=\"4\""), "drawn rect must keep unscaled stroke width: {svg}");
        assert!(svg.contains("data-jas-transformed-source=\"true\""), "source child must ride hidden beside drawn shape: {svg}");
        assert_eq!(svg.matches("id=\"c\"").count(), 1, "drawn shape must not duplicate child id: {svg}");
        let mut hoisted_child = child.clone();
        hoisted_child.common_mut().id = None;
        let mut expected_w = TransformedElem::new(Rc::new(hoisted_child.clone()), Transform::scale(2.0, 3.0), false);
        expected_w.common.id = Some("c".into());
        assert_eq!(
            svg_to_document(&svg).layers,
            make_doc(vec![Element::Live(LiveVariant::Transformed(expected_w))]).layers,
            "round-trip must hoist legacy child id and restore operation whole: {svg}"
        );

        // 2. With own transform W: outer <g> carries transform="W" (not W*M) and round-trips whole.
        let mut moved = TransformedElem::new(Rc::new(child.clone()), Transform::scale(2.0, 3.0), false);
        moved.common.transform = Some(Transform::translate(6.0, 9.0));
        moved.common.id = Some("w".into());
        let doc2 = make_doc(vec![Element::Live(LiveVariant::Transformed(moved))]);
        let svg2 = document_to_svg(&doc2);
        let open2 = svg2.lines().find(|l| l.contains("data-jas-live=\"transformed\"")).expect("transformed group");
        assert!(open2.contains(&format!(" transform=\"{}\"", matrix_value(&Transform::translate(6.0, 9.0)))),
            "OFF with own transform must put W alone on transform: {svg2}");
        assert_eq!(svg_to_document(&svg2).layers, doc2.layers, "moved OFF round-trip: {svg2}");

        // 3. Sheared rect becomes a drawn <path>, but reopens as TransformedElem(Rect, shear, OFF).
        let sheared = TransformedElem::new(Rc::new(child.clone()), Transform::shear(0.5, 0.0), false);
        let doc3 = make_doc(vec![Element::Live(LiveVariant::Transformed(sheared))]);
        let svg3 = document_to_svg(&doc3);
        assert!(svg3.contains("<path d=\""), "sheared OFF rect draws as path for foreign viewers: {svg3}");
        let mut expected_sheared = TransformedElem::new(Rc::new(hoisted_child.clone()), Transform::shear(0.5, 0.0), false);
        expected_sheared.common.id = Some("c".into());
        assert_eq!(
            svg_to_document(&svg3).layers,
            make_doc(vec![Element::Live(LiveVariant::Transformed(expected_sheared))]).layers,
            "sheared OFF round-trip: {svg3}"
        );

        // 4. Nested OFF inside OFF draws once without nested source bloat and reopens nested whole.
        let inner = Element::Live(LiveVariant::Transformed(
            TransformedElem::new(Rc::new(child.clone()), Transform::scale(2.0, 1.0), false)
        ));
        let outer = Element::Live(LiveVariant::Transformed(
            TransformedElem::new(Rc::new(inner), Transform::scale(1.0, 3.0), false)
        ));
        let doc4 = make_doc(vec![outer]);
        let svg4 = document_to_svg(&doc4);
        assert!(svg4.contains("<rect x=\"8\" y=\"12\" width=\"32\" height=\"48\""), "nested OFF drawn geometry: {svg4}");
        let expected_inner = Element::Live(LiveVariant::Transformed(
            TransformedElem::new(Rc::new(hoisted_child), Transform::scale(2.0, 1.0), false)
        ));
        let mut expected_outer = TransformedElem::new(Rc::new(expected_inner), Transform::scale(1.0, 3.0), false);
        expected_outer.common.id = Some("c".into());
        assert_eq!(
            svg_to_document(&svg4).layers,
            make_doc(vec![Element::Live(LiveVariant::Transformed(expected_outer))]).layers,
            "nested OFF round-trip: {svg4}"
        );

        // 5. OFF wrapping a live copy (<use href="#o"/>) resolves and maps the original for foreign viewers.
        let master = Element::Rect(RectElem {
            x: 3.0, y: 3.0, width: 12.0, height: 12.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))),
            stroke: Some(Stroke::new(Color::rgb(0.0, 0.0, 0.0), 3.0)),
            common: CommonProps { id: Some("orig".into()), ..CommonProps::default() },
            fill_gradient: None, stroke_gradient: None,
        });
        let copy = Element::Live(LiveVariant::Reference(ReferenceElem::new(
            crate::geometry::live::ElementRef("orig".into()), CommonProps::default(),
        )));
        let scaled_copy = Element::Live(LiveVariant::Transformed(
            TransformedElem::new(Rc::new(copy), Transform::scale(2.0, 3.0), false)
        ));
        let mut doc5 = make_doc(vec![scaled_copy]);
        doc5.symbols = vec![master];
        let svg5 = document_to_svg(&doc5);
        assert!(svg5.contains("<rect x=\"8\" y=\"12\" width=\"32\" height=\"48\""), "OFF live copy drawn geometry: {svg5}");
        assert_eq!(svg_to_document(&svg5).layers, doc5.layers, "OFF live copy round-trip: {svg5}");
    }

    #[test]
    fn plain_stroke_emits_no_jas_arrow_attrs() {
        // Byte-cleanliness: a stroke with no arrowheads emits none of the
        // jas:arrow attributes (clean SVG for ordinary strokes).
        let stroke = Stroke::new(Color::rgb(0.0, 0.0, 0.0), 1.0);
        let doc = make_doc(vec![Element::Line(LineElem {
            x1: 0.0, y1: 0.0, x2: 50.0, y2: 50.0,
            stroke: Some(stroke),
            width_points: vec![],
            common: CommonProps::default(),
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        assert!(!svg.contains("jas:start-arrow"), "{svg}");
        assert!(!svg.contains("jas:end-arrow"), "{svg}");
        assert!(!svg.contains("jas:arrow-align"), "{svg}");
    }

    #[test]
    fn plain_svg_import_defaults_arrows_to_none() {
        // Cross-tool: plain SVG (no jas attrs) parses to no arrows.
        let svg = r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><line x1="0" y1="0" x2="100" y2="0" stroke="black" stroke-width="2"/></svg>"#;
        let doc = svg_to_document(svg);
        let children = doc.layers[0].children().unwrap();
        if let Element::Line(l) = &*children[0] {
            let s = l.stroke.unwrap();
            assert_eq!(s.start_arrow, Arrowhead::None);
            assert_eq!(s.end_arrow, Arrowhead::None);
            assert_eq!(s.start_arrow_scale, 100.0);
            assert_eq!(s.end_arrow_scale, 100.0);
            assert_eq!(s.arrow_align, ArrowAlign::TipAtEnd);
        } else {
            panic!("expected Line");
        }
    }

    #[test]
    fn roundtrip_fill_opacity() {
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 10.0, y: 20.0, width: 30.0, height: 40.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill { color: Color::rgb(1.0, 0.0, 0.0), opacity: 0.5 }),
            stroke: None, common: CommonProps::default(),
                    fill_gradient: None,
            stroke_gradient: None,
        })]);
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        if let Element::Rect(r) = &*children[0] {
            assert!((r.fill.unwrap().opacity - 0.5).abs() < 0.01, "opacity={}", r.fill.unwrap().opacity);
        } else {
            panic!("expected Rect");
        }
    }

    /// ⭐ A FONT SIZE READS ITS UNIT. `font-size="16px"` is 16 user units, as
    /// a bare `16` is, and `12pt` is 16 px; both readers took the attribute
    /// with a bare number parse, so a unit made the element's size the 16
    /// default and a tspan's size none. Each expectation is the unitless
    /// reading of the same length, so no number here is typed by hand.
    #[test]
    fn a_font_size_with_a_unit_reads_as_the_same_length_without_one() {
        let text = |el: &str, ts: &str| {
            let doc = svg_to_document(&format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><text x="0" y="20" font-size="{el}"><tspan font-size="{ts}">a</tspan><tspan>b</tspan></text></svg>"#));
            match &doc.layers[0] {
                Element::Layer(l) => match &*l.children[0] {
                    Element::Text(t) => (t.font_size, t.tspans[0].font_size),
                    other => panic!("expected Text, got {other:?}"),
                },
                other => panic!("expected Layer, got {other:?}"),
            }
        };
        let bare = text("16", "16");
        // The control moves: a different bare number reads differently.
        assert_ne!(text("9", "9"), bare, "the reader must see the attribute at all");
        assert_eq!(text("16px", "16px"), bare, "px is a user unit");
        assert_eq!(text("12pt", "12pt"), bare, "12pt is 16px");
        assert_eq!(text(" 16px ", " 16px "), bare, "whitespace around");
        assert_eq!(text("16 px", "16 px"), (bare.0, None), "space before unit is invalid");
        // Off the element's 16 default, which a dropped unit falls back to.
        assert_eq!(text("12px", "12px"), text("12", "12"), "px off the default");
        assert_eq!(text("9pt", "9pt"), text("12", "12"), "9pt is 12px, off the default");
        // A relative size is the parent's, scaled: the text's is the default 16,
        // the tspan's is the text's.
        assert_eq!(text("1.5em", "200%"), text("24", "48"));
        // A word that is no size leaves the default, and the tspan none.
        assert_eq!(text("auto", "auto"), (bare.0, None));
    }

    // ── tspan rotate roundtrip ───────────────────────────────────────

    /// Build a minimal SVG string of the form produced by our writer,
    /// wrapping a single `<text>` with the given tspan children.
    fn tspan_svg_doc(tspan_markup: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><text x="0" y="20" font-family="sans-serif" font-size="12" fill="none" stroke="none" xml:space="preserve">{}</text></svg>"#,
            tspan_markup
        )
    }

    /// EVERY tspan field survives a save and reopen (SVG is the save format,
    /// and the clipboard's): a range's baseline shift, case, small caps,
    /// tracking, leading, language and the rest were written by nothing and
    /// read by nothing, so they vanished on Save. The literal names every
    /// field and has no `..`, so a NEW field does not compile here until it
    /// is given a value and so a round trip; `id` is the only field the file
    /// does not carry (it is in-memory, renumbered on load).
    /// A tspan with EVERY field set. The literal names every field and has
    /// no `..`, so a NEW field does not compile here until it is given a
    /// value, and so a round trip in each arm that uses it.
    fn every_field_tspan() -> crate::geometry::tspan::Tspan {
        use crate::geometry::tspan::Tspan;
        Tspan {
            id: 0,
            content: "Word".into(),
            baseline_shift: Some(3.5),
            dx: Some(0.25),
            fill: Some(crate::geometry::tspan::TspanFill::Paint(Fill {
                color: Color::rgb(1.0, 0.0, 0.0),
                opacity: 0.5,
            })),
            stroke: Some(crate::geometry::tspan::TspanStroke::Paint(Stroke {
                color: Color::rgb(0.0, 0.0, 1.0),
                width: 3.0,
                linecap: LineCap::Round,
                linejoin: LineJoin::Bevel,
                miter_limit: 6.0,
                align: StrokeAlign::Inside,
                dash_pattern: [6.0, 3.0, 0.0, 0.0, 0.0, 0.0],
                dash_len: 2,
                dash_offset: 1.5,
                dash_align_anchors: true,
                start_arrow: Arrowhead::None,
                end_arrow: Arrowhead::None,
                start_arrow_scale: 100.0,
                end_arrow_scale: 100.0,
                arrow_align: ArrowAlign::TipAtEnd,
                opacity: 0.75,
            })),
            font_family: Some("Helvetica".into()),
            font_size: Some(12.0),
            font_style: Some("italic".into()),
            font_variant: Some("small-caps".into()),
            font_weight: Some("bold".into()),
            jas_aa_mode: Some("crisp".into()),
            jas_fractional_widths: Some(false),
            jas_kerning_mode: Some("optical".into()),
            jas_no_break: Some(true),
            jas_role: Some("paragraph".into()),
            jas_left_indent: Some(4.0),
            jas_right_indent: Some(5.0),
            jas_hyphenate: Some(true),
            jas_hanging_punctuation: Some(true),
            jas_list_style: Some("bullet-disc".into()),
            text_align: Some("center".into()),
            text_align_last: Some("left".into()),
            text_indent: Some(6.0),
            jas_space_before: Some(7.0),
            jas_space_after: Some(8.0),
            jas_word_spacing_min: Some(80.0),
            jas_word_spacing_desired: Some(100.0),
            jas_word_spacing_max: Some(133.0),
            jas_letter_spacing_min: Some(-5.0),
            jas_letter_spacing_desired: Some(0.0),
            jas_letter_spacing_max: Some(5.0),
            jas_glyph_scaling_min: Some(98.0),
            jas_glyph_scaling_desired: Some(100.0),
            jas_glyph_scaling_max: Some(102.0),
            jas_auto_leading: Some(120.0),
            jas_single_word_justify: Some("left".into()),
            jas_hyphenate_min_word: Some(6.0),
            jas_hyphenate_min_before: Some(2.0),
            jas_hyphenate_min_after: Some(3.0),
            jas_hyphenate_limit: Some(2.0),
            jas_hyphenate_zone: Some(36.0),
            jas_hyphenate_bias: Some(1.0),
            jas_hyphenate_capitalized: Some(false),
            letter_spacing: Some(0.1),
            line_height: Some(1.5),
            rotate: Some(15.0),
            style_name: Some("Condensed Bold".into()),
            text_decoration: Some(vec!["line-through".into(), "underline".into()]),
            text_rendering: Some("optimizeLegibility".into()),
            text_transform: Some("uppercase".into()),
            transform: Some(Transform { a: 1.5, b: 0.0, c: 0.0, d: 0.8, e: 0.0, f: 0.0 }),
            xml_lang: Some("fr".into()),
        }
    }

    #[test]
    fn every_tspan_field_survives_a_save_and_reopen() {
        use crate::geometry::tspan::Tspan;
        let t = every_field_tspan();
        let doc = svg_to_document(&tspan_svg_doc(&tspan_svg(&t)));
        let children = doc.layers[0].children().unwrap();
        let Element::Text(back) = &*children[0] else { panic!("expected Text") };
        assert_eq!(back.tspans.len(), 1, "{:?}", back.tspans);
        let got = Tspan { id: t.id, ..back.tspans[0].clone() };
        assert_eq!(got, t, "written: {}", tspan_svg(&t));
        // Through the DOCUMENT writer Save uses, and back again.
        let again = svg_to_document(&document_to_svg(&doc));
        let Element::Text(saved) = &*again.layers[0].children().unwrap()[0] else { panic!("expected Text") };
        assert_eq!(Tspan { id: t.id, ..saved.tspans[0].clone() }, t, "saved: {}", document_to_svg(&doc));
        // And ONE field alone on a text's only tspan, which the writer could
        // otherwise take for an override-free flat text: each survives.
        let alone: [(&str, Tspan); 7] = [
            ("baseline shift", Tspan { content: "W".into(), baseline_shift: Some(-2.0), ..Tspan::default_tspan() }),
            ("all caps", Tspan { content: "W".into(), text_transform: Some("uppercase".into()), ..Tspan::default_tspan() }),
            ("language", Tspan { content: "W".into(), xml_lang: Some("de".into()), ..Tspan::default_tspan() }),
            ("fill paint", Tspan { content: "W".into(), fill: Some(crate::geometry::tspan::TspanFill::Paint(Fill::new(Color::rgb(1.0, 0.0, 0.0)))), ..Tspan::default_tspan() }),
            ("fill none", Tspan { content: "W".into(), fill: Some(crate::geometry::tspan::TspanFill::None), ..Tspan::default_tspan() }),
            ("stroke paint", Tspan { content: "W".into(), stroke: Some(crate::geometry::tspan::TspanStroke::Paint(Stroke::new(Color::rgb(0.0, 1.0, 0.0), 3.0))), ..Tspan::default_tspan() }),
            ("stroke none", Tspan { content: "W".into(), stroke: Some(crate::geometry::tspan::TspanStroke::None), ..Tspan::default_tspan() }),
        ];
        for (name, one) in alone {
            let d = svg_to_document(&tspan_svg_doc(&tspan_svg(&one)));
            let d2 = svg_to_document(&document_to_svg(&d));
            let Element::Text(x) = &*d2.layers[0].children().unwrap()[0] else { panic!("expected Text") };
            assert_eq!(Tspan { id: one.id, ..x.tspans[0].clone() }, one, "{name} alone");
        }
    }

    /// The clipboard's `image/svg+xml` fragment carries "the same tspans
    /// serialized per the SVG serialization rules" (TSPAN.md "Cut / copy"):
    /// each tspan exactly as the DOCUMENT writes it, under a `<text>` root
    /// that declares the `jas:` prefix its attributes use. The fragment had
    /// its own writer, which spelled a font size in pt where the document
    /// writes px, a baseline shift, dx and tracking with no unit, dropped
    /// `transform`, and used `jas:` with no declaration, so a
    /// namespace-aware reader refused the whole fragment.
    #[test]
    fn the_clipboard_fragment_is_the_documents_tspans() {
        use crate::geometry::tspan::{Tspan, tspans_from_svg_fragment, tspans_to_svg_fragment};
        let t = every_field_tspan();
        let plain = Tspan { content: "<&> next".into(), ..Tspan::default_tspan() };
        let frag = tspans_to_svg_fragment(&[t.clone(), plain.clone()]);
        let root = r#"<text xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" xml:space="preserve">"#;
        assert_eq!(frag, format!("{root}{}{}</text>", tspan_svg(&t), tspan_svg(&plain)));
        let back = tspans_from_svg_fragment(&frag).expect("the fragment reads");
        assert_eq!(back.len(), 2, "{back:?}");
        assert_eq!((back[0].id, back[1].id), (0, 1));
        assert_eq!(Tspan { id: t.id, ..back[0].clone() }, t, "fragment: {frag}");
        assert_eq!(Tspan { id: plain.id, ..back[1].clone() }, plain, "fragment: {frag}");
    }

    /// A fragment another application writes is read as the document reader
    /// reads its file: a bare length is in user units (px), so 16 is a
    /// 12 pt size and a 4 px raise is 3 pt; a tracking in em is read.
    #[test]
    fn a_foreign_clipboard_fragment_reads_its_lengths_as_a_file_does() {
        use crate::geometry::tspan::tspans_from_svg_fragment;
        let frag = r#"<svg xmlns="http://www.w3.org/2000/svg"><text><tspan font-size="16" baseline-shift="4" letter-spacing="0.1em">A</tspan></text></svg>"#;
        let back = tspans_from_svg_fragment(frag).expect("the fragment reads");
        assert_eq!(back.len(), 1, "{back:?}");
        assert_eq!(back[0].content, "A");
        assert_eq!(back[0].font_size, Some(12.0));
        assert_eq!(back[0].baseline_shift, Some(3.0));
        assert_eq!(back[0].letter_spacing, Some(0.1));
        assert!(tspans_from_svg_fragment("<span>hi</span>").is_none());
        assert!(tspans_from_svg_fragment(r#"<text xmlns="http://www.w3.org/2000/svg">hi</text>"#).is_none());
    }

    #[test]
    fn tspan_svg_emits_rotate_attribute() {
        use crate::geometry::tspan::Tspan;
        let t = Tspan { content: "X".into(), rotate: Some(45.0),
                        ..Tspan::default_tspan() };
        let svg = tspan_svg(&t);
        assert!(svg.contains(r#"rotate="45""#), "got: {}", svg);
    }

    #[test]
    fn svg_single_value_rotate_roundtrips() {
        let svg = tspan_svg_doc(r#"<tspan rotate="30">abc</tspan>"#);
        let doc = svg_to_document(&svg);
        let children = doc.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        assert_eq!(t.tspans.len(), 1);
        assert_eq!(t.tspans[0].content, "abc");
        assert_eq!(t.tspans[0].rotate, Some(30.0));
    }

    /// A tspan's content keeps its LEADING whitespace: `<tspan> world</tspan>`
    /// after `<tspan>Hello</tspan>` is "Hello world", not "Helloworld". The
    /// XML reader trimmed the start of every text run, so a range-styled word
    /// lost the space before it on import, and so on every save and reopen;
    /// Swift's parser keeps it. Indentation between elements (a run of only
    /// whitespace before a tag) is still skipped, and the round trip through
    /// the writer is the second arm.
    #[test]
    fn a_tspan_keeps_its_leading_whitespace_on_import() {
        let svg = tspan_svg_doc(r#"<tspan>Hello</tspan><tspan font-weight="bold"> world</tspan><tspan>  two</tspan>"#);
        let doc = svg_to_document(&svg);
        let Element::Text(t) = &*doc.layers[0].children().unwrap()[0] else { panic!("expected Text"); };
        let contents: Vec<&str> = t.tspans.iter().map(|x| x.content.as_str()).collect();
        assert_eq!(contents, vec!["Hello", " world", "  two"]);
        // Through the writer and back: the spaces survive a save and reopen.
        let again = svg_to_document(&document_to_svg(&doc));
        let Element::Text(t2) = &*again.layers[0].children().unwrap()[0] else { panic!("expected Text"); };
        let contents2: Vec<&str> = t2.tspans.iter().map(|x| x.content.as_str()).collect();
        assert_eq!(contents2, contents);
        // Indentation between elements is not content.
        let indented = "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\">\n  <g>\n    <rect x=\"0\" y=\"0\" width=\"1\" height=\"1\"/>\n  </g>\n</svg>";
        let d = svg_to_document(indented);
        assert_eq!(d.layers.len(), 1, "an indented document still imports one layer");
    }

    #[test]
    fn svg_multi_value_rotate_splits_into_per_glyph_tspans() {
        // rotate="a b c" on a 3-char tspan → three tspans, each
        // carrying one glyph and its own rotate angle.
        let svg = tspan_svg_doc(r#"<tspan rotate="45 90 0">abc</tspan>"#);
        let doc = svg_to_document(&svg);
        let children = doc.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        assert_eq!(t.tspans.len(), 3);
        assert_eq!(t.tspans[0].content, "a");
        assert_eq!(t.tspans[0].rotate, Some(45.0));
        assert_eq!(t.tspans[1].content, "b");
        assert_eq!(t.tspans[1].rotate, Some(90.0));
        assert_eq!(t.tspans[2].content, "c");
        assert_eq!(t.tspans[2].rotate, Some(0.0));
    }

    #[test]
    fn svg_multi_value_rotate_reuses_last_for_extra_glyphs() {
        // SVG spec: "rotate" with fewer values than glyphs reuses
        // the last value for the remainder.
        let svg = tspan_svg_doc(r#"<tspan rotate="45 90">abcd</tspan>"#);
        let doc = svg_to_document(&svg);
        let children = doc.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        assert_eq!(t.tspans.len(), 4);
        assert_eq!(t.tspans[0].rotate, Some(45.0));
        assert_eq!(t.tspans[1].rotate, Some(90.0));
        assert_eq!(t.tspans[2].rotate, Some(90.0));
        assert_eq!(t.tspans[3].rotate, Some(90.0));
    }

    /// TSPAN.md, SVG serialization: a nested tspan is flattened into the text's
    /// list, and says what the one around it says unless it says otherwise.
    /// Until 2026-12-18 its letters were dropped here and run into the outer
    /// tspan in JasSwift. The shared vector is `foreign_text.svg`.
    #[test]
    fn a_nested_tspan_is_flattened_into_the_texts_list() {
        let svg = tspan_svg_doc(r#"<tspan font-weight="bold">a<tspan font-style="italic">b</tspan>c</tspan>"#);
        let doc = svg_to_document(&svg);
        let Element::Text(t) = &*doc.layers[0].children().unwrap()[0] else { panic!("expected Text"); };
        let got: Vec<_> = t.tspans.iter()
            .map(|t| (t.id, t.content.as_str(), t.font_weight.as_deref(), t.font_style.as_deref())).collect();
        assert_eq!(got, [(0, "a", Some("bold"), None), (1, "b", Some("bold"), Some("italic")), (2, "c", Some("bold"), None)]);
    }

    #[test]
    fn svg_phase1b1_attrs_round_trip_through_document() {
        // Phase 1b1: a wrapper tspan carrying the 5 remaining
        // panel-surface paragraph attrs round-trips through the
        // document SVG: text-align, text-align-last, text-indent
        // (signed), jas:space-before, jas:space-after.
        use crate::geometry::tspan::Tspan;
        let mut doc = Document::default();
        let mut t = crate::geometry::element::empty_text_elem(10.0, 20.0, 0.0, 0.0);
        let mut wrapper = Tspan::default_tspan();
        wrapper.id = 0;
        wrapper.jas_role = Some("paragraph".into());
        wrapper.text_align = Some("justify".into());
        wrapper.text_align_last = Some("left".into());
        wrapper.text_indent = Some(-18.0);
        wrapper.jas_space_before = Some(6.0);
        wrapper.jas_space_after = Some(12.0);
        t.tspans = vec![
            wrapper,
            Tspan { id: 1, content: "hello".into(), ..Tspan::default_tspan() },
        ];
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Text(t)));
        let svg = document_to_svg(&doc);
        assert!(svg.contains(r#"text-align="justify""#),
                "expected text-align in serialised SVG, got: {}", svg);
        assert!(svg.contains(r#"text-align-last="left""#));
        assert!(svg.contains(r#"text-indent="-18""#));
        assert!(svg.contains(r#"jas:space-before="6""#));
        assert!(svg.contains(r#"jas:space-after="12""#));
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        let w = &t.tspans[0];
        assert_eq!(w.text_align.as_deref(), Some("justify"));
        assert_eq!(w.text_align_last.as_deref(), Some("left"));
        assert_eq!(w.text_indent, Some(-18.0));
        assert_eq!(w.jas_space_before, Some(6.0));
        assert_eq!(w.jas_space_after, Some(12.0));
    }

    #[test]
    fn svg_phase3b_attrs_round_trip_through_document() {
        // Phase 3b: a wrapper tspan carrying the 5 panel-surface
        // paragraph attrs round-trips through the document SVG.
        use crate::geometry::tspan::Tspan;
        let mut doc = Document::default();
        let mut t = crate::geometry::element::empty_text_elem(10.0, 20.0, 0.0, 0.0);
        let mut wrapper = Tspan::default_tspan();
        wrapper.id = 0;
        wrapper.jas_role = Some("paragraph".into());
        wrapper.jas_left_indent = Some(18.0);
        wrapper.jas_right_indent = Some(9.0);
        wrapper.jas_hyphenate = Some(true);
        wrapper.jas_hanging_punctuation = Some(true);
        wrapper.jas_list_style = Some("num-decimal".into());
        t.tspans = vec![
            wrapper,
            Tspan { id: 1, content: "hello".into(), ..Tspan::default_tspan() },
        ];
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Text(t)));
        let svg = document_to_svg(&doc);
        assert!(svg.contains(r#"jas:left-indent="18""#),
                "expected left-indent in serialised SVG, got: {}", svg);
        assert!(svg.contains(r#"jas:right-indent="9""#));
        assert!(svg.contains(r#"jas:hyphenate="true""#));
        assert!(svg.contains(r#"jas:hanging-punctuation="true""#));
        assert!(svg.contains(r#"jas:list-style="num-decimal""#));
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        assert_eq!(t.tspans.len(), 2);
        let w = &t.tspans[0];
        assert_eq!(w.jas_role.as_deref(), Some("paragraph"));
        assert_eq!(w.jas_left_indent, Some(18.0));
        assert_eq!(w.jas_right_indent, Some(9.0));
        assert_eq!(w.jas_hyphenate, Some(true));
        assert_eq!(w.jas_hanging_punctuation, Some(true));
        assert_eq!(w.jas_list_style.as_deref(), Some("num-decimal"));
    }

    /// jas's attributes are written as `jas:<name>` under the declared
    /// `xmlns:jas`, a valid XML QName. Until 2026-10-15 they were written
    /// `urn:jas:1:<name>`, an undeclared prefix, which a strict XML reader
    /// (Swift's XMLDocument) refuses for the WHOLE file: the document opened
    /// empty. Old files keep that spelling, so the reader accepts both.
    #[test]
    fn jas_attributes_are_valid_qnames_and_the_old_spelling_still_reads() {
        use crate::geometry::tspan::Tspan;
        let mut doc = Document::default();
        let mut t = crate::geometry::element::empty_text_elem(10.0, 20.0, 200.0, 80.0);
        t.tspans = vec![
            Tspan { id: 0, jas_role: Some("paragraph".into()), jas_word_spacing_min: Some(70.0),
                    ..Tspan::default_tspan() },
            Tspan { id: 1, content: "hello".into(), ..Tspan::default_tspan() },
        ];
        doc.layers[0].children_mut().unwrap().push(std::rc::Rc::new(Element::Text(t)));
        let svg = document_to_svg(&doc);
        assert!(svg.contains(r#" jas:role="paragraph""#), "the new spelling: {svg}");
        assert!(!svg.contains("urn:jas:1:"), "no undeclared-prefix attribute names remain: {svg}");
        assert!(svg.contains(r#"xmlns:jas="urn:jas:1""#), "the prefix is declared: {svg}");
        // Built in pieces so a mechanical rewrite of the old spelling cannot
        // turn this arm into a no-op (it did once, the same afternoon).
        const OLD_SPELLING: &str = concat!(" urn", ":jas:1:");
        let old = svg.replace(" jas:", OLD_SPELLING);
        assert!(old.contains(r#"urn:jas:1:role="paragraph""#) && old != svg, "the control: the old spelling was made");
        for (label, text) in [("new", svg.clone()), ("old", svg.replace(" jas:", OLD_SPELLING))] {
            let back = svg_to_document(&text);
            let children = back.layers[0].children().unwrap();
            let Element::Text(t) = &*children[0] else { panic!("{label}: expected Text") };
            assert_eq!(t.tspans[0].jas_role.as_deref(), Some("paragraph"), "{label}");
            assert_eq!(t.tspans[0].jas_word_spacing_min, Some(70.0), "{label}");
        }
    }

    #[test]
    fn svg_jas_role_paragraph_roundtrips_through_document() {
        // Phase 1a: a <tspan jas:role="paragraph"> in document SVG
        // parses with jas_role=Some("paragraph") and serialises back
        // with the role attribute preserved.
        use crate::geometry::tspan::Tspan;
        let mut doc = Document::default();
        let mut t = crate::geometry::element::empty_text_elem(10.0, 20.0, 0.0, 0.0);
        t.tspans = vec![
            Tspan {
                id: 0,
                jas_role: Some("paragraph".into()),
                ..Tspan::default_tspan()
            },
            Tspan {
                id: 1,
                content: "hello".into(),
                ..Tspan::default_tspan()
            },
        ];
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Text(t)));
        let svg = document_to_svg(&doc);
        assert!(svg.contains(r#"jas:role="paragraph""#),
                "expected jas:role in serialised SVG, got: {}", svg);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        // The wrapper tspan and the content tspan both round-trip.
        assert_eq!(t.tspans.len(), 2);
        assert_eq!(t.tspans[0].jas_role.as_deref(), Some("paragraph"));
        assert!(t.tspans[1].jas_role.is_none());
        assert_eq!(t.tspans[1].content, "hello");
    }

    #[test]
    fn svg_per_glyph_tspan_rotate_roundtrip() {
        // Build a doc with three per-glyph tspans and verify the
        // emitted SVG preserves each rotate value (emits separate
        // <tspan rotate="N">x</tspan> elements).
        let mut doc = Document::default();
        let mut t = crate::geometry::element::empty_text_elem(10.0, 20.0, 0.0, 0.0);
        use crate::geometry::tspan::Tspan;
        t.tspans = vec![
            Tspan { id: 0, content: "a".into(), rotate: Some(45.0),
                    ..Tspan::default_tspan() },
            Tspan { id: 1, content: "b".into(), rotate: Some(90.0),
                    ..Tspan::default_tspan() },
            Tspan { id: 2, content: "c".into(), rotate: Some(0.0),
                    ..Tspan::default_tspan() },
        ];
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Text(t)));
        let svg = document_to_svg(&doc);
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        assert_eq!(t.tspans.len(), 3);
        assert_eq!(t.tspans[0].rotate, Some(45.0));
        assert_eq!(t.tspans[1].rotate, Some(90.0));
        assert_eq!(t.tspans[2].rotate, Some(0.0));
    }

    #[test]
    fn svg_phase8_justification_attrs_round_trip_through_document() {
        // Phase 1b2 / Phase 8: 11 Justification dialog attrs on a
        // paragraph wrapper round-trip through document SVG.
        use crate::geometry::tspan::Tspan;
        let mut doc = Document::default();
        let mut t = crate::geometry::element::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut wrapper = Tspan::default_tspan();
        wrapper.id = 0;
        wrapper.jas_role = Some("paragraph".into());
        wrapper.jas_word_spacing_min = Some(75.0);
        wrapper.jas_word_spacing_desired = Some(95.0);
        wrapper.jas_word_spacing_max = Some(150.0);
        wrapper.jas_letter_spacing_min = Some(-5.0);
        wrapper.jas_letter_spacing_desired = Some(0.0);
        wrapper.jas_letter_spacing_max = Some(10.0);
        wrapper.jas_glyph_scaling_min = Some(95.0);
        wrapper.jas_glyph_scaling_desired = Some(100.0);
        wrapper.jas_glyph_scaling_max = Some(105.0);
        wrapper.jas_auto_leading = Some(140.0);
        wrapper.jas_single_word_justify = Some("left".into());
        t.tspans = vec![
            wrapper,
            Tspan { id: 1, content: "x".into(), ..Tspan::default_tspan() },
        ];
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Text(t)));
        let svg = document_to_svg(&doc);
        // Spot-check a few attributes appear with the jas: prefix.
        assert!(svg.contains(r#"jas:word-spacing-min="75""#));
        assert!(svg.contains(r#"jas:letter-spacing-desired="0""#));
        assert!(svg.contains(r#"jas:glyph-scaling-max="105""#));
        assert!(svg.contains(r#"jas:auto-leading="140""#));
        assert!(svg.contains(r#"jas:single-word-justify="left""#));
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        let w = &t.tspans[0];
        assert_eq!(w.jas_word_spacing_min, Some(75.0));
        assert_eq!(w.jas_word_spacing_desired, Some(95.0));
        assert_eq!(w.jas_word_spacing_max, Some(150.0));
        assert_eq!(w.jas_letter_spacing_min, Some(-5.0));
        assert_eq!(w.jas_letter_spacing_desired, Some(0.0));
        assert_eq!(w.jas_letter_spacing_max, Some(10.0));
        assert_eq!(w.jas_glyph_scaling_min, Some(95.0));
        assert_eq!(w.jas_glyph_scaling_desired, Some(100.0));
        assert_eq!(w.jas_glyph_scaling_max, Some(105.0));
        assert_eq!(w.jas_auto_leading, Some(140.0));
        assert_eq!(w.jas_single_word_justify.as_deref(), Some("left"));
    }

    #[test]
    fn svg_phase9_hyphenation_attrs_round_trip_through_document() {
        // Phase 1b3 / Phase 9: 7 Hyphenation dialog attrs on a
        // paragraph wrapper round-trip through document SVG.
        use crate::geometry::tspan::Tspan;
        let mut doc = Document::default();
        let mut t = crate::geometry::element::empty_text_elem(0.0, 0.0, 0.0, 0.0);
        let mut wrapper = Tspan::default_tspan();
        wrapper.id = 0;
        wrapper.jas_role = Some("paragraph".into());
        wrapper.jas_hyphenate_min_word = Some(6.0);
        wrapper.jas_hyphenate_min_before = Some(3.0);
        wrapper.jas_hyphenate_min_after = Some(2.0);
        wrapper.jas_hyphenate_limit = Some(2.0);
        wrapper.jas_hyphenate_zone = Some(36.0);
        wrapper.jas_hyphenate_bias = Some(0.5);
        wrapper.jas_hyphenate_capitalized = Some(true);
        t.tspans = vec![
            wrapper,
            Tspan { id: 1, content: "x".into(), ..Tspan::default_tspan() },
        ];
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Text(t)));
        let svg = document_to_svg(&doc);
        assert!(svg.contains(r#"jas:hyphenate-min-word="6""#));
        assert!(svg.contains(r#"jas:hyphenate-min-before="3""#));
        assert!(svg.contains(r#"jas:hyphenate-min-after="2""#));
        assert!(svg.contains(r#"jas:hyphenate-limit="2""#));
        assert!(svg.contains(r#"jas:hyphenate-zone="36""#));
        assert!(svg.contains(r#"jas:hyphenate-bias="0.5""#));
        assert!(svg.contains(r#"jas:hyphenate-capitalized="true""#));
        let doc2 = svg_to_document(&svg);
        let children = doc2.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text"); };
        let w = &t.tspans[0];
        assert_eq!(w.jas_hyphenate_min_word, Some(6.0));
        assert_eq!(w.jas_hyphenate_min_before, Some(3.0));
        assert_eq!(w.jas_hyphenate_min_after, Some(2.0));
        assert_eq!(w.jas_hyphenate_limit, Some(2.0));
        assert_eq!(w.jas_hyphenate_zone, Some(36.0));
        assert_eq!(w.jas_hyphenate_bias, Some(0.5));
        assert_eq!(w.jas_hyphenate_capitalized, Some(true));
    }

    #[test]
    fn common_name_round_trips_through_svg() {
        // Element name persists through document_to_svg →
        // svg_to_document. Tests Group + Rect to cover both the
        // open/close container writer and the self-closing shape
        // writer paths.
        use crate::geometry::element::{
            CommonProps, GroupElem, RectElem, Color, Fill,
        };
        let mut rect = RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        };
        rect.common.name = Some("My Rect".into());
        let mut group = GroupElem {
            children: vec![std::rc::Rc::new(Element::Rect(rect))],
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
        };
        group.common.name = Some("My Group".into());
        let mut doc = Document::default();
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Group(group)));
        let svg = document_to_svg(&doc);
        assert!(
            svg.contains(r#"inkscape:label="My Rect""#),
            "rect inkscape:label not in SVG: {svg}",
        );
        assert!(
            svg.contains(r#"inkscape:label="My Group""#),
            "group inkscape:label not in SVG: {svg}",
        );
        let parsed = svg_to_document(&svg);
        // Layer 0 → Group → Rect.
        let group_elem = parsed.layers[0].children().unwrap()[0].as_ref();
        assert_eq!(
            group_elem.common().name.as_deref(),
            Some("My Group"),
            "round-trip lost group name",
        );
        let rect_elem = group_elem.children().unwrap()[0].as_ref();
        assert_eq!(
            rect_elem.common().name.as_deref(),
            Some("My Rect"),
            "round-trip lost rect name",
        );
    }

    #[test]
    fn common_id_round_trips_through_svg() {
        // Element id (stable identity) persists through
        // document_to_svg → svg_to_document for every element kind whose
        // SVG writer hand-inlines its attributes: Group + Rect (the
        // open/close container and self-closing shape paths) AND the text
        // family (Text/TextPath), whose writers historically omitted id.
        // The Text case also carries a transform to pin the sibling fix —
        // the Text writer previously dropped `transform` as well.
        use crate::geometry::element::{
            CommonProps, GroupElem, RectElem, TextElem, TextPathElem,
            Color, Fill, Transform, PathCommand,
        };
        let mut rect = RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        };
        rect.common.id = Some("rect-1".into());
        let mut group = GroupElem {
            children: vec![std::rc::Rc::new(Element::Rect(rect))],
            isolated_blending: false, knockout_group: false,
            common: CommonProps::default(),
        };
        group.common.id = Some("group-1".into());

        let mut text = TextElem::from_string(
            10.0, 20.0, "Hi", "sans-serif", 16.0,
            "normal", "normal", "none", 0.0, 0.0,
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        text.common.id = Some("text-1".into());
        text.common.transform = Some(Transform::translate(5.0, 7.0));

        let mut text_path = TextPathElem::from_string(
            vec![
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 50.0, y: 0.0 },
            ],
            "Hi", 0.0, "sans-serif", 16.0,
            "normal", "normal", "none",
            Some(Fill::new(Color::BLACK)), None, CommonProps::default(),
        );
        text_path.common.id = Some("textpath-1".into());

        let mut doc = Document::default();
        {
            let kids = doc.layers[0].children_mut().unwrap();
            kids.push(std::rc::Rc::new(Element::Group(group)));
            kids.push(std::rc::Rc::new(Element::Text(text)));
            kids.push(std::rc::Rc::new(Element::TextPath(text_path)));
        }
        let svg = document_to_svg(&doc);
        for id in ["rect-1", "group-1", "text-1", "textpath-1"] {
            assert!(
                svg.contains(&format!("id=\"{id}\"")),
                "id {id} not in SVG: {svg}",
            );
        }
        let parsed = svg_to_document(&svg);
        // Layer 0 → [Group → Rect, Text, TextPath].
        let kids = parsed.layers[0].children().unwrap();
        let group_elem = kids[0].as_ref();
        assert_eq!(
            group_elem.common().id.as_deref(),
            Some("group-1"),
            "round-trip lost group id",
        );
        let rect_elem = group_elem.children().unwrap()[0].as_ref();
        assert_eq!(
            rect_elem.common().id.as_deref(),
            Some("rect-1"),
            "round-trip lost rect id",
        );
        let text_elem = kids[1].as_ref();
        assert_eq!(
            text_elem.common().id.as_deref(),
            Some("text-1"),
            "round-trip lost text id",
        );
        assert!(
            text_elem.common().transform.is_some(),
            "round-trip lost text transform",
        );
        let tp_elem = kids[2].as_ref();
        assert_eq!(
            tp_elem.common().id.as_deref(),
            Some("textpath-1"),
            "round-trip lost textPath id",
        );
    }

    #[test]
    fn import_dedupes_duplicate_ids() {
        // Foreign input can carry duplicate ids (SVG requires unique ids
        // but the world doesn't enforce it). Import normalizes to the
        // unique-id invariant: first occurrence in pre-order keeps the id,
        // later duplicates are cleared. See REFERENCE_GRAPH.md §2.5.
        let svg = r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" viewBox="0 0 192 96"><g inkscape:groupmode="layer" inkscape:label="Layer 1"><rect x="0" y="0" width="96" height="96" fill="rgb(255,0,0)" stroke="none" id="dup"/><rect x="96" y="0" width="96" height="96" fill="rgb(0,0,255)" stroke="none" id="dup"/></g></svg>"#;
        let doc = svg_to_document(svg);
        let kids = doc.layers[0].children().unwrap();
        assert_eq!(
            kids[0].common().id.as_deref(),
            Some("dup"),
            "first pre-order occurrence keeps its id",
        );
        assert_eq!(
            kids[1].common().id,
            None,
            "later duplicate id is cleared",
        );
    }

    #[test]
    fn live_reference_and_compound_round_trip_through_svg() {
        // Phase 2 SVG codec: a reference emits/parses as <use href="#id"> and
        // a compound emits/parses as <g data-jas-live="compound_shape"
        // data-jas-operation=...> — both round-trip (the compound previously
        // demoted to a plain Group and lost its operation).
        use crate::geometry::live::{
            LiveVariant, CompoundShape, CompoundOperation, ReferenceElem, ElementRef,
        };
        use crate::geometry::element::{RectElem, CommonProps, Color, Fill};
        let rect_at = |x: f64| RectElem {
            x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        };
        let mut target = rect_at(0.0);
        target.common.id = Some("r1".into());
        let mut reference = ReferenceElem::new(ElementRef("r1".into()), CommonProps::default());
        reference.common.id = Some("ref1".into());
        let compound = CompoundShape {
            operation: CompoundOperation::SubtractFront,
            operands: vec![
                std::rc::Rc::new(Element::Rect(rect_at(0.0))),
                std::rc::Rc::new(Element::Rect(rect_at(5.0))),
            ],
            fill: None, stroke: None, common: CommonProps::default(),
        };
        let mut doc = Document::default();
        doc.artboards.clear();
        {
            let kids = doc.layers[0].children_mut().unwrap();
            kids.push(std::rc::Rc::new(Element::Rect(target)));
            kids.push(std::rc::Rc::new(Element::Live(LiveVariant::Reference(reference))));
            kids.push(std::rc::Rc::new(Element::Live(LiveVariant::CompoundShape(compound))));
        }
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<use href=\"#r1\""), "reference -> <use href: {svg}");
        assert!(svg.contains("data-jas-operation=\"subtract_front\""),
            "compound emits its operation: {svg}");
        let parsed = svg_to_document(&svg);
        let kids = parsed.layers[0].children().unwrap();
        match kids[1].as_ref() {
            Element::Live(LiveVariant::Reference(r)) => {
                assert_eq!(r.target.0, "r1");
                assert_eq!(r.common.id.as_deref(), Some("ref1"), "reference id round-trips");
            }
            other => panic!("expected a Reference, got {other:?}"),
        }
        match kids[2].as_ref() {
            Element::Live(LiveVariant::CompoundShape(cs)) => {
                assert_eq!(cs.operation, CompoundOperation::SubtractFront);
                assert_eq!(cs.operands.len(), 2);
            }
            other => panic!("expected a CompoundShape, got {other:?}"),
        }
    }

    #[test]
    fn compound_wrapper_paint_round_trips_through_svg() {
        // BOOLEAN.md: a compound shape "carries paint of its own on the
        // wrapper", inherited from the frontmost operand at creation and
        // independently editable after. The codec used to write no paint on
        // the wrapper and read it back as `fill: None, stroke: None`, so a
        // saved compound reopened unpainted and Expand carried no paint.
        // The operands are unpainted on purpose: the wrapper's paint must
        // not come from them. The stroke width is 1.5 pt = 2 px exactly, so
        // the pt/px conversion adds no rounding to the comparison.
        use crate::geometry::live::{LiveVariant, CompoundShape, CompoundOperation};
        use crate::geometry::element::{RectElem, CommonProps, Color, Fill, Stroke};
        let rect_at = |x: f64| RectElem {
            x, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: None,
            common: CommonProps::default(), fill_gradient: None, stroke_gradient: None,
        };
        let blue = Color::rgb(0.0, 0.0, 1.0);
        let red = Color::rgb(1.0, 0.0, 0.0);
        let compound = |fill: Option<Fill>, stroke: Option<Stroke>| CompoundShape {
            operation: CompoundOperation::Union,
            operands: vec![
                std::rc::Rc::new(Element::Rect(rect_at(0.0))),
                std::rc::Rc::new(Element::Rect(rect_at(5.0))),
            ],
            fill, stroke, common: CommonProps::default(),
        };
        let round_trip = |cs: CompoundShape| {
            let mut doc = Document::default();
            doc.artboards.clear();
            doc.layers[0].children_mut().unwrap()
                .push(std::rc::Rc::new(Element::Live(LiveVariant::CompoundShape(cs))));
            let parsed = svg_to_document(&document_to_svg(&doc));
            match parsed.layers[0].children().unwrap()[0].as_ref() {
                Element::Live(LiveVariant::CompoundShape(c)) => (c.fill, c.stroke.clone()),
                other => panic!("expected a CompoundShape, got {other:?}"),
            }
        };
        let painted = round_trip(compound(Some(Fill::new(blue)), Some(Stroke::new(red, 1.5))));
        assert_eq!(painted.0.map(|f| f.color), Some(blue), "wrapper fill round-trips");
        assert_eq!(painted.1.as_ref().map(|s| (s.color, s.width)), Some((red, 1.5)),
            "wrapper stroke round-trips");
        // The control: an unpainted wrapper stays unpainted, so the arm above
        // is not satisfied by a reader that paints every compound.
        assert_eq!(round_trip(compound(None, None)), (None, None), "no paint stays no paint");
    }

    #[test]
    fn idless_element_emits_no_id_attr() {
        // An element with no id (the default) must not emit an `id`
        // attribute — this is what keeps id-less SVG byte-identical to
        // the pre-id output and the existing fixtures green.
        use crate::geometry::element::{CommonProps, RectElem, Color, Fill};
        let rect = RectElem {
            x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::BLACK)), stroke: None,
            common: CommonProps::default(),
            fill_gradient: None, stroke_gradient: None,
        };
        assert!(rect.common.id.is_none());
        let mut doc = Document::default();
        // Clear artboards so no <sodipodi:namedview>/<inkscape:page> is
        // emitted — those carry their own (page) `id` attributes that
        // are unrelated to element identity and must not be touched.
        doc.artboards.clear();
        doc.layers[0].children_mut().unwrap()
            .push(std::rc::Rc::new(Element::Rect(rect)));
        let svg = document_to_svg(&doc);
        assert!(
            !svg.contains(" id=\""),
            "id-less document must not emit an id attribute: {svg}",
        );
    }

    // -----------------------------------------------------------------------
    // DocumentSetup + PrintPreferences persistence under sodipodi:namedview
    // (PRINT.md §Phase 2). Stored as <jas:document-setup> /
    // <jas:print-preferences> elements so Inkscape and other SVG tools
    // treat them as foreign metadata and round-trip them unchanged.
    // -----------------------------------------------------------------------

    #[test]
    fn empty_document_emits_no_jas_blocks() {
        // A pristine Document (default DocumentSetup, default
        // PrintPreferences) must not produce any <jas:*> metadata —
        // keeps minimal SVG files minimal. Artboards are cleared so
        // no namedview is emitted at all.
        let mut doc = Document::default();
        doc.artboards.clear();
        let svg = document_to_svg(&doc);
        assert!(!svg.contains("<jas:document-setup"), "svg:\n{svg}");
        assert!(!svg.contains("<jas:print-preferences"), "svg:\n{svg}");
        assert!(!svg.contains("<sodipodi:namedview"), "svg:\n{svg}");
    }

    /// Row 192 A1: the page flags ride on `<jas:document-setup>`, written
    /// only when true, each independently, and read back.
    #[test]
    fn the_page_flags_round_trip_through_svg_and_are_absent_by_default() {
        let mut doc = Document::default();
        doc.document_setup.bleed_top = 9.0;
        let plain = document_to_svg(&doc);
        assert!(plain.contains("<jas:document-setup"), "{plain}");
        assert!(!plain.contains("page-isolated-blending") && !plain.contains("page-knockout-group"), "{plain}");
        for (iso, ko) in [(true, false), (false, true), (true, true)] {
            let mut e = doc.clone();
            e.document_setup.page_isolated_blending = iso;
            e.document_setup.page_knockout_group = ko;
            let svg = document_to_svg(&e);
            assert_eq!(svg.contains("page-isolated-blending=\"true\""), iso, "{svg}");
            assert_eq!(svg.contains("page-knockout-group=\"true\""), ko, "{svg}");
            assert_eq!(svg_to_document(&svg).document_setup, e.document_setup, "iso={iso} ko={ko}");
        }
    }

    #[test]
    fn non_default_document_setup_round_trips() {
        use crate::document::document_setup::DocumentSetup;
        let mut doc = Document::default();
        doc.document_setup = DocumentSetup {
            bleed_top: 9.0, bleed_right: 18.0,
            bleed_bottom: 36.0, bleed_left: 12.0,
            bleed_uniform: false,
            show_images_outline: true,
            highlight_substituted_glyphs: true,
            ..DocumentSetup::default()
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<jas:document-setup"),
                "missing jas:document-setup:\n{svg}");
        assert!(svg.contains("xmlns:jas="),
                "missing jas namespace decl:\n{svg}");

        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.document_setup, doc.document_setup);
    }

    #[test]
    fn non_default_print_preferences_round_trip() {
        use crate::document::print_preferences::*;
        let mut doc = Document::default();
        doc.print_preferences = PrintPreferences {
            preset_name: "My Preset".into(),
            printer_name: Some("LaserJet 5000".into()),
            copies: 3,
            collate: true,
            reverse_order: true,
            artboard_range_mode: ArtboardRangeMode::Range,
            artboard_range: "1-3,5".into(),
            ignore_artboards: true,
            skip_blank_artboards: true,
            media_size: MediaSize::A4,
            media_width: 595.0,
            media_height: 842.0,
            orientation: Orientation::Landscape,
            auto_rotate: false,
            transverse: true,
            print_layers: PrintLayers::Visible,
            placement_x: 12.5,
            placement_y: -3.25,
            scaling_mode: ScalingMode::Custom,
            custom_scale: 75.0,
            tile_overlap_h: 1.0,
            tile_overlap_v: 2.0,
            tile_range: "1-2".into(),
            marks_and_bleed: MarksAndBleed {
                all_printer_marks: true,
                trim_marks: true,
                registration_marks: true,
                color_bars: true,
                page_information: true,
                printer_mark_type: PrinterMarkType::Japanese,
                trim_mark_weight: 0.5,
                mark_offset: 12.0,
                use_document_bleed: false,
                bleed_top: 4.0, bleed_right: 5.0,
                bleed_bottom: 6.0, bleed_left: 7.0,
            },
            output: Output::default(),
            graphics: Graphics::default(),
            color_management: ColorManagement::default(),
            advanced: Advanced::default(),
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<jas:print-preferences"),
                "missing jas:print-preferences:\n{svg}");
        assert!(svg.contains("<jas:marks-and-bleed"),
                "missing jas:marks-and-bleed:\n{svg}");

        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.print_preferences, doc.print_preferences);
    }

    #[test]
    fn output_sub_record_round_trips_through_svg() {
        use crate::document::print_preferences::*;
        let mut doc = Document::default();
        doc.print_preferences.output = Output {
            mode: OutputMode::Separations,
            emulsion: Emulsion::DownRight,
            image_polarity: ImagePolarity::Negative,
            printer_resolution: "150 lpi / 1200 dpi".to_string(),
            convert_spot_to_process: true,
            overprint_black: true,
            inks: vec![
                InkOverride { name: "Process Cyan".into(),    print: false, frequency: 100.0, angle: 105.0, dot_shape: DotShape::Ellipse },
                InkOverride { name: "PANTONE 185 C".into(),   print: true,  frequency:  85.0, angle:  45.0, dot_shape: DotShape::Square },
            ],
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<jas:output"), "svg:\n{svg}");
        assert!(svg.contains("<jas:ink"), "svg:\n{svg}");
        assert!(svg.contains("PANTONE 185 C"), "spot ink missing:\n{svg}");
        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.print_preferences.output, doc.print_preferences.output);
    }

    #[test]
    fn advanced_sub_record_round_trips_through_svg() {
        use crate::document::print_preferences::*;
        let mut doc = Document::default();
        doc.print_preferences.advanced = Advanced {
            print_as_bitmap: true,
            overprint_flattener_preset: FlattenerPreset::HighResolution,
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<jas:advanced"), "svg:\n{svg}");
        assert!(svg.contains("print-as-bitmap=\"true\""), "svg:\n{svg}");
        assert!(svg.contains("overprint-flattener-preset=\"high_resolution\""),
                "svg:\n{svg}");
        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.print_preferences.advanced, doc.print_preferences.advanced);
    }

    #[test]
    fn document_setup_phase6_fields_round_trip_through_svg() {
        use crate::document::document_setup::DocumentSetup;
        use crate::document::print_preferences::FlattenerPreset;
        let mut doc = Document::default();
        doc.document_setup = DocumentSetup {
            grid_size: 36.0,
            grid_color: "#0099ff".to_string(),
            paper_color: "#fff8e7".to_string(),
            simulate_colored_paper: true,
            transparency_flattener_preset: FlattenerPreset::HighResolution,
            discard_white_overprint: true,
            ..DocumentSetup::default()
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("grid-size=\"36\""), "svg:\n{svg}");
        assert!(svg.contains("paper-color=\"#fff8e7\""), "svg:\n{svg}");
        assert!(svg.contains("simulate-colored-paper=\"true\""), "svg:\n{svg}");
        assert!(svg.contains("transparency-flattener-preset=\"high_resolution\""),
                "svg:\n{svg}");
        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.document_setup, doc.document_setup);
    }

    #[test]
    fn color_management_sub_record_round_trips_through_svg() {
        use crate::document::print_preferences::*;
        let mut doc = Document::default();
        doc.print_preferences.color_management = ColorManagement {
            document_profile: "sRGB IEC61966-2.1".to_string(),
            color_handling: ColorHandling::PostscriptColorManagement,
            printer_profile: "U.S. Web Coated (SWOP) v2".to_string(),
            rendering_intent: RenderingIntent::Saturation,
            preserve_rgb_numbers: true,
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<jas:color-management"), "svg:\n{svg}");
        assert!(svg.contains("color-handling=\"postscript_color_management\""), "svg:\n{svg}");
        assert!(svg.contains("rendering-intent=\"saturation\""), "svg:\n{svg}");
        assert!(svg.contains("sRGB IEC61966-2.1"), "svg:\n{svg}");
        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.print_preferences.color_management,
                   doc.print_preferences.color_management);
    }

    #[test]
    fn graphics_sub_record_round_trips_through_svg() {
        use crate::document::print_preferences::*;
        let mut doc = Document::default();
        doc.print_preferences.graphics = Graphics {
            flatness: 0.4,
            font_download: FontDownload::Complete,
            postscript_level: PostScriptLevel::Level2,
            data_format: DataFormat::Ascii,
            compatible_gradient_printing: true,
            raster_effects_resolution: 600.0,
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<jas:graphics"), "svg:\n{svg}");
        assert!(svg.contains("flatness=\"0.4\""), "svg:\n{svg}");
        assert!(svg.contains("font-download=\"complete\""), "svg:\n{svg}");
        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.print_preferences.graphics, doc.print_preferences.graphics);
    }

    #[test]
    fn jas_blocks_coexist_with_artboards() {
        use crate::document::artboard::{Artboard, ArtboardFill};
        use crate::document::document_setup::DocumentSetup;
        let mut doc = Document::default();
        doc.artboards = vec![Artboard {
            id: "ab-a".into(), name: "Cover".into(),
            x: 0.0, y: 0.0, width: 612.0, height: 792.0,
            fill: ArtboardFill::Transparent,
            show_center_mark: false, show_cross_hairs: false,
            show_video_safe_areas: false,
            video_ruler_pixel_aspect_ratio: 1.0,
        }];
        doc.document_setup = DocumentSetup {
            bleed_top: 9.0, bleed_right: 9.0,
            bleed_bottom: 9.0, bleed_left: 9.0,
            bleed_uniform: true,
            show_images_outline: false,
            highlight_substituted_glyphs: false,
            ..DocumentSetup::default()
        };
        let svg = document_to_svg(&doc);
        // Both metadata blocks live inside the same namedview.
        assert!(svg.contains("<sodipodi:namedview"));
        assert!(svg.contains("<inkscape:page"));
        assert!(svg.contains("<jas:document-setup"));

        let parsed = svg_to_document(&svg);
        assert_eq!(parsed.artboards.len(), 1);
        assert_eq!(parsed.document_setup, doc.document_setup);
    }

    // -------------------------------------------------------------------
    // MATRIX ENTRY PRECISION (R2, ruled 2026-07-31)
    //
    // These tests measure the PROPERTY — that a matrix which leaves the
    // writer and comes back is still the SAME LINEAR MAP — not the
    // spelling that achieves it. The spelling is pinned separately, and
    // only because it is a cross-port contract; if a future edit finds a
    // better spelling, only those tests should have to move.
    // -------------------------------------------------------------------

    /// One save-and-reopen for an element-level transform: doc → svg → doc.
    /// Returns the matrix as the reopened document sees it.
    fn reopen(t: Transform) -> Transform {
        let doc = make_doc(vec![Element::Rect(RectElem {
            x: 0.0, y: 0.0, width: 100.0, height: 50.0, rx: 0.0, ry: 0.0,
            fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))),
            stroke: None,
            common: CommonProps { transform: Some(t), ..Default::default() },
            fill_gradient: None,
            stroke_gradient: None,
        })]);
        let reopened = svg_to_document(&document_to_svg(&doc));
        let children = reopened.layers[0].children().unwrap();
        children[0]
            .common()
            .transform
            .expect("the SVG round trip dropped the transform entirely")
    }

    /// A rotation matrix is ORTHONORMAL: `a² + b² == 1`, to within the
    /// ulp or two that `cos`/`sin` themselves cost. Quantising the
    /// multipliers destroys that — at 4dp cos30 lands on `0.866`, the
    /// reopened map shrinks by 2.2e-5 and carries a shear it never had.
    ///
    /// Fuzzed over the whole circle rather than pinned at 30°: a rule
    /// about a MULTIPLIER has no lucky angles the way `DYADICSIDE`'s
    /// round trip had lucky zooms, but a single vector would still leave
    /// a future edit free to be right in one place and wrong everywhere.
    #[test]
    fn rotation_stays_orthonormal_across_a_save_and_reopen() {
        const TOL: f64 = 4.0 * f64::EPSILON;
        let mut worst_deg = 0.0f64;
        let mut worst_err = 0.0f64;
        for deg in 0..360 {
            let angle = deg as f64;
            let m = reopen(Transform::rotate(angle));
            let err = (m.a * m.a + m.b * m.b - 1.0).abs();
            if err > worst_err {
                worst_err = err;
                worst_deg = angle;
            }
        }
        assert!(
            worst_err <= TOL,
            "a reopened rotation is no longer orthonormal: worst |a²+b²-1| = {:e} \
             at {}°, tolerance {:e}",
            worst_err, worst_deg, TOL
        );
    }

    /// The four MULTIPLIERS survive a save-and-reopen BIT-EXACTLY.
    ///
    /// They can, and so they must: `a`/`b`/`c`/`d` are unitless, so unlike
    /// `e`/`f` they never pass through the pt↔px conversion, and nothing
    /// but the writer's own precision stands between the value that was
    /// saved and the value that comes back.
    #[test]
    fn matrix_multipliers_survive_a_save_and_reopen_bit_exactly() {
        for deg in 0..360 {
            let t = Transform::rotate(deg as f64);
            let m = reopen(t);
            for (name, got, want) in [
                ("a", m.a, t.a), ("b", m.b, t.b),
                ("c", m.c, t.c), ("d", m.d, t.d),
            ] {
                assert_eq!(
                    got.to_bits(), want.to_bits(),
                    "rotate({deg}°) came back with {name} = {got}, saved {want}"
                );
            }
        }
    }

    /// Once reopened, a matrix is a FIXPOINT: saving and reopening it
    /// again changes not one bit of any of the SIX entries.
    ///
    /// This is the property that keeps drift from COMPOUNDING across
    /// sessions, and it is stated over all six deliberately. `e`/`f` are
    /// positions and stay at 4dp, so they are NOT expected to survive the
    /// first save unchanged — they are expected to SETTLE on it, and then
    /// never move again however many times the file is opened.
    #[test]
    fn a_reopened_matrix_is_bit_identical_on_every_later_save_and_reopen() {
        for deg in 0..360 {
            for (tx, ty) in [(0.0, 0.0), (12.3456789, -98.7654321), (0.00001, 5000.25)] {
                let t = Transform { e: tx, f: ty, ..Transform::rotate(deg as f64) };
                let m1 = reopen(t);
                let m2 = reopen(m1);
                for (name, got, want) in [
                    ("a", m2.a, m1.a), ("b", m2.b, m1.b),
                    ("c", m2.c, m1.c), ("d", m2.d, m1.d),
                    ("e", m2.e, m1.e), ("f", m2.f, m1.f),
                ] {
                    assert_eq!(
                        got.to_bits(), want.to_bits(),
                        "rotate({deg}°)+translate({tx},{ty}) is not a fixpoint: \
                         {name} moved from {want} to {got} on the second reopen"
                    );
                }
            }
        }
    }

    /// THE ARTIST SYMPTOM: rotate a logo, save, reopen, rotate BACK.
    /// It must land on its guides — the composition must be the identity,
    /// not a 0.99998 scale with a shear in it.
    #[test]
    fn rotating_back_after_a_save_and_reopen_lands_on_the_identity() {
        const TOL: f64 = 4.0 * f64::EPSILON;
        for deg in 0..720 {
            let angle = deg as f64 * 0.5;
            let there = reopen(Transform::rotate(angle));
            let back = Transform::rotate(-angle).multiply(&there);
            for (name, got, want) in [
                ("a", back.a, 1.0), ("b", back.b, 0.0),
                ("c", back.c, 0.0), ("d", back.d, 1.0),
            ] {
                assert!(
                    (got - want).abs() <= TOL,
                    "rotate({angle}°), save, reopen, rotate(-{angle}°) did not \
                     return to the identity: {name} = {got}, expected {want}"
                );
            }
        }
    }

    /// And the error does not merely persist, it COMPOUNDS. Each new
    /// transform composes onto the reloaded one (`op_apply.rs`,
    /// `matrix.multiply(&current)`), so a per-save error in the
    /// multipliers is re-multiplied on every subsequent edit.
    ///
    /// SEVERAL ANGLES, AND ORTHONORMALITY CHECKED AT EVERY CYCLE, because
    /// a single angle can be lucky in a way that hides the whole defect:
    /// 15° at 4dp is a PERIODIC orbit — `(0.9659, 0.2588)` and its
    /// rotations are each other's quantised images, so after 24 cycles it
    /// lands back on an exact `(1, 0)` and the accumulated drift cancels
    /// to nothing. Written that way first, this test passed against the
    /// unfixed writer.
    #[test]
    fn repeated_save_and_reopen_cycles_do_not_accumulate_scale_drift() {
        // 64 ulp: 24 chained `multiply` calls cost ~12 ulp of their own
        // even with a perfect writer (measured), and the defect this
        // guards against is 3e-5 to 6e-4 — nine orders of magnitude away.
        const TOL: f64 = 64.0 * f64::EPSILON;
        for step_deg in [7.0, 15.0, 30.0, 41.3, 0.5, 123.456] {
            let mut m = Transform::IDENTITY;
            for cycle in 1..=24 {
                m = reopen(Transform::rotate(step_deg).multiply(&m));
                let err = (m.a * m.a + m.b * m.b - 1.0).abs();
                assert!(
                    err <= TOL,
                    "after {cycle} rotate({step_deg}°)/save/reopen cycles the \
                     element is scaled by {}: |a²+b²-1| = {err:e}, tolerance {TOL:e}",
                    (m.a * m.a + m.b * m.b).sqrt()
                );
            }
        }
    }

    // -------------------------------------------------------------------
    // THE SPELLING RULE ITSELF. Pinned separately from the properties
    // above, and pinned at all only because it is a CROSS-PORT CONTRACT:
    // JasSwift must emit the same bytes for the same f64. Each of the four
    // clauses of the rule in `fmt_matrix_entry`'s doc comment gets a test.
    // -------------------------------------------------------------------

    /// Clause 1: no exponent notation, at any magnitude. A bare Swift
    /// `.description` would spell `1e-5` as `1e-05`, agreeing on the value
    /// and disagreeing on the bytes.
    #[test]
    fn matrix_entry_spelling_never_uses_exponent_notation() {
        for v in [
            1e-5, 1.5e-7, -3e-9, 1e20, 2.5e18, 1e16, -1e17,
            f64::MIN_POSITIVE, f64::MAX, 5e-324,
        ] {
            let s = fmt_matrix_entry(v);
            assert!(
                !s.contains('e') && !s.contains('E'),
                "{v:?} was spelled {s}, which is exponent notation"
            );
        }
    }

    /// Clauses 2 and 3: exactly one decimal point, always present, with a
    /// fraction that is never empty and never has a strippable trailing
    /// zero. A bare Rust `Display` would spell `1.0` as `1`.
    #[test]
    fn matrix_entry_spelling_always_has_exactly_one_point_and_no_padding() {
        for v in [
            0.0, -0.0, 1.0, -2.0, 0.5, 100.0, 1e20, 1e-5,
            0.8660254037844387, 0.25881904510252074, -0.5,
        ] {
            let s = fmt_matrix_entry(v);
            assert_eq!(s.matches('.').count(), 1, "{v:?} was spelled {s}");
            let frac = s.split('.').nth(1).unwrap();
            assert!(!frac.is_empty(), "{v:?} was spelled {s} with an empty fraction");
            assert!(
                frac == "0" || !frac.ends_with('0'),
                "{v:?} was spelled {s} with an unstripped trailing zero"
            );
        }
    }

    /// Clause 4: negative zero keeps its sign — a naive `{}` gives `-0`,
    /// and 4dp `fmt` gives `-0`; the rule gives `-0.0`, and both spellings
    /// must still READ BACK as negative zero.
    #[test]
    fn matrix_entry_spelling_preserves_negative_zero() {
        assert_eq!(fmt_matrix_entry(0.0), "0.0");
        assert_eq!(fmt_matrix_entry(-0.0), "-0.0");
        assert!(
            fmt_matrix_entry(-0.0).parse::<f64>().unwrap().is_sign_negative(),
            "a reopened -0.0 lost its sign"
        );
        assert!(fmt_matrix_entry(0.0).parse::<f64>().unwrap().is_sign_positive());
    }

    /// The reason the whole rule exists: what is printed reads back as the
    /// same f64, BIT FOR BIT. Fuzzed over raw bit patterns rather than a
    /// pretty range, because the hard cases are the ones nobody would
    /// think to type — subnormals, values near a binade edge, 17-digit
    /// mantissas. A fixed `{:.17}` fails this, mis-rounding by one ulp.
    #[test]
    fn matrix_entry_spelling_round_trips_bit_exactly() {
        // xorshift64, seeded from the digits of pi — deterministic, so a
        // failure is reproducible rather than a once-a-month mystery.
        let mut state: u64 = 0x243F_6A88_85A3_08D3;
        let mut checked = 0u32;
        let fixed = [
            0.0f64, -0.0, 1.0, -1.0, 0.8660254037844387, 0.5,
            1.0 / 3.0, f64::MIN_POSITIVE, 5e-324, f64::MAX, -f64::MAX,
        ];
        for i in 0..200_000u32 {
            let v = if (i as usize) < fixed.len() {
                fixed[i as usize]
            } else {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                f64::from_bits(state)
            };
            if !v.is_finite() {
                continue;
            }
            let s = fmt_matrix_entry(v);
            let back: f64 = s.parse().unwrap_or_else(|e| {
                panic!("{v:?} was spelled {s}, which does not parse as f64: {e}")
            });
            assert_eq!(
                back.to_bits(), v.to_bits(),
                "{v:?} was spelled {s}, which reads back as {back:?}"
            );
            checked += 1;
        }
        assert!(checked > 100_000, "the fuzz only reached {checked} finite samples");
    }

    /// THE SHARED VECTOR TABLE — the literal bytes, so the two ports can be
    /// DIFFED and not merely both described as "shortest round-trip". Mirror
    /// this table verbatim in JasSwift's `SvgTests`.
    ///
    /// Every entry is in the range a real matrix multiplier occupies. That
    /// is on purpose: a rotation, scale or shear entry lives within a few
    /// orders of 1, and "shortest round-trip" is only unambiguous there.
    /// FOR ABSURD MAGNITUDES THE TWO PORTS' SPELLINGS ARE NOT KNOWN TO
    /// AGREE — measured, over 400k random bit patterns, against a
    /// simulation of JasSwift's shortest-`%.Nf` search: zero disagreements
    /// below |v| = 1e9, the first at |v| ≈ 7.2e11 (`-722043421803.1563`
    /// here, `-722043421803.1562` there — both reparse to the same f64),
    /// and pervasive above 1e18, where "fewest DECIMAL PLACES that
    /// round-trips" and "fewest SIGNIFICANT DIGITS that round-trips" stop
    /// being the same function. A multiplier that large is a degenerate
    /// matrix, so this table does not pretend to settle it; the band is
    /// named here so that whoever needs it settled can find it.
    #[test]
    fn matrix_entry_spelling_matches_the_shared_vector_table() {
        for (v, want) in [
            (0.0f64, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-1.0, "-1.0"),
            (2.0, "2.0"),
            (0.5, "0.5"),
            (-0.5, "-0.5"),
            (0.7071, "0.7071"),
            // cos/sin of 30°, 15° and 45° — the multipliers this rule exists for.
            (0.8660254037844387, "0.8660254037844387"),
            (0.49999999999999994, "0.49999999999999994"),
            (0.9659258262890683, "0.9659258262890683"),
            (0.25881904510252074, "0.25881904510252074"),
            (0.7071067811865476, "0.7071067811865476"),
            (-0.7071067811865475, "-0.7071067811865475"),
            (1.0 / 3.0, "0.3333333333333333"),
            // Below Swift's exponent-notation floor of 1e-4, where a bare
            // `.description` would say `1e-05`.
            (0.00001, "0.00001"),
            (0.000015, "0.000015"),
            (-0.0000001, "-0.0000001"),
            // At and above Swift's exponent-notation ceiling of 1e16.
            (10000000000000000.0, "10000000000000000.0"),
            (100000000000000000000.0, "100000000000000000000.0"),
        ] {
            assert_eq!(
                fmt_matrix_entry(v), want,
                "shared vector table: {v:?} must be spelled {want}"
            );
        }
    }

    /// The rule reaches the SYMBOLS instance matrix too, not just the
    /// standard `transform` attribute — one `matrix_value` writer, so the
    /// two cannot drift apart.
    #[test]
    fn both_matrix_writers_use_the_full_precision_spelling() {
        let t = Transform::rotate(30.0);
        assert!(
            transform_attr(&Some(t)).contains("0.8660254037844387"),
            "transform attr: {}", transform_attr(&Some(t))
        );
        let doc = make_doc(vec![Element::Live(
            crate::geometry::live::LiveVariant::Reference(
                crate::geometry::live::ReferenceElem {
                    transform: Some(t),
                    ..crate::geometry::live::ReferenceElem::new(
                        crate::geometry::live::ElementRef("r1".to_string()),
                        CommonProps::default(),
                    )
                },
            ),
        )]);
        let svg = document_to_svg(&doc);
        assert!(
            svg.contains("data-jas-instance-transform=\"matrix(0.8660254037844387,"),
            "instance transform kept 4dp:\n{svg}"
        );
    }

    #[test]
    fn matrix_entry_spelling_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_save/matrix_entry_spelling.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid matrix_entry_spelling.json");
        let vectors = data["vectors"].as_array().expect("vectors array");
        assert!(vectors.len() >= 23);
        for row in vectors {
            let input = row["input"].as_str().expect("input string");
            let want = row["want"].as_str().expect("want string");
            let v: f64 = input.parse().expect("parse f64");
            assert_eq!(fmt_matrix_entry(v), want, "matrix_entry_spelling vector {input:?}");
        }
        let cases = data["transform_cases"].as_array().expect("transform_cases array");
        assert!(cases.len() >= 2);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let svg = case["svg"].as_str().unwrap();
            let saved1 = document_to_svg(&svg_to_document(svg));
            let saved2 = document_to_svg(&svg_to_document(&saved1));
            for req in case["require"].as_array().unwrap() {
                let r = req.as_str().unwrap();
                assert!(saved1.contains(r), "{name}: missing {r:?} in:\n{saved1}");
            }
            assert_eq!(saved1, saved2, "{name}: save2 != save1");
        }
    }

    /// A colour of the app's own whose alpha prints 1 is written opaque. (A
    /// file's alpha becomes the paint's opacity, so no case of the corpus is one.)
    #[test]
    fn a_colour_whose_alpha_prints_one_is_written_opaque() {
        assert_eq!(color_str(&Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 0.99999 }), "rgb(255,0,0)");
        assert_eq!(color_str(&Color::Rgb { r: 1.0, g: 0.0, b: 0.0, a: 0.9999 }), "rgba(255,0,0,0.9999)");
    }

    fn parse_xml_strict(input: &str) -> Option<XmlNode> {
        // Row 873(3): `parse_xml` strips invalid XML 1.0 characters before
        // parsing so old files still open; tests of the WRITER must refuse any
        // invalid character anywhere in the saved text.
        if !input.chars().all(|c| is_xml_char(c as u32)) {
            return None;
        }
        parse_xml(input)
    }

    #[test]
    fn characters_a_file_can_not_hold() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_save/characters.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid characters.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert_eq!(cases.len(), 9);
        for case in cases {
            let (name, said, want) = (&case["name"], case["in"].as_str().unwrap(), case["out"].as_str().unwrap());
            assert_eq!(escape_xml(said), want, "{name}");
            let text = TextElem::from_string(9.0, 20.0, said, "sans-serif", 16.0, "normal", "normal", "none", 0.0, 0.0,
                None, None, CommonProps::default());
            let mut doc = svg_to_document(r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="1" height="1"/></svg>"#);
            doc.layers[0].children_mut().unwrap()[0] = std::rc::Rc::new(Element::Text(text));
            let saved = document_to_svg(&doc);
            assert!(saved.contains(&format!(">{want}<")), "{name}:\n{saved}");
            assert!(parse_xml_strict(&saved).is_some(), "{name}: saved SVG failed strict XML check:\n{saved}");
            assert!(try_svg_to_document(&saved).is_some(), "{name}: the saved drawing does not open");
        }
        for case in data["attribute_cases"].as_array().expect("attribute_cases array") {
            let name = case["name"].as_str().unwrap();
            let saved = document_to_svg(&svg_to_document(case["svg"].as_str().unwrap()));
            assert!(parse_xml_strict(&saved).is_some(), "{name}: saved SVG failed strict XML check:\n{saved}");
            for req in case["require"].as_array().unwrap() {
                let r = req.as_str().unwrap();
                assert!(saved.contains(r), "{name}: missing {r:?} in:\n{saved}");
            }
            assert!(try_svg_to_document(&saved).is_some(), "{name}: the saved drawing does not open");
        }
    }

    #[test]
    fn row873_all_twelve_attributes_escape_quotes_amps_and_bad_chars() {
        let poison = "a\"b&c\u{000b}d";
        let escaped = "a&quot;b&amp;cd";
        let mut doc = svg_to_document(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><text x="10" y="30">hi</text><text><textPath path="M10,60 L180,60">hi</textPath></text></svg>"#);
        if let Element::Layer(l) = &mut doc.layers[0] {
            l.color = Some(poison.to_string());
        }
        let kids = doc.layers[0].children_mut().unwrap();
        let mut t = match kids[0].as_ref() { Element::Text(e) => e.clone(), _ => panic!("expected Text") };
        t.font_weight = poison.to_string();
        t.font_style = poison.to_string();
        t.text_decoration = poison.to_string();
        t.text_transform = poison.to_string();
        t.font_variant = poison.to_string();
        t.baseline_shift = poison.to_string();
        t.line_height = poison.to_string();
        t.letter_spacing = poison.to_string();
        t.rotate = poison.to_string();
        t.horizontal_scale = poison.to_string();
        t.vertical_scale = poison.to_string();
        let mut t_join = t.clone();
        let mut s0 = crate::geometry::tspan::Tspan::default_tspan();
        s0.id = 0; s0.content = "ab".to_string();
        let mut s1 = crate::geometry::tspan::Tspan::default_tspan();
        s1.id = 1; s1.content = "cd".to_string();
        s1.text_decoration = Some(vec!["underline".to_string()]);
        t_join.tspans = vec![s0, s1];
        let mut tp = match kids[1].as_ref() { Element::TextPath(e) => e.clone(), _ => panic!("expected TextPath") };
        tp.font_weight = poison.to_string();
        tp.font_style = poison.to_string();
        tp.text_decoration = poison.to_string();
        tp.text_transform = poison.to_string();
        tp.font_variant = poison.to_string();
        tp.baseline_shift = poison.to_string();
        tp.line_height = poison.to_string();
        tp.letter_spacing = poison.to_string();
        tp.rotate = poison.to_string();
        tp.horizontal_scale = poison.to_string();
        tp.vertical_scale = poison.to_string();
        kids[0] = std::rc::Rc::new(Element::Text(t));
        kids[1] = std::rc::Rc::new(Element::TextPath(tp));
        kids.push(std::rc::Rc::new(Element::Text(t_join)));
        let saved = document_to_svg(&doc);
        assert!(parse_xml_strict(&saved).is_some(), "saved SVG failed strict XML check:\n{saved}");
        assert!(try_svg_to_document(&saved).is_some(), "saved SVG failed to reopen:\n{saved}");
        for attr in [
            "jas:layer-color", "font-weight", "font-style", "text-decoration",
            "text-transform", "font-variant", "baseline-shift", "line-height",
            "letter-spacing", "rotate", "horizontal-scale", "vertical-scale",
        ] {
            assert!(saved.contains(&format!("{attr}=\"{escaped}\"")), "missing escaped {attr} in:\n{saved}");
        }
        assert!(saved.contains(&format!("<tspan text-decoration=\"{escaped}\">")), "missing escaped join_ranges tspan in:\n{saved}");
    }

    #[test]
    fn default_attrs_idempotence_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_save/default_attrs_idempotence.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid default_attrs_idempotence.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 15);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let svg = case["svg"].as_str().unwrap();
            let saved1 = document_to_svg(&svg_to_document(svg));
            let saved2 = document_to_svg(&svg_to_document(&saved1));
            for bad in case["forbid"].as_array().unwrap() {
                let b = bad.as_str().unwrap();
                assert!(!saved1.contains(b), "{name}: forbidden {b:?} appeared in save1:\n{saved1}");
            }
            for req in case["require"].as_array().unwrap() {
                let r = req.as_str().unwrap();
                assert!(saved1.contains(r), "{name}: missing {r:?} in save1:\n{saved1}");
            }
            assert_eq!(saved1, saved2, "{name}: save2 != save1");
        }
    }

    #[test]
    fn multiline_placed_translucent_text_emits_opaque_tspan_fill_opacity() {
        let mut te = TextElem::from_string(
            10.0,
            20.0,
            "one\ntwo",
            "sans-serif",
            16.0,
            "normal",
            "normal",
            "none",
            0.0,
            0.0,
            Some(Fill { color: Color::rgb(1.0, 0.0, 0.0), opacity: 0.5 }),
            None,
            CommonProps::default(),
        );
        te.tspans = vec![
            crate::geometry::tspan::Tspan { id: 0, content: "one\n".into(), ..Default::default() },
            crate::geometry::tspan::Tspan {
                id: 1,
                content: "two".into(),
                fill: Some(crate::geometry::tspan::TspanFill::Paint(Fill {
                    color: Color::rgb(0.0, 0.8, 0.0),
                    opacity: 1.0,
                })),
                ..Default::default()
            },
        ];
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![std::rc::Rc::new(Element::Text(te))],
                ..Default::default()
            })],
            ..Default::default()
        };
        let saved1 = document_to_svg(&doc);
        let saved2 = document_to_svg(&svg_to_document(&saved1));
        assert!(saved1.contains("jas:lines=\"placed\""), "expected placed lines:\n{saved1}");
        assert!(saved1.contains("fill=\"rgb(255,0,0)\" fill-opacity=\"0.5\""), "saved1:\n{saved1}");
        assert!(saved1.contains("<tspan fill=\"rgb(0,204,0)\" fill-opacity=\"1\">"), "saved1:\n{saved1}");
        assert_eq!(saved1, saved2, "multiline placed translucent text must be save-idempotent");
    }
}

/// Root-size units (SVG 1.1 §7.2 / §7.7): the outermost `<svg>`'s
/// `width`/`height` with a unit, over a `viewBox`, fix what one USER UNIT
/// is on paper. A drawing authored in inches at 1:24 says so this way, and
/// the import must land each length at that real size.
#[cfg(test)]
mod root_units_tests {
    use super::*;
    use crate::geometry::element::*;

    fn all(doc: &Document) -> Vec<Element> {
        fn walk(e: &Element, out: &mut Vec<Element>) {
            out.push(e.clone());
            match e {
                Element::Group(g) => for c in &g.children { walk(c, out) },
                Element::Layer(g) => for c in &g.children { walk(c, out) },
                _ => {}
            }
        }
        let mut out = Vec::new();
        for l in &doc.layers { walk(l, &mut out); }
        out
    }

    fn rect(doc: &Document) -> RectElem {
        all(doc).into_iter().find_map(|e| match e { Element::Rect(r) => Some(r), _ => None }).expect("a rect")
    }

    fn close(a: f64, b: f64) -> bool { (a - b).abs() < 1e-6 }

    /// One fixture body, wrapped in whichever root is under test.
    fn drawing(root_attrs: &str) -> String {
        format!(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" {root_attrs}>
<g><g transform="translate(1,0)"><rect x="10" y="2" width="5" height="3" fill="#cccccc" stroke="#000000" stroke-width="0.5" stroke-dasharray="1 2"/></g></g>
<line x1="0" y1="0" x2="4" y2="0" stroke="#000000"/>
<circle cx="3" cy="3" r="1" fill="#ff0000"/>
<text x="4" y="6" font-size="2" fill="#000000">A</text>
</svg>"##)
    }

    /// Every length kind the importer converts, checked against `k`, the
    /// fixture's own pt-per-user-unit, derived from its root attributes.
    fn assert_scaled(doc: &Document, k: f64) {
        let r = rect(doc);
        assert!(close(r.x, 10.0 * k) && close(r.y, 2.0 * k), "rect origin ({}, {}) at k={k}", r.x, r.y);
        assert!(close(r.width, 5.0 * k) && close(r.height, 3.0 * k), "rect size ({}, {}) at k={k}", r.width, r.height);
        let s = r.stroke.expect("stroke");
        assert!(close(s.width, 0.5 * k), "stroke width {} at k={k}", s.width);
        assert_eq!(s.dash_len, 2);
        assert!(close(s.dash_pattern[0], 1.0 * k) && close(s.dash_pattern[1], 2.0 * k), "dash {:?}", &s.dash_pattern[..2]);
        let es = all(doc);
        let g = es.iter().find_map(|e| match e { Element::Group(g) => Some(g.clone()), _ => None }).expect("group");
        let t = g.common.transform.expect("group transform");
        assert!(close(t.e, 1.0 * k) && close(t.f, 0.0), "translate ({}, {}) at k={k}", t.e, t.f);
        let l = es.iter().find_map(|e| match e { Element::Line(l) => Some(l.clone()), _ => None }).expect("line");
        assert!(close(l.x2, 4.0 * k), "line x2 {}", l.x2);
        let c = es.iter().find_map(|e| match e { Element::Ellipse(c) => Some(c.clone()), _ => None }).expect("circle");
        assert!(close(c.cx, 3.0 * k) && close(c.rx, 1.0 * k), "circle cx {} r {}", c.cx, c.rx);
        let tx = es.iter().find_map(|e| match e { Element::Text(t) => Some(t.clone()), _ => None }).expect("text");
        assert!(close(tx.x, 4.0 * k) && close(tx.font_size, 2.0 * k), "text x {} size {}", tx.x, tx.font_size);
    }

    #[test]
    fn inch_root_over_a_viewbox_sets_the_user_unit() {
        // 20 user units across 2 in: one unit is 0.1 in = 7.2 pt.
        let doc = svg_to_document(&drawing(r#"width="2in" height="1in" viewBox="0 0 20 10""#));
        assert_scaled(&doc, 2.0 * 72.0 / 20.0);
    }

    #[test]
    fn millimetre_root_sets_the_user_unit() {
        let doc = svg_to_document(&drawing(r#"width="100mm" height="50mm" viewBox="0 0 100 50""#));
        assert_scaled(&doc, 72.0 / 25.4);
    }

    #[test]
    fn every_absolute_unit_is_read() {
        // Each root is exactly 1 in wide over 10 units: k = 7.2 pt always.
        for w in ["1in", "2.54cm", "25.4mm", "72pt", "6pc", "96px", "96"] {
            let doc = svg_to_document(&drawing(&format!(r#"width="{w}" height="{w}" viewBox="0 0 10 10""#)));
            assert!(close(rect(&doc).x, 10.0 * 7.2), "width={w}: rect x {}", rect(&doc).x);
        }
    }

    #[test]
    fn a_mismatched_aspect_takes_the_smaller_scale() {
        // Default preserveAspectRatio is `xMidYMid meet`: the viewBox fits
        // INSIDE the viewport, so the smaller of the two axis scales wins.
        let doc = svg_to_document(&drawing(r#"width="2in" height="2in" viewBox="0 0 20 10""#));
        assert_scaled(&doc, 2.0 * 72.0 / 20.0);
    }

    #[test]
    fn a_unitless_root_matching_its_viewbox_is_unchanged() {
        // What jas's own writer emits: width/height equal the viewBox size,
        // with a non-zero viewBox origin. Unit is px, and coordinates keep
        // their origin (the viewBox is a window, not a shift).
        let doc = svg_to_document(&drawing(r#"width="420" height="267" viewBox="-54 50.6 420 267""#));
        assert_scaled(&doc, 0.75);
    }

    #[test]
    fn no_viewbox_means_px_user_units_whatever_the_root_width() {
        let doc = svg_to_document(&drawing(r#"width="5in" height="3in""#));
        assert_scaled(&doc, 0.75);
    }

    #[test]
    fn a_scaled_import_round_trips_through_the_writer() {
        let doc = svg_to_document(&drawing(r#"width="2in" height="1in" viewBox="0 0 20 10""#));
        let again = svg_to_document(&document_to_svg(&doc));
        assert_scaled(&again, 2.0 * 72.0 / 20.0);
    }
}

/// The sheet a drawing states on its root. A file that declares no pages of
/// its own (no Inkscape `namedview`) still states its paper: the root
/// `width`/`height`, over the `viewBox` when there is one. That is the page
/// a PDF export should print on.
#[cfg(test)]
mod root_artboard_tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool { (a - b).abs() < 1e-6 }

    fn body() -> &'static str {
        r##"<rect x="1" y="1" width="2" height="2" fill="#000000"/>"##
    }

    fn src(root_attrs: &str, extra: &str) -> String {
        format!(
            r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.0.dtd" {root_attrs}>{extra}{}</svg>"##,
            body()
        )
    }

    fn doc(root_attrs: &str, extra: &str) -> Document {
        open_svg_document(&src(root_attrs, extra))
    }

    fn one(d: &Document) -> (f64, f64, f64, f64) {
        assert_eq!(d.artboards.len(), 1, "exactly one artboard: {:?}", d.artboards);
        let a = &d.artboards[0];
        (a.x, a.y, a.width, a.height)
    }

    #[test]
    fn a_sized_viewbox_becomes_the_sheet() {
        // 2 in x 1 in over a viewBox whose origin is not zero: the sheet is
        // the viewBox window, at paper size (k = 7.2 pt per unit).
        let d = doc(r#"width="2in" height="1in" viewBox="-5 -2 20 10""#, "");
        let (x, y, w, h) = one(&d);
        assert!(close(w, 144.0) && close(h, 72.0), "sheet {w} x {h} pt");
        assert!(close(x, -5.0 * 7.2) && close(y, -2.0 * 7.2), "sheet origin ({x}, {y})");
    }

    #[test]
    fn a_sized_root_without_a_viewbox_becomes_the_sheet() {
        let d = doc(r#"width="5in" height="3in""#, "");
        assert_eq!(one(&d), (0.0, 0.0, 360.0, 216.0));
    }

    #[test]
    fn declared_pages_win_over_the_root() {
        let pages = r#"<sodipodi:namedview><inkscape:page x="0" y="0" width="40" height="40" id="p1" inkscape:label="Page"/></sodipodi:namedview>"#;
        let d = doc(r#"width="2in" height="1in" viewBox="0 0 20 10""#, pages);
        let (_, _, w, h) = one(&d);
        assert!(close(w, 40.0 * 7.2) && close(h, 40.0 * 7.2), "the declared page, not the root: {w} x {h}");
        assert_eq!(d.artboards[0].name, "Page");
    }

    #[test]
    fn an_unsized_root_opens_on_the_default_sheet() {
        // No stated size: the at-least-one invariant supplies its default.
        let d = doc("", "");
        let (x, y, w, h) = one(&d);
        let def = crate::document::artboard::Artboard::default_with_id(String::new());
        assert_eq!((x, y, w, h), (def.x, def.y, def.width, def.height));
    }

    #[test]
    fn the_codec_itself_invents_no_sheet() {
        // The shared corpus pins this: reading a file is not opening it.
        let d = svg_to_document(&src(r#"width="2in" height="1in" viewBox="-5 -2 20 10""#, ""));
        assert!(d.artboards.is_empty(), "codec read: {:?}", d.artboards);
    }

    #[test]
    fn the_sheet_round_trips_through_the_writer() {
        let d = doc(r#"width="2in" height="1in" viewBox="-5 -2 20 10""#, "");
        let again = svg_to_document(&document_to_svg(&d));
        assert_eq!(one(&again), one(&d));
    }

    #[test]
    fn font_relative_root_sizes_become_the_sheet() {
        // Row 813: em/rem/ex/ch with and without viewBox, root font-size via attr/style/<style>, and mixed em/px.
        let (_, _, w, h) = one(&doc(r#"width="20em" height="10em" viewBox="0 0 200 100""#, ""));
        assert!(close(w, 240.0) && close(h, 120.0), "20em x 10em + viewBox: {w} x {h}");

        let (_, _, w, h) = one(&doc(r#"width="20rem" height="10rem" font-size="20" viewBox="0 0 200 100""#, ""));
        assert!(close(w, 300.0) && close(h, 150.0), "20rem x 10rem + font-size=20: {w} x {h}");

        let (_, _, w, h) = one(&doc(r#"width="20em" height="10em" style="font-size:20px" viewBox="0 0 200 100""#, ""));
        assert!(close(w, 300.0) && close(h, 150.0), "style font-size + viewBox: {w} x {h}");

        let (_, _, w, h) = one(&doc(r#"width="20em" height="10em" viewBox="0 0 200 100""#, "<style>svg{font-size:20px}</style>"));
        assert!(close(w, 300.0) && close(h, 150.0), "<style> font-size + viewBox: {w} x {h}");

        let (_, _, w, h) = one(&doc(r#"width="10em" height="200px" viewBox="0 0 200 100""#, ""));
        assert!(close(w, 120.0) && close(h, 60.0), "mixed em/px smaller w: {w} x {h}");

        let (_, _, w, h) = one(&doc(r#"width="20em" height="10em""#, ""));
        assert!(close(w, 240.0) && close(h, 120.0), "20em x 10em without viewBox: {w} x {h}");

        let (_, _, w, h) = one(&doc(r#"width="20em" height="10em" style="font-size:20px""#, ""));
        assert!(close(w, 300.0) && close(h, 150.0), "style font-size without viewBox: {w} x {h}");

        let (_, _, w, h) = one(&doc(r#"width="40ch" height="20ex""#, ""));
        assert!(close(w, 240.0) && close(h, 120.0), "40ch x 20ex without viewBox: {w} x {h}");
    }
}

/// SVG transform lists (SVG 1.1 §7.6): a `transform` attribute is a LIST of
/// functions applied right to left, and `rotate` takes an optional centre.
/// Each arm maps a point through the imported transform and compares it with
/// the point SVG itself puts there.
#[cfg(test)]
mod transform_list_tests {
    use super::*;
    use crate::geometry::element::*;

    fn transform_of(t: &str) -> Option<Transform> {
        let d = svg_to_document(&format!(
            r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><g><rect x="0" y="0" width="1" height="1" fill="#000000" transform="{t}"/></g></svg>"##
        ));
        fn find(e: &Element) -> Option<Option<Transform>> {
            match e {
                Element::Rect(r) => Some(r.common.transform),
                Element::Group(g) => g.children.iter().find_map(|c| find(c)),
                Element::Layer(g) => g.children.iter().find_map(|c| find(c)),
                _ => None,
            }
        }
        d.layers.iter().find_map(find).expect("the rect")
    }

    /// `t` sends the file point (x, y) to the file point (ex, ey). Compared
    /// in pt, the model's space, through the importer's own conversion.
    fn maps(t: &str, (x, y): (f64, f64), (ex, ey): (f64, f64)) {
        let m = transform_of(t).unwrap_or_else(|| panic!("`{t}` imported as no transform"));
        let (gx, gy) = m.apply_point(pt(x), pt(y));
        assert!((gx - pt(ex)).abs() < 1e-9 && (gy - pt(ey)).abs() < 1e-9,
            "`{t}`: ({x}, {y}) -> ({}, {}), SVG puts it at ({ex}, {ey})", gx / pt(1.0), gy / pt(1.0));
    }

    #[test]
    fn rotate_about_a_centre() {
        // +90 deg with y down turns (+5, 0) from the centre into (0, +5).
        maps("rotate(90 10 0)", (15.0, 0.0), (10.0, 5.0));
        maps("rotate(-90 -37 164)", (-37.0, 154.0), (-47.0, 164.0));
    }

    #[test]
    fn a_list_applies_right_to_left() {
        maps("translate(10,0) rotate(90)", (1.0, 0.0), (10.0, 1.0));
        maps("scale(2) translate(5,0)", (0.0, 0.0), (10.0, 0.0));
        maps("translate(10 0), scale(2)", (1.0, 1.0), (12.0, 2.0));
    }

    #[test]
    fn skews_are_read() {
        maps("skewX(45)", (0.0, 1.0), (1.0, 1.0));
        maps("skewY(45)", (1.0, 0.0), (1.0, 1.0));
    }

    #[test]
    fn single_functions_still_read() {
        maps("translate(3,4)", (0.0, 0.0), (3.0, 4.0));
        maps("translate(3)", (0.0, 0.0), (3.0, 0.0));
        maps("rotate(90)", (1.0, 0.0), (0.0, 1.0));
        maps("scale(2,3)", (1.0, 1.0), (2.0, 3.0));
        maps("matrix(1,0,0,1,7,8)", (0.0, 0.0), (7.0, 8.0));
    }

    #[test]
    fn a_malformed_list_imports_no_transform() {
        assert!(transform_of("rotate(abc)").is_none());
        assert!(transform_of("translate(1,0) wobble(3)").is_none());
    }
}

/// Point-text `text-anchor` through the codec (PARAGRAPH.md §Storage): read,
/// normalised (`start` is the empty default), and written back only when set,
/// so every file without it stays byte-identical.
#[cfg(test)]
mod text_anchor_codec_tests {
    use super::*;
    use crate::geometry::element::*;

    fn text_of(attrs: &str) -> TextElem {
        let d = svg_to_document(&format!(
            r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="100" y="50" font-size="10" {attrs}>ABCD</text></svg>"##
        ));
        d.layers.iter().find_map(|l| match l {
            Element::Layer(g) => g.children.iter().find_map(|c| match &**c {
                Element::Text(t) => Some(t.clone()),
                _ => None,
            }),
            _ => None,
        }).expect("the text")
    }

    #[test]
    fn middle_and_end_are_read_and_start_is_the_default() {
        assert_eq!(text_of(r#"text-anchor="middle""#).text_anchor, "middle");
        assert_eq!(text_of(r#"text-anchor="end""#).text_anchor, "end");
        assert_eq!(text_of(r#"text-anchor="start""#).text_anchor, "");
        assert_eq!(text_of("").text_anchor, "");
        assert_eq!(text_of(r#"text-anchor="sideways""#).text_anchor, "");
    }

    #[test]
    fn an_anchor_is_written_back_and_read_again() {
        for a in ["middle", "end"] {
            let d = svg_to_document(&format!(
                r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="100" y="50" font-size="10" text-anchor="{a}">ABCD</text></svg>"##
            ));
            let out = document_to_svg(&d);
            assert!(out.contains(&format!(r#"text-anchor="{a}""#)), "writer dropped `{a}`:\n{out}");
            let again = svg_to_document(&out);
            assert_eq!(document_to_svg(&again), out, "`{a}` is a fixpoint");
        }
    }

    #[test]
    fn no_anchor_writes_no_attribute() {
        let d = svg_to_document(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="100" y="50" font-size="10" text-anchor="start">ABCD</text></svg>"##);
        assert!(!document_to_svg(&d).contains("text-anchor"));
    }

    /// The box a selection draws is where the glyphs are: its left edge is
    /// `x + anchor_shift(width)`, the width from the same measurer the bounds
    /// always used. Start keeps today's box exactly.
    #[test]
    fn bounds_sit_where_the_anchor_puts_the_line() {
        let start = Element::Text(text_of(""));
        let (sx, sy, sw, sh) = start.bounds();
        assert!(sw > 1.0, "a measured width: {sw}");
        for (attrs, k) in [(r#"text-anchor="middle""#, 0.5), (r#"text-anchor="end""#, 1.0)] {
            let (x, y, w, h) = Element::Text(text_of(attrs)).bounds();
            assert!((x - (sx - k * sw)).abs() < 1e-9, "{attrs}: left {x}, expected {}", sx - k * sw);
            assert_eq!((y, w, h), (sy, sw, sh), "{attrs}: only x moves");
        }
    }

    /// The canonical JSON the cross-language corpus compares omits an unset
    /// anchor, so every existing golden is unchanged, and carries a set one.
    #[test]
    fn canonical_json_carries_only_a_set_anchor() {
        let plain = crate::geometry::test_json::document_to_test_json(&svg_to_document(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="1" y="5" font-size="10">A</text></svg>"##));
        assert!(!plain.contains("text_anchor"), "{plain}");
        let set = crate::geometry::test_json::document_to_test_json(&svg_to_document(r##"<?xml version="1.0" encoding="UTF-8"?><svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="1" y="5" font-size="10" text-anchor="end">A</text></svg>"##));
        assert!(set.contains(r#""text_anchor":"end""#), "{set}");
        let back = crate::geometry::test_json::test_json_to_document(&set);
        assert_eq!(crate::geometry::test_json::document_to_test_json(&back), set, "JSON round trip");
    }

    #[test]
    fn svg_miter_limit_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_miter/miter_limit.json"));
        let root: serde_json::Value = serde_json::from_str(raw).expect("valid miter_limit.json");
        let cases = root["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 10);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            let expected = c["expected_miter_limit"].as_f64().unwrap();
            let expected_attr = c["expected_written_attr"].as_str().unwrap();

            let doc = svg_to_document(svg);
            let elem = &doc.layers[0].children().unwrap()[0];
            let stroke = elem.stroke().unwrap_or_else(|| panic!("{name}: missing stroke"));
            assert_eq!(
                stroke.miter_limit, expected,
                "{name}: imported miter_limit={}, expected {expected}",
                stroke.miter_limit
            );
            let out = document_to_svg(&doc);
            assert!(
                out.contains(expected_attr),
                "{name}: writer did not emit {expected_attr}:\n{out}"
            );
            let reopened_doc = svg_to_document(&out);
            let reopened = &reopened_doc.layers[0].children().unwrap()[0];
            let rt_stroke = reopened.stroke().unwrap_or_else(|| panic!("{name}: missing stroke after round-trip"));
            assert_eq!(
                rt_stroke.miter_limit, expected,
                "{name}: round-trip miter_limit={}, expected {expected}",
                rt_stroke.miter_limit
            );
        }
    }
}

#[cfg(test)]
mod damaged_path_data_tests {
    use super::*;

    fn xml_escape_attr(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '"' => out.push_str("&quot;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '\t' => out.push_str("&#9;"),
                '\n' => out.push_str("&#10;"),
                '\r' => out.push_str("&#13;"),
                _ => out.push(c),
            }
        }
        out
    }

    fn parse_path_via_svg(d: &str) -> Vec<PathCommand> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><path d="{}"/></svg>"#,
            xml_escape_attr(d)
        );
        let doc = svg_to_document(&svg);
        match &*doc.layers[0].children().unwrap()[0] {
            Element::Path(p) => p.d.clone(),
            other => panic!("expected Path, got {other:?}"),
        }
    }

    fn path_kinds(cmds: &[PathCommand]) -> String {
        cmds.iter().map(|c| match c {
            PathCommand::MoveTo { .. } => 'M',
            PathCommand::LineTo { .. } => 'L',
            PathCommand::CurveTo { .. } => 'C',
            PathCommand::QuadTo { .. } => 'Q',
            PathCommand::ClosePath => 'Z',
            _ => '?',
        }).collect()
    }

    fn path_coords(cmd: &PathCommand) -> Vec<f64> {
        match *cmd {
            PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => vec![x, y],
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => vec![x1, y1, x2, y2, x, y],
            PathCommand::QuadTo { x1, y1, x, y } => vec![x1, y1, x, y],
            _ => vec![],
        }
    }

    #[test]
    fn damaged_path_data_matches_chrome_fixture() {
        let raw = include_str!(concat!("../../../test_fixtures/", "path_data/damaged_paths.json"));
        let fx: serde_json::Value = serde_json::from_str(raw).expect("valid fixture json");
        let min_vectors = fx["min_vectors"].as_u64().unwrap() as usize;
        let cases = fx["cases"].as_array().unwrap();
        assert!(cases.len() >= min_vectors);
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let d = case["d"].as_str().unwrap();
            let expected_d = case["expected_d"].as_str().unwrap();
            let expected_count = case["expected_count"].as_u64().unwrap() as usize;
            let expected_kinds = case["expected_kinds"].as_str().unwrap();
            let got = parse_path_via_svg(d);
            let want = parse_path_via_svg(expected_d);
            assert_eq!(
                got.len(),
                expected_count,
                "{name}: got {} segments ({:?}), expected {expected_count} ({expected_kinds:?}) for d={d:?}",
                got.len(),
                path_kinds(&got),
            );
            assert_eq!(
                path_kinds(&got),
                expected_kinds,
                "{name}: kinds mismatch for d={d:?}",
            );
            assert_eq!(got.len(), want.len(), "{name}: parsed vs expected_d length mismatch");
            for (idx, (a, b)) in got.iter().zip(want.iter()).enumerate() {
                let ca = path_coords(a);
                let cb = path_coords(b);
                assert_eq!(ca.len(), cb.len(), "{name}[{idx}]: kind mismatch {a:?} vs {b:?}");
                for (va, vb) in ca.iter().zip(cb.iter()) {
                    assert!(
                        (va - vb).abs() < 1e-3,
                        "{name}[{idx}]: coordinate mismatch {a:?} vs {b:?} for d={d:?}",
                    );
                }
            }
        }
    }

    #[test]
    fn damaged_path_data_is_linear_on_pathological_inputs() {
        assert_eq!(path_kinds(&parse_path_d("M10 10\x0cL50 10")), "ML");
        assert_eq!(path_kinds(&parse_path_d("M10 10\x0bL50 10")), "M");

        let start = std::time::Instant::now();
        let after_z = format!("M0 0L9 9Z {}", "30 ".repeat(5000));
        assert_eq!(path_kinds(&parse_path_d(&after_z)), "MLZ");
        assert!(parse_path_d(&"M".repeat(20000)).is_empty());
        assert!(parse_path_d(&"1 ".repeat(20000)).is_empty());
        assert!(parse_path_d(&",,".repeat(20000)).is_empty());
        let long_cut = format!("M10 10 {}X {}", "L20 20 ".repeat(2000), "L30 30 ".repeat(2000));
        assert_eq!(path_kinds(&parse_path_d(&long_cut)).len(), 2001);
        assert!(start.elapsed().as_secs_f64() < 2.0, "path parser exceeded 2s budget");
    }

    #[test]
    fn svg_linear_gradients_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_gradients/linear_gradients.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid JSON");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 14);

        let angle_diff = |a: f64, b: f64| -> f64 {
            let mut d = (a - b) % 360.0;
            if d > 180.0 { d -= 360.0; }
            if d < -180.0 { d += 360.0; }
            d.abs()
        };

        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            let doc = svg_to_document(svg);
            let Element::Rect(r) = doc.layers[0].children().unwrap()[0].as_ref() else {
                panic!("{name}: expected Rect");
            };
            let g = r.fill_gradient.as_ref().unwrap_or_else(|| panic!("{name}: fill_gradient missing"));
            if c["expected_type"].as_str().unwrap() == "linear" {
                assert_eq!(g.gtype, GradientType::Linear, "{name}: expected linear");
                let want_angle = c["expected_angle"].as_f64().unwrap();
                assert!(
                    angle_diff(g.angle, want_angle) < 1e-2,
                    "{name}: angle={:.4}, expected {:.4}",
                    g.angle,
                    want_angle
                );
                let want_stops = c["expected_stops"].as_array().unwrap();
                assert_eq!(g.stops.len(), want_stops.len(), "{name}: stop count");
                for (idx, (got, want)) in g.stops.iter().zip(want_stops.iter()).enumerate() {
                    let wloc = want["location"].as_f64().unwrap();
                    assert!(
                        (got.location - wloc).abs() < 1e-2,
                        "{name}[{idx}]: location={:.4}, expected {:.4}",
                        got.location,
                        wloc
                    );
                    let (cr, cg, cb, _) = got.color.to_rgba();
                    let got_rgb = [(cr * 255.0).round() as i32, (cg * 255.0).round() as i32, (cb * 255.0).round() as i32];
                    let wrgb: Vec<i32> = want["rgb"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
                    for ch in 0..3 {
                        assert!(
                            (got_rgb[ch] - wrgb[ch]).abs() <= 1,
                            "{name}[{idx}]: rgb={got_rgb:?}, expected {wrgb:?}"
                        );
                    }
                }
            } else {
                assert_eq!(g.gtype, GradientType::Radial, "{name}: expected radial");
                let want = c["expected_radius"].as_f64().unwrap();
                assert!((g.radius - want).abs() < 1e-1, "{name}: radius={:.4}, expected {want:.4}", g.radius);
                assert_eq!(g.aspect_ratio, 100.0, "{name}: a circle");
            }
        }
    }

    #[test]
    fn svg_stop_offsets_and_cut_color_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_gradients/stop_offsets_and_cut_color.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid stop_offsets_and_cut_color.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 18);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            assert_eq!(got, want, "{name}: differs from twin");
        }
    }

    #[test]
    fn svg_text_gradient_fill_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_gradients/text_gradient_fill.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid text_gradient_fill.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 16);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            assert_eq!(got, want, "{name}: differs from twin");
        }
        let rect_doc = svg_to_document(data["rect_control_svg"].as_str().unwrap());
        let Element::Rect(rect) = rect_doc.layers[0].children().unwrap()[0].as_ref() else {
            panic!("rect control did not parse as Rect");
        };
        assert!(rect.fill.is_none(), "rect control must keep fill = None");
        let g = rect.fill_gradient.as_ref().expect("rect control must keep fill_gradient");
        assert!(g.stops.len() >= 2);
    }

    #[test]
    fn svg_open_unread_notice_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_open_notice/unread_parts.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid JSON");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 32);

        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace.json loads");
        let dlg_spec = ws.dialog("open_unread_notice").expect("open_unread_notice dialog exists");
        assert_eq!(dlg_spec["summary"].as_str(), Some("Some Parts Were Left Out"));
        let children = dlg_spec["content"]["children"].as_array().expect("dialog children");
        let text_nodes: Vec<&serde_json::Value> = children
            .iter()
            .filter(|c| c.get("type").and_then(|t| t.as_str()) == Some("text"))
            .collect();
        assert_eq!(text_nodes.len(), 2);

        let empty_state = serde_json::Map::new();
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            let can_overwrite = c["can_overwrite"].as_bool().unwrap();
            let expected_kinds: Vec<&str> = c["expected_kinds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();

            let got = svg_unread_parts(svg);
            assert_eq!(got, expected_kinds, "{name}: unread kinds mismatch");

            let params = svg_unread_notice_params(svg, can_overwrite);
            if expected_kinds.is_empty() {
                assert!(params.is_none(), "{name}: expected no dialog params");
                continue;
            }
            let params = params.unwrap_or_else(|| panic!("{name}: expected dialog params"));
            let ds = crate::interpreter::dialog_state::build_dialog_state(
                "open_unread_notice",
                &params,
                &empty_state,
                &serde_json::Value::Null,
            )
            .unwrap_or_else(|| panic!("{name}: dialog failed to open"));

            let ctx = serde_json::json!({
                "state": {},
                "dialog": ds.state,
                "param": ds.params,
            });
            let line1 = crate::interpreter::expr::eval_text(
                text_nodes[0]["content"].as_str().unwrap(),
                &ctx,
            );
            assert_eq!(
                line1,
                c["expected_sentence"].as_str().unwrap(),
                "{name}: rendered sentence mismatch"
            );
            let vis2 = crate::interpreter::expr::eval(
                text_nodes[1]["bind"]["visible"].as_str().unwrap(),
                &ctx,
            )
            .to_bool();
            assert_eq!(
                vis2,
                c["expected_overwrite_visible"].as_bool().unwrap(),
                "{name}: overwrite line visibility mismatch"
            );
            let line2 = crate::interpreter::expr::eval_text(
                text_nodes[1]["content"].as_str().unwrap(),
                &ctx,
            );
            assert_eq!(line2, "If you save over it, they will be gone.");
        }
    }

    #[test]
    fn svg_empty_svg_layer_name_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_open_notice/empty_svg_layer.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid empty_svg_layer.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 3);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let doc = svg_to_document(c["svg"].as_str().unwrap());
            assert_eq!(doc.layers.len(), 1, "{name}: expected 1 layer");
            assert!(doc.layers[0].children().unwrap().is_empty(), "{name}: expected empty layer");
            assert_eq!(
                doc.layers[0].common().name.as_deref(),
                Some(c["expected_layer_name"].as_str().unwrap()),
                "{name}: layer name mismatch"
            );
        }
    }

    #[test]
    fn svg_broken_xml_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_open_notice/broken_xml.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid broken_xml.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert_eq!(cases.len(), 112);
        let notice = &data["refused_notice"];
        let paste_notice = &data["paste_refused_notice"];
        let filename = notice["filename"].as_str().unwrap();
        // What the person is told, in the words of open_refused_notice.yaml.
        let ws = crate::interpreter::workspace::Workspace::load().expect("workspace.json loads");
        let spec = ws.dialog("open_refused_notice").expect("open_refused_notice dialog exists");
        assert_eq!(spec["summary"], notice["summary"]);
        assert_eq!(spec["summary"], paste_notice["summary"]);
        let said = |params: &serde_json::Map<String, serde_json::Value>| -> Vec<serde_json::Value> {
            let ds = crate::interpreter::dialog_state::build_dialog_state(
                "open_refused_notice", params, &serde_json::Map::new(), &serde_json::Value::Null).expect("the dialog opens");
            let ctx = serde_json::json!({ "state": {}, "dialog": ds.state, "param": ds.params });
            spec["content"]["children"].as_array().unwrap().iter().filter(|c| c["type"] == "text")
                .map(|c| crate::interpreter::expr::eval_text(c["content"].as_str().unwrap(), &ctx).into()).collect()
        };
        let mut failed = Vec::new();
        // A file's name is a value, never an expression: "not finished.svg" is not `true`.
        let names = notice["names"].as_array().unwrap();
        assert_eq!(names.len(), 8);
        for name in names.iter().map(|n| n.as_str().unwrap()) {
            let want: Vec<_> = notice["lines"].as_array().unwrap().iter()
                .map(|l| serde_json::Value::from(l.as_str().unwrap().replace(filename, name))).collect();
            let got = said(&open_svg_or_refuse("<svg", name).unwrap_err());
            if got != want {
                failed.push(format!("the name {name:?}: said {got:?}"));
            }
        }
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            let well_formed = c["well_formed"].as_bool().unwrap();
            let got = try_svg_to_document(svg);
            if !well_formed {
                if got.is_some() {
                    failed.push(format!("{name}: expected None from try_svg_to_document, got Some"));
                    continue;
                }
                if try_open_svg_document(svg).is_some() {
                    failed.push(format!("{name}: expected None from try_open_svg_document, got Some"));
                    continue;
                }
                match open_svg_or_refuse(svg, filename) {
                    Err(params) if serde_json::json!(said(&params)) == notice["lines"] => {}
                    other => failed.push(format!("{name}: opened, or said {:?}", other.map(|_| ()).map_err(|p| said(&p)))),
                }
                match crate::document::op_apply::paste_refused_notice_params(Some(svg)) {
                    Some(params) if serde_json::json!(said(&params)) == paste_notice["lines"] => {}
                    other => failed.push(format!("{name}: paste refused notice {:?}", other.map(|p| said(&p)))),
                }
                let fallback = svg_to_document(svg);
                if fallback.layers.len() != 1
                    || !fallback.layers[0].children().unwrap().is_empty()
                    || fallback.layers[0].common().name.as_deref() != Some("Layer")
                {
                    failed.push(format!("{name}: expected single empty Layer fallback"));
                }
            } else {
                let Some(doc) = got else {
                    failed.push(format!("{name}: expected Some from try_svg_to_document, got None"));
                    continue;
                };
                let count: usize = doc.layers.iter().map(|l| l.children().unwrap().len()).sum();
                let want = c["expected_elements"].as_u64().unwrap() as usize;
                if count != want {
                    failed.push(format!("{name}: expected {want} elements, got {count}"));
                }
                if open_svg_or_refuse(svg, filename).is_err() {
                    failed.push(format!("{name}: refused"));
                }
                if crate::document::op_apply::paste_refused_notice_params(Some(svg)).is_some() {
                    failed.push(format!("{name}: well-formed SVG triggered paste refused notice"));
                }
            }
        }
        for (key, svg) in [("begins_as_svg", true), ("begins_as_text", false)] {
            for text in paste_notice[key].as_array().expect(key) {
                if crate::document::op_apply::clipboard_text_is_svg(text.as_str().unwrap()) != svg {
                    failed.push(format!("{key}: {text}"));
                }
            }
        }
        let marks = paste_notice["after_byte_order_marks"].as_array().expect("after_byte_order_marks");
        assert!(marks.len() >= 3);
        for row in marks {
            let text = "\u{FEFF}".repeat(row[0].as_u64().unwrap() as usize) + row[1].as_str().unwrap();
            if crate::document::op_apply::clipboard_text_is_svg(&text) != row[2].as_bool().unwrap() {
                failed.push(format!("after_byte_order_marks: {row}"));
            }
        }
        for silent in [None, Some(""), Some("hello"), Some("<b>not svg</b>"), Some("   ")] {
            if crate::document::op_apply::paste_refused_notice_params(silent).is_some() {
                failed.push(format!("silent payload {silent:?} triggered paste refused notice"));
            }
        }
        assert!(failed.is_empty(), "broken_xml.json mismatches ({}/{}):\n{}", failed.len(), cases.len(), failed.join("\n"));
    }

    #[test]
    fn svg_undeclared_xlink_resolves_target_and_unread() {
        // Row 860: undeclared `xlink:href` resolves its target and feeds unread-parts.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><rect id="r" width="10" height="10"/></defs><use xlink:href="#r"/></svg>"##;
        let doc = try_svg_to_document(svg).expect("opens without xmlns:xlink");
        assert_eq!(doc.layers.len(), 1);
        let kids = doc.layers[0].children().unwrap();
        assert_eq!(kids.len(), 1);
        assert!(matches!(*kids[0], Element::Rect(_)), "expected resolved Rect, got {:?}", kids[0]);

        let unread_svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><image id="im" width="10" height="10" href="x.png"/></defs><use xlink:href="#im"/></svg>"##;
        assert_eq!(svg_unread_parts(unread_svg), vec!["image"]);

        // Row 860 review (line 306): undeclared inkscape layer keeps its label and miter limit 4.
        let undecl_layer = r##"<svg xmlns="http://www.w3.org/2000/svg"><g inkscape:groupmode="layer" inkscape:label="Bg"><path d="M0 0 L10 0 L10 10" fill="none" stroke="black"/></g></svg>"##;
        let layer_doc = try_svg_to_document(undecl_layer).expect("opens without xmlns:inkscape");
        assert_eq!(layer_doc.layers.len(), 1);
        if let Element::Layer(l) = &layer_doc.layers[0] {
            assert_eq!(l.name(), "Bg");
        } else {
            panic!("expected Layer, got {:?}", layer_doc.layers[0]);
        }
        let layer_kids = layer_doc.layers[0].children().unwrap();
        if let Element::Path(p) = &*layer_kids[0] {
            assert_eq!(p.stroke.as_ref().unwrap().miter_limit, 4.0);
        } else {
            panic!("expected Path inside undeclared inkscape layer, got {:?}", layer_kids[0]);
        }
    }

    #[test]
    fn svg_xlink_href_resolved_by_namespace_uri() {
        use crate::geometry::live::LiveVariant;
        // Rows 869 & 882 MED-3: XLink href is resolved by namespace URI, not literal prefix.
        let svg_ns1 = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:ns1="http://www.w3.org/1999/xlink" width="200" height="120"><defs><rect id="r" x="10" y="10" width="30" height="30" fill="#cc2222" stroke="none"/><linearGradient id="base"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient><linearGradient id="g" ns1:href="#base" x1="0" y1="0" x2="100" y2="0" gradientUnits="userSpaceOnUse"/><path id="p" d="M10 90 L110 90"/></defs><use ns1:href="#r"/><rect x="10" y="50" width="80" height="20" fill="url(#g)"/><text font-size="14"><textPath ns1:href="#p">Hi</textPath></text></svg>"##;
        let doc = try_svg_to_document(svg_ns1).expect("ns1:href opens");
        let kids = doc.layers[0].children().unwrap();
        assert!(matches!(&*kids[0], Element::Live(LiveVariant::Reference(r)) if r.target.0 == "r"), "got {:?}", kids[0]);
        assert!(matches!(&*kids[1], Element::Rect(r) if r.fill_gradient.as_ref().is_some_and(|g| g.stops.len() >= 2)), "got {:?}", kids[1]);
        assert!(matches!(&*kids[2], Element::TextPath(tp) if tp.d.len() >= 2), "got {:?}", kids[2]);

        for bad_uri in ["http://x", "http://www.w3.org/1999/xlink/", "https://www.w3.org/1999/xlink", "h tp://x"] {
            let svg_bad = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="{bad_uri}" width="200" height="120"><defs><rect id="r" x="10" y="10" width="30" height="30" fill="#cc2222" stroke="none"/><linearGradient id="base"><stop offset="0" stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient><linearGradient id="g" xlink:href="#base" x1="0" y1="0" x2="100" y2="0" gradientUnits="userSpaceOnUse"/><path id="p" d="M10 90 L110 90"/><image id="im" width="10" height="10" href="x.png"/></defs><use xlink:href="#r"/><rect x="10" y="50" width="80" height="20" fill="url(#g)"/><text font-size="14"><textPath xlink:href="#p">Hi</textPath></text><use xlink:href="#im"/></svg>"##
            );
            let bad_doc = try_svg_to_document(&svg_bad).expect("bad_uri opens");
            let bkids = bad_doc.layers[0].children().unwrap();
            assert!(matches!(&*bkids[0], Element::Live(LiveVariant::Reference(r)) if r.target.0.is_empty()), "{bad_uri}: {:?}", bkids[0]);
            assert!(matches!(&*bkids[1], Element::Rect(r) if r.fill_gradient.is_none()), "{bad_uri}: {:?}", bkids[1]);
            assert!(matches!(&*bkids[2], Element::TextPath(tp) if tp.d.is_empty()), "{bad_uri}: {:?}", bkids[2]);
            assert!(svg_unread_parts(&svg_bad).is_empty(), "{bad_uri}: unexpected unread");
        }

        // Spoofed internal attribute name cannot resolve a target.
        let spoof = r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><rect id="r" width="10" height="10" fill="red" stroke="none"/></defs><use _jas_xlink_href="#r"/></svg>"##;
        let spoof_doc = try_svg_to_document(spoof).expect("spoof opens");
        let skids = spoof_doc.layers[0].children().unwrap();
        assert!(matches!(&*skids[0], Element::Live(LiveVariant::Reference(r)) if r.target.0.is_empty()), "spoof: {:?}", skids[0]);

        // Deep-group flattening preserves ns1:href target after outer <g>/<a> collapse.
        let deep = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><rect id="r" width="10" height="10" fill="red" stroke="none"/></defs><g xmlns:ns1="http://www.w3.org/1999/xlink">{}<use ns1:href="#r"/>{}</g></svg>"##,
            r##"<a ns1:href="https://example.com">"##.repeat(66),
            "</a>".repeat(66),
        );
        let deep_doc = try_svg_to_document(&deep).expect("deep opens");
        let mut stack: Vec<&Element> = deep_doc.layers.iter().collect();
        let mut found_target: Option<&str> = None;
        while let Some(el) = stack.pop() {
            match el {
                Element::Live(LiveVariant::Reference(r)) => { found_target = Some(&r.target.0); break; }
                Element::Layer(l) => stack.extend(l.children.iter().map(|c| c.as_ref())),
                Element::Group(g) => stack.extend(g.children.iter().map(|c| c.as_ref())),
                _ => {}
            }
        }
        assert_eq!(found_target, Some("r"));
    }

    #[test]
    fn svg_css_undeclared_attr_prefix_does_not_collide_with_unprefixed() {
        // Row 870: `x-bind:class="a"` must not match `.a` or `[class="a"]` and
        // must not overwrite a real `class` / `id` attribute in HashMap order.
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="80">
            <style>
                .a { fill: #ff0000; }
                .b { fill: #00aa00; }
                [class="a"] { stroke: #0000ff; }
                #x { opacity: 0.3; }
                #y { stroke-width: 4; }
                [*|class="a"] { stroke-linecap: round; }
            </style>
            <rect x="0" y="0" width="20" height="20" x-bind:class="a"/>
            <rect x="30" y="0" width="20" height="20" x-bind:class="a" v-bind:class="c" class="b" v-bind:id="x" id="y" stroke="#000000"/>
        </svg>"##;
        let doc = try_svg_to_document(svg).expect("opens");
        let kids = doc.layers[0].children().unwrap();
        assert_eq!(kids.len(), 2);
        if let Element::Rect(r0) = &*kids[0] {
            // Did not match `.a` (stays default black) or `[class="a"]` (no stroke).
            assert_eq!(r0.fill.as_ref().unwrap().color, Color::rgb(0.0, 0.0, 0.0));
            assert!(r0.stroke.is_none());
        } else {
            panic!("expected Rect 0, got {:?}", kids[0]);
        }
        if let Element::Rect(r1) = &*kids[1] {
            // Matched `.b` (green), `#y` (width 4 px = 3 pt), `[*|class="a"]` (round cap), not `#x` (opacity 1).
            let (r, g, b, _) = r1.fill.as_ref().unwrap().color.to_rgba();
            assert!((r - 0.0).abs() < 1e-3 && (g - 170.0 / 255.0).abs() < 1e-3 && (b - 0.0).abs() < 1e-3);
            assert!((r1.common.opacity - 1.0).abs() < 1e-6);
            let s = r1.stroke.as_ref().unwrap();
            assert!((s.width - 3.0).abs() < 1e-6);
            assert_eq!(s.linecap, LineCap::Round);
        } else {
            panic!("expected Rect 1, got {:?}", kids[1]);
        }
    }

    #[test]
    fn svg_unread_parts_deep_use_chain_and_cycles() {
        // Row 552 (#1411 review): 20,000-use chain must not overflow the stack
        // (tested on a 2 MB thread matching WASM/worker stack constraints), and
        // 2-node / self-use cycles must terminate cleanly under a visit bound.
        let handle = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let n = 20_000usize;
                let mut chain = String::with_capacity(n * 36 + 128);
                chain.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg"><defs><image id="u0" width="10" height="10" href="x.png"/>"#);
                for i in 1..=n {
                    use std::fmt::Write;
                    let _ = write!(&mut chain, r##"<use id="u{i}" href="#u{}"/>"##, i - 1);
                }
                chain.push_str(&format!(r##"</defs><use href="#u{n}"/></svg>"##));
                let (parts, visits, total) = svg_unread_parts_counted(&chain);
                assert_eq!(parts, vec!["image"]);
                assert!(visits <= total * 10, "chain visits={visits} exceeded 10x total={total}");

                let two_cycle = r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><use id="a" href="#b"/><use id="b" href="#a"/></defs><use href="#a"/></svg>"##;
                let (parts2, visits2, total2) = svg_unread_parts_counted(two_cycle);
                assert!(parts2.is_empty());
                assert!(visits2 <= total2 * 10, "two-cycle visits={visits2} exceeded 10x total={total2}");

                let self_cycle = r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><use id="s" href="#s"/></defs><use href="#s"/></svg>"##;
                let (parts3, visits3, total3) = svg_unread_parts_counted(self_cycle);
                assert!(parts3.is_empty());
                assert!(visits3 <= total3 * 10, "self-cycle visits={visits3} exceeded 10x total={total3}");
            })
            .expect("spawn test thread");
        handle.join().expect("deep use chain / cycle test panicked");
    }

    fn max_container_depth(doc: &Document) -> usize {
        let mut best = 0usize;
        let mut stack: Vec<(&Element, usize)> = doc.layers.iter().map(|l| (l, 1)).collect();
        while let Some((elem, depth)) = stack.pop() {
            match elem {
                Element::Layer(l) => {
                    best = best.max(depth);
                    for c in &l.children {
                        stack.push((c.as_ref(), depth + 1));
                    }
                }
                Element::Group(g) => {
                    best = best.max(depth);
                    for c in &g.children {
                        stack.push((c.as_ref(), depth + 1));
                    }
                }
                _ => {}
            }
        }
        best
    }

    fn mul_transform(p: &Transform, q: &Transform) -> Transform {
        Transform {
            a: p.a * q.a + p.c * q.b,
            b: p.b * q.a + p.d * q.b,
            c: p.a * q.c + p.c * q.d,
            d: p.b * q.c + p.d * q.d,
            e: p.a * q.e + p.c * q.f + p.e,
            f: p.b * q.e + p.d * q.f + p.f,
        }
    }

    fn walk_doc_with_ctm(doc: &Document) -> Vec<(&Element, Transform)> {
        let mut out = Vec::new();
        let mut stack: Vec<(&Element, Transform)> =
            doc.layers.iter().rev().map(|l| (l, Transform::IDENTITY)).collect();
        while let Some((elem, parent_ctm)) = stack.pop() {
            let ctm = match &elem.common().transform {
                Some(own) => mul_transform(&parent_ctm, own),
                None => parent_ctm,
            };
            out.push((elem, ctm));
            match elem {
                Element::Layer(l) => {
                    for c in l.children.iter().rev() {
                        stack.push((c.as_ref(), ctm));
                    }
                }
                Element::Group(g) => {
                    for c in g.children.iter().rev() {
                        stack.push((c.as_ref(), ctm));
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn rect_world_bbox(r: &RectElem, ctm: &Transform) -> (f64, f64, f64, f64) {
        let pts = [
            (r.x, r.y),
            (r.x + r.width, r.y),
            (r.x, r.y + r.height),
            (r.x + r.width, r.y + r.height),
        ];
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for (x, y) in pts {
            let wx = ctm.a * x + ctm.c * y + ctm.e;
            let wy = ctm.b * x + ctm.d * y + ctm.f;
            min_x = min_x.min(wx);
            min_y = min_y.min(wy);
            max_x = max_x.max(wx);
            max_y = max_y.max(wy);
        }
        (min_x, min_y, max_x - min_x, max_y - min_y)
    }

    fn color_to_hex(c: &Color) -> String {
        let (r, g, b, _) = c.to_rgba();
        format!(
            "#{:02x}{:02x}{:02x}",
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8
        )
    }

    fn vis_name(v: Visibility) -> &'static str {
        match v {
            Visibility::Invisible => "invisible",
            Visibility::Outline => "outline",
            Visibility::Preview => "preview",
        }
    }

    #[test]
    fn svg_deep_groups_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_deep_groups/deep_groups.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid JSON");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 19);

        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            let doc = svg_to_document(svg);

            let want_depth = c["expected_max_depth"].as_u64().unwrap() as usize;
            let got_depth = max_container_depth(&doc);
            assert!(got_depth <= want_depth, "{name}: container depth {got_depth} > {want_depth}");
            assert_eq!(got_depth, want_depth, "{name}: container depth mismatch");

            let want_notice = c["expected_notice_deep_groups"].as_bool().unwrap();
            let got_parts = svg_unread_parts(svg);
            let got_notice = got_parts.contains(&"deep_groups");
            assert_eq!(got_notice, want_notice, "{name}: deep_groups notice mismatch");
            if let Some(exp_kinds) = c.get("expected_notice_kinds").and_then(|v| v.as_array()) {
                let want_kinds: Vec<&str> = exp_kinds.iter().map(|v| v.as_str().unwrap()).collect();
                assert_eq!(got_parts, want_kinds, "{name}: notice kinds mismatch");
            }

            let walked = walk_doc_with_ctm(&doc);
            let rects: Vec<(&RectElem, Transform)> = walked
                .iter()
                .filter_map(|(e, ctm)| match e {
                    Element::Rect(r) => Some((r, *ctm)),
                    _ => None,
                })
                .collect();
            let texts: Vec<&TextElem> = walked
                .iter()
                .filter_map(|(e, _)| match e {
                    Element::Text(t) => Some(t),
                    _ => None,
                })
                .collect();

            if let Some(exp_rects) = c.get("expected_rects").and_then(|v| v.as_array()) {
                assert_eq!(rects.len(), exp_rects.len(), "{name}: rect count mismatch");
                for (idx, ((r, ctm), exp)) in rects.iter().zip(exp_rects).enumerate() {
                    if let Some(f) = exp.get("fill").and_then(|v| v.as_str()) {
                        let got = r.fill.as_ref().map(|x| color_to_hex(&x.color));
                        assert_eq!(got.as_deref(), Some(f), "{name}[{idx}]: fill mismatch");
                    }
                    if let Some(s) = exp.get("stroke").and_then(|v| v.as_str()) {
                        let got = r.stroke.as_ref().map(|x| color_to_hex(&x.color));
                        assert_eq!(got.as_deref(), Some(s), "{name}[{idx}]: stroke mismatch");
                    }
                    if let Some(sw) = exp.get("stroke_width_pt").and_then(|v| v.as_f64()) {
                        let got = r.stroke.as_ref().expect("expected stroke").width;
                        assert!((got - sw).abs() < 1e-3, "{name}[{idx}]: stroke_width={got}, want {sw}");
                    }
                    if let Some(op) = exp.get("opacity").and_then(|v| v.as_f64()) {
                        assert!((r.common.opacity - op).abs() < 1e-4, "{name}[{idx}]: opacity={}, want {op}", r.common.opacity);
                    }
                    if let Some(v) = exp.get("visibility").and_then(|v| v.as_str()) {
                        assert_eq!(vis_name(r.common.visibility), v, "{name}[{idx}]: visibility mismatch");
                    }
                    if let Some(hm) = exp.get("has_mask").and_then(|v| v.as_bool()) {
                        assert_eq!(r.common.mask.is_some(), hm, "{name}[{idx}]: has_mask mismatch");
                    }
                    if let Some(wx_want) = exp.get("world_x").and_then(|v| v.as_f64()) {
                        let (wx, wy, ww, wh) = rect_world_bbox(r, ctm);
                        let wy_want = exp["world_y"].as_f64().unwrap();
                        let ww_want = exp["world_w"].as_f64().unwrap();
                        let wh_want = exp["world_h"].as_f64().unwrap();
                        assert!((wx - wx_want).abs() < 1e-2, "{name}[{idx}]: world_x={wx}, want {wx_want}");
                        assert!((wy - wy_want).abs() < 1e-2, "{name}[{idx}]: world_y={wy}, want {wy_want}");
                        assert!((ww - ww_want).abs() < 1e-2, "{name}[{idx}]: world_w={ww}, want {ww_want}");
                        assert!((wh - wh_want).abs() < 1e-2, "{name}[{idx}]: world_h={wh}, want {wh_want}");
                    }
                }
            }

            if let Some(exp_texts) = c.get("expected_texts").and_then(|v| v.as_array()) {
                assert_eq!(texts.len(), exp_texts.len(), "{name}: text count mismatch");
                for (idx, (t, exp)) in texts.iter().zip(exp_texts).enumerate() {
                    assert_eq!(t.content(), exp["content"].as_str().unwrap(), "{name}[{idx}]: content");
                    assert_eq!(t.font_family, exp["font_family"].as_str().unwrap(), "{name}[{idx}]: font_family");
                    let fs_want = exp["font_size_pt"].as_f64().unwrap();
                    assert!((t.font_size - fs_want).abs() < 1e-2, "{name}[{idx}]: font_size={}, want {fs_want}", t.font_size);
                    assert_eq!(t.font_weight, exp["font_weight"].as_str().unwrap(), "{name}[{idx}]: font_weight");
                    assert_eq!(t.font_style, exp["font_style"].as_str().unwrap(), "{name}[{idx}]: font_style");
                }
            }

            if let Some(ekg) = c.get("expected_kept_group") {
                let want_id = ekg["id"].as_str().unwrap();
                let want_op = ekg["opacity"].as_f64().unwrap();
                let found: Vec<&GroupElem> = walked
                    .iter()
                    .filter_map(|(e, _)| match e {
                        Element::Group(g) if g.common.id.as_deref() == Some(want_id) => Some(g),
                        _ => None,
                    })
                    .collect();
                assert_eq!(found.len(), 1, "{name}: expected kept group id={want_id}");
                assert!((found[0].common.opacity - want_op).abs() < 1e-4, "{name}: kept group opacity");
                if let Some(hm) = ekg.get("has_mask").and_then(|v| v.as_bool()) {
                    assert_eq!(found[0].common.mask.is_some(), hm, "{name}: kept group has_mask mismatch");
                }
            }

            if let Some(tid) = c.get("expected_use_target_id").and_then(|v| v.as_str()) {
                let has_ref = walked.iter().any(|(e, _)| {
                    matches!(e, Element::Live(crate::geometry::live::LiveVariant::Reference(r)) if r.target.0 == tid)
                });
                let has_sym = doc.symbols.iter().any(|s| s.common().id.as_deref() == Some(tid));
                assert!(has_ref, "{name}: missing ReferenceElem targeting {tid}");
                assert!(has_sym, "{name}: target id {tid} not found in doc.symbols");
            }
        }
    }

    #[test]
    fn svg_deep_groups_10000_open_draw_save_print_reopen() {
        // Row 615: 10,000 nested <g> must open, draw, save, print (PDF), and
        // reopen cleanly on a 1 MiB stack (matching WASM's stack wall).
        let handle = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let n = 10_000usize;
                let mut svg = String::with_capacity(n * 42 + 256);
                svg.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">"#);
                for _ in 0..n {
                    svg.push_str(r#"<g transform="translate(0.01, 0)">"#);
                }
                svg.push_str(r##"<rect x="0" y="0" width="20" height="20" fill="#ff0000"/>"##);
                for _ in 0..n {
                    svg.push_str("</g>");
                }
                svg.push_str("</svg>");

                assert!(svg_unread_parts(&svg).contains(&"deep_groups"));
                let doc = open_svg_document(&svg);
                assert!(max_container_depth(&doc) <= 64);

                let walked = walk_doc_with_ctm(&doc);
                let rects: Vec<(&RectElem, Transform)> = walked
                    .iter()
                    .filter_map(|(e, ctm)| match e {
                        Element::Rect(r) => Some((r, *ctm)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(rects.len(), 1);
                let (wx, _, ww, _) = rect_world_bbox(rects[0].0, &rects[0].1);
                assert!((wx - 75.0).abs() < 0.2, "10k world_x={wx}");
                assert!((ww - 15.0).abs() < 0.1, "10k world_w={ww}");

                // Draw through Painter seam
                let mut rec = crate::painter::recording::RecordingPainter::new();
                crate::document::paint::emit_document(&mut rec, &doc, 0.25);
                assert!(!rec.commands().is_empty(), "10k draw emitted no commands");

                // Print / export PDF
                let pdf = crate::geometry::pdf::document_to_pdf(&doc);
                assert!(pdf.starts_with(b"%PDF-"), "10k PDF export failed");

                // Save and reopen
                let saved = document_to_svg(&doc);
                assert!(!svg_unread_parts(&saved).contains(&"deep_groups"));
                let reopened = open_svg_document(&saved);
                assert!(max_container_depth(&reopened) <= 64);
                let r_rects: Vec<(&RectElem, Transform)> = walk_doc_with_ctm(&reopened)
                    .into_iter()
                    .filter_map(|(e, ctm)| match e {
                        Element::Rect(r) => Some((r, ctm)),
                        _ => None,
                    })
                    .collect();
                assert_eq!(r_rects.len(), 1);
                let (rwx, _, rww, _) = rect_world_bbox(r_rects[0].0, &r_rects[0].1);
                assert!((rwx - 75.0).abs() < 0.2, "reopened world_x={rwx}");
                assert!((rww - 15.0).abs() < 0.1, "reopened world_w={rww}");

                // Tier-2 at scale: 10,000 non-Tier-1 groups carrying opacity & fill
                let mut op_svg = String::with_capacity(n * 42 + 256);
                op_svg.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">"#);
                for _ in 0..n {
                    op_svg.push_str(r##"<g opacity="0.9999" fill="#ff0000">"##);
                }
                op_svg.push_str(r#"<rect x="0" y="0" width="20" height="20"/>"#);
                for _ in 0..n {
                    op_svg.push_str("</g>");
                }
                op_svg.push_str("</svg>");
                let op_doc = open_svg_document(&op_svg);
                assert!(max_container_depth(&op_doc) <= 64);

                // Deep <g> inside <defs> must also flatten safely
                let d_n = 1_000usize;
                let mut defs_svg = String::with_capacity(d_n * 8 + 256);
                defs_svg.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200"><defs>"#);
                for _ in 0..d_n {
                    defs_svg.push_str("<g>");
                }
                defs_svg.push_str(r##"<rect id="m" x="0" y="0" width="10" height="10" fill="#ff0000"/>"##);
                for _ in 0..d_n {
                    defs_svg.push_str("</g>");
                }
                defs_svg.push_str(r##"</defs><use href="#m"/></svg>"##);
                let defs_doc = open_svg_document(&defs_svg);
                assert!(max_container_depth(&defs_doc) <= 64);

                // Row 617: 10,000 nested <a>, <switch>, and <svg> must open, draw,
                // print (PDF), save, and reopen on a 2 MiB stack.
                for tag in ["a", "switch", "svg"] {
                    let open_tag = format!("<{tag}>");
                    let close_tag = format!("</{tag}>");
                    let mut c_svg = String::with_capacity(n * (open_tag.len() + close_tag.len()) + 256);
                    c_svg.push_str(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">"#);
                    for _ in 0..n { c_svg.push_str(&open_tag); }
                    c_svg.push_str(r##"<rect x="1" y="1" width="5" height="5" fill="#ff0000"/>"##);
                    for _ in 0..n { c_svg.push_str(&close_tag); }
                    c_svg.push_str("</svg>");

                    assert!(svg_unread_parts(&c_svg).contains(&"deep_groups"), "10k <{tag}> missing deep_groups notice");
                    let c_doc = open_svg_document(&c_svg);
                    assert!(max_container_depth(&c_doc) <= 64, "10k <{tag}> depth > 64");
                    let c_rects: usize = walk_doc_with_ctm(&c_doc).iter().filter(|(e, _)| matches!(e, Element::Rect(_))).count();
                    assert_eq!(c_rects, 1, "10k <{tag}> rect count");
                    let mut rec = crate::painter::recording::RecordingPainter::new();
                    crate::document::paint::emit_document(&mut rec, &c_doc, 0.25);
                    assert!(!rec.commands().is_empty(), "10k <{tag}> draw emitted no commands");
                    let pdf = crate::geometry::pdf::document_to_pdf(&c_doc);
                    assert!(pdf.starts_with(b"%PDF-"), "10k <{tag}> PDF export failed");
                    let saved = document_to_svg(&c_doc);
                    assert!(!svg_unread_parts(&saved).contains(&"deep_groups"), "10k <{tag}> saved still deep");
                    let reopened = open_svg_document(&saved);
                    assert!(max_container_depth(&reopened) <= 64);
                    let r_rects: usize = walk_doc_with_ctm(&reopened).iter().filter(|(e, _)| matches!(e, Element::Rect(_))).count();
                    assert_eq!(r_rects, 1, "10k <{tag}> reopened rect count");
                }
            })
            .expect("spawn 1 MiB test thread");
        handle.join().expect("10,000 nested groups thread panicked");
    }

    /// Row 574: `<use>` chains (both expanded and self-painted live copies)
    /// that compose shallow definitions past depth 64, plus 10,000 nested
    /// non-container XML tags (`<defs>`, `<unknown>`, `<tspan>`, `<symbol>`),
    /// must open, draw, click (`hit_test` + `hit_test_deep`), export PDF,
    /// save, and reopen on a 2 MiB stack without overflowing.
    #[test]
    fn svg_row574_use_chains_and_deep_non_containers_open_paint_click_save() {
        use crate::interpreter::doc_primitives::{hit_test, hit_test_deep, register_document};
        use crate::interpreter::expr_types::Value;

        let handle = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(|| {
                let h = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100pt" height="100pt" viewBox="0 0 100 100">"#;

                // 1. Expanded <use> chain (50 links x 45 groups = 2,250 groups after settle).
                let mut defs_exp = format!(
                    r#"<g id="v0" opacity="0.999">{}<rect x="10" y="10" width="20" height="20"/><rect x="80" y="80" width="1" height="1"/>{}</g>"#,
                    r#"<g opacity="0.999">"#.repeat(45),
                    "</g>".repeat(45),
                );
                for i in 1..50 {
                    defs_exp.push_str(&format!(
                        r##"<g id="v{i}" opacity="0.999">{}<use href="#v{prev}"/><rect x="80" y="80" width="1" height="1"/>{}</g>"##,
                        r#"<g opacity="0.999">"#.repeat(45),
                        "</g>".repeat(45),
                        prev = i - 1,
                    ));
                }
                let use_exp_svg = format!(r##"{h}<defs>{defs_exp}</defs><use href="#v49"/></svg>"##);

                // 2. Self-painted live <use> chain (30 hops x 58 groups = 1,740 effective depth).
                let mut defs_live = format!(
                    r#"<g id="s0" opacity="0.999">{}<rect x="10" y="10" width="20" height="20" fill="rgb(255,0,0)" stroke="none"/><rect x="80" y="80" width="1" height="1" fill="rgb(0,0,255)" stroke="none"/>{}</g>"#,
                    r#"<g opacity="0.999">"#.repeat(58),
                    "</g>".repeat(58),
                );
                for i in 1..31 {
                    defs_live.push_str(&format!(
                        r##"<g id="s{i}" opacity="0.999">{}<use href="#s{prev}"/><rect x="80" y="80" width="1" height="1" fill="rgb(0,0,255)" stroke="none"/>{}</g>"##,
                        r#"<g opacity="0.999">"#.repeat(58),
                        "</g>".repeat(58),
                        prev = i - 1,
                    ));
                }
                let live_use_svg = format!(r##"{h}<defs>{defs_live}</defs><use href="#s30"/></svg>"##);

                for (label, svg) in [("use_expand_opacity", &use_exp_svg), ("live_use_1800", &live_use_svg)] {
                    let doc = open_svg_document(svg);
                    assert!(max_container_depth(&doc) <= 64, "{label}: depth > 64");
                    let mut rec = crate::painter::recording::RecordingPainter::new();
                    crate::document::paint::emit_document(&mut rec, &doc, 0.25);
                    assert!(!rec.commands().is_empty(), "{label}: paint emitted no commands");
                    let pdf = crate::geometry::pdf::document_to_pdf(&doc);
                    assert!(pdf.starts_with(b"%PDF-"), "{label}: PDF failed");
                    let (h1, h2) = {
                        let _g = register_document(doc.clone());
                        (hit_test(15.0, 15.0), hit_test_deep(15.0, 15.0))
                    };
                    assert!(matches!(h1, Value::Path(_)), "{label}: hit_test missed: {h1:?}");
                    assert!(matches!(h2, Value::Path(_)), "{label}: hit_test_deep missed: {h2:?}");
                    let saved = document_to_svg(&doc);
                    let reopened = open_svg_document(&saved);
                    assert!(max_container_depth(&reopened) <= 64, "{label}: reopened depth > 64");
                }

                // 3. 10,000 nested non-container tags (<defs>, <foo>, <symbol>, <tspan>).
                let n = 10_000usize;
                for tag in ["defs", "foo", "symbol"] {
                    let svg = format!(
                        "{h}{}<rect width=\"10\" height=\"10\"/>{}</svg>",
                        format!("<{tag}>").repeat(n),
                        format!("</{tag}>").repeat(n),
                    );
                    let doc = open_svg_document(&svg);
                    assert!(max_container_depth(&doc) <= 64);
                    let pdf = crate::geometry::pdf::document_to_pdf(&doc);
                    assert!(pdf.starts_with(b"%PDF-"), "10k <{tag}> PDF failed");
                    let saved = document_to_svg(&doc);
                    assert!(!saved.is_empty());
                }
                let tspan_svg = format!(
                    "{h}<text>{}hi{}</text></svg>",
                    "<tspan>".repeat(n),
                    "</tspan>".repeat(n),
                );
                let tdoc = open_svg_document(&tspan_svg);
                let tpdf = crate::geometry::pdf::document_to_pdf(&tdoc);
                assert!(tpdf.starts_with(b"%PDF-"), "10k <tspan> PDF failed");
                let tsaved = document_to_svg(&tdoc);
                assert!(tsaved.contains("hi"), "10k <tspan> lost text content");
            })
            .expect("spawn 2 MiB test thread");
        handle.join().expect("row 574 thread panicked");
    }
}

#[cfg(test)]
mod clip_path_and_mask_save_tests {
    use super::*;
    use crate::geometry::element::*;
    use std::rc::Rc;

    fn elem_kind(e: &Element) -> &'static str {
        match e {
            Element::Rect(_) => "rect",
            Element::Ellipse(_) => "ellipse",
            Element::Path(_) => "path",
            Element::Text(_) => "text",
            Element::Group(_) => "group",
            Element::Layer(_) => "layer",
            Element::Live(crate::geometry::live::LiveVariant::Reference(_)) => "reference",
            _ => "other",
        }
    }

    fn find_with_parent<'a>(nodes: &'a [Element], id: &str) -> Option<(&'a Element, Option<&'a Element>)> {
        for n in nodes {
            if n.common().id.as_deref() == Some(id) {
                return Some((n, None));
            }
            if let Some(ch) = n.children() {
                if let Some(found) = find_rc_with_parent(ch, id, n) {
                    return Some(found);
                }
            }
        }
        None
    }

    fn find_rc_with_parent<'a>(nodes: &'a [Rc<Element>], id: &str, parent: &'a Element) -> Option<(&'a Element, Option<&'a Element>)> {
        for n in nodes {
            if n.common().id.as_deref() == Some(id) {
                return Some((n.as_ref(), Some(parent)));
            }
            if let Some(ch) = n.children() {
                if let Some(found) = find_rc_with_parent(ch, id, n.as_ref()) {
                    return Some(found);
                }
            }
        }
        None
    }

    fn assert_white_opaque_fill_only(e: &Element, label: &str) {
        assert!(e.common().id.is_none(), "{label}: clip subtree element must have id=None, got {:?}", e.common().id);
        if let Element::Group(g) = e {
            for c in &g.children {
                assert_white_opaque_fill_only(c, label);
            }
            return;
        }
        let fill = e.fill().unwrap_or_else(|| panic!("{label}: clip leaf missing fill"));
        let (r, g, b, _) = fill.color.to_rgba();
        assert_eq!(
            ((r * 255.0).round() as i32, (g * 255.0).round() as i32, (b * 255.0).round() as i32),
            (255, 255, 255),
            "{label}: clip leaf fill not white"
        );
        assert!((fill.opacity - 1.0).abs() < 1e-6, "{label}: clip leaf fill opacity != 1");
        assert!(e.stroke().is_none(), "{label}: clip leaf must have stroke=None");
        assert!((e.common().opacity - 1.0).abs() < 1e-6, "{label}: clip leaf opacity != 1");
    }

    #[test]
    fn svg_clip_paths_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_clips/clip_paths.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid clip_paths.json");
        let cases = data["clip_cases"].as_array().expect("clip_cases array");
        assert!(cases.len() >= 12);

        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            let target_id = c["target_id"].as_str().unwrap();
            let doc = svg_to_document(svg);
            let (elem, parent) = find_with_parent(&doc.layers, target_id)
                .unwrap_or_else(|| panic!("{name}: target id={target_id} not found"));
            // No kind: nothing clips it.
            if c["expect_subtree_kind"].is_null() {
                assert!(elem.common().mask.is_none(), "{name}: clipped");
                continue;
            }
            let mask = elem.common().mask.as_ref()
                .unwrap_or_else(|| panic!("{name}: element mask missing"));
            assert!(mask.clip && !mask.invert && !mask.disabled && mask.linked,
                    "{name}: unexpected mask flags {mask:?}");
            let sub = mask.subtree.as_ref();
            assert_eq!(elem_kind(sub), c["expect_subtree_kind"].as_str().unwrap(), "{name}: subtree kind");
            assert_white_opaque_fill_only(sub, name);

            if let Some(want_tf) = c.get("expect_subtree_transform").and_then(|v| v.as_array()) {
                let tf = sub.common().transform.unwrap_or_else(|| panic!("{name}: subtree transform missing"));
                let got_tf = [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f];
                for (i, (g_v, w_v)) in got_tf.iter().zip(want_tf.iter()).enumerate() {
                    let w = w_v.as_f64().unwrap();
                    assert!((g_v - w).abs() < 1e-3, "{name}: tf[{i}]={g_v}, expected {w}");
                }
            }
            if let Some(fr) = c.get("expect_fill_rule").and_then(|v| v.as_str()) {
                let target_leaf = match sub {
                    Element::Group(g) if g.children.len() == 1 => g.children[0].as_ref(),
                    other => other,
                };
                let Element::Path(p) = target_leaf else { panic!("{name}: expected Path for fill_rule") };
                let want = if fr == "evenodd" { FillRule::EvenOdd } else { FillRule::NonZero };
                assert_eq!(p.fill_rule, want, "{name}: fill_rule");
            }
            if let Element::Group(g) = sub {
                let want_n = c["expect_child_count"].as_u64().unwrap() as usize;
                assert_eq!(g.children.len(), want_n, "{name}: group child count");
            }
            if c.get("expect_nested_mask").and_then(|v| v.as_bool()).unwrap_or(false) {
                assert!(sub.common().mask.is_some(), "{name}: nested clipPath mask missing on subtree");
            }
            if c.get("expect_wrapped_in_group_without_id").and_then(|v| v.as_bool()).unwrap_or(false) {
                let p = parent.unwrap_or_else(|| panic!("{name}: expected outer Group wrapper"));
                assert!(matches!(p, Element::Group(_)), "{name}: expected outer Group, got {}", elem_kind(p));
                assert!(p.common().id.is_none(), "{name}: outer Group must have id=None");
                let pm = p.common().mask.as_ref().unwrap_or_else(|| panic!("{name}: outer Group missing mask"));
                assert_eq!(elem_kind(&pm.subtree), c["expect_outer_mask_kind"].as_str().unwrap(), "{name}: outer mask kind");
            }
        }
    }

    #[test]
    fn svg_saved_masks_roundtrip() {
        let enabled_mask = Mask {
            subtree: Box::new(Element::Rect(RectElem {
                x: 15.0, y: 15.0, width: 45.0, height: 45.0, rx: 0.0, ry: 0.0,
                fill: Some(Fill { color: Color::WHITE, opacity: 1.0 }),
                stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps::default(),
            })),
            clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
        };
        let disabled_mask = Mask {
            subtree: Box::new(Element::Ellipse(EllipseElem {
                cx: 45.0, cy: 45.0, rx: 20.0, ry: 20.0,
                fill: Some(Fill { color: Color::rgb(0.5, 0.5, 0.5), opacity: 1.0 }),
                stroke: None, fill_gradient: None, stroke_gradient: None,
                common: CommonProps::default(),
            })),
            clip: false, invert: true, disabled: true, linked: false,
            unlink_transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 7.5, f: 15.0 }),
        };
        let doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![
                    Rc::new(Element::Rect(RectElem {
                        x: 0.0, y: 0.0, width: 90.0, height: 90.0, rx: 0.0, ry: 0.0,
                        fill: Some(Fill { color: Color::rgb(1.0, 0.0, 0.0), opacity: 1.0 }),
                        stroke: None, fill_gradient: None, stroke_gradient: None,
                        common: CommonProps { id: Some("r1".into()), mask: Some(Box::new(enabled_mask)), ..CommonProps::default() },
                    })),
                    Rc::new(Element::Rect(RectElem {
                        x: 0.0, y: 0.0, width: 90.0, height: 90.0, rx: 0.0, ry: 0.0,
                        fill: Some(Fill { color: Color::rgb(0.0, 0.0, 1.0), opacity: 1.0 }),
                        stroke: None, fill_gradient: None, stroke_gradient: None,
                        common: CommonProps { id: Some("r2".into()), mask: Some(Box::new(disabled_mask)), ..CommonProps::default() },
                    })),
                ],
                common: CommonProps::default(),
                isolated_blending: false, knockout_group: false, color: None,
            })],
            ..Document::default()
        };
        let svg = document_to_svg(&doc);
        assert!(svg.contains("<mask id=\"jas-m1\""), "missing <mask> def in SVG:\n{svg}");
        assert!(svg.contains("mask=\"url(#jas-m1)\""), "missing standard mask= on enabled element:\n{svg}");
        assert!(svg.contains("jas:mask=\"url(#jas-m2)\""), "missing jas:mask= on disabled element:\n{svg}");
        assert!(!svg.replace("jas:mask=\"url(#jas-m2)\"", "").contains("mask=\"url(#jas-m2)\""),
                "disabled mask must not emit standard mask=:\n{svg}");
        let reopened = svg_to_document(&svg);
        let (r1, _) = find_with_parent(&reopened.layers, "r1").expect("r1");
        let (r2, _) = find_with_parent(&reopened.layers, "r2").expect("r2");
        let m1 = r1.common().mask.as_ref().expect("r1 mask");
        assert!(m1.clip && !m1.invert && !m1.disabled && m1.linked);
        assert!(matches!(m1.subtree.as_ref(), Element::Rect(_)));
        let m2 = r2.common().mask.as_ref().expect("r2 mask");
        assert!(!m2.clip && m2.invert && m2.disabled && !m2.linked);
        let tf = m2.unlink_transform.expect("r2 unlink_transform");
        assert!((tf.e - 7.5).abs() < 1e-3 && (tf.f - 15.0).abs() < 1e-3);
        assert!(matches!(m2.subtree.as_ref(), Element::Ellipse(_)));

        // Old jas files without masks open unchanged and re-save with no <mask>.
        let legacy = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" viewBox=\"0 0 100 100\" width=\"100\" height=\"100\">\n  <g inkscape:groupmode=\"layer\" inkscape:label=\"Layer 1\">\n    <rect x=\"10\" y=\"10\" width=\"40\" height=\"40\" fill=\"rgb(255,0,0)\" stroke=\"none\" id=\"old_r\"/>\n  </g>\n</svg>";
        let legacy_doc = svg_to_document(legacy);
        let (old_r, _) = find_with_parent(&legacy_doc.layers, "old_r").expect("old_r");
        assert!(old_r.common().mask.is_none());
        let legacy_out = document_to_svg(&legacy_doc);
        assert!(!legacy_out.contains("<mask") && !legacy_out.contains("mask="));
    }

    #[test]
    fn nested_svg_and_boxed_symbol_viewport_clip() {
        // overflow="visible" disables viewport clipping.
        let vis = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><svg id="t" x="40" y="40" width="80" height="80" overflow="visible"><rect x="-20" y="-20" width="160" height="160" fill="#e00"/></svg></svg>"##);
        let (t, _) = find_with_parent(&vis.layers, "t").expect("t");
        assert!(t.common().mask.is_none(), "overflow=visible must not clip");

        // viewBox meet clips to the viewport (20..180, 40..120), NOT the viewBox (60..140).
        // Under matrix(2,0,0,2,60,40), local clip rect is (-20, 0, 80, 40) px = (-15, 0, 60, 30) pt.
        let meet = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><svg id="t" x="20" y="40" width="160" height="80" viewBox="0 0 40 40"><rect x="-30" y="0" width="100" height="40" fill="#e00"/></svg></svg>"##);
        let (t, _) = find_with_parent(&meet.layers, "t").expect("t");
        let m = t.common().mask.as_ref().expect("meet mask");
        if let Element::Rect(r) = m.subtree.as_ref() {
            assert!((r.x - (-15.0)).abs() < 1e-3 && r.y.abs() < 1e-3
                && (r.width - 60.0).abs() < 1e-3 && (r.height - 30.0).abs() < 1e-3,
                "unexpected meet clip rect: {:?}", (r.x, r.y, r.width, r.height));
        } else {
            panic!("expected Rect clip subtree");
        }

        // Boxed <symbol viewBox="..."> clips to its viewport by default.
        let sym = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><defs><symbol id="s" viewBox="0 0 40 40"><rect x="-10" y="-10" width="80" height="80" fill="#e00"/></symbol></defs><use id="t" href="#s" x="40" y="40" width="80" height="80"/></svg>"##);
        let (t, _) = find_with_parent(&sym.layers, "t").expect("t");
        let m = t.common().mask.as_ref().expect("boxed symbol mask");
        assert!(m.clip && !m.invert);
        assert!(matches!(m.subtree.as_ref(), Element::Rect(r) if (r.width - 30.0).abs() < 1e-3 && (r.height - 30.0).abs() < 1e-3));

        // Boxed <symbol overflow="visible"> does not clip.
        let sym_vis = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><defs><symbol id="s" viewBox="0 0 40 40" overflow="visible"><rect x="-10" y="-10" width="80" height="80" fill="#e00"/></symbol></defs><use id="t" href="#s" x="40" y="40" width="80" height="80"/></svg>"##);
        let (t, _) = find_with_parent(&sym_vis.layers, "t").expect("t");
        assert!(t.common().mask.is_none(), "symbol overflow=visible must not clip");

        // Unboxed <symbol> with explicit <use width/height> clips to that box.
        let sym_wh = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><defs><symbol id="s"><rect x="-20" y="-20" width="160" height="160" fill="#e00"/></symbol></defs><use id="t" href="#s" x="40" y="40" width="80" height="80"/></svg>"##);
        let (t, _) = find_with_parent(&sym_wh.layers, "t").expect("t");
        let m = t.common().mask.as_ref().expect("sized symbol mask");
        assert!(matches!(m.subtree.as_ref(), Element::Rect(r) if (r.width - 60.0).abs() < 1e-3 && (r.height - 60.0).abs() < 1e-3));

        // Zero-width nested <svg> produces an empty clip mask.
        let zero = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200"><svg id="t" x="40" y="40" width="0" height="80"><rect width="80" height="80" fill="#e00"/></svg></svg>"##);
        let (t, _) = find_with_parent(&zero.layers, "t").expect("t");
        let m = t.common().mask.as_ref().expect("zero-width mask");
        assert!(matches!(m.subtree.as_ref(), Element::Group(g) if g.children.is_empty()));
    }

    #[test]
    fn row627_unsized_symbol_clips_only_when_crossing_viewport() {
        // Unsized no-viewBox <symbol> whose shape crosses left/top of origin (0,0) clips to [0,0,100,100].
        let neg = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><rect x="-10" y="-10" width="60" height="60" fill="#000"/></symbol></defs><use id="t" href="#s" x="30" y="30"/></svg>"##);
        let (t, _) = find_with_parent(&neg.layers, "t").expect("t");
        let m = t.common().mask.as_ref().expect("unsized symbol crossing origin must clip");
        assert!(m.clip && !m.invert);
        assert!(
            matches!(m.subtree.as_ref(), Element::Rect(r) if r.x.abs() < 1e-3 && r.y.abs() < 1e-3 && (r.width - 75.0).abs() < 1e-3 && (r.height - 75.0).abs() < 1e-3),
            "expected [0,0,75,75] pt clip rect, got {:?}", m.subtree
        );

        // Unsized no-viewBox <symbol> whose shape crosses right edge (> 100% page width) also clips.
        let far = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><rect x="50" y="10" width="80" height="20" fill="#000"/></symbol></defs><use id="t" href="#s" transform="scale(0.5)"/></svg>"##);
        let (t, _) = find_with_parent(&far.layers, "t").expect("t");
        let m = t.common().mask.as_ref().expect("unsized symbol crossing far edge must clip");
        assert!(matches!(m.subtree.as_ref(), Element::Rect(r) if (r.width - 75.0).abs() < 1e-3 && (r.height - 75.0).abs() < 1e-3));

        // overflow="visible" and overflow="auto" disable clipping on unsized symbols.
        for ov in ["visible", "auto"] {
            let doc = svg_to_document(&format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s" overflow="{ov}"><rect x="-10" y="-10" width="60" height="60" fill="#000"/></symbol></defs><use id="t" href="#s" x="30" y="30"/></svg>"##
            ));
            let (t, _) = find_with_parent(&doc.layers, "t").expect("t");
            assert!(t.common().mask.is_none(), "overflow={ov} must not clip");
        }

        // Unsized no-viewBox <symbol> whose single shape fits inside [0,0,100,100] gains no group and no mask.
        let fit = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><path d="M 10 10 L 30 10 L 30 30 Z" fill="#000"/></symbol></defs><use id="t" href="#s" x="20" y="20"/></svg>"##);
        let (t, _) = find_with_parent(&fit.layers, "t").expect("t");
        assert!(t.common().mask.is_none(), "in-bounds unsized symbol must not gain a mask");
        assert!(matches!(t, Element::Path(_)), "in-bounds single-child unsized symbol must fold to bare Path, got {:?}", t);

        // Thick round-join stroke 1.5 widths inside the edge must NOT trigger clipping
        // (miter limit applies only to miter joins).
        let round_join = svg_to_document(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><defs><symbol id="s"><rect x="15" y="15" width="70" height="70" fill="none" stroke="#000" stroke-width="10" stroke-linejoin="round" stroke-miterlimit="10"/></symbol></defs><use id="t" href="#s"/></svg>"##);
        let (t, _) = find_with_parent(&round_join.layers, "t").expect("t");
        assert!(t.common().mask.is_none(), "round-join stroke well inside edge must not clip");
    }

    /// Row 796: a `<use>` stays live only where its source looks there as in its own place.
    #[test]
    fn svg_live_uses_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_symbols/live_uses.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid live_uses.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 113);
        each_twin(cases);
        // Two sides that both lost their copy are alike: the name says where one lives.
        for c in cases {
            let read = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let read: serde_json::Value = serde_json::from_str(&read).expect("a document");
            let name = c["name"].as_str().unwrap();
            let named = name.contains("stays_live") || name.contains("stay_live") || name.ends_with("where_it_lands");
            assert_eq!(read["layers"].to_string().contains(r#""type":"live""#), named, "{name}");
        }
    }

    #[test]
    fn svg_unsized_symbols_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_symbols/unsized_symbols.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid unsized_symbols.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 19);
        each_twin(cases);
    }

    /// Every pair of a corpus of twins, and all that differ, not the first.
    fn each_twin(cases: &[serde_json::Value]) {
        let read = |c: &serde_json::Value, k: &str| crate::geometry::test_json::document_to_test_json(&svg_to_document(c[k].as_str().unwrap()));
        let wrong: Vec<String> = cases.iter().filter_map(|c| {
            let (got, want) = (read(c, "svg"), read(c, "twin"));
            (got != want).then(|| format!("{}\n  got  {got}\n  want {want}", c["name"]))
        }).collect();
        assert!(wrong.is_empty(), "{} of {} differ from their twins:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
    }

    /// Rows 638 and 642: two spellings of one drawing.
    #[test]
    fn svg_spellings_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_css/spellings.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid spellings.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 536);
        each_twin(cases);
    }

    /// Row 763: translucent fill/stroke on a text or textPath range folds color alpha into opacity.
    #[test]
    fn text_range_translucent_color_folds_alpha_into_opacity() {
        use crate::geometry::tspan::{TspanFill, TspanStroke};
        let src = r#"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="100"><text x="10" y="25" font-size="20" fill="rgba(0,0,200,.5)" stroke="rgba(0,0,200,.5)">A<tspan stroke-width="6" fill="rgba(9,9,9,.5)">B</tspan></text><text font-size="20" fill="rgba(0,0,200,.5)" stroke="rgba(0,0,200,.5)"><textPath path="M10 75 L150 75">C<tspan stroke-width="4" fill="rgba(9,9,9,.5)" stroke="rgba(200,0,0,.5)">D</tspan></textPath></text></svg>"#;
        let doc = svg_to_document(src);
        let children = doc.layers[0].children().unwrap();
        let Element::Text(t) = &*children[0] else { panic!("expected Text") };
        let tf = t.fill.as_ref().unwrap();
        assert!((tf.color.alpha() - 1.0).abs() < 1e-9 && (tf.opacity - 0.5).abs() < 1e-9);
        let ts_parent = t.stroke.as_ref().unwrap();
        assert!((ts_parent.color.alpha() - 1.0).abs() < 1e-9 && (ts_parent.opacity - 0.5).abs() < 1e-9);
        let Some(TspanFill::Paint(rf)) = &t.tspans[1].fill else { panic!("expected range fill") };
        assert!((rf.color.alpha() - 1.0).abs() < 1e-9 && (rf.opacity - 0.5).abs() < 1e-9);
        let Some(TspanStroke::Paint(rs)) = &t.tspans[1].stroke else { panic!("expected range stroke") };
        assert!((rs.color.alpha() - 1.0).abs() < 1e-9 && (rs.opacity - 0.5).abs() < 1e-9);

        let Element::TextPath(tp) = &*children[1] else { panic!("expected TextPath") };
        let Some(TspanFill::Paint(tpf)) = &tp.tspans[1].fill else { panic!("expected textPath range fill") };
        assert!((tpf.color.alpha() - 1.0).abs() < 1e-9 && (tpf.opacity - 0.5).abs() < 1e-9);
        let Some(TspanStroke::Paint(tps)) = &tp.tspans[1].stroke else { panic!("expected textPath range stroke") };
        assert!((tps.color.alpha() - 1.0).abs() < 1e-9 && (tps.opacity - 0.5).abs() < 1e-9);

        let saved1 = document_to_svg(&doc);
        let saved2 = document_to_svg(&svg_to_document(&saved1));
        assert_eq!(saved1, saved2);
    }

    /// Row 798: `path="" href="#p"` stays empty (SVG 2), and `href="" xlink:href="#pat"` does not report pattern unread.
    #[test]
    fn textpath_empty_path_stays_empty_and_empty_href_unread() {
        let empty_path_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><defs><path id="p" d="M10 60 H110"/></defs><text font-size="14"><textPath path="" href="#p">HI</textPath></text></svg>"##;
        let doc = svg_to_document(empty_path_svg);
        let Element::TextPath(tp) = &*doc.layers[0].children().unwrap()[0] else { panic!("expected TextPath") };
        assert!(tp.d.is_empty(), "path=\"\" must not fall back to href");

        let unread_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="200" height="100"><defs><pattern id="pat" width="10" height="10"><rect width="10" height="10"/></pattern><rect id="r" width="20" height="20" fill="url(#pat)"/></defs><use href="" xlink:href="#r"/></svg>"##;
        assert!(svg_unread_parts(unread_svg).is_empty());
    }

    /// Row 818: negative startOffset round-trips and spoofed `_jas_tp_offset_px` is ignored.
    #[test]
    fn textpath_negative_startoffset_and_spoof_guard() {
        let neg_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text x="-10" font-size="14"><textPath path="M15 40 L115 40">HIL</textPath></text></svg>"#;
        let doc = svg_to_document(neg_svg);
        let Element::TextPath(tp) = &*doc.layers[0].children().unwrap()[0] else { panic!("expected TextPath") };
        assert!((tp.start_offset - (-0.1)).abs() < 1e-9, "{}", tp.start_offset);
        let saved = document_to_svg(&doc);
        assert!(saved.contains(r#"startOffset="-10%""#), "{saved}");
        let doc2 = svg_to_document(&saved);
        let Element::TextPath(tp2) = &*doc2.layers[0].children().unwrap()[0] else { panic!("expected TextPath") };
        assert!((tp2.start_offset - (-0.1)).abs() < 1e-9, "{}", tp2.start_offset);

        let spoof_svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14"><textPath path="M15 40 L115 40" _jas_tp_offset_px="50">HIL</textPath></text></svg>"#;
        let spoof_doc = svg_to_document(spoof_svg);
        let Element::TextPath(stp) = &*spoof_doc.layers[0].children().unwrap()[0] else { panic!("expected TextPath") };
        assert!(stp.start_offset.abs() < 1e-9, "{}", stp.start_offset);
    }

    /// Row 769: `startOffset` length scaling by `<path pathLength>` boundary cases.
    #[test]
    fn textpath_pathlength_boundary_cases() {
        fn first_tp(el: &Element) -> Option<f64> {
            match el {
                Element::TextPath(tp) => Some(tp.start_offset),
                Element::Group(g) => g.children.iter().find_map(|c| first_tp(c)),
                Element::Layer(l) => l.children.iter().find_map(|c| first_tp(c)),
                _ => None,
            }
        }

        let vb_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200" viewBox="0 0 200 100"><defs><path id="p" d="M15 30L105 30" pathLength="100"/></defs><text font-size="14"><textPath href="#p" startOffset="50">Hi</textPath></text></svg>"##;
        let vb_doc = svg_to_document(vb_svg);
        let vb_off = vb_doc.layers.iter().find_map(first_tp).expect("viewBox TextPath");
        assert!((vb_off - 0.5).abs() < 1e-9, "{vb_off}");

        let use_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><defs><path id="p" d="M15 30L105 30" pathLength="100"/><g id="g"><text font-size="14"><textPath href="#p" startOffset="25">Hi</textPath></text></g></defs><use href="#g"/></svg>"##;
        let use_doc = svg_to_document(use_svg);
        let use_off = use_doc.layers.iter().find_map(first_tp).expect("TextPath inside <use>");
        assert!((use_off - 0.25).abs() < 1e-9, "{use_off}");

        let drop_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><defs><path id="z" d="M15 30L105 30" pathLength="0"/><path id="tiny" d="M15 60L105 60" pathLength="1e-320"/></defs><text font-size="14" text-anchor="end"><textPath href="#z" startOffset="50">A</textPath></text><text font-size="14"><textPath href="#tiny" startOffset="50">B</textPath></text></svg>"##;
        assert!(svg_to_document(drop_svg).layers.iter().find_map(first_tp).is_none());

        let spoof_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14"><textPath path="M15 30L105 30" _jas_path_len="100" startOffset="45">Hi</textPath></text></svg>"##;
        let spoof_off = svg_to_document(spoof_svg).layers.iter().find_map(first_tp).expect("spoof TextPath");
        assert!((spoof_off - 0.5).abs() < 1e-9, "{spoof_off}");
    }

    /// Row 770: `text-anchor` on `<textPath>` (middle/end, by length and percent).
    #[test]
    fn textpath_text_anchor_codec_and_roundtrip() {
        use crate::geometry::test_json::{document_to_test_json, test_json_to_document};
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_css/spellings.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid spellings.json");
        let pair = data["cases"].as_array().unwrap().iter()
            .find(|c| c["name"].as_str() == Some("textpath_text_anchor_middle_and_end_percent_and_length"))
            .expect("row 770 pair");
        let got = document_to_test_json(&svg_to_document(pair["svg"].as_str().unwrap()));
        let want = document_to_test_json(&svg_to_document(pair["twin"].as_str().unwrap()));
        assert_eq!(got, want);
        assert_eq!(got.matches(r#""text_anchor":"middle""#).count(), 2, "{got}");
        assert_eq!(got.matches(r#""text_anchor":"end""#).count(), 3, "{got}");
        assert_eq!(document_to_test_json(&test_json_to_document(&got)), got);

        for anchor in ["middle", "end"] {
            let src = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14" text-anchor="{anchor}"><textPath path="M10 50L190 50" startOffset="50%">HILHIL</textPath></text></svg>"#
            );
            let out = document_to_svg(&svg_to_document(&src));
            assert!(out.contains(&format!(r#"text-anchor="{anchor}""#)), "{out}");
            assert_eq!(document_to_svg(&svg_to_document(&out)), out);
        }
        let plain = svg_to_document(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><text font-size="14" text-anchor="start"><textPath path="M10 50L190 50" startOffset="50%">HILHIL</textPath></text></svg>"#
        );
        assert!(!document_to_svg(&plain).contains("text-anchor"));
        assert!(!document_to_test_json(&plain).contains("text_anchor"));
    }

    /// Row 768: shared URL fragment decoding edge cases + unread-parts traversal.
    #[test]
    fn link_fragment_id_edge_cases() {
        assert_eq!(link_fragment_id(""), None);
        assert_eq!(link_fragment_id("#"), None);
        assert_eq!(link_fragment_id("g"), None);
        assert_eq!(link_fragment_id("#g").as_deref(), Some("g"));
        assert_eq!(link_fragment_id("  #g  ").as_deref(), Some("g"));
        assert_eq!(link_fragment_id("##h").as_deref(), Some("#h"));
        assert_eq!(link_fragment_id("#a%20b").as_deref(), Some("a b"));
        assert_eq!(link_fragment_id("#a%2520b").as_deref(), Some("a%20b"));
        assert_eq!(link_fragment_id("#%67").as_deref(), Some("g"));
        assert_eq!(link_fragment_id("#%C3%A9").as_deref(), Some("é"));
        assert_eq!(link_fragment_id("#%c3%a9").as_deref(), Some("é"));
        assert_eq!(link_fragment_id("#é%20a").as_deref(), Some("é a"));
        assert_eq!(link_fragment_id("#a%b").as_deref(), Some("a%b"));
        assert_eq!(link_fragment_id("#a%").as_deref(), Some("a%"));
        assert_eq!(link_fragment_id("#a%2").as_deref(), Some("a%2"));
        assert_eq!(link_fragment_id("#a%2z").as_deref(), Some("a%2z"));
        assert_eq!(link_fragment_id("#a+b").as_deref(), Some("a+b"));
        assert_eq!(link_fragment_id("#g\nh").as_deref(), Some("gh"));
        assert_eq!(link_fragment_id("#g\th").as_deref(), Some("gh"));
        assert_eq!(link_fragment_id("#g\rh").as_deref(), Some("gh"));
        assert_eq!(link_fragment_id("#a%\t20b").as_deref(), Some("a b"));
        assert_eq!(link_fragment_id("#g%09h").as_deref(), Some("g\th"));
        assert_eq!(link_fragment_id("# g").as_deref(), Some(" g"));
        assert_eq!(link_fragment_id("#g ").as_deref(), Some("g"));
        assert_eq!(link_fragment_id("#g%20").as_deref(), Some("g "));
        assert_eq!(link_fragment_id("#%FF").as_deref(), Some("\u{00ff}"));
        assert_eq!(link_fragment_id("#%C3%20").as_deref(), Some("\u{00c3} "));
        assert_eq!(link_fragment_id("#%EF%BB%BFa").as_deref(), Some("\u{feff}a"));
        // An id that ends in a tab is read back from its own attribute with a space there.
        assert_eq!((link_to("a\t"), link_to("a\tb")), ("#a%20".to_string(), "#a\tb".to_string()));
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><pattern id="p 1" width="4" height="4"/><g id="u 1"><rect width="10" height="10" fill="url(#p%201)"/></g></defs><use href="#u%201"/></svg>"##;
        assert!(svg_unread_parts(svg).contains(&"pattern"));
    }

    /// Row 707: a name CSS cannot take bare is saved in quotes, and read without them,
    /// in a text, a range of a text and a type on a path.
    #[test]
    fn family_names_corpus() {
        use crate::geometry::test_json::{document_to_test_json, test_json_to_document};
        use serde_json::Value;
        let data: Value = serde_json::from_str(include_str!(concat!("../../../test_fixtures/", "svg_css/family_names.json"))).unwrap();
        let (saved, read) = (data["saved"].as_array().unwrap(), data["read"].as_array().unwrap());
        assert!(saved.len() >= 23 && read.len() >= 10);
        let in_family = |attribute: &str| {
            let f = escape_xml(attribute);
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><text x="1" y="20" font-size="12" font-family="{f}">Hi</text><text x="1" y="40" font-size="12" font-family="Courier">a<tspan font-family="{f}">b</tspan></text><text font-size="12" font-family="{f}"><textPath path="M0,60 L90,60">Hi</textPath></text></svg>"#)
        };
        let plain = document_to_test_json(&svg_to_document(&in_family("Zzz")));
        assert_eq!(plain.matches("\"Zzz\"").count(), 3);
        let wearing = |family: &Value| plain.replace("\"Zzz\"", &family.to_string());
        let same = |svg: &str, family: &Value| {
            let parse = |s: &str| serde_json::from_str::<Value>(s).unwrap();
            parse(&document_to_test_json(&svg_to_document(svg))) == parse(&wearing(family))
        };
        let mut wrong = vec![];
        for c in read {
            if !same(&in_family(c["attribute"].as_str().unwrap()), &c["family"]) { wrong.push(format!("read {c}")); }
        }
        for c in saved {
            let svg = document_to_svg(&test_json_to_document(&wearing(&c["family"])));
            let said: Vec<String> = svg.split(" font-family=\"").skip(1).map(|s| s[..s.find('"').unwrap()]
                .replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")).filter(|v| v != "Courier").collect();
            if said != vec![c["attribute"].as_str().unwrap(); 3] { wrong.push(format!("saved {c}: {said:?}")); }
            if !same(&svg, &c["family"]) { wrong.push(format!("saved and opened {c}")); }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn svg_css_transform_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_css/css_transform.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid css_transform.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 143);
        each_twin(cases);
    }

    #[test]
    fn svg_css_stroke_box_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_css/stroke_box.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid stroke_box.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 83);
        each_twin(cases);
    }

    #[test]
    fn svg_css_cascade_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_css/css_cascade.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid css_cascade.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 305);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            assert_eq!(got, want, "{name}: parsed stylesheet differs from attribute-only twin");
        }
    }

    #[test]
    fn css_import_data_cost_bounded() {
        let t0 = std::time::Instant::now();
        // 80 sibling data: imports (> CSS_IMPORT_MAX_COUNT = 64) + nested chain (> 16).
        let mut wide = String::new();
        for i in 1..=80usize {
            wide.push_str(&format!("@import url(\"data:text/css,rect{{fill:%23{i:02x}0000}}\");"));
        }
        let svg_wide = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>{wide}</style><rect x=\"2\" y=\"2\" width=\"16\" height=\"16\"/></svg>"
        );
        let doc = svg_to_document(&svg_wide);
        assert_eq!(doc.layers[0].children().unwrap().len(), 1);
        let mut inner = String::from("rect{fill:#0000ff}");
        for _ in 0..20 {
            inner = format!("@import url(\"data:text/css,{}\");", inner.replace('%', "%25").replace('"', "%22"));
        }
        let svg_deep = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>{inner}rect{{fill:#00aa00}}</style><rect x=\"2\" y=\"2\" width=\"16\" height=\"16\"/></svg>"
        );
        let doc_deep = svg_to_document(&svg_deep);
        assert_eq!(doc_deep.layers[0].children().unwrap().len(), 1);
        assert!(t0.elapsed().as_secs_f64() < 5.0);
    }

    #[test]
    fn css_var_budget_counts_utf8_bytes() {
        let base = format!(",{},", "\u{00e9}".repeat(15));
        let decls = format!(
            "--a:{base};--b:var(--a)var(--a)var(--a)var(--a);--c:var(--b)var(--b)var(--b)var(--b);\
             --d:var(--c)var(--c)var(--c)var(--c);--e:var(--d)var(--d)var(--d)var(--d);\
             --f:var(--e)var(--e)var(--e)var(--e);--h:var(--f)var(--f);--g:var(--f)var(--f)var(--f);"
        );
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\">\
             <rect x=\"4\" y=\"4\" width=\"16\" height=\"16\" fill=\"#c00\" style=\"{decls}fill:var(--g,#0a0)\"/>\
             <rect x=\"28\" y=\"4\" width=\"16\" height=\"16\" fill=\"#c00\" style=\"{decls}fill:var(--h,#0a0)\"/>\
             </svg>"
        );
        let twin = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\">\
             <rect x=\"4\" y=\"4\" width=\"16\" height=\"16\" fill=\"#0a0\"/>\
             <rect x=\"28\" y=\"4\" width=\"16\" height=\"16\" fill=\"#000\"/>\
             </svg>";
        assert_eq!(
            crate::geometry::test_json::document_to_test_json(&svg_to_document(&svg)),
            crate::geometry::test_json::document_to_test_json(&svg_to_document(twin)),
        );
    }

    #[test]
    fn css_nesting_and_layers_cost_bounded() {
        let t0 = std::time::Instant::now();
        let deep_g = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>{}rect{{fill:#ff0000}}{}</style>{}<rect width=\"1\" height=\"1\"/>{}</svg>",
            "g{".repeat(25),
            "}".repeat(25),
            "<g>".repeat(100),
            "</g>".repeat(100),
        );
        let d1 = svg_to_document(&deep_g);
        assert!(crate::geometry::test_json::document_to_test_json(&d1).contains("\"r\":1.0"));

        let amp_desc = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style><![CDATA[g{{{}rect{{fill:#ff0000}}{}]]></style>{}<rect width=\"1\" height=\"1\"/>{}</svg>",
            "& &{".repeat(25),
            "}".repeat(26),
            "<g>".repeat(40),
            "</g>".repeat(40),
        );
        let d2 = svg_to_document(&amp_desc);
        assert!(crate::geometry::test_json::document_to_test_json(&d2).contains("\"r\":1.0"));

        let amp_list = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style><![CDATA[g{{{}rect{{fill:#ff0000}}{}]]></style>{}<rect width=\"1\" height=\"1\"/>{}</svg>",
            "&,&{".repeat(18),
            "}".repeat(19),
            "<g>".repeat(3),
            "</g>".repeat(3),
        );
        let d3 = svg_to_document(&amp_list);
        assert!(crate::geometry::test_json::document_to_test_json(&d3).contains("\"r\":1.0"));

        // The selector around a rule stands in it once for each `&`: 3^18 readings, if each is read again.
        for nest in ["&,&,&{", "&&&{"] {
            let shared = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style><![CDATA[rect{{{}fill:#ff0000{}]]></style><rect width=\"1\" height=\"1\"/></svg>",
                nest.repeat(18),
                "}".repeat(19),
            );
            assert!(crate::geometry::test_json::document_to_test_json(&svg_to_document(&shared)).contains("\"r\":1.0"), "{nest}");
        }

        let layers_css: String = (0..2000).map(|i| format!("@layer a{i}{{rect{{fill:#ff0000}}}}")).collect();
        let many_layers = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>{layers_css}</style>{}</svg>",
            "<rect width=\"1\" height=\"1\"/>".repeat(300),
        );
        let d4 = svg_to_document(&many_layers);
        assert!(crate::geometry::test_json::document_to_test_json(&d4).contains("\"r\":1.0"));

        let elapsed = t0.elapsed();
        assert!(elapsed.as_secs_f64() < 10.0, "CSS nesting/layers stress took {:.2}s (limit 10.0s)", elapsed.as_secs_f64());
    }

    #[test]
    fn css_selector_combinator_cost_and_depth_bounded() {
        let t0 = std::time::Instant::now();
        let chain_sel: String = (0..2000).map(|_| "rect").collect::<Vec<_>>().join("+");
        let rects2000: String = "<rect width=\"1\" height=\"1\"/>".repeat(2000);
        let deep_chain = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>{chain_sel}{{fill:#ff0000}}</style>{rects2000}</svg>"
        );
        let _ = svg_to_document(&deep_chain);

        let rects300: String = "<rect width=\"1\" height=\"1\"/>".repeat(300);
        let sib_stress = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>.no~rect~rect~rect~rect{{fill:#ff0000}}</style>{rects300}</svg>"
        );
        let _ = svg_to_document(&sib_stress);

        let desc_stress = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"60\" height=\"40\"><style>.no g g g g rect{{fill:#ff0000}}</style>{}<rect width=\"1\" height=\"1\"/>{}</svg>",
            "<g>".repeat(100),
            "</g>".repeat(100),
        );
        let _ = svg_to_document(&desc_stress);

        let elapsed = t0.elapsed();
        assert!(elapsed.as_secs_f64() < 60.0, "CSS combinator stress took {:.2}s (limit 60.0s)", elapsed.as_secs_f64());
    }

    #[test]
    fn svg_css_geometry_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_css/css_geometry.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid css_geometry.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 140);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            assert_eq!(got, want, "{name}: parsed CSS geometry differs from attribute-only twin");
        }
    }

    #[test]
    fn style_open_func_not_split_in_flatten_map() {
        let m = parse_inline_style_map("width:calc(10px; height:5px");
        assert_eq!(m.get("width").map(String::as_str), Some("calc(10px; height:5px"));
        assert!(!m.contains_key("height"));
        let m2 = parse_inline_style_map("width:calc(10px; height:5px); fill:#0a0");
        assert_eq!(m2.get("width").map(String::as_str), Some("calc(10px; height:5px)"));
        assert_eq!(m2.get("fill").map(String::as_str), Some("#0a0"));
    }

    #[test]
    fn svg_one_radius_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_radii/one_radius.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid one_radius.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 21);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let got = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["svg"].as_str().unwrap()));
            let want = crate::geometry::test_json::document_to_test_json(&svg_to_document(c["twin"].as_str().unwrap()));
            assert_eq!(got, want, "{name}: parsed SVG differs from twin");
        }
    }

    #[test]
    fn svg_save_idempotence_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_radii/save_idempotence.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid save_idempotence.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 9);
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let save1 = document_to_svg(&svg_to_document(c["svg"].as_str().unwrap()));
            for needle in c["must_contain"].as_array().unwrap() {
                let n = needle.as_str().unwrap();
                assert!(save1.contains(n), "{name}: missing {n:?} in:\n{save1}");
            }
            for needle in c["must_not_contain"].as_array().unwrap() {
                let n = needle.as_str().unwrap();
                assert!(!save1.contains(n), "{name}: unexpected {n:?} in:\n{save1}");
            }
            let save2 = document_to_svg(&svg_to_document(&save1));
            assert_eq!(save2, save1, "{name}: save2 != save1");
        }
    }

    #[test]
    fn namedview_writes_real_sodipodi_namespace_and_reads_both() {
        use crate::document::artboard::Artboard;
        let doc = Document {
            artboards: vec![
                Artboard { name: "Artboard 1".into(), x: 0.0, y: 0.0, width: 100.0, height: 80.0, ..Artboard::default_with_id("page1".into()) },
                Artboard { name: "Artboard 2".into(), x: 120.0, y: 0.0, width: 100.0, height: 80.0, ..Artboard::default_with_id("page2".into()) },
            ],
            ..Document::default()
        };
        let svg = document_to_svg(&doc);
        assert!(
            svg.contains("xmlns:sodipodi=\"http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd\""),
            "expected real Inkscape sodipodi-0.dtd namespace, got:\n{svg}"
        );
        assert!(!svg.contains("sodipodi-0.0.dtd"), "legacy sodipodi-0.0.dtd must not be emitted:\n{svg}");

        let reopened_new = svg_to_document(&svg);
        assert_eq!(reopened_new.artboards.len(), 2);
        assert_eq!(reopened_new.artboards[0].name, "Artboard 1");
        assert_eq!(reopened_new.artboards[1].name, "Artboard 2");
        assert!((reopened_new.artboards[1].x - 120.0).abs() < 1e-6);

        let legacy_svg = svg.replace("sodipodi-0.dtd", "sodipodi-0.0.dtd");
        let reopened_legacy = svg_to_document(&legacy_svg);
        assert_eq!(reopened_legacy.artboards.len(), 2);
        assert_eq!(reopened_legacy.artboards[0].name, "Artboard 1");
        assert_eq!(reopened_legacy.artboards[1].name, "Artboard 2");
        assert!((reopened_legacy.artboards[1].x - 120.0).abs() < 1e-6);
    }

    #[test]
    fn svg_masks_open_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_masks/masks_open.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid masks_open.json");
        let cases = data["mask_cases"].as_array().expect("mask_cases array");
        assert!(cases.len() >= 12);

        for c in cases {
            let name = c["name"].as_str().unwrap();
            let svg = c["svg"].as_str().unwrap();
            let target_id = c["target_id"].as_str().unwrap();
            let doc = svg_to_document(svg);
            let (elem, parent) = find_with_parent(&doc.layers, target_id)
                .unwrap_or_else(|| panic!("{name}: target id={target_id} not found"));
            let mask = elem.common().mask.as_ref()
                .unwrap_or_else(|| panic!("{name}: element mask missing"));
            assert!(
                mask.clip && !mask.invert && !mask.disabled && mask.linked,
                "{name}: unexpected mask flags"
            );
            let sub = mask.subtree.as_ref();
            assert_eq!(
                elem_kind(sub),
                c["expect_subtree_kind"].as_str().unwrap(),
                "{name}: subtree kind"
            );
            if let Some(want_rgb) = c.get("expect_leaf_fill_rgb").and_then(|v| v.as_array()) {
                let fill = sub.fill().unwrap_or_else(|| panic!("{name}: mask leaf missing fill"));
                let (r, g, b, _) = fill.color.to_rgba();
                let got = [(r * 255.0).round() as i64, (g * 255.0).round() as i64, (b * 255.0).round() as i64];
                let want = [want_rgb[0].as_i64().unwrap(), want_rgb[1].as_i64().unwrap(), want_rgb[2].as_i64().unwrap()];
                assert_eq!(got, want, "{name}: leaf fill rgb");
            }
            if let Some(want_a) = c.get("expect_leaf_alpha").and_then(|v| v.as_f64()) {
                let fill = sub.fill().unwrap_or_else(|| panic!("{name}: mask leaf missing fill"));
                let eff_a = fill.opacity * sub.common().opacity;
                assert!((eff_a - want_a).abs() < 1e-3, "{name}: leaf alpha={eff_a}, expected {want_a}");
            }
            if let Some(want_n) = c.get("expect_child_count").and_then(|v| v.as_u64()) {
                let Element::Group(g) = sub else { panic!("{name}: expected Group") };
                assert_eq!(g.children.len(), want_n as usize, "{name}: child count");
            }
            if let Some(want_tf) = c.get("expect_subtree_transform").and_then(|v| v.as_array()) {
                let tf = sub.common().transform
                    .unwrap_or_else(|| panic!("{name}: subtree transform missing"));
                let got = [tf.a, tf.b, tf.c, tf.d, tf.e, tf.f];
                for (i, (gv, wv)) in got.iter().zip(want_tf.iter()).enumerate() {
                    let w = wv.as_f64().unwrap();
                    assert!((gv - w).abs() < 1e-3, "{name}: tf[{i}]={gv}, expected {w}");
                }
            }
            if let Some(want_crop) = c.get("expect_crop_rect").and_then(|v| v.as_array()) {
                let crop = sub.common().mask.as_ref()
                    .unwrap_or_else(|| panic!("{name}: crop mask missing on subtree"));
                let Element::Rect(r) = crop.subtree.as_ref() else {
                    panic!("{name}: crop subtree expected Rect");
                };
                let got = [r.x, r.y, r.width, r.height];
                for (i, (gv, wv)) in got.iter().zip(want_crop.iter()).enumerate() {
                    let w = wv.as_f64().unwrap();
                    assert!((gv - w).abs() < 1e-3, "{name}: crop[{i}]={gv}, expected {w}");
                }
            }
            if c.get("expect_wrapped_in_group_without_id").and_then(|v| v.as_bool()) == Some(true) {
                let p = parent.unwrap_or_else(|| panic!("{name}: expected outer Group wrapper"));
                assert_eq!(elem_kind(p), "group", "{name}: expected outer Group");
                assert!(p.common().id.is_none(), "{name}: outer Group must have id=None");
                let pm = p.common().mask.as_ref()
                    .unwrap_or_else(|| panic!("{name}: outer Group missing mask"));
                assert_eq!(
                    elem_kind(pm.subtree.as_ref()),
                    c["expect_outer_mask_kind"].as_str().unwrap(),
                    "{name}: outer mask kind"
                );
                if let Some(want_rgb) = c.get("expect_outer_leaf_fill_rgb").and_then(|v| v.as_array()) {
                    let pfill = pm.subtree.fill().unwrap_or_else(|| panic!("{name}: outer mask missing fill"));
                    let (r, g, b, _) = pfill.color.to_rgba();
                    let got = [(r * 255.0).round() as i64, (g * 255.0).round() as i64, (b * 255.0).round() as i64];
                    let want = [want_rgb[0].as_i64().unwrap(), want_rgb[1].as_i64().unwrap(), want_rgb[2].as_i64().unwrap()];
                    assert_eq!(got, want, "{name}: outer fill rgb");
                }
            }
        }
    }

    #[test]
    fn live_copy_with_instance_transform_saves_as_drawn_group() {
        use crate::document::document::Document;
        use crate::geometry::element::{Color, CommonProps, Element, Fill, LayerElem, RectElem, Transform};
        use crate::geometry::live::{ElementRef, LiveVariant, ReferenceElem};
        use std::rc::Rc;

        // Row 579: a live copy carrying `data-jas-instance-transform` (even with
        // no own fill/stroke) cannot be drawn accurately by foreign viewers as a
        // plain `<use>`, so it must serialize in the SYMBOLS.md §5 group form
        // with the transformed drawn child inside, and round-trip cleanly.
        let src = include_str!(concat!("../../../test_fixtures/", "svg/originals_and_copies.svg"));
        let doc = svg_to_document(src);
        let saved = document_to_svg(&doc);

        assert!(
            saved.contains("<g data-jas-live=\"reference\" data-jas-target=\"bar\" data-jas-instance-transform=\"matrix(3.0,0.0,0.0,3.0,0,0)\""),
            "expected group form for instance-transformed live copy, got:\n{saved}"
        );
        assert!(
            !saved.contains("<use href=\"#bar\" transform=\"matrix(0.0,1.0,-1.0,0.0,300,0)\" id=\"instance\""),
            "plain <use> drops data-jas-instance-transform in foreign viewers:\n{saved}"
        );
        // The drawn child carries the instance transform (with id cleared) for Chrome.
        assert!(
            saved.contains("<rect x=\"0\" y=\"0\" width=\"20\" height=\"12\" fill=\"rgb(255,0,0)\" stroke=\"none\" transform=\"matrix(3.0,0.0,0.0,3.0,0,0)\"/>"),
            "expected drawn child carrying instance transform inside group:\n{saved}"
        );

        // Reopening the saved file recovers the exact live ReferenceElem.
        let reopened = svg_to_document(&saved);
        let kids = reopened.layers[0].children().unwrap();
        let Element::Live(LiveVariant::Reference(r)) = &*kids[kids.len() - 1] else {
            panic!("expected live ReferenceElem on reopen");
        };
        assert_eq!(r.target.0, "bar");
        assert_eq!(r.common.id.as_deref(), Some("instance"));
        assert!(r.fill.is_none() && r.stroke.is_none());
        let it = r.transform.expect("instance_transform must round-trip");
        assert!((it.a - 3.0).abs() < 1e-9 && (it.d - 3.0).abs() < 1e-9);
        let ct = r.common.transform.expect("common.transform must round-trip");
        assert!((ct.b - 1.0).abs() < 1e-9 && (ct.c - (-1.0)).abs() < 1e-9 && (ct.e - 225.0).abs() < 1e-6);

        // Singular instance_transform (det == 0) also round-trips without matrix inversion.
        let mut sing = ReferenceElem::new(ElementRef("bar".into()), CommonProps {
            id: Some("flat".into()),
            transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 15.0, f: 0.0 }),
            ..CommonProps::default()
        });
        sing.transform = Some(Transform { a: 0.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 });
        let sing_doc = Document {
            layers: vec![Element::Layer(LayerElem {
                children: vec![
                    Rc::new(Element::Rect(RectElem {
                        x: 0.0, y: 0.0, width: 15.0, height: 9.0, rx: 0.0, ry: 0.0,
                        fill: Some(Fill::new(Color::rgb(1.0, 0.0, 0.0))), stroke: None,
                        common: CommonProps { id: Some("bar".into()), ..CommonProps::default() },
                        fill_gradient: None, stroke_gradient: None,
                    })),
                    Rc::new(Element::Live(LiveVariant::Reference(sing))),
                ],
                color: None,
                common: CommonProps { name: Some("Layer 1".into()), ..CommonProps::default() },
                isolated_blending: false,
                knockout_group: false,
            })],
            ..Document::default()
        };
        let sing_reopened = svg_to_document(&document_to_svg(&sing_doc));
        let Element::Live(LiveVariant::Reference(sr)) = &*sing_reopened.layers[0].children().unwrap()[1] else {
            panic!("expected singular ReferenceElem");
        };
        assert_eq!(sr.transform, Some(Transform { a: 0.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }));
        assert_eq!(sr.common.transform, Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 15.0, f: 0.0 }));
    }

    #[test]
    fn svg_masks_save_chrome_corpus() {
        let raw = include_str!(concat!("../../../test_fixtures/", "svg_masks/masks_save_chrome.json"));
        let data: serde_json::Value = serde_json::from_str(raw).expect("valid masks_save_chrome.json");
        let cases = data["cases"].as_array().expect("cases array");
        assert!(cases.len() >= 8);

        for c in cases {
            let name = c["name"].as_str().unwrap();
            let src = c["svg"].as_str().unwrap();
            let target_id = c["target_id"].as_str().unwrap();
            let in_symbols = c["in_symbols"].as_bool().unwrap_or(false);

            let doc = svg_to_document(src);
            let saved = document_to_svg(&doc);

            assert!(
                svg_unread_parts(&saved).is_empty(),
                "{name}: saved SVG must produce no unread parts, got {:?}\n{saved}",
                svg_unread_parts(&saved)
            );
            for needle in c["expect_must_contain"].as_array().unwrap() {
                let s = needle.as_str().unwrap();
                assert!(saved.contains(s), "{name}: saved SVG missing `{s}`:\n{saved}");
            }
            for needle in c["expect_must_not_contain"].as_array().unwrap() {
                let s = needle.as_str().unwrap();
                assert!(!saved.contains(s), "{name}: saved SVG unexpectedly contains `{s}`:\n{saved}");
            }

            let reopened = svg_to_document(&saved);
            let elem = if in_symbols {
                reopened.symbols.iter()
                    .find(|e| e.common().id.as_deref() == Some(target_id))
                    .cloned()
                    .unwrap_or_else(|| panic!("{name}: master id={target_id} not found after round-trip"))
            } else {
                find_with_parent(&reopened.layers, target_id)
                    .map(|(e, _)| e.clone())
                    .unwrap_or_else(|| panic!("{name}: target id={target_id} not found after round-trip"))
            };
            let mask = elem.common().mask.as_ref()
                .unwrap_or_else(|| panic!("{name}: mask missing after round-trip"));
            assert_eq!(mask.clip, c["expect_clip"].as_bool().unwrap(), "{name}: clip");
            assert_eq!(mask.invert, c["expect_invert"].as_bool().unwrap(), "{name}: invert");
            assert_eq!(mask.disabled, c["expect_disabled"].as_bool().unwrap(), "{name}: disabled");
            assert_eq!(mask.linked, c["expect_linked"].as_bool().unwrap(), "{name}: linked");
            if let Some(ut) = c.get("expect_unlink_transform").and_then(|v| v.as_array()) {
                let got = mask.unlink_transform.expect(&format!("{name}: unlink_transform missing"));
                let got_arr = [got.a, got.b, got.c, got.d, got.e, got.f];
                for (i, w) in ut.iter().enumerate() {
                    assert!((got_arr[i] - w.as_f64().unwrap()).abs() < 1e-3, "{name}: unlink_transform[{i}]");
                }
            } else {
                assert!(mask.unlink_transform.is_none(), "{name}: expected no unlink_transform");
            }
            let sub_kind = match &*mask.subtree {
                Element::Rect(_) => "rect",
                Element::Path(_) => "path",
                Element::Group(_) => "group",
                _ => "other",
            };
            assert_eq!(sub_kind, c["expect_subtree_kind"].as_str().unwrap(), "{name}: subtree kind");
            if let Some(want_r) = c.get("expect_subtree_rect").and_then(|v| v.as_array()) {
                let Element::Rect(r) = &*mask.subtree else {
                    panic!("{name}: expected Rect subtree");
                };
                let got_r = [r.x, r.y, r.width, r.height];
                for (i, w) in want_r.iter().enumerate() {
                    assert!((got_r[i] - w.as_f64().unwrap()).abs() < 1e-3, "{name}: rect[{i}]={}", got_r[i]);
                }
            }
            if c.get("expect_subtree_has_no_transform").and_then(|v| v.as_bool()) == Some(true) {
                assert!(mask.subtree.common().transform.is_none(), "{name}: subtree must not absorb undo transform");
            }
        }
    }

    /// The panel's word for no line is empty; no SVG holds it, so no case of the
    /// shared corpus can.
    #[test]
    fn an_empty_word_for_the_line_of_a_text_is_no_line() {
        let ranges = r#"<tspan>AB</tspan><tspan text-decoration="underline">CD</tspan>"#;
        let look = r#"font-family="sans-serif" font-size="16""#;
        for text in [
            format!(r#"<text x="10" y="50" {look} xml:space="preserve">{ranges}</text>"#),
            format!(r#"<text {look}><textPath path="M10,50 L200,50" xml:space="preserve">{ranges}</textPath></text>"#),
        ] {
            let mut doc = svg_to_document(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 100">{text}</svg>"#));
            let Element::Layer(layer) = &mut doc.layers[0] else { panic!("expected a layer") };
            match std::rc::Rc::make_mut(&mut layer.children[0]) {
                Element::Text(t) => t.text_decoration = String::new(),
                Element::TextPath(t) => t.text_decoration = String::new(),
                _ => panic!("expected a text"),
            }
            let saved = document_to_svg(&doc);
            assert!(saved.contains(ranges), "saved:\n{saved}");
            assert_eq!(saved.matches("text-decoration").count(), 1, "saved:\n{saved}");
        }
    }

    #[test]
    fn tspan_text_decoration_none_preserved_on_save() {
        let svg = concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">"#,
            r#"<g><text x="1" y="9" font-family="sans-serif" font-size="16""#,
            r#" text-decoration="underline" fill="rgb(0,0,0)" stroke="none""#,
            r#" xml:space="preserve">"#,
            r#"<tspan text-decoration="none">plain</tspan>"#,
            r#"<tspan>under</tspan>"#,
            r#"<tspan text-decoration="line-through">strike</tspan>"#,
            r#"</text></g></svg>"#,
        );
        let doc = svg_to_document(svg);
        let Element::Text(t) = &*doc.layers[0].children().unwrap()[0] else {
            panic!("expected Text");
        };
        assert_eq!(t.tspans[0].text_decoration, Some(vec![]));
        assert_eq!(t.tspans[1].text_decoration, None);
        assert_eq!(t.tspans[2].text_decoration, Some(vec!["line-through".to_string()]));

        let saved = document_to_svg(&doc);
        assert!(
            saved.contains(r#"<tspan text-decoration="none">plain</tspan>"#),
            "saved SVG dropped text-decoration=\"none\":\n{saved}"
        );
        assert!(saved.contains("<tspan>under</tspan>"), "saved:\n{saved}");
        assert!(
            saved.contains(r#"<tspan text-decoration="line-through">strike</tspan>"#),
            "saved:\n{saved}"
        );

        let reopened = svg_to_document(&saved);
        let Element::Text(rt) = &*reopened.layers[0].children().unwrap()[0] else {
            panic!("expected Text after reopen");
        };
        assert_eq!(rt.tspans[0].text_decoration, Some(vec![]));
        assert_eq!(rt.tspans[1].text_decoration, None);
        assert_eq!(rt.tspans[2].text_decoration, Some(vec!["line-through".to_string()]));
        assert_eq!(
            crate::geometry::test_json::document_to_test_json(&reopened),
            crate::geometry::test_json::document_to_test_json(&doc)
        );
    }

    #[test]
    fn svg_emoji_element_prefix_opens() {
        let foreign = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:b🎨="u"><b🎨:c/><rect width="10" height="10"/></svg>"#;
        let doc1 = try_svg_to_document(foreign).expect("emoji prefix on foreign element opens");
        assert_eq!(doc1.layers.iter().map(|l| l.children().map_or(0, |c| c.len())).sum::<usize>(), 1);
        let svg_ns = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:b🎨="http://www.w3.org/2000/svg"><b🎨:rect width="10" height="10"/></svg>"#;
        let doc2 = try_svg_to_document(svg_ns).expect("emoji prefix on SVG element opens");
        assert_eq!(doc2.layers.iter().map(|l| l.children().map_or(0, |c| c.len())).sum::<usize>(), 1);
    }

    #[test]
    fn svg_font_shorthand_cascade_and_attr_ignored() {
        let text = |body: &str| {
            let doc = svg_to_document(&format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160">{body}</svg>"#
            ));
            let Element::Text(t) = &*doc.layers[0].children().unwrap()[0] else {
                panic!("expected Text for {body}");
            };
            t.clone()
        };
        let t1 = text(r#"<style>.t{font:18px serif}</style><text class="t" font-size="40" x="10" y="60">H</text>"#);
        assert!((t1.font_size - 13.5).abs() < 1e-6 && t1.font_family == "serif", "got {:?}", (t1.font_size, &t1.font_family));
        let t2 = text(r#"<style>.t{font-size:40px;font:18px serif}</style><text class="t" x="10" y="60">H</text>"#);
        assert!((t2.font_size - 13.5).abs() < 1e-6);
        let t3 = text(r#"<style>.t{font:18px serif;font-size:40px}</style><text class="t" x="10" y="60">H</text>"#);
        assert!((t3.font_size - 30.0).abs() < 1e-6 && t3.font_family == "serif");
        let t_attr = text(r#"<text font="18px serif" x="10" y="60">H</text>"#);
        assert!((t_attr.font_size - 12.0).abs() < 1e-6);
        let t_calc = text(r#"<text style="font:bold calc(10px + 14px) / 1.5 serif" x="10" y="60">H</text>"#);
        assert!((t_calc.font_size - 18.0).abs() < 1e-6 && t_calc.font_weight == "bold" && t_calc.font_family == "serif" && t_calc.line_height == "27pt");
        let t_var_ok = text(r#"<text style="font-size:40px;--f:italic 24px serif;font:var(--f)" x="10" y="60">H</text>"#); // css-shorthand-fixture
        assert!((t_var_ok.font_size - 18.0).abs() < 1e-6 && t_var_ok.font_style == "italic" && t_var_ok.font_family == "serif");
        let t_var_bad = text(r#"<text style="font-size:40px;--f:bogus;font:var(--f)" x="10" y="60">H</text>"#); // css-shorthand-fixture
        assert!((t_var_bad.font_size - 12.0).abs() < 1e-6);
        let t_rl = text(r#"<style>@layer a{text{font-size:36px;font-weight:bold}}@layer b{text{font:18px serif;font:revert-layer}}</style><text x="10" y="60">H</text>"#);
        assert!((t_rl.font_size - 27.0).abs() < 1e-6 && t_rl.font_weight == "bold");
        let t_rl_var = text(r#"<style>@layer a{text{font-size:36px}}@layer b{text{font:18px serif;font:var(--undef, revert-layer)}}</style><text x="10" y="60">H</text>"#); // css-shorthand-fixture
        assert!((t_rl_var.font_size - 27.0).abs() < 1e-6);
        let t_full = text(r#"<text style="font:normal small-caps condensed 300 20px/1.5 serif" x="10" y="60">H</text>"#);
        assert!((t_full.font_size - 15.0).abs() < 1e-6 && t_full.font_variant == "small-caps" && t_full.font_weight == "300" && t_full.line_height == "22.5pt");
        let t_obl = text(r#"<text style="font:oblique 15deg large/24px serif" x="10" y="60">H</text>"#);
        assert!((t_obl.font_size - 13.5).abs() < 1e-6 && t_obl.font_style == "oblique 15deg" && t_obl.line_height == "18pt");
        let t_obl2 = text(r#"<text line-height="2" style="font:oblique 18px/normal serif" x="10" y="60">H</text>"#);
        assert!((t_obl2.font_size - 13.5).abs() < 1e-6 && t_obl2.font_style == "oblique" && t_obl2.line_height.is_empty());
        let t_zero = text(r#"<text font-size="40" style="font:0/0 serif" x="10" y="60">H</text>"#);
        assert!((t_zero.font_size - 0.0).abs() < 1e-6 && t_zero.font_family == "serif");
        for bad in [
            "20 serif", "20px/bogus serif", "italic oblique 20px serif", "bold 700 20px serif",
            "small-caps small-caps 20px serif", "condensed expanded 20px serif",
            "normal normal normal normal normal 20px serif", "bold", "18px",
            "18px/ serif", "18px/-1 serif", "-10px serif", "calc(10 + 10) serif", "18px inherit",
            "var(not-custom)",
        ] {
            let tb = text(&format!(r#"<text font-size="40" style="font:{bad}" x="10" y="60">H</text>"#));
            assert!((tb.font_size - 30.0).abs() < 1e-6, "{bad}: got {}", tb.font_size);
        }
        let t_rst = text(r#"<text font-weight="bold" font-style="italic" font-variant="small-caps" style="font:20px serif" x="10" y="60">H</text>"#);
        assert!((t_rst.font_size - 15.0).abs() < 1e-6 && t_rst.font_weight == "normal" && t_rst.font_style == "normal" && t_rst.font_variant.is_empty());

        // Row 875 v2: calc() numeric line-height, bogus/-1 line-height, no-space quote/paren,
        // generic+word family rejection, oblique 0 rejection, and tspan CSS-wide keyword cleanup.
        let t_lh_sh = text(r#"<text style="font:18px/calc(1 + 1) serif" x="10" y="60">H</text>"#);
        assert!((t_lh_sh.font_size - 13.5).abs() < 1e-6 && t_lh_sh.font_family == "serif" && t_lh_sh.line_height == "27pt");
        let t_lh_ln = text(r#"<text style="font-size:18px;line-height:calc(1 + 1)" x="10" y="60">H</text>"#);
        assert!((t_lh_ln.font_size - 13.5).abs() < 1e-6 && t_lh_ln.line_height == "27pt");
        let t_lh_bad = text(r#"<text style="font-size:18px;line-height:2;line-height:bogus;line-height:-1;line-height:calc(1 + 1px)" x="10" y="60">H</text>"#);
        assert_eq!(t_lh_bad.line_height, "27pt");
        let t_lh_neg = text(r#"<text style="font-size:18px;line-height:calc(-1)" x="10" y="60">H</text>"#);
        assert_eq!(t_lh_neg.line_height, "0pt");

        let t_q1 = text(r#"<text style="font:18px'Courier New'" x="10" y="60">H</text>"#);
        assert!((t_q1.font_size - 13.5).abs() < 1e-6 && t_q1.font_family == "'Courier New'");
        let t_q2 = text(r#"<text style="font:18px/1.5'Courier New'" x="10" y="60">H</text>"#);
        assert!((t_q2.font_size - 13.5).abs() < 1e-6 && t_q2.line_height == "20.25pt" && t_q2.font_family == "'Courier New'");
        let t_q3 = text(r#"<text style="font:calc(18px)serif" x="10" y="60">H</text>"#);
        assert!((t_q3.font_size - 13.5).abs() < 1e-6 && t_q3.font_family == "serif");

        for bad_fam in ["serif serif", "serif sans", "math x", "system-ui x", "fantasy one", "-webkit-body x"] {
            let tf_sh = text(&format!(r#"<text font-size="40" font-family="Georgia" style="font:18px {bad_fam}" x="10" y="60">H</text>"#));
            assert!((tf_sh.font_size - 30.0).abs() < 1e-6 && tf_sh.font_family == "Georgia", "shorthand {bad_fam}");
            let tf_ln = text(&format!(r#"<text style="font-family:Georgia;font-family:{bad_fam}" x="10" y="60">H</text>"#));
            assert_eq!(tf_ln.font_family, "Georgia", "longhand {bad_fam}");
        }
        let tf_ok1 = text(r#"<text style="font:18px Arial serif" x="10" y="60">H</text>"#);
        assert!((tf_ok1.font_size - 13.5).abs() < 1e-6 && tf_ok1.font_family == "Arial serif");
        let tf_ok2 = text(r#"<text style="font:18px ui-serif x" x="10" y="60">H</text>"#);
        assert!((tf_ok2.font_size - 13.5).abs() < 1e-6 && tf_ok2.font_family == "ui-serif x");

        let t_ob0 = text(r#"<text font-size="40" style="font-style:italic;font-style:oblique 0;font:oblique 0 18px serif" x="10" y="60">H</text>"#);
        assert!((t_ob0.font_size - 30.0).abs() < 1e-6 && t_ob0.font_style == "italic");
        let t_ob0d = text(r#"<text style="font:oblique 0deg 18px serif" x="10" y="60">H</text>"#);
        assert!((t_ob0d.font_size - 13.5).abs() < 1e-6 && t_ob0d.font_style == "normal");

        let t_sp = text(concat!(
            r#"<text font-family="Georgia" font-size="24" font-weight="bold" font-style="italic">"#,
            r#"A<tspan style="font:inherit">B</tspan><tspan style="font:unset">C</tspan>"#,
            r#"<tspan style="font:revert">D</tspan><tspan style="font:var(--missing)">E</tspan>"#, // css-shorthand-fixture
            r#"<tspan style="font:initial">F</tspan></text>"#,
        ));
        for sp in &t_sp.tspans[1..5] {
            assert!(sp.font_family.is_none() && sp.font_weight.is_none() && sp.font_style.is_none() && sp.font_variant.is_none());
        }
        let sp_init = &t_sp.tspans[5];
        assert_eq!(sp_init.font_family.as_deref(), Some("sans-serif"));
        assert!((sp_init.font_size.unwrap() - 12.0).abs() < 1e-6);
        assert_eq!(sp_init.font_weight.as_deref(), Some("normal"));
        assert_eq!(sp_init.font_style.as_deref(), Some("normal"));
        assert_eq!(sp_init.font_variant.as_deref(), Some("normal"));
    }

    #[test]
    fn scaled_shape_mask_corpus() {
        use crate::document::document::ElementPath;
        use crate::document::op_apply::wrap_scale_over_paths;
        use crate::geometry::test_json::{document_to_test_json, test_json_to_document};
        use serde_json::Value;

        fn find_mask<'a>(node: &'a XmlNode) -> Option<&'a XmlNode> {
            if strip_ns(&node.tag) == "mask" && node.attrs.get("id").map(String::as_str) == Some("jas-m1") {
                return Some(node);
            }
            for ch in &node.children {
                if let Some(found) = find_mask(ch) {
                    return Some(found);
                }
            }
            None
        }

        fn collect_helpers(node: &XmlNode, unlinks: &mut Vec<String>, bbox_rects: &mut Vec<(f64, f64, f64, f64)>) {
            match node.attrs.get("data-jas-mask-helper").map(String::as_str) {
                Some("unlink") => unlinks.push(node.attrs.get("transform").cloned().unwrap_or_default()),
                Some("bbox") if strip_ns(&node.tag) == "rect" => {
                    let g = |k: &str| node.attrs.get(k).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                    bbox_rects.push((g("x"), g("y"), g("width"), g("height")));
                }
                _ => {}
            }
            for ch in &node.children {
                collect_helpers(ch, unlinks, bbox_rects);
            }
        }

        fn parse_matrix_nums(raw: &str) -> Vec<f64> {
            let trimmed = raw.trim();
            let inner = trimmed
                .strip_prefix("matrix(")
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or_else(|| panic!("expected matrix(...), got {raw:?}"));
            inner
                .split(|c: char| c == ',' || c.is_ascii_whitespace())
                .filter(|s| !s.is_empty())
                .map(|s| s.parse::<f64>().unwrap_or_else(|e| panic!("bad float {s:?}: {e}")))
                .collect()
        }

        let raw = include_str!(concat!("../../../test_fixtures/", "algorithms/scaled_shape_mask.json"));
        let root: Value = serde_json::from_str(raw).expect("parse scaled_shape_mask.json");

        let wrap_cases = root["wrap_cases"].as_array().expect("wrap_cases array");
        assert!(!wrap_cases.is_empty());
        for case in wrap_cases {
            let name = case["name"].as_str().unwrap_or("<unnamed>");
            let doc = test_json_to_document(&serde_json::to_string(&case["document"]).unwrap());
            let paths: Vec<ElementPath> = case["paths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_array().unwrap().iter().map(|i| i.as_u64().unwrap() as usize).collect())
                .collect();
            let m = &case["matrix"];
            let matrix = Transform {
                a: m["a"].as_f64().unwrap(),
                b: m["b"].as_f64().unwrap(),
                c: m["c"].as_f64().unwrap(),
                d: m["d"].as_f64().unwrap(),
                e: m["e"].as_f64().unwrap(),
                f: m["f"].as_f64().unwrap(),
            };
            let scale_strokes = case["scale_strokes"].as_bool().unwrap();
            let corners = match &case["corners"] {
                Value::Null => None,
                Value::Array(a) => Some((a[0].as_f64().unwrap(), a[1].as_f64().unwrap())),
                other => panic!("{name}: unexpected corners {other}"),
            };
            let out = wrap_scale_over_paths(&doc, &paths, &matrix, scale_strokes, corners);
            let got: Value = serde_json::from_str(&document_to_test_json(&out)).unwrap();
            assert_eq!(got, case["expected"], "{name}: wrapped document mismatch");
        }

        let svg_cases = root["svg_mask_cases"].as_array().expect("svg_mask_cases array");
        assert!(!svg_cases.is_empty());
        for case in svg_cases {
            let name = case["name"].as_str().unwrap_or("<unnamed>");
            let doc = test_json_to_document(&serde_json::to_string(&case["document"]).unwrap());
            let svg = document_to_svg(&doc);
            let tree = parse_xml(&svg).unwrap_or_else(|| panic!("{name}: parse_xml failed"));
            let mask_node = find_mask(&tree).unwrap_or_else(|| panic!("{name}: missing jas-m1"));
            let attr_f = |k: &str| mask_node.attrs.get(k).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
            let (mx, my, mw, mh) = (attr_f("x"), attr_f("y"), attr_f("width"), attr_f("height"));
            let mut unlinks = Vec::new();
            let mut bbox_rects = Vec::new();
            collect_helpers(mask_node, &mut unlinks, &mut bbox_rects);

            if case["expect_unlink_matrix_px"].is_null() {
                assert!(unlinks.is_empty(), "{name}: expected no unlink helper, got {unlinks:?}");
            } else {
                let exp: Vec<f64> = case["expect_unlink_matrix_px"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_f64().unwrap())
                    .collect();
                assert_eq!(unlinks.len(), 1, "{name}: expected 1 unlink helper, got {unlinks:?}");
                let got = parse_matrix_nums(&unlinks[0]);
                assert_eq!(got.len(), 6, "{name}: matrix length");
                for (idx, (gv, ev)) in got.iter().zip(exp.iter()).enumerate() {
                    assert!((gv - ev).abs() <= 1e-3, "{name}: unlink[{idx}]={gv}, expected {ev}");
                }
            }

            if let Some(cov) = case["expect_mask_covers_px"].as_array() {
                let (x0, y0, x1, y1) = (
                    cov[0].as_f64().unwrap(),
                    cov[1].as_f64().unwrap(),
                    cov[2].as_f64().unwrap(),
                    cov[3].as_f64().unwrap(),
                );
                assert!(mx <= x0 + 0.05, "{name}: mask x={mx} > {x0}");
                assert!(my <= y0 + 0.05, "{name}: mask y={my} > {y0}");
                assert!(mx + mw >= x1 - 0.05, "{name}: mask x+w={} < {x1}", mx + mw);
                assert!(my + mh >= y1 - 0.05, "{name}: mask y+h={} < {y1}", my + mh);
            }

            if let Some(hole) = case["expect_bbox_hole_rect_px"].as_array() {
                assert_eq!(bbox_rects.len(), 1, "{name}: expected 1 bbox hole rect, got {bbox_rects:?}");
                let (rx, ry, rw, rh) = bbox_rects[0];
                let got = [rx, ry, rw, rh];
                for (i, gv) in got.iter().enumerate() {
                    let ev = hole[i].as_f64().unwrap();
                    assert!((gv - ev).abs() <= 0.05, "{name}: hole[{i}]={gv}, expected {ev}");
                }
            }

            if let Some(exp_rt) = case["expect_roundtrip_mask"].as_object() {
                let reopened = svg_to_document(&svg);
                let mask_on_layer = case["mask_on_layer"].as_bool().unwrap_or(false);
                let (orig_m, back_m) = if mask_on_layer {
                    (doc.layers[0].common().mask.as_deref(), reopened.layers[0].common().mask.as_deref())
                } else {
                    (
                        doc.layers[0].children().unwrap()[0].common().mask.as_deref(),
                        reopened.layers[0].children().unwrap()[0].common().mask.as_deref(),
                    )
                };
                let orig_m = orig_m.unwrap_or_else(|| panic!("{name}: missing orig mask"));
                let back_m = back_m.unwrap_or_else(|| panic!("{name}: mask lost on round-trip"));
                assert_eq!(back_m.clip, exp_rt["clip"].as_bool().unwrap(), "{name}: clip");
                assert_eq!(back_m.invert, exp_rt["invert"].as_bool().unwrap(), "{name}: invert");
                assert_eq!(back_m.linked, exp_rt["linked"].as_bool().unwrap(), "{name}: linked");
                assert_eq!(
                    std::mem::discriminant(&*orig_m.subtree),
                    std::mem::discriminant(&*back_m.subtree),
                    "{name}: subtree kind changed on round-trip"
                );
            }
        }
    }
}
