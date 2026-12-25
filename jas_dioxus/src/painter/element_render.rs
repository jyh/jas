//! Element → [`Painter`] lowering (PH1 slice) and the R4 display-list gate.
//!
//! This module is the seam between the document model (`geometry::element`) and
//! the [`Painter`](super::Painter) trait. It has two jobs:
//!
//! 1. **The reference renderer** [`emit_element`] — lowers the PH1-expressible
//!    element surface (filled/stroked rects, circles/ellipses fill-then-stroke,
//!    lines, bezier/quad paths, polygons/polylines; solid + linear/radial
//!    gradient brushes; dashed strokes; stroke alignment via build-time clip;
//!    nested groups with non-isolated alpha; a fast-path text run) to `Painter`
//!    calls. The Phase-2 goldens (`tests` below, `testdata/ref_*.json`) lock its
//!    output through a `RecordingPainter`. This is the behavior-lock the
//!    production conversion lands behind. It is a DISPLAY-LIST-EQUIVALENT
//!    (Option-A, contract R4) lowering — not a byte-for-byte transcript of
//!    `render.rs`'s exact `ctx.*` interleaving. It threads the effective alpha
//!    the way `render.rs` does (a folded multiply, D3: the `globalAlpha`
//!    getter dies), so a future PH2 driver can adopt it wholesale.
//!
//!    ## ⚖️ R4 HAS **ZERO** NAMED EXCEPTIONS (council 2026-09-02)
//!
//!    "Display-list-equivalent" means the same PICTURE from different OPS. Every
//!    lowering here obeys that literally — a rounded rect becomes a path, an
//!    aligned stroke becomes clip-then-stroke — and each draws the identical
//!    shape by another route.
//!
//!    ⚰️ **RP3 WAS THE ONE EXCEPTION AND IT IS RETIRED.** From 2026-09-01 a
//!    non-centre-aligned ELLIPSE stroke lowered to a four-cubic bézier ring,
//!    because alignment needs a CLIP and `Painter::clip` is path-only
//!    (amendment A5) while an `EllipseArc` is not a path. That ring was not the
//!    conic — it deviated by up to 2.8e-4 of the radius — and it was the only
//!    place on this seam where what is DRAWN changed rather than how it was
//!    expressed.
//!
//!    The Captain's ruling of 2026-09-02 — **EXACT ELLIPSE EVERYWHERE**: the
//!    model keeps a true ellipse on every port and any approximation belongs at
//!    the RASTERISER, invisible above it — is satisfied by carrying the align on
//!    [`Painter::stroke_ellipse_arc`] instead. The backend then clips with its
//!    own exact conic (Direct2D `CreateEllipseGeometry`, Canvas2D `ellipse()`),
//!    so **the approximation did not move — it disappeared**, and the ring, its
//!    deviation constant and the two tests that bounded it are deleted.
//!
//!    ⛔ AND AMENDMENT A5 SURVIVES VERBATIM. The alternative was an ellipse-clip
//!    entry, which A5 forbids BY NAME. Carrying the align on the stroke adds
//!    nothing to clipping, so the invariant A5 states is untouched — the reason
//!    that route was chosen over the obvious one.
//!
//!    ⇒ **Nothing on this seam approximates a shape now. If a future lowering
//!    wants to, it needs its own ruling — there is no precedent here to cite.**
//!
//! 2. **The capability router** [`element_needs_legacy`], which takes the
//!    BACKEND's answers, not only the element. A text the seam cannot set goes to
//!    the web's older raw-`ctx` walk. A masked element whose WHOLE SUBTREE
//!    converts takes the A6 bracket in production too: [`subtree_needs_legacy`]
//!    is the router production asks.
//!
//! 3. **One shape in its own paint**, [`emit_shape`]: its fill, then its stroke
//!    with everything the Stroke panel says about it. The web's canvas walk draws
//!    its shapes here as well, so there is one answer to how a stroke looks.
//!
//! EXCLUDED, AND FOR TWO DIFFERENT REASONS — the distinction matters because
//! only one of them can ever change by itself:
//! - **opacity masks** — NO LONGER EXCLUDED CATEGORICALLY (council 08/29, row
//!   (e) = option (b)). A masked element takes the A6 element bracket on a
//!   backend that answers yes to both halves, and stays legacy on one that does
//!   not. That is a BACKEND question now, asked through
//!   [`Painter::supports`](super::Painter::supports).
//! - **type-on-path / placed-glyph text** (PH3) — net-new shaping work that
//!   exists in no backend, so there is deliberately no capability for it.

use crate::algorithms::arrowheads;
use crate::geometry::element::{
    Color, Element, EllipseElem, Fill, FillRule, Gradient, GradientType,
    PathCommand, PathElem, RectElem, Stroke, StrokeAlign, StrokeWidthPoint,
    Visibility,
    blend_mode_at, is_closed_path, is_drawn_apart, may_paint_a_place_twice, path_pieces,
};

use super::capability::{Capability, Caps};
use super::{
    Again, BlendMode, Brush, ColorStop, EllipseArc, LinearGradient, Mask, Painter, RadialGradient, Rect, StrokeStyle,
    TextRun,
};

// ---------------------------------------------------------------------------
// Capability router (PH3 production slice)
// ---------------------------------------------------------------------------

/// Does this element need something the route in front of it cannot deliver?
/// Such elements STAY on the legacy raw-`ctx` path (contract R4: convert only
/// what is behavior-preserving).
///
/// ⚖️ IT TAKES `caps` BECAUSE THE ANSWER IS NOT A PROPERTY OF THE ELEMENT ALONE
/// (council 08/29, row (e) = option (b)). This router routes THE SEAM, and the
/// seam has two backends: `Canvas2dPainter` executes isolated layers (#47) and
/// mask layers (#55); `Direct2DPainter` executes neither. Asking only about the
/// element forces one answer onto both — pinning Canvas2D to legacy forever, or
/// routing Direct2D into an `unimplemented!()`. So the caller passes what the
/// backend it is about to paint through actually answers ([`Caps::of`]).
///
/// THE TWO CLAUSES ARE DIFFERENT KINDS OF "NO", and the distinction is
/// load-bearing:
///
/// - **backend questions** — an active [`Mask`](crate::geometry::element::Mask)
///   needs the A6 element bracket, which needs BOTH
///   [`Capability::IsolatedLayers`] and [`Capability::MaskLayers`]. Half the
///   bracket is not the bracket: A6 §3.2 makes a mask legal only inside an
///   isolated layer, so a backend with layers and no masks — Canvas2D from #47
///   to #55, and the state Direct2D will pass through — must stay legacy. The
///   corpus can express that state only because `a6_layer_no_mask.json` exists;
///   see [`capability`](crate::painter::capability).
/// - **not a backend question, and there is no capability for it** — a text
///   this seam cannot set (PH3 shaping work). No backend answer unlocks it, and
///   inventing a capability for it would ask backends a question they cannot
///   answer.
pub fn element_needs_legacy(elem: &Element, caps: Caps) -> bool {
    // ⛔ AN ACTIVE OPACITY MASK IS NOW A QUESTION ABOUT THE BACKEND, AND THIS IS
    // THE FLIP. It used to be an unconditional `return true` — correct while
    // `Canvas2dPainter::push_mask_layer` was `unimplemented!()`, and stale from
    // the moment #55 landed, because nothing about the ELEMENT had ever been
    // the reason. #47 gave the layer half, #55 the mask half; what was missing
    // was a way to ask, and asking is what option (b) added.
    //
    // ⚠️ THE FLIP IS A RATIFIED BEHAVIOUR CHANGE (A6 §6.2), NOT A REFACTOR: a
    // masked element whose body OVERLAPS ITSELF renders DIFFERENTLY once it
    // takes the bracket. See `emit_masked_element` for the law — including the
    // correction to what this comment used to blame it on (D-α, which was
    // already repaired in production when the claim was written).
    if let Some(_mask) = active_mask(elem) {
        // WHAT THE BRACKET WILL ASK OF THE BACKEND, built as a SET and compared
        // whole. `emit_masked_element` emits
        // `push_isolated_layer(elem.opacity(), elem.common().mode)` — the ONLY
        // place a blend crosses this seam (groups fold their alpha and emit no
        // `push_group`, per D3). So an element whose own mode is non-Normal
        // needs the effect graph as well as the layer and the mask.
        //
        // ⛔ THE BLEND CLAUSE IS NOT DECORATION — it is condition (i) at the
        // routing end. Without it, a masked element carrying `multiply` routes
        // to any backend that answers yes to layers+masks, and a backend that
        // opens the layer while never reading its `blend` DISCARDS the multiply
        // with nothing reporting it. Refusing to route is the only protection
        // the router can give against a silent discard.
        let mut required = Caps::NONE
            .with(Capability::IsolatedLayers)
            .with(Capability::MaskLayers);
        if elem.common().mode != crate::painter::BlendMode::Normal {
            required = required.with(Capability::NonNormalBlend);
        }
        if !caps.supplies(required) {
            return true;
        }
    }
    // An UNMASKED element with a non-Normal mode is blended as it lands when it
    // paints each place once, under `push_group(1.0, mode)`, and on a layer of
    // its own when it may not (see `emit_element_with_vis`). A backend that
    // cannot do the one it takes would draw it Normal and say nothing, so it is
    // not routed there: the same protection the clause above gives a masked
    // element.
    if active_mask(elem).is_none() && elem.common().mode != crate::painter::BlendMode::Normal {
        let required = if may_paint_a_place_twice(elem) {
            Caps::NONE.with(Capability::IsolatedLayers).with(Capability::NonNormalBlend)
        } else {
            Caps::NONE.with(Capability::NonNormalGroupBlend)
        };
        if !caps.supplies(required) {
            return true;
        }
    }
    // And one that is faded as a whole needs the layer, or its parts would show
    // through each other and nothing would say so.
    if active_mask(elem).is_none() && elem.mode() == BlendMode::Normal && is_drawn_apart(elem, Visibility::Preview)
        && !caps.supplies(Caps::NONE.with(Capability::IsolatedLayers))
    {
        return true;
    }
    // Text / type-on-path. ⭐ LIVE GEOMETRY LEFT THIS CLAUSE IN ROW CV, and the
    // clause is NARROWED rather than deleted: text is PH3 shaping work this seam
    // has no vocabulary for, and a wider edit would silently put it on a path
    // that cannot draw it. The reason live geometry was here — "there is no live
    // lowering on the Painter" — is gone, not merely inconvenient: `emit_element`
    // now takes the core's own four `evaluate_with` arms and draws the OUTPUT as
    // geometry (the helm's 2026-09-01 design word), which is what a Windows app
    // renders, with `canvas::render` not involved at all.
    // ⭐ ROW DA — THE TEXT CLAUSE NARROWS; IT DOES NOT VANISH. Ruled 2026-09-01:
    // FLAT FIRST, router narrowed to FLAT-AND-FEATURE-FREE, and parity on the
    // four typographic features is explicitly NOT required before it opens —
    // each is a later narrowing step with its own pixel arm, never a silent
    // widening. `TextPath` is untouched: type-on-path is PH3 shaping work.
    // ⭐ ROW DR capability 2: TYPE ON A PATH lowers now, when its run is
    // single-font, feature-free, and a real measurer exists. The clause narrows;
    // it does not vanish -- see `text_path_needs_legacy` for the table of what
    // stays legacy and the trigger that opens each.
    if let Element::TextPath(tp) = elem {
        if text_path_needs_legacy(tp) {
            return true;
        }
    }
    if let Element::Text(t) = elem {
        if text_needs_legacy(t) {
            return true;
        }
    }
    // ⭐ OUTLINE MODE IS NO LONGER A LEGACY REASON (node 2). This clause used to
    // read `if elem.visibility() == Visibility::Outline { return true }`, and
    // its stated ground was that *"there is no outline lowering on the
    // Painter"*. There is one now -- `emit_outline_body`, ported from
    // `render.rs::apply_outline_style` -- so the reason is gone rather than
    // merely inconvenient, and a clause kept past its reason is one nothing
    // drives.
    //
    // ⚠️ ONE PRODUCTION ROUTE CHANGES, AND IT IS NAMED RATHER THAN DISCOVERED.
    // `render.rs` reads this router in exactly one reachable place --
    // `draw_masked_element_through_the_seam` (via `subtree_needs_legacy`). Its
    // SIX leaf routes each guard outline themselves (`let converted = if
    // outline { false } else ...`) and are untouched.
    //
    // ⇒ The single consequence: **a masked element in outline mode now takes
    // the A6 element bracket instead of the legacy mask composite.** Both
    // OUTLINE it -- that equivalence is pinned by
    // `an_outline_element_converts_and_an_outlined_descendant_no_longer_forces_legacy`
    // -- so the difference between them is only the ratified A6 one (§6.2: a
    // body that overlaps ITSELF composites differently), which every other
    // masked element has taken since PH4. This extends that ruling to outlined
    // ones rather than making a new decision.
    //
    // ⭐ AND THE REAL POINT IS THE OTHER CALLER. Any NATIVE walk of a document
    // through `emit_element` now gets outline mode -- which is how a Windows
    // app renders it, with `canvas::render` not involved at all.
    false
}

