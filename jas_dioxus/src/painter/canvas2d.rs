//! [`Canvas2dPainter`] — the production Canvas2D backend for the [`Painter`]
//! seam. It maps 1:1 onto `web_sys::CanvasRenderingContext2d` call sequences.
//!
//! STATUS: WIRED, and EXECUTED. `canvas/render.rs` routes convertible leaf
//! paints through this painter (PH1/PH2) and, since PH4, a fully convertible
//! masked element through the A6 element bracket. The bodies are exercised in a
//! real browser by the `wasm-canvas` lane, not merely compile-checked.
//!
//! ⛔ THE PARAGRAPH THIS REPLACES SAID "SPIKE STATUS: COMPILE-CHECKED, not run
//! … NOT wired into `canvas/render.rs` — the FLIP is unratified, so production
//! conversion is forbidden." Every clause of that is now false: the wasm lane
//! runs these bodies (#46, #55), the leaf routes wired in PH1, the council
//! ratified the Painter-seam flip on 2026-08-29 and the Captain ruled the
//! production conversion GO on 2026-08-30. It is struck rather than softened,
//! because a stale prohibition in a module header is read as a live fence.
//!
//! What it demonstrates:
//! - every trait method has an obvious, allocation-light `ctx.*` lowering;
//! - the NON-ISOLATED group alpha (contract pin) is a plain multiply tracked in
//!   an owned stack — NOTHING is read back off the context (D3: the group-alpha
//!   getter dies);
//! - typed styles become CSS strings HERE and only here (R3/R5).

use super::{
    Brush, EllipseArc, FillRule, LinearGradient, Mask, Painter, PathCommand, RadialGradient, Rect,
    StrokeStyle, TextRun,
};
use crate::geometry::element::{BlendMode, Color, LineCap, LineJoin, StrokeAlign, Transform};
use crate::surface::web::{blend_mode_css, CompositeOp, WebSurface};
use crate::surface::PixelSurface;
use wasm_bindgen::JsValue;
use web_sys::{CanvasRenderingContext2d, CanvasWindingRule};

/// A [`Painter`] that draws onto a 2D canvas context. See module docs — STUB,
/// compile-checked only in this spike.
/// One open isolated layer (A6). The surface is a real offscreen canvas; the
/// alpha and blend were consumed at `push_isolated_layer` and are spent ONCE at
/// the closing composite.
enum LayerKind {
    /// A6 §3.1 — an isolated layer. `alpha`/`blend` are spent ONCE at the
    /// closing composite.
    Isolated { alpha: f64, blend: BlendMode },
    /// A6 §3.2 — the MASK ARTWORK surface of the enclosing isolated layer. It
    /// composites by UPDATING THE PARENT'S ALPHA CHANNEL under `law`, never by
    /// drawing the artwork's colour into the parent.
    Mask { law: Mask },
    /// A7 — the SHAPE artwork of the innermost knockout group's next child.
    /// Never lands: at `pop_knockout_shape` it becomes that group's `f`.
    KnockoutShape,
    /// A7 — the child surface `T`, seeded from the group's `B0`. Closed by
    /// the next shape push or the group's pop: `S ← (1−f)·S + [T − (1−f)·B0]`
    /// (A7.1).
    KnockoutChild,
}

/// One open knockout group (A7).
struct KnockoutGroup {
    /// `B0`: the parent surface as it stood at `push_knockout_layer`, copied.
    b0: WebSurface,
    /// `f` of the child currently open (set at `pop_knockout_shape`).
    shape: Option<WebSurface>,
    /// `layers.len()` at the push: the group's children sit at this depth.
    depth: usize,
}

/// Row 216, A7.1's declared limit as a GUARD (debug builds only: a readback of
/// the whole backdrop is too costly per frame in release). Route D is exact
/// only where `B0` is opaque or empty per pixel (addendum A7.1 §2); over a
/// partially transparent backdrop it errs by up to 124/255 (row 213). Every
/// walk today paints `B0` opaque (the pasteboard) or empty (the isolated
/// page), so this fires only for a NEW caller, an export onto a transparent
/// target, say, and names the limit it reached.
#[cfg(debug_assertions)]
fn refuse_partial_backdrop(b0: &WebSurface) {
    let (w, h) = b0.size();
    let Some(px) = b0.read_rgba(0, 0, w, h) else { return };
    if let Some(i) = px.chunks_exact(4).position(|p| p[3] != 0 && p[3] != 255) {
        panic!("A7.1 §2: a knockout group opened over a partially transparent backdrop \
                (pixel {} of {w}x{h}, alpha {}); Route D is exact only where B0 is opaque \
                or empty. Paint B0 opaque or empty first, or bring the limit to a ruling.",
               i, px[i * 4 + 3]);
    }
}

struct LayerTarget {
    /// The layer's offscreen surface — a caller-owned `WebSurface`, so the
    /// luminance law reaches it through the surface service and not through
    /// a raw pixel call of this backend's own.
    surface: WebSurface,
    kind: LayerKind,
    /// ⛔ THE OPEN-GROUP PRODUCT RESTARTS AT 1.0 INSIDE A LAYER (A6 §3.1), so
    /// the parent's stack is SET ASIDE here and restored at the pop. Without
    /// this the ancestor alpha would apply twice — once to the body inside the
    /// layer and again at the composite — which is D-α's exact shape, and the
    /// contract pins that factor to apply once.
    saved_group_alphas: Vec<f64>,
}

pub struct Canvas2dPainter<'a> {
    base: &'a CanvasRenderingContext2d,
    /// A6: the layer-target stack. Empty means "draw to the base context".
    /// D-β is why this is a STACK and not a cell: a nested layer must not be
    /// handed the surface its parent is still drawing into.
    layers: Vec<LayerTarget>,
    /// The transforms pushed by `push_state`, innermost last. ⛔ TRACKED HERE
    /// RATHER THAN READ BACK OFF THE CONTEXT — this file's standing rule, and A6
    /// needs it: a new isolated layer must open in the PARENT'S COORDINATE FRAME
    /// (§3.1), and a fresh offscreen canvas starts at identity. Replaying the
    /// open transforms onto it reproduces the frame exactly, and lets the canvas
    /// compose the matrices rather than this file doing it by hand.
    state_stack: Vec<Transform>,
    /// Opens that could not create a surface. Counted so every push still has
    /// a matching pop and the bracket stays balanced.
    failed_layers: usize,
    /// The open group alphas. The effective paint alpha is
    /// `product(group_alpha_stack) * paint_alpha` — the non-isolated compound
    /// (contract pin). Tracked here, never read back off the context.
    group_alpha_stack: Vec<f64>,
    /// ⛔ THE FRAME THE BASE CONTEXT WAS ALREADY IN WHEN THIS PAINTER WAS
    /// HANDED IT — `None` for a painter that owns its context from identity.
    ///
    /// PH4 (the production conversion) is why this exists, and the failure it
    /// prevents is total rather than subtle. `open_layer` builds a FRESH
    /// offscreen canvas, which starts at IDENTITY, and reproduces the frame by
    /// replaying [`Self::state_stack`]. That is exact for a painter that has
    /// seen every transform — the corpus driver and the browser tests, which
    /// start at identity. It is WRONG for production: `canvas/render.rs`
    /// establishes the view transform (pan/zoom) and every ancestor element's
    /// transform with raw `ctx.transform` calls this painter never saw, so the
    /// replay reproduces only the suffix and an isolated layer opens at the
    /// wrong origin and scale. The body would then be blitted back in device
    /// space — drawn in the wrong place, at full fidelity, with nothing
    /// reporting it.
    ///
    /// It is a CONSTRUCTOR PARAMETER, not a read-back, so this file's standing
    /// rule survives: the one place that reads a transform off a context is
    /// `canvas::render`, which already does exactly that for the legacy masked
    /// path (`read_ctx_transform`). The value crosses the seam explicitly.
    base_frame: Option<Transform>,
    /// A7: open knockout groups, innermost last. A group that could not copy
    /// its backdrop is `None` and degrades to ordinary compositing.
    knockouts: Vec<Option<KnockoutGroup>>,
    /// ⛔ A FAILED OPEN MUTES, IT NEVER LANDS THE SHAPE. When a knockout
    /// surface could not be made, the shape artwork draws under an EMPTY clip
    /// (a `save()` counted here, undone at `pop_knockout_shape`) so nothing of
    /// it paints, and the child body draws straight onto the parent: ordinary
    /// compositing, a wrong picture but never the opaque artwork on screen.
    muted_shapes: Vec<bool>,
}

impl<'a> Canvas2dPainter<'a> {
    pub fn new(ctx: &'a CanvasRenderingContext2d) -> Self {
        Self { base: ctx, layers: Vec::new(), state_stack: Vec::new(), failed_layers: 0, group_alpha_stack: Vec::new(), base_frame: None, knockouts: Vec::new(), muted_shapes: Vec::new() }
    }

    /// Run `f` on the context every drawing op currently uses (the innermost
    /// open surface, or the base). NOT a trait method: it is how the web's
    /// LEGACY walk draws a knockout child's body onto this backend's child
    /// surface `T` (A7, `canvas::render::draw_knockout_layers`), so the web
    /// has one implementation of the bracket and the body renders exactly as
    /// the legacy walk renders it everywhere else.
    pub fn with_target<R>(&self, f: impl FnOnce(&CanvasRenderingContext2d) -> R) -> R {
        f(self.target())
    }

    /// A7: a device-space copy of the current target (`B0`).
    fn copy_target(&self) -> Option<WebSurface> {
        let canvas = self.target().canvas()?;
        let (w, h) = (canvas.width(), canvas.height());
        if w == 0 || h == 0 {
            return None;
        }
        let copy = WebSurface::offscreen(w, h)?;
        let src = WebSurface::from_canvas(canvas)?;
        src.composite_onto(copy.ctx(), CompositeOp::Copy, 1.0);
        Some(copy)
    }

    /// A7.1: close the innermost group's open child, if one is open:
    /// `S ← (1−f)·S + [T − (1−f)·B0]` (coverage counts once), by Route D:
    ///
    /// 1. `Q'` = `B0` erased by `f` (destination-out), source-over an opaque
    ///    black kept inside `B0` (destination-in): colour `(1−f)·B0`, alpha
    ///    `α_B0`;
    /// 2. `T ← T` with `Q'` drawn under `difference`: for opaque operands
    ///    `|T − Q'| = T − Q'`, since `T ≥ (1−f)·B0`; where `B0` is empty,
    ///    `Q'` is empty and `T` is unchanged;
    /// 3. `S ← S·(1−f)` (destination-out), then `S ← S + T` (`lighter`).
    ///
    /// The bracket is already zero outside the shape, so A7's keep-inside-`f`
    /// pass is gone. Both platform behaviours this rests on (`difference` of
    /// two opaque pixels, and `lighter` saturating alpha at 1 with the colour
    /// sum intact) are measured exact within 1 by `canvas::render`'s
    /// `a7_plus_pixel_tests`. Source-over in place of `lighter` is a contract
    /// violation. ⚠️ Exact only where `B0` is opaque or empty per pixel
    /// (addendum A7.1 §2); a partially transparent `B0` is Route D's declared
    /// limit, not priced.
    fn close_knockout_child(&mut self) {
        let Some(Some(g)) = self.knockouts.last() else { return };
        let depth = g.depth;
        if self.layers.len() != depth + 1
            || !matches!(self.layers.last().map(|l| &l.kind), Some(LayerKind::KnockoutChild))
        {
            return;
        }
        let child = self.layers.pop().expect("checked above");
        self.group_alpha_stack = child.saved_group_alphas;
        let Some(Some(g)) = self.knockouts.last_mut() else { return };
        let Some(shape) = g.shape.take() else { return };
        match Self::backdrop_share(&g.b0, &shape) {
            Some(q) => q.composite_onto(child.surface.ctx(), CompositeOp::Blend(BlendMode::Difference), 1.0),
            // No scratch surface: keep T inside f, A7's first child term. Off
            // by f·(1−f)·B0 on antialiased edges only, where adding T
            // unsubtracted would add B0 everywhere outside the shape.
            None => shape.composite_onto(child.surface.ctx(), CompositeOp::DestinationIn, 1.0),
        }
        let parent = self.target();
        shape.composite_onto(parent, CompositeOp::DestinationOut, 1.0);
        child.surface.composite_onto(parent, CompositeOp::Plus, 1.0);
    }

    /// A7.1, Route D's `Q'`: `(1−f)·B0` in colour, alpha `α_B0` (black fills
    /// the share of `B0` that `f` erased). `None` when no surface can be made.
    fn backdrop_share(b0: &WebSurface, shape: &WebSurface) -> Option<WebSurface> {
        let (w, h) = b0.size();
        let q = WebSurface::offscreen(w, h)?;
        q.ctx().set_fill_style_str("#000");
        q.ctx().fill_rect(0.0, 0.0, w as f64, h as f64);
        b0.composite_onto(q.ctx(), CompositeOp::DestinationIn, 1.0);
        let erased = WebSurface::offscreen(w, h)?;
        b0.composite_onto(erased.ctx(), CompositeOp::Copy, 1.0);
        shape.composite_onto(erased.ctx(), CompositeOp::DestinationOut, 1.0);
        erased.composite_onto(q.ctx(), CompositeOp::Blend(BlendMode::Normal), 1.0);
        Some(q)
    }

    /// As [`Self::new`], but told the world transform `ctx` is ALREADY in.
    ///
    /// Use this whenever the context was positioned by a caller outside this
    /// painter and the painter may open a layer — that is, from production.
    /// See [`Self::base_frame`] for what goes wrong without it.
    pub fn at_frame(ctx: &'a CanvasRenderingContext2d, frame: Transform) -> Self {
        Self { base_frame: Some(frame), ..Self::new(ctx) }
    }

    /// The context every drawing op must use: the innermost open layer, or the
    /// base surface. ⛔ NOTHING may reference `self.base` directly except this —
    /// a single `self.base` left in a draw method would paint THROUGH an open
    /// layer onto the parent, which is invisible in a golden and obvious on
    /// screen.
    fn target(&self) -> &CanvasRenderingContext2d {
        self.layers.last().map(|l| l.surface.ctx()).unwrap_or(self.base)
    }

    /// A6 §3.1: open an isolated layer. A fresh transparent surface the size of
    /// the current target, in the same coordinate frame.
    fn open_layer(&mut self, kind: LayerKind) -> Option<()> {
        let cur = self.target();
        let base_canvas = cur.canvas()?;
        let (w, h) = (base_canvas.width(), base_canvas.height());
        if w == 0 || h == 0 {
            return None;
        }
        let surface = WebSurface::offscreen(w, h)?;
        let ctx = surface.ctx();
        // §3.1: the layer opens in the parent's coordinate frame. Replay the
        // open transforms in order; the canvas composes them.
        // ⛔ SEEDED WITH THE FRAME THE BASE CONTEXT ARRIVED IN, when there is
        // one. The replay below can only reproduce what THIS painter pushed; a
        // production caller has already applied the view transform and every
        // ancestor element transform with raw `ctx.*` calls. See `base_frame`.
        if let Some(t) = self.base_frame {
            let _ = ctx.transform(t.a, t.b, t.c, t.d, t.e, t.f);
        }
        for t in &self.state_stack {
            let _ = ctx.transform(t.a, t.b, t.c, t.d, t.e, t.f);
        }
        self.layers.push(LayerTarget {
            surface,
            kind,
            // the open-group product restarts at 1.0 inside the layer
            saved_group_alphas: std::mem::take(&mut self.group_alpha_stack),
        });
        Some(())
    }

