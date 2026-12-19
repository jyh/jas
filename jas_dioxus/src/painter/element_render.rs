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
//! 2. **The capability router** [`element_needs_legacy`] — which takes the
//!    BACKEND's answers, not only the element — and the byte-identical
//!    leaf-paint helper [`line_painter_inputs`] — the PH3 production slice.
//!    `render.rs` routes an element that needs a PH3 feature (type-on-path /
//!    placed-glyph text, freeform gradient) to the legacy raw-`ctx` path
//!    unchanged. ⚖️ AN OPACITY MASK IS NO LONGER IN THAT LIST: since PH4 a
//!    masked element whose WHOLE SUBTREE converts takes the A6 bracket in
//!    production too — see [`subtree_needs_legacy`], which is the router
//!    production asks and which this shallow one is not a substitute for. The
//!    one PH1 leaf paint that is proven
//!    byte-identical to `render.rs` today — a plain center-aligned, solid,
//!    arrowless [`Line`](Element::Line) — routes through a
//!    [`Canvas2dPainter`](super::canvas2d::Canvas2dPainter). See
//!    `line_painter_inputs` for the exact equivalence argument.
//!
//! EXCLUDED, AND FOR THREE DIFFERENT REASONS — the distinction matters because
//! only one of them can ever change by itself:
//! - **opacity masks** — NO LONGER EXCLUDED CATEGORICALLY (council 08/29, row
//!   (e) = option (b)). A masked element takes the A6 element bracket on a
//!   backend that answers yes to both halves, and stays legacy on one that does
//!   not. That is a BACKEND question now, asked through
//!   [`Painter::supports`](super::Painter::supports).
//! - **type-on-path / placed-glyph text** (PH3) — net-new shaping work that
//!   exists in no backend, so there is deliberately no capability for it.
//! - **freeform gradients** — a build-time lowering concern the seam never
//!   carries (contract A5); no backend answer unlocks it either.

use crate::geometry::element::{
    Arrowhead, Color, Element, EllipseElem, Fill, FillRule, Gradient, GradientType,
    LineElem, PathCommand, PathElem, PolygonElem, PolylineElem, RectElem, Stroke, StrokeAlign,
    Visibility,
    blend_mode_at, is_drawn_apart, may_paint_a_place_twice,
};

use super::capability::{Capability, Caps};
use super::{
    BlendMode, Brush, ColorStop, EllipseArc, LinearGradient, Mask, Painter, RadialGradient, Rect, StrokeStyle,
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
/// - **not backend questions, and there is no capability for them** — a
///   freeform gradient is a build-time lowering concern that never crosses the
///   seam (contract A5); text/type-on-path is PH3 net-new shaping work; the
///   `*_painter_inputs` mirrors below are properties of the two-paint seam
///   itself. No backend answer unlocks any of these, and inventing a capability
///   for them would ask backends a question they cannot answer.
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
    // Freeform gradient on fill or stroke (never crosses the seam).
    if elem
        .fill_gradient()
        .map(|g| g.gtype == GradientType::Freeform)
        .unwrap_or(false)
    {
        return true;
    }
    if elem
        .stroke_gradient()
        .map(|g| g.gtype == GradientType::Freeform)
        .unwrap_or(false)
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
    // PH2 production-routing mirror: an element whose `*_painter_inputs` would
    // return `None` (a capability the two-paint seam can't reproduce) stays on
    // legacy in production, so the reference goldens must exclude it too — else
    // they would model a route production never takes.
    //
    // ⚠️ THE MIRROR IS NO LONGER EXACT FOR ELLIPSES, and that is stated rather
    // than left for a reader to trip over. Since RP3 (2026-09-01) a non-centre
    // ellipse stroke converts HERE and still returns `None` from
    // `ellipse_painter_inputs` — deliberately: the native walk has no
    // arc-with-alignment primitive and takes the four-cubic ring, while the web
    // leaf sits beside a real `ctx.ellipse()` and would spend R4's one exception
    // to gain nothing. See `ellipse_painter_inputs` for the full argument.
    match elem {
        // ⭐ RP3 IS LOWERED NOW (ruled 2026-09-01, option (a)) — this clause
        // used to read `Element::Ellipse(e) => stroke_non_center(e.stroke)`,
        // on the ground that *"an ellipse arc carries no align and can't be a
        // clip path"*. The first half is still true and the second is answered:
        // the non-centre stroke rides `ellipse_bezier_path`, a four-cubic ring
        // that CAN be a clip path, through the same `emit_path_stroke` every
        // other shape uses.
        //
        // ⚖️ IT IS CONTRACT R4's ONE NAMED EXCEPTION, and the citation belongs
        // here because this is where a reader asks why. Every other lowering on
        // this seam changes how ops are EXPRESSED; this one changes WHAT SHAPE
        // is drawn, by at most `ELLIPSE_BEZIER_MAX_RADIAL_DEVIATION` of the
        // radius. The licence was granted on the condition that the error be a
        // MEASURED BOUND rather than a prose "close enough" —
        // `tests::the_bezier_ellipse_deviation_is_pinned` is that condition,
        // and it fails in BOTH directions so the bound cannot silently go slack.
        //
        // ⛔ The exception is exactly this wide. It buys a non-centre STROKE and
        // nothing else: the fill keeps the exact conic, and no other element
        // gains a right to approximate by pointing at this one.
        Element::Ellipse(_) => false,
        // The legacy Rect arm expands anchor-aligned dashing into sub-paths.
        Element::Rect(e) => e.stroke.as_ref().map(expands_anchor_dash).unwrap_or(false),
        // RP2 (set stroke brush → filled outline), variable width, arrowheads,
        // and anchor-dash expansion are all Path-arm behaviors off the seam.
        Element::Path(e) => {
            e.stroke_brush.is_some()
                || !e.width_points.is_empty()
                || e.stroke
                    .as_ref()
                    .map(|s| has_arrowhead(s) || expands_anchor_dash(s))
                    .unwrap_or(false)
        }
        _ => false,
    }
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
///   legacy, so a masked group holding a freeform-gradient child emits the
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

/// ⭐ ROW DA's PREDICATE: does this text element still need the legacy renderer?
///
/// The 2026-09-01 ruling opened the router to text that is **flat AND feature
/// free**, and to nothing else. Each excluded feature is named here with the
/// trigger that opens it, so the next narrowing step is a diff against a list
/// rather than a rediscovery.
///
/// | excluded | why it is out today | what opens it |
/// |---|---|---|
/// | not `render_is_flat()` (tspans) | the seam emits ONE run; segmented text needs per-tspan font, decoration and a shared baseline | a segmented lowering + its own pixel arm |
/// | `letter_spacing` / `kerning` on SEGMENTED, AREA or ANCHORED text, or a value `render.rs` cannot read | flat, unanchored point text with readable values lowers (node 15, jas section 397, [`flat_spacing`]); segmented text spaces per run, area text wraps by measured widths the spacing changes, and an anchor shifts by a measured width that would have to include the spacing | a per-run spacing, a wrap arm, an anchored-width arm |
/// | `baseline_shift` | super/sub re-scale the size AND offset the baseline (`0.7×`, `∓`) | a baseline arm proving the offset and the scale |
/// | `text_decoration` | underline/strike are extra primitives, not glyph state | a decoration lowering + a pixel arm |
///
/// ⛔ "ABSENT" IS NOT THE SAME TEST FOR ALL FOUR, AND ASSUMING IT WAS OPENED THE
/// ROUTER FOR EXACTLY NOTHING.
///
/// Three of these are `#[serde(default)]` `String`s where `""` means "not set".
/// **`text_decoration` is not**: the SVG parser writes the CSS keyword
/// `"none"`, which is the explicit statement that there IS no decoration. A
/// first cut here tested `!is_empty()` on all four, so every plain `<text>` in
/// the corpus carried `"none"`, read as "has a decoration", and stayed legacy —
/// **all four documents this row exists to flip kept refusing, and the count
/// would have been the only thing to notice.**
///
/// So decoration is tested the way `render.rs` tests it — for the TOKENS it
/// acts on (`underline`, `line-through`, split on whitespace), not for
/// emptiness. That is the authority, not a convention guessed at from the type.
///
/// ⚠️ THIS IS DELIBERATELY CONSERVATIVE. A text element carrying any of the
/// four stays legacy EVEN IF the value would turn out to be a no-op (a
/// `letter-spacing: 0em`, say). Parsing them to decide would mean implementing
/// the feature in order to refuse it, and a refusal that has to be right about
/// the thing it refuses is the wrong shape for a gate.
pub fn text_needs_legacy(t: &crate::geometry::element::TextElem) -> bool {
    // ⭐ NODE 33 (jas section 454): NON-flat text that the legacy renderer
    // would lay out (`needs_layout`: area text, a set leading, a paragraph
    // field) takes the shared plan's runs path (`emit_laid_out_runs`) instead
    // of the single-baseline segmented lowering, which drew it on one
    // unwrapped line. What that first cut does not draw stays legacy, by name.
    if takes_the_runs(t) {
        return runs_need_legacy(t);
    }
    // ⭐ NODE 25 (flask section 431): text the legacy renderer LAYS OUT
    // (`needs_layout`) lowers through the same `layout_with_paragraphs`, drawn
    // line by line in the flat arm. Before this, `render_is_flat` counted an
    // empty paragraph wrapper as flat whatever it carried, and the flat arm drew
    // ONE line: ten area-text scripts with ten paragraph settings drew one frame
    // on the box, and nothing wrapped. FLAT text only: legacy draws segmented
    // text with no layout (`draw_segmented_text`), and the segmented lowering
    // below mirrors that. Stays legacy, by name: no real measurer (the layout
    // breaks lines by measured widths); and what the per-line
    // draw does not carry -- spacing, decoration, a glyph rotation -- and a
    // baseline shift that does not read (node 27 lowers the readable ones).
    if t.render_is_flat() && needs_layout(t) {
        return flat_layout_route(t, flat_has_measurer(t)) == FlatLayoutRoute::Legacy;
    }
    // ⭐ ROW DR NARROWS THIS AGAIN: SEGMENTED text lowers now, where a real
    // measurer exists for the font. Its tspans are feature-free: one with a
    // feature took the runs above.
    if !t.render_is_flat() {
        // ⛔ FAIL CLOSED ON AN UNRESOLVABLE FACE, AND DO IT HERE — AT THE
        // ROUTING DECISION, BEFORE ANYTHING IS LAID OUT. A segmented walk
        // POSITIONS by measured widths, so a missing measurer does not mean
        // "slightly wrong", it means every run after the first is somewhere
        // else. `try_make_measurer` refuses rather than falling back to the
        // 0.55-per-character stub (row DQ: `"iiii"` and `"MMMM"` both 35.200).
        //
        // ⭐ AND THIS IS WHAT KEEPS THE WEB BUILD ON LEGACY FOR FREE: off
        // Direct2D `try_make_measurer` is `None` by construction, so the web
        // walk keeps the path it has always taken with no cfg here at all.
        if crate::text_measure::try_make_measurer(
            &format!("{} {} {}", t.font_style, t.font_weight, t.font_family),
            t.font_size,
        ).is_none() {
            return true;
        }
    }
    // ⛔ AN ANCHOR POSITIONS BY A MEASURED WIDTH, so it takes the same
    // fail-closed rule as segmented text above: lower only where a real
    // measurer exists (Direct2D), never on the 0.55-per-character stub. The
    // legacy renderer applies the anchor everywhere else.
    if t.anchor_shift(1.0) != 0.0
        && crate::text_measure::try_make_measurer(
            &format!("{} {} {}", t.font_style, t.font_weight, t.font_family),
            t.font_size,
        ).is_none()
    {
        return true;
    }
    // ⭐ NODE 15 (jas section 397): tracking and numeric kerning lower on FLAT,
    // UNANCHORED text whose values `render.rs` can read, carried as the run's
    // uniform spacing (`flat_spacing`). Everything else that carries them stays
    // legacy, by name.
    let spaced = !t.letter_spacing.is_empty() || !t.kerning.is_empty();
    if spaced
        && (!t.render_is_flat() || t.is_area_text() || t.anchor_shift(1.0) != 0.0 || flat_spacing(t).is_none())
    {
        return true;
    }
    // ⭐ NODE 19 (jas section 414): a readable scale and glyph rotation lower on
    // FLAT text (`text_transform`, drawn in `emit_element_body`'s flat arm as
    // the legacy renderer draws them). What stays legacy, by name: a value that
    // does not read; segmented text, whose legacy arm does not read the
    // element's scale or rotation at all, so lowering it would invent
    // behaviour the reference lacks; and a rotation with no real measurer,
    // because each glyph's pen advance is a measured width.
    if draws_text_transform(&t.horizontal_scale, &t.vertical_scale, &t.rotate) {
        let Some((_, _, rotate)) = text_transform(t) else { return true };
        if !t.render_is_flat() {
            return true;
        }
        if rotate != 0.0
            && crate::text_measure::try_make_measurer(
                &format!("{} {} {}", t.font_style, t.font_weight, t.font_family),
                t.font_size,
            ).is_none()
        {
            return true;
        }
    }
    !t.baseline_shift.is_empty() || decoration_needs_legacy(t)
}

/// How flat text that the legacy renderer lays out (`needs_layout`) is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlatLayoutRoute {
    /// The per-line draw (`emit_laid_out_text`), node 25.
    Lines,
    /// The shared plan (`emit_laid_out_runs`), for what the line draw lacks.
    Runs,
    /// Neither: the legacy renderer.
    Legacy,
}