/// **The PRODUCTION router.** Does this element, ITS WHOLE SUBTREE, and (when
/// it carries an active mask) THE MASK ARTWORK'S whole subtree, convert on
/// `caps`?
///
/// ⛔ WHY A SECOND FUNCTION AND NOT A DEEPER [`element_needs_legacy`].
/// The shallow answer is the RIGHT one for the reference renderer: its corpora
/// are PH1-expressible by construction, and its goldens exist to pin one
/// element's lowering. It is the WRONG one for production, and the difference
/// is not a matter of degree — it is content loss:
///
/// - **A legacy-only DESCENDANT of a masked element is dropped.**
///   [`emit_element`] returns without painting for an element that needs
///   legacy, so a masked group holding a text it cannot draw emits the
///   bracket and simply omits the child. Nothing reports it.
/// - **Legacy-only MASK ARTWORK deletes the ELEMENT.** `LuminanceClipIn` is
///   `α_S ← α_S · M`; artwork that paints nothing gives `M = 0` everywhere, so
///   the masked element vanishes rather than degrades. This is a DIFFERENT
///   failure from the first, which is why it has its own arm in the tests.
///
/// Neither can happen on the leaf-paint routes production already takes: those
/// convert ONE paint of ONE element and fall back in place. The A6 bracket is
/// the first production route that swallows a subtree, so it is the first that
/// needs to ask about one.
///
/// ⚠️ VISIBILITY IS NOT SPECIAL-CASED, DELIBERATELY. An `Invisible` descendant
/// paints nothing on either path and could safely be skipped; it is walked
/// anyway, because the only cost of walking it is that a document converts less
/// often, and the only cost of skipping it wrongly is a silent divergence. The
/// conservative direction here is the legacy one — it is what ships today.
pub fn subtree_needs_legacy(elem: &Element, caps: Caps) -> bool {
    if element_needs_legacy(elem, caps) {
        return true;
    }
    if let Some(m) = active_mask(elem) {
        if subtree_needs_legacy(&m.subtree, caps) {
            return true;
        }
    }
    if let Some(children) = elem.children() {
        if children.iter().any(|c| subtree_needs_legacy(c, caps)) {
            return true;
        }
    }
    // A live copy has no children: it draws its original, and needs what that
    // needs. Looked up in the installed paint context, as the drawing is, so
    // the caller asks with the document's ids in place. Nor has a shape under a
    // scale of its own, which draws what is under it.
    let mut inside = false;
    if let Element::Live(v) = elem {
        match v {
            crate::geometry::live::LiveVariant::Reference(r) => crate::document::id_index::draw_original(r, |original| {
                inside = subtree_needs_legacy(original, caps);
            }),
            crate::geometry::live::LiveVariant::Transformed(t) => inside = subtree_needs_legacy(&t.child, caps),
            _ => {}
        }
    }
    inside
}

/// Whether this walk cannot draw a text: it holds a value that does not read, or it
/// is placed by a width and there is nothing to measure with. A whole page is refused
/// for one (the Windows window is then blank), so it is asked of as little as can be.
///
/// There is a measurer in Direct2D and while a page is printed
/// ([`crate::text_measure::on_a_page`]). Elsewhere a page is drawn by the web's canvas,
/// which lays these out by the same rules.
pub fn text_needs_legacy(t: &crate::geometry::element::TextElem) -> bool {
    let has_any_stroke = t.stroke.is_some()
        || t.tspans.iter().any(|ts| matches!(ts.stroke, Some(crate::geometry::tspan::TspanStroke::Paint(_))));
    if has_any_stroke && !crate::text_measure::can_stroke_text() {
        return true;
    }
    if takes_the_runs(t) {
        return runs_need_legacy(t);
    }
    if !t.render_is_flat() {
        // Drawn range by range, each after the one before.
        return unmeasured(t);
    }
    if needs_layout(t) {
        return runs_plan_excludes(t) || !flat_has_measurer(t);
    }
    let Some((_, _, turn)) = text_transform(t) else { return true };
    flat_spacing(t).is_none()
        || ((t.anchor_shift(1.0) != 0.0 || turn != 0.0 || draws_decoration(t)) && !flat_has_measurer(t))
}

fn flat_has_measurer(t: &crate::geometry::element::TextElem) -> bool {
    crate::text_measure::try_make_measurer(
        &format!("{} {} {}", t.font_style, t.font_weight, t.font_family),
        t.font_size,
    ).is_some()
}

/// ⭐ NODE 19: a flat text's `(h_scale, v_scale, rotate_degrees)` as the legacy
/// renderer reads them (`canvas/render.rs`): a scale in percent over 100, empty
/// being 1; a rotation in degrees, empty being 0. `None` when a set value does
/// not read, which the router refuses rather than guess.
pub fn text_transform(t: &crate::geometry::element::TextElem) -> Option<(f64, f64, f64)> {
    let read_scale = |v: &str| -> Option<f64> {
        if v.is_empty() {
            Some(100.0)
        } else {
            v.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
        }
    };
    let read_rot = |v: &str| -> Option<f64> {
        if v.is_empty() { Some(0.0) } else { v.trim().parse::<f64>().ok().filter(|n| n.is_finite()) }
    };
    Some((read_scale(&t.horizontal_scale)? / 100.0, read_scale(&t.vertical_scale)? / 100.0, read_rot(&t.rotate)?))
}

/// ⛔ A SCALE OR GLYPH ROTATION THE WALK DOES NOT DRAW (STATUS-flask section
/// 411). The legacy renderer wraps the draw in `scale(h/100, v/100)` and
/// rotates each glyph by `rotate` degrees; no lowering carries either, and the
/// seam used to take the element and ignore the fields, drawing it untransformed
/// with no refusal. True for a value that transforms: a scale that does not read
/// as 100, a rotation that does not read as 0, or one that does not read at all.
/// Empty is the identity, as in `render.rs`.
fn draws_text_transform(h_scale: &str, v_scale: &str, rotate: &str) -> bool {
    let off = |v: &str, identity: f64| -> bool {
        !v.is_empty() && v.trim().parse::<f64>().map_or(true, |n| n != identity)
    };
    off(h_scale, 100.0) || off(v_scale, 100.0) || off(rotate, 0.0)
}

/// ⭐ NODE 15: a flat text's uniform per-glyph spacing, the number the legacy
/// renderer gives the canvas `letterSpacing` (`canvas/render.rs`): tracking
/// plus numeric kerning, each in em-thousandths, times the font size over 1000.
/// Canvas 2D has no per-pair kerning, so the two fold into one number there and
/// here. `None` when either is set and does not read as a number (a kerning
/// MODE word such as `auto` included): the router then keeps the element on
/// legacy rather than guess.
pub fn flat_spacing(t: &crate::geometry::element::TextElem) -> Option<f64> {
    let read = |v: &str| -> Option<f64> {
        if v.is_empty() { Some(0.0) } else { crate::geometry::tspan::parse_em_as_thousandths(v) }
    };
    Some((read(&t.letter_spacing)? + read(&t.kerning)?) * t.font_size / 1000.0)
}

/// Does this text carry a decoration that would draw an extra primitive?
///
/// The same test `render.rs` makes (`text_decoration.split_whitespace()` for
/// `underline` / `line-through`), so the router refuses exactly what the
/// renderer would have drawn — no more (which would keep plain text on legacy
/// forever) and no less (which would drop an underline silently).
fn draws_decoration(t: &crate::geometry::element::TextElem) -> bool {
    t.text_decoration
        .split_whitespace()
        .any(|tok| tok == "underline" || tok == "line-through")
}

/// Does this tspan use a feature the segmented lowering does not carry?
///
/// ⭐ ROW DR, capability 1. The lowering below carries per-tspan FONT overrides
/// (family · size · weight · style) and the measured pen advance between runs.
/// Text holding anything else takes the shared plan ([`takes_the_runs`]), which
/// draws all of these but `transform` and `dx`; those two are refused BY NAME.
/// What opens each here:
///
/// | excluded | why it is out today | what opens it |
/// |---|---|---|
/// | `rotate` | needs a per-tspan `push_state` frame around the run | that frame + an angle arm |
/// | `transform` | same frame, arbitrary matrix | as above |
/// | `dx` | a leading-edge nudge in em, folded into the pen | arithmetic + a position arm |
/// | `baseline_shift` | offsets this tspan's baseline only | a baseline arm |
/// | `text_decoration` | underline/strike are extra primitives per run | a decoration lowering + a pixel arm |
///
/// ⛔ `None` MEANS INHERIT, NOT ABSENT, and that distinction is why this reads
/// `is_some()` rather than testing a value. A tspan's `text_decoration: None`
/// inherits the parent's tokens — which the parent-level check in
/// [`text_needs_legacy`] has already refused — while `Some([])` is an explicit
/// override to nothing. Treating `Some([])` as "has a decoration" is
/// conservative in the safe direction: it refuses an element that would in fact
/// have rendered correctly, rather than drawing one that would not.
/// The (font shorthand, size) a tspan draws in: its own family, weight and
/// style over the element's. Shared by the segmented lowering and node 33's
/// runs path, so the two cannot resolve a run's font differently.
fn tspan_font(e: &crate::geometry::element::TextElem, t: &crate::geometry::tspan::Tspan) -> (String, f64) {
    walk_font(&crate::algorithms::text_runs::tspan_face(e, t))
}

/// A plan face as the walk spells a font: `style weight family`, the size apart.
fn walk_font(f: &crate::algorithms::text_runs::RunFace) -> (String, f64) {
    (format!("{} {} {}", f.style, f.weight, f.family), f.size)
}

/// Whether the shared plan cannot be drawn here: a value that does not read, or a
/// range's face with nothing to measure it, as each letter is placed by its width.
fn runs_need_legacy(t: &crate::geometry::element::TextElem) -> bool {
    runs_plan_excludes(t) || unmeasured(t)
}

fn unmeasured(t: &crate::geometry::element::TextElem) -> bool {
    t.tspans.iter().any(|s| walk_measurer(&crate::algorithms::text_runs::tspan_face(t, s)).is_none())
}

/// Whether a text holds a value that does not read, of its spacing, its scale, its
/// turn or its raise: the shared plan (`text_runs::plan`) has no answer for one, on
/// the web's canvas or in this walk. All else of a text is drawn.
pub fn runs_plan_excludes(t: &crate::geometry::element::TextElem) -> bool {
    crate::algorithms::text_runs::letter_spacing(t, t.font_size).is_none()
        || text_transform(t).is_none()
        || crate::algorithms::text_runs::baseline_shift(t).is_none()
}

/// Emit one piece of text through the frozen `Painter` seam: unstroked text
/// stays on `draw_text_run`; stroked text goes through its glyph outlines
/// (`fill_path` then `stroke_path`, row 578), or where there are none as the letters
/// and then their edges (row 678): never both at once, as a letter's inside would
/// cover the edge of the one before it.
fn emit_text_piece(
    p: &mut dyn Painter,
    run: &TextRun,
    fill: Option<&crate::geometry::element::Fill>,
    stroke: Option<&crate::geometry::element::Stroke>,
    eff: f64,
) {
    if let (Some(s), TextRun::FastRun { font, size, text, letter_spacing, x, y }) = (stroke, run) {
        if let Some(cmds) = crate::text_measure::try_text_run_outline(font, *size, text, *letter_spacing, *x, *y) {
            if !cmds.is_empty() {
                if let Some(f) = fill {
                    p.fill_path(&cmds, FillRule::NonZero, &Brush::Solid(f.color), eff * f.opacity);
                }
                p.stroke_path(&cmds, &Brush::Solid(s.color), &stroke_style(s, s.width), eff * s.opacity);
            }
            return;
        }
    }
    if let Some(f) = fill {
        p.draw_text_run(run, &Brush::Solid(f.color), eff * f.opacity);
    }
    if let Some(s) = stroke {
        let edge = TextRun::Edge { of: Box::new(run.clone()), stroke: stroke_style(s, s.width), said: fill.is_some() };
        p.draw_text_run(&edge, &Brush::Solid(s.color), eff * s.opacity);
    }
}

/// ⭐ NODE 33 (jas section 454): the walk's half of the shared plan. Each
/// character is measured in its own tspan's font; the content is laid out
/// once (`layout_with_paragraphs_widths`, the measurer's font only for glue
/// and the synthetic hyphen); each line is drawn as its runs
/// (`text_runs::line_runs`), each in its tspan's font at `x + run.x` on the
/// line's baseline; then the list markers. The router admits only what this
/// draws (`runs_need_legacy`).
fn emit_laid_out_runs(p: &mut dyn Painter, e: &crate::geometry::element::TextElem, eff: f64) {
    let has_any_fill = e.fill.is_some()
        || e.tspans.iter().any(|t| matches!(t.fill, Some(crate::geometry::tspan::TspanFill::Paint(_))));
    let has_any_stroke = e.stroke.is_some()
        || e.tspans.iter().any(|t| matches!(t.stroke, Some(crate::geometry::tspan::TspanStroke::Paint(_))));
    if !has_any_fill && !has_any_stroke { return; }
    let real = |face: &crate::algorithms::text_runs::RunFace| {
        let (font, size) = walk_font(face);
        crate::text_measure::try_make_measurer(&font, size)
    };
    let Some(plan) = crate::algorithms::text_runs::plan(e, &real) else { return };
    let (element_font, _) = walk_font(&crate::algorithms::text_runs::element_face(e));
    // A scale is the flat arm's frame around the whole draw (node 19):
    // `translate(x, y) · scale(h, v) · translate(-x, -y)` about the box's
    // top-left. The router admits only readable values.
    let (h, v, _) = text_transform(e).unwrap_or((1.0, 1.0, 0.0));
    let scaled = h != 1.0 || v != 1.0;
    if scaled {
        p.push_state(super::Transform { a: h, b: 0.0, c: 0.0, d: v, e: e.x - h * e.x, f: e.y - v * e.y });
    }
    let emit_deco = |p: &mut dyn Painter, d: &crate::algorithms::text_runs::Decoration| {
        if d.fill.is_none() && d.stroke.is_none() { return; }
        if d.rotate != 0.0 {
            let (sin, cos) = d.rotate.to_radians().sin_cos();
            p.push_state(super::Transform { a: cos, b: sin, c: -sin, d: cos, e: e.x + d.x0, f: e.y + d.origin_y });
            emit_text_decoration_bar(p, 0.0, d.x1 - d.x0, d.y - d.origin_y, d.thickness, d.fill.as_ref(), d.stroke.as_ref(), eff);
            p.pop_state();
        } else {
            emit_text_decoration_bar(p, e.x + d.x0, e.x + d.x1, e.y + d.y, d.thickness, d.fill.as_ref(), d.stroke.as_ref(), eff);
        }
    };
    // Row 754 (TSPAN.md): underlines paint before the letters; strike-throughs after.
    for d in &plan.decorations {
        if d.kind == crate::algorithms::text_runs::DecorationKind::Underline {
            emit_deco(p, d);
        }
    }
    for line in plan.lines {
        for r in line.runs {
            let rf = e.tspans[r.tspan].effective_fill(&e.fill);
            let rs = e.tspans[r.tspan].effective_stroke(&e.stroke);
            if rf.is_none() && rs.is_none() { continue; }
            // The plan resolves the run's size (a baseline shift scales it).
            let (font, _) = tspan_font(e, &e.tspans[r.tspan]);
            let (x, y) = (e.x + r.x, e.y + line.baseline_y + r.dy);
            if r.rotate != 0.0 {
                // A rotated run is one glyph, drawn in the flat arm's frame:
                // `translate(x, baseline) · rotate(θ)`.
                let (sin, cos) = r.rotate.to_radians().sin_cos();
                p.push_state(super::Transform { a: cos, b: sin, c: -sin, d: cos, e: x, f: y });
                emit_text_piece(
                    p,
                    &TextRun::FastRun { font, size: r.size, text: r.text, letter_spacing: 0.0, x: 0.0, y: 0.0 },
                    rf.as_ref(),
                    rs.as_ref(),
                    eff,
                );
                p.pop_state();
                continue;
            }
            emit_text_piece(
                p,
                &TextRun::FastRun { font, size: r.size, text: r.text, letter_spacing: plan.letter_spacing, x, y },
                rf.as_ref(),
                rs.as_ref(),
                eff,
            );
        }
    }
    for d in &plan.decorations {
        if d.kind == crate::algorithms::text_runs::DecorationKind::LineThrough {
            emit_deco(p, d);
        }
    }
    for m in plan.markers {
        emit_text_piece(
            p,
            &TextRun::FastRun {
                font: element_font.clone(), size: m.size, text: m.text, letter_spacing: 0.0,
                x: e.x + m.x, y: e.y + m.baseline_y,
            },
            e.fill.as_ref(),
            e.stroke.as_ref(),
            eff,
        );
    }
    if scaled {
        p.pop_state();
    }
}