    /// Product of the open group alphas (1.0 with no group open).
    fn group_alpha(&self) -> f64 {
        self.group_alpha_stack.iter().copied().product()
    }

    /// Set `globalAlpha` to the effective compound value for a paint.
    fn apply_alpha(&self, paint_alpha: f64) {
        self.target().set_global_alpha(self.group_alpha() * paint_alpha);
    }

    fn set_fill_brush(&self, brush: &Brush) {
        match brush {
            Brush::Solid(c) => self.target().set_fill_style_str(&css_color(c)),
            Brush::Linear(g) => {
                if let Some(cg) = self.linear_gradient(g) {
                    self.target().set_fill_style_canvas_gradient(&cg);
                }
            }
            Brush::Radial(g) => {
                if let Some(cg) = self.radial_gradient(g) {
                    self.target().set_fill_style_canvas_gradient(&cg);
                }
            }
            Brush::Again(a) => self.set_fill_brush(&a.said()),
        }
    }

    fn set_stroke_brush(&self, brush: &Brush) {
        match brush {
            Brush::Solid(c) => self.target().set_stroke_style_str(&css_color(c)),
            Brush::Linear(g) => {
                if let Some(cg) = self.linear_gradient(g) {
                    self.target().set_stroke_style_canvas_gradient(&cg);
                }
            }
            Brush::Radial(g) => {
                if let Some(cg) = self.radial_gradient(g) {
                    self.target().set_stroke_style_canvas_gradient(&cg);
                }
            }
            Brush::Again(a) => self.set_stroke_brush(&a.said()),
        }
    }

    fn linear_gradient(&self, g: &LinearGradient) -> Option<web_sys::CanvasGradient> {
        let cg = self.target().create_linear_gradient(g.x0, g.y0, g.x1, g.y1);
        for s in &g.stops {
            let _ = cg.add_color_stop(s.offset as f32, &css_color(&s.color));
        }
        Some(cg)
    }

    fn radial_gradient(&self, g: &RadialGradient) -> Option<web_sys::CanvasGradient> {
        let cg = self
            .target()
            .create_radial_gradient(g.x0, g.y0, g.r0, g.x1, g.y1, g.r1)
            .ok()?;
        for s in &g.stops {
            let _ = cg.add_color_stop(s.offset as f32, &css_color(&s.color));
        }
        Some(cg)
    }

    fn apply_stroke_style(&self, s: &StrokeStyle) {
        self.target().set_line_width(s.width);
        self.target().set_line_cap(cap_str(s.cap));
        self.target().set_line_join(join_str(s.join));
        self.target().set_miter_limit(s.miter);
        let arr = js_sys::Array::new();
        for d in &s.dash {
            arr.push(&JsValue::from_f64(*d));
        }
        let _ = self.target().set_line_dash(&arr);
        self.target().set_line_dash_offset(if s.dash.is_empty() { 0.0 } else { s.dash_offset });
    }

    fn build_path(&self, path: &[PathCommand]) {
        self.target().begin_path();
        for cmd in path {
            match *cmd {
                PathCommand::MoveTo { x, y } => self.target().move_to(x, y),
                PathCommand::LineTo { x, y } => self.target().line_to(x, y),
                PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                    self.target().bezier_curve_to(x1, y1, x2, y2, x, y)
                }
                PathCommand::QuadTo { x1, y1, x, y } => self.target().quadratic_curve_to(x1, y1, x, y),
                PathCommand::ClosePath => self.target().close_path(),
                // SmoothCurveTo/SmoothQuadTo/ArcTo fall back to line_to, exactly
                // as today's `render::build_path` does (a known simplification
                // tracked for a later phase; preserved here for 1:1 fidelity).
                PathCommand::SmoothCurveTo { x, y, .. }
                | PathCommand::SmoothQuadTo { x, y }
                | PathCommand::ArcTo { x, y, .. } => self.target().line_to(x, y),
            }
        }
    }

    fn build_ellipse(&self, a: &EllipseArc) {
        self.target().begin_path();
        // Full circle (rx == ry, rotation 0) uses arc; the general case uses
        // ellipse. Both are the missing-circle primitive the v1 IR lacked.
        let _ = self.target().ellipse_with_anticlockwise(
            a.cx, a.cy, a.rx, a.ry, a.rotation, a.start, a.end, a.ccw,
        );
    }
}

fn winding(w: FillRule) -> CanvasWindingRule {
    match w {
        FillRule::NonZero => CanvasWindingRule::Nonzero,
        FillRule::EvenOdd => CanvasWindingRule::Evenodd,
    }
}

/// Collect start points of subpaths that contain at least one drawing segment or
/// `ClosePath` yet stay at their starting point (zero geometric length, SVG 2
/// §13.5.4 / Row 592b). Bare `MoveTo` commands with no following segment are
/// ignored, matching Chrome.
fn zero_length_subpaths(path: &[PathCommand]) -> Vec<(f64, f64)> {
    const EPS: f64 = 1e-9;
    let mut out = Vec::new();
    let mut start: Option<(f64, f64)> = None;
    let mut has_seg = false;
    let mut zero = true;
    let same = |a: (f64, f64), x: f64, y: f64| (x - a.0).hypot(y - a.1) <= EPS;
    for cmd in path {
        match *cmd {
            PathCommand::MoveTo { x, y } => {
                if let Some(p) = start {
                    if has_seg && zero {
                        out.push(p);
                    }
                }
                start = Some((x, y));
                has_seg = false;
                zero = true;
            }
            PathCommand::LineTo { x, y } | PathCommand::SmoothQuadTo { x, y } => {
                if let Some(p) = start {
                    has_seg = true;
                    if !same(p, x, y) {
                        zero = false;
                    }
                }
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                if let Some(p) = start {
                    has_seg = true;
                    if !same(p, x1, y1) || !same(p, x, y) {
                        zero = false;
                    }
                }
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                if let Some(p) = start {
                    has_seg = true;
                    if !same(p, x1, y1) || !same(p, x2, y2) || !same(p, x, y) {
                        zero = false;
                    }
                }
            }
            PathCommand::SmoothCurveTo { x2, y2, x, y } => {
                if let Some(p) = start {
                    has_seg = true;
                    if !same(p, x2, y2) || !same(p, x, y) {
                        zero = false;
                    }
                }
            }
            PathCommand::ArcTo { x, y, .. } => {
                if let Some(p) = start {
                    has_seg = true;
                    if !same(p, x, y) {
                        zero = false;
                    }
                }
            }
            PathCommand::ClosePath => {
                if start.is_some() {
                    has_seg = true;
                }
            }
        }
    }
    if let Some(p) = start {
        if has_seg && zero {
            out.push(p);
        }
    }
    out
}