/// ⭐ THE 10-20 FEEL SITTING, FINDING 10. The per-line draw carries no
/// spacing, decoration or glyph rotation, so superscript + underline (a shift
/// is what makes the text `needs_layout`, node 27) went to legacy, and the
/// Windows walk refused the WHOLE frame: 1,223 `DOCUMENT INCOMPLETE` repaints
/// in his sitting. What the line draw lacks now takes the shared plan, which
/// draws all three (its decoration lines, its letter spacing, each glyph
/// turned), provided the plan takes the element at all (`runs_plan_excludes`).
/// What the line draw carries keeps it, so no frame at a single style moves.
/// Stays legacy, by name: no real measurer (both draws break lines by measured
/// widths), and a baseline shift that does not read. `has_measurer` is an
/// argument so the decision can be driven where no real measurer exists.
pub(crate) fn flat_layout_route(t: &crate::geometry::element::TextElem, has_measurer: bool) -> FlatLayoutRoute {
    if !has_measurer || baseline_shift_of(t).is_none() {
        return FlatLayoutRoute::Legacy;
    }
    let lines_lack = !t.letter_spacing.is_empty()
        || !t.kerning.is_empty()
        || !t.text_decoration.split_whitespace().all(|w| w == "none")
        || text_transform(t).map_or(true, |(_, _, r)| r != 0.0);
    if !lines_lack {
        FlatLayoutRoute::Lines
    } else if !runs_plan_excludes(t) {
        FlatLayoutRoute::Runs
    } else {
        FlatLayoutRoute::Legacy
    }
}

fn flat_has_measurer(t: &crate::geometry::element::TextElem) -> bool {
    crate::text_measure::try_make_measurer(
        &format!("{} {} {}", t.font_style, t.font_weight, t.font_family),
        t.font_size,
    ).is_some()
}

/// ⭐ NODE 20 (jas section 414): an underline or line-through lowers on flat,
/// POINT text where a real measurer gives the line its length (the legacy line
/// spans the measured width). Stays legacy, by name: segmented or AREA text
/// (legacy draws one line per run or per wrapped line), decoration with letter
/// spacing or a glyph rotation (whether legacy's measured width includes them
/// is not measured), and no real measurer.
fn decoration_needs_legacy(t: &crate::geometry::element::TextElem) -> bool {
    if !draws_decoration(t) {
        return false;
    }
    !t.render_is_flat()
        || t.is_area_text()
        || !t.letter_spacing.is_empty()
        || !t.kerning.is_empty()
        || text_transform(t).map_or(true, |(_, _, r)| r != 0.0)
        || crate::text_measure::try_make_measurer(
            &format!("{} {} {}", t.font_style, t.font_weight, t.font_family),
            t.font_size,
        ).is_none()
}