/// ⭐ NODE 27 (jas section 440): a flat text's baseline shift as
/// `(size_scale, y_shift)`, legacy's law (`canvas/render.rs`, flat branch):
/// `super` draws at 0.7 x size, 0.35 x size up; `sub` at 0.7 x size, 0.2 x
/// size down; `Npt` N up at full size; none is `(1, 0)`. `None` for a value
/// that does not read: legacy draws that as no shift, and the walk refuses it
/// rather than guess.
fn baseline_shift_of(t: &crate::geometry::element::TextElem) -> Option<(f64, f64)> {
    match t.baseline_shift.as_str() {
        "" => Some((1.0, 0.0)),
        "super" => Some((0.7, -t.font_size * 0.35)),
        "sub" => Some((0.7, t.font_size * 0.2)),
        other => crate::geometry::tspan::parse_pt(other).map(|pt| (1.0, -pt)),
    }
}

/// Text the legacy renderer lays out rather than drawing as one run: area text
/// (it wraps), a hard line break, a case transform or small caps (the layout
/// runs on the transformed string), a set leading, or a paragraph wrapper that sets a field
/// `build_segments_from_text` or the leading reads. On POINT text the wrapper's
/// alignment is a layout no-op (`max_w` is 0, so no line has room to shift) and
/// the Paragraph panel aligns point text through `text_anchor`, so it alone
/// does not count.
pub fn needs_layout(t: &crate::geometry::element::TextElem) -> bool {
    let is_area = t.is_area_text();
    is_area
        || t.content().contains('\n')
        // NODE 26: the layout takes the leading as its line height.
        || !t.line_height.is_empty()
        // NODE 27: a baseline shift re-sizes the text the layout measures and
        // offsets every line's baseline.
        || !t.baseline_shift.is_empty()
        || t.text_transform == "uppercase"
        || t.text_transform == "lowercase"
        || t.font_variant == "small-caps"
        // STYLED text with a turn (a range's `rotate`, or the element's): the
        // plan turns EACH glyph about its own origin (TSPAN.md "Rotation"),
        // where the segmented path turned a range as one block about its
        // first glyph and ignored the element's turn. Flat text is not routed
        // here.
        || (!t.render_is_flat()
            && (t.tspans.iter().any(|s| s.rotate.is_some_and(|a| a != 0.0))
                || crate::algorithms::text_runs::element_rotation(t).is_some_and(|a| a != 0.0)))
        || t.tspans.iter().any(|w| {
            w.jas_role.as_deref() == Some("paragraph")
                && ((is_area && (w.text_align.is_some() || w.text_align_last.is_some()))
                    || w.jas_left_indent.is_some()
                    || w.jas_right_indent.is_some()
                    || w.text_indent.is_some()
                    || w.jas_space_before.is_some()
                    || w.jas_space_after.is_some()
                    || w.jas_list_style.is_some()
                    || w.jas_hanging_punctuation.is_some()
                    || w.jas_word_spacing_min.is_some()
                    || w.jas_word_spacing_desired.is_some()
                    || w.jas_word_spacing_max.is_some()
                    || w.jas_hyphenate.is_some()
                    || w.jas_hyphenate_min_word.is_some()
                    || w.jas_hyphenate_min_before.is_some()
                    || w.jas_hyphenate_min_after.is_some()
                    || w.jas_hyphenate_bias.is_some()
                    || w.jas_hyphenate_capitalized.is_some()
                    || w.jas_auto_leading.is_some())
        })
}

/// ⭐ NODE 25: `canvas/render.rs`'s flat-text line loop, for text the router
/// admitted through [`needs_layout`] (a real measurer; no spacing, decoration,
/// rotation or unreadable baseline shift). The same content transform, the
/// same leading, the same `layout_with_paragraphs`; each line one run at the
/// layout's x, or word by word where the composer stretched the glue, and the
/// synthetic hyphen a hyphenated break needs; then the list markers.
fn emit_laid_out_text(
    p: &mut dyn Painter,
    e: &crate::geometry::element::TextElem,
    font: &str,
    eff: f64,
) {
    let size = e.font_size * baseline_shift_of(e).map_or(1.0, |s| s.0);
    if let Some(measure) = crate::text_measure::try_make_measurer(font, size) {
        emit_measured_lines(p, e, font, eff, &*measure);
    }
}

/// [`emit_laid_out_text`] with the text's measurer in hand.
fn emit_measured_lines(
    p: &mut dyn Painter,
    e: &crate::geometry::element::TextElem,
    font: &str,
    eff: f64,
    measure: &dyn Fn(&str) -> f64,
) {
    // The router admits only a readable shift (`baseline_shift_of`).
    let (size_scale, y_shift) = baseline_shift_of(e).unwrap_or((1.0, 0.0));
    let size = e.font_size * size_scale;
    let raw = e.content();
    let content = if e.text_transform == "uppercase" || e.font_variant == "small-caps" {
        raw.to_uppercase()
    } else if e.text_transform == "lowercase" {
        raw.to_lowercase()
    } else {
        raw
    };
    let leading = crate::algorithms::text_runs::leading(e, size);
    let max_w = if e.is_area_text() { e.width } else { 0.0 };
    let segments = crate::algorithms::text_runs::build_cased_segments(e, &content);
    let widths = crate::algorithms::text_layout::letter_widths(&content, measure);
    let mut layout = crate::algorithms::text_layout::layout_with_paragraphs_widths(
        &content, max_w, leading, &segments, measure, Some(&widths));
    crate::algorithms::text_runs::settle(e, &mut layout, y_shift);
    let chars: Vec<char> = content.chars().collect();
    let run = |p: &mut dyn Painter, text: &str, x: f64, y: f64| {
        emit_text_piece(
            p,
            &TextRun::FastRun {
                font: font.to_string(), size, text: text.to_string(),
                letter_spacing: 0.0, x, y,
            },
            e.fill.as_ref(),
            e.stroke.as_ref(),
            eff,
        );
    };
    for line in &layout.lines {
        let s: String = chars[line.start..line.end].iter().collect();
        let s = s.trim_end_matches('\n');
        let x0 = if e.text_anchor.is_empty() { e.x } else { e.x + e.anchor_shift(measure(s)) };
        let baseline = e.y + line.baseline_y;
        let glyphs = &layout.glyphs[line.glyph_start..line.glyph_end];
        let line_x = x0 + glyphs.first().map_or(0.0, |g| g.x);
        if !crate::algorithms::text_runs::stretched(glyphs, line, &chars, &widths) {
            run(p, s, line_x, baseline);
        } else {
            // A justified line: each word at the x the composer gave it.
            let line_chars: Vec<char> = s.chars().collect();
            let mut word = String::new();
            let mut word_x = 0.0;
            for (i, g) in glyphs.iter().enumerate() {
                let ch = line_chars.get(i).copied();
                match ch {
                    Some(c) if !c.is_whitespace() && !g.is_trailing_space => {
                        if word.is_empty() { word_x = x0 + g.x; }
                        word.push(c);
                    }
                    _ => if !word.is_empty() {
                        run(p, &word, word_x, baseline);
                        word.clear();
                    },
                }
            }
            if !word.is_empty() { run(p, &word, word_x, baseline); }
        }
        if line.trailing_hyphen {
            let x = glyphs.iter().rfind(|g| !g.is_trailing_space).map_or(line_x, |g| x0 + g.x);
            run(p, "-", x, baseline);
        }
    }
    // ⭐ NODE 28 (flask section 441): list markers, legacy's Phase 6 pass,
    // through the law the two renderers share (`list_marker_paragraphs`,
    // node 30: a paragraph starts after a hard break OR at a wrapper's first
    // line). Each marker at `x + left_indent` on its line's baseline.
    for m in crate::algorithms::text_layout_paragraph::list_marker_paragraphs(&layout, &segments) {
        run(p, &m.text, e.x + m.indent, e.y + layout.lines[m.line].baseline_y);
    }
}

/// Whether a text is drawn as the shared plan's runs, on the web's canvas and in this
/// walk: styled text that is laid out, or that is raised, turned, underlined, spaced
/// or scaled, in a range or as a whole. The rest of it is drawn range by range on one
/// line ([`emit_segmented_text`]), which knows none of these of the whole, and so is a
/// text with a range the plan does not draw ([`nudged`]).
///
/// Of plain text, what a line set whole does not carry: spacing, a turn or a line
/// beside anything that lays the text out (a frame, a paragraph, a raise); spacing
/// beside an anchor or a line, whose lengths the spacing is part of; and a line beside
/// a turn, which is cut and turned with the letters.
pub fn takes_the_runs(t: &crate::geometry::element::TextElem) -> bool {
    let spaced = !t.letter_spacing.is_empty() || !t.kerning.is_empty();
    let lined = draws_decoration(t);
    if t.render_is_flat() {
        let turned = text_transform(t).is_some_and(|(_, _, turn)| turn != 0.0);
        return needs_layout(t) && (spaced || lined || turned) || spaced && (lined || t.anchor_shift(1.0) != 0.0) || turned && lined;
    }
    !nudged(t) && (needs_layout(t) || t.tspans.iter().any(tspan_needs_legacy) || spaced || lined
        || draws_text_transform(&t.horizontal_scale, &t.vertical_scale, &t.rotate))
}

/// Whether a range of a text on one line is moved along it or has a transform of its
/// own. A text of several lines keeps its lines, and neither is drawn there.
fn nudged(t: &crate::geometry::element::TextElem) -> bool {
    crate::algorithms::text_runs::is_nudged(t)
}

fn tspan_needs_legacy(t: &crate::geometry::tspan::Tspan) -> bool {
    t.rotate.is_some()
        || t.transform.is_some()
        || t.dx.is_some()
        || t.baseline_shift.is_some()
        || t.text_decoration.is_some()
}

/// The segmented (multi-tspan) lowering — row DR, capability 1.
///
/// Mirrors `canvas::render::draw_segmented_text`: ONE shared baseline at
/// `y + 0.8 · font_size`, a pen starting at `x`, and per tspan an effective
/// font assembled from the tspan's overrides falling back to the parent's.
///
/// ⛔ THE PEN ADVANCES BY A MEASURED WIDTH, and that is the whole reason this
/// could not be built before row DR. `measure` here is
/// [`text_measure::try_make_measurer`] — real DirectWrite advances, resolved
/// once. The old crate-wide stub answers `font_size × 0.55` per CHARACTER, so
/// `"iiii"` and `"MMMM"` came back identical and every tspan after the first
/// landed 10–130 % out of place.
///
/// ⚠️ THE MEASURER IS RE-MADE PER TSPAN, not hoisted, because the FONT changes
/// per tspan — `setup_text_ab_bold_b.svg`'s two runs differ by weight, and a
/// measurer built once from the parent font would advance the bold run by
/// regular metrics. That is the exact weight-blindness row DQ flagged in the
/// stub, and hoisting for speed would reintroduce it.
///
/// What a range says of itself is drawn with it, as the web's canvas does: a step
/// along the line (`dx`, in its size), its raise, and its turn and transform about
/// where it starts, each line it wears in its frame. What the element says of its
/// spacing or its scale is not, beside such a range ([`takes_the_runs`]).
fn emit_segmented_text(p: &mut dyn Painter, e: &crate::geometry::element::TextElem, eff: f64) {
    let has_any_fill = e.fill.is_some()
        || e.tspans.iter().any(|t| matches!(t.fill, Some(crate::geometry::tspan::TspanFill::Paint(_))));
    let has_any_stroke = e.stroke.is_some()
        || e.tspans.iter().any(|t| matches!(t.stroke, Some(crate::geometry::tspan::TspanStroke::Paint(_))));
    if !has_any_fill && !has_any_stroke { return; }
    // ⛔ A RANGE THAT CANNOT BE MEASURED ENDS THE LINE. The router refused any
    // element whose own font does not resolve, so this is a range's: after it every
    // place would be a guess, and nothing more is drawn.
    let parts: Vec<_> = e.tspans.iter().filter(|t| !t.content.is_empty()).map(|t| {
        let (font, size) = tspan_font(e, t);
        let width = crate::text_measure::try_make_measurer(&font, size).map(|measure| measure(&t.content));
        (t, font, size, width)
    }).collect();
    let mut x = e.x;
    if !e.text_anchor.is_empty() {
        let Some(total) = parts.iter().map(|(t, _, size, width)| width.map(|w| w + t.dx.unwrap_or(0.0) * size)).sum::<Option<f64>>() else { return };
        x += e.anchor_shift(total);
    }
    for (t, font, size, width) in parts {
        x += t.dx.unwrap_or(0.0) * size;
        let y = e.y + e.font_size * 0.8 - t.baseline_shift.unwrap_or(0.0);
        let turn = t.rotate.unwrap_or(0.0).to_radians();
        let framed = t.transform.is_some() || turn != 0.0;
        let (sx, sy) = if framed { (0.0, 0.0) } else { (x, y) };
        if framed {
            let (sin, cos) = turn.sin_cos();
            p.push_state(super::Transform { e: x, f: y, ..super::Transform::IDENTITY }
                .multiply(&t.transform.unwrap_or(super::Transform::IDENTITY))
                .multiply(&super::Transform { a: cos, b: sin, c: -sin, d: cos, e: 0.0, f: 0.0 }));
        }
        let rf = t.effective_fill(&e.fill);
        let rs = t.effective_stroke(&e.stroke);
        let deco_fill = if t.text_decoration.is_some() { rf.as_ref() } else { e.fill.as_ref() };
        let deco_stroke = if t.text_decoration.is_some() { rs.as_ref() } else { e.stroke.as_ref() };
        let worn = crate::algorithms::text_runs::lines_worn(&e.text_decoration, t, size);
        if let Some(w) = width {
            for &(below, thick) in &worn {
                if below > 0.0 {
                    emit_text_decoration_bar(p, sx, sx + w, sy + below, thick, deco_fill, deco_stroke, eff);
                }
            }
        }
        emit_text_piece(
            p,
            &TextRun::FastRun { font, size, text: t.content.clone(), letter_spacing: 0.0, x: sx, y: sy },
            rf.as_ref(),
            rs.as_ref(),
            eff,
        );
        if let Some(w) = width {
            for &(below, thick) in &worn {
                if below < 0.0 {
                    emit_text_decoration_bar(p, sx, sx + w, sy + below, thick, deco_fill, deco_stroke, eff);
                }
            }
        }
        if framed { p.pop_state(); }
        let Some(width) = width else { return };
        x += width;
    }
}