impl Painter for Canvas2dPainter<'_> {
    /// ⚖️ THIS BACKEND ANSWERS YES — AND THE FIXTURES SAY SO, NOT THIS COMMENT.
    ///
    /// * `IsolatedLayers` — the layer-target stack landed in #47;
    /// * `MaskLayers` — push/pop_mask_layer EXECUTE since #55;
    /// * `NonNormalBlend` — and this answer is now LOAD-BEARING, so it is stated
    ///   with where to check it: `push_group` sets the CSS composite operation
    ///   (`surface::web::blend_mode_css`, the one copy), AND `pop_isolated_layer`
    ///   reads the layer's own blend back out of `LayerKind::Isolated` and
    ///   composites under it before restoring `source-over`. Both carriers are
    ///   honoured — the blend reaches a point of USE here, not merely a point of
    ///   storage, and `a_groups_blend_mode_reaches_the_primitives_inside_it`
    ///   is where the first carrier is checked in pixels.
    ///
    /// The corpus driver below
    /// ([`tests::every_recorded_scene_replays_through_canvas2d`]) drives all 20
    /// recorded scenes through this impl IN A REAL BROWSER and asserts that
    /// nothing is refused; the arm right after it asserts that this answer
    /// AGREES with what that driver measured. A wrong answer here reds there.
    fn supports(&self, _cap: crate::painter::capability::Capability) -> bool {
        true
    }

    fn fill_path(&mut self, path: &[PathCommand], w: FillRule, brush: &Brush, paint_alpha: f64) {
        self.build_path(path);
        self.set_fill_brush(brush);
        self.apply_alpha(paint_alpha);
        self.target().fill_with_canvas_winding_rule(winding(w));
    }

    fn stroke_path(&mut self, path: &[PathCommand], brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        // Order: style → alpha → path → stroke. This MATCHES `render.rs`'s
        // stroke bodies (apply_stroke sets style; then set_global_alpha; then
        // begin_path/…; then stroke), so the emitted `ctx.*` sequence is
        // byte-identical for the PH1 Line conversion. (Path construction and
        // style-setting are independent, so this reorder is display-list
        // equivalent for every other caller too.)
        self.set_stroke_brush(brush);
        self.apply_stroke_style(stroke);
        self.apply_alpha(paint_alpha);
        // Row 629: open zero-length square-cap subpaths as tiny horizontal
        // segments so Canvas2D strokes them as upright squares in one pass
        // without double-painting overlapping faded strokes.
        let opened = if stroke.cap == LineCap::Square {
            crate::painter::open_zero_length_subpaths(path, stroke.cap, stroke.width)
        } else {
            std::borrow::Cow::Borrowed(path)
        };
        self.build_path(&opened);
        self.target().stroke();
        // Row 592(b): HTML Canvas2D drops zero-length subpaths before stroking,
        // whereas SVG (and Chrome/CoreGraphics/Direct2D) draws a round cap
        // of diameter `stroke.width` when a subpath has at least one segment/close
        // and zero geometric length.
        if stroke.width > 0.0 && stroke.cap == LineCap::Round {
            let dots = zero_length_subpaths(path);
            if !dots.is_empty() {
                let r = stroke.width * 0.5;
                self.set_fill_brush(brush);
                self.apply_alpha(paint_alpha);
                for (x, y) in dots {
                    self.target().begin_path();
                    let _ = self.target().ellipse(
                        x, y, r, r, 0.0, 0.0, std::f64::consts::TAU,
                    );
                    self.target().fill();
                }
            }
        }
    }

    fn fill_rect(&mut self, r: Rect, brush: &Brush, paint_alpha: f64) {
        self.set_fill_brush(brush);
        self.apply_alpha(paint_alpha);
        self.target().fill_rect(r.x, r.y, r.w, r.h);
    }

    fn stroke_rect(&mut self, r: Rect, brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        self.set_stroke_brush(brush);
        self.apply_stroke_style(stroke);
        self.apply_alpha(paint_alpha);
        self.target().stroke_rect(r.x, r.y, r.w, r.h);
    }

    fn fill_ellipse_arc(&mut self, arc: &EllipseArc, w: FillRule, brush: &Brush, paint_alpha: f64) {
        self.build_ellipse(arc);
        self.set_fill_brush(brush);
        self.apply_alpha(paint_alpha);
        self.target().fill_with_canvas_winding_rule(winding(w));
    }

    /// ⭐ THE ALIGNMENT IS DONE HERE, ON THE TRUE CONIC (council 2026-09-02,
    /// EXACT ELLIPSE EVERYWHERE). It used to be lowered by the caller into a
    /// four-cubic bézier ring, which was contract R4's one named exception;
    /// canvas has `ellipse()`, which IS the conic, so nothing is approximated.
    ///
    /// Inside/outside is the same trick a path stroke uses — clip, then stroke
    /// at 2× width so half the pen lands outside the clip and is discarded —
    /// except the clip region is built from `ellipse()` rather than from a
    /// path approximating one.
    fn stroke_ellipse_arc(&mut self, arc: &EllipseArc, brush: &Brush, stroke: &StrokeStyle, align: StrokeAlign, paint_alpha: f64) {
        if align != StrokeAlign::Center {
            self.target().save();
            self.build_ellipse(arc);
            if align == StrokeAlign::Outside {
                // ⛔ THE OUTSIDE REGION IS THE EVEN-ODD COMPLEMENT, and it is
                // built the way amendment A5's own note describes the
                // outside-stroke trick: a huge rect plus the shape, clipped
                // even-odd. The ELLIPSE half of that compound is still exact —
                // which is the whole point — and the rect half is exact by
                // construction.
                self.target().rect(-1.0e7, -1.0e7, 2.0e7, 2.0e7);
                self.target().clip_with_canvas_winding_rule(CanvasWindingRule::Evenodd);
            } else {
                self.target().clip_with_canvas_winding_rule(CanvasWindingRule::Nonzero);
            }
            self.build_ellipse(arc);
            self.set_stroke_brush(brush);
            self.apply_stroke_style(stroke);
            self.target().set_line_width(stroke.width * 2.0);
            self.apply_alpha(paint_alpha);
            self.target().stroke();
            self.target().restore();
            return;
        }
        self.build_ellipse(arc);
        self.set_stroke_brush(brush);
        self.apply_stroke_style(stroke);
        self.apply_alpha(paint_alpha);
        self.target().stroke();
    }

    fn clip(&mut self, path: &[PathCommand], w: FillRule) {
        self.build_path(path);
        self.target().clip_with_canvas_winding_rule(winding(w));
    }

    fn push_state(&mut self, transform: Transform) {
        self.state_stack.push(transform);
        self.target().save();
        let _ = self.target().transform(
            transform.a, transform.b, transform.c, transform.d, transform.e, transform.f,
        );
    }

    fn pop_state(&mut self) {
        self.state_stack.pop();
        self.target().restore();
    }

    fn push_group(&mut self, alpha: f64, blend: BlendMode) {
        // save() scopes the composite op so pop_group restores the parent's
        // without a read-back. The alpha is a plain multiply on our own stack
        // (non-isolated compound — the contract pin).
        self.target().save();
        let _ = self.target().set_global_composite_operation(blend_mode_css(blend));
        self.group_alpha_stack.push(alpha);
    }

    fn pop_group(&mut self) {
        self.group_alpha_stack.pop();
        self.target().restore();
    }

    fn push_mask_layer(&mut self, mask: Mask) {
        // ⛔ LEGAL ONLY INSIDE AN ISOLATED LAYER (A6 §3.2). Outside one there is
        // no surface whose alpha this could update, and the op was semantically
        // vacant before the amendment. The contract permits an impl to panic;
        // this one does, loudly, rather than painting something plausible.
        //
        // A FAILED enclosing open counts as "no layer": `failed_layers` means
        // the body is drawing straight onto the parent, and clipping the parent
        // by this mask would erase artwork the layer was supposed to isolate.
        // The mask is dropped and BALANCED instead -- the same choice
        // push_isolated_layer already makes for its own failed opens.
        if self.failed_layers > 0 || !matches!(
            self.layers.last().map(|l| &l.kind), Some(LayerKind::Isolated { .. })
        ) {
            if self.layers.is_empty() && self.failed_layers == 0 {
                panic!("push_mask_layer outside an isolated layer -- A6 §3.2 \
                        forbids it; the mask has no surface to clip");
            }
            self.failed_layers += 1;
            return;
        }
        if self.open_layer(LayerKind::Mask { law: mask }).is_none() {
            self.failed_layers += 1;
        }
    }

    fn pop_mask_layer(&mut self) {
        if self.failed_layers > 0 {
            self.failed_layers -= 1;
            return;
        }
        let Some(layer) = self.layers.pop() else { return };
        let LayerKind::Mask { law } = layer.kind else {
            panic!("pop_mask_layer with an ISOLATED layer open -- brackets must nest (A6 §3.2)");
        };
        self.group_alpha_stack = layer.saved_group_alphas;

        // ⛔ THE MASK UPDATES THE PARENT'S ALPHA IN PLACE -- it never draws its
        // own colour into the parent. Every law below is a composite operation
        // chosen so the artwork contributes ONLY through the destination's
        // alpha channel:
        //
        //   LuminanceClipIn        α_S ← α_S · M, M = A·(0.299R+0.587G+0.114B)/255
        //   AlphaClipOut           α_S ← α_S · (1 − M), raw A
        //   AlphaRevealOutsideBbox α_S ← α_S · M inside bbox, unchanged outside
        //
        // BT.601 is normative for the luminance law (§A6), and the promotion is
        // the surface service's -- the SAME function the legacy path uses, not
        // a second implementation that could drift from it. (It used to be
        // reached INSIDE `canvas::render`, a backend depending on the web-only
        // walk it is meant to replace; `surface` is host-independent.)
        let (w, h) = layer.surface.size();
        if w == 0 || h == 0 {
            return;
        }
        if matches!(law, Mask::LuminanceClipIn) {
            // Promote on the MASK surface, in device space, before the blit.
            // get_image_data ignores the ctx transform, which is what we want:
            // this is a per-pixel channel rewrite, not a drawing operation.
            if crate::surface::promote_to_luminance(&layer.surface, 0, 0, w, h).is_none() {
                // ⚠️ FAIL SOFT, LIKE LEGACY. If ImageData is unavailable the
                // legacy path falls back to the raw-alpha composite rather than
                // dropping the mask; an unmasked element is a worse lie than a
                // slightly wrong mask. The fallthrough below does exactly that.
            }
        }

        let parent = self.target();
        // ⛔ THE OUTER save/restore IS FOR THE CLIP, AND FOR NOTHING ELSE NOW.
        // The bbox arm sets a clip under the CURRENT transform, and only a
        // save/restore can take it off again. The composite's transform, alpha
        // and operation are scoped by `composite_onto`'s own save/restore, which
        // is what retired the manual `prev_alpha` dance that used to live here.
        //
        // ⚠️ MEASURED 2026-09-02: DELETING THIS `save()` KILLS NO TEST, AND IT
        // STAYS ANYWAY. `parent` here is the enclosing ISOLATED LAYER's surface;
        // a clip leaked onto it lands on a canvas `pop_isolated_layer` then
        // composites WHOLE (a device-space drawImage, which no clip on the
        // source affects) and discards, and A6 §3.2 forbids painting in the
        // window between the two pops. So this is defensive depth whose
        // unobservability rests on a rule kept somewhere else — which is exactly
        // the kind of code that must not ALSO be written as if it knew the rule.
        // See `a_reveal_bbox_mask_does_not_leak_its_clip_onto_the_next_element`
        // for the surviving mutant, recorded with its reason.
        let _ = parent.save();
        let op = match law {
            Mask::LuminanceClipIn => CompositeOp::DestinationIn,
            Mask::AlphaClipOut => CompositeOp::DestinationOut,
            Mask::AlphaRevealOutsideBbox { bbox } => {
                // The bbox arrives precomputed (§3.3) as the bounds OF the
                // transformed mask subtree, already in THIS frame — the frame
                // the layer was pushed in, where the clip is applied (the
                // ruled contract, 2026-08-31).
                // Clip UNDER the current transform so the rect lands where the
                // document says; the service resets to device space for the
                // blit, and a clip is rasterised into device space when it is
                // SET, so it still holds after that reset. Outside the clip the
                // parent's alpha is untouched, which is the whole point of this
                // law.
                let _ = parent.begin_path();
                parent.rect(bbox.x, bbox.y, bbox.w, bbox.h);
                parent.clip();
                CompositeOp::DestinationIn
            }
        };
        // ⚖️ ALPHA 1.0, AND IT IS NOT A DEFAULT: a mask application is a CHANNEL
        // UPDATE, not an alpha-weighted blit, so it runs at 1.0 whatever the
        // open groups carry.
        layer.surface.composite_onto(parent, op, 1.0);
        let _ = parent.restore();
        // The parent's operation is forced back rather than merely restored,
        // exactly as before this refactor: `restore()` above already returns it,
        // and this line is kept because changing it would be a behaviour change
        // dressed as a cleanup.
        let _ = parent.set_global_composite_operation("source-over");
    }

    fn push_isolated_layer(&mut self, alpha: f64, blend: BlendMode) {
        // ⛔ A FAILED OPEN MUST NOT SILENTLY DRAW ON THE PARENT. If the surface
        // cannot be made, the body would composite against the backdrop it was
        // supposed to be isolated from — visibly wrong and invisible to a
        // display-list golden. Push a layer whose ctx IS the parent only when we
        // succeeded; otherwise record the failure so the matching pop is still
        // balanced and simply composites nothing.
        if self.open_layer(LayerKind::Isolated { alpha, blend }).is_none() {
            self.failed_layers += 1;
        }
    }

    fn pop_isolated_layer(&mut self) {
        if self.failed_layers > 0 {
            self.failed_layers -= 1;
            return;
        }
        let Some(layer) = self.layers.pop() else { return };
        // ⛔ THE BRACKETS STRICTLY NEST (§3.2). Closing an isolated layer while a
        // mask bracket is still open would composite the ARTWORK as if it were
        // the layer — silently, and invisibly to a display-list golden.
        let LayerKind::Isolated { alpha: layer_alpha, blend: layer_blend } = layer.kind else {
            panic!("pop_isolated_layer with a MASK layer open -- brackets must nest (A6 §3.2)");
        };
        // restore the parent's open-group product before computing the composite
        self.group_alpha_stack = layer.saved_group_alphas;
        let parent = self.target();
        // A6 §3.3: effective alpha = open-group product AT THE PUSH SITE × the
        // layer's own alpha, applied ONCE, under the layer's blend. The layer
        // already carries the world transform, so the blit is in device space --
        // which is what the service does, and why it is the service.
        //
        // ⚖️ `CompositeOp::Blend(mode).css()` IS `blend_mode_css(mode)`, the same
        // function this site used to call directly; the enum is not a second
        // vocabulary, it is the one place the three composite kinds are named.
        layer.surface.composite_onto(
            parent,
            CompositeOp::Blend(layer_blend),
            self.group_alpha() * layer_alpha,
        );
        // Forced back rather than merely restored, exactly as before this
        // refactor -- see the note in `pop_mask_layer`.
        let _ = parent.set_global_composite_operation("source-over");
    }

    /// A7: fix `B0` — a device-space copy of the current target. `S` is the
    /// target itself, updated in place per child, so the group's pop
    /// composites nothing of its own.
    fn push_knockout_layer(&mut self) {
        let group = self.copy_target().map(|b0| KnockoutGroup { b0, shape: None, depth: self.layers.len() });
        #[cfg(debug_assertions)]
        if let Some(g) = &group {
            refuse_partial_backdrop(&g.b0);
        }
        self.knockouts.push(group);
    }

    /// A7: close the open child (if any), then open the shape surface: fresh,
    /// transparent, in the parent's frame, alpha context 1.0 (`open_layer`
    /// restarts the group product, as for A6's mask bracket).
    fn push_knockout_shape(&mut self) {
        self.close_knockout_child();
        let live = matches!(self.knockouts.last(), Some(Some(_)))
            && self.open_layer(LayerKind::KnockoutShape).is_some();
        if !live {
            // Muted: an empty clip, so the shape artwork paints nothing.
            let t = self.target();
            t.save();
            t.begin_path();
            t.clip();
        }
        self.muted_shapes.push(!live);
    }

    /// A7: `f` = the shape artwork's raw alpha; open the child surface
    /// `T ← B0`. The body draws on `T` NON-isolated: the open-group product
    /// is the one at the bracket, unchanged.
    fn pop_knockout_shape(&mut self) {
        if self.muted_shapes.pop().unwrap_or(true) {
            self.target().restore();
            return;
        }
        let Some(shape) = self.layers.pop() else { return };
        let LayerKind::KnockoutShape = shape.kind else {
            panic!("pop_knockout_shape with another bracket open -- brackets must nest (A7)");
        };
        self.group_alpha_stack = shape.saved_group_alphas;
        let product = self.group_alpha_stack.clone();
        if self.open_layer(LayerKind::KnockoutChild).is_none() {
            // No child surface: the body draws on the parent (ordinary
            // compositing), and the shape is dropped with it.
            return;
        }
        // NON-isolated: the body keeps the open-group product.
        self.group_alpha_stack = product;
        let Some(Some(g)) = self.knockouts.last_mut() else { return };
        let child = self.layers.last().expect("just opened");
        g.b0.composite_onto(child.surface.ctx(), CompositeOp::Copy, 1.0);
        g.shape = Some(shape.surface);
    }

    /// A7: close the last child and the group.
    fn pop_knockout_layer(&mut self) {
        self.close_knockout_child();
        self.knockouts.pop();
    }

    fn draw_text_run(&mut self, run: &TextRun, brush: &Brush, paint_alpha: f64) {
        self.set_fill_brush(brush);
        self.apply_alpha(paint_alpha);
        match run {
            TextRun::FastRun { font, size, text, letter_spacing, x, y } => {
                let [style, weight, family] = crate::geometry::pdf_faces::parts(font);
                self.target().set_font(&crate::text_measure::font_string(style, weight, *size, family));
                // Node 15: the spacing is the canvas `letterSpacing`, set as the
                // legacy renderer sets it (a Reflect set: the property is newer
                // than the web-sys binding), and put back to 0 after the draw so
                // it never leaks into a later run.
                if *letter_spacing != 0.0 {
                    let ctx: &wasm_bindgen::JsValue = self.target().as_ref();
                    let _ = js_sys::Reflect::set(ctx, &"letterSpacing".into(), &format!("{letter_spacing}px").into());
                    let _ = self.target().fill_text(text, *x, *y);
                    let _ = js_sys::Reflect::set(ctx, &"letterSpacing".into(), &"0px".into());
                } else {
                    let _ = self.target().fill_text(text, *x, *y);
                }
            }
            TextRun::PlacedGlyphs { .. } => {
                // DEFERRED — placed-glyph shaping (skrifa cmap) is PH3 net-new
                // work. UNREACHABLE in production by construction: all text is
                // routed to the legacy raw-ctx path (element_needs_legacy), and
                // the PH1 conversion emits only stroke_path. The panic is the
                // loud guard if that invariant is ever violated.
                unimplemented!("PlacedGlyphs is PH3; text must stay on the legacy path");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Typed-style → CSS lowering. This is the ONLY place colors become strings
// (R3/R5). Mirrors today's `render::css_color` byte-for-byte.
// ---------------------------------------------------------------------------

fn css_color(c: &Color) -> String {
    let (r, g, b, a) = c.to_rgba();
    if a >= 1.0 {
        format!("rgb({},{},{})", (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
    } else {
        format!("rgba({},{},{},{})", (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, a)
    }
}

fn cap_str(c: LineCap) -> &'static str {
    match c { LineCap::Butt => "butt", LineCap::Round => "round", LineCap::Square => "square" }
}
fn join_str(j: LineJoin) -> &'static str {
    match j { LineJoin::Miter => "miter", LineJoin::Round => "round", LineJoin::Bevel => "bevel" }
}

// ⛔ THE BLEND TABLE IS NOT HERE, AND IT USED TO BE. This file carried its own
// 16-arm `blend_css` — a second, ungated copy of `surface::web::blend_mode_css`,
// which `canvas::render` already used and which a native test pins across ALL
// SIXTEEN variants (`blend_mode_css_maps_all_sixteen_variants`). The 2026-09-02
// census found the duplicate the way it finds everything: a mutant mis-mapping
// one of its rows survived the entire browser lane, because the only caller of
// the copy is `push_group` and no pixel test read it. Routing the call site at
// the one copy puts this backend's blend lowering under a gate that already
// exists, instead of asking for a seventeenth fixture.


// ═══════════════════════════════════════════════════════════════════════════
// A6 LAYER TESTS — in a real browser, via the harness added in #46.
//
// ⛔ THESE COULD NOT HAVE BEEN WRITTEN A DAY AGO. Until the wasm lane existed
// there was no way to execute this file at all, so `push_isolated_layer` shipped
// as `unimplemented!()` and the contract's alpha law had no producer to check.
// The law below (§3.3) is the one D-α got wrong: the layer's own alpha applies
// ONCE, at the composite, times the open-group product.
// ═══════════════════════════════════════════════════════════════════════════
/// THE BROWSER PROBE — one copy of the three helpers every pixel arm in this
/// file needs. They were private to `a6_layer_tests` until the census below
/// grew a second module that needs exactly the same three; a second copy of a
/// probe is how two lanes start measuring two different things.
#[cfg(all(test, target_arch = "wasm32"))]
mod browser_probe {
    use super::CanvasRenderingContext2d;
    use wasm_bindgen::JsCast;

    pub(super) fn surface(w: u32, h: u32) -> (web_sys::HtmlCanvasElement, CanvasRenderingContext2d) {
        let doc = web_sys::window().unwrap().document().unwrap();
        let c: web_sys::HtmlCanvasElement =
            doc.create_element("canvas").unwrap().unchecked_into();
        c.set_width(w);
        c.set_height(h);
        let ctx: CanvasRenderingContext2d =
            c.get_context("2d").unwrap().unwrap().unchecked_into();
        (c, ctx)
    }

    pub(super) fn alpha_at(ctx: &CanvasRenderingContext2d, x: f64, y: f64) -> u8 {
        ctx.get_image_data(x, y, 1.0, 1.0).unwrap().data()[3]
    }

    pub(super) fn rgba_at(ctx: &CanvasRenderingContext2d, x: f64, y: f64) -> (u8, u8, u8, u8) {
        let d = ctx.get_image_data(x, y, 1.0, 1.0).unwrap().data();
        (d[0], d[1], d[2], d[3])
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod a6_layer_tests {
    use super::browser_probe::{alpha_at, rgba_at, surface};
    use super::*;
    use crate::geometry::element::Color;
    use crate::painter::capability::{Capability, Caps};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    /// A masked body: red over the whole surface, then a mask bracket whose
    /// artwork is `paint` — run through the REAL bracket, so every assertion
    /// below is about the shipped code path and not a fixture of the test's.
    fn masked(law: Mask, paint: impl Fn(&mut Canvas2dPainter))
        -> (web_sys::HtmlCanvasElement, CanvasRenderingContext2d) {
        let (c, ctx) = surface(8, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.push_isolated_layer(1.0, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                        &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
            p.push_mask_layer(law);
            paint(&mut p);
            p.pop_mask_layer();
            p.pop_isolated_layer();
        }
        (c, ctx)
    }

    fn white(p: &mut Canvas2dPainter, x: f64, w: f64) {
        p.fill_rect(Rect { x, y: 0.0, w, h: 8.0 }, &Brush::Solid(Color::WHITE), 1.0);
    }
    fn black(p: &mut Canvas2dPainter, x: f64, w: f64) {
        p.fill_rect(Rect { x, y: 0.0, w, h: 8.0 }, &Brush::Solid(Color::BLACK), 1.0);
    }

    /// ⛔⛔ THE LAYER MUST OPEN IN THE FRAME THE BASE CONTEXT ARRIVED IN.
    ///
    /// PH4's blocker, in pixels. `open_layer` builds a FRESH canvas — identity
    /// transform — and reproduces the frame by replaying the transforms THIS
    /// painter was told about. A production caller has already applied the view
    /// transform and every ancestor element transform with raw `ctx.*` calls
    /// the painter never saw, so the replay reproduces only the suffix: the
    /// layer draws at the wrong origin and is then blitted back in DEVICE space,
    /// putting the element somewhere else on the canvas at full fidelity.
    ///
    /// ⚖️ ONE VARIABLE. Both arms use the same pre-translated context, the same
    /// single fill at the same coordinates, the same push/pop. Only the
    /// CONSTRUCTOR differs. Differing outputs would prove an arm can fire; the
    /// single variable is what makes the difference attributable to the frame.
    #[wasm_bindgen_test]
    fn an_isolated_layer_opens_in_the_frame_the_base_context_arrived_in() {
        let frame = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 4.0, f: 0.0 };
        // The frame is on the CONTEXT before either painter is built — exactly
        // production's situation.
        let arm = |told: bool| -> (u8, u8) {
            let (_c, ctx) = surface(8, 8);
            let _ = ctx.translate(4.0, 0.0);
            {
                let mut p = if told {
                    Canvas2dPainter::at_frame(&ctx, frame)
                } else {
                    Canvas2dPainter::new(&ctx)
                };
                p.push_isolated_layer(1.0, BlendMode::Normal);
                p.fill_rect(Rect { x: 0.0, y: 0.0, w: 2.0, h: 8.0 },
                            &Brush::Solid(Color::WHITE), 1.0);
                p.pop_isolated_layer();
            }
            // (1,1) is where an IDENTITY-framed layer lands; (5,1) is where the
            // translated frame puts it.
            (alpha_at(&ctx, 1.0, 1.0), alpha_at(&ctx, 5.0, 1.0))
        };

        // CONTROL FIRST: an unframed painter really does land in the wrong
        // place, so the arm below is not passing for want of a live surface.
        assert_eq!(arm(false), (255, 0),
                   "an unframed layer should land at the identity origin -- if it \
                    does not, this test is measuring something else");
        assert_eq!(arm(true), (0, 255),
                   "a framed layer must land where the base context is pointing");
    }

    /// CONTROL: an ordinary fill with no layer open lands on the base surface at
    /// full alpha. Without this, every "the pixel is what I expect" below could
    /// be true for the wrong reason.
    #[wasm_bindgen_test]
    fn a_plain_fill_reaches_the_base_surface() {
        let (_c, ctx) = surface(8, 8);
        let mut p = Canvas2dPainter::new(&ctx);
        p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                    &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
        assert_eq!(alpha_at(&ctx, 1.0, 1.0), 255, "control: the base surface was not painted");
    }

    /// ⛔ ISOLATION. Drawing inside an open layer must NOT appear on the parent
    /// until the layer is popped — that is the whole difference between
    /// push_group (non-isolated) and push_isolated_layer.
    #[wasm_bindgen_test]
    fn a_layers_content_does_not_reach_the_parent_until_pop() {
        let (_c, ctx) = surface(8, 8);
        let mut p = Canvas2dPainter::new(&ctx);
        p.push_isolated_layer(1.0, BlendMode::Normal);
        p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                    &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
        assert_eq!(alpha_at(&ctx, 1.0, 1.0), 0,
                   "the layer's content leaked onto the parent before pop");
        p.pop_isolated_layer();
        assert_eq!(alpha_at(&ctx, 1.0, 1.0), 255,
                   "the layer did not composite into the parent at pop");
    }

    /// ⛔⛔ THE LAW D-α GOT WRONG, NOW IN PIXELS. group 0.5 × layer 0.5 = 0.25,
    /// applied ONCE. The defect rendered this at 0.25 FROM THE ELEMENT ALONE
    /// (opacity²) while discarding the group's 0.5 — the same number by
    /// coincidence, which is why §6.2's golden uses discriminating values and
    /// why this test checks 0.5×1.0 and 1.0×0.5 too.
    #[wasm_bindgen_test]
    fn the_layer_alpha_applies_once_times_the_group_product() {
        for (group, layer, want) in [(1.0, 0.5, 128u8), (0.5, 1.0, 128u8), (0.5, 0.5, 64u8)] {
            let (_c, ctx) = surface(8, 8);
            let mut p = Canvas2dPainter::new(&ctx);
            p.push_group(group, BlendMode::Normal);
            p.push_isolated_layer(layer, BlendMode::Normal);
            // body paints at paint_alpha 1.0 — the element's opacity rides the LAYER
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                        &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
            p.pop_isolated_layer();
            p.pop_group();
            let got = alpha_at(&ctx, 1.0, 1.0);
            assert!(
                (got as i32 - want as i32).abs() <= 2,
                "group {group} x layer {layer}: want ~{want}, got {got} \
                 (a squared alpha would give {})",
                (255.0 * group * layer * layer) as u8
            );
        }
    }

    /// A run's font is its style, its weight and its family. CSS wants the size after
    /// the first two: before them, the whole is a family nobody has.
    #[wasm_bindgen_test]
    fn a_run_is_drawn_in_its_font() {
        let (_c, ctx) = surface(8, 8);
        let mut p = Canvas2dPainter::new(&ctx);
        for (font, said) in [("normal bold Arial", "bold 20px Arial"), ("italic normal Bodoni 72", "italic 20px \"Bodoni 72\"")] {
            p.draw_text_run(&TextRun::FastRun { font: font.into(), size: 20.0, text: "a".into(), letter_spacing: 0.0, x: 0.0, y: 8.0 },
                            &Brush::Solid(Color::rgb(0.0, 0.0, 0.0)), 1.0);
            assert_eq!(ctx.font(), said);
        }
    }

    /// D-β at the painter level: a nested layer must not be handed the surface
    /// its parent is still drawing into.
    #[wasm_bindgen_test]
    fn a_nested_layer_gets_its_own_surface() {
        let (_c, ctx) = surface(8, 8);
        let mut p = Canvas2dPainter::new(&ctx);
        p.push_isolated_layer(1.0, BlendMode::Normal);
        p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                    &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
        p.push_isolated_layer(1.0, BlendMode::Normal);
        // the inner layer is empty; if it aliased the outer, the outer's pixel
        // would be gone by the time both pop.
        p.pop_isolated_layer();
        p.pop_isolated_layer();
        assert_eq!(alpha_at(&ctx, 1.0, 1.0), 255,
                   "D-β at the painter: the nested layer clobbered the outer surface");
    }

    // ═══════════════════════════════════════════════════════════════════
    // PH4 — THE MASK HALF OF THE BACKEND. Until this landed,
    // `push_mask_layer` was `unimplemented!()` and A6's bracket could not
    // execute: #47 gave the layer stack, and the plan of record mistook that
    // for "the backend". These are the first mask pixels this repo has ever
    // produced through the seam.
    // ═══════════════════════════════════════════════════════════════════

    /// CONTROL, FIRST. A fully-opaque WHITE mask keeps everything — M = 1
    /// everywhere. If this fails, every cut below could be "the pipeline erases
    /// unconditionally" rather than the law doing its job.
    #[wasm_bindgen_test]
    fn a_full_white_luminance_mask_keeps_the_element() {
        let (_c, ctx) = masked(Mask::LuminanceClipIn, |p| white(p, 0.0, 8.0));
        assert_eq!(alpha_at(&ctx, 4.0, 4.0), 255,
                   "control: an opaque white luminance mask must keep the element");
    }

    // ═══════════════════════════════════════════════════════════════════
    // ROW CW — TWO ARMS A MUTATION PASS DEMANDED, AND THEY ARE OLDER THAN THE
    // ROW THAT FOUND THEM.
    //
    // Routing the three hand-rolled blits through `WebSurface::composite_onto`
    // was behaviour-preserving, so its evidence had to be a MUTATION pass
    // rather than a red. Two mutants survived the whole browser lane:
    //
    //   - the isolated layer composited `Normal` instead of its own blend
    //   - the outer `save()` in `pop_mask_layer` was deleted (the reveal-bbox
    //     clip then escapes the bracket, and `restore()` pops the caller's state)
    //
    // ⚖️ AND BOTH SURVIVED AGAINST THE PRE-REFACTOR CODE TOO — driven there as
    // the control, because "a mutant survived my change" and "a mutant survives
    // this code" are different claims and only the second one is true. These are
    // PRE-EXISTING holes the refactor's evidence requirement EXPOSED, which is
    // the argument for driving mutants at a refactor at all.
    //
    // 📌 The first is the same family flask reported one PR earlier on the
    // Direct2D side: a Multiply-only suite could not tell a commutative blend
    // from a swapped one. Neither backend's layer blend had a pixel that could
    // fail. Both do now.
    // ═══════════════════════════════════════════════════════════════════

    /// ⛔ THE ISOLATED LAYER'S BLEND MUST REACH THE COMPOSITE. `push_isolated_layer`
    /// carries `(alpha, blend)` and A6 §3.3 spends both ONCE, at the closing
    /// composite. A backend that opened the layer and closed it `source-over`
    /// would draw a plausible picture with the blend silently discarded — and
    /// until this arm, would have passed every test in this file.
    ///
    /// ⚖️ MULTIPLY IS DISCRIMINATING HERE ONLY BECAUSE OF THE COLOURS. Backdrop
    /// RED (255,0,0) under a mid-grey (128,128,128) source: `multiply` gives
    /// (128,0,0), `source-over` gives (128,128,128). The green channel is the
    /// whole assertion, and it is 128 apart — a fixture whose backdrop was grey
    /// would agree under both and prove nothing.
    #[wasm_bindgen_test]
    fn an_isolated_layers_blend_reaches_its_closing_composite() {
        let (_c, ctx) = surface(8, 8);
        let mut p = Canvas2dPainter::new(&ctx);
        // The backdrop, painted straight onto the target.
        p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                    &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
        // A layer carrying MULTIPLY, whose body is a mid grey.
        p.push_isolated_layer(1.0, BlendMode::Multiply);
        p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                    &Brush::Solid(Color::rgb(128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0)), 1.0);
        p.pop_isolated_layer();

        let (r, g, b, a) = rgba_at(&ctx, 4.0, 4.0);
        assert_eq!(a, 255, "the composite must land at all");
        assert!(g <= 4 && b <= 4,
                "the layer closed SOURCE-OVER: multiply against a red backdrop \
                 zeroes green and blue, and this pixel is ({r},{g},{b},{a})");
        assert!((120..=136).contains(&r),
                "multiply of 255 x 128 is 128; got r={r} in ({r},{g},{b},{a})");
    }

    /// ⛔ THE REVEAL-BBOX BRACKET MUST NOT EAT THE NEXT ELEMENT. A leaked clip is
    /// the nastiest shape in this file: everything the bracket itself does looks
    /// right, and the NEXT element silently loses whatever falls outside a
    /// rectangle it has no relationship to. So the assertion is about a draw
    /// that happens AFTER the bracket closes, far outside the mask's bbox —
    /// nothing inside the bracket can state it.
    ///
    /// ⛔⛔ AND THIS ARM DOES NOT KILL THE MUTANT IT WAS WRITTEN FOR. I AM SAYING
    /// SO RATHER THAN LETTING A GREEN STAND IN FOR ONE. Deleting the outer
    /// `save()` in `pop_mask_layer` leaves this test PASSING, and the reason is
    /// worth more than the arm: `pop_mask_layer`'s `parent` is the enclosing
    /// ISOLATED LAYER's surface, not the real target. A clip leaked there lands
    /// on a canvas that `pop_isolated_layer` composites WHOLE — a device-space
    /// `drawImage`, which no clip on the source affects — and then discards. A6
    /// §3.2 forbids painting between `pop_mask_layer` and `pop_isolated_layer`,
    /// so nothing ever draws into the window where the leak is visible.
    ///
    /// ⇒ **the `save()` is DEFENSIVE DEPTH, and §3.2 — not a pixel — is what
    /// makes it unobservable.** It stays: code that is correct only because a
    /// rule elsewhere holds should not also be written as if it knew that. The
    /// mutant is recorded as surviving WITH ITS REASON, which is the honest
    /// alternative to inventing a fixture for a shape (a bare mask layer with no
    /// isolated layer around it) that `emit_masked_element` never emits.
    #[wasm_bindgen_test]
    fn a_reveal_bbox_mask_does_not_leak_its_clip_onto_the_next_element() {
        let (_c, ctx) = surface(8, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            // A masked element confined to the TOP-LEFT 2x2 by its bbox.
            p.push_isolated_layer(1.0, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 2.0, h: 2.0 },
                        &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
            p.push_mask_layer(Mask::AlphaRevealOutsideBbox {
                bbox: Rect { x: 0.0, y: 0.0, w: 2.0, h: 2.0 },
            });
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 2.0, h: 2.0 },
                        &Brush::Solid(Color::rgb(1.0, 1.0, 1.0)), 1.0);
            p.pop_mask_layer();
            p.pop_isolated_layer();

            // ...and now a SECOND element, far outside that bbox.
            p.fill_rect(Rect { x: 5.0, y: 5.0, w: 3.0, h: 3.0 },
                        &Brush::Solid(Color::rgb(0.0, 0.0, 1.0)), 1.0);
        }
        assert_eq!(alpha_at(&ctx, 6.0, 6.0), 255,
                   "the mask's bbox clip escaped its bracket and ate the NEXT \
                    element, which is drawn nowhere near it");
    }

    /// ⛔ THE jas ASYMMETRY, AND IT IS THE WHOLE REASON THE ENUM HAS THREE
    /// VARIANTS: `LuminanceClipIn` reads LUMINANCE, the others read RAW ALPHA.
    /// A BLACK, FULLY OPAQUE mask is the discriminating fixture — raw alpha says
    /// "keep everything" (A = 255), luminance says "keep nothing" (Y = 0). A
    /// backend that quietly used alpha here would pass every white-mask test.
    #[wasm_bindgen_test]
    fn luminance_reads_luminance_not_alpha() {
        let (_c, ctx) = masked(Mask::LuminanceClipIn, |p| black(p, 0.0, 8.0));
        assert_eq!(alpha_at(&ctx, 4.0, 4.0), 0,
                   "an opaque BLACK luminance mask must cut the element to nothing; \
                    255 here means the backend read alpha instead of luminance");
    }

    /// The mask's own COLOUR must never reach the parent — the bracket updates
    /// the destination's ALPHA and nothing else. A white artwork over a red body
    /// must leave the surviving pixel RED.
    #[wasm_bindgen_test]
    fn the_mask_updates_alpha_and_never_tints_the_body() {
        let (_c, ctx) = masked(Mask::LuminanceClipIn, |p| white(p, 0.0, 8.0));
        let (r, g, b, a) = rgba_at(&ctx, 4.0, 4.0);
        assert_eq!((r, g, b, a), (255, 0, 0, 255),
                   "the body must stay red; a white pixel means the artwork was \
                    drawn INTO the parent instead of clipping it");
    }

    /// Partial coverage: where the artwork is absent the element is cut.
    #[wasm_bindgen_test]
    fn luminance_clip_in_cuts_where_the_artwork_is_absent() {
        let (_c, ctx) = masked(Mask::LuminanceClipIn, |p| white(p, 0.0, 4.0));
        assert_eq!(alpha_at(&ctx, 1.0, 4.0), 255, "kept under the artwork");
        assert_eq!(alpha_at(&ctx, 6.0, 4.0), 0, "cut where there is no artwork");
    }

    /// ⛔ AND THE TWO LAWS MUST DISAGREE ON THE SAME FIXTURE, or one of them is
    /// decoration. Same black artwork over the left half:
    ///   ClipIn  — luminance 0 under it, nothing beside it  → BOTH halves cut
    ///   ClipOut — raw alpha erases under it, leaves beside → LEFT cut, RIGHT kept
    /// The right half is the discriminator.
    #[wasm_bindgen_test]
    fn clip_out_and_clip_in_differ_on_the_same_artwork() {
        let (_c, ci) = masked(Mask::LuminanceClipIn, |p| black(p, 0.0, 4.0));
        let (_c2, co) = masked(Mask::AlphaClipOut, |p| black(p, 0.0, 4.0));
        assert_eq!(alpha_at(&ci, 1.0, 4.0), 0, "ClipIn: black luminance cuts under the artwork");
        assert_eq!(alpha_at(&co, 1.0, 4.0), 0, "ClipOut: opaque alpha erases under the artwork");
        assert_eq!(alpha_at(&ci, 6.0, 4.0), 0, "ClipIn: no artwork beside it, so cut");
        assert_eq!(alpha_at(&co, 6.0, 4.0), 255, "ClipOut: untouched beside the artwork");
    }

    /// The reveal law has THREE regions, and only a fixture with all three can
    /// tell it from `LuminanceClipIn`: inside the bbox it clips; OUTSIDE the
    /// bbox the element is untouched even where no artwork exists.
    #[wasm_bindgen_test]
    fn reveal_outside_bbox_leaves_the_outside_untouched() {
        let bbox = Rect { x: 0.0, y: 0.0, w: 4.0, h: 8.0 };
        let (_c, ctx) = masked(Mask::AlphaRevealOutsideBbox { bbox },
                               |p| white(p, 0.0, 2.0));
        assert_eq!(alpha_at(&ctx, 1.0, 4.0), 255, "inside bbox, under artwork: kept");
        assert_eq!(alpha_at(&ctx, 3.0, 4.0), 0, "inside bbox, no artwork: cut");
        assert_eq!(alpha_at(&ctx, 6.0, 4.0), 255,
                   "OUTSIDE the bbox: untouched — this is the region that \
                    distinguishes the reveal law from a plain clip-in");
    }

    /// The mask composite must not disturb the layer's own alpha law: the D-α
    /// product still applies ONCE at the layer's pop, with a mask in between.
    #[wasm_bindgen_test]
    fn the_layer_alpha_law_survives_a_mask_bracket() {
        let (_c, ctx) = surface(8, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.push_group(0.5, BlendMode::Normal);
            p.push_isolated_layer(0.5, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                        &Brush::Solid(Color::rgb(1.0, 0.0, 0.0)), 1.0);
            p.push_mask_layer(Mask::LuminanceClipIn);
            white(&mut p, 0.0, 8.0);
            p.pop_mask_layer();
            p.pop_isolated_layer();
            p.pop_group();
        }
        // 0.5 × 0.5 = 0.25 → 64, each factor exactly once, mask fully opaque.
        let a = alpha_at(&ctx, 4.0, 4.0);
        assert!((a as i32 - 64).abs() <= 1,
                "group 0.5 × layer 0.5 with a full mask must be ~64, got {a}");
    }

    /// ⛔ NESTING (§3.5 / D-β): a mask bracket inside a layer inside a layer.
    /// The inner mask must clip the INNER layer only — if the surfaces were
    /// shared, the outer layer's body would be clipped too and the right half
    /// would come back empty.
    #[wasm_bindgen_test]
    fn an_inner_masks_bracket_does_not_clip_the_outer_layer() {
        let (_c, ctx) = surface(8, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.push_isolated_layer(1.0, BlendMode::Normal);
            // outer body: the RIGHT half
            p.fill_rect(Rect { x: 4.0, y: 0.0, w: 4.0, h: 8.0 },
                        &Brush::Solid(Color::rgb(0.0, 1.0, 0.0)), 1.0);
            p.push_isolated_layer(1.0, BlendMode::Normal);
            // inner body: the LEFT half, fully masked away
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 8.0 },
                        &Brush::Solid(Color::rgb(0.0, 0.0, 1.0)), 1.0);
            p.push_mask_layer(Mask::LuminanceClipIn);
            black(&mut p, 0.0, 8.0);   // luminance 0 → cut everything
            p.pop_mask_layer();
            p.pop_isolated_layer();
            p.pop_isolated_layer();
        }
        assert_eq!(alpha_at(&ctx, 1.0, 4.0), 0, "the inner layer was masked away");
        assert_eq!(alpha_at(&ctx, 6.0, 4.0), 255,
                   "the OUTER layer's body must survive — a shared scratch \
                    surface would have clipped it too (D-β's shape)");
    }

    // ═══════════════════════════════════════════════════════════════════
    // F2 — THE CANVAS2D CORPUS-REPLAY DRIVER.
    //
    // ⛔ WHY IT EXISTS. `direct2d/replay.rs` drives EVERY recorded scene through
    // its backend and reports, per command, what it could not do. Canvas2D had
    // no such lane: it consumed the same JSON only as EXPECTED OUTPUT (a
    // RecordingPainter's text compared against the golden) and its browser
    // coverage was bespoke unit tests. So one backend's report was derived from
    // the fixtures and the other's did not exist — and anything built on that
    // asymmetry would be half-derived, which looks finished and is not.
    //
    // This drives the SAME ARTIFACT (painter::corpus::SCENES) through the SAME
    // trait, in a real browser.
    //
    // ⚠️ IT ASSERTS COVERAGE, NOT PIXELS. What a scene should LOOK like is the
    // goldens' job; what this says is that every recorded command EXECUTES here
    // — which is the fact a capability report would have to rest on, and the
    // fact nobody could state for this backend before.
    // ═══════════════════════════════════════════════════════════════════

    // ⛔ THE DISPATCH IS NO LONGER LOCAL TO THIS TEST. It lived here as a
    // private copy of `direct2d/replay.rs`'s loop, which meant the two
    // backends read the same ARTIFACT and ran two different DECODERS -- and a
    // capability answer measured by two loops is two measurements of two
    // things. `painter::replay_drive::drive` is the one dispatch; this lane
    // now differs from the native lane only in WHICH backend it drives.

    /// ⛔ EVERY RECORDED COMMAND IN THE WHOLE CORPUS EXECUTES ON THIS BACKEND.
    /// Not "the suite is green" — the count is read back and compared against
    /// what the corpus actually holds, so a command silently skipped makes the
    /// total fall short and names its scene.
    ///
    /// ⚖️ AND THE BACKEND'S STATED CAPABILITY ANSWERS ARE HELD AGAINST IT.
    /// `Canvas2dPainter::supports` answers YES to all three; this is where that
    /// claim is checked rather than trusted. A `supports` flipped to `false`
    /// while the backend keeps executing the ops reds here (a false no), and a
    /// backend that starts refusing an op it claims reds here too (a false yes).
    #[wasm_bindgen_test]
    fn every_recorded_scene_replays_through_canvas2d() {
        use crate::painter::replay_drive::{assert_answers_match_the_corpus, drive};

        let mut total = 0usize;
        let mut executed = 0usize;
        let mut per_scene = Vec::new();
        for (name, text) in crate::painter::corpus::SCENES {
            let scene: serde_json::Value =
                serde_json::from_str(text).expect("corpus scene must parse");
            let ops = scene.as_array().expect("a scene is an array").clone();
            // A fresh surface per scene: leftover context state from a previous
            // scene would make this measure the ORDER as well as the ops.
            let (_c, ctx) = surface(64, 64);
            let mut p = Canvas2dPainter::new(&ctx);
            let r = drive(&mut p, &ops);
            assert!(
                r.refused.is_empty(),
                "{name}: {:?} refused -- a command this backend cannot replay is \
                 a GAP, and it must be named, not absorbed",
                r.refused
            );
            assert_eq!(r.executed, ops.len(), "{name}: executed {} of {}", r.executed, ops.len());
            total += ops.len();
            executed += r.executed;
            per_scene.push((*name, ops, r.refused));
        }
        // ANTI-VACUITY: an empty corpus would satisfy every assertion above.
        assert!(crate::painter::corpus::SCENES.len() >= 20,
                "the corpus shrank; this lane replays whatever it is given");
        assert!(total >= 124, "corpus op count fell to {total}");
        assert_eq!(executed, total);

        // ⛔ ASKED THROUGH `Caps::of`, NOT A HAND-WRITTEN MATCH. The first cut
        // listed the variants here and paid for it within the day: widening the
        // blend capability broke THIS browser-only line, which no native run
        // compiles. `Caps::of` walks `Capability::ALL`, so a vocabulary change
        // needs no edit in a lane that cannot tell you it is broken.
        let probe = {
            let (_c, ctx) = surface(1, 1);
            let p = Canvas2dPainter::new(&ctx);
            Caps::of(&p)
        };
        assert_answers_match_the_corpus(&|c: Capability| probe.has(c), &per_scene);
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// THE PRIMITIVE PIXEL LAWS — the "no pixel can fail" census, closed.
//
// ⛔ WHY THESE EXIST, AND IT IS A MEASUREMENT, NOT A HUNCH. 2026-09-02: every
// backend-local decision in this file was driven as a mutant through the whole
// browser lane, because a display-list golden (`RecordingPainter`, R4) pins what
// commands CROSS the seam and cannot see what this backend does with them — so
// a decision below the seam has exactly one possible witness, a browser pixel
// test. 24 mutants driven, **19 SURVIVED**: the entire primitive layer of this
// backend — gradients, stroke width, dash, cap, join, miter, the winding rule,
// curve construction, close-path, the group alpha product, the group blend, the
// translucent-colour form — could be broken without one test going red.
//
// The 15 arms above are all A6: layers and masks. The corpus replay lane says so
// itself ("⚠️ IT ASSERTS COVERAGE, NOT PIXELS"): all 21 recorded scenes execute
// on this backend in a real browser and NOT ONE PIXEL of them is read. That is
// the shape the census found — a lane that runs everything and observes nothing.
//
// Each arm below names the mutant it kills. Two things it deliberately does NOT
// do, both recorded rather than papered over:
//
//   * **The ellipse arc's generality WAS not pinned, and ROW EF PINS IT** —
//     see `partial_arc_laws` below. The census's reasoning was sound and its
//     conclusion has been overtaken by a RULING, which is the one thing that
//     can retire a recorded survivor. As of 09/02 the census's three arc
//     survivors (`rotation`, `ccw`, a partial sweep) are DEAD.
//
//     ⚖️ WHAT CHANGED, since "nothing produces it" is still TRUE. Production
//     still emits only `EllipseArc::ellipse(..)` and every arc in the recorded
//     corpus is still `rotation 0, start 0, end 6.2832, ccw false`. What the
//     census could not know is that the divergence it reported as a negative
//     — `Direct2DPainter` pinning
//     `a_partial_arc_paints_nothing_rather_than_a_full_ellipse` while this
//     backend draws the arc — went to the helm and came back RULED (09/02
//     12:5x): **a partial `EllipseArc` is DRAWN AS THE ARC on every port**, and
//     a port that cannot draw one REFUSES VISIBLY rather than painting nothing.
//
//     ⭐ ⛔ **A RULED CONTRACT IS TESTABLE EVEN WHERE NO PRODUCER REACHES IT,
//     AND AN UNRULED ONE IS NOT.** That is the whole difference, and it is worth
//     stating because the census's rule — *a fixture for a shape neither
//     production nor the corpus can take is green forever and reads as
//     coverage* — remains correct and still governs `draw_text_run` below. The
//     distinction is not reachability, which has not moved. It is whether there
//     is an ANSWER to pin: before the ruling these fixtures would have recorded
//     THIS backend's incidental behaviour as if it were law, with the other port
//     doing the opposite and neither being wrong. After it, they pin the
//     contract, and the arc's unreachability makes them a SPECIFICATION for the
//     producer that does not exist yet instead of a description of an accident.
//
//   * **`draw_text_run` is STILL not pinned, and its two survivors STAY
//     survived.** No ruling has moved it and it remains unreachable on both
//     walks. The rule above still applies here in full.
//     `element_needs_legacy` returns true for Text/TextPath so the web walk
//     never routes text here, and `first_unpaintable` refuses any document
//     carrying it on the native walk. Its `letter_spacing` is elided in the body
//     with a comment saying so. Two mutants (size, baseline anchor) survived and
//     STAY survived, recorded here.
// ═══════════════════════════════════════════════════════════════════════════
#[cfg(all(test, target_arch = "wasm32"))]
mod primitive_pixel_laws {
    use super::browser_probe::{alpha_at, rgba_at, surface};
    use super::*;
    use crate::painter::ColorStop;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn red() -> Color {
        Color::rgb(1.0, 0.0, 0.0)
    }
    fn blue() -> Color {
        Color::rgb(0.0, 0.0, 1.0)
    }
    fn stroke(width: f64, cap: LineCap, join: LineJoin, miter: f64, dash: Vec<f64>) -> StrokeStyle {
        StrokeStyle { width, cap, join, miter, dash, dash_offset: 0.0 }
    }
    fn line(pts: &[(f64, f64)]) -> Vec<PathCommand> {
        let mut v = vec![PathCommand::MoveTo { x: pts[0].0, y: pts[0].1 }];
        for (x, y) in &pts[1..] {
            v.push(PathCommand::LineTo { x: *x, y: *y });
        }
        v
    }

    /// ⛔ A LINEAR GRADIENT'S ENDPOINTS ARRIVE RESOLVED AND MUST BE PLOTTED THE
    /// WAY ROUND THEY ARRIVED (contract R3: the build site owns `angle`, the
    /// backend owns nothing but the geometry).
    ///
    /// Kills `linear_gradient_endpoints_are_swapped`, which survived the whole
    /// lane: `create_linear_gradient(x1, y1, x0, y0)` reverses every gradient in
    /// the application and no test could tell.
    #[wasm_bindgen_test]
    fn a_linear_gradients_first_stop_lands_at_the_end_it_was_given() {
        let (_c, ctx) = surface(16, 4);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.fill_rect(
                Rect { x: 0.0, y: 0.0, w: 16.0, h: 4.0 },
                &Brush::Linear(LinearGradient {
                    x0: 0.0,
                    y0: 0.0,
                    x1: 16.0,
                    y1: 0.0,
                    stops: vec![
                        ColorStop { offset: 0.0, color: red() },
                        ColorStop { offset: 1.0, color: blue() },
                    ],
                }),
                1.0,
            );
        }
        let l = rgba_at(&ctx, 0.0, 2.0);
        let r = rgba_at(&ctx, 15.0, 2.0);
        assert!(l.0 > 200 && l.2 < 60, "stop 0 (red) belongs at (x0,y0); got {l:?}");
        assert!(r.2 > 200 && r.0 < 60, "stop 1 (blue) belongs at (x1,y1); got {r:?}");
    }

    /// ⛔ A RADIAL GRADIENT'S INNER CIRCLE IS THE ONE THE FIRST STOP PAINTS.
    /// Production always builds the concentric `r0 = 0` case
    /// (`element_render::resolve_gradient`), so swapping the radii puts the
    /// far-end colour at the centre of every radial fill in the application.
    ///
    /// Kills `radial_gradient_radii_are_swapped`.
    #[wasm_bindgen_test]
    fn a_radial_gradients_first_stop_is_at_its_inner_circle() {
        let (_c, ctx) = surface(32, 32);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.fill_rect(
                Rect { x: 0.0, y: 0.0, w: 32.0, h: 32.0 },
                &Brush::Radial(RadialGradient {
                    x0: 16.0,
                    y0: 16.0,
                    r0: 0.0,
                    x1: 16.0,
                    y1: 16.0,
                    r1: 16.0,
                    stops: vec![
                        ColorStop { offset: 0.0, color: red() },
                        ColorStop { offset: 1.0, color: blue() },
                    ],
                }),
                1.0,
            );
        }
        let centre = rgba_at(&ctx, 16.0, 16.0);
        let edge = rgba_at(&ctx, 16.0, 31.0);
        assert!(centre.0 > 200 && centre.2 < 60, "the r0 end is the centre; got {centre:?}");
        assert!(edge.2 > 200 && edge.0 < 60, "the r1 end is the rim; got {edge:?}");
    }

    /// ⛔ A STROKE IS AS WIDE AS THE STYLE SAYS. Kills `stroke_width_is_ignored`
    /// (`set_line_width(1.0)`), which survived: every stroke in the application
    /// could collapse to a hairline with the lane green.
    #[wasm_bindgen_test]
    fn a_stroke_is_as_wide_as_the_style_asked_for() {
        let (_c, ctx) = surface(16, 16);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.stroke_path(
                &line(&[(2.0, 8.0), (14.0, 8.0)]),
                &Brush::Solid(Color::WHITE),
                &stroke(6.0, LineCap::Butt, LineJoin::Miter, 10.0, Vec::new()),
                1.0,
            );
        }
        // A 6-wide stroke centred on y = 8 covers y ∈ [5, 11].
        assert!(alpha_at(&ctx, 8.0, 6.0) > 200, "y=6 is inside a 6-wide stroke");
        assert_eq!(alpha_at(&ctx, 8.0, 13.0), 0, "y=13 is outside it");
    }

    /// ⛔ THE MITER LIMIT REACHES THE CONTEXT. Two arms, ONE VARIABLE: the same
    /// path, width and join, differing only in `miter`. The corner's miter ratio
    /// is ~16, so a limit of 20 keeps the spike and a limit of 2 bevels it away.
    ///
    /// Kills `miter_limit_is_ignored` (`set_miter_limit(10.0)`, the CSS default),
    /// under which BOTH arms bevel and the first assertion fails.
    #[wasm_bindgen_test]
    fn the_miter_limit_decides_whether_a_sharp_corner_keeps_its_spike() {
        // Apex at (100, 32); each leg rises 6 over 96, so the half-angle is
        // atan(6/96) = 3.576° and the miter ratio is 1/sin(3.576°) ≈ 16.0.
        let path = line(&[(4.0, 26.0), (100.0, 32.0), (4.0, 38.0)]);
        let probe = |miter: f64| -> u8 {
            let (_c, ctx) = surface(128, 64);
            {
                let mut p = Canvas2dPainter::new(&ctx);
                p.stroke_path(
                    &path,
                    &Brush::Solid(Color::WHITE),
                    &stroke(3.0, LineCap::Butt, LineJoin::Miter, miter, Vec::new()),
                    1.0,
                );
            }
            // 6px past the apex, on the bisector. The outer miter tip sits
            // (w/2)/sin(3.576°) ≈ 24px past the apex, so the wedge is still
            // ~2.2px thick here — thick enough that the probed pixel is FULLY
            // covered, which is what keeps this arm off an antialiasing edge.
            // A bevel leaves nothing at all past the apex.
            alpha_at(&ctx, 106.0, 32.0)
        };
        assert!(probe(20.0) > 200, "a limit above the corner's ratio keeps the miter");
        assert_eq!(probe(2.0), 0, "a limit below it bevels the corner away");
    }

    /// ⛔ THE DASH PATTERN REACHES THE CONTEXT. Kills
    /// `dash_pattern_is_never_set`, under which every dashed stroke in the
    /// application draws solid.
    #[wasm_bindgen_test]
    fn a_dashed_stroke_leaves_the_gaps_its_pattern_asks_for() {
        let (_c, ctx) = surface(24, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.stroke_path(
                &line(&[(0.0, 4.0), (24.0, 4.0)]),
                &Brush::Solid(Color::WHITE),
                &stroke(4.0, LineCap::Butt, LineJoin::Miter, 10.0, vec![4.0, 4.0]),
                1.0,
            );
        }
        assert!(alpha_at(&ctx, 2.0, 4.0) > 200, "x=2 is inside the first dash");
        assert_eq!(alpha_at(&ctx, 6.0, 4.0), 0, "x=6 is inside the first gap");
        assert!(alpha_at(&ctx, 10.0, 4.0) > 200, "x=10 is inside the second dash");
    }

    /// ⛔ THE LINE CAP REACHES THE CONTEXT, AND ALL THREE VALUES DIFFER.
    /// Kills `line_cap_collapses_to_butt`.
    ///
    /// The segment ends at x = 12 with width 8, so a butt cap stops there, a
    /// round cap adds a half-disc of radius 4, and a square cap adds a 4-deep
    /// box. `(13, 8)` separates butt from the other two; `(15, 11)` — 4.24 from
    /// the end point, just outside the disc — separates round from square.
    #[wasm_bindgen_test]
    fn each_line_cap_paints_its_own_shape_past_the_end_point() {
        let probe = |cap: LineCap, x: f64, y: f64| -> u8 {
            let (_c, ctx) = surface(24, 24);
            {
                let mut p = Canvas2dPainter::new(&ctx);
                p.stroke_path(
                    &line(&[(4.0, 8.0), (12.0, 8.0)]),
                    &Brush::Solid(Color::WHITE),
                    &stroke(8.0, cap, LineJoin::Miter, 10.0, Vec::new()),
                    1.0,
                );
            }
            alpha_at(&ctx, x, y)
        };
        assert_eq!(probe(LineCap::Butt, 13.0, 8.0), 0, "butt stops at the end point");
        assert!(probe(LineCap::Round, 13.0, 8.0) > 200, "round reaches past it");
        assert!(probe(LineCap::Square, 13.0, 8.0) > 200, "square reaches past it");
        assert_eq!(probe(LineCap::Round, 15.0, 11.0), 0, "the round cap is a disc");
        assert!(probe(LineCap::Square, 15.0, 11.0) > 200, "the square cap is a box");
    }

    /// ⛔ THE LINE JOIN REACHES THE CONTEXT, AND ALL THREE VALUES DIFFER.
    /// Kills `line_join_collapses_to_miter`.
    ///
    /// A right-angle corner at (8, 8) with width 16 puts the outer corner at
    /// (0, 0). Miter fills the square corner; round fills the quarter-disc of
    /// radius 8; bevel fills only the triangle `x + y ≥ 8`. `(1, 1)` is inside
    /// the miter and outside both others; `(3, 3)` is inside the round and
    /// outside the bevel — so the two probes separate all three, with ≥ 0.9px
    /// of margin at every boundary.
    #[wasm_bindgen_test]
    fn each_line_join_paints_its_own_shape_at_the_outer_corner() {
        let probe = |join: LineJoin, x: f64, y: f64| -> u8 {
            let (_c, ctx) = surface(48, 48);
            {
                let mut p = Canvas2dPainter::new(&ctx);
                p.stroke_path(
                    &line(&[(8.0, 40.0), (8.0, 8.0), (40.0, 8.0)]),
                    &Brush::Solid(Color::WHITE),
                    &stroke(16.0, LineCap::Butt, join, 10.0, Vec::new()),
                    1.0,
                );
            }
            alpha_at(&ctx, x, y)
        };
        assert!(probe(LineJoin::Miter, 1.0, 1.0) > 200, "the miter fills the corner");
        assert_eq!(probe(LineJoin::Round, 1.0, 1.0), 0, "the round join is a disc of radius 8");
        assert_eq!(probe(LineJoin::Bevel, 1.0, 1.0), 0, "the bevel cuts the corner off");
        assert!(probe(LineJoin::Round, 3.0, 3.0) > 200, "3,3 is inside the disc");
        assert_eq!(probe(LineJoin::Bevel, 3.0, 3.0), 0, "3,3 is outside the bevel triangle");
    }

    /// ⛔ A QUADRATIC SEGMENT IS A CURVE, NOT ITS CHORD. Kills
    /// `quad_to_degrades_to_a_line` — under which the shape below collapses to a
    /// zero-area sliver and paints nothing at all.
    #[wasm_bindgen_test]
    fn a_quadratic_segment_bulges_away_from_its_chord() {
        let (_c, ctx) = surface(40, 40);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            // Control (20, -10) puts the curve's apex at (20, 10); the closing
            // line runs along y = 30.
            let path = vec![
                PathCommand::MoveTo { x: 2.0, y: 30.0 },
                PathCommand::QuadTo { x1: 20.0, y1: -10.0, x: 38.0, y: 30.0 },
                PathCommand::ClosePath,
            ];
            p.fill_path(&path, FillRule::NonZero, &Brush::Solid(Color::WHITE), 1.0);
        }
        assert!(alpha_at(&ctx, 20.0, 20.0) > 200, "the curve encloses (20,20)");
        assert_eq!(alpha_at(&ctx, 20.0, 5.0), 0, "and does not reach (20,5)");
    }

    /// ⛔ `ClosePath` CLOSES THE FIGURE FOR A STROKE. A fill closes each subpath
    /// implicitly, so only a STROKE can observe this at all — which is why the
    /// mutant `close_path_is_dropped` survived a lane holding 21 recorded scenes.
    #[wasm_bindgen_test]
    fn close_path_strokes_the_edge_back_to_the_start() {
        let (_c, ctx) = surface(48, 48);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            let mut path = line(&[(8.0, 8.0), (40.0, 8.0), (24.0, 36.0)]);
            path.push(PathCommand::ClosePath);
            p.stroke_path(
                &path,
                &Brush::Solid(Color::WHITE),
                &stroke(6.0, LineCap::Butt, LineJoin::Miter, 10.0, Vec::new()),
                1.0,
            );
        }
        // The midpoint of the CLOSING edge (24,36)→(8,8); 13.9px from the
        // nearest other edge, so nothing else can paint it.
        assert!(alpha_at(&ctx, 16.0, 22.0) > 200, "the closing edge is stroked");
    }

    /// ⛔ THE WINDING RULE REACHES THE CONTEXT (AMENDMENT A3). Two nested
    /// squares of the SAME orientation: even-odd leaves the middle empty,
    /// non-zero fills it solid. Kills `even_odd_winding_becomes_non_zero`, under
    /// which every boolean-op result with a hole fills solid — and the
    /// even-odd clip that `emit_path_stroke` builds for an outside stroke stops
    /// being a ring.
    #[wasm_bindgen_test]
    fn the_even_odd_rule_leaves_the_hole_that_non_zero_fills() {
        let path = {
            let mut v = line(&[(4.0, 4.0), (44.0, 4.0), (44.0, 44.0), (4.0, 44.0)]);
            v.push(PathCommand::ClosePath);
            v.extend(line(&[(16.0, 16.0), (32.0, 16.0), (32.0, 32.0), (16.0, 32.0)]));
            v.push(PathCommand::ClosePath);
            v
        };
        let probe = |rule: FillRule, x: f64, y: f64| -> u8 {
            let (_c, ctx) = surface(48, 48);
            {
                let mut p = Canvas2dPainter::new(&ctx);
                p.fill_path(&path, rule, &Brush::Solid(Color::WHITE), 1.0);
            }
            alpha_at(&ctx, x, y)
        };
        assert!(probe(FillRule::NonZero, 24.0, 24.0) > 200, "non-zero fills the middle");
        assert_eq!(probe(FillRule::EvenOdd, 24.0, 24.0), 0, "even-odd leaves the hole");
        assert!(probe(FillRule::EvenOdd, 8.0, 24.0) > 200, "and still fills the ring");
    }

    /// ⛔ A TRANSLUCENT COLOUR CROSSES AS `rgba(...)`, NOT `rgb(...)`. Kills
    /// `css_colour_drops_the_alpha_form`, which survived: gradient stops carry
    /// their opacity BAKED INTO THE STOP COLOUR
    /// (`element_render::resolve_gradient` folds `stop.opacity` in), so this is
    /// the only carrier a partly-transparent stop has.
    #[wasm_bindgen_test]
    fn a_translucent_colour_keeps_its_alpha_across_the_lowering() {
        let (_c, ctx) = surface(8, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.fill_rect(
                Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 },
                &Brush::Solid(Color::WHITE.with_alpha(0.5)),
                1.0,
            );
        }
        let a = alpha_at(&ctx, 4.0, 4.0);
        assert!((120..=136).contains(&a), "a 0.5-alpha colour must land near 128, got {a}");
    }

    /// ⛔ THE OPEN-GROUP PRODUCT MULTIPLIES INTO EVERY PAINT, AND OVERLAPS
    /// COMPOUND (contract D3 — `push_group` is NON-isolated, so the second fill
    /// composites against the first). Kills `group_alpha_product_is_ignored`.
    ///
    /// ⚖️ THIS IS A PARITY ARM. `Direct2DPainter` has pinned exactly this in
    /// pixels since B1 (`group_alphas_multiply_and_nest`,
    /// `overlapping_fills_in_a_group_compound_rather_than_isolate`) and this
    /// backend had nothing — the census found the two ports' pixel coverage
    /// nearly DISJOINT, which is the one thing exact functional equivalence
    /// cannot survive.
    #[wasm_bindgen_test]
    fn the_open_group_alphas_multiply_into_a_paint_and_overlaps_compound() {
        let (_c, ctx) = surface(16, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.push_group(0.5, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 }, &Brush::Solid(Color::WHITE), 1.0);
            p.push_group(0.5, BlendMode::Normal);
            p.fill_rect(Rect { x: 8.0, y: 0.0, w: 8.0, h: 8.0 }, &Brush::Solid(Color::WHITE), 1.0);
            p.pop_group();
            // The overlap: a SECOND paint at 0.5 over the first, non-isolated.
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 }, &Brush::Solid(Color::WHITE), 1.0);
            p.pop_group();
        }
        let nested = alpha_at(&ctx, 12.0, 4.0);
        assert!((60..=68).contains(&nested), "0.5 × 0.5 must land near 64, got {nested}");
        let compounded = alpha_at(&ctx, 4.0, 4.0);
        assert!(
            (188..=196).contains(&compounded),
            "two 0.5 paints must compound to 0.75 (≈191), not isolate to 128; got {compounded}"
        );
    }

    /// ⛔ A GROUP'S BLEND MODE REACHES THE CONTEXT. Kills
    /// `group_blend_never_reaches_the_context` AND the mutant that mis-mapped
    /// one row of the blend table.
    ///
    /// ⚠️ SAID AS A NEGATIVE: `push_group` has NO PRODUCTION CALLER today —
    /// `emit_element` folds group alpha and emits none (D3), so the only
    /// producers are the recorded corpus (`group_blend.json`) and this file.
    /// The arm is written anyway because the corpus DOES drive it through this
    /// backend and read nothing, and because the op is part of the frozen
    /// contract both ports implement.
    #[wasm_bindgen_test]
    fn a_groups_blend_mode_reaches_the_primitives_inside_it() {
        let (_c, ctx) = surface(8, 8);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 }, &Brush::Solid(red()), 1.0);
            p.push_group(1.0, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 }, &Brush::Solid(blue()), 1.0);
            p.pop_group();
        }
        // multiply(red, blue) = black; source-over would leave blue, and the
        // mis-mapped table would screen them to magenta.
        let px = rgba_at(&ctx, 4.0, 4.0);
        assert_eq!((px.0, px.1, px.2), (0, 0, 0), "multiply of red and blue is black; got {px:?}");
        assert_eq!(px.3, 255, "and it is opaque");
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// ROW EF — A PARTIAL ARC IS DRAWN AS THE ARC
// ═══════════════════════════════════════════════════════════════════════════
//
// ⚖️ THE RULING (helm 09/02 12:5x), which is what makes these fixtures legal:
// a partial `EllipseArc` is **DRAWN AS THE ARC on every port** — DV's "exact
// ellipse everywhere" extends to the sweep — and a port that cannot yet draw
// one **REFUSES VISIBLY**, never paints nothing silently. `Direct2DPainter`'s
// `a_partial_arc_paints_nothing_rather_than_a_full_ellipse` was the right
// refusal of the worse wrong (silently closing an arc into a full ellipse) and
// is SUPERSEDED by the draw. That port's half is flask's row EG; this module is
// the Canvas2D half.
//
// ⛔⛔ **THESE ARMS ARE GREEN AT HEAD AND THAT IS THE HONEST REPORT.** This
// backend already drew partial arcs correctly: `build_ellipse` hands every
// parameter to `ellipse_with_anticlockwise`, which honours all of them. So this
// row is NOT red-first against a defect, and no red sha was pushed for it —
// **the receipt is the MUTATION PASS**, which is where the three arms below get
// their standing. Saying "red-first" of a row that found nothing broken would
// be the more comfortable sentence and the false one.
//
// ⭐ WHAT THESE ARMS ARE FOR, since nothing produces a partial arc: they kill
// the three survivors PR #79's census recorded and could not then fixture
// (`rotation`, `ccw`, a partial sweep). The census's rule — a fixture for an
// input production cannot take is green forever and reads as coverage — has NOT
// been repealed; it still governs `draw_text_run`. What moved is that there is
// now a RULED answer to pin, so these fixtures specify the contract for a
// producer that does not exist yet rather than photographing this backend's
// accident. See the census header above for the full distinction.
//
// ⚖️ EVERY ARM IS A COMPLEMENT PAIR — one input, one flag varied, two opposite
// pictures, both probed. A single-sided assertion ("the sweep is painted")
// stays green under a backend that paints the WHOLE ellipse, which is exactly
// the failure the ruling forbids. Asserting that the far side is EMPTY is what
// distinguishes "drew the arc" from "drew everything".
#[cfg(all(test, target_arch = "wasm32"))]
mod partial_arc_laws {
    use super::browser_probe::{alpha_at, surface};
    use super::*;
    use crate::geometry::element::StrokeAlign;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    const CX: f64 = 32.0;
    const CY: f64 = 32.0;