/// ⭐ NODE 19: a flat text's `(h_scale, v_scale, rotate_degrees)` as the legacy
/// renderer reads them (`canvas/render.rs`): a scale in percent over 100, empty
/// being 1; a rotation in degrees, empty being 0. `None` when a set value does
/// not read, which the router refuses rather than guess.
pub fn text_transform(t: &crate::geometry::element::TextElem) -> Option<(f64, f64, f64)> {
    let read = |v: &str, empty: f64| -> Option<f64> {
        if v.is_empty() { Some(empty) } else { v.trim().parse::<f64>().ok() }
    };
    Some((read(&t.horizontal_scale, 100.0)? / 100.0, read(&t.vertical_scale, 100.0)? / 100.0, read(&t.rotate, 0.0)?))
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

/// NODE 33: what the runs path does not draw, so it stays legacy, by name:
/// [`runs_plan_excludes`] (a tspan's transform or dx; a shifted or rotated
/// tspan's decoration; element spacing, a baseline shift, a scale or a
/// rotation that does not read; an element rotation beside a decoration), and any tspan whose font has no real measurer (each
/// character is measured in its own font). Drawn, so NOT excluded: a tspan's
/// own size (each run at its size on the element's leading, as Swift draws
/// it), readable tracking and kerning (in the layout's widths), a decoration
/// (the element's or a tspan's), a case transform or small caps, a readable
/// element baseline shift, a tspan's own baseline shift and rotation, a point text's anchor (each line moved by its own
/// width), and a justified or hyphenated paragraph (the plan
/// cuts a stretched line into words and draws the synthetic hyphen).
fn runs_need_legacy(t: &crate::geometry::element::TextElem) -> bool {
    runs_plan_excludes(t) || t.tspans.iter().any(|s| {
        let (font, size) = tspan_font(t, s);
        crate::text_measure::try_make_measurer(&font, size).is_none()
    })
}

/// What the shared plan (`text_runs::plan`) does not draw, whatever measures
/// it: [`runs_need_legacy`] less its measurer clause. The legacy canvas routes
/// by this too (it always has a measurer), so the two renderers draw the plan
/// for the same elements.
pub fn runs_plan_excludes(t: &crate::geometry::element::TextElem) -> bool {
    let body = || t.tspans.iter().filter(|s| s.jas_role.as_deref() != Some("paragraph"));
    // A tspan's decoration, its own size, baseline shift and rotation are
    // drawn (the plan's decoration lines, each in its glyph's frame; each run
    // at its tspan's size on the element's leading, Swift's law; a run's
    // `dy`; a rotated run per glyph); its dx and transform are not.
    if body().any(|s| tspan_needs_legacy(s) && !plan_draws_tspan(s)) {
        return true;
    }
    if crate::algorithms::text_runs::letter_spacing(t, t.font_size).is_none()
        || text_transform(t).is_none()
        || crate::algorithms::text_runs::baseline_shift(t).is_none()
    {
        return true;
    }
    // A readable scale is the renderer's frame around the plan, and the
    // element's rotation is every glyph's (the plan cuts them, and turns each
    // glyph's decoration piece with it).
    // A case transform or small caps is drawn (the plan measures and draws
    // each tspan's transformed text, Swift's per-run law), and so is a
    // readable element baseline shift (the plan scales and moves it). A justified or hyphenated paragraph is drawn: the plan cuts a
    // stretched line into words and adds the synthetic hyphen. An element
    // decoration is drawn too (the plan's decoration lines).
    false
}

/// A tspan whose per-tspan features the plan draws: a decoration override,
/// its own baseline shift and its own rotation, a decoration beside either
/// (drawn in its glyph's frame); not its dx or transform.
fn plan_draws_tspan(s: &crate::geometry::tspan::Tspan) -> bool {
    s.transform.is_none() && s.dx.is_none()
}

/// ⭐ NODE 33 (jas section 454): the walk's half of the shared plan. Each
/// character is measured in its own tspan's font; the content is laid out
/// once (`layout_with_paragraphs_widths`, the measurer's font only for glue
/// and the synthetic hyphen); each line is drawn as its runs
/// (`text_runs::line_runs`), each in its tspan's font at `x + run.x` on the
/// line's baseline; then the list markers. The router admits only what this
/// draws (`runs_need_legacy`).
fn emit_laid_out_runs(p: &mut dyn Painter, e: &crate::geometry::element::TextElem, eff: f64) {
    let Some(f) = e.fill.as_ref() else { return };
    let real = |face: &crate::algorithms::text_runs::RunFace| {
        let (font, size) = walk_font(face);
        crate::text_measure::try_make_measurer(&font, size)
    };
    let Some(plan) = crate::algorithms::text_runs::plan(e, &real) else { return };
    let (element_font, _) = walk_font(&crate::algorithms::text_runs::element_face(e));
    let brush = Brush::Solid(f.color);
    // A scale is the flat arm's frame around the whole draw (node 19):
    // `translate(x, y) · scale(h, v) · translate(-x, -y)` about the box's
    // top-left. The router admits only readable values.
    let (h, v, _) = text_transform(e).unwrap_or((1.0, 1.0, 0.0));
    let scaled = h != 1.0 || v != 1.0;
    if scaled {
        p.push_state(super::Transform { a: h, b: 0.0, c: 0.0, d: v, e: e.x - h * e.x, f: e.y - v * e.y });
    }
    for line in plan.lines {
        for r in line.runs {
            // The plan resolves the run's size (a baseline shift scales it).
            let (font, _) = tspan_font(e, &e.tspans[r.tspan]);
            let (x, y) = (e.x + r.x, e.y + line.baseline_y + r.dy);
            if r.rotate != 0.0 {
                // A rotated run is one glyph, drawn in the flat arm's frame:
                // `translate(x, baseline) · rotate(θ)`.
                let (sin, cos) = r.rotate.to_radians().sin_cos();
                p.push_state(super::Transform { a: cos, b: sin, c: -sin, d: cos, e: x, f: y });
                p.draw_text_run(
                    &TextRun::FastRun { font, size: r.size, text: r.text, letter_spacing: 0.0, x: 0.0, y: 0.0 },
                    &brush,
                    eff * f.opacity,
                );
                p.pop_state();
                continue;
            }
            p.draw_text_run(
                &TextRun::FastRun { font, size: r.size, text: r.text, letter_spacing: plan.letter_spacing, x, y },
                &brush,
                eff * f.opacity,
            );
        }
    }
    // The plan's decoration lines, stroked in the fill as node 20 strokes a
    // flat text's (legacy's `draw_text_decorations`).
    for d in &plan.decorations {
        let line = StrokeStyle {
            width: d.thickness,
            cap: crate::geometry::element::LineCap::Butt,
            join: crate::geometry::element::LineJoin::Miter,
            miter: 10.0,
            dash: Vec::new(),
        };
        if d.rotate != 0.0 {
            // A turned glyph's piece, in its run's frame: `translate(x0,
            // baseline) · rotate(θ)`, the stroke at its offset from there.
            let (sin, cos) = d.rotate.to_radians().sin_cos();
            p.push_state(super::Transform { a: cos, b: sin, c: -sin, d: cos, e: e.x + d.x0, f: e.y + d.origin_y });
            let off = d.y - d.origin_y;
            p.stroke_path(
                &[PathCommand::MoveTo { x: 0.0, y: off }, PathCommand::LineTo { x: d.x1 - d.x0, y: off }],
                &brush,
                &line,
                eff * f.opacity,
            );
            p.pop_state();
            continue;
        }
        p.stroke_path(
            &[PathCommand::MoveTo { x: e.x + d.x0, y: e.y + d.y }, PathCommand::LineTo { x: e.x + d.x1, y: e.y + d.y }],
            &brush,
            &line,
            eff * f.opacity,
        );
    }
    for m in plan.markers {
        p.draw_text_run(
            &TextRun::FastRun {
                font: element_font.clone(), size: m.size, text: m.text, letter_spacing: 0.0,
                x: e.x + m.x, y: e.y + m.baseline_y,
            },
            &brush,
            eff * f.opacity,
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
    brush: &Brush,
    alpha: f64,
) {
    let size = e.font_size * baseline_shift_of(e).map_or(1.0, |s| s.0);
    if let Some(measure) = crate::text_measure::try_make_measurer(font, size) {
        emit_measured_lines(p, e, font, brush, alpha, &*measure);
    }
}

/// [`emit_laid_out_text`] with the text's measurer in hand.
fn emit_measured_lines(
    p: &mut dyn Painter,
    e: &crate::geometry::element::TextElem,
    font: &str,
    brush: &Brush,
    alpha: f64,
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
    let segments = crate::algorithms::text_layout_paragraph::build_segments_from_text(
        &e.tspans, &content, e.is_area_text());
    let mut layout = crate::algorithms::text_layout::layout_with_paragraphs(
        &content, max_w, leading, &segments, measure);
    crate::algorithms::text_runs::settle(e, &mut layout, y_shift);
    let chars: Vec<char> = content.chars().collect();
    let run = |p: &mut dyn Painter, text: &str, x: f64, y: f64| {
        p.draw_text_run(
            &TextRun::FastRun {
                font: font.to_string(), size, text: text.to_string(),
                letter_spacing: 0.0, x, y,
            },
            brush,
            alpha,
        );
    };
    for line in &layout.lines {
        let s: String = chars[line.start..line.end].iter().collect();
        let s = s.trim_end_matches('\n');
        let x0 = if e.text_anchor.is_empty() { e.x } else { e.x + e.anchor_shift(measure(s)) };
        let baseline = e.y + line.baseline_y;
        let glyphs = &layout.glyphs[line.glyph_start..line.glyph_end];
        let line_x = x0 + glyphs.first().map_or(0.0, |g| g.x);
        let visible = || glyphs.iter().filter(|g| !g.is_trailing_space);
        let right = visible().map(|g| g.right).fold(0.0f64, f64::max);
        let left = visible().map(|g| g.x).fold(f64::INFINITY, f64::min);
        if (right - left).max(0.0) <= measure(s) + 0.5 {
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
            let x = visible().last().map_or(line_x, |g| x0 + g.x);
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

/// Whether this walk draws styled text as the shared plan's runs: text that is
/// laid out, and (row 548) a point text with a raised, turned or underlined
/// tspan, which the plan draws and the segmented lowering does not. That one
/// refused the WHOLE page, so a formula or a footnote mark from another
/// program blanked a Windows window.
fn takes_the_runs(t: &crate::geometry::element::TextElem) -> bool {
    !t.render_is_flat() && (needs_layout(t) || t.tspans.iter().any(tspan_needs_legacy))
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
fn emit_segmented_text(p: &mut dyn Painter, e: &crate::geometry::element::TextElem, eff: f64) {
    let Some(f) = e.fill.as_ref() else { return };
    let baseline = e.y + e.font_size * 0.8;
    // Each tspan's (font shorthand, size), resolved by the one rule node 33's
    // runs path shares (`tspan_font`).
    let run_font = |t: &crate::geometry::tspan::Tspan| tspan_font(e, t);
    // An anchor moves the whole line by its measured width, so measure it
    // first with the same per-tspan measurers the pen advances by. A tspan
    // that will not measure stops the draw (the rule directly below).
    let mut cx = e.x;
    if !e.text_anchor.is_empty() {
        let mut total = 0.0;
        for t in e.tspans.iter().filter(|t| !t.content.is_empty()) {
            let (font, size) = run_font(t);
            let Some(measure) = crate::text_measure::try_make_measurer(&font, size) else {
                return;
            };
            total += measure(&t.content);
        }
        cx += e.anchor_shift(total);
    }

    for t in &e.tspans {
        if t.content.is_empty() {
            continue;
        }
        let (font, size) = run_font(t);
        p.draw_text_run(
            &TextRun::FastRun {
                font: font.clone(),
                size,
                text: t.content.clone(),
                letter_spacing: 0.0,
                x: cx,
                y: baseline,
            },
            &Brush::Solid(f.color),
            eff * f.opacity,
        );
        // ⛔ IF THE MEASURER IS GONE, STOP RATHER THAN GUESS. The router
        // (`text_needs_legacy`) already refused any element whose font will not
        // resolve, so reaching this is a font that resolved for the parent and
        // not for a tspan override. Advancing by anything at all would place
        // every later run wrong; drawing nothing further is the honest failure.
        let Some(measure) = crate::text_measure::try_make_measurer(&font, size) else {
            return;
        };
        cx += measure(&t.content);
    }
}

/// Does this type-on-path element use something the lowering does not carry?
///
/// ⭐ ROW DR, capability 2. The lowering carries the per-glyph
/// frame, and the measured advance along the path — which is everything
/// `text_path_basic.svg`, `text_path_with_tspans.svg` and
/// `locked_all_kinds.svg` use. Everything else is refused BY NAME:
///
/// | excluded | why it is out today | what opens it |
/// |---|---|---|
/// | per-tspan font overrides | the walk uses ONE font for the whole run; a mixed run needs a measurer per tspan AND a per-tspan advance | the segmented walk's own loop, reused here |
/// | `letter_spacing` / `kerning` | tracking folds into the advance, which is the very quantity the placement uses | thread it into the measurer + a drift arm |
/// | `baseline_shift` | offsets the glyph normal to the path, not along it | a normal-offset arm |
/// | `text_decoration` | an underline must follow the CURVE, not a straight run | a curved-decoration lowering |
///
/// ⛔ AND A MISSING MEASURER IS REFUSED HERE TOO, for a sharper reason than in
/// the segmented case: text-on-path advances the pen PER GLYPH and reads the
/// path's point AND TANGENT at the accumulated offset. Row DQ measured the stub
/// drifting 20.590 units by glyph ten of `"Hello Path"` — 11 % of the path —
/// which does not merely space the glyphs wrongly, it ROTATES them wrongly and
/// slides the tail off the end of the curve.
fn text_path_needs_legacy(e: &crate::geometry::element::TextPathElem) -> bool {
    if e.d.is_empty() {
        // No path. Refusing keeps the reference goldens from modelling an
        // empty route.
        return true;
    }
    if e.content().is_empty() {
        // ⭐ EMPTY CONTENT ON A REAL PATH LOWERS (STATUS-flask 886): Type on a
        // Path makes exactly this on its first click, and a refusal here made
        // the Windows walk refuse the WHOLE frame until the first key. Neither
        // walk draws anything for it; nothing is measured, so no feature or
        // font question applies.
        return false;
    }
    // Per-tspan FONT overrides are carried (row DR capability 2 reuses
    // capability 1's per-run measurer); the five FEATURES are not, and are
    // refused by the same predicate the segmented walk uses.
    if e.tspans.iter().any(tspan_needs_legacy) {
        return true;
    }
    if !e.letter_spacing.is_empty()
        || !e.kerning.is_empty()
        || !e.baseline_shift.is_empty()
        || draws_decoration_str(&e.text_decoration)
        || draws_text_transform(&e.horizontal_scale, &e.vertical_scale, &e.rotate)
    {
        return true;
    }
    // ⛔ EVERY EFFECTIVE FONT MUST RESOLVE, not just the parent's.
    // `text_path_with_tspans.svg` puts `font-style="italic"` on its second run,
    // so a check that only asked about the parent would pass an element whose
    // second tspan then had no measurer -- and the walk would truncate mid-run.
    // Asking here refuses the whole element instead, before anything is placed.
    text_path_fonts(e).any(|(font, size)| {
        crate::text_measure::try_make_measurer(&font, size).is_none()
    })
}

/// The (font, size) each run of a type-on-path element is drawn with: the
/// tspan's own overrides falling back to the element's. Shared by the router and
/// the lowering so the two cannot disagree about what will be asked for.
fn text_path_fonts(
    e: &crate::geometry::element::TextPathElem,
) -> impl Iterator<Item = (String, f64)> + '_ {
    let parent_bold = e.font_weight == "bold";
    let parent_italic = e.font_style == "italic" || e.font_style == "oblique";
    e.tspans.iter().filter(|t| !t.content.is_empty()).map(move |t| {
        let family = t.font_family.as_deref().unwrap_or(&e.font_family);
        let size = t.font_size.unwrap_or(e.font_size);
        let weight = match t.font_weight.as_deref() {
            Some(w) => w,
            None => if parent_bold { "bold" } else { "normal" },
        };
        let style = match t.font_style.as_deref() {
            Some(st) => st,
            None => if parent_italic { "italic" } else { "normal" },
        };
        (format!("{style} {weight} {family}"), size)
    })
}

/// [`draws_decoration`] over a bare string — `TextPathElem` carries the same
/// CSS field as `TextElem` and the same `"none"` convention.
fn draws_decoration_str(decoration: &str) -> bool {
    decoration
        .split_whitespace()
        .any(|tok| tok == "underline" || tok == "line-through")
}

/// Type on a path — row DR, capability 2.
///
/// Mirrors `canvas::render`'s `Element::TextPath` arm: one glyph at a time,
/// each translated to its point on the curve and rotated to the tangent there.
/// The curve itself is no part of the artwork (TYPE_TOOL.md).
///
/// ⛔ THE PEN IS ARC LENGTH, NOT X. Each glyph is placed at the offset reached
/// by summing the advances before it, converted to a normalised `t` along the
/// flattened path. That makes the measurer's accuracy compound: an error does
/// not shift one glyph, it shifts every glyph after it AND changes the tangent
/// each is rotated by. Row DQ measured the old stub drifting 20.590 units by
/// glyph ten.
fn emit_text_on_path(p: &mut dyn Painter, e: &crate::geometry::element::TextPathElem, eff: f64) {
    let Some(f) = e.fill.as_ref() else { return };

    // Arc length of the flattened path — the denominator every offset is
    // normalised by.
    let pts = crate::geometry::element::flatten_path_commands(&e.d);
    let mut total = 0.0_f64;
    for i in 1..pts.len() {
        let (dx, dy) = (pts[i].0 - pts[i - 1].0, pts[i].1 - pts[i - 1].1);
        total += (dx * dx + dy * dy).sqrt();
    }
    if total <= 0.0 {
        return;
    }

    // ⭐ ONE RUN PER TSPAN, GLYPHS WITHIN IT — the union row DQ predicted:
    // `text_path_with_tspans.svg` needs the measurer at RUN granularity (to pick
    // each tspan's font) and at GLYPH granularity (to place along the curve).
    // The pen is arc length and carries ACROSS tspans, so a run's font affects
    // where every later run's glyphs land.
    let mut offset = e.start_offset * total;
    let fonts: Vec<(String, f64)> = text_path_fonts(e).collect();
    for (t, (font, size)) in e.tspans.iter().filter(|t| !t.content.is_empty()).zip(fonts) {
        let Some(measure) = crate::text_measure::try_make_measurer(&font, size) else {
            // Unreachable: the router refused any element with an unresolvable
            // effective font. Stopping rather than guessing keeps that true even
            // if the two ever disagree.
            return;
        };
        for ch in t.content.chars() {
        let s = ch.to_string();
        let w = measure(&s);
        // The glyph sits at its own MIDPOINT along the path, which is what puts
        // it visually centred on the curve rather than hanging off its leading
        // edge.
        let t = (offset + w / 2.0) / total;
        if t > 1.0 {
            break;
        }
        if t >= 0.0 {
            let (px, py) = crate::geometry::measure::path_point_at_offset(&e.d, t);
            let t2 = ((offset + w) / total).min(1.0);
            let (px2, py2) = crate::geometry::measure::path_point_at_offset(&e.d, t2);
            let angle = (py2 - py).atan2(px2 - px);
            let (sin, cos) = angle.sin_cos();
            // translate(px,py) · rotate(angle), as one matrix — the seam has no
            // separate translate/rotate ops and does not need them.
            p.push_state(super::Transform {
                a: cos, b: sin, c: -sin, d: cos, e: px, f: py,
            });
            p.draw_text_run(
                &TextRun::FastRun {
                    font: font.clone(),
                    size,
                    text: s,
                    letter_spacing: 0.0,
                    // Centred on its point, its baseline on the curve.
                    x: -w / 2.0,
                    y: 0.0,
                },
                &Brush::Solid(f.color),
                eff * f.opacity,
            );
            p.pop_state();
        }
        offset += w;
        }
    }
}

/// A stroke aligned inside/outside rather than centered (RP3 helper).
fn stroke_non_center(s: Option<&Stroke>) -> bool {
    s.map(|s| s.align != StrokeAlign::Center).unwrap_or(false)
}

/// The `Painter` inputs for a PH1-convertible [`Line`](Element::Line): its
/// path, a solid brush, the stroke style, and the stroke's own opacity.
#[derive(Debug, Clone, PartialEq)]
pub struct LinePaint {
    pub path: Vec<PathCommand>,
    pub brush: Brush,
    pub stroke: StrokeStyle,
    /// The stroke's paint-time opacity (`Stroke::opacity`, today's `stroke_op`).
    pub stroke_op: f64,
}

/// Return the `Painter` inputs for `e` IFF a plain `Line` stroke is expressible
/// on the PH1 seam **byte-identically** to `render.rs`'s legacy Line body,
/// else `None` (the caller keeps the legacy path). This is the one production
/// leaf-paint the PH1 conversion routes through the `Painter`.
///
/// # Convertible ⟺ every divergence source is absent
///
/// Convertible = a stroke is present, with: a solid color (**no** stroke
/// gradient), **center** alignment (inside/outside add clip ops), **no**
/// arrowheads (setback + arrowhead draws), **no** variable width
/// (`width_points`), and **no** anchor-aligned dashing (the dash-expansion
/// path). `outline` mode is handled by the caller (it takes a different
/// style) and is NOT convertible here.
///
/// # Why the emitted ops are byte-identical to the legacy body
///
/// `render.rs`'s Line body, for exactly this case, issues (after the shared
/// per-element prologue that stays raw `ctx`):
/// `set_stroke_style_str(css) · set_line_width(w) · set_line_cap · set_line_join
/// · set_miter_limit · set_line_dash(dash) · set_global_alpha(base·op) ·
/// begin_path · move_to · line_to · stroke`. A
/// [`Canvas2dPainter`](super::canvas2d::Canvas2dPainter) with an EMPTY group
/// stack, on `stroke_path` (whose body is ordered
/// brush → stroke-style → alpha → path → stroke), emits that identical
/// sequence when the caller passes `paint_alpha = base_alpha * stroke_op`
/// (`apply_alpha` multiplies the empty group product `1.0`). `css_color`,
/// the cap/join strings, and the dash array all match `render.rs` by
/// construction (same helpers / same mapping).
pub fn line_painter_inputs(e: &LineElem) -> Option<LinePaint> {
    let s = e.stroke.as_ref()?;
    // Solid only — a stroke gradient takes the gradient path.
    if e.stroke_gradient.is_some() {
        return None;
    }
    // No variable width, no arrowheads, center alignment only.
    if !e.width_points.is_empty() {
        return None;
    }
    if s.align != StrokeAlign::Center {
        return None;
    }
    if s.start_arrow != crate::geometry::element::Arrowhead::None
        || s.end_arrow != crate::geometry::element::Arrowhead::None
    {
        return None;
    }
    // Anchor-aligned dashing with an active pattern takes the dash-expansion
    // path (and `render.rs` then clears the platform dash); not convertible.
    if s.dash_align_anchors && !s.dash_array().is_empty() {
        return None;
    }
    Some(LinePaint {
        path: vec![
            PathCommand::MoveTo { x: e.x1, y: e.y1 },
            PathCommand::LineTo { x: e.x2, y: e.y2 },
        ],
        brush: Brush::Solid(s.color),
        stroke: stroke_style(s, s.width),
        stroke_op: s.opacity,
    })
}

// ---------------------------------------------------------------------------
// Multi-paint production conversion (PH2)
// ---------------------------------------------------------------------------
//
// PH2 extends the PH1 Line pattern to the multi-paint kinds (Rect / Circle /
// Ellipse / Polygon / Polyline / Path). Each `*_painter_inputs` mirrors
// `line_painter_inputs`: it returns the resolved `Painter` inputs IFF the paint
// is display-list-equivalent (contract R4) to `render.rs`'s legacy body — a fill
// (A3 winding, A4 alpha = base·fill_op) THEN a stroke (A4 alpha = base·stroke_op)
// — else `None`, and the caller keeps the unchanged legacy path. Circle/Ellipse
// ride the A2 fill/stroke `ellipse_arc` split.
//
// A capability the legacy arm renders that the two-paint seam can't reproduce
// EXACTLY routes to `None`: a set stroke brush (RP2, Path), variable width,
// arrowheads (Path), anchor-aligned dashing that EXPANDS into sub-paths
// (Rect/Path), inside/outside on an ellipse arc (RP3, Circle/Ellipse), and any
// freeform gradient. `outline` mode is guarded at the call site, exactly as for
// Line. RP1: a gradient (fill OR stroke) resolves its endpoints on the geometry
// bbox the legacy arm passes — supplied by the caller, never `Element::bounds()`.

/// The geometry of a convertible element: a path (Rect / Polygon / Polyline /
/// Path) or the A2 ellipse-arc primitive (Circle / Ellipse).
#[derive(Debug, Clone, PartialEq)]
pub enum ConvGeom {
    Path(Vec<PathCommand>),
    Arc(EllipseArc),
}

/// The resolved fill of a convertible element.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvFill {
    pub brush: Brush,
    pub winding: FillRule,
    /// The fill's paint-time opacity (`Fill::opacity`, today's `fill_op`).
    pub op: f64,
}

/// The resolved stroke of a convertible element. `style.width` is the NOMINAL
/// width; the inside/outside 2× is applied by [`emit_shape_paint`] with the
/// build-time clip, mirroring `render.rs`'s `apply_stroke` + `stroke_aligned`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvStroke {
    pub brush: Brush,
    pub style: StrokeStyle,
    pub align: StrokeAlign,
    /// The stroke's paint-time opacity (`Stroke::opacity`, today's `stroke_op`).
    pub op: f64,
}

/// The `Painter` inputs for a convertible multi-paint element. Emitted by
/// [`emit_shape_paint`].
#[derive(Debug, Clone, PartialEq)]
pub struct ShapePaint {
    pub geom: ConvGeom,
    pub fill: Option<ConvFill>,
    pub stroke: Option<ConvStroke>,
}

/// Emit a convertible element through `p`: fill THEN stroke, each at
/// `base_alpha × paint_op` (A4). Path strokes honor `align` via the build-time
/// clip lowering (contract A5 / `stroke_aligned`); arc strokes are Center-only
/// by construction (RP3 keeps non-center circles/ellipses on legacy).
pub fn emit_shape_paint(p: &mut dyn Painter, sp: &ShapePaint, base_alpha: f64) {
    if let Some(f) = sp.fill.as_ref() {
        match &sp.geom {
            ConvGeom::Path(path) => p.fill_path(path, f.winding, &f.brush, base_alpha * f.op),
            ConvGeom::Arc(arc) => p.fill_ellipse_arc(arc, f.winding, &f.brush, base_alpha * f.op),
        }
    }
    if let Some(s) = sp.stroke.as_ref() {
        let alpha = base_alpha * s.op;
        match &sp.geom {
            ConvGeom::Arc(arc) => p.stroke_ellipse_arc(arc, &s.brush, &s.style, s.align, alpha),
            ConvGeom::Path(path) => {
                emit_aligned_path_stroke(p, path, &s.brush, &s.style, s.align, alpha)
            }
        }
    }
}

/// Stroke `path` honoring `align` (Center = a bare stroke; Inside/Outside = the
/// 2× width clipped to the shape). The same lowering as the reference
/// [`emit_path_stroke`], driven by pre-resolved production inputs.
fn emit_aligned_path_stroke(
    p: &mut dyn Painter,
    path: &[PathCommand],
    brush: &Brush,
    style: &StrokeStyle,
    align: StrokeAlign,
    alpha: f64,
) {
    match align {
        StrokeAlign::Center => p.stroke_path(path, brush, style, alpha),
        StrokeAlign::Inside => {
            p.push_state(super::Transform::IDENTITY);
            p.clip(path, FillRule::NonZero);
            p.stroke_path(path, brush, &doubled(style), alpha);
            p.pop_state();
        }
        StrokeAlign::Outside => {
            let mut clip_path = path.to_vec();
            clip_path.extend_from_slice(&huge_rect_path());
            p.push_state(super::Transform::IDENTITY);
            p.clip(&clip_path, FillRule::EvenOdd);
            p.stroke_path(path, brush, &doubled(style), alpha);
            p.pop_state();
        }
    }
}

/// The stroke style at 2× width for the inside/outside clip lowering (the clip
/// removes the unwanted half — `render.rs::apply_stroke`).
fn doubled(style: &StrokeStyle) -> StrokeStyle {
    StrokeStyle { width: style.width * 2.0, ..style.clone() }
}

/// A gradient that is present AND freeform — never crosses the seam (A5); the
/// element stays legacy.
fn is_freeform(grad: Option<&Gradient>) -> bool {
    grad.map(|g| g.gtype == GradientType::Freeform).unwrap_or(false)
}

/// Anchor-aligned dashing with an active pattern: the legacy Rect/Path arms
/// expand it into solid sub-paths via the dash renderer (not one `stroke_path`).
fn expands_anchor_dash(s: &Stroke) -> bool {
    s.dash_align_anchors && !s.dash_array().is_empty()
}

/// A stroke that draws an arrowhead (setback + arrowhead geometry off the seam).
fn has_arrowhead(s: &Stroke) -> bool {
    s.start_arrow != Arrowhead::None || s.end_arrow != Arrowhead::None
}

/// Resolve the optional fill of `(fill, grad)` into a [`ConvFill`] at `winding`.
fn conv_fill(
    fill: Option<&Fill>,
    grad: Option<&Gradient>,
    bbox: (f64, f64, f64, f64),
    winding: FillRule,
) -> Option<ConvFill> {
    fill_paint(fill, grad, bbox).map(|(brush, op)| ConvFill { brush, winding, op })
}

/// Resolve the optional stroke of an element into a [`ConvStroke`]. `bbox` is the
/// geometry box the legacy arm resolves the stroke gradient on (RP1).
fn conv_stroke(
    stroke: Option<&Stroke>,
    grad: Option<&Gradient>,
    bbox: (f64, f64, f64, f64),
) -> Option<ConvStroke> {
    stroke.map(|s| ConvStroke {
        brush: stroke_brush(s, grad, bbox),
        style: stroke_style(s, s.width),
        align: s.align,
        op: s.opacity,
    })
}

/// Convertible [`Rect`](Element::Rect) inputs, or `None` (legacy). `bbox` is the
/// geometry box `(x, y, w, h)` — the box the legacy Rect arm resolves gradients
/// on (RP1). A plain and a rounded rect both lower to the path form (fill_path +
/// aligned stroke_path), display-list-equivalent to the legacy `fill_rect` /
/// `rect` bodies.
pub fn rect_painter_inputs(e: &RectElem, bbox: (f64, f64, f64, f64)) -> Option<ShapePaint> {
    if is_freeform(e.fill_gradient.as_deref()) || is_freeform(e.stroke_gradient.as_deref()) {
        return None;
    }
    if e.stroke.as_ref().map(expands_anchor_dash).unwrap_or(false) {
        return None;
    }
    Some(ShapePaint {
        geom: ConvGeom::Path(rounded_rect_path(e.x, e.y, e.width, e.height, e.rx, e.ry)),
        fill: conv_fill(e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, FillRule::NonZero),
        stroke: conv_stroke(e.stroke.as_ref(), e.stroke_gradient.as_deref(), bbox),
    })
}

/// Convertible [`Ellipse`](Element::Ellipse) inputs, or `None`. Equal radii come
/// through here too -- the circle twin was deleted with the circle kind on
/// 2026-07-30.
///
/// ⚖️ RP3: A NON-CENTRE STROKE STILL STAYS LEGACY **HERE**, AND THAT IS NO
/// LONGER THE SAME ANSWER [`element_needs_legacy`] GIVES. The 2026-09-01 ruling
/// lowered the non-centre ellipse stroke on the REFERENCE renderer, through a
/// four-cubic ring that can be a clip path; this function feeds a DIFFERENT
/// consumer -- `render.rs`'s per-leaf conversion -- and returns
/// [`ConvGeom::Arc`], which by construction cannot carry the inside/outside
/// clip.
///
/// ⇒ **The divergence is deliberate and each side is right for its consumer.**
/// The native walk has no arc-with-alignment primitive, so it takes the ring
/// and pays [`ELLIPSE_BEZIER_MAX_RADIAL_DEVIATION`]. The web leaf sits beside a
/// legacy path with a REAL `ctx.ellipse()` that draws the exact conic, so
/// converting it here would spend R4's one exception to gain nothing --
/// approximating a shape the caller can already draw perfectly.
///
/// ⛔ SO THE "PH2 PRODUCTION-ROUTING MIRROR" COMMENT ON THE ROUTER IS NO LONGER
/// EXACT FOR ELLIPSES, and saying so is the point of this note: a reader who
/// assumed the two agreed would look for a bug on whichever side they checked
/// second. Making them agree means giving this function a `Path` geom, which is
/// a change to what the WEB app renders and was not asked for by the ruling.
pub fn ellipse_painter_inputs(e: &EllipseElem, bbox: (f64, f64, f64, f64)) -> Option<ShapePaint> {
    if is_freeform(e.fill_gradient.as_deref()) || is_freeform(e.stroke_gradient.as_deref()) {
        return None;
    }
    if stroke_non_center(e.stroke.as_ref()) {
        return None;
    }
    Some(ShapePaint {
        geom: ConvGeom::Arc(EllipseArc::ellipse(e.cx, e.cy, e.rx, e.ry)),
        fill: conv_fill(e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, FillRule::NonZero),
        stroke: conv_stroke(e.stroke.as_ref(), e.stroke_gradient.as_deref(), bbox),
    })
}

/// Convertible [`Polygon`](Element::Polygon) inputs, or `None`. An empty point
/// list stays legacy (paints nothing either way). Inside/outside strokes ride
/// the path clip lowering.
pub fn polygon_painter_inputs(e: &PolygonElem, bbox: (f64, f64, f64, f64)) -> Option<ShapePaint> {
    if e.points.is_empty() {
        return None;
    }
    if is_freeform(e.fill_gradient.as_deref()) || is_freeform(e.stroke_gradient.as_deref()) {
        return None;
    }
    Some(ShapePaint {
        geom: ConvGeom::Path(poly_path(&e.points, true)),
        fill: conv_fill(e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, FillRule::NonZero),
        stroke: conv_stroke(e.stroke.as_ref(), e.stroke_gradient.as_deref(), bbox),
    })
}

/// Convertible [`Polyline`](Element::Polyline) inputs, or `None`. Like Polygon
/// but the path is not closed.
pub fn polyline_painter_inputs(e: &PolylineElem, bbox: (f64, f64, f64, f64)) -> Option<ShapePaint> {
    if e.points.is_empty() {
        return None;
    }
    if is_freeform(e.fill_gradient.as_deref()) || is_freeform(e.stroke_gradient.as_deref()) {
        return None;
    }
    Some(ShapePaint {
        geom: ConvGeom::Path(poly_path(&e.points, false)),
        fill: conv_fill(e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, FillRule::NonZero),
        stroke: conv_stroke(e.stroke.as_ref(), e.stroke_gradient.as_deref(), bbox),
    })
}

/// Convertible [`Path`](Element::Path) inputs, or `None`. `bbox` is
/// `elem.bounds()` — the box the legacy Path arm resolves gradients on (RP1;
/// for Path that box IS `bounds()`). RP2: a set `stroke_brush` renders a filled
/// outline, nothing like a native stroke → legacy. Variable width, arrowheads,
/// and anchor-dash expansion likewise stay legacy. The A3 fill winding is the
/// element's `fill_rule` (EvenOdd for boolean-op holes).
pub fn path_painter_inputs(e: &PathElem, bbox: (f64, f64, f64, f64)) -> Option<ShapePaint> {
    if is_freeform(e.fill_gradient.as_deref()) || is_freeform(e.stroke_gradient.as_deref()) {
        return None;
    }
    if e.stroke_brush.is_some() || !e.width_points.is_empty() {
        return None;
    }
    if e
        .stroke
        .as_ref()
        .map(|s| has_arrowhead(s) || expands_anchor_dash(s))
        .unwrap_or(false)
    {
        return None;
    }
    Some(ShapePaint {
        geom: ConvGeom::Path(e.d.clone()),
        fill: conv_fill(e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, e.fill_rule),
        stroke: conv_stroke(e.stroke.as_ref(), e.stroke_gradient.as_deref(), bbox),
    })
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
        Element::Line(e) => {
            if let Some(s) = e.stroke.as_ref() {
                let brush = stroke_brush(s, e.stroke_gradient.as_deref(), gradient_bbox(elem));
                emit_path_stroke(
                    p,
                    &[
                        PathCommand::MoveTo { x: e.x1, y: e.y1 },
                        PathCommand::LineTo { x: e.x2, y: e.y2 },
                    ],
                    &brush,
                    s,
                    eff,
                );
            }
        }
        Element::Rect(e) => {
            let bbox = gradient_bbox(elem);
            if e.rx > 0.0 || e.ry > 0.0 {
                let path = rounded_rect_path(e.x, e.y, e.width, e.height, e.rx, e.ry);
                emit_fill_path(p, &path, FillRule::NonZero, e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, eff);
                if let Some(s) = e.stroke.as_ref() {
                    let brush = stroke_brush(s, e.stroke_gradient.as_deref(), bbox);
                    emit_path_stroke(p, &path, &brush, s, eff);
                }
            } else {
                let rect = Rect { x: e.x, y: e.y, w: e.width, h: e.height };
                if let Some((brush, op)) = fill_paint(e.fill.as_ref(), e.fill_gradient.as_deref(), bbox) {
                    p.fill_rect(rect, &brush, eff * op);
                }
                if let Some(s) = e.stroke.as_ref() {
                    // Center alignment lowers to stroke_rect; inside/outside
                    // would need the shape as a path for the clip lowering, so
                    // route those through the path form.
                    let brush = stroke_brush(s, e.stroke_gradient.as_deref(), bbox);
                    if s.align == StrokeAlign::Center {
                        p.stroke_rect(rect, &brush, &stroke_style(s, s.width), eff * s.opacity);
                    } else {
                        let path = rounded_rect_path(e.x, e.y, e.width, e.height, 0.0, 0.0);
                        emit_path_stroke(p, &path, &brush, s, eff);
                    }
                }
            }
        }
        Element::Ellipse(e) => {
            let bbox = gradient_bbox(elem);
            let arc = EllipseArc::ellipse(e.cx, e.cy, e.rx, e.ry);
            if let Some((brush, op)) = fill_paint(e.fill.as_ref(), e.fill_gradient.as_deref(), bbox) {
                p.fill_ellipse_arc(&arc, FillRule::NonZero, &brush, eff * op);
            }
            if let Some(s) = e.stroke.as_ref() {
                let brush = stroke_brush(s, e.stroke_gradient.as_deref(), bbox);
                // ⭐⭐ RP3 IS RETIRED HERE (council 2026-09-02, EXACT ELLIPSE
                // EVERYWHERE). This clause used to branch: a CENTRE stroke kept
                // the exact conic and an inside/outside one rode a four-cubic
                // bézier ring, because alignment lowers as clip-then-stroke-at-2×
                // and `Painter::clip` takes a PATH (amendment A5). That ring was
                // contract R4's single named exception — the one place on this
                // seam where what is DRAWN changed rather than how it was
                // expressed, bounded at `ELLIPSE_BEZIER_MAX_RADIAL_DEVIATION`.
                //
                // ⇒ **THERE IS NO BRANCH NOW.** The align rides the arc and the
                // backend does the clip with its own exact conic, so every
                // ellipse stroke — centre or not — is the true ellipse.
                // **R4 is back to ZERO named exceptions.**
                //
                // ⛔ AND A5 SURVIVES VERBATIM: nothing was added to clipping.
                // The alternative was an ellipse-clip entry, which A5 forbids by
                // name. See `Painter::stroke_ellipse_arc` for the full argument.
                p.stroke_ellipse_arc(
                    &arc, &brush, &stroke_style(s, s.width), s.align, eff * s.opacity,
                );
            }
        }
        Element::Polyline(e) => {
            if !e.points.is_empty() {
                let path = poly_path(&e.points, false);
                let bbox = gradient_bbox(elem);
                emit_fill_path(p, &path, FillRule::NonZero, e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, eff);
                if let Some(s) = e.stroke.as_ref() {
                    let brush = stroke_brush(s, e.stroke_gradient.as_deref(), bbox);
                    emit_path_stroke(p, &path, &brush, s, eff);
                }
            }
        }
        Element::Polygon(e) => {
            if !e.points.is_empty() {
                let path = poly_path(&e.points, true);
                let bbox = gradient_bbox(elem);
                emit_fill_path(p, &path, FillRule::NonZero, e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, eff);
                if let Some(s) = e.stroke.as_ref() {
                    let brush = stroke_brush(s, e.stroke_gradient.as_deref(), bbox);
                    emit_path_stroke(p, &path, &brush, s, eff);
                }
            }
        }
        Element::Path(e) => {
            let bbox = gradient_bbox(elem);
            emit_fill_path(p, &e.d, e.fill_rule, e.fill.as_ref(), e.fill_gradient.as_deref(), bbox, eff);
            if let Some(s) = e.stroke.as_ref() {
                let brush = stroke_brush(s, e.stroke_gradient.as_deref(), bbox);
                emit_path_stroke(p, &e.d, &brush, s, eff);
            }
        }
        // ⭐ ROW DR: SEGMENTED text takes the tspan walk; flat keeps the single
        // run below. The router has already guaranteed both halves are
        // reachable -- feature-free tspans and a resolvable face.
        // NODE 33: non-flat text the legacy renderer lays out takes the runs
        // path; the rest keeps the single-baseline segmented lowering.
        Element::Text(e) if takes_the_runs(e) => emit_laid_out_runs(p, e, eff),
        // Finding 10: flat laid-out text with what the line draw lacks.
        Element::Text(e) if e.render_is_flat() && needs_layout(e)
            && flat_layout_route(e, flat_has_measurer(e)) == FlatLayoutRoute::Runs => emit_laid_out_runs(p, e, eff),
        Element::Text(e) if !e.render_is_flat() => emit_segmented_text(p, e, eff),
        Element::Text(e) => {
            // A simplified flat FastRun — proves the text op interleaves in
            // z-order (contract: text rides PH1). The production `render.rs`
            // text pipeline stays legacy in PH1 (see `element_needs_legacy`);
            // this lowering is reference-only vocabulary coverage.
            if let Some(f) = e.fill.as_ref() {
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
                if needs_layout(e) {
                    emit_laid_out_text(p, e, &font, &Brush::Solid(f.color), eff * f.opacity);
                } else if rotate != 0.0 {
                    // Per-glyph rotation, as legacy draws it: each glyph in its
                    // own `translate(cx, baseline) · rotate(θ)` frame, the pen
                    // advancing by the glyph's measured width plus the spacing.
                    // The router admits a rotation only where a real measurer
                    // exists; without one, stop rather than guess an advance.
                    if let Some(measure) = crate::text_measure::try_make_measurer(&font, e.font_size) {
                        let (sin, cos) = rotate.to_radians().sin_cos();
                        let mut cx = e.x + dx;
                        for ch in e.content().chars() {
                            let glyph = ch.to_string();
                            p.push_state(super::Transform { a: cos, b: sin, c: -sin, d: cos, e: cx, f: baseline });
                            p.draw_text_run(
                                &TextRun::FastRun {
                                    font: font.clone(), size: e.font_size, text: glyph.clone(),
                                    letter_spacing: 0.0, x: 0.0, y: 0.0,
                                },
                                &Brush::Solid(f.color),
                                eff * f.opacity,
                            );
                            p.pop_state();
                            cx += measure(&glyph) + spacing;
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
                    p.draw_text_run(&run, &Brush::Solid(f.color), eff * f.opacity);
                }
                // ⭐ NODE 20: the decoration lines, as legacy's
                // `draw_text_decorations`: an underline at baseline + 0.12 x
                // size, a line-through at baseline - 0.3 x size, across the
                // measured width, max(0.07 x size, 1) wide in the fill, inside
                // the scale frame as legacy draws them. The router admits a
                // decoration only where a real measurer exists.
                let under = e.text_decoration.split_whitespace().any(|w| w == "underline");
                let strike = e.text_decoration.split_whitespace().any(|w| w == "line-through");
                if under || strike {
                    if let Some(measure) = crate::text_measure::try_make_measurer(&font, e.font_size) {
                        let x0 = e.x + dx;
                        let x1 = x0 + measure(&e.content());
                        let line = StrokeStyle {
                            width: (e.font_size * 0.07).max(1.0),
                            cap: crate::geometry::element::LineCap::Butt,
                            join: crate::geometry::element::LineJoin::Miter,
                            miter: 10.0,
                            dash: Vec::new(),
                        };
                        for (on, y) in [(under, baseline + e.font_size * 0.12), (strike, baseline - e.font_size * 0.3)] {
                            if on {
                                p.stroke_path(
                                    &[PathCommand::MoveTo { x: x0, y }, PathCommand::LineTo { x: x1, y }],
                                    &Brush::Solid(f.color),
                                    &line,
                                    eff * f.opacity,
                                );
                            }
                        }
                    }
                }
                if scaled {
                    p.pop_state();
                }
            }
        }
        // ⭐ ROW CV -- LIVE GEOMETRY, ported from `render.rs`'s `Element::Live`
        // arm. The element IS its evaluated output: one traced path over the
        // rings, filled and stroked with the live element's own paint. See
        // [`live_paint`] for where the geometry and the paint come from.
        Element::Live(v) => {
            let (rings, live_fill, live_stroke) = live_paint(v);
            let path = live_rings_path(&rings);
            // ⛔ EMPTY GEOMETRY EMITS NOTHING AT ALL -- not an empty fill, not a
            // begin/close pair. `render.rs` guards the whole block on
            // `ps.iter().any(|r| r.len() >= 2)`, and that guard is the uniform
            // failure rule's visible half: a dangling reference, an unknown
            // concept and a cycle all arrive here as an empty ring set.
            if !path.is_empty() {
                // ⚖️ NO GRADIENT, AND THAT IS THE MODEL'S ANSWER RATHER THAN A
                // SIMPLIFICATION: `Element::fill_gradient`/`stroke_gradient`
                // return `None` for every `Live` variant -- live elements carry
                // no gradient field at all -- which is why legacy's Live arm
                // calls `apply_fill(.., None, (0,0,0,0))` and the plain
                // `apply_stroke`. The bbox below is therefore never read.
                // ⛔ ROW EH -- THE RULE COMES FROM THE PRODUCER, NOT FROM THE
                // RENDERER. These rings are the algorithm layer's own output,
                // and BOOLEAN.md's carried-rule law (clause 4) declares such a
                // result EVEN-ODD. `FillRule::NonZero` stood here until 09/02
                // and refilled every hole a `SubtractFront` cut: the cutter's
                // interior sits inside two co-oriented rings, so its winding is
                // ±2. Derived from the constant rather than spelled, so the two
                // cannot drift.
                emit_fill_path(p, &path,
                               FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE),
                               live_fill.as_ref(), None,
                               (0.0, 0.0, 0.0, 0.0), eff);
                if let Some(s) = live_stroke.as_ref() {
                    emit_path_stroke(p, &path, &Brush::Solid(s.color), s, eff);
                }
            }
        }
        // ⭐ ROW DR capability 2. The router has already guaranteed a
        // single-font, feature-free run with a resolvable face.
        Element::TextPath(tp) => emit_text_on_path(p, tp, eff),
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
/// * **Scale Strokes OFF** draws the child through [`MappedGeometry`]: every
///   coordinate the child emits is mapped through the matrix and drawn under
///   the CURRENT CTM, so the stroke keeps its own width on the mapped geometry
///   ("the stroke should stay 1pt", on every edge, under any matrix).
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
        let mut mapped = MappedGeometry::new(p, t.matrix);
        emit_element_with_vis(&mut mapped, &t.child, eff, vis);
    }
}

/// A painter that maps every coordinate its caller draws through a matrix and
/// forwards the MAPPED geometry to the inner painter, leaving stroke widths as
/// the caller authored them: the Scale Strokes OFF half of [`emit_transformed`].
///
/// ⭐ A `push_state(t)` inside (the child's own transform, a stroke-align clip
/// bracket) composes `t` into the mapping and forwards `push_state(IDENTITY)`,
/// so the inner painter still saves and restores clip and alpha state at the
/// same points while its CTM never sees the matrix.
///
/// ⚠️ LIMITS, stated where the behaviour is:
/// * A transform the CHILD carries itself scales its own stroke by
///   √|det| of that transform alone, which is exact only when that transform
///   is uniform. (The wrapper's matrix never scales the stroke, which is the
///   point; the child's own stored transform is the old ON representation.)
/// * Dashes, caps and miters stay in authored units, as the width does.
/// * A text run is drawn under the full mapping (glyphs have no stroke on
///   this seam, so there is nothing to keep).
struct MappedGeometry<'a> {
    inner: &'a mut dyn Painter,
    /// The full mapping (wrapper matrix · pushes inside), top of stack last.
    map: Vec<super::Transform>,
    /// The pushes inside the wrapper alone, for the child's own stroke scale.
    local: Vec<super::Transform>,
}

impl<'a> MappedGeometry<'a> {
    fn new(inner: &'a mut dyn Painter, matrix: super::Transform) -> Self {
        Self { inner, map: vec![matrix], local: vec![super::Transform::IDENTITY] }
    }

    fn top(&self) -> super::Transform {
        *self.map.last().expect("MappedGeometry: unbalanced pop_state")
    }

    fn map_path(&self, path: &[PathCommand]) -> Vec<PathCommand> {
        crate::geometry::transformed::map_path_commands(path, &self.top())
    }

    /// The authored style with the child's OWN pushes' scale applied (see the
    /// type's limits), never the wrapper's.
    fn style(&self, stroke: &StrokeStyle) -> StrokeStyle {
        let l = *self.local.last().expect("MappedGeometry: unbalanced pop_state");
        let k = (l.a * l.d - l.b * l.c).abs().sqrt();
        if k == 1.0 {
            return stroke.clone();
        }
        StrokeStyle {
            width: stroke.width * k,
            dash: stroke.dash.iter().map(|d| d * k).collect(),
            ..stroke.clone()
        }
    }
}

fn rect_as_path(r: &Rect) -> [PathCommand; 5] {
    [
        PathCommand::MoveTo { x: r.x, y: r.y },
        PathCommand::LineTo { x: r.x + r.w, y: r.y },
        PathCommand::LineTo { x: r.x + r.w, y: r.y + r.h },
        PathCommand::LineTo { x: r.x, y: r.y + r.h },
        PathCommand::ClosePath,
    ]
}

/// The image of an ellipse arc under an affine map, as an ellipse arc: an
/// affine image of an ellipse IS an ellipse, so this is exact (no bezier ring,
/// no new R4 exception), and the backend keeps its stroke align. See
/// [`crate::geometry::transformed::ellipse_axes_through`] for the derivation.
fn map_ellipse_arc(m: &super::Transform, arc: &EllipseArc) -> EllipseArc {
    let (rx, ry, rotation, theta, mirrored) =
        crate::geometry::transformed::ellipse_axes_through(m, arc.rx, arc.ry, arc.rotation);
    let sign = if mirrored { -1.0 } else { 1.0 };
    let (cx, cy) = m.apply_point(arc.cx, arc.cy);
    EllipseArc {
        cx,
        cy,
        rx,
        ry,
        rotation,
        start: sign * arc.start + theta,
        end: sign * arc.end + theta,
        ccw: arc.ccw != mirrored,
    }
}

impl Painter for MappedGeometry<'_> {
    fn supports(&self, cap: crate::painter::capability::Capability) -> bool {
        self.inner.supports(cap)
    }
    fn fill_path(&mut self, path: &[PathCommand], winding: FillRule, brush: &Brush, paint_alpha: f64) {
        let mapped = self.map_path(path);
        self.inner.fill_path(&mapped, winding, brush, paint_alpha);
    }
    fn stroke_path(&mut self, path: &[PathCommand], brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        let (mapped, style) = (self.map_path(path), self.style(stroke));
        self.inner.stroke_path(&mapped, brush, &style, paint_alpha);
    }
    /// A mapped rectangle is not axis-aligned in general, so it goes as a path.
    fn fill_rect(&mut self, rect: Rect, brush: &Brush, paint_alpha: f64) {
        self.fill_path(&rect_as_path(&rect), FillRule::NonZero, brush, paint_alpha);
    }
    fn stroke_rect(&mut self, rect: Rect, brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        self.stroke_path(&rect_as_path(&rect), brush, stroke, paint_alpha);
    }
    fn fill_ellipse_arc(&mut self, arc: &EllipseArc, winding: FillRule, brush: &Brush, paint_alpha: f64) {
        let mapped = map_ellipse_arc(&self.top(), arc);
        self.inner.fill_ellipse_arc(&mapped, winding, brush, paint_alpha);
    }
    fn stroke_ellipse_arc(&mut self, arc: &EllipseArc, brush: &Brush, stroke: &StrokeStyle, align: StrokeAlign, paint_alpha: f64) {
        let (mapped, style) = (map_ellipse_arc(&self.top(), arc), self.style(stroke));
        self.inner.stroke_ellipse_arc(&mapped, brush, &style, align, paint_alpha);
    }
    fn clip(&mut self, path: &[PathCommand], winding: FillRule) {
        let mapped = self.map_path(path);
        self.inner.clip(&mapped, winding);
    }
    fn push_state(&mut self, transform: super::Transform) {
        let (m, l) = (self.top(), *self.local.last().expect("MappedGeometry: unbalanced"));
        self.map.push(m.multiply(&transform));
        self.local.push(l.multiply(&transform));
        self.inner.push_state(super::Transform::IDENTITY);
    }
    fn pop_state(&mut self) {
        assert!(self.map.len() > 1, "MappedGeometry: pop_state below the wrapper");
        self.map.pop();
        self.local.pop();
        self.inner.pop_state();
    }
    fn push_group(&mut self, alpha: f64, blend: BlendMode) {
        self.inner.push_group(alpha, blend);
    }
    fn pop_group(&mut self) {
        self.inner.pop_group();
    }
    /// A mask's box stands in the frame it is pushed in, so it is mapped too.
    fn push_mask_layer(&mut self, mask: Mask) {
        self.inner.push_mask_layer(match mask {
            Mask::AlphaRevealOutsideBbox { bbox: b } => {
                let (x, y, w, h) = crate::geometry::element::aabb_through((b.x, b.y, b.w, b.h), &self.top());
                Mask::AlphaRevealOutsideBbox { bbox: Rect { x, y, w, h } }
            }
            other => other,
        });
    }
    fn pop_mask_layer(&mut self) {
        self.inner.pop_mask_layer();
    }
    fn push_isolated_layer(&mut self, alpha: f64, blend: BlendMode) {
        self.inner.push_isolated_layer(alpha, blend);
    }
    fn pop_isolated_layer(&mut self) {
        self.inner.pop_isolated_layer();
    }
    fn push_knockout_layer(&mut self) {
        self.inner.push_knockout_layer();
    }
    fn push_knockout_shape(&mut self) {
        self.inner.push_knockout_shape();
    }
    fn pop_knockout_shape(&mut self) {
        self.inner.pop_knockout_shape();
    }
    fn pop_knockout_layer(&mut self) {
        self.inner.pop_knockout_layer();
    }
    fn draw_text_run(&mut self, run: &TextRun, brush: &Brush, paint_alpha: f64) {
        let m = self.top();
        self.inner.push_state(m);
        self.inner.draw_text_run(run, brush, paint_alpha);
        self.inner.pop_state();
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
fn emit_outline_body(p: &mut dyn Painter, elem: &Element, eff: f64) {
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
    if let Some((brush, op)) = fill_paint(fill, grad, bbox) {
        p.fill_path(path, winding, &brush, eff * op);
    }
}

/// Emit a stroke of `path` honoring `s.align` via a build-time clip lowering
/// (contract: inside/outside stroke = 2× width clipped to the shape, exactly
/// today's `stroke_aligned`). Center is a bare `stroke_path`.
fn emit_path_stroke(p: &mut dyn Painter, path: &[PathCommand], brush: &Brush, s: &Stroke, eff: f64) {
    let alpha = eff * s.opacity;
    match s.align {
        StrokeAlign::Center => {
            p.stroke_path(path, brush, &stroke_style(s, s.width), alpha);
        }
        StrokeAlign::Inside => {
            // save · clip(path) · stroke(2×) · restore.
            p.push_state(super::Transform::IDENTITY);
            p.clip(path, FillRule::NonZero);
            p.stroke_path(path, brush, &stroke_style(s, s.width * 2.0), alpha);
            p.pop_state();
        }
        StrokeAlign::Outside => {
            // save · clip(path + huge rect, evenodd → outside) · stroke(2×) ·
            // restore. The compound clip path is caller-built (contract A5:
            // clip is path-only; the even-odd outside trick lives at the call
            // site).
            let mut clip_path = path.to_vec();
            clip_path.extend_from_slice(&huge_rect_path());
            p.push_state(super::Transform::IDENTITY);
            p.clip(&clip_path, FillRule::EvenOdd);
            p.stroke_path(path, brush, &stroke_style(s, s.width * 2.0), alpha);
            p.pop_state();
        }
    }
}

/// Resolve the fill paint: `(brush, paint_op)` or `None` when the element has
/// no fill. Mirrors `render.rs::apply_fill`'s decision order (gradient first,
/// then solid).
fn fill_paint(
    fill: Option<&Fill>,
    grad: Option<&Gradient>,
    bbox: (f64, f64, f64, f64),
) -> Option<(Brush, f64)> {
    if let Some(g) = grad {
        if let Some(brush) = resolve_gradient(g, bbox) {
            return Some((brush, fill.map(|f| f.opacity).unwrap_or(1.0)));
        }
    }
    fill.map(|f| (Brush::Solid(f.color), f.opacity))
}

/// Resolve the stroke brush: the stroke gradient (if renderable) else the
/// solid stroke color. Mirrors `render.rs::apply_stroke_with_gradient`.
///
/// RP1: `bbox` is the GEOMETRY box the legacy arm resolves the gradient on
/// (Rect passes `(x,y,w,h)`; Path passes `elem.bounds()`) — NOT blindly
/// `Element::bounds()`, which inflates by half the stroke width and would land
/// a gradient STROKE on the wrong endpoints. The caller supplies it.
fn stroke_brush(s: &Stroke, grad: Option<&Gradient>, bbox: (f64, f64, f64, f64)) -> Brush {
    if let Some(g) = grad {
        if let Some(brush) = resolve_gradient(g, bbox) {
            return brush;
        }
    }
    Brush::Solid(s.color)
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
    }
}

/// Build a `LinearGradient`/`RadialGradient` brush with endpoints resolved from
/// the element bbox + angle/aspect at BUILD time (contract R3: the Painter
/// never sees `angle`/`aspect_ratio`). Ports `render.rs::make_canvas_gradient`.
/// `None` for a freeform gradient or fewer than two stops.
fn resolve_gradient(g: &Gradient, bbox: (f64, f64, f64, f64)) -> Option<Brush> {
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
    match g.gtype {
        GradientType::Linear => {
            let cx = bx + bw / 2.0;
            let cy = by + bh / 2.0;
            let rad = g.angle.to_radians();
            let half_diag = (bw * bw + bh * bh).sqrt() / 2.0;
            let dx = rad.cos() * half_diag;
            let dy = -rad.sin() * half_diag; // canvas y is down
            Some(Brush::Linear(LinearGradient {
                x0: cx - dx,
                y0: cy - dy,
                x1: cx + dx,
                y1: cy + dy,
                stops,
            }))
        }
        GradientType::Radial => {
            let cx = bx + bw / 2.0;
            let cy = by + bh / 2.0;
            let r = (bw.max(bh) / 2.0) * (g.aspect_ratio / 100.0).max(0.01);
            Some(Brush::Radial(RadialGradient { x0: cx, y0: cy, r0: 0.0, x1: cx, y1: cy, r1: r, stops }))
        }
        GradientType::Freeform => None,
    }
}

// ---------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------

/// The circle/ellipse Bézier constant, `4/3 · (√2 − 1)`.
///
/// The value that makes a cubic meet a quarter-arc at both ends WITH MATCHING
/// TANGENTS. It is not a fitted constant and not a tuning knob: it falls out of
/// requiring the curve to pass through the arc's endpoints with the right
/// derivative, which is why the same digits appear in `geometry::pdf` and
/// `canvas::arrowheads` — three sites, one derivation.
// ⚰️ UNUSED SINCE RP3 RETIRED (council 2026-09-02): its only consumer was
// `ellipse_bezier_path`, deleted with the exception it served. Kept rather than
// deleted because `canvas::arrowheads` and `geometry::pdf` each carry their OWN
// copy of this literal, and this is the crate's one DERIVED copy -- its test
// checks it against 4/3·(√2−1). The consolidation is available, not taken here:
// RP3's scope is the ellipse stroke, not three call sites' constants.
#[allow(dead_code)]
pub(crate) const ELLIPSE_KAPPA: f64 = 0.5522847498307933;



/// A rect's outline as the path this renderer strokes for it (corner radii
/// included), for a caller that must map it (Release Transform, OFF).
pub(crate) fn rect_geometry_path(e: &RectElem) -> Vec<PathCommand> {
    rounded_rect_path(e.x, e.y, e.width, e.height, e.rx, e.ry)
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
    vec![
        PathCommand::MoveTo { x: x + rx, y },
        PathCommand::LineTo { x: x + w - rx, y },
        PathCommand::QuadTo { x1: x + w, y1: y, x: x + w, y: y + ry },
        PathCommand::LineTo { x: x + w, y: y + h - ry },
        PathCommand::QuadTo { x1: x + w, y1: y + h, x: x + w - rx, y: y + h },
        PathCommand::LineTo { x: x + rx, y: y + h },
        PathCommand::QuadTo { x1: x, y1: y + h, x, y: y + h - ry },
        PathCommand::LineTo { x, y: y + ry },
        PathCommand::QuadTo { x1: x, y1: y, x: x + rx, y },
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
fn huge_rect_path() -> [PathCommand; 5] {
    [
        PathCommand::MoveTo { x: -1e6, y: -1e6 },
        PathCommand::LineTo { x: 1e6, y: -1e6 },
        PathCommand::LineTo { x: 1e6, y: 1e6 },
        PathCommand::LineTo { x: -1e6, y: 1e6 },
        PathCommand::ClosePath,
    ]
}

#[cfg(test)]
mod tests;