/// A line under or through letters: when unstroked, a flat stroke of width
/// `thick` in `fill`; when stroked (row 754, TSPAN.md), a filled and stroked
/// rectangle of height `thick`.
fn emit_text_decoration_bar(
    p: &mut dyn Painter,
    x0: f64,
    x1: f64,
    y: f64,
    thick: f64,
    fill: Option<&crate::geometry::element::Fill>,
    stroke: Option<&crate::geometry::element::Stroke>,
    eff: f64,
) {
    if let Some(s) = stroke {
        let half = thick / 2.0;
        let rect = [
            PathCommand::MoveTo { x: x0, y: y - half },
            PathCommand::LineTo { x: x1, y: y - half },
            PathCommand::LineTo { x: x1, y: y + half },
            PathCommand::LineTo { x: x0, y: y + half },
            PathCommand::ClosePath,
        ];
        if let Some(f) = fill {
            p.fill_path(&rect, FillRule::NonZero, &Brush::Solid(f.color), eff * f.opacity);
        }
        p.stroke_path(&rect, &Brush::Solid(s.color), &stroke_style(s, s.width), eff * s.opacity);
    } else if let Some(f) = fill {
        p.stroke_path(
            &[PathCommand::MoveTo { x: x0, y }, PathCommand::LineTo { x: x1, y }],
            &Brush::Solid(f.color),
            &StrokeStyle { width: thick, cap: crate::geometry::element::LineCap::Butt, join: crate::geometry::element::LineJoin::Miter, miter: 10.0, dash: vec![], dash_offset: 0.0 },
            eff * f.opacity,
        );
    }
}

/// Whether this walk cannot draw a type on a path: there is no path, or a range's
/// face cannot be measured, and then neither its letters' places nor their turns are
/// known. Content that is empty, as Type on a Path makes it on its first click,
/// draws nothing and is no reason.
fn text_path_needs_legacy(e: &crate::geometry::element::TextPathElem) -> bool {
    let has_any_stroke = e.stroke.is_some()
        || e.tspans.iter().any(|t| matches!(t.stroke, Some(crate::geometry::tspan::TspanStroke::Paint(_))));
    if has_any_stroke && !crate::text_measure::can_stroke_text() {
        return true;
    }
    e.d.is_empty() || (!e.content().is_empty() && crate::algorithms::text_runs::along_path(e, &walk_measurer).is_none())
}

/// The measurer of a face, as the walk spells it.
fn walk_measurer(face: &crate::algorithms::text_runs::RunFace) -> Option<Box<dyn Fn(&str) -> f64>> {
    let (font, size) = walk_font(face);
    crate::text_measure::try_make_measurer(&font, size)
}

/// Type on a path, each letter where [`crate::algorithms::text_runs::along_path`]
/// puts it, as the web's canvas draws it too.
fn emit_text_on_path(p: &mut dyn Painter, e: &crate::geometry::element::TextPathElem, eff: f64) {
    let has_any_stroke = e.stroke.is_some()
        || e.tspans.iter().any(|t| matches!(t.stroke, Some(crate::geometry::tspan::TspanStroke::Paint(_))));
    let has_any_fill = e.fill.is_some()
        || e.tspans.iter().any(|t| matches!(t.fill, Some(crate::geometry::tspan::TspanFill::Paint(_))));
    if !has_any_fill && !has_any_stroke { return }
    let Some(letters) = crate::algorithms::text_runs::along_path(e, &walk_measurer) else { return };
    for l in letters {
        let ts = &e.tspans[l.tspan];
        let (rf, rs) = (ts.effective_fill(&e.fill), ts.effective_stroke(&e.stroke));
        let (deco_fill, deco_stroke) = if ts.text_decoration.is_some() {
            (rf.as_ref(), rs.as_ref())
        } else {
            (e.fill.as_ref(), e.stroke.as_ref())
        };
        let (sin, cos) = l.angle.sin_cos();
        let (font, size) = walk_font(&l.face);
        let x = -l.width / 2.0;
        p.push_state(super::Transform { a: cos, b: sin, c: -sin, d: cos, e: l.x, f: l.y });
        for &(below, thick) in &l.lines {
            if below > 0.0 {
                emit_text_decoration_bar(p, x, x + l.width + l.spacing, below, thick, deco_fill, deco_stroke, eff);
            }
        }
        emit_text_piece(
            p,
            &TextRun::FastRun { font, size, text: l.text, letter_spacing: 0.0, x, y: 0.0 },
            rf.as_ref(),
            rs.as_ref(),
            eff,
        );
        for &(below, thick) in &l.lines {
            if below < 0.0 {
                emit_text_decoration_bar(p, x, x + l.width + l.spacing, below, thick, deco_fill, deco_stroke, eff);
            }
        }
        p.pop_state();
    }
}

// ---------------------------------------------------------------------------
// The reference renderer (Phase-2 gate)
// ---------------------------------------------------------------------------

/// Lower one element (and its subtree) to `Painter` calls. `incoming_alpha` is
/// the accumulated ancestor alpha (1.0 at the top); the element's own opacity
/// multiplies into it (non-isolated: the fold IS the compounding). Paint ops
/// carry `paint_alpha = effective_alpha * paint_op` (fill/stroke opacity),
/// mirroring `render.rs`'s `base_alpha * fill_op` / `* stroke_op`.
///
/// Assumes `!element_needs_legacy(elem)`; a legacy-only element paints nothing.
/// The element's ACTIVE mask, or `None`. A `disabled` mask is not active —
/// the element renders as if none were attached, which is what the legacy
/// `mask_plan` says too (it returns `None` for a disabled mask).
fn active_mask(elem: &Element) -> Option<&crate::geometry::element::Mask> {
    elem.common().mask.as_deref().filter(|m| !m.disabled)
}

/// AMENDMENT A6 — emit one masked element as THE ELEMENT BRACKET.
///
/// ```text
/// push_isolated_layer(own opacity, own blend)
///     <body ops>                     — under the element's own transform
///     push_mask_layer(law)
///         <mask artwork ops>         — under the mask's EFFECTIVE transform
///     pop_mask_layer()
/// pop_isolated_layer()
/// ```
///
/// WHERE EACH PIECE COMES FROM, because none of it is invented here:
///
/// - **The law** is [`mask_from_flags`](crate::painter::mask_from_flags), the
///   ONE copy of the `(clip, invert)` truth table (A6 §4 puts the lowering at
///   BUILD time). `bbox` is computed HERE and passed in — a backend never
///   computes bounds (§3.3) — and per the ruled contract (the helm's design
///   word, 2026-08-31) it is the axis-aligned bounds OF the transformed mask
///   subtree: `mask.subtree.bounds()` taken through the subtree's own
///   transform and then the mask's effective one by
///   [`mask_reveal_box`](crate::geometry::element::mask_reveal_box), in the
///   frame where `pop_mask_layer` applies the clip (the element's parent
///   frame). Never `mask_xf · bounds` as a region — a rotation makes that
///   inexpressible in an axis-aligned `Rect`. The legacy `RevealOutsideBbox`
///   arm computes the identical value with the identical helper, which is
///   what keeps the two paths in pixel agreement.
/// - **The body's alpha is `incoming_alpha`, NOT `incoming_alpha *
///   elem.opacity()`.** The element's own opacity rides the LAYER and is spent
///   once at `pop_isolated_layer`; multiplying it into the body as well is
///   defect D-α's first half, and §6.2's golden exists to pin exactly that.
/// - **The mask artwork's alpha is 1.0.** The mask bracket is itself isolated —
///   fresh transparent surface, alpha context 1.0 (§3.2). Legacy agrees: it
///   resets the scratch context's alpha to 1.0 before drawing the subtree.
/// - **The mask transform** is `elem.transform()` when the mask is linked and
///   `unlink_transform` when it is not — `render.rs::effective_mask_transform`,
///   ported rather than re-derived. It is pushed AFTER the body's own transform
///   has popped, because legacy applies it from the ancestor coordinate system,
///   not on top of the element's.
///
/// ⛔ THIS IS NOT BEHAVIOR-PRESERVING, AND THAT IS RATIFIED, NOT OVERLOOKED.
/// Contract R4 converts only what is behavior-preserving; A6 §6.2 deliberately
/// pins a law the legacy composite violates.
///
/// ⚠️ AND IT IS NOT THE `own²` DEFECT — THAT SENTENCE WAS STALE WHEN IT WAS
/// WRITTEN, AND IS CORRECTED HERE. It read: "HEAD renders a masked element
/// inside an alpha group at `own²` … the ancestors' contribution is discarded".
/// That was D-α, and it was repaired in `canvas/render.rs` on 2026-08-24
/// (commit `c59e5349`) — five days before this comment was
/// authored. Production has rendered `ancestors × own` ever since. The example
/// the claim travelled with (own 0.5 in a 0.5 group) yields 0.25 under BOTH the
/// defect and the law, which is precisely why nobody re-derived it: **the
/// witness offered for the change could not have distinguished it.**
///
/// WHAT ACTUALLY CHANGES, measured in headless Chrome on 2026-08-30
/// (`canvas::render::ph4_conversion_tests`): **which factor is isolated.**
///
/// ```text
///                        the element's own opacity     the ancestor product
///   legacy composite     per-primitive (compounds)     once, on the scratch
///   A6 bracket           once, at the composite        per-primitive (compounds)
/// ```
///
/// The contract pins group alpha as NON-isolated and A6 makes the masked
/// element an ISOLATED layer carrying its own opacity; the legacy composite has
/// both the wrong way round. For a single-primitive body the two agree exactly
/// at `ancestors × own` — they diverge, in BOTH directions, only where the
/// masked element's body overlaps itself.
fn emit_masked_element(
    p: &mut dyn Painter,
    elem: &Element,
    mask: &crate::geometry::element::Mask,
    incoming_alpha: f64,
    vis: Visibility,
) {
    let mask_xf = if mask.linked {
        elem.transform()
    } else {
        mask.unlink_transform.as_ref()
    };
    // The ruled §3.3 contract: bounds AFTER the mask's effective transform,
    // in the frame the clip is applied in. Same helper as legacy's arm.
    let stored = mask.subtree.bounds();
    let (bx, by, bw, bh) = crate::geometry::element::mask_reveal_box(stored, mask.subtree.transform(), mask_xf);
    let law = crate::painter::mask_from_flags(
        mask.clip,
        mask.invert,
        Rect { x: bx, y: by, w: bw, h: bh },
    );

    p.push_isolated_layer(elem.opacity(), blend_mode_at(elem, vis));
    // The body: ancestors ride the paint alpha (this producer FOLDS group
    // alpha rather than emitting `push_group`), the element's own opacity
    // rides the layer above.
    emit_element_body(p, elem, incoming_alpha, vis);

    p.push_mask_layer(law);
    let pushed = mask_xf.is_some();
    if let Some(t) = mask_xf {
        p.push_state(*t);
    }
    // ⛔ `Preview`, NOT `vis`. The mask subtree is not part of the picture -- it
    // is COVERAGE, read for its alpha (or luminance). Outlining it would replace
    // the artwork that defines the mask with a hairline tracing its silhouette,
    // which is a different mask, not a differently-drawn one. `render.rs` draws
    // mask artwork through its own path and never applies the outline style to
    // it either.
    emit_element_with_vis(p, &mask.subtree, 1.0, Visibility::Preview);
    if pushed {
        p.pop_state();
    }
    p.pop_mask_layer();
    // Nothing paints between pop_mask_layer and pop_isolated_layer (§3.2).
    p.pop_isolated_layer();
}

pub fn emit_element(p: &mut dyn Painter, elem: &Element, incoming_alpha: f64) {
    // A top-level element inherits nothing, which is `Preview` -- the same seed
    // `render.rs::draw_element` uses.
    emit_element_with_vis(p, elem, incoming_alpha, Visibility::Preview);
}