    /// Fill `arc` on a fresh 64×64 surface and report the alpha at `probes`.
    fn filled(arc: EllipseArc, probes: &[(f64, f64)]) -> Vec<u8> {
        let (_c, ctx) = surface(64, 64);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.fill_ellipse_arc(&arc, FillRule::NonZero, &Brush::Solid(Color::WHITE), 1.0);
        }
        probes.iter().map(|&(x, y)| alpha_at(&ctx, x, y)).collect()
    }

    /// ⛔ A HALF SWEEP PAINTS ITS HALF AND LEAVES THE OTHER ALONE.
    ///
    /// Kills the census's `partial sweep` survivor. Canvas angles run from the
    /// +x axis and increase CLOCKWISE ON SCREEN (the y axis points down), so
    /// `start 0 → end π`, not counter-clockwise, sweeps through `(cx, cy+ry)`:
    /// the BOTTOM half. Filling closes the chord, giving a half-disc.
    ///
    /// 📌 THE PROBES ARE 12px OFF THE CHORD, not adjacent to it: the chord is a
    /// hard antialiased edge and a probe sitting on it reads a partial alpha
    /// that is neither 0 nor 255. Margin computed, not eyeballed — the miter
    /// arm's first cut in PR #79 went red at HEAD for exactly this.
    #[wasm_bindgen_test]
    fn a_partial_arc_paints_its_own_sweep_and_not_the_rest() {
        let half = EllipseArc {
            cx: CX, cy: CY, rx: 24.0, ry: 24.0, rotation: 0.0,
            start: 0.0, end: std::f64::consts::PI, ccw: false,
        };
        let got = filled(half, &[(CX, CY + 12.0), (CX, CY - 12.0)]);
        assert_eq!(got[0], 255, "inside the swept half: expected paint, got {}", got[0]);
        assert_eq!(got[1], 0,
                   "outside the sweep: expected NOTHING, got {}. A non-zero \
                    reading here is the ruling's forbidden failure — an arc \
                    silently closed into the full ellipse.", got[1]);
    }

    /// ⛔ `ccw` CHOOSES WHICH HALF THE SAME TWO ANGLES DESCRIBE.
    ///
    /// Kills the census's `ccw` survivor. Identical `start`/`end`; only the flag
    /// moves, and the picture must INVERT. That is stronger than asserting one
    /// arm: a backend ignoring `ccw` gives both arms the same answer, and the
    /// two-arm comparison catches it whichever way round the default happens to
    /// fall.
    #[wasm_bindgen_test]
    fn the_ccw_flag_selects_the_complementary_sweep() {
        let arc = |ccw: bool| EllipseArc {
            cx: CX, cy: CY, rx: 24.0, ry: 24.0, rotation: 0.0,
            start: 0.0, end: std::f64::consts::PI, ccw,
        };
        let below = (CX, CY + 12.0);
        let above = (CX, CY - 12.0);
        let cw = filled(arc(false), &[below, above]);
        let ccw = filled(arc(true), &[below, above]);
        assert_eq!((cw[0], cw[1]), (255, 0), "clockwise sweeps the lower half");
        assert_eq!((ccw[0], ccw[1]), (0, 255), "counter-clockwise sweeps the upper half");
        // ⚖️ The inversion, stated as one claim: a backend that DROPPED the flag
        // would make these two equal, whatever value it defaulted to.
        assert_ne!(cw, ccw, "the flag must change the picture; it did not");
    }

    /// ⛔⛔ A STROKED ARC PAINTS ALONG ITS SWEEP — AND THE WHOLE OP HAD NO
    /// WITNESS UNTIL THIS ARM.
    ///
    /// Found by mutation while writing the three arms above: replacing
    /// `stroke_ellipse_arc`'s ENTIRE BODY with `{}` left the browser lane at
    /// **64/64** and the native suite at **3051/0**. Every stroked circle and
    /// ellipse in the application could stop being drawn and nothing in this
    /// repository could say so.
    ///
    /// 📌 REACHABLE FROM THREE PRODUCTION SITES, not one: the converted Ellipse
    /// paint (`emit_shape_paint`'s `ConvGeom::Arc` stroke arm), the direct
    /// Ellipse arm, and outline mode — `element_render.rs:816`, `:1312`,
    /// `:1578`.
    ///
    /// ⚖️ AND IT BELONGS TO THIS ROW RATHER THAN A FOLLOW-UP, because an op that
    /// silently paints NOTHING is the precise failure the ruling names: *a port
    /// that cannot yet draw it REFUSES VISIBLY, never paints nothing silently.*
    /// PR #79's census counted DECISIONS (which parameter is read) and not OPS
    /// (whether the call draws at all), so a whole primitive fell between its
    /// rows. ⇒ **A census of parameters does not cover the function that reads
    /// them.**
    ///
    /// The probes are the same two points the fill arm uses, and the assertion
    /// is the complement pair again: paint ON the swept edge, nothing on the
    /// unswept one. A 6px stroke keeps the band comfortably wider than the
    /// antialiasing fringe at the probe.
    #[wasm_bindgen_test]
    fn a_stroked_arc_draws_its_sweep_and_leaves_the_rest_unpainted() {
        let (_c, ctx) = surface(64, 64);
        let r = 20.0;
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.stroke_ellipse_arc(
                &EllipseArc {
                    cx: CX, cy: CY, rx: r, ry: r, rotation: 0.0,
                    start: 0.0, end: std::f64::consts::PI, ccw: false,
                },
                &Brush::Solid(Color::WHITE),
                &StrokeStyle {
                    width: 6.0, cap: LineCap::Butt, join: LineJoin::Miter,
                    miter: 10.0, dash: Vec::new(), dash_offset: 0.0,
                },
                // ⚖️ CENTRE EXPLICITLY, and it matters to what this arm means.
                // `StrokeAlign` arrived on this op with flask's #89 (exact
                // ellipse everywhere), which added an inside/outside branch
                // that CLIPS and strokes at 2x width. This arm is about the
                // sweep, not the alignment, so it pins the plain path and
                // leaves the two aligned branches to whoever owns them —
                // ⛔ NEITHER OF WHICH HAS A PIXEL ARM HERE.
                StrokeAlign::Center,
                1.0,
            );
        }
        // Directly below the centre the swept edge passes through (32, 52);
        // directly above, the UNswept edge would be at (32, 12).
        let on_sweep = alpha_at(&ctx, CX, CY + r);
        let off_sweep = alpha_at(&ctx, CX, CY - r);
        assert!(on_sweep > 200,
                "the stroke must land on the swept edge; got {on_sweep}. A 0 \
                 here means the op painted NOTHING — the mutant this arm \
                 exists to kill.");
        assert_eq!(off_sweep, 0,
                   "and NOT on the edge the sweep never reached; got {off_sweep}");

        // ⚖️ PARITY ARM, and it exists because the OTHER PORT pinned it first.
        // flask's `a_stroked_partial_arc_draws_no_closing_chord` (row EG(1),
        // Direct2D) asserts that STROKING a partial arc draws the arc only —
        // a FILL closes the sweep with a chord back to the start, a stroke
        // must not. Canvas2D's `ellipse()` leaves the subpath open, so it does
        // not; that was READ from the spec and is now MEASURED here, on the
        // same law with the same probe idea (mid-diameter, well inside both
        // endpoints and 20px from any painted arc).
        //
        // ⇒ Found by intersecting the two backends' arc suites and writing the
        // symmetric difference, which is this seat's standing prescription and
        // the first time it has actually been carried out across a capability.
        let chord_seat = alpha_at(&ctx, CX, CY);
        assert_eq!(chord_seat, 0,
                   "a STROKED partial arc must draw no closing chord; got \
                    {chord_seat} at the centre of the diameter");
    }

    /// ⛔ `rotation` TURNS THE ELLIPSE'S AXES.
    ///
    /// Kills the census's `rotation` survivor. ⚠️ THE RADII MUST DIFFER FOR THIS
    /// ARM TO MEAN ANYTHING: rotating a CIRCLE is the identity, so `rx == ry`
    /// would make a backend that ignores `rotation` entirely pass — a fixture
    /// whose input makes the defect and its absence agree, which is this seat's
    /// standing "tame example" trap. `28 × 10` is deliberately eccentric.
    ///
    /// A full sweep is used here so the arm isolates `rotation` from the sweep
    /// parameters the two arms above already own.
    #[wasm_bindgen_test]
    fn an_arc_rotation_turns_the_axes_it_paints_along() {
        let arc = |rotation: f64| EllipseArc {
            cx: CX, cy: CY, rx: 28.0, ry: 10.0, rotation,
            start: 0.0, end: std::f64::consts::TAU, ccw: false,
        };
        // Unrotated the long axis is horizontal: (52,32) is inside, (32,52) is
        // not. Rotated a quarter turn the two swap. Both probes sit 4px inside
        // the long radius and 10px outside the short one.
        let far_x = (CX + 20.0, CY);
        let far_y = (CX, CY + 20.0);
        let flat = filled(arc(0.0), &[far_x, far_y]);
        let upright = filled(arc(std::f64::consts::FRAC_PI_2), &[far_x, far_y]);
        assert_eq!((flat[0], flat[1]), (255, 0),
                   "unrotated, the 28 radius lies along x");
        assert_eq!((upright[0], upright[1]), (0, 255),
                   "rotated a quarter turn, the 28 radius lies along y");
    }
}

/// ⛔⛔ THREE OPS THAT COULD BE DELETED WHOLESALE, MEASURED — NOT ASSUMED.
///
/// Row EJ (helm 2026-09-02 17:13) — the remainder of the WHOLE-OP WITNESS PASS
/// that PR #90 opened. Method: replace one `Painter` method's entire body with
/// a no-op, run this lane, restore, verify by `md5`. Measured at main
/// `c56f9b76`, RE-MEASURED rather than inherited (my own table was already one
/// commit stale after flask's #89 rewrote `stroke_ellipse_arc` under it):
///
/// | mutant | lane before this module |
/// |---|---|
/// | `stroke_rect` body → `{}` | **65/65 GREEN** |
/// | `clip` body → `{}` | **65/65 GREEN** |
/// | the inside/outside branch of `stroke_ellipse_arc` disabled | **65/65 GREEN** |
///
/// ⚖️ THE THIRD IS NOT A SEPARATE COINCIDENCE. `clip` IS the stroke-alignment
/// lowering for PATHS (`element_render.rs:839`, `:847`, `:1646`, `:1658`) and
/// that branch is the stroke-alignment lowering for ELLIPSES. With both
/// unwitnessed, **stroke alignment had no pixel that could fail on either
/// route** — every inside- and outside-aligned stroke in the application could
/// silently render as a full-width CENTRE stroke, wrong by a factor of two in
/// width and by half a pen in offset, at a fully green board.
///
/// 📌 EVERY MARGIN BELOW IS COMPUTED FROM THE BAND ARITHMETIC AND WRITTEN DOWN,
/// never eyeballed — the miter arm's first cut in PR #79 went red at HEAD for
/// sitting 1.5px inside an antialiasing edge.
#[cfg(all(test, target_arch = "wasm32"))]
mod stroke_alignment_laws {
    use super::browser_probe::{alpha_at, surface};
    use super::*;
    use crate::geometry::element::{Color, StrokeAlign};
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    const CX: f64 = 32.0;
    const CY: f64 = 32.0;