/// [`emit_element`] carrying the INHERITED visibility from the ancestor chain.
///
/// ⭐ NODE 2 -- THE DELTA `render.rs` HAD AND THIS SEAM DID NOT. Visibility is
/// not a property of the element alone: `draw_element_scaled` computes
/// `effective = min(ancestor_vis, elem.visibility())`, so a group in outline
/// mode drags every descendant into outline even where the child's own
/// visibility is `Preview`. `emit_element` reads only the element in its hand
/// and therefore could not express that.
///
/// ⛔ THAT GAP IS NAMED IN PRODUCTION, not inferred here.
/// `render.rs::draw_masked_element_through_the_seam`'s condition 1 refuses to
/// convert anything whose `ancestor_vis` is not `Preview`, in as many words:
/// *"the seam has no outline lowering and no invisible cap; both are inherited
/// state this function cannot see from the element alone."* This is that state,
/// made visible.
///
/// `Visibility` orders `Invisible < Outline < Preview`, so `min` gives both
/// rules at once: an invisible cap outranks outline, and outline outranks
/// preview in either direction.
pub fn emit_element_with_vis(
    p: &mut dyn Painter,
    elem: &Element,
    incoming_alpha: f64,
    ancestor_vis: Visibility,
) {
    let vis = ancestor_vis.min(elem.visibility());
    if vis == Visibility::Invisible {
        return;
    }
    // ⛔ THE PRECONDITION IS ENFORCED, NOT ASSUMED, AND THIS IS THE ONE PLACE.
    // This function's contract has always read "assumes `!element_needs_legacy`;
    // a legacy-only element paints nothing" — a caller's duty, dischargeable
    // only while the answer was a constant. It is a question about the BACKEND
    // now, so the function that has the backend in its hand is the one that asks.
    // Every caller, including the group-children loop below, is covered by this
    // single check rather than by a copy of it.
    if element_needs_legacy(elem, Caps::of(&*p)) {
        return;
    }
    // AMENDMENT A6 — an element with an ACTIVE mask is emitted as the element
    // bracket, not as a bare body. See `emit_masked_element` for the derivation.
    if let Some(mask) = active_mask(elem) {
        emit_masked_element(p, elem, mask, incoming_alpha, vis);
        return;
    }
    // A mode blends the element once, as a whole, with what is under it, and an
    // opacity fades it once, as a whole (OPACITY.md, Blending and Fading). One
    // that may paint a place twice (a group, a live copy, a fill under a stroke)
    // is drawn apart, on a layer of its own, and the layer is put down: the
    // ancestors' alpha and its own opacity are spent there, once. One that
    // paints each place once is blended as it lands, which is the same picture
    // without the layer: the NON-isolated `push_group(1.0, mode)`, its opacity
    // folded into the body's alpha.
    let alpha = incoming_alpha * elem.opacity();
    let mode = blend_mode_at(elem, vis);
    if is_drawn_apart(elem, vis) {
        p.push_isolated_layer(alpha, mode);
        emit_element_body(p, elem, 1.0, vis);
        p.pop_isolated_layer();
    } else if mode == BlendMode::Normal {
        emit_element_body(p, elem, alpha, vis);
    } else {
        p.push_group(1.0, mode);
        emit_element_body(p, elem, alpha, vis);
        p.pop_group();
    }
}

/// The element's own paint ops at a GIVEN effective alpha, under its own
/// transform. Split out of [`emit_element`] so the A6 bracket can emit the same
/// body at a DIFFERENT alpha: inside an isolated layer the element's own
/// opacity rides the layer and must not also multiply into the body primitives.
///
/// `eff` is the final paint-alpha base — already multiplied by whatever opacity
/// applies. The split is otherwise behavior-neutral: the unmasked call passes
/// `incoming_alpha * elem.opacity()`, which is exactly what this computed before.
fn emit_element_body(p: &mut dyn Painter, elem: &Element, eff: f64, vis: Visibility) {
    let pushed = elem.transform().is_some();
    if let Some(t) = elem.transform() {
        p.push_state(*t);
    }

    match elem {
        Element::Group(_) | Element::Layer(_) => {
            if let Some(children) = elem.children() {
                // The router is NOT consulted here: `emit_element` asks it, once,
                // for every element including these children. Filtering here as
                // well was redundant by construction — and a mutation pass proved
                // it: replacing this site's capability read with a hardcoded
                // all-yes changed no test, because the check one frame in caught
                // every case. Two guards with the same predicate cannot both be
                // driven, and the undriven one is the one that rots.
                for child in children {
                    // THE INHERITED VISIBILITY TRAVELS WITH THE ALPHA. Both are
                    // ancestor state, and a child that read only its own would
                    // paint a hidden layer or a solid fill under an outlined
                    // group.
                    emit_element_with_vis(p, child, eff, vis);
                }
            }
        }
        // ⭐ OUTLINE MODE -- the node-2 delta, ported from
        // `render.rs::apply_outline_style`. It REPLACES both paints rather than
        // adding one: no fill at all, and a single black 1px butt/miter
        // hairline with no dash over the element's own geometry. Placed after
        // the Group arm so a group still recurses (its children each outline
        // themselves) and before every leaf arm so no leaf can paint its normal
        // fill and stroke.
        // ⭐ THE LIVE TRANSFORM OPERATION (council 2026-10-16, ruling 4). Before
        // the outline arm, like a group: the child outlines itself, under the
        // same mapping its normal drawing gets.
        Element::Live(crate::geometry::live::LiveVariant::Transformed(t)) => {
            emit_transformed(p, t, eff, vis)
        }
        // A live copy draws what its original draws, here: a group's every
        // member in its own paint, a text's letters, an open line open.
        Element::Live(crate::geometry::live::LiveVariant::Reference(r)) => {
            debug_assert!(crate::document::id_index::paint_context_installed(),
                "emit_element: a live copy painted with no paint context installed \
                 (use document::paint::emit_document, or install_paint_context)");
            crate::document::id_index::draw_original(r, |original| emit_element_with_vis(p, original, eff, vis));
        }
        _ if vis == Visibility::Outline => emit_outline_body(p, elem, eff),
        // ⭐ ROW DR: SEGMENTED text takes the tspan walk; flat keeps the single
        // run below. The router has already guaranteed both halves are
        // reachable -- feature-free tspans and a resolvable face.
        // NODE 33: non-flat text the legacy renderer lays out takes the runs
        // path; the rest keeps the single-baseline segmented lowering.
        Element::Text(e) if takes_the_runs(e) => emit_laid_out_runs(p, e, eff),
        Element::Text(e) if !e.render_is_flat() => emit_segmented_text(p, e, eff),
        Element::Text(e) => {
            // A simplified flat FastRun — proves the text op interleaves in
            // z-order (contract: text rides PH1). The production `render.rs`
            // text pipeline stays legacy in PH1 (see `element_needs_legacy`);
            // this lowering is reference-only vocabulary coverage.
            if e.fill.is_some() || e.stroke.is_some() {
                let font = format!("{} {} {}", e.font_style, e.font_weight, e.font_family);
                // An anchored text reaches here only with a real measurer
                // (`text_needs_legacy`); without one the shift stays 0 and the
                // router has already sent the element to legacy.
                let dx = if e.text_anchor.is_empty() { 0.0 } else {
                    crate::text_measure::try_make_measurer(&font, e.font_size)
                        .map_or(0.0, |m| e.anchor_shift(m(&e.content())))
                };
                let spacing = flat_spacing(e).unwrap_or(0.0);
                // ⛔ THE BASELINE, NOT THE BOX TOP: `e.y` is the top of the
                // text box (SVG import subtracts the 0.8-em ascent), and the
                // legacy renderer and the segmented lowering both draw at
                // `e.y + 0.8 x size`. Drawing at `e.y` put every flat text
                // one ascent high (node 15, jas section 397).
                let baseline = e.y + e.font_size * 0.8;
                // ⭐ NODE 19: the scale frame legacy pushes around the whole
                // draw, `translate(x, y) · scale(h, v) · translate(-x, -y)`
                // about the box's top-left. The router admits only readable
                // values, so `None` here means none was set.
                let (h, v, rotate) = text_transform(e).unwrap_or((1.0, 1.0, 0.0));
                let scaled = h != 1.0 || v != 1.0;
                if scaled {
                    p.push_state(super::Transform {
                        a: h, b: 0.0, c: 0.0, d: v, e: e.x - h * e.x, f: e.y - v * e.y,
                    });
                }
                let under = e.text_decoration.split_whitespace().any(|w| w == "underline");
                let strike = e.text_decoration.split_whitespace().any(|w| w == "line-through");
                let deco_span = if (under || strike) && (e.fill.is_some() || e.stroke.is_some()) {
                    crate::text_measure::try_make_measurer(&font, e.font_size).map(|measure| {
                        let x0 = e.x + dx;
                        (x0, x0 + measure(&e.content()), (e.font_size * 0.07).max(1.0))
                    })
                } else {
                    None
                };
                if under && let Some((x0, x1, thick)) = deco_span {
                    emit_text_decoration_bar(p, x0, x1, baseline + e.font_size * 0.12, thick, e.fill.as_ref(), e.stroke.as_ref(), eff);
                }
                if needs_layout(e) {
                    emit_laid_out_text(p, e, &font, eff);
                } else if rotate != 0.0 {
                    // Per-glyph rotation, as legacy draws it: each letter, its marks
                    // with it, in its own `translate(cx, baseline) · rotate(θ)` frame,
                    // the pen advancing by its measured width plus the spacing.
                    // The router admits a rotation only where a real measurer
                    // exists; without one, stop rather than guess an advance.
                    if let Some(measure) = crate::text_measure::try_make_measurer(&font, e.font_size) {
                        let (sin, cos) = rotate.to_radians().sin_cos();
                        let mut cx = e.x + dx;
                        let content = e.content();
                        let base_widths = crate::algorithms::text_layout::letter_widths(&content, &*measure);
                        let spaced_widths = crate::algorithms::text_layout::add_shaped_spacing(&content, base_widths, spacing, &*measure);
                        for (begins, letter) in crate::algorithms::text_layout::shaped_letters(&content, &*measure) {
                            p.push_state(super::Transform { a: cos, b: sin, c: -sin, d: cos, e: cx, f: baseline });
                            emit_text_piece(
                                p,
                                &TextRun::FastRun {
                                    font: font.clone(), size: e.font_size, text: letter.to_string(),
                                    letter_spacing: 0.0, x: 0.0, y: 0.0,
                                },
                                e.fill.as_ref(),
                                e.stroke.as_ref(),
                                eff,
                            );
                            p.pop_state();
                            cx += spaced_widths[begins..begins + letter.chars().count()].iter().sum::<f64>();
                        }
                    }
                } else {
                    let run = TextRun::FastRun {
                        font: font.clone(),
                        size: e.font_size,
                        text: e.content(),
                        // Node 15: the router admits a tracked flat text only
                        // when its spacing reads, so `None` means none was set.
                        letter_spacing: spacing,
                        x: e.x + dx,
                        y: baseline,
                    };
                    emit_text_piece(p, &run, e.fill.as_ref(), e.stroke.as_ref(), eff);
                }
                if strike && let Some((x0, x1, thick)) = deco_span {
                    emit_text_decoration_bar(p, x0, x1, baseline - e.font_size * 0.3, thick, e.fill.as_ref(), e.stroke.as_ref(), eff);
                }
                if scaled {
                    p.pop_state();
                }
            }
        }
        // ⭐ ROW DR capability 2. The router has already guaranteed a
        // single-font, feature-free run with a resolvable face.
        Element::TextPath(tp) => emit_text_on_path(p, tp, eff),
        _ => emit_shape(p, elem, eff),
    }

    if pushed {
        p.pop_state();
    }
}

// ---------------------------------------------------------------------------
// Live geometry (row CV)
// ---------------------------------------------------------------------------

/// The evaluated rings of a live element and the paint to draw them with.
///
/// ⭐ THE FOUR ARMS ARE THE CORE'S OWN CONTRACT, NOT A NATIVE GENERATOR. Each
/// variant's `evaluate_with(precision, resolver, visiting)` is the same call
/// `canvas::render` makes; nothing here evaluates geometry itself, and nothing
/// here bakes a snapshot. A cycle guard is a fresh local per top-level evaluate,
/// exactly as legacy does it.
///
/// ⭐ THE AMBIENT STATE COMES FROM THE INSTALLED PAINT CONTEXT. `canvas::render`
/// has a `precision` parameter threaded down its whole draw stack and a
/// render-scoped index it installs; `emit_element` has neither and cannot grow
/// them without changing a ratified signature every backend and caller shares.
/// Row CV made both ONE install in `document::id_index`, which both walks read
/// -- see [`crate::document::paint::emit_document`] for the native caller that
/// performs it, and the module docs there for why a missing install is silent.
///
/// Each carries its own paint. A live copy is not painted here: it draws what
/// its original draws ([`crate::document::id_index::draw_original`]).
pub(crate) fn live_paint(
    v: &crate::geometry::live::LiveVariant,
) -> (crate::algorithms::boolean::PolygonSet, Option<Fill>, Option<Stroke>) {
    use crate::geometry::live::LiveVariant;
    // Row 202: with nothing installed every reference dangles and this
    // element paints as nothing, with no error. Loud in a debug build.
    debug_assert!(crate::document::id_index::paint_context_installed(),
        "emit_element: a live element painted with no paint context installed \
         (use document::paint::emit_document, or install_paint_context)");
    let precision = crate::document::id_index::installed_precision();
    let resolver = crate::document::id_index::InstalledResolver;
    let mut visiting = crate::geometry::live::VisitSet::new();
    match v {
        LiveVariant::CompoundShape(cs) => (
            cs.evaluate_with(precision, &resolver, &mut visiting),
            cs.fill.clone(),
            cs.stroke.clone(),
        ),
        // A recorded element renders its replayed (derived) geometry, resolved
        // against its inputs (RECORDED_ELEMENTS.md).
        LiveVariant::Recorded(rec) => (
            rec.evaluate_with(precision, &resolver, &mut visiting),
            rec.fill.clone(),
            rec.stroke.clone(),
        ),
        // A generated element renders its concept's evaluated geometry, resolving
        // the concept through the resolver's registry (CONCEPTS.md 3b).
        LiveVariant::Generated(ge) => (
            ge.evaluate_with(precision, &resolver, &mut visiting),
            ge.fill.clone(),
            ge.stroke.clone(),
        ),
        // Reached only by a caller that asks for a REGION (the outline-geometry
        // arm below): `emit_element_body` draws a wrapper through
        // [`emit_transformed`] and a live copy through its original, and never
        // paints these rings. No paint: theirs is their child's, or the
        // original's.
        LiveVariant::Transformed(t) => (t.evaluate_with(precision, &resolver, &mut visiting), None, None),
        LiveVariant::Reference(r) => (r.evaluate_with(precision, &resolver, &mut visiting), None, None),
    }
}