    fn pen(width: f64) -> StrokeStyle {
        StrokeStyle { width, cap: LineCap::Butt, join: LineJoin::Miter, miter: 4.0, dash: Vec::new(), dash_offset: 0.0 }
    }

    /// ⛔ `stroke_rect` DRAWS A BORDER AND LEAVES THE INTERIOR ALONE.
    ///
    /// Kills the whole-op deletion of `stroke_rect`. Reachable from two
    /// production sites — the direct `Rect` arm (`element_render.rs:1284`) and
    /// outline mode (`:1573`).
    ///
    /// ⛔ AND THE PEN STRADDLES THE EDGE, which is a second law and needs its own
    /// probes. An arm reading only "painted at the edge, clear at the centre"
    /// cannot tell a straddling pen from one INSET wholly inside the rect —
    /// both paint at x=16 and both leave the centre clear. Direct2D has carried
    /// `stroke_rect_straddles_the_edge_it_is_given` all along; this is the
    /// Canvas2D twin, written after intersecting the two ports' arm lists.
    ///
    /// 📌 MARGINS. The rect is `(16,16)-(48,48)` with a 16px CENTRE pen, so along
    /// y=32 the painted band is x ∈ [8,24]. The four probes and what each
    /// lowering would read:
    ///
    /// | probe | straddle (correct) | inset [16,32] | outset [0,16] |
    /// |---|---|---|---|
    /// | x=4  | clear | clear | paint |
    /// | x=12 | paint | clear | paint |
    /// | x=28 | clear | paint | clear |
    /// | x=32 (centre) | clear | clear | clear |
    ///
    /// All three rows are distinct, so the arm separates the correct lowering
    /// from BOTH one-sided alternatives rather than just one. Every probe is
    /// **4px** clear of the nearest band edge, computed, not eyeballed.
    #[wasm_bindgen_test]
    fn stroke_rect_paints_its_border_straddling_the_edge_and_not_its_interior() {
        let (_c, ctx) = surface(64, 64);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.stroke_rect(
                Rect { x: 16.0, y: 16.0, w: 32.0, h: 32.0 },
                &Brush::Solid(Color::WHITE), &pen(16.0), 1.0,
            );
        }
        let got = (
            alpha_at(&ctx, 4.0, CY),
            alpha_at(&ctx, 12.0, CY),
            alpha_at(&ctx, 28.0, CY),
            alpha_at(&ctx, CX, CY),
        );
        assert_eq!(got, (0, 255, 0, 0),
                   "a stroked rect paints a band STRADDLING its edge and leaves \
                    the interior empty; got {got:?}. All-zero is the whole-op \
                    failure — `stroke_rect` drawing NOTHING, which left this lane \
                    at 65/65 before this arm existed. (0,0,255,0) is an INSET \
                    pen, (255,255,0,0) an OUTSET one, and a 255 in the last slot \
                    means the op filled rather than stroked.");
    }

    /// ⛔ `clip` RESTRICTS WHAT A LATER PAINT CAN REACH.
    ///
    /// Kills the whole-op deletion of `clip`. Two probes on ONE surface, so the
    /// arm reads as a single claim: the same `fill_rect` covering the entire
    /// canvas must land inside the clip and nowhere else.
    ///
    /// 📌 MARGINS. The clip is `(24,24)-(40,40)`; the inside probe is the centre
    /// (32,32), **8px** from every clip edge, and the outside probe (8,8) is
    /// **16px** beyond the nearest corner. No probe is within 8px of an edge.
    #[wasm_bindgen_test]
    fn a_clip_bounds_the_paint_that_follows_it() {
        let (_c, ctx) = surface(64, 64);
        {
            let mut p = Canvas2dPainter::new(&ctx);
            p.clip(
                &[
                    PathCommand::MoveTo { x: 24.0, y: 24.0 },
                    PathCommand::LineTo { x: 40.0, y: 24.0 },
                    PathCommand::LineTo { x: 40.0, y: 40.0 },
                    PathCommand::LineTo { x: 24.0, y: 40.0 },
                    PathCommand::ClosePath,
                ],
                FillRule::NonZero,
            );
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 64.0, h: 64.0 },
                        &Brush::Solid(Color::WHITE), 1.0);
        }
        let inside = alpha_at(&ctx, CX, CY);
        let outside = alpha_at(&ctx, 8.0, 8.0);
        assert_eq!(inside, 255, "inside the clip the paint must land; got {inside}");
        assert_eq!(outside, 0,
                   "outside the clip NOTHING may land; got {outside}. A 255 here \
                    is the whole-op failure — `clip` doing nothing, so every \
                    inside- and outside-aligned PATH stroke silently renders as \
                    a full-width CENTRE stroke.");
    }

    /// ⛔ `clip` HONOURS THE WINDING RULE IT IS HANDED.
    ///
    /// ⭐ FOUND BY THE SYMMETRIC-DIFFERENCE EXERCISE, IN CODE THIS VERY ROW HAD
    /// JUST TOUCHED. Direct2D has carried `clip_honours_the_winding_rule_it_is_given`
    /// all along; the arm above passes `NonZero` only, so after writing it the
    /// mutant *`clip` ignores `w` and always clips NonZero* still **SURVIVED** at
    /// 68/68. Measured, not suspected. ⇒ **Giving an op its first witness does
    /// not witness the op's PARAMETERS** — the same shape as the census/whole-op
    /// distinction one level down.
    ///
    /// Two rings wound the SAME way, nested. Under `NonZero` the inner ring adds
    /// to the winding and the whole outer square clips; under `EvenOdd` the inner
    /// ring is a hole. Both rules are driven on one surface each and the two
    /// answers must differ — a backend dropping `w` gives them the same answer
    /// whichever rule it defaulted to.
    ///
    /// 📌 MARGINS. Outer ring `(16,16)-(48,48)`, inner `(24,24)-(40,40)`. The
    /// centre probe (32,32) is **8px** inside the inner ring; the annulus probe
    /// (20,32) sits **4px** from the outer edge and **4px** from the inner.
    #[wasm_bindgen_test]
    fn a_clip_honours_the_winding_rule_it_is_given() {
        let ring = |x0: f64, y0: f64, x1: f64, y1: f64| {
            [
                PathCommand::MoveTo { x: x0, y: y0 },
                PathCommand::LineTo { x: x1, y: y0 },
                PathCommand::LineTo { x: x1, y: y1 },
                PathCommand::LineTo { x: x0, y: y1 },
                PathCommand::ClosePath,
            ]
        };
        let under = |rule: FillRule| -> (u8, u8) {
            let (_c, ctx) = surface(64, 64);
            {
                let mut p = Canvas2dPainter::new(&ctx);
                let mut path = Vec::new();
                path.extend_from_slice(&ring(16.0, 16.0, 48.0, 48.0));
                path.extend_from_slice(&ring(24.0, 24.0, 40.0, 40.0));
                p.clip(&path, rule);
                p.fill_rect(Rect { x: 0.0, y: 0.0, w: 64.0, h: 64.0 },
                            &Brush::Solid(Color::WHITE), 1.0);
            }
            (alpha_at(&ctx, CX, CY), alpha_at(&ctx, 20.0, CY))
        };
        let nonzero = under(FillRule::NonZero);
        let evenodd = under(FillRule::EvenOdd);
        assert_eq!(nonzero, (255, 255),
                   "co-oriented nested rings under NON-ZERO clip as one solid \
                    square: both probes inside; got {nonzero:?}");
        assert_eq!(evenodd, (0, 255),
                   "the same rings under EVEN-ODD make the inner one a HOLE: the \
                    centre is outside the clip and the annulus is inside; got \
                    {evenodd:?}");
        // ⚖️ The parameter, stated as one claim: a backend ignoring `w` returns
        // the same pair for both rules, whichever way its default fell.
        assert_ne!(nonzero, evenodd, "the winding rule must change the clip; it did not");
    }

    /// ⛔⛔ THE THREE ALIGNMENTS PAINT THREE DIFFERENT BANDS.
    ///
    /// Kills the disabling of `stroke_ellipse_arc`'s inside/outside branch
    /// (flask's #89, RP3). Asserted as a TABLE rather than as one arm: a backend
    /// that dropped `align` gives rows the same answer, and the comparison
    /// catches it whichever alignment it happened to collapse to. That is the
    /// [[two-arms-one-variable]] discipline — three arms differing in exactly
    /// one variable, with the differences themselves asserted.
    ///
    /// ⛔ THE THIRD PROBE EXISTS BECAUSE THE FIRST TWO WERE NOT ENOUGH, AND THAT
    /// WAS MEASURED, NOT NOTICED IN REVIEW. With probes at r=24 and r=8 only,
    /// `Center` and `Outside` read IDENTICALLY — (255, 0) both — so a mutant
    /// collapsing `Outside` into `Center` would have survived an arm whose whole
    /// stated purpose is to separate the three. The outer probe at r=32 is the
    /// one that distinguishes them, and the `assert_ne!` triple below now covers
    /// all three pairs rather than two. ⇒ **A table's discriminating power is a
    /// property of its PROBES, not of the number of rows it prints.**
    ///
    /// 📌 MARGINS, from the band arithmetic. A circle `r = 20` at (48,48) on a
    /// 96×96 surface with a 16px pen puts the painted annulus at:
    ///
    /// | align | band (radius) | r=8 | r=24 | r=32 |
    /// |---|---|---|---|---|
    /// | `Center` | 12 → 28 | clear | paint | clear |
    /// | `Inside` | 4 → 20 | paint | clear | clear |
    /// | `Outside` | 20 → 36 | clear | paint | paint |
    ///
    /// All nine readings are **4px clear** of the nearest band edge — the
    /// tightest margin in the arm, computed, not eyeballed. The surface is 96
    /// wide rather than 64 precisely so the r=32 probe (x=80) fits.
    #[wasm_bindgen_test]
    fn the_three_stroke_alignments_paint_three_different_bands() {
        const OX: f64 = 48.0;
        const OY: f64 = 48.0;
        let banded = |align: StrokeAlign| -> (u8, u8, u8) {
            let (_c, ctx) = surface(96, 96);
            {
                let mut p = Canvas2dPainter::new(&ctx);
                p.stroke_ellipse_arc(
                    &EllipseArc {
                        cx: OX, cy: OY, rx: 20.0, ry: 20.0, rotation: 0.0,
                        start: 0.0, end: std::f64::consts::TAU, ccw: false,
                    },
                    &Brush::Solid(Color::WHITE), &pen(16.0), align, 1.0,
                );
            }
            (
                alpha_at(&ctx, OX + 8.0, OY),
                alpha_at(&ctx, OX + 24.0, OY),
                alpha_at(&ctx, OX + 32.0, OY),
            )
        };
        let centre = banded(StrokeAlign::Center);
        let inside = banded(StrokeAlign::Inside);
        let outside = banded(StrokeAlign::Outside);
        assert_eq!(centre, (0, 255, 0),
                   "a CENTRE pen straddles r=20, covering r=24 alone; got {centre:?}");
        assert_eq!(inside, (255, 0, 0),
                   "an INSIDE pen lies within r=20, covering r=8 alone; got {inside:?}");
        assert_eq!(outside, (0, 255, 255),
                   "an OUTSIDE pen lies beyond r=20, covering r=24 and r=32; got {outside:?}");
        // ⚖️ The branch, stated as one claim over ALL THREE PAIRS: a backend
        // that ignored `align`, or collapsed any one alignment into another,
        // would make two of these equal.
        assert_ne!(centre, inside, "`align` must change the picture; Center == Inside");
        assert_ne!(outside, inside, "`align` must change the picture; Outside == Inside");
        assert_ne!(centre, outside, "`align` must change the picture; Center == Outside");
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// A7 — THE KNOCKOUT BRACKET THROUGH THIS BACKEND, driven by the NATIVE walk
// (`document::paint::emit_document`, the same ops the corpus scene
// `a7_knockout.json` records) onto a canvas holding `B0`. The web's shipping
// walk is armed separately (`canvas::render::a7_knockout_pixel_tests`); this
// arm is the seam's: four regimes × three pixels, each expectation computed by
// the law (`a7_fixture::expect`), never typed.
// ═══════════════════════════════════════════════════════════════════════════
#[cfg(all(test, target_arch = "wasm32"))]
mod a7_knockout_bracket_tests {
    use super::browser_probe::{rgba_at, surface};
    use super::*;
    use crate::document::paint::a7_fixture as fx;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn render_at(doc: &crate::document::document::Document, xs: &[u32]) -> Vec<[i32; 3]> {
        let (_c, ctx) = surface(fx::W, fx::H);
        ctx.set_fill_style_str(&format!("rgb({},{},{})",
            (fx::B0[0] * 255.0).round(), (fx::B0[1] * 255.0).round(), (fx::B0[2] * 255.0).round()));
        ctx.fill_rect(0.0, 0.0, fx::W as f64, fx::H as f64);
        let mut p = Canvas2dPainter::new(&ctx);
        crate::document::paint::emit_document(&mut p, doc, crate::geometry::live::DEFAULT_PRECISION);
        xs.iter().map(|&x| {
            let (r, g, b, _) = rgba_at(&ctx, x as f64, fx::Y as f64);
            [r as i32, g as i32, b as i32]
        }).collect()
    }

    /// Row 216, A7.1's declared limit as a GUARD: a knockout group opened over
    /// a backdrop that is partially transparent (0 < α_B0 < 1) is where Route
    /// D is not exact (up to 124/255, row 213), so a debug build refuses it by
    /// name instead of fringing in silence. Planted: the whole target at α 0.5.
    /// The opaque backdrop of every other arm here is the control (no panic),
    /// and the "both" regime's empty B0 (inside the isolated page) the other.
    #[wasm_bindgen_test]
    #[should_panic(expected = "A7.1")]
    fn a71_a_knockout_over_a_partially_transparent_backdrop_is_refused() {
        let (_c, ctx) = surface(fx::W, fx::H);
        ctx.set_fill_style_str("rgba(204,204,51,0.5)");
        ctx.fill_rect(0.0, 0.0, fx::W as f64, fx::H as f64);
        let mut p = Canvas2dPainter::new(&ctx);
        crate::document::paint::emit_document(&mut p, &fx::document(false, true),
                                              crate::geometry::live::DEFAULT_PRECISION);
    }

    #[wasm_bindgen_test]
    fn a7_the_bracket_composites_the_native_walk_by_the_law() {
        let xs = [fx::OVERLAP_X, fx::LEAF_X, fx::OUTSIDE_X];
        let mut report = Vec::new();
        let mut worst = 0;
        for (name, iso, ko) in fx::REGIMES {
            let got = render_at(&fx::document(iso, ko), &xs);
            for (i, &x) in xs.iter().enumerate() {
                let want = fx::expect(iso, ko, &fx::children_at(x));
                worst = worst.max(fx::off(got[i], want));
                report.push(format!("{name} x={x}: got {:?} law {want:?}", got[i]));
            }
        }
        let report = report.join("; ");
        assert!(worst <= fx::TOL, "A7 on Canvas2dPainter off the law by {worst}: {report}");
    }

    /// The edge arms through the seam (A7.1 §4; mutants M8 and M11 red E1).
    #[wasm_bindgen_test]
    fn a7_the_bracket_edge_pixels_count_coverage_once() {
        let mut report = Vec::new();
        let mut worst = 0;
        for (arm, &(name, ..)) in fx::EDGES.iter().enumerate() {
            let got = render_at(&fx::edge_document(arm, false, true), &[fx::EDGE_X]);
            let want = fx::expect(false, true, &fx::edge_children(arm));
            let ratified = fx::expect_by(false, true, &fx::edge_children(arm), fx::ChildTerm::Ratified);
            worst = worst.max(fx::off(got[0], want));
            report.push(format!("{name}: got {:?} A7.1 {want:?} ratified {ratified:?}", got[0]));
        }
        let report = report.join("; ");
        console_log!("A7.1 Canvas2dPainter edge arms worst {worst}: {report}");
        assert!(worst <= fx::TOL, "A7.1 edge arms on Canvas2dPainter off the law by {worst}: {report}");
    }
}