/// The evaluated rings as ONE path -- the legacy trace, which opens a single
/// path and closes each ring into it, so a multi-ring result fills with the
/// non-zero rule as one shape rather than as N overlapping ones.
///
/// A ring of fewer than two points is skipped (it has no edge to trace);
/// `render.rs` skips the same ones with the same test.
pub(crate) fn live_rings_path(rings: &crate::algorithms::boolean::PolygonSet) -> Vec<PathCommand> {
    let mut path = Vec::new();
    for ring in rings {
        if ring.len() < 2 {
            continue;
        }
        path.push(PathCommand::MoveTo { x: ring[0].0, y: ring[0].1 });
        for &(x, y) in &ring[1..] {
            path.push(PathCommand::LineTo { x, y });
        }
        path.push(PathCommand::ClosePath);
    }
    path
}

// ---------------------------------------------------------------------------
// The live transform operation (council 2026-10-16, ruling 4)
// ---------------------------------------------------------------------------

/// Draw a [`TransformedElem`](crate::geometry::live::TransformedElem).
///
/// * **Scale Strokes ON** draws the child UNDER the matrix: the backend
///   strokes in the transformed space, which is "converting the stroke to
///   outlines, then scaling", exactly, for any matrix.
/// * **Scale Strokes OFF** draws the child with every coordinate mapped through
///   the matrix ([`draw_kept`](crate::geometry::transformed::draw_kept)), so the
///   stroke keeps its own width on the mapped geometry ("the stroke should stay
///   1pt", on every edge, under any matrix).
pub(crate) fn emit_transformed(
    p: &mut dyn Painter,
    t: &crate::geometry::live::TransformedElem,
    eff: f64,
    vis: Visibility,
) {
    if t.scale_strokes {
        p.push_state(t.matrix);
        emit_element_with_vis(p, &t.child, eff, vis);
        p.pop_state();
    } else {
        crate::geometry::transformed::draw_kept(t, |child| emit_element_with_vis(p, child, eff, vis));
    }
}

// ---------------------------------------------------------------------------
// A7 — the knockout SHAPE, emitted by the caller (THE SHAPE IS THE CALLER'S)
// ---------------------------------------------------------------------------

/// The decorator a walk emits a knockout child through, between
/// `push_knockout_shape` and `pop_knockout_shape`: the same ops as the child's
/// body, with every brush forced opaque and every alpha forced to 1, so the
/// artwork's raw `A` is the child's SHAPE (A7: "shape = the union of the
/// child's painted geometry under its clips; opacity, brush and stop alpha,
/// and blend do not reduce it").
///
/// * Solid colours and gradient stops keep their RGB and take alpha 1.
/// * `paint_alpha`, group alpha and isolated-layer alpha become 1; every blend
///   becomes Normal (a Multiply leaf's footprint is its geometry, not its
///   colour product).
/// * ⚖️ A MASK DOES NOT REDUCE SHAPE (ratified with A7): a mask bracket and its
///   artwork are dropped, so the masked element's own geometry is its shape.
/// * Clips and transforms pass through unchanged: shape is geometry UNDER its
///   clips.
///
/// One copy, shared by every Painter backend, and visible in every golden: a
/// recording of a knockout walk shows the opaque artwork in full.
pub struct OpaqueShape<'a> {
    inner: &'a mut dyn Painter,
    /// Depth of dropped mask brackets. While > 0, every op is mask artwork and
    /// is swallowed.
    in_mask: usize,
}

impl<'a> OpaqueShape<'a> {
    pub fn new(inner: &'a mut dyn Painter) -> Self {
        Self { inner, in_mask: 0 }
    }

    fn color(c: &Color) -> Color {
        let (r, g, b, _) = c.to_rgba();
        Color::new(r, g, b, 1.0)
    }

    fn stops(stops: &[ColorStop]) -> Vec<ColorStop> {
        stops.iter().map(|s| ColorStop { offset: s.offset, color: Self::color(&s.color) }).collect()
    }

    /// The brush with every alpha it carries forced to 1.
    pub fn brush(b: &Brush) -> Brush {
        match b {
            Brush::Solid(c) => Brush::Solid(Self::color(c)),
            Brush::Linear(g) => Brush::Linear(LinearGradient { stops: Self::stops(&g.stops), ..g.clone() }),
            Brush::Radial(g) => Brush::Radial(RadialGradient { stops: Self::stops(&g.stops), ..g.clone() }),
            Brush::Again(a) => Brush::Again(Box::new(Again { one: Self::brush(&a.one), ..**a })),
        }
    }

    fn live(&self) -> bool {
        self.in_mask == 0
    }
}

impl Painter for OpaqueShape<'_> {
    fn supports(&self, cap: Capability) -> bool {
        self.inner.supports(cap)
    }
    fn fill_path(&mut self, path: &[PathCommand], winding: FillRule, brush: &Brush, _a: f64) {
        if self.live() { self.inner.fill_path(path, winding, &Self::brush(brush), 1.0) }
    }
    fn stroke_path(&mut self, path: &[PathCommand], brush: &Brush, stroke: &StrokeStyle, _a: f64) {
        if self.live() { self.inner.stroke_path(path, &Self::brush(brush), stroke, 1.0) }
    }
    fn fill_rect(&mut self, rect: Rect, brush: &Brush, _a: f64) {
        if self.live() { self.inner.fill_rect(rect, &Self::brush(brush), 1.0) }
    }
    fn stroke_rect(&mut self, rect: Rect, brush: &Brush, stroke: &StrokeStyle, _a: f64) {
        if self.live() { self.inner.stroke_rect(rect, &Self::brush(brush), stroke, 1.0) }
    }
    fn fill_ellipse_arc(&mut self, arc: &EllipseArc, winding: FillRule, brush: &Brush, _a: f64) {
        if self.live() { self.inner.fill_ellipse_arc(arc, winding, &Self::brush(brush), 1.0) }
    }
    fn stroke_ellipse_arc(&mut self, arc: &EllipseArc, brush: &Brush, stroke: &StrokeStyle, align: StrokeAlign, _a: f64) {
        if self.live() { self.inner.stroke_ellipse_arc(arc, &Self::brush(brush), stroke, align, 1.0) }
    }
    fn clip(&mut self, path: &[PathCommand], winding: FillRule) {
        if self.live() { self.inner.clip(path, winding) }
    }
    fn push_state(&mut self, transform: super::Transform) {
        if self.live() { self.inner.push_state(transform) }
    }
    fn pop_state(&mut self) {
        if self.live() { self.inner.pop_state() }
    }
    fn push_group(&mut self, _alpha: f64, _blend: BlendMode) {
        if self.live() { self.inner.push_group(1.0, BlendMode::Normal) }
    }
    fn pop_group(&mut self) {
        if self.live() { self.inner.pop_group() }
    }
    /// ⚖️ A mask does not reduce shape: the bracket and its artwork are dropped.
    fn push_mask_layer(&mut self, _mask: Mask) {
        self.in_mask += 1;
    }
    fn pop_mask_layer(&mut self) {
        self.in_mask = self.in_mask.saturating_sub(1);
    }
    fn push_isolated_layer(&mut self, _alpha: f64, _blend: BlendMode) {
        if self.live() { self.inner.push_isolated_layer(1.0, BlendMode::Normal) }
    }
    fn pop_isolated_layer(&mut self) {
        if self.live() { self.inner.pop_isolated_layer() }
    }
    fn push_knockout_layer(&mut self) {
        if self.live() { self.inner.push_knockout_layer() }
    }
    fn push_knockout_shape(&mut self) {
        if self.live() { self.inner.push_knockout_shape() }
    }
    fn pop_knockout_shape(&mut self) {
        if self.live() { self.inner.pop_knockout_shape() }
    }
    fn pop_knockout_layer(&mut self) {
        if self.live() { self.inner.pop_knockout_layer() }
    }
    fn draw_text_run(&mut self, run: &TextRun, brush: &Brush, _a: f64) {
        if self.live() { self.inner.draw_text_run(run, &Self::brush(brush), 1.0) }
    }
}

// ---------------------------------------------------------------------------
// Outline mode (node 2 delta)
// ---------------------------------------------------------------------------

/// The stroke `render.rs::apply_outline_style` installs, as a `StrokeStyle`.
///
/// Every field is pinned there, and each one MATTERS because outline mode is a
/// REPLACEMENT: `set_line_width(1.0)`, `set_line_cap("butt")`,
/// `set_line_join("miter")`, `set_miter_limit(10.0)`, and — the easiest to
/// forget — `set_line_dash([])`, which DROPS the element's own dash pattern. An
/// outline that inherited the element's dash would render a dashed wireframe
/// for a dashed shape, which is a different picture rather than a missing one.
///
/// ⚠️ THE 1.0 IS IN DEVICE-INDEPENDENT DOCUMENT UNITS, exactly as production
/// writes it, and it is NOT counter-scaled here. `render.rs` counter-scales an
/// element's OWN stroke against the accumulated element transform; outline mode
/// sets its width AFTER that, on the raw context, so a scaled element gets a
/// scaled hairline in production too. Matching that is the point — a "fix" here
/// would be a divergence from the reference renderer, not an improvement.
fn outline_stroke_style() -> StrokeStyle {
    StrokeStyle {
        width: 1.0,
        cap: crate::painter::LineCap::Butt,
        join: crate::painter::LineJoin::Miter,
        miter: 10.0,
        dash: Vec::new(),
        dash_offset: 0.0,
    }
}

/// One black hairline over `elem`'s own geometry, and NEITHER of its paints.
///
/// ⛔ THE SHAPE IS THE ELEMENT'S, THE PAINT IS NOT. Outline mode asks "where is
/// this element" and answers in a fixed style; it must therefore reach the same
/// geometry the normal arms do (rounded corners, ellipse arcs, winding-free
/// polylines) while ignoring fill, fill gradient, stroke colour, stroke width,
/// stroke opacity, dash and alignment.
///
/// `Text` / `TextPath` fall through silently, and that is not a gap left open
/// here: [`element_needs_legacy`] still routes both to legacy (text needs
/// shaping this seam has no vocabulary for), so this arm is unreachable for
/// them. Painting a bounding box instead would invent a picture production does
/// not draw.
///
/// ⭐ `Live` USED TO BE IN THAT SENTENCE, AND ROW CV TOOK IT OUT. The
/// justification was the router, and the router no longer routes it away -- so
/// a fall-through would now be a real hole, not an unreachable arm: an outlined
/// group holding a live child would drop the child rather than wireframe it.
/// `render.rs`'s Live arm branches on `outline` like every other arm does.
pub(crate) fn emit_outline_body(p: &mut dyn Painter, elem: &Element, eff: f64) {
    let brush = Brush::Solid(Color::rgb(0.0, 0.0, 0.0));
    let style = outline_stroke_style();
    match elem {
        Element::Line(e) => p.stroke_path(
            &[
                PathCommand::MoveTo { x: e.x1, y: e.y1 },
                PathCommand::LineTo { x: e.x2, y: e.y2 },
            ],
            &brush,
            &style,
            eff,
        ),
        Element::Rect(e) => {
            if e.rx > 0.0 || e.ry > 0.0 {
                let path = rounded_rect_path(e.x, e.y, e.width, e.height, e.rx, e.ry);
                p.stroke_path(&path, &brush, &style, eff);
            } else {
                let rect = Rect { x: e.x, y: e.y, w: e.width, h: e.height };
                // `stroke_rect`, not the path form: outline is always CENTER
                // aligned (it has no alignment of its own to honour), which is
                // the one case the normal Rect arm also lowers this way.
                p.stroke_rect(rect, &brush, &style, eff);
            }
        }
        Element::Ellipse(e) => {
            let arc = EllipseArc::ellipse(e.cx, e.cy, e.rx, e.ry);
            // Outline mode has no alignment of its own to honour -- see the
            // Rect arm just above, which says the same thing.
            p.stroke_ellipse_arc(&arc, &brush, &style, StrokeAlign::Center, eff);
        }
        Element::Polyline(e) => {
            if !e.points.is_empty() {
                p.stroke_path(&poly_path(&e.points, false), &brush, &style, eff);
            }
        }
        Element::Polygon(e) => {
            if !e.points.is_empty() {
                p.stroke_path(&poly_path(&e.points, true), &brush, &style, eff);
            }
        }
        // The element's own path commands, NOT an outline of its stroke: a
        // variable-width or brushed path outlines as its SPINE in production
        // too, because `apply_outline_style` runs before the width machinery.
        Element::Path(e) => p.stroke_path(&e.d, &brush, &style, eff),
        // Groups recurse in `emit_element_body` and never reach here.
        Element::Group(_) | Element::Layer(_) => {}
        // ⭐ ROW CV. The hairline traces the EVALUATED rings -- outline mode asks
        // "where is this element", and for a live element the answer is its
        // output, not its operands and not its bounds. Legacy reaches the same
        // picture from the other side: under `outline` its Live arm calls
        // `apply_outline_style` INSTEAD of the fill/stroke pair, leaves
        // `stroke_align` at its `Center` initialiser, and strokes the same
        // traced path. The element's own paint is dropped entirely, which is
        // why nothing here reads `live_paint`'s second and third members.
        Element::Live(v) => {
            let (rings, _, _) = live_paint(v);
            let path = live_rings_path(&rings);
            if !path.is_empty() {
                p.stroke_path(&path, &brush, &style, eff);
            }
        }
        Element::Text(_) | Element::TextPath(_) => {}
    }
}

// ---------------------------------------------------------------------------
// Paint helpers
// ---------------------------------------------------------------------------

/// Emit a fill of `path` when the element has a fill paint.
fn emit_fill_path(
    p: &mut dyn Painter,
    path: &[PathCommand],
    winding: FillRule,
    fill: Option<&Fill>,
    grad: Option<&Gradient>,
    bbox: (f64, f64, f64, f64),
    eff: f64,
) {
    if let Some((ink, op)) = fill_paint(fill, grad, bbox) {
        fill_in(p, path, winding, &ink, eff * op);
    }
}

/// One shape in its own paint, in the space the caller has set up, at the alpha
/// `eff`: its fill, then its stroke. Every painter draws a shape here, the web's
/// canvas walk too.
///
/// A live shape is its evaluated output, filled and stroked with its own paint
/// ([`live_paint`]): nothing at all where that is empty (a dangling reference,
/// an unknown concept, a cycle). Its rings are the algorithm layer's, which
/// declares them even-odd (BOOLEAN.md, clause 4).
pub(crate) fn emit_shape(p: &mut dyn Painter, elem: &Element, eff: f64) {
    let (fill, fill_gradient) = (elem.fill(), elem.fill_gradient());
    let closed = |path: Vec<PathCommand>| (path, FillRule::NonZero, &[][..], false);
    let (path, rule, widths, arrows): (Vec<PathCommand>, FillRule, &[StrokeWidthPoint], bool) = match elem {
        Element::Line(e) => (
            vec![PathCommand::MoveTo { x: e.x1, y: e.y1 }, PathCommand::LineTo { x: e.x2, y: e.y2 }],
            FillRule::NonZero, &e.width_points[..], true),
        Element::Rect(e) => closed(rect_geometry_path(e)),
        Element::Ellipse(e) => closed(ellipse_path(e)),
        Element::Polyline(e) if !e.points.is_empty() => (poly_path(&e.points, false), FillRule::NonZero, &[][..], true),
        Element::Polygon(e) if !e.points.is_empty() => closed(poly_path(&e.points, true)),
        Element::Path(e) => (e.d.clone(), e.fill_rule, &e.width_points[..], true),
        Element::Live(v) => {
            let (rings, fill, stroke) = live_paint(v);
            let (path, rule) = (live_rings_path(&rings), crate::algorithms::boolean::RESULT_FILL_RULE.into());
            if !path.is_empty() {
                emit_fill_path(p, &path, rule, fill.as_ref(), None, (0.0, 0.0, 0.0, 0.0), eff);
                if let Some(s) = &stroke {
                    emit_stroke(p, &path, &Stroked { stroke: s, brush: Brush::Solid(s.color), rule, widths: &[], arrows: false, paper: Color::WHITE }, eff);
                }
            }
            return;
        }
        _ => return,
    };
    let bbox = gradient_bbox(elem);
    // A plain box and an ellipse are drawn as what they are.
    match elem {
        Element::Line(_) => {}
        Element::Rect(e) if e.rx <= 0.0 && e.ry <= 0.0 => match fill_paint(fill, fill_gradient, bbox) {
            Some((Ink { brush, frame: None }, op)) => p.fill_rect(Rect { x: e.x, y: e.y, w: e.width, h: e.height }, &brush, eff * op),
            Some((ink, op)) => fill_in(p, &path, rule, &ink, eff * op),
            None => {}
        },
        Element::Ellipse(e) => match fill_paint(fill, fill_gradient, bbox) {
            Some((Ink { brush, frame: None }, op)) => p.fill_ellipse_arc(&EllipseArc::ellipse(e.cx, e.cy, e.rx, e.ry), FillRule::NonZero, &brush, eff * op),
            Some((ink, op)) => fill_in(p, &path, rule, &ink, eff * op),
            None => {}
        },
        _ => emit_fill_path(p, &path, rule, fill, fill_gradient, bbox, eff),
    }
    let Some(s) = elem.stroke() else { return };
    if let Element::Path(e) = elem {
        if e.stroke_brush.as_deref().is_some_and(|slug| emit_brushed(p, e, s, slug, bbox, eff)) {
            return;
        }
    }
    let ink = stroke_ink(s, elem.stroke_gradient(), bbox, &|| reach_box(elem));
    // The inside of a hollow arrowhead hides the line under it. In a mask what
    // hides is black, so there the white goes on the page first.
    let paper = if ink.frame.is_some() { Color::BLACK } else { Color::WHITE };
    if ink.frame.is_some() && arrows {
        for head in arrowheads::heads(&path, s).iter().filter(|h| !h.filled) {
            p.fill_path(&head.path, FillRule::NonZero, &Brush::Solid(Color::WHITE), eff * s.opacity);
        }
    }
    ink_over(p, &ink, || reach(elem), |p, brush| match elem {
        Element::Rect(e) if e.rx <= 0.0 && e.ry <= 0.0 && s.align == StrokeAlign::Center && !has_aligned_dashes(s) => {
            p.stroke_rect(Rect { x: e.x, y: e.y, w: e.width, h: e.height }, brush, &stroke_style(s, s.width), eff * s.opacity);
        }
        Element::Ellipse(e) if !has_aligned_dashes(s) => {
            p.stroke_ellipse_arc(&EllipseArc::ellipse(e.cx, e.cy, e.rx, e.ry), brush, &stroke_style(s, s.width), s.align, eff * s.opacity);
        }
        _ => emit_stroke(p, &path, &Stroked { stroke: s, brush: brush.clone(), rule, widths, arrows, paper }, eff),
    });
}

/// What a shape is painted with: a brush, and the frame it is laid out in where
/// that is not the shape's own. Only an oval has one: the Painter's radial is a
/// circle, which the frame turns into the oval (GRADIENT.md, *How it is drawn*).
#[derive(Debug, Clone, PartialEq)]
struct Ink {
    brush: Brush,
    frame: Option<super::Transform>,
}

impl From<Brush> for Ink {
    fn from(brush: Brush) -> Self {
        Ink { brush, frame: None }
    }
}

/// Fill `path` with `ink`. Under an oval's frame the path is taken back through
/// it, so that its edge is where it was and the circle's gradient is the oval's.
fn fill_in(p: &mut dyn Painter, path: &[PathCommand], rule: FillRule, ink: &Ink, alpha: f64) {
    match ink.frame.and_then(|m| Some((m, m.inverse()?))) {
        None => p.fill_path(path, rule, &ink.brush, alpha),
        Some((m, back)) => {
            p.push_state(m);
            p.fill_path(&crate::geometry::transformed::map_path_commands(path, &back), rule, &ink.brush, alpha);
            p.pop_state();
        }
    }
}

/// Draw with `ink` what `draw` draws with a brush. A stroke under an oval's
/// frame would be wide one way and thin the other, so there the gradient is
/// laid over all that the drawing can `reach`, and the drawing, in white, is
/// its mask.
fn ink_over(p: &mut dyn Painter, ink: &Ink, reach: impl Fn() -> Vec<PathCommand>, draw: impl Fn(&mut dyn Painter, &Brush)) {
    let Some((m, back)) = ink.frame.and_then(|m| Some((m, m.inverse()?))) else { return draw(p, &ink.brush) };
    p.push_isolated_layer(1.0, crate::geometry::element::BlendMode::Normal);
    p.push_state(m);
    p.fill_path(&crate::geometry::transformed::map_path_commands(&reach(), &back), FillRule::NonZero, &ink.brush, 1.0);
    p.pop_state();
    p.push_mask_layer(super::Mask::LuminanceClipIn);
    draw(p, &Brush::Solid(Color::WHITE));
    p.pop_mask_layer();
    p.pop_isolated_layer();
}

/// A box that holds all that `elem` paints before its own transform.
fn reach_box(elem: &Element) -> (f64, f64, f64, f64) {
    let mut own = elem.clone();
    own.common_mut().transform = None;
    match crate::geometry::element::painted_box(&own) {
        Some((x, y, w, h)) => (x - 1.0, y - 1.0, w + 2.0, h + 2.0),
        None => (-1e6, -1e6, 2e6, 2e6),
    }
}

/// That box as a path.
fn reach(elem: &Element) -> Vec<PathCommand> {
    let (x, y, w, h) = reach_box(elem);
    rounded_rect_path(x, y, w, h, 0.0, 0.0)
}

/// A stroke, and what its shape says about how it is drawn.
struct Stroked<'a> {
    stroke: &'a Stroke,
    /// Its gradient, or its colour.
    brush: Brush,
    /// What is inside the shape, for a stroke on one side of its path.
    rule: FillRule,
    /// Its width profile; empty for one width all along.
    widths: &'a [StrokeWidthPoint],
    /// Whether the shape has ends for arrowheads to stand at.
    arrows: bool,
    /// What the inside of a hollow arrowhead is painted with.
    paper: Color,
}

/// Whether the dashes are laid out from corner to corner (DASH_ALIGN.md), so
/// that the painter is given each as a line of its own.
fn has_aligned_dashes(s: &Stroke) -> bool {
    s.dash_align_anchors && !s.dash_array().is_empty()
}

/// A stroke along `path` (STROKE.md, How a stroke is drawn): cut short where an
/// arrowhead takes over, then one line, or a line for each aligned dash, or the
/// outline of its width profile; then the arrowheads, in its colour.
fn emit_stroke(p: &mut dyn Painter, path: &[PathCommand], look: &Stroked, eff: f64) {
    let (s, alpha) = (look.stroke, eff * look.stroke.opacity);
    let (start, end) = if look.arrows { arrowheads::setbacks(s) } else { (0.0, 0.0) };
    let cut = (start > 0.0 || end > 0.0).then(|| crate::algorithms::arrow_trim::trim_path(path, start, end));
    let drawn = cut.as_deref().unwrap_or(path);
    let align = s.on(is_closed_path(path));
    let width = if align == StrokeAlign::Center { s.width } else { s.width * 2.0 };
    // The head covers the end that was cut for it, which is square: what a cap would draw
    // past the cut is kept out. Every other end, and every dash, has its cap.
    let widest = if look.widths.is_empty() { width } else { look.widths.iter().fold(0.0, |w: f64, p| w.max(2.0 * p.width_left).max(2.0 * p.width_right)) };
    let past = cut.as_deref().filter(|_| s.linecap != super::LineCap::Butt).and_then(|cut| crate::algorithms::arrow_trim::past_ends(cut, widest));
    if let Some([before, after]) = &past {
        p.push_state(super::Transform::IDENTITY);
        for (_, end) in [(start, before), (end, after)].iter().filter(|(back, _)| *back > 0.0) {
            p.clip(&[end.as_slice(), &huge_rect_path()].concat(), FillRule::EvenOdd);
        }
    }
    if !look.widths.is_empty() {
        use crate::algorithms::offset_path::{flatten_outline, variable_width_outline_line, variable_width_outlines, CAP_ARC_STEPS};
        let cap = s.linecap;
        let outlines = match *drawn {
            [PathCommand::MoveTo { x: x1, y: y1 }, PathCommand::LineTo { x: x2, y: y2 }] => vec![variable_width_outline_line(x1, y1, x2, y2, look.widths, cap)],
            _ => variable_width_outlines(drawn, look.widths, cap),
        };
        // One fill for all the pieces: a faded stroke is no darker where two cross.
        let polygons = outlines.iter().map(|o| flatten_outline(o, CAP_ARC_STEPS)).filter(|points| points.len() > 2);
        let area: Vec<PathCommand> = polygons.flat_map(|points| poly_path(&points, true)).collect();
        if !area.is_empty() {
            p.fill_path(&area, FillRule::NonZero, &look.brush, alpha);
        }
    } else {
        let dashes;
        let lines = if has_aligned_dashes(s) {
            dashes = crate::algorithms::dash_renderer::expand_dashed_stroke(drawn, s.dash_array(), true).concat();
            &dashes
        } else {
            drawn
        };
        if lines.is_empty() {
            // The heads take up the whole path.
        } else if align == StrokeAlign::Center {
            p.stroke_path(lines, &look.brush, &stroke_style(s, width), alpha);
        } else {
            // On one side: twice as wide, and the other side clipped away
            // (contract A5: the caller builds the region, a huge box less the
            // shape for the outside).
            p.push_state(super::Transform::IDENTITY);
            if align == StrokeAlign::Inside {
                p.clip(path, look.rule);
            } else {
                p.clip(&[path, &huge_rect_path()].concat(), FillRule::EvenOdd);
            }
            p.stroke_path(lines, &look.brush, &stroke_style(s, width), alpha);
            p.pop_state();
        }
    }
    if past.is_some() {
        p.pop_state();
    }
    if look.arrows {
        for head in arrowheads::heads(path, s) {
            if head.filled {
                p.fill_path(&head.path, FillRule::NonZero, &look.brush, alpha);
            } else {
                p.fill_path(&head.path, FillRule::NonZero, &Brush::Solid(look.paper), alpha);
                p.stroke_path(&head.path, &look.brush, &outline_stroke_style(), alpha);
            }
        }
    }
}

/// The stroke `s` of `e` as the brush `slug` draws it (BRUSHES.md, Stroke styling
/// interaction). False, and nothing drawn, where no library has that brush.
fn emit_brushed(p: &mut dyn Painter, e: &PathElem, s: &Stroke, slug: &str, bbox: (f64, f64, f64, f64), eff: f64) -> bool {
    use crate::algorithms::{art_along_path::art_along_path, brush_json::*, bristle_stroke::bristle_stroke,
                            calligraphic_outline::calligraphic_outline, pattern_along_path::pattern_along_path};
    let Some(master) = lookup_brush(slug) else { return false };
    let brush = effective_brush(&master, e.stroke_brush_overrides.as_deref());
    let Stroke { color, width, opacity, .. } = *s;
    let grad = e.stroke_gradient.as_deref().and_then(|g| resolve_gradient(g, bbox, &|| reach_box(&Element::Path(e.clone()))));
    let over = || reach(&Element::Path(e.clone()));
    // A brush runs over each piece of the path.
    let pieces = path_pieces(&e.d);
    let shapes: Vec<Vec<PathCommand>> = if let Some(b) = calligraphic_from_json(&brush) {
        // One fill for all the pieces: a faded stroke is no darker where two cross.
        vec![pieces.iter().flat_map(|piece| polygon_path(&calligraphic_outline(piece, &b))).collect()]
    } else if let Some(b) = art_from_json(&brush, width) {
        pieces.iter().flat_map(|piece| art_along_path(piece, &b)).map(|polygon| polygon_path(&polygon)).collect()
    } else if let Some(b) = pattern_from_json(&brush, width) {
        pieces.iter().flat_map(|piece| pattern_along_path(piece, &b)).map(|polygon| polygon_path(&polygon)).collect()
    } else if let Some(b) = bristle_from_json(&brush, width) {
        // Bristles build up where they cross, at the brush's own opacity.
        let (ink, bristle_alpha) = match grad {
            Some(g) => (g, eff * b.alpha()),
            None => (Brush::Solid(color.with_alpha(b.alpha())).into(), eff),
        };
        let style = StrokeStyle { width: b.line_width(), cap: super::LineCap::Round, ..outline_stroke_style() };
        let lines: Vec<_> = pieces.iter().flat_map(|piece| bristle_stroke(piece, &b)).filter(|l| l.len() > 1).map(|l| poly_path(&l, false)).collect();
        ink_over(p, &ink, over, |p, brush| for line in &lines {
            p.stroke_path(line, brush, &style, bristle_alpha);
        });
        return true;
    } else {
        return false;
    };
    let ink = grad.unwrap_or(Brush::Solid(color).into());
    ink_over(p, &ink, over, |p, brush| for shape in shapes.iter().filter(|shape| !shape.is_empty()) {
        p.fill_path(shape, FillRule::NonZero, brush, eff * opacity);
    });
    true
}

/// The closed path round `points`, or nothing where they hold no area.
fn polygon_path(points: &[(f64, f64)]) -> Vec<PathCommand> {
    if points.len() > 2 { poly_path(points, true) } else { Vec::new() }
}

/// Resolve the fill paint: `(brush, paint_op)` or `None` when the element has
/// no fill. Mirrors `render.rs::apply_fill`'s decision order (gradient first,
/// then solid).
fn fill_paint(
    fill: Option<&Fill>,
    grad: Option<&Gradient>,
    bbox: (f64, f64, f64, f64),
) -> Option<(Ink, f64)> {
    if let Some(g) = grad {
        // A fill paints inside the box that its gradient is laid out on.
        if let Some(ink) = resolve_gradient(g, bbox, &|| bbox) {
            return Some((ink, fill.map(|f| f.opacity).unwrap_or(1.0)));
        }
    }
    fill.map(|f| (Brush::Solid(f.color).into(), f.opacity))
}

/// Resolve the stroke brush: the stroke gradient (if renderable) else the
/// solid stroke color. Mirrors `render.rs::apply_stroke_with_gradient`.
///
/// RP1: `bbox` is the GEOMETRY box the legacy arm resolves the gradient on
/// (Rect passes `(x,y,w,h)`; Path passes `elem.bounds()`) — NOT blindly
/// `Element::bounds()`, which inflates by half the stroke width and would land
/// a gradient STROKE on the wrong endpoints. The caller supplies it.
fn stroke_ink(s: &Stroke, grad: Option<&Gradient>, bbox: (f64, f64, f64, f64), seen: &dyn Fn() -> (f64, f64, f64, f64)) -> Ink {
    grad.and_then(|g| resolve_gradient(g, bbox, seen)).unwrap_or_else(|| Brush::Solid(s.color).into())
}

/// The typed stroke style at a given width (width already includes any 2×
/// inside/outside factor and the element-transform counter-scale).
fn stroke_style(s: &Stroke, width: f64) -> StrokeStyle {
    StrokeStyle {
        width,
        cap: s.linecap,
        join: s.linejoin,
        miter: s.miter_limit,
        // Anchor-aligned dashing clears the platform dash (the dasher expands
        // to solid sub-paths); otherwise carry the pattern.
        dash: if s.dash_align_anchors {
            Vec::new()
        } else {
            s.dash_array().to_vec()
        },
        dash_offset: if s.dash_align_anchors {
            0.0
        } else {
            s.dash_offset
        },
    }
}

/// Build a `LinearGradient`/`RadialGradient` brush with endpoints resolved from
/// the element bbox + angle/aspect at BUILD time (contract R3: the Painter
/// never sees `angle`/`aspect_ratio`). Ports `render.rs::make_canvas_gradient`.
/// `None` for a freeform gradient, which nothing draws yet, or fewer than two
/// stops: the shape is in the colour under it. `seen` is the box that is
/// painted, asked for only by a gradient that repeats or reflects over it.
fn resolve_gradient(g: &Gradient, bbox: (f64, f64, f64, f64), seen: &dyn Fn() -> (f64, f64, f64, f64)) -> Option<Ink> {
    if g.stops.len() < 2 {
        return None;
    }
    let stops: Vec<ColorStop> = g
        .stops
        .iter()
        .map(|stop| {
            let color = if stop.opacity == 100.0 {
                stop.color
            } else {
                stop.color.with_alpha(stop.opacity / 100.0)
            };
            ColorStop { offset: stop.location / 100.0, color }
        })
        .collect();
    let (bx, by, bw, bh) = bbox;
    let over = |brush: Brush, back: Option<super::Transform>| {
        if g.spread_method == crate::geometry::element::SpreadMethod::Pad {
            return brush;
        }
        let (x, y, w, h) = seen();
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| back.map_or((x, y), |m| m.apply_point(x, y)));
        crate::algorithms::gradient_spread::said_again(brush, g.spread_method, &corners)
    };
    match g.gtype {
        GradientType::Linear => {
            let cx = bx + bw / 2.0;
            let cy = by + bh / 2.0;
            let rad = g.angle.to_radians();
            let half_diag = (bw * bw + bh * bh).sqrt() / 2.0;
            let dx = rad.cos() * half_diag;
            let dy = -rad.sin() * half_diag; // canvas y is down
            let line = LinearGradient { x0: cx - dx, y0: cy - dy, x1: cx + dx, y1: cy + dy, stops };
            Some(over(Brush::Linear(line), None).into())
        }
        GradientType::Radial => {
            let place = g.place_on(bbox);
            // An oval is a circle on the origin of its own frame.
            let frame = place.frame().filter(|m| m.inverse().is_some());
            let back = frame.and_then(|m| m.inverse());
            let (center, focus) = match back {
                Some(back) => ((0.0, 0.0), back.apply_point(place.focus.0, place.focus.1)),
                None => (place.center, place.focus),
            };
            let brush = Brush::Radial(RadialGradient { x0: focus.0, y0: focus.1, r0: 0.0, x1: center.0, y1: center.1, r1: place.first, stops });
            Some(Ink { brush: over(brush, back), frame })
        }
        GradientType::Freeform => None,
    }
}

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

/// The circle/ellipse Bézier constant, `4/3 · (√2 − 1)`: the value that makes a
/// cubic meet a quarter-arc at both ends with matching tangents.
pub(crate) const ELLIPSE_KAPPA: f64 = 0.5522847498307933;

/// A rect's outline as the path this renderer strokes for it (corner radii
/// included), for a caller that must map it (Release Transform, OFF).
pub(crate) fn rect_geometry_path(e: &RectElem) -> Vec<PathCommand> {
    rounded_rect_path(e.x, e.y, e.width, e.height, e.rx, e.ry)
}

/// An ellipse's outline from its right end, one curve to a quarter: for what
/// follows it piece by piece. The shape itself is drawn as an ellipse.
fn ellipse_path(e: &EllipseElem) -> Vec<PathCommand> {
    let (kx, ky) = (e.rx * ELLIPSE_KAPPA, e.ry * ELLIPSE_KAPPA);
    let curve = |x1, y1, x2, y2, x, y| PathCommand::CurveTo { x1, y1, x2, y2, x, y };
    let (left, right, top, bottom) = (e.cx - e.rx, e.cx + e.rx, e.cy - e.ry, e.cy + e.ry);
    vec![
        PathCommand::MoveTo { x: right, y: e.cy },
        curve(right, e.cy + ky, e.cx + kx, bottom, e.cx, bottom),
        curve(e.cx - kx, bottom, left, e.cy + ky, left, e.cy),
        curve(left, e.cy - ky, e.cx - kx, top, e.cx, top),
        curve(e.cx + kx, top, right, e.cy - ky, right, e.cy),
        PathCommand::ClosePath,
    ]
}

fn rounded_rect_path(x: f64, y: f64, w: f64, h: f64, rx_in: f64, ry_in: f64) -> Vec<PathCommand> {
    if rx_in <= 0.0 && ry_in <= 0.0 {
        return vec![
            PathCommand::MoveTo { x, y },
            PathCommand::LineTo { x: x + w, y },
            PathCommand::LineTo { x: x + w, y: y + h },
            PathCommand::LineTo { x, y: y + h },
            PathCommand::ClosePath,
        ];
    }
    let rx = rx_in.max(0.0).min(w / 2.0);
    let ry = ry_in.max(0.0).min(h / 2.0);
    // Each corner a quarter of an ellipse, one cubic as the ellipse's own quarters
    // are (row 591): a quadratic fell 6 % of the radius inside it, where the Mac and
    // Chrome draw the ellipse.
    let (kx, ky) = (rx * ELLIPSE_KAPPA, ry * ELLIPSE_KAPPA);
    vec![
        PathCommand::MoveTo { x: x + rx, y },
        PathCommand::LineTo { x: x + w - rx, y },
        PathCommand::CurveTo { x1: x + w - rx + kx, y1: y, x2: x + w, y2: y + ry - ky, x: x + w, y: y + ry },
        PathCommand::LineTo { x: x + w, y: y + h - ry },
        PathCommand::CurveTo { x1: x + w, y1: y + h - ry + ky, x2: x + w - rx + kx, y2: y + h, x: x + w - rx, y: y + h },
        PathCommand::LineTo { x: x + rx, y: y + h },
        PathCommand::CurveTo { x1: x + rx - kx, y1: y + h, x2: x, y2: y + h - ry + ky, x, y: y + h - ry },
        PathCommand::LineTo { x, y: y + ry },
        PathCommand::CurveTo { x1: x, y1: y + ry - ky, x2: x + rx - kx, y2: y, x: x + rx, y },
        PathCommand::ClosePath,
    ]
}

fn poly_path(points: &[(f64, f64)], close: bool) -> Vec<PathCommand> {
    let mut cmds = Vec::with_capacity(points.len() + 2);
    cmds.push(PathCommand::MoveTo { x: points[0].0, y: points[0].1 });
    for &(x, y) in &points[1..] {
        cmds.push(PathCommand::LineTo { x, y });
    }
    if close {
        cmds.push(PathCommand::ClosePath);
    }
    cmds
}

fn poly_bbox(pts: &[(f64, f64)]) -> (f64, f64, f64, f64) {
    if pts.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let (mut x_min, mut y_min) = pts[0];
    let (mut x_max, mut y_max) = pts[0];
    for &(x, y) in &pts[1..] {
        if x < x_min {
            x_min = x;
        }
        if x > x_max {
            x_max = x;
        }
        if y < y_min {
            y_min = y;
        }
        if y > y_max {
            y_max = y;
        }
    }
    (x_min, y_min, x_max - x_min, y_max - y_min)
}

/// The element bbox as `(x, y, w, h)` (already a 4-tuple `Bounds`).
fn tuple_bounds(elem: &Element) -> (f64, f64, f64, f64) {
    elem.bounds()
}

/// The box each element kind resolves its gradients on, stated ONCE so the
/// painter and the SVG importer (I1b-2, which maps a file's gradient onto this
/// same box) cannot disagree. Rect and Ellipse use their raw geometry and the
/// poly kinds their raw points; Line and Path use `bounds()`, which inflates
/// by the stroke (the legacy Path arm's box, RP1). Every other kind has no
/// gradient and gets `bounds()`.
pub(crate) fn gradient_bbox(elem: &Element) -> (f64, f64, f64, f64) {
    match elem {
        Element::Rect(e) => (e.x, e.y, e.width, e.height),
        Element::Ellipse(e) => (e.cx - e.rx, e.cy - e.ry, e.rx * 2.0, e.ry * 2.0),
        Element::Polyline(e) => poly_bbox(&e.points),
        Element::Polygon(e) => poly_bbox(&e.points),
        _ => tuple_bounds(elem),
    }
}

/// The `(-1e6,-1e6) 2e6×2e6` rectangle `stroke_aligned` adds for the outside
/// even-odd clip trick, as path commands.
pub(crate) fn huge_rect_path() -> [PathCommand; 5] {
    [
        PathCommand::MoveTo { x: -1e6, y: -1e6 },
        PathCommand::LineTo { x: 1e6, y: -1e6 },
        PathCommand::LineTo { x: 1e6, y: 1e6 },
        PathCommand::LineTo { x: -1e6, y: 1e6 },
        PathCommand::ClosePath,
    ]
}

/// A letter whose spacing no reader can read: what no painter of this seam
/// draws, on any backend, for the tests of who is asked and what is refused.
#[cfg(test)]
pub(crate) fn unpaintable_text() -> Element {
    let doc = crate::geometry::svg::svg_to_document(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><g><text x=\"2\" y=\"8\" font-size=\"8\" fill=\"rgb(0,0,0)\">a</text></g></svg>");
    let mut text = doc.get_element(&vec![0, 0]).expect("the letter").clone();
    if let Element::Text(t) = &mut text { t.letter_spacing = "wide".into(); }
    text
}

#[cfg(test)]
mod tests;
