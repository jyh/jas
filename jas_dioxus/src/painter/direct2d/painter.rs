//! `Direct2DPainter` — the ratified 14-method seam, on Direct2D.
//!
//! B1 concluded PROCEED: every method lands on a named interface. This is the
//! unblocked part. Two capabilities are deliberately absent and say so loudly
//! rather than drawing something plausible:
//!
//!   * **masks** — `push_mask_layer`/`pop_mask_layer`. Blocked on the ELEMENT
//!     BRACKET ruling (JYH ruled option C, 2026-07-30; design with Starbuck).
//!     `Mask` carries only the law, and no frozen op opens the isolated
//!     element-body buffer a mask must eat into. B1 also established that
//!     `D2D1_LAYER_PARAMETERS1` serves NONE of the three variants, so this is
//!     not a case of "wire up the obvious layer call".
//!   * **the 15 non-Normal blend modes** — they need a backdrop snapshot plus a
//!     `CLSID_D2D1Blend` effect graph per blended primitive, and B1 found blend
//!     does not currently reach the seam in production at all.
//!
//! GROUP ALPHA IS FREE AND MUST STAY FREE. `push_group` is documented
//! non-isolated ("No offscreen is allocated"). The contract's own reading —
//! confirmed by B1 — is an owned multiply stack: effective alpha is
//! `product(open group alphas) * paint_alpha`, and overlaps COMPOUND because it
//! is one flat multiply. A `PushLayer` here would isolate and stop overlaps
//! compounding, i.e. would be WRONG. There is a test for that below.

use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1BitmapRenderTarget, ID2D1DeviceContext, CLSID_D2D1Blend,
    CLSID_D2D1ColorMatrix, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BLEND_PROP_MODE, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_PROPERTY_TYPE_ENUM,
    D2D1_COLORMATRIX_PROP_ALPHA_MODE, D2D1_COLORMATRIX_PROP_COLOR_MATRIX, D2D1_PROPERTY_TYPE_MATRIX_5X4,
};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLORMATRIX_ALPHA_MODE_STRAIGHT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BLEND_MODE, D2D1_BLEND_MODE_COLOR, D2D1_BLEND_MODE_COLOR_BURN,
    D2D1_BLEND_MODE_COLOR_DODGE, D2D1_BLEND_MODE_DARKEN, D2D1_BLEND_MODE_DIFFERENCE,
    D2D1_BLEND_MODE_EXCLUSION, D2D1_BLEND_MODE_HARD_LIGHT, D2D1_BLEND_MODE_HUE,
    D2D1_BLEND_MODE_LIGHTEN, D2D1_BLEND_MODE_LUMINOSITY, D2D1_BLEND_MODE_MULTIPLY,
    D2D1_BLEND_MODE_OVERLAY, D2D1_BLEND_MODE_SATURATION, D2D1_BLEND_MODE_SCREEN,
    D2D1_BLEND_MODE_SOFT_LIGHT,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COMPOSITE_MODE_DESTINATION_IN, D2D1_COMPOSITE_MODE_DESTINATION_OUT,
    D2D1_COMPOSITE_MODE_PLUS, D2D1_COMPOSITE_MODE_SOURCE_IN, D2D1_COMPOSITE_MODE_SOURCE_OVER,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_EXTEND_MODE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_MIRROR, D2D1_EXTEND_MODE_WRAP,
    ID2D1Geometry,
    D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
};
use windows_numerics::Matrix3x2;

use super::{convert, geometry, text};
use crate::geometry::element::Color;
use crate::painter::{StrokeAlign, 
    BlendMode, Brush, EllipseArc, FillRule, LineCap, Mask, Painter, PathCommand, Rect, StrokeStyle,
    TextRun, Transform,
};

/// What a `pop_state` has to undo, in strict LIFO order. D2D has no
/// canvas-style save/restore stack: `SaveDrawingState` needs a whole
/// `ID2D1DrawingStateBlock` per save, and clips must be popped by the exact
/// call that pushed them. Mixing `PopLayer` and `PopAxisAlignedClip` is legal
/// but ONLY in reverse order, and `PushAxisAlignedClip` returns no error code —
/// a mismatch surfaces as a failed `EndDraw`, far from its cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pop {
    Layer,
    AxisAlignedClip,
}

struct Frame {
    transform: Matrix3x2,
    opened: Vec<Pop>,
}

/// One open isolated layer (A6): its own surface in the parent's frame, plus
/// the alpha and blend consumed once at the closing composite.
struct LayerTarget {
    /// Kept because `GetBitmap` is how the composite reads the layer back.
    brt: ID2D1BitmapRenderTarget,
    /// The same object as `brt`, pre-cast, so the hot accessor never casts.
    rt: ID2D1RenderTarget,
    alpha: f64,
    #[allow(dead_code)] // consumed at the composite once non-Normal blends land
    blend: BlendMode,
    /// A6 §3.2: the open-group product RESTARTS at 1.0 inside the layer, so the
    /// parent's is set aside here and restored by the pop.
    saved_group_alphas: Vec<f64>,
    /// The mask this layer's body must be eaten into at composite time, if any.
    ///
    /// ⭐ THE LAW IS APPLIED AT THE BLIT, NOT AT `pop_mask_layer`, and that is
    /// the design rather than a convenience. A6 puts the isolated layer there
    /// precisely so the law has a finished body buffer to eat into; applying it
    /// earlier would mean masking a surface that is still open for drawing, and
    /// D2D has no way to re-run a composite over a target mid-`BeginDraw`.
    mask: Option<(ID2D1Bitmap, Mask)>,
    /// A6's isolated layer, or one of A7's two knockout surfaces.
    kind: LayerKind,
}

/// What an entry of the layer stack is.
enum LayerKind {
    /// A6 — an isolated layer, composited once at its pop.
    Isolated,
    /// A7 — the shape artwork of the innermost knockout group's next child,
    /// drawn at alpha context 1.0 with no inherited group blend; it never
    /// lands, it becomes `f`. The parent's group blends are set aside here.
    KnockoutShape { saved_group_blends: Vec<BlendMode> },
    /// A7 — the child surface `T`, seeded from the group's `B0`; the body
    /// draws on it NON-isolated (the open-group product unchanged).
    KnockoutChild,
}

/// One open knockout group (A7).
struct KnockoutGroup {
    /// `B0`: the parent's device pixels at `push_knockout_layer`.
    b0: ID2D1Bitmap,
    /// `f` of the child currently open.
    shape: Option<ID2D1Bitmap>,
    /// `layers.len()` at the push: the group's children sit at this depth.
    depth: usize,
}

/// Row 216, A7.1's declared limit as a GUARD (debug builds only: a CPU
/// readback of the backdrop is too costly per frame in release). Route D is
/// exact only where `B0` is opaque or empty per pixel (addendum A7.1 §2) and
/// errs by up to 124/255 in between (row 213). Every walk today paints `B0`
/// opaque or empty, so this fires only for a new caller, and names the limit.
/// A readback that cannot be made is not a refusal (it returns quietly).
#[cfg(debug_assertions)]
fn refuse_partial_backdrop(dc: &ID2D1DeviceContext, b0: &ID2D1Bitmap) {
    use windows::Win32::Graphics::Direct2D::{
        D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_PROPERTIES1,
        D2D1_MAP_OPTIONS_READ,
    };
    unsafe {
        let size = b0.GetPixelSize();
        if size.width == 0 || size.height == 0 { return; }
        let (mut dx, mut dy) = (0f32, 0f32);
        b0.GetDpi(&mut dx, &mut dy);
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: b0.GetPixelFormat(),
            dpiX: dx, dpiY: dy,
            bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let Ok(cpu) = dc.CreateBitmap(size, None, 0, &props) else { return };
        if cpu.CopyFromBitmap(None, b0, None).is_err() { return; }
        let Ok(map) = cpu.Map(D2D1_MAP_OPTIONS_READ) else { return };
        let mut bad = None;
        'rows: for y in 0..size.height as usize {
            let row = std::slice::from_raw_parts(map.bits.add(y * map.pitch as usize), size.width as usize * 4);
            for (x, p) in row.chunks_exact(4).enumerate() {
                if p[3] != 0 && p[3] != 255 { bad = Some((x, y, p[3])); break 'rows; }
            }
        }
        let _ = cpu.Unmap();
        if let Some((x, y, a)) = bad {
            panic!("A7.1 §2: a knockout group opened over a partially transparent backdrop \
                    (pixel {x},{y} of {}x{}, alpha {a}); Route D is exact only where B0 is opaque \
                    or empty. Paint B0 opaque or empty first, or bring the limit to a ruling.",
                   size.width, size.height);
        }
    }
}

/// One open mask bracket: its own surface, and the law to apply on close.
struct MaskTarget {
    brt: ID2D1BitmapRenderTarget,
    rt: ID2D1RenderTarget,
    law: Mask,
}

pub struct Direct2DPainter<'a> {
    base_rt: &'a ID2D1RenderTarget,
    frames: Vec<Frame>,
    /// The owned multiply stack. See the module note: NOT a layer.
    group_alphas: Vec<f64>,
    /// The BLEND of each open `push_group`, parallel to `group_alphas`.
    ///
    /// ⭐ ROW CM's last golden. A group is NON-ISOLATED by contract: its blend
    /// applies to every descendant primitive against the LIVE backdrop, one
    /// primitive at a time. That is a different job from the isolated layer's
    /// single closing composite, and it is why this is a stack of MODES rather
    /// than a surface.
    ///
    /// ⛔ THE INNERMOST WINS, not a product. The seam's own contract: "a nested
    /// `push_group` resets it and leaf primitives inherit the innermost group's
    /// blend -- matching today, where a Group's own mode is overridden by its
    /// children." Compounding them would invent a behaviour no port has.
    group_blends: Vec<BlendMode>,
    /// Open isolated layers, innermost last. Empty is the common case and
    /// costs one `is_empty` per draw.
    layers: Vec<LayerTarget>,
    /// Open mask brackets. While one is open every draw is MASK CONTENT and
    /// goes to the mask surface, never to the body.
    masks: Vec<MaskTarget>,
    /// ⛔ A FAILED OPEN MUST NOT SILENTLY DRAW ON THE PARENT. If the layer
    /// surface cannot be made, the body would composite against the very
    /// backdrop it was supposed to be isolated from -- visibly wrong, and
    /// invisible to a display-list golden. Counting the failure keeps the
    /// matching pop balanced and composites nothing. Same law as canvas2d.
    failed_layers: usize,
    /// ⛔ A TEXT RUN THIS BACKEND COULD NOT DRAW, HELD FOR THE CALLER TO COLLECT.
    ///
    /// `Painter::draw_text_run` returns `()` and the trait is FROZEN, so a
    /// failure inside it has no return path — which is exactly how
    /// `draw_fast_run`'s `bool` came to be discarded and an unresolvable font
    /// came to draw nothing while reporting nothing. This field is the return
    /// path the signature cannot have: the painter records, and `replay` drains
    /// it into the report through [`take_text_refusal`](Self::take_text_refusal).
    ///
    /// Same shape as `failed_layers` above and for the same reason — a failure
    /// the display list cannot express must still be counted somewhere.
    text_refusal: Option<&'static str>,
    /// A7: open knockout groups, innermost last; `None` for a group whose
    /// backdrop could not be snapshotted (it degrades to ordinary compositing).
    knockouts: Vec<Option<KnockoutGroup>>,
    /// ⛔ A FAILED OPEN MUTES, IT NEVER LANDS THE SHAPE: when a knockout shape
    /// surface cannot be made, its artwork draws under an EMPTY axis-aligned
    /// clip (popped at `pop_knockout_shape`), so nothing of it paints and the
    /// body that follows composites ordinarily onto the parent.
    muted_shapes: Vec<bool>,
}

impl<'a> Direct2DPainter<'a> {
    pub fn new(rt: &'a ID2D1RenderTarget) -> Self {
        Self {
            base_rt: rt,
            frames: Vec::new(),
            group_alphas: Vec::new(),
            group_blends: Vec::new(),
            layers: Vec::new(),
            masks: Vec::new(),
            failed_layers: 0,
            text_refusal: None,
            knockouts: Vec::new(),
            muted_shapes: Vec::new(),
        }
    }

    /// Take the last text refusal, if the previous `draw_text_run` could not
    /// draw. Clears it, so one refusal is reported once.
    ///
    /// ⚠️ NOT ON THE `Painter` TRAIT, deliberately. The trait is frozen and a
    /// backend-specific collection point is not contract vocabulary; `replay`
    /// holds a concrete `&mut Direct2DPainter` and can simply ask.
    pub fn take_text_refusal(&mut self) -> Option<&'static str> {
        self.text_refusal.take()
    }

    /// Re-composite `body` through `mask` under `law`, onto a fresh surface.
    ///
    /// THE THREE A6 LAWS, LOWERED ONTO D2D COMPOSITE MODES:
    ///
    /// | law | graph |
    /// |---|---|
    /// | `LuminanceClipIn` | mask -> ColorMatrix (BT.601 on the premultiplied colour, into alpha), then body SOURCE_IN |
    /// | `AlphaClipOut` | body, then mask DESTINATION_OUT |
    /// | `AlphaRevealOutsideBbox` | mask, then all OUTSIDE the bbox filled opaque **under `frame`**, then body SOURCE_IN |
    ///
    /// ⛔ THE THIRD IS THE FIRST WITH RAW ALPHA, NOT THE SECOND WITH A CLIP:
    /// `alpha * M` inside the box, so the body stays where the mask covers it.
    /// This table called it "the second with a clip" until row 620, and the
    /// backend drew exactly that: DESTINATION_OUT, the mask inverted inside
    /// its box. Outside the box the filled complement makes `M` one, so
    /// nothing changes there, whatever the mask artwork holds.
    ///
    /// ⛔ `frame` IS THE MASKED ELEMENT'S FRAME, the parent's transform at the
    /// layer's pop: `bbox` arrives in it (`emit_masked_element`), and the
    /// composite runs at the identity. The complement is a GEOMETRY under that
    /// frame, not a `PushAxisAlignedClip`, because a turned frame makes the
    /// box a turned rectangle on the surface and an axis-aligned clip takes
    /// its bounds (`a_reveal_mask_box_turns_with_the_element_exactly`).
    ///
    /// ⛔ LUMINANCE IS THE LAW'S, NOT THE EFFECT'S: `M = A * (0.299 R + 0.587 G
    /// + 0.114 B)`, BT.601 (`painter/mod.rs`), as the web and the Mac weigh it.
    /// `CLSID_D2D1LuminanceToAlpha`, which stood here until row 620, has
    /// weights of its own (BT.709), so a red mask kept 54 of 255 on Windows
    /// and 76 everywhere else. The colour matrix carries the law's weights
    /// into alpha in STRAIGHT mode, which applies them to the premultiplied
    /// pixel as it is: that product IS `A * lum`, so a faded mask weighs
    /// less (`a_mask_weighs_its_light_as_the_law_does`).
    ///
    /// ⚠️ No cross-backend comparison is claimed or implied. Establishing one
    /// would be its own row with its own harness, priced first (helm, 08/29).
    fn apply_mask(&self, body: &ID2D1Bitmap, mask: &ID2D1Bitmap, law: Mask, frame: &Matrix3x2) -> Option<ID2D1Bitmap> {
        let (brt, rt) = self.open_surface()?;
        // The composite runs in DEVICE space: both bitmaps are already in the
        // parent's frame, so a transform here would apply it twice.
        unsafe { rt.SetTransform(&Matrix3x2::identity()) };
        let dc: ID2D1DeviceContext = rt.cast().ok()?;

        let ok = (|| -> Option<()> {
            match law {
                Mask::LuminanceClipIn => {
                    let eff = unsafe { dc.CreateEffect(&CLSID_D2D1ColorMatrix) }.ok()?;
                    // D2D_MATRIX_5X4_F, row-major: rows are the inputs R, G, B,
                    // A and 1, columns the outputs R, G, B, A. Only alpha out.
                    let mut m = [0f32; 20];
                    (m[3], m[7], m[11]) = (0.299, 0.587, 0.114);
                    let bytes: Vec<u8> = m.iter().flat_map(|v| v.to_le_bytes()).collect();
                    unsafe {
                        eff.SetValue(D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32,
                                     D2D1_PROPERTY_TYPE_MATRIX_5X4, &bytes).ok()?;
                        eff.SetValue(D2D1_COLORMATRIX_PROP_ALPHA_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM,
                                     &D2D1_COLORMATRIX_ALPHA_MODE_STRAIGHT.0.to_le_bytes()).ok()?;
                        eff.SetInput(0, mask, true);
                    }
                    let out = unsafe { eff.GetOutput() }.ok()?;
                    unsafe {
                        dc.DrawImage(&out, None, None,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            D2D1_COMPOSITE_MODE_SOURCE_OVER);
                        dc.DrawImage(body, None, None,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            D2D1_COMPOSITE_MODE_SOURCE_IN);
                    }
                }
                Mask::AlphaClipOut => unsafe {
                    dc.DrawImage(body, None, None,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    dc.DrawImage(mask, None, None,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_DESTINATION_OUT);
                },
                Mask::AlphaRevealOutsideBbox { bbox } => {
                    // Everything but the box: a huge rect grouped with the box
                    // under ALTERNATE fill, as the outside stroke's region is.
                    let f = unsafe { rt.GetFactory() }.ok()?;
                    let big = D2D_RECT_F { left: -1.0e7, top: -1.0e7, right: 1.0e7, bottom: 1.0e7 };
                    let r = D2D_RECT_F {
                        left: bbox.x as f32,
                        top: bbox.y as f32,
                        right: (bbox.x + bbox.w) as f32,
                        bottom: (bbox.y + bbox.h) as f32,
                    };
                    let parts: [Option<ID2D1Geometry>; 2] = [
                        Some(unsafe { f.CreateRectangleGeometry(&big) }.ok()?.into()),
                        Some(unsafe { f.CreateRectangleGeometry(&r) }.ok()?.into()),
                    ];
                    let outside = unsafe {
                        f.CreateGeometryGroup(convert::fill_mode(FillRule::EvenOdd), &parts)
                    }.ok()?;
                    let opaque = unsafe {
                        rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None)
                    }.ok()?;
                    unsafe {
                        dc.DrawImage(mask, None, None,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            D2D1_COMPOSITE_MODE_SOURCE_OVER);
                        rt.SetTransform(frame);
                        rt.FillGeometry(&outside, &opaque, None);
                        rt.SetTransform(&Matrix3x2::identity());
                        dc.DrawImage(body, None, None,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            D2D1_COMPOSITE_MODE_SOURCE_IN);
                    }
                },
            }
            Some(())
        })();

        unsafe { let _ = rt.EndDraw(None, None); }
        ok?;
        unsafe { brt.GetBitmap() }.ok()
    }

    /// The D2D effect mode for one of the fifteen non-Normal blends.
    ///
    /// ⛔ `Normal` IS DELIBERATELY ABSENT — it returns `None`, and the caller
    /// takes the plain `DrawBitmap` path. There is no D2D "normal" blend mode
    /// (source-over is not in that enum), so a mapping that invented one would
    /// have to pick a wrong answer and hide it behind a total function.
    ///
    /// jas's sixteen are a SUBSET of D2D's twenty-six; every line below is the
    /// same law under the same name in the W3C compositing spec, which is what
    /// both vocabularies are derived from.
    fn d2d_blend_mode(blend: BlendMode) -> Option<D2D1_BLEND_MODE> {
        Some(match blend {
            BlendMode::Normal => return None,
            BlendMode::Multiply => D2D1_BLEND_MODE_MULTIPLY,
            BlendMode::Screen => D2D1_BLEND_MODE_SCREEN,
            BlendMode::Darken => D2D1_BLEND_MODE_DARKEN,
            BlendMode::Lighten => D2D1_BLEND_MODE_LIGHTEN,
            BlendMode::ColorBurn => D2D1_BLEND_MODE_COLOR_BURN,
            BlendMode::ColorDodge => D2D1_BLEND_MODE_COLOR_DODGE,
            BlendMode::Overlay => D2D1_BLEND_MODE_OVERLAY,
            BlendMode::SoftLight => D2D1_BLEND_MODE_SOFT_LIGHT,
            BlendMode::HardLight => D2D1_BLEND_MODE_HARD_LIGHT,
            BlendMode::Difference => D2D1_BLEND_MODE_DIFFERENCE,
            BlendMode::Exclusion => D2D1_BLEND_MODE_EXCLUSION,
            BlendMode::Hue => D2D1_BLEND_MODE_HUE,
            BlendMode::Saturation => D2D1_BLEND_MODE_SATURATION,
            BlendMode::Color => D2D1_BLEND_MODE_COLOR,
            BlendMode::Luminosity => D2D1_BLEND_MODE_LUMINOSITY,
        })
    }

    /// A snapshot of `parent`'s current pixels — the BACKDROP a blend needs.
    ///
    /// ⛔ A BLEND IS A FUNCTION OF TWO IMAGES AND ONE OF THEM IS ALREADY ON THE
    /// TARGET. That is the whole reason non-Normal blend stayed unbuilt here:
    /// every other composite in this backend is a one-way write, and this is the
    /// only one that has to READ what is underneath. `CopyFromRenderTarget` is
    /// that read; it copies DEVICE pixels, so like the closing blit it is only
    /// correct at identity.
    fn snapshot(&self, parent: &ID2D1RenderTarget) -> Option<ID2D1Bitmap> {
        let dc: ID2D1DeviceContext = parent.cast().ok()?;
        let brt = unsafe {
            dc.CreateCompatibleRenderTarget(None, None, None, Default::default())
        }.ok()?;
        let bmp = unsafe { brt.GetBitmap() }.ok()?;
        unsafe { bmp.CopyFromRenderTarget(None, parent, None) }.ok()?;
        Some(bmp)
    }

    /// Composite `body` onto `parent` under a non-Normal `blend`, at `eff`.
    ///
    /// ⚖️ THE ALPHA MODULATES THE RESULT, NOT THE SOURCE, and getting that
    /// backwards is the one arithmetic trap here. W3C compositing gives
    /// `Cr = (1 - as)·Cb + as·Blend(Cb, Cs)` — the layer alpha weights the
    /// BLENDED colour against the backdrop. Pre-multiplying it into `Cs` and
    /// then blending gives `Blend(Cb, as·Cs)`, which for a 0.5-alpha multiply
    /// over 0.8 yields 0.20 where the right answer is 0.60: a plausible picture
    /// and the wrong one.
    ///
    /// So: blend at FULL strength into a scratch surface, then source-over that
    /// result at `eff`. Because the parent still holds `Cb`, that composite IS
    /// the formula above — no separate lerp is needed and none is written.
    ///
    /// Returns `false` on any failure so the caller can fall back rather than
    /// drop the layer entirely.
    fn composite_blended(
        &self,
        parent: &ID2D1RenderTarget,
        body: &ID2D1Bitmap,
        eff: f32,
        blend: BlendMode,
    ) -> bool {
        let Some(mode) = Self::d2d_blend_mode(blend) else { return false };
        let Some(backdrop) = self.snapshot(parent) else { return false };
        let Ok(dc) = parent.cast::<ID2D1DeviceContext>() else { return false };
        let Ok(brt) = (unsafe {
            dc.CreateCompatibleRenderTarget(None, None, None, Default::default())
        }) else { return false };
        let Ok(rt) = brt.cast::<ID2D1RenderTarget>() else { return false };
        let Ok(scratch) = rt.cast::<ID2D1DeviceContext>() else { return false };

        let ok = (|| -> Option<()> {
            unsafe {
                rt.BeginDraw();
                // Identity: both inputs are already device-space bitmaps.
                rt.SetTransform(&Matrix3x2::identity());
                rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            }
            let fx = unsafe { scratch.CreateEffect(&CLSID_D2D1Blend) }.ok()?;
            unsafe {
                // ⛔ INPUT 0 IS THE DESTINATION (the backdrop), INPUT 1 THE
                // SOURCE. Swapping them is invisible for Multiply and Screen —
                // both commutative — and WRONG for ColorBurn, Overlay,
                // HardLight and the rest of the separable set. A Multiply-only
                // corpus structurally cannot catch it, which is why the order is
                // stated here rather than left to the reader.
                fx.SetInput(0, &backdrop, true);
                fx.SetInput(1, body, true);
                fx.SetValue(
                    D2D1_BLEND_PROP_MODE.0 as u32,
                    D2D1_PROPERTY_TYPE_ENUM,
                    &mode.0.to_le_bytes(),
                ).ok()?;
                let out = fx.GetOutput().ok()?;
                scratch.DrawImage(
                    &out, None, None,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    D2D1_COMPOSITE_MODE_SOURCE_OVER,
                );
            }
            Some(())
        })();
        unsafe { let _ = rt.EndDraw(None, None); }
        if ok.is_none() { return false; }

        let Ok(blended) = (unsafe { brt.GetBitmap() }) else { return false };
        unsafe {
            parent.DrawBitmap(
                &blended, None, eff,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
        true
    }

    /// The innermost open group's blend, when it is not Normal.
    ///
    /// ⚠️ NOT A PRODUCT OVER THE STACK. See `group_blends`: the contract says
    /// the innermost wins and a nested group RESETS it.
    fn active_group_blend(&self) -> Option<BlendMode> {
        match self.group_blends.last() {
            Some(b) if *b != BlendMode::Normal => Some(*b),
            _ => None,
        }
    }

    /// Draw one primitive, blending it against the LIVE backdrop when a
    /// non-Normal group is open.
    ///
    /// ⭐ ROW CM's last golden, and the shape of the job is the whole point.
    /// `pop_isolated_layer` blends ONCE, at the close, because a layer is
    /// isolated: its contents are flattened first and meet the backdrop as one
    /// image. A GROUP is non-isolated, so each primitive must meet the backdrop
    /// on its own -- **including the backdrop its siblings just changed**. That
    /// is what makes two overlapping half-multiplies compound to 0.20 rather
    /// than flatten to 0.40, and it is asserted by
    /// `overlapping_primitives_in_a_blended_group_compound_rather_than_isolate`.
    ///
    /// ⇒ So this is a surface + composite PER PRIMITIVE. It is the expensive
    /// shape, and it is the correct one; a spike backend buys correctness here
    /// and prices speed later.
    ///
    /// ⛔ THE BRUSH IS BUILT INSIDE THE CLOSURE, on the scratch target, never
    /// hoisted. A D2D brush belongs to the render target that created it, so a
    /// brush made on the parent and used on the scratch is a resource crossing a
    /// boundary it does not cross -- the same class as the
    /// `GetIUnknownForObject` heap corruption this lane already found once.
    fn blended_primitive(&mut self, f: impl FnOnce(&ID2D1RenderTarget)) {
        let Some(blend) = self.active_group_blend() else {
            f(&self.rt());
            return;
        };
        let parent = self.rt();
        let Some((brt, rt)) = self.open_surface() else {
            // A scratch we cannot make must not silently drop the primitive:
            // drawing it unblended is a wrong colour, drawing nothing is a
            // missing shape, and the second is the worse failure here.
            f(&parent);
            return;
        };
        f(&rt);
        unsafe { let _ = rt.EndDraw(None, None); }
        let Ok(bmp) = (unsafe { brt.GetBitmap() }) else { return };

        // The composite runs at identity: the primitive was already drawn under
        // the parent's transform, so applying it again would double it.
        let mut saved = Matrix3x2::identity();
        unsafe { parent.GetTransform(&mut saved) };
        unsafe { parent.SetTransform(&Matrix3x2::identity()) };
        if !self.composite_blended(&parent, &bmp, 1.0, blend) {
            unsafe {
                parent.DrawBitmap(&bmp, None, 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
        }
        unsafe { parent.SetTransform(&saved) };
    }

    /// THE TARGET EVERY DRAW GOES TO: the innermost open isolated layer, or the
    /// base render target when none is open.
    ///
    /// Returns an OWNED clone rather than a borrow, deliberately. A borrow tied
    /// to `&self` cannot coexist with the `&mut self` the draw methods hold, and
    /// the workarounds are worse than one AddRef: a COM clone is a refcount
    /// bump, and it keeps every call site reading as it did before.
    fn rt(&self) -> ID2D1RenderTarget {
        // ORDER MATTERS: a mask bracket is INSIDE whatever layer is open, so an
        // open mask wins. Getting this backwards would draw the mask content
        // into the body it is supposed to be masking -- and the body would look
        // plausible, which is the worst way to be wrong.
        if let Some(m) = self.masks.last() {
            return m.rt.clone();
        }
        match self.layers.last() {
            Some(l) => l.rt.clone(),
            None => self.base_rt.clone(),
        }
    }

    /// Make a fresh transparent surface in the CURRENT target's frame.
    /// Shared by the isolated-layer and mask-bracket opens: both need exactly
    /// this, and two copies would drift.
    fn open_surface(&self) -> Option<(ID2D1BitmapRenderTarget, ID2D1RenderTarget)> {
        let parent = self.rt();
        let dc: ID2D1DeviceContext = parent.cast().ok()?;
        let brt = unsafe {
            dc.CreateCompatibleRenderTarget(None, None, None, Default::default())
        }.ok()?;
        let rt: ID2D1RenderTarget = brt.cast().ok()?;
        let mut t = Matrix3x2::identity();
        unsafe { parent.GetTransform(&mut t) };
        unsafe { rt.SetTransform(&t) };
        unsafe { rt.BeginDraw() };
        unsafe { rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 })) };
        Some((brt, rt))
    }

    /// A7.1: close the innermost knockout group's open child, if one is
    /// open: `S ← (1−f)·S + [T − (1−f)·B0]` (coverage counts once), by Route
    /// D. `Q'` = `B0` erased by `f` (DESTINATION_OUT) over an opaque black kept
    /// inside `B0` (DESTINATION_IN); the bracket `R` = a `CLSID_D2D1Blend`
    /// DIFFERENCE graph, INPUT 0 `T` and INPUT 1 `Q'` (for opaque operands
    /// `|T − Q'| = T − Q'`, since `T ≥ (1−f)·B0`); then on the parent
    /// `S ← S·(1−f)` (DESTINATION_OUT) and `S ← S + R` (PLUS). All at
    /// identity: every surface here is a device-space bitmap. A7's
    /// DESTINATION_IN keep is gone (the bracket is zero outside the shape).
    /// Both platform behaviours are measured exact within 1 by
    /// `a71_difference_of_two_opaque_pixels_is_the_absolute_difference` and
    /// `a71_plus_saturates_alpha_at_one_with_the_colour_sum_intact`. ⛔
    /// SOURCE_OVER in place of PLUS gives `T + (1−α_T)·S`, a contract
    /// violation. ⚠️ Exact only where `B0` is opaque or empty per pixel
    /// (addendum A7.1 §2), the declared limit.
    fn close_knockout_child(&mut self) {
        let Some(Some(g)) = self.knockouts.last() else { return };
        if self.layers.len() != g.depth + 1
            || !matches!(self.layers.last().map(|l| &l.kind), Some(LayerKind::KnockoutChild))
        {
            return;
        }
        let child = self.layers.pop().expect("checked above");
        self.group_alphas = child.saved_group_alphas;
        let Some(Some(g)) = self.knockouts.last_mut() else { return };
        let Some(f) = g.shape.take() else {
            unsafe { let _ = child.rt.EndDraw(None, None); }
            return;
        };
        let b0 = g.b0.clone();
        let Ok(cdc) = child.rt.cast::<ID2D1DeviceContext>() else { return };
        let parent = self.rt();
        let Ok(pdc) = parent.cast::<ID2D1DeviceContext>() else { return };
        let Some(bracket) = Self::knockout_bracket(&pdc, &child.brt, &b0, &f) else {
            // No scratch surface: keep T inside f, A7's first child term. Off
            // by f·(1−f)·B0 on antialiased edges only, where adding T
            // unsubtracted would add B0 everywhere outside the shape.
            unsafe {
                child.rt.SetTransform(&Matrix3x2::identity());
                cdc.DrawImage(&f, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                              D2D1_COMPOSITE_MODE_DESTINATION_IN);
                let _ = child.rt.EndDraw(None, None);
            }
            let Ok(t) = (unsafe { child.brt.GetBitmap() }) else { return };
            Self::erase_and_add(&parent, &pdc, &f, &t);
            return;
        };
        Self::erase_and_add(&parent, &pdc, &f, &bracket);
    }

    /// `S ← S·(1−f)` (DESTINATION_OUT), then `S ← S + r` (PLUS), at identity.
    fn erase_and_add(parent: &ID2D1RenderTarget, pdc: &ID2D1DeviceContext,
                     f: &ID2D1Bitmap, r: &ID2D1Bitmap) {
        let mut saved = Matrix3x2::identity();
        unsafe {
            parent.GetTransform(&mut saved);
            parent.SetTransform(&Matrix3x2::identity());
            pdc.DrawImage(f, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                          D2D1_COMPOSITE_MODE_DESTINATION_OUT);
            pdc.DrawImage(r, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                          D2D1_COMPOSITE_MODE_PLUS);
            parent.SetTransform(&saved);
        }
    }

    /// A7.1, Route D: end the child `T` (still drawing on `child`) and return
    /// the bracket `T − (1−f)·B0` as a device-space bitmap.
    ///
    /// Everything that can fail short of a device loss (the three scratch
    /// surfaces, the blend graph and its mode, `Q'`) is made FIRST, while `T`
    /// is still open: on `None` from that phase `T` is untouched and the
    /// caller's fallback draws on it. After `T` is ended only object reads
    /// remain; if one fails the child's bracket is dropped (S is erased by f
    /// and nothing is added), which a live device does not produce.
    fn knockout_bracket(pdc: &ID2D1DeviceContext, child: &ID2D1BitmapRenderTarget,
                        b0: &ID2D1Bitmap, f: &ID2D1Bitmap) -> Option<ID2D1Bitmap> {
        let clear = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
        let black = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        let scratch = || -> Option<(ID2D1BitmapRenderTarget, ID2D1RenderTarget, ID2D1DeviceContext)> {
            let brt = unsafe { pdc.CreateCompatibleRenderTarget(None, None, None, Default::default()) }.ok()?;
            let rt: ID2D1RenderTarget = brt.cast().ok()?;
            let dc: ID2D1DeviceContext = rt.cast().ok()?;
            Some((brt, rt, dc))
        };
        let (ebrt, ert, edc) = scratch()?;
        let (qbrt, qrt, qdc) = scratch()?;
        let (rbrt, rrt, rdc) = scratch()?;
        let fx = unsafe { rdc.CreateEffect(&CLSID_D2D1Blend) }.ok()?;
        unsafe {
            fx.SetValue(D2D1_BLEND_PROP_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM,
                        &D2D1_BLEND_MODE_DIFFERENCE.0.to_le_bytes()).ok()?;
            // B0 erased by f.
            ert.BeginDraw();
            ert.SetTransform(&Matrix3x2::identity());
            ert.Clear(Some(&clear));
            edc.DrawImage(b0, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                          D2D1_COMPOSITE_MODE_SOURCE_OVER);
            edc.DrawImage(f, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                          D2D1_COMPOSITE_MODE_DESTINATION_OUT);
            ert.EndDraw(None, None).ok()?;
            let erased = ebrt.GetBitmap().ok()?;
            // Q' = erased over black-inside-B0: colour (1−f)·B0, alpha α_B0.
            qrt.BeginDraw();
            qrt.SetTransform(&Matrix3x2::identity());
            qrt.Clear(Some(&black));
            qdc.DrawImage(b0, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                          D2D1_COMPOSITE_MODE_DESTINATION_IN);
            qdc.DrawImage(&erased, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                          D2D1_COMPOSITE_MODE_SOURCE_OVER);
            qrt.EndDraw(None, None).ok()?;
            let q = qbrt.GetBitmap().ok()?;
            // T is ended only now.
            let _ = child.EndDraw(None, None);
            let t = child.GetBitmap().ok()?;
            rrt.BeginDraw();
            rrt.SetTransform(&Matrix3x2::identity());
            rrt.Clear(Some(&clear));
            // ⛔ INPUT 0 IS THE DESTINATION (T), INPUT 1 THE SOURCE (Q').
            fx.SetInput(0, &t, true);
            fx.SetInput(1, &q, true);
            let out = fx.GetOutput().ok()?;
            rdc.DrawImage(&out, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                          D2D1_COMPOSITE_MODE_SOURCE_OVER);
            rrt.EndDraw(None, None).ok()?;
            rbrt.GetBitmap().ok()
        }
    }

    /// `product(open group alphas) * paint_alpha`, clamped. This is the whole
    /// of group alpha and it is why no offscreen is needed.
    pub fn effective_alpha(&self, paint_alpha: f64) -> f64 {
        let p: f64 = self.group_alphas.iter().product::<f64>() * paint_alpha;
        p.clamp(0.0, 1.0)
    }

    fn solid(&self, c: Color, alpha: f64) -> Result<ID2D1SolidColorBrush> {
        Self::solid_on(&self.rt(), c, alpha)
    }

    /// `solid`, on a NAMED target — see `brush_on` for why that matters.
    fn solid_on(rt: &ID2D1RenderTarget, c: Color, alpha: f64) -> Result<ID2D1SolidColorBrush> {
        // to_rgba() is the canonical accessor -- Color is an enum over
        // Rgb/Hsb/Cmyk and canvas2d.rs goes through the same call, so both
        // backends see identical numbers rather than each converting.
        let (r, g, b, a) = c.to_rgba();
        let col = D2D1_COLOR_F {
            r: r as f32,
            g: g as f32,
            b: b as f32,
            // The contract's Color carries its own alpha; the effective paint
            // alpha MULTIPLIES it rather than replacing it.
            a: (a * alpha) as f32,
        };
        unsafe { rt.CreateSolidColorBrush(&col, None) }
    }

    /// GAMMA_2_2, NOT GAMMA_1_0 -- a divergence pin, not a default.
    ///
    /// CSS gradients interpolate in sRGB (gamma-encoded) space. D2D's
    /// `D2D1_GAMMA_1_0` interpolates LINEARLY, which is a different and visibly
    /// lighter midpoint on any two-stop gradient. Nothing in the corpus compares
    /// gradient pixels, so picking the wrong one would never go red.
    ///
    /// `past` says what is beyond the first stop and the last.
    fn stops_on(rt: &ID2D1RenderTarget, stops: &[crate::painter::ColorStop], alpha: f64, past: D2D1_EXTEND_MODE)
        -> Option<windows::Win32::Graphics::Direct2D::ID2D1GradientStopCollection>
    {
        let v: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|s| {
            let (r, g, b, a) = s.color.to_rgba();
            D2D1_GRADIENT_STOP {
                position: s.offset as f32,
                color: D2D1_COLOR_F { r: r as f32, g: g as f32, b: b as f32, a: (a * alpha) as f32 },
            }
        }).collect();
        unsafe { rt.CreateGradientStopCollection(&v, D2D1_GAMMA_2_2, past) }.ok()
    }

    fn brush(&self, b: &Brush, alpha: f64) -> Option<ID2D1Brush> {
        Self::brush_on(&self.rt(), b, alpha)
    }

    /// `brush`, on a NAMED target.
    ///
    /// ⛔ A D2D BRUSH BELONGS TO THE RENDER TARGET THAT CREATED IT. The
    /// per-primitive group-blend path draws onto a scratch surface, so its
    /// brushes must be created there -- a brush made on the parent and used on
    /// the scratch is a resource crossing a boundary it does not cross.
    fn brush_on(rt: &ID2D1RenderTarget, b: &Brush, alpha: f64) -> Option<ID2D1Brush> {
        Self::brush_past(rt, b, alpha, D2D1_EXTEND_MODE_CLAMP)
    }

    /// `brush_on`, with what a gradient has beyond its ends. One that goes on is
    /// drawn from its one length, which Direct2D repeats. It reads a gradient at a
    /// place for each pixel of its length on the surface, and at no more than about
    /// a thousand for the whole. So with stops said again the step between two
    /// lengths is smeared when a person zooms in (MEASURED 2026-12-21: beside the
    /// steps of five lengths of 1,000 pixels a colour was 92 of 255 out, and of 40
    /// lengths of 144 pixels 101; repeated by Direct2D, 1).
    fn brush_past(rt: &ID2D1RenderTarget, b: &Brush, alpha: f64, past: D2D1_EXTEND_MODE) -> Option<ID2D1Brush> {
        match b {
            Brush::Again(a) => Self::brush_past(rt, &a.one, alpha, if a.mirror { D2D1_EXTEND_MODE_MIRROR } else { D2D1_EXTEND_MODE_WRAP }),
            Brush::Solid(c) => Self::solid_on(rt, *c, alpha).ok().map(|s| s.into()),
            Brush::Linear(g) => {
                let sc = Self::stops_on(rt, &g.stops, alpha, past)?;
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: windows_numerics::Vector2 { X: g.x0 as f32, Y: g.y0 as f32 },
                    endPoint: windows_numerics::Vector2 { X: g.x1 as f32, Y: g.y1 as f32 },
                };
                unsafe { rt.CreateLinearGradientBrush(&props, None, &sc) }.ok().map(|b| b.into())
            }
            Brush::Radial(g) => {
                // D2D radial is ONE circle plus an origin offset; the contract
                // (like canvas createRadialGradient) is TWO circles. They
                // coincide only when the inner radius is 0. Refuse otherwise
                // rather than drawing a plausible-but-wrong gradient -- every
                // radial in the corpus has r0 = 0.
                if g.r0 != 0.0 {
                    return None;
                }
                let sc = Self::stops_on(rt, &g.stops, alpha, past)?;
                let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: windows_numerics::Vector2 { X: g.x1 as f32, Y: g.y1 as f32 },
                    gradientOriginOffset: windows_numerics::Vector2 {
                        X: (g.x0 - g.x1) as f32, Y: (g.y0 - g.y1) as f32,
                    },
                    radiusX: g.r1 as f32,
                    radiusY: g.r1 as f32,
                };
                unsafe { rt.CreateRadialGradientBrush(&props, None, &sc) }.ok().map(|b| b.into())
            }
        }
    }

    fn stroke_style(&self, s: &StrokeStyle, emit_width: f64) -> Option<ID2D1StrokeStyle> {
        Self::stroke_style_on(&self.rt(), s, emit_width)
    }

    /// `stroke_style`, on a NAMED target. A stroke style is a FACTORY resource
    /// and the scratch shares the parent's factory, so this is uniformity with
    /// `brush_on` rather than a correctness requirement — but a reader should
    /// not have to work out which of the two it is at every call site.
    fn stroke_style_on(rt: &ID2D1RenderTarget, s: &StrokeStyle, emit_width: f64) -> Option<ID2D1StrokeStyle> {
        let props = convert::stroke_properties(s, emit_width);
        let dashes = convert::dash_multiples(&s.dash, emit_width);
        let factory = unsafe { rt.GetFactory() }.ok()?;
        unsafe {
            factory
                .CreateStrokeStyle(&props, if dashes.is_empty() { None } else { Some(&dashes) })
                .ok()
        }
    }
}

/// The ONLY ellipse form built here, and the measurement behind that.
///
/// B1's matrix called full axis-aligned "100% of today's traffic" and partial
/// arcs "emitted by no production call site and covered by no golden". I checked
/// the 14 recorded scenes: 11 arcs, ALL full sweep, none rotated, none ccw.
/// B1 confirmed.
///
/// (My first probe said the opposite. The corpus emits 4 decimal places, so a
/// full sweep records as 6.2832 against 2 pi = 6.283185 -- a 1.5e-5 gap that a
/// 1e-6 tolerance calls "partial". Comparing anything to this corpus needs the
/// corpus's own precision, not f64's. That applies to the replay harness too.)
///
/// A partial or rotated arc returns None rather than drawing a full ellipse:
/// silently closing an arc is exactly the "looks almost right" failure.
fn full_ellipse(a: &EllipseArc) -> Option<D2D1_ELLIPSE> {
    const TAU: f64 = std::f64::consts::TAU;
    // Match the corpus's 4-decimal emission, not f64 precision.
    let full = (a.end - a.start).abs();
    if (full - TAU).abs() > 5e-5 || a.rotation != 0.0 {
        return None;
    }
    Some(D2D1_ELLIPSE {
        point: windows_numerics::Vector2 { X: a.cx as f32, Y: a.cy as f32 },
        radiusX: a.rx as f32,
        radiusY: a.ry as f32,
    })
}

fn d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x as f32, top: r.y as f32, right: (r.x + r.w) as f32, bottom: (r.y + r.h) as f32 }
}

impl<'a> Painter for Direct2DPainter<'a> {
    /// ⚖️ THE FLIP (council 08/29, row e closes with it). AMENDMENT A6 §6.2 —
    /// A RATIFIED BEHAVIOUR CHANGE, AND IT IS ANNOUNCED, NOT QUIET.
    ///
    /// This backend answered NO to everything because its A6 bodies were four
    /// `unimplemented!()`. They are implemented now (row e(a)), so the answer
    /// changes — **the ROUTER does not**. That was the whole point of putting
    /// the query at the trait: a backend gaining a capability edits one method.
    ///
    /// | capability | answer | why, in this backend's own terms |
    /// |---|---|---|
    /// | `IsolatedLayers` | **yes** | `push_isolated_layer` opens a real surface (a render-target swap, B1's finding: `D2D1_LAYER_PARAMETERS1` serves none of the three mask laws) and `pop_isolated_layer` composites it once at `(group product at the push site) × alpha` |
    /// | `MaskLayers` | **yes** | the mask bracket renders to its own surface and hands its law to the enclosing layer |
    /// | `NonNormalBlend` (the ISOLATED-LAYER bracket) | **yes, since 2026-09-01** | `pop_isolated_layer` snapshots the backdrop (`CopyFromRenderTarget`) and composites through a `CLSID_D2D1Blend` graph, ONCE, exactly as the contract says `alpha` and `blend` are consumed. See `composite_blended`. |
    /// | `NonNormalGroupBlend` (a NON-ISOLATED group) | **yes, since 2026-09-02** | `blended_primitive` draws each descendant onto a scratch and composites it through the same blend graph against the LIVE backdrop — per primitive, which is what non-isolated means. |
    ///
    /// ⭐ **EVERY ANSWER IS NOW YES, AND THE SPLIT THAT MADE THAT SAYABLE HAS
    /// SERVED ITS PURPOSE.** `NonNormalBlend` and `NonNormalGroupBlend` were one
    /// capability until 2026-09-01, split when building the layer half falsified
    /// the merge's stated premise ("one capability because it is one missing
    /// thing"). Both halves are built now, so the premise is true again in the
    /// other direction and the two could honestly be re-merged. **They are left
    /// split deliberately**: a backend that implements one and not the other is
    /// a state the fleet has now been in, and the vocabulary should be able to
    /// say so without a second discovery.
    ///
    /// ⛔ THE THIRD ROW IS NOT A LEFTOVER, IT IS THE CONDITION. The blend gap
    /// must not be folded into the mask/layer answer, and until 08/29 the
    /// vocabulary could not keep them apart: `a6_blend.json` puts a `multiply`
    /// on `push_isolated_layer`, so a single `IsolatedLayers → yes` would have
    /// carried a blend claim this backend cannot honour. `LayerTarget.blend` is
    /// stored and read by nothing — its own `#[allow(dead_code)]` says so.
    ///
    /// 📌 AND TWO INSTRUMENTS DISAGREED ABOUT WHETHER THAT MATTERED, WHICH IS
    /// THE PART WORTH KEEPING. The replay harness ALREADY refuses a blended
    /// layer with the blend reason — this backend's own author separated the two
    /// gaps there and wrote why ("it is a blend gap, not a layer gap, and
    /// collapsing the two would hide which is missing"). So the harness would
    /// have caught a folded answer. The ROUTER would NOT have: it had no blend
    /// clause, so a masked element carrying `multiply` would have been routed
    /// here, the layer would have opened, and the multiply would have gone to a
    /// field nothing reads — silently, in the path that SHIPS. One instrument
    /// saw it and one did not, and the blind one is the one in production.
    ///
    /// ⭐ AND THE THIRD ROW HAS NOW FLIPPED — 2026-09-01. The isolated-layer
    /// blend is built, so `NonNormalBlend` answers **yes** and the router will
    /// route a masked element carrying `multiply` here. `LayerTarget.blend` is
    /// no longer "stored and read by nothing": `pop_isolated_layer` reads it.
    ///
    /// ⛔ THE CAPABILITY HAD TO BE SPLIT FOR THAT ANSWER TO BE HONEST. It
    /// covered *"a blend other than Normal, WHEREVER IT RIDES"* — one name for
    /// `push_group`'s mode and `push_isolated_layer`'s — on the stated ground
    /// that it was *"one missing thing: the effect graph."* Building one half
    /// falsified that: a single answer would have to claim the group blend this
    /// backend still cannot do, or deny the layer blend it now does. The paragraph
    /// above is exactly why the second is not acceptable — a blend reaching a
    /// field nothing reads, silently, in the path that ships.
    ///
    /// ⇒ So `NonNormalGroupBlend` is denied here, the router keeps a
    /// non-Normal-mode GROUP on legacy for this backend, and the replay lane
    /// asserts that these answers and this backend's actual report agree op for
    /// op — which is the arm that caught the flip and forced the split.
    ///
    /// ⚠️ WHAT CHANGES ON SCREEN, said out loud: a masked element under an alpha
    /// ancestor now renders through the A6 bracket here. HEAD's legacy path gave
    /// `own²` with the ancestors DISCARDED; the bracket applies each factor
    /// ONCE. R4 otherwise converts only what preserves behaviour — §6.2 is the
    /// ratified exception.
    ///
    /// 📌 No claim is made or implied about any OTHER backend's output. The
    /// "pixel-equal to Canvas2D" acceptance was withdrawn on 08/29 as
    /// unexecutable, and nothing here rests on it.
    fn supports(&self, cap: crate::painter::capability::Capability) -> bool {
        use crate::painter::capability::Capability as C;
        // Exhaustive on purpose: a new capability must be ANSWERED here, not
        // inherit a default. That is the same reason the trait method has no
        // default body.
        match cap {
            // ⭐ ROW CM's LAST GOLDEN, 2026-09-02: every capability is YES.
            // `NonNormalGroupBlend` was the last NO, and `blended_primitive`
            // answers it — per-primitive compositing against the live backdrop.
            C::IsolatedLayers | C::MaskLayers | C::NonNormalBlend | C::NonNormalGroupBlend => true,
            // A7 (2026-11-21): the knockout bracket, synthesised from a
            // `CopyFromRenderTarget` backdrop, `DESTINATION_IN`,
            // `DESTINATION_OUT` and `D2D1_COMPOSITE_MODE_PLUS` (the additive
            // composite, measured exact by `a7_the_additive_composite_is_s_plus_t`).
            C::KnockoutLayers => true,
        }
    }

    fn fill_rect(&mut self, rect: Rect, brush: &Brush, paint_alpha: f64) {
        let a = self.effective_alpha(paint_alpha);
        let br = brush.clone();
        self.blended_primitive(move |rt| {
            if let Some(b) = Self::brush_on(rt, &br, a) {
                unsafe { rt.FillRectangle(&d2d_rect(rect), &b) };
            }
        });
    }

    fn stroke_rect(&mut self, rect: Rect, brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        let a = self.effective_alpha(paint_alpha);
        let (br, st) = (brush.clone(), stroke.clone());
        self.blended_primitive(move |rt| {
            if let Some(b) = Self::brush_on(rt, &br, a) {
                let ss = Self::stroke_style_on(rt, &st, st.width);
                unsafe {
                    rt.DrawRectangle(&d2d_rect(rect), &b, st.width as f32, ss.as_ref())
                };
            }
        });
    }

    fn push_state(&mut self, transform: Transform) {
        let cur = Matrix3x2 {
            M11: transform.a as f32, M12: transform.b as f32,
            M21: transform.c as f32, M22: transform.d as f32,
            M31: transform.e as f32, M32: transform.f as f32,
        };
        let mut prev = Matrix3x2::identity();
        unsafe { self.rt().GetTransform(&mut prev) };
        self.frames.push(Frame { transform: prev, opened: Vec::new() });
        unsafe { self.rt().SetTransform(&(cur * prev)) };
    }

    fn pop_state(&mut self) {
        if let Some(f) = self.frames.pop() {
            // STRICT LIFO. See the Pop note: a mismatch here surfaces as a
            // failed EndDraw far from its cause.
            for p in f.opened.iter().rev() {
                unsafe {
                    match p {
                        Pop::Layer => self.rt().PopLayer(),
                        Pop::AxisAlignedClip => self.rt().PopAxisAlignedClip(),
                    }
                }
            }
            unsafe { self.rt().SetTransform(&f.transform) };
        }
    }

    /// ⭐ ROW CM's LAST GOLDEN. The `debug_assert!` that stood here — *"non-Normal
    /// blend needs a backdrop snapshot + CLSID_D2D1Blend graph (B1); not built"*
    /// — is gone because it is built: `blended_primitive` composites each
    /// descendant primitive against the live backdrop through that graph.
    ///
    /// ⛔ THE BLEND IS PUSHED, NOT VALIDATED. Refusing here was right while
    /// nothing could honour it; keeping the refusal after building the thing it
    /// refused would be a guard nothing drives.
    fn push_group(&mut self, alpha: f64, blend: BlendMode) {
        self.group_alphas.push(alpha);
        self.group_blends.push(blend);
    }

    fn pop_group(&mut self) {
        self.group_alphas.pop();
        self.group_blends.pop();
    }

    fn fill_path(&mut self, path: &[PathCommand], winding: FillRule, brush: &Brush, paint_alpha: f64) {
        let a = self.effective_alpha(paint_alpha);
        let (br, pth) = (brush.clone(), path.to_vec());
        self.blended_primitive(move |rt| {
            let Some(b) = Self::brush_on(rt, &br, a) else { return };
            let Ok(f) = (unsafe { rt.GetFactory() }) else { return };
            if let Ok(Some(g)) = geometry::build(&f, &pth, winding) {
                unsafe { rt.FillGeometry(&g, &b, None) };
            }
        });
    }

    fn stroke_path(&mut self, path: &[PathCommand], brush: &Brush, stroke: &StrokeStyle, paint_alpha: f64) {
        let a = self.effective_alpha(paint_alpha);
        let pth = crate::painter::open_zero_length_subpaths(path, stroke.cap, stroke.width).into_owned();
        let (br, st) = (brush.clone(), stroke.clone());
        self.blended_primitive(move |rt| {
            let Some(b) = Self::brush_on(rt, &br, a) else { return };
            let Ok(f) = (unsafe { rt.GetFactory() }) else { return };
            // A stroked path carries no fill rule; NonZero is the contract
            // default and the rule is irrelevant to stroking.
            if let Ok(Some(g)) = geometry::build(&f, &pth, FillRule::NonZero) {
                let ss = Self::stroke_style_on(rt, &st, st.width);
                unsafe { rt.DrawGeometry(&g, &b, st.width as f32, ss.as_ref()) };
            }
        });
    }

    /// ⭐ ROW EG(1): A PARTIAL ARC IS DRAWN AS THE ARC. This used to `return`
    /// on `full_ellipse`'s `None` — a deliberate refusal at the time, because
    /// silently closing an arc into a disc is the "looks almost right" failure
    /// and no golden compares pixels to catch it. The 2026-09-02 ruling settles
    /// it the other way on every port: draw the arc.
    ///
    /// A FILL closes the arc with a straight line back to its start — a CHORD,
    /// which is what canvas's `ellipse(); fill()` produces. `geometry::arc`
    /// carries that as its `close` flag.
    fn fill_ellipse_arc(&mut self, arc: &EllipseArc, _winding: FillRule, brush: &Brush, paint_alpha: f64) {
        let a = self.effective_alpha(paint_alpha);
        let (br, ar) = (brush.clone(), arc.clone());
        self.blended_primitive(move |rt| {
            let Some(b) = Self::brush_on(rt, &br, a) else { return };
            if let Some(e) = full_ellipse(&ar) {
                unsafe { rt.FillEllipse(&e, &b) };
                return;
            }
            let Ok(f) = (unsafe { rt.GetFactory() }) else { return };
            // ⚠️ `true` HERE IS INTENT, NOT A SWITCH: `FillGeometry` closes an
            // open figure implicitly, so flipping this flag changes no pixel and
            // a mutant that flips it survives. It is passed truthfully anyway —
            // the geometry a fill wants IS the closed one, and a reader should
            // not have to know D2D's implicit-close rule to see that.
            let Ok(Some(g)) = geometry::arc(&f, &ar, true) else { return };
            unsafe { rt.FillGeometry(&g, &b, None) };
        });
    }

    /// ⭐ THE ALIGNMENT IS DONE HERE, ON THE TRUE CONIC (council 2026-09-02,
    /// EXACT ELLIPSE EVERYWHERE). It used to be lowered by the caller into a
    /// four-cubic bézier ring — contract R4's one named exception, RP3 — because
    /// `Painter::clip` is path-only (amendment A5) and an `EllipseArc` is not a
    /// path. D2D has `CreateEllipseGeometry`, which IS the conic, so the
    /// exception retires rather than being re-bounded.
    ///
    /// The clip and the 2× width are this backend's half of the lowering, done
    /// inside ONE `blended_primitive` closure so the blend machinery sees a
    /// single primitive rather than a half-open layer.
    fn stroke_ellipse_arc(&mut self, arc: &EllipseArc, brush: &Brush, stroke: &StrokeStyle, align: StrokeAlign, paint_alpha: f64) {
        let a = self.effective_alpha(paint_alpha);
        let (br, ar, st) = (brush.clone(), arc.clone(), stroke.clone());
        self.blended_primitive(move |rt| {
            let Some(b) = Self::brush_on(rt, &br, a) else { return };
            let Some(e) = full_ellipse(&ar) else {
                // ⭐ ROW EG(1): a PARTIAL arc strokes as the arc. `close: false`
                // -- stroking must not draw the chord a fill closes with, or
                // every partial arc grows a bar across its mouth.
                //
                // ⚠️ ALIGNMENT IS NOT HONOURED ON A PARTIAL ARC AND THAT IS
                // STATED, NOT HIDDEN: inside/outside is clip-then-stroke-at-2×,
                // and an OPEN figure has no inside to clip to. No corpus scene
                // strokes a partial arc off-centre today; when one does, this is
                // the line that has to answer for it. Centre is drawn exactly.
                let Ok(f) = (unsafe { rt.GetFactory() }) else { return };
                let Ok(Some(g)) = geometry::arc(&f, &ar, false) else { return };
                let ss = Self::stroke_style_on(rt, &st, st.width);
                unsafe { rt.DrawGeometry(&g, &b, st.width as f32, ss.as_ref()) };
                return;
            };
            if align == StrokeAlign::Center {
                let ss = Self::stroke_style_on(rt, &st, st.width);
                unsafe { rt.DrawEllipse(&e, &b, st.width as f32, ss.as_ref()) };
                return;
            }
            // ⛔ A FAILED CLIP MUST NOT FALL THROUGH TO AN UNCLIPPED STROKE.
            // Drawing the full-width ring where an inside stroke was asked for
            // is a picture that looks almost right, which is the failure this
            // backend refuses everywhere else. Nothing drawn is the honest
            // outcome, and it matches `full_ellipse`'s own None above.
            let Ok(f) = (unsafe { rt.GetFactory() }) else { return };
            let Ok(el) = (unsafe { f.CreateEllipseGeometry(&e) }) else { return };
            let mask: ID2D1Geometry = if align == StrokeAlign::Outside {
                // The outside region is the even-odd complement: a huge rect
                // GROUPED with the ellipse under ALTERNATE fill. Amendment A5's
                // own note describes this compound for the path case; here the
                // ellipse half of it stays an exact conic.
                let big = D2D_RECT_F {
                    left: -1.0e7, top: -1.0e7, right: 1.0e7, bottom: 1.0e7,
                };
                let Ok(rect) = (unsafe { f.CreateRectangleGeometry(&big) }) else { return };
                let parts: [Option<ID2D1Geometry>; 2] =
                    [Some(rect.into()), Some(el.into())];
                let Ok(g) = (unsafe {
                    // The seam already owns the winding->D2D mapping; reuse it rather
                    // than naming a raw constant a second time.
                    f.CreateGeometryGroup(convert::fill_mode(FillRule::EvenOdd), &parts)
                }) else { return };
                g.into()
            } else {
                el.into()
            };
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F {
                    left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX,
                },
                geometricMask: unsafe { std::mem::transmute_copy(&mask) },
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            let w2 = st.width * 2.0;
            let ss = Self::stroke_style_on(rt, &st, w2);
            unsafe {
                rt.PushLayer(&params, None);
                rt.DrawEllipse(&e, &b, w2 as f32, ss.as_ref());
                rt.PopLayer();
            }
        });
    }

    /// NESTED, ARBITRARY-PATH CLIP. D2D has no cheap form: `PushAxisAlignedClip`
    /// takes rects only, so an arbitrary path needs a LAYER -- one offscreen
    /// clear, render and blend-back per call. B1 priced it and today's traffic
    /// is four call sites, all stroke-alignment, nesting depth 1.
    ///
    /// The contract has no `unclip`: a clip is undone by the enclosing
    /// `pop_state`, which is why the pop is recorded on the current frame.
    fn clip(&mut self, path: &[PathCommand], winding: FillRule) {
        let Ok(f) = (unsafe { self.rt().GetFactory() }) else { return };
        let Ok(Some(g)) = geometry::build(&f, path, winding) else { return };
        // D2D1_LAYER_PARAMETERS, not ...1: the v1 struct is what
        // ID2D1RenderTarget::PushLayer takes. The `1` variant belongs to
        // ID2D1DeviceContext, which the WIC target can be QueryInterface'd to
        // (B1 route (a)) -- needed for masks later, not for a geometric clip.
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F { left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX },
            geometricMask: unsafe { std::mem::transmute_copy(&g) },
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe { self.rt().PushLayer(&params, None) };
        // If no frame is open the clip lasts to EndDraw, which is the contract's
        // own shape -- record it only when there is a frame to unwind it.
        if let Some(fr) = self.frames.last_mut() {
            fr.opened.push(Pop::Layer);
        }
    }
    /// FastRun only. `PlacedGlyphs` is 2b's shape and no recorded scene uses
    /// it; refusing is honest rather than guessing an absolute-position mapping
    /// that nothing exercises.
    fn draw_text_run(&mut self, run: &TextRun, brush: &Brush, paint_alpha: f64) {
        let a = self.effective_alpha(paint_alpha);
        let Some(b) = self.brush(brush, a) else { return };
        match run {
            TextRun::FastRun { font, size, text: t, letter_spacing, x, y } => {
                // ⛔ THE RETURN VALUE IS NO LONGER DISCARDED. `draw_fast_run`
                // has always answered `bool`; dropping it made an unresolvable
                // family draw nothing and say nothing — the silent-drop class,
                // in the one op nobody had driven end to end.
                if !text::draw_fast_run(&self.rt(), &b, font, *size, t, *letter_spacing, *x, *y) {
                    self.text_refusal =
                        Some("text run not drawn: the font could not be resolved");
                }
            }
            // Letters are stroked by their outlines here, so an edge comes only when
            // there were none to be had.
            TextRun::Edge { .. } => {
                self.text_refusal = Some("text run not drawn: the font could not be resolved");
            }
            // PlacedGlyphs is PH3 shaping and unbuilt. It is recorded as a
            // refusal for the same reason: a mode that draws nothing must not
            // be counted as a frame that drew.
            TextRun::PlacedGlyphs { .. } => {
                self.text_refusal = Some("text run not drawn: PlacedGlyphs mode not built");
            }
        }
    }

    /// A6: open the MASK bracket. Everything drawn until the matching pop is
    /// mask content and lands on its own surface, never on the body.
    ///
    /// ⛔ THE LEDGER LINE THAT USED TO LIVE HERE IS KEPT, because a trail that
    /// goes cold costs more than a comment: this site once cited "option C,
    /// 2026-07-30" while the summons cited "option (a)". ONE OBJECT, TWO LABELS
    /// -- both pre-ratification working names for the element-bracket ruling,
    /// never in disagreement. The ledger carries ONE name now: AMENDMENT A6,
    /// ratified 2026-08-27. Neither prior label is used again.
    fn push_mask_layer(&mut self, mask: Mask) {
        match self.open_surface() {
            Some((brt, rt)) => self.masks.push(MaskTarget { brt, rt, law: mask }),
            // Same law as a failed layer open: a mask surface that could not be
            // made must NOT leave its content drawing onto the body, where it
            // would render as an extra shape rather than as a mask.
            None => self.failed_layers += 1,
        }
    }

    /// Close the mask bracket and HAND THE LAW TO THE ENCLOSING LAYER, which
    /// applies it when it composites.
    ///
    /// ⚠️ IF NO LAYER IS OPEN THE MASK IS DROPPED, and that is A6's own shape
    /// rather than a shortcut: the law is defined as eating into an isolated
    /// body buffer, so a mask with no layer around it has nothing to eat. The
    /// corpus never does this; `a_mask_outside_a_layer_is_not_silently_applied`
    /// is what keeps that true.
    fn pop_mask_layer(&mut self) {
        let Some(m) = self.masks.pop() else {
            if self.failed_layers > 0 { self.failed_layers -= 1; }
            return;
        };
        unsafe { let _ = m.rt.EndDraw(None, None); }
        let Ok(bmp) = (unsafe { m.brt.GetBitmap() }) else { return };
        if let Some(layer) = self.layers.last_mut() {
            layer.mask = Some((bmp, m.law));
        }
    }

    /// A6: open a fresh transparent surface in the parent's coordinate frame.
    ///
    /// A RENDER-TARGET SWAP, NOT A `PushLayer`, and that is B1's finding kept
    /// rather than revisited: `D2D1_LAYER_PARAMETERS1` serves none of the three
    /// mask laws, so the layer had to be a real surface anyway. The device
    /// context makes it -- the QI that this rests on is driven by
    /// `the_wic_target_upgrades_to_a_device_context_...`, which runs first for
    /// exactly that reason.
    fn push_isolated_layer(&mut self, alpha: f64, blend: BlendMode) {
        match self.open_surface() {
            Some((brt, rt)) => {
                let saved = std::mem::take(&mut self.group_alphas);
                self.layers.push(LayerTarget {
                    brt, rt, alpha, blend,
                    saved_group_alphas: saved,
                    mask: None,
                    kind: LayerKind::Isolated,
                });
            }
            None => self.failed_layers += 1,
        }
    }

    /// A6 §3.3: flatten the layer and composite it as ONE primitive at
    /// effective alpha = (open-group product AT THE PUSH SITE) x the layer's own
    /// alpha -- applied ONCE. That is defect D-alpha's repair: the alpha must
    /// multiply into the inherited product, never replace it and never apply
    /// twice.
    fn pop_isolated_layer(&mut self) {
        if self.failed_layers > 0 {
            self.failed_layers -= 1;
            return;
        }
        let Some(layer) = self.layers.pop() else { return };
        // Restore the parent's product BEFORE computing the composite alpha --
        // the product that counts is the one at the push site.
        self.group_alphas = layer.saved_group_alphas;
        unsafe { let _ = layer.rt.EndDraw(None, None); }
        let Ok(body) = (unsafe { layer.brt.GetBitmap() }) else { return };
        // The frame the layer was pushed in, which is where a mask's box is.
        let mut frame = Matrix3x2::identity();
        unsafe { self.rt().GetTransform(&mut frame) };

        // THE LAW EATS INTO THE FINISHED BODY HERE. If the layer carried a mask
        // bracket, the body is re-composited through it onto a scratch surface
        // first; the blit below then treats the result as any other layer.
        let bmp = match &layer.mask {
            None => body,
            Some((mask, law)) => match self.apply_mask(&body, mask, *law, &frame) {
                Some(masked) => masked,
                // ⛔ A MASK THAT CANNOT BE APPLIED MUST NOT COMPOSITE THE
                // UNMASKED BODY. That would draw the element at full extent --
                // exactly what the mask existed to prevent, and it would look
                // like a correct render of a different document.
                None => return,
            },
        };

        let parent = self.rt();
        let eff = self.effective_alpha(layer.alpha) as f32;
        // ⛔ THE BLIT RUNS AT IDENTITY. The layer's contents were already drawn
        // under the parent's transform, so compositing under it again would
        // apply the transform twice -- the same double-apply shape as D-alpha,
        // in geometry instead of opacity.
        let mut saved = Matrix3x2::identity();
        unsafe { parent.GetTransform(&mut saved) };
        unsafe { parent.SetTransform(&Matrix3x2::identity()) };
        // ⭐ A NON-NORMAL BLEND TAKES THE EFFECT GRAPH; Normal keeps the plain
        // blit it has always had.
        //
        // ⚠️ THE FALLBACK IS DELIBERATE AND IT IS NOT SILENT-BY-ACCIDENT. If the
        // graph cannot be built the layer still composites source-over, which is
        // the WRONG picture — but the alternative is an element that VANISHES,
        // and a missing element is the worse of the two failures here (it is the
        // one that reads as "the document is fine and empty"). Reaching this at
        // all means a device fault, not a routing decision: `replay`'s
        // declared-gap report is what tells a caller which modes are supported,
        // and it answers before a frame is ever drawn.
        let blended = layer.blend != BlendMode::Normal
            && self.composite_blended(&parent, &bmp, eff, layer.blend);
        if !blended {
            unsafe {
                parent.DrawBitmap(
                    &bmp,
                    None,
                    eff,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
        unsafe { parent.SetTransform(&saved) };
    }

    /// A7: fix `B0` — a `CopyFromRenderTarget` snapshot of the current target
    /// (device pixels, as the blend's backdrop is). `S` is the target itself,
    /// updated in place per child.
    fn push_knockout_layer(&mut self) {
        let parent = self.rt();
        let group = self.snapshot(&parent)
            .map(|b0| KnockoutGroup { b0, shape: None, depth: self.layers.len() });
        #[cfg(debug_assertions)]
        if let (Some(g), Ok(dc)) = (&group, parent.cast::<ID2D1DeviceContext>()) {
            refuse_partial_backdrop(&dc, &g.b0);
        }
        self.knockouts.push(group);
    }

    /// A7: close the open child (if any), then open the shape surface: fresh,
    /// transparent, in the parent's frame, alpha context 1.0 and no inherited
    /// group blend (A6's mask-bracket isolation).
    fn push_knockout_shape(&mut self) {
        self.close_knockout_child();
        let opened = if matches!(self.knockouts.last(), Some(Some(_))) { self.open_surface() } else { None };
        match opened {
            Some((brt, rt)) => {
                let saved = std::mem::take(&mut self.group_alphas);
                let saved_group_blends = std::mem::take(&mut self.group_blends);
                self.layers.push(LayerTarget {
                    brt, rt, alpha: 1.0, blend: BlendMode::Normal,
                    saved_group_alphas: saved, mask: None,
                    kind: LayerKind::KnockoutShape { saved_group_blends },
                });
                self.muted_shapes.push(false);
            }
            None => {
                // Muted: an empty clip, so the shape artwork paints nothing.
                let empty = D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                unsafe { self.rt().PushAxisAlignedClip(&empty, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
                self.muted_shapes.push(true);
            }
        }
    }

    /// A7: `f` = the shape artwork's raw alpha; open the child surface
    /// `T ← B0`. The body draws on `T` NON-isolated: the open-group product is
    /// the one at the bracket, unchanged.
    fn pop_knockout_shape(&mut self) {
        if self.muted_shapes.pop().unwrap_or(true) {
            unsafe { self.rt().PopAxisAlignedClip() };
            return;
        }
        let Some(shape) = self.layers.pop() else { return };
        let LayerKind::KnockoutShape { saved_group_blends } = shape.kind else {
            panic!("pop_knockout_shape with another bracket open -- brackets must nest (A7)");
        };
        self.group_alphas = shape.saved_group_alphas;
        self.group_blends = saved_group_blends;
        unsafe { let _ = shape.rt.EndDraw(None, None); }
        let Ok(f) = (unsafe { shape.brt.GetBitmap() }) else { return };
        let Some(Some(g)) = self.knockouts.last() else { return };
        let b0 = g.b0.clone();
        // No child surface: the body draws on the parent (ordinary
        // compositing) and the shape is dropped with it.
        let Some((brt, rt)) = self.open_surface() else { return };
        let Ok(dc) = rt.cast::<ID2D1DeviceContext>() else { return };
        let mut frame = Matrix3x2::identity();
        unsafe {
            rt.GetTransform(&mut frame);
            rt.SetTransform(&Matrix3x2::identity());
            // T ← B0: onto a cleared surface, source-over IS a copy.
            dc.DrawImage(&b0, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                         D2D1_COMPOSITE_MODE_SOURCE_OVER);
            rt.SetTransform(&frame);
        }
        self.layers.push(LayerTarget {
            brt, rt, alpha: 1.0, blend: BlendMode::Normal,
            // NON-isolated: the body keeps the open-group product.
            saved_group_alphas: self.group_alphas.clone(), mask: None,
            kind: LayerKind::KnockoutChild,
        });
        if let Some(Some(g)) = self.knockouts.last_mut() {
            g.shape = Some(f);
        }
    }

    /// A7: close the last child and the group.
    fn pop_knockout_layer(&mut self) {
        self.close_knockout_child();
        self.knockouts.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::painter::direct2d::device::HeadlessTarget;
    use crate::geometry::element::{LineCap, LineJoin};

    /// ⭐ THE PRECONDITION FOR A6 IN THIS BACKEND, DRIVEN BEFORE ANYTHING IS
    /// BUILT ON IT.
    ///
    /// `clip()`'s own comment says the `D2D1_LAYER_PARAMETERS1` variant "belongs
    /// to ID2D1DeviceContext, which the WIC target can be QueryInterface'd to
    /// (B1 route (a)) -- needed for masks later". **Later is now**, and the whole
    /// A6 design for this backend rests on that QI succeeding: the device context
    /// is what supplies `PushLayer` with an `opacityBrush`, `DrawImage`, and the
    /// effect graph (luminance-to-alpha, invert, blend) that the three mask laws
    /// and the `multiply` composite need.
    ///
    /// ⛔ IT IS A COMMENT, NOT A MEASUREMENT, UNTIL IT IS RUN. If this QI fails
    /// on the headless WIC target then the routed acceptance is unreachable by
    /// this route and that is a finding for the council, not something to
    /// discover halfway through an implementation. So it is a test, and it runs
    /// first.
    ///
    /// The second assertion is the one that matters for the mask work:
    /// `CreateCompatibleRenderTarget` is how an isolated layer gets its own
    /// surface in the parent's frame, and a device context that cannot make one
    /// would push the layer design back to a full second WIC target.
    #[test]
    fn the_wic_target_upgrades_to_a_device_context_and_can_make_a_compatible_target() {
        use windows::core::Interface;
        use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;

        let t = HeadlessTarget::new(64, 64).expect("target");

        let dc: ID2D1DeviceContext = t
            .target()
            .cast()
            .expect("B1 route (a): the WIC render target must QI to ID2D1DeviceContext --                      the A6 mask laws and the multiply composite have no other route here");

        // The isolated-layer surface. Same size and DPI as the parent by
        // default, which is exactly A6's "parent's coordinate frame and
        // rasterization scale".
        let compat = unsafe { dc.CreateCompatibleRenderTarget(None, None, None, Default::default()) }
            .expect("an isolated layer needs its own surface in the parent's frame");

        // A compatible target is only useful if its bitmap can be read back out
        // to composite. Assert the accessor, not merely the creation.
        let _bmp = unsafe { compat.GetBitmap() }
            .expect("the layer's bitmap is what pop_isolated_layer composites");
    }

    /// ⭐ THE SECOND PRECONDITION — CAN THIS TARGET RUN AN EFFECT GRAPH AT ALL?
    ///
    /// The three A6 mask laws lower onto effects: luminance_clip_in needs
    /// `CLSID_D2D1ColorMatrix` (`CLSID_D2D1LuminanceToAlpha` until row 620)
    /// then a SOURCE_IN composite; alpha_clip_out
    /// needs DESTINATION_OUT; alpha_reveal_outside_bbox needs an invert or its
    /// equivalent. All three constants exist in windows-rs -- I checked -- and
    /// **that is not the same as them working HERE.**
    ///
    /// ⛔ D2D EFFECTS NORMALLY WANT A D3D-BACKED DEVICE. This backend's target is
    /// a SOFTWARE WIC bitmap: it QIs to `ID2D1DeviceContext` (proven by the
    /// sibling test) but a QI is not a capability. If `CreateEffect` refuses on a
    /// WIC-backed context, the luminance law has no effect route here and the
    /// mask work needs a different pipeline -- which is a finding for the
    /// council, and one worth having BEFORE the pipeline is written, not after.
    ///
    /// Same reasoning as the device-context probe: a constant that exists is a
    /// lookup that succeeded, and a lookup that succeeds is not the thing found.
    #[test]
    fn the_wic_device_context_can_build_the_mask_effect_graph() {
        use windows::core::Interface;
        use windows::Win32::Graphics::Direct2D::{
            ID2D1DeviceContext, CLSID_D2D1ColorMatrix,
        };

        let t = HeadlessTarget::new(32, 32).expect("target");
        let dc: ID2D1DeviceContext = t.target().cast().expect("device context");

        let effect = unsafe { dc.CreateEffect(&CLSID_D2D1ColorMatrix) };
        match effect {
            Ok(_) => { /* the luminance law has its route */ }
            Err(e) => panic!(
                "CreateEffect(ColorMatrix) refused on the WIC-backed device                  context: {e:?}. The luminance mask law has no effect route on                  this target -- report it, do not work around it silently."
            ),
        }
    }

    fn red() -> Brush {
        Brush::Solid(Color::new(1.0, 0.0, 0.0, 1.0))
    }

    /// ⭐ A7 (f), THIS BACKEND: the ADDITIVE composite the knockout bracket
    /// needs (A7's first law, S ← (1−f)·S + f·T, was an erase, a keep and
    /// S + T; A7.1 keeps the erase and the S + T and replaces the keep, see
    /// `a71_plus_saturates_alpha_at_one_with_the_colour_sum_intact`), measured
    /// BEFORE anything is built on it (his 11-21 condition; design block §6: a
    /// platform's additive composite may clamp or un-premultiply differently
    /// from S + T). One premultiplied pixel `s` is put in place by `Clear`, a
    /// second surface holding `t` is drawn over it with `DrawImage(...,
    /// D2D1_COMPOSITE_MODE_PLUS)`, exactly as `apply_mask` draws its bitmaps,
    /// and the premultiplied bytes are read back. The expectation is the law's
    /// S + T computed from the same inputs, never typed. The CONTROL draws the
    /// same pair SOURCE_OVER and must MISS the law, so a pass cannot be an
    /// instrument that reads the same bytes whatever the mode. The Mac
    /// (`.plusLighter`) and Canvas2D (`lighter`) halves measured within 1.
    #[test]
    fn a7_the_additive_composite_is_s_plus_t() {
        use windows::core::Interface;
        use windows::Win32::Graphics::Direct2D::Common::{
            D2D1_COMPOSITE_MODE, D2D1_COMPOSITE_MODE_PLUS,
        };
        // (name, S, T), premultiplied RGBA: the block's §5 edge pixel at f = 0.5
        // (S = the red overlap erased to (1−f)·S, T = (0.4, 0.6, 0.2) kept to
        // f·T), a pair whose sum has alpha < 1, and f = 0.25.
        let cases: [(&str, [f32; 4], [f32; 4]); 3] = [
            ("edge f=0.5", [0.5, 0.0, 0.0, 0.5], [0.2, 0.3, 0.1, 0.5]),
            ("partial alpha", [0.5, 0.0, 0.0, 0.5], [0.1, 0.15, 0.05, 0.25]),
            ("f=0.25", [0.75, 0.0, 0.0, 0.75], [0.1, 0.15, 0.05, 0.25]),
        ];
        // D2D1_COLOR_F is straight; the PBGRA target stores premultiplied.
        let straight = |p: [f32; 4]| if p[3] == 0.0 {
            D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
        } else {
            D2D1_COLOR_F { r: p[0] / p[3], g: p[1] / p[3], b: p[2] / p[3], a: p[3] }
        };
        let composite = |s: [f32; 4], t: [f32; 4], mode: D2D1_COMPOSITE_MODE| -> [i32; 4] {
            let target = HeadlessTarget::new(1, 1).expect("target");
            let dc: ID2D1DeviceContext = target.target().cast().expect("device context");
            unsafe {
                target.target().BeginDraw();
                target.target().Clear(Some(&straight(s)));
                let brt = dc.CreateCompatibleRenderTarget(None, None, None, Default::default())
                    .expect("the source surface");
                let rt: ID2D1RenderTarget = brt.cast().expect("its render target");
                rt.BeginDraw();
                rt.Clear(Some(&straight(t)));
                rt.EndDraw(None, None).expect("source EndDraw");
                let bmp = brt.GetBitmap().expect("the source bitmap");
                dc.DrawImage(&bmp, None, None, D2D1_INTERPOLATION_MODE_LINEAR, mode);
                target.target().EndDraw(None, None).expect("EndDraw");
            }
            let buf = target.read_bgra().expect("readback");
            [buf[2] as i32, buf[1] as i32, buf[0] as i32, buf[3] as i32]
        };
        let mut report = Vec::new();
        let mut worst_plus = 0;
        let mut best_control = i32::MAX;
        for (name, s, t) in cases {
            let want: Vec<i32> = (0..4)
                .map(|i| ((s[i] + t[i]).min(1.0) * 255.0).round() as i32)
                .collect();
            let off = |got: [i32; 4]| (0..4).map(|i| (got[i] - want[i]).abs()).max().unwrap();
            let plus = composite(s, t, D2D1_COMPOSITE_MODE_PLUS);
            let over = composite(s, t, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            worst_plus = worst_plus.max(off(plus));
            best_control = best_control.min(off(over));
            report.push(format!("{name}: PLUS {plus:?} SOURCE_OVER {over:?} law {want:?}"));
        }
        let report = report.join("; ");
        assert!(best_control > 3,
            "CONTROL: SOURCE_OVER met the law, so this instrument cannot tell the modes apart: {report}");
        assert!(worst_plus <= 3,
            "A7 (f) NOT EXACT on Direct2D (worst {worst_plus} > 3): STOP, bring this to him: {report}");
    }

    /// One opaque-or-partial premultiplied pixel as a device-space bitmap.
    fn a71_bitmap(dc: &ID2D1DeviceContext, p: [f32; 4]) -> ID2D1Bitmap {
        use windows::core::Interface;
        let straight = if p[3] == 0.0 {
            D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
        } else {
            D2D1_COLOR_F { r: p[0] / p[3], g: p[1] / p[3], b: p[2] / p[3], a: p[3] }
        };
        unsafe {
            let brt = dc.CreateCompatibleRenderTarget(None, None, None, Default::default())
                .expect("a pixel surface");
            let rt: ID2D1RenderTarget = brt.cast().expect("its render target");
            rt.BeginDraw();
            rt.Clear(Some(&straight));
            rt.EndDraw(None, None).expect("pixel EndDraw");
            brt.GetBitmap().expect("the pixel bitmap")
        }
    }

    /// ⭐ A7.1, MEASURE-FIRST (council 11-22), THIS BACKEND, behaviour (1):
    /// Route D's subtraction is `D2D1_BLEND_MODE_DIFFERENCE` of two OPAQUE
    /// pixels, so it must read |T − Q| with alpha 1. Measured the way
    /// `composite_blended` draws a blend: a `CLSID_D2D1Blend` graph with INPUT 0
    /// the destination `T` and INPUT 1 the source `Q'`, its output drawn
    /// SOURCE_OVER onto a cleared surface, premultiplied bytes read back. The
    /// pairs: E1 and E2 are the fixture's edge pixel (`a7_fixture`: B0 =
    /// (0.8, 0.8, 0.2), f = 0.5, so Q' = (0.4, 0.4, 0.1)), a generic pair, and
    /// Q > T on two channels. The CONTROL
    /// draws Q' SOURCE_OVER T (it reads Q') and must MISS the law.
    #[test]
    fn a71_difference_of_two_opaque_pixels_is_the_absolute_difference() {
        use windows::core::Interface;
        let cases: [(&str, [f32; 4], [f32; 4]); 4] = [
            ("E1 bracket", [0.4, 0.4, 0.6, 1.0], [0.4, 0.4, 0.1, 1.0]),
            ("E2 bracket", [0.6, 0.6, 0.4, 1.0], [0.4, 0.4, 0.1, 1.0]),
            ("generic", [0.8, 0.6, 0.2, 1.0], [0.3, 0.1, 0.2, 1.0]),
            ("Q > T", [0.2, 0.6, 0.1, 1.0], [0.5, 0.1, 0.3, 1.0]),
        ];
        let run = |t: [f32; 4], q: [f32; 4], blend: bool| -> [i32; 4] {
            let target = HeadlessTarget::new(1, 1).expect("target");
            let dc: ID2D1DeviceContext = target.target().cast().expect("device context");
            let tb = a71_bitmap(&dc, t);
            let qb = a71_bitmap(&dc, q);
            unsafe {
                target.target().BeginDraw();
                target.target().Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                if blend {
                    let fx = dc.CreateEffect(&CLSID_D2D1Blend).expect("the blend effect");
                    fx.SetInput(0, &tb, true);
                    fx.SetInput(1, &qb, true);
                    fx.SetValue(
                        D2D1_BLEND_PROP_MODE.0 as u32,
                        D2D1_PROPERTY_TYPE_ENUM,
                        &D2D1_BLEND_MODE_DIFFERENCE.0.to_le_bytes(),
                    ).expect("the blend mode");
                    let out = fx.GetOutput().expect("the effect output");
                    dc.DrawImage(&out, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                                 D2D1_COMPOSITE_MODE_SOURCE_OVER);
                } else {
                    dc.DrawImage(&tb, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                                 D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    dc.DrawImage(&qb, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                                 D2D1_COMPOSITE_MODE_SOURCE_OVER);
                }
                target.target().EndDraw(None, None).expect("EndDraw");
            }
            let buf = target.read_bgra().expect("readback");
            [buf[2] as i32, buf[1] as i32, buf[0] as i32, buf[3] as i32]
        };
        let mut report = Vec::new();
        let (mut worst, mut best_control) = (0, i32::MAX);
        for (name, t, q) in cases {
            let want: Vec<i32> = (0..4)
                .map(|i| if i == 3 { 255 } else { ((t[i] - q[i]).abs() * 255.0).round() as i32 })
                .collect();
            let off = |got: [i32; 4]| (0..4).map(|i| (got[i] - want[i]).abs()).max().unwrap();
            let diff = run(t, q, true);
            let over = run(t, q, false);
            worst = worst.max(off(diff));
            best_control = best_control.min(off(over));
            report.push(format!("{name}: DIFFERENCE {diff:?} SOURCE_OVER {over:?} law {want:?}"));
        }
        let report = report.join("; ");
        // Straight to the stream, past the harness's capture (which takes only
        // the print macros), so a GREEN run still publishes its numbers.
        { use std::io::Write; let _ = writeln!(std::io::stderr(), "A7.1 D2D difference worst {worst} control-best {best_control}: {report}"); }
        assert!(best_control > 3,
            "CONTROL: SOURCE_OVER met |T−Q|, so this instrument cannot tell the modes apart: {report}");
        assert!(worst <= 3,
            "A7.1 (1) NOT EXACT on Direct2D (worst {worst} > 3): STOP, bring this to him: {report}");
    }

    /// ⭐ A7.1, MEASURE-FIRST, THIS BACKEND, behaviour (2): Route D's last step
    /// `S ← S + T` with T OPAQUE, so the alpha sum `(1−f) + 1` exceeds 1: PLUS
    /// must SATURATE alpha at 1 and keep the premultiplied colour sum (every
    /// colour sum here is <= 1, the law's domain). Drawn as A7 (f) draws it,
    /// `DrawImage(..., D2D1_COMPOSITE_MODE_PLUS)`. CONTROL: SOURCE_OVER must miss.
    #[test]
    fn a71_plus_saturates_alpha_at_one_with_the_colour_sum_intact() {
        use windows::core::Interface;
        use windows::Win32::Graphics::Direct2D::Common::D2D1_COMPOSITE_MODE;
        let cases: [(&str, [f32; 4], [f32; 4]); 4] = [
            ("E1 f=0.5", [0.5, 0.0, 0.0, 0.5], [0.0, 0.0, 0.5, 1.0]),
            ("E2 f=0.5", [0.5, 0.0, 0.0, 0.5], [0.2, 0.2, 0.3, 1.0]),
            ("generic f=0.5", [0.3, 0.2, 0.1, 0.5], [0.25, 0.4, 0.3, 1.0]),
            ("f=0.25", [0.3, 0.45, 0.15, 0.75], [0.2, 0.1, 0.5, 1.0]),
        ];
        let run = |s: [f32; 4], t: [f32; 4], mode: D2D1_COMPOSITE_MODE| -> [i32; 4] {
            let target = HeadlessTarget::new(1, 1).expect("target");
            let dc: ID2D1DeviceContext = target.target().cast().expect("device context");
            let sb = a71_bitmap(&dc, s);
            let tb = a71_bitmap(&dc, t);
            unsafe {
                target.target().BeginDraw();
                target.target().Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
                dc.DrawImage(&sb, None, None, D2D1_INTERPOLATION_MODE_LINEAR,
                             D2D1_COMPOSITE_MODE_SOURCE_OVER);
                dc.DrawImage(&tb, None, None, D2D1_INTERPOLATION_MODE_LINEAR, mode);
                target.target().EndDraw(None, None).expect("EndDraw");
            }
            let buf = target.read_bgra().expect("readback");
            [buf[2] as i32, buf[1] as i32, buf[0] as i32, buf[3] as i32]
        };
        let mut report = Vec::new();
        let (mut worst, mut best_control) = (0, i32::MAX);
        for (name, s, t) in cases {
            let want: Vec<i32> = (0..4)
                .map(|i| ((s[i] + t[i]).min(1.0) * 255.0).round() as i32)
                .collect();
            let off = |got: [i32; 4]| (0..4).map(|i| (got[i] - want[i]).abs()).max().unwrap();
            let plus = run(s, t, D2D1_COMPOSITE_MODE_PLUS);
            let over = run(s, t, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            worst = worst.max(off(plus));
            best_control = best_control.min(off(over));
            report.push(format!("{name}: PLUS {plus:?} SOURCE_OVER {over:?} law {want:?}"));
        }
        let report = report.join("; ");
        // Straight to the stream, past the harness's capture (which takes only
        // the print macros), so a GREEN run still publishes its numbers.
        { use std::io::Write; let _ = writeln!(std::io::stderr(), "A7.1 D2D plus-saturation worst {worst} control-best {best_control}: {report}"); }
        assert!(best_control > 3,
            "CONTROL: SOURCE_OVER met S + T, so this instrument cannot tell the modes apart: {report}");
        assert!(worst <= 3,
            "A7.1 (2) NOT EXACT on Direct2D (worst {worst} > 3): STOP, bring this to him: {report}");
    }


    /// Read one pixel as (b, g, r, a).
    fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    fn draw(w: u32, h: u32, f: impl FnOnce(&mut Direct2DPainter)) -> Vec<u8> {
        let t = HeadlessTarget::new(w, h).expect("target");
        unsafe {
            t.target().BeginDraw();
            t.target().Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            let mut p = Direct2DPainter::new(t.target());
            f(&mut p);
            t.target().EndDraw(None, None).expect("EndDraw");
        }
        t.read_bgra().expect("readback")
    }

    /// The `a7_knockout` scene (`document::paint::a7_fixture`) painted the way
    /// the Windows host paints a document: `B0` first, on the same target,
    /// then the native walk through this backend. Returns straight RGB at
    /// `(x, Y)` (every sample pixel is opaque, so premultiplied = straight).
    fn a7_render(doc: &crate::document::document::Document, xs: &[u32]) -> Vec<[i32; 3]> {
        use crate::document::paint::a7_fixture as fx;
        let t = HeadlessTarget::new(fx::W, fx::H).expect("target");
        unsafe {
            t.target().BeginDraw();
            t.target().Clear(Some(&D2D1_COLOR_F {
                r: fx::B0[0] as f32, g: fx::B0[1] as f32, b: fx::B0[2] as f32, a: 1.0,
            }));
            let mut p = Direct2DPainter::new(t.target());
            crate::document::paint::emit_document(&mut p, doc, crate::geometry::live::DEFAULT_PRECISION);
            t.target().EndDraw(None, None).expect("EndDraw");
        }
        let buf = t.read_bgra().expect("readback");
        xs.iter().map(|&x| {
            let q = px(&buf, fx::W, x, fx::Y);
            [q[2] as i32, q[1] as i32, q[0] as i32]
        }).collect()
    }

    /// Row 216, A7.1's declared limit as a GUARD: a knockout group opened over
    /// a partially transparent backdrop panics in a debug build, naming the
    /// limit. Planted: the target cleared at alpha 0.5. The opaque backdrop of
    /// every other A7 arm here is the control, and the "both" regime's empty B0
    /// the other. A readback the guard could not make would leave this GREEN
    /// test red (should_panic with no panic), so a silent guard is loud here.
    #[test]
    #[should_panic(expected = "A7.1")]
    fn a71_a_knockout_over_a_partially_transparent_backdrop_is_refused() {
        use crate::document::paint::a7_fixture as fx;
        let t = HeadlessTarget::new(fx::W, fx::H).expect("target");
        unsafe {
            t.target().BeginDraw();
            t.target().Clear(Some(&D2D1_COLOR_F { r: 0.8, g: 0.8, b: 0.2, a: 0.5 }));
            let mut p = Direct2DPainter::new(t.target());
            crate::document::paint::emit_document(&mut p, &fx::document(false, true),
                                                  crate::geometry::live::DEFAULT_PRECISION);
            let _ = t.target().EndDraw(None, None);
        }
    }

    /// ⭐ A7 ON DIRECT2D: the §5 scene, four regimes × three pixels (overlap,
    /// leaf over bare backdrop, outside every shape), each expectation
    /// computed from the scene's inputs by the law (`a7_fixture::expect`, see
    /// its derivation), never typed. The failure message carries every
    /// measured value, because this arm runs only in CI's windows-native lane.
    #[test]
    fn a7_the_page_knockout_group_composites_by_the_law() {
        use crate::document::paint::a7_fixture as fx;
        let xs = [fx::OVERLAP_X, fx::LEAF_X, fx::OUTSIDE_X];
        let mut report = Vec::new();
        let mut worst = 0;
        for (name, iso, ko) in fx::REGIMES {
            let got = a7_render(&fx::document(iso, ko), &xs);
            for (i, &x) in xs.iter().enumerate() {
                let want = fx::expect(iso, ko, &fx::children_at(x));
                worst = worst.max(fx::off(got[i], want));
                report.push(format!("{name} x={x}: got {:?} law {want:?}", got[i]));
            }
        }
        let report = report.join("; ");
        assert!(worst <= fx::TOL, "A7 on Direct2D off the law by {worst}: {report}");
    }

    /// ⭐ THE EDGE ARMS (A7.1 §4): layer 2's edge on a half pixel, so
    /// `f = 0.5` there, for each of `fx::EDGES`. A7.1 counts coverage once;
    /// the ratified child term (`f·T`, mutant M8) reads `expect_by(..,
    /// Ratified)`, which `assert_edge_arms_separate` proves is more than 2·TOL
    /// away. The interior pixels of E1's scene must equal ordinary
    /// compositing (opaque Normal children). A green run writes its numbers to
    /// stderr past the harness capture.
    #[test]
    fn a7_the_knockout_edge_pixels_count_coverage_once() {
        use crate::document::paint::a7_fixture as fx;
        let mut report = Vec::new();
        let mut worst = 0;
        for (arm, &(name, ..)) in fx::EDGES.iter().enumerate() {
            let got = a7_render(&fx::edge_document(arm, false, true), &[fx::EDGE_X]);
            let want = fx::expect(false, true, &fx::edge_children(arm));
            let ratified = fx::expect_by(false, true, &fx::edge_children(arm), fx::ChildTerm::Ratified);
            worst = worst.max(fx::off(got[0], want));
            report.push(format!("{name}: got {:?} A7.1 {want:?} ratified {ratified:?}", got[0]));
        }
        let report = report.join("; ");
        { use std::io::Write; let _ = writeln!(std::io::stderr(), "A7.1 D2D edge arms worst {worst}: {report}"); }
        assert!(worst <= fx::TOL, "A7.1 edge arms on Direct2D off the law by {worst}: {report}");
        let got = a7_render(&fx::edge_document(0, false, true), &[fx::EDGE_X, 5, 25])[..].to_vec();
        let ordinary = a7_render(&fx::edge_document(0, false, false), &[fx::EDGE_X, 5, 25]);
        for i in 1..3 {
            assert!(fx::off(got[i], ordinary[i]) <= fx::TOL,
                    "interior pixel {i}: knockout {:?} != ordinary {:?} for opaque Normal children",
                    got[i], ordinary[i]);
        }
    }

    /// END TO END: a solid brush lands the right pixels at the right place.
    /// This is the first proof that brush, coordinate system and target all
    /// agree — every later test rests on it.
    #[test]
    fn fill_rect_lands_opaque_red_inside_and_nothing_outside() {
        let buf = draw(8, 8, |p| {
            p.fill_rect(Rect { x: 2.0, y: 2.0, w: 4.0, h: 4.0 }, &red(), 1.0);
        });
        // BGRA premultiplied: opaque red is [0,0,255,255].
        assert_eq!(px(&buf, 8, 4, 4), [0, 0, 255, 255], "inside");
        assert_eq!(px(&buf, 8, 0, 0), [0, 0, 0, 0], "outside stays clear");
        assert_eq!(px(&buf, 8, 7, 7), [0, 0, 0, 0], "outside stays clear");
    }

    /// paint_alpha reaches the pixels. Premultiplied, so a half-alpha red is
    /// [0,0,128,128]-ish rather than [0,0,255,128].
    #[test]
    fn paint_alpha_multiplies_into_the_brush() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &red(), 0.5);
        });
        let [b, g, r, a] = px(&buf, 4, 1, 1);
        assert_eq!((b, g), (0, 0));
        assert!((a as i32 - 128).abs() <= 1, "alpha ~128, got {a}");
        assert!((r as i32 - 128).abs() <= 1, "premultiplied red ~128, got {r}");
    }

    /// GROUP ALPHA IS A MULTIPLY STACK, not a layer. Two nested 0.5 groups give
    /// 0.25, and this is arithmetic on the brush rather than an offscreen.
    #[test]
    fn group_alphas_multiply_and_nest() {
        let t = HeadlessTarget::new(2, 2).unwrap();
        let mut p = Direct2DPainter::new(t.target());
        assert_eq!(p.effective_alpha(1.0), 1.0);
        p.push_group(0.5, BlendMode::Normal);
        assert_eq!(p.effective_alpha(1.0), 0.5);
        p.push_group(0.5, BlendMode::Normal);
        assert_eq!(p.effective_alpha(1.0), 0.25);
        assert_eq!(p.effective_alpha(0.5), 0.125, "paint_alpha multiplies too");
        p.pop_group();
        assert_eq!(p.effective_alpha(1.0), 0.5);
        p.pop_group();
        assert_eq!(p.effective_alpha(1.0), 1.0);
    }

    /// The overlap property that makes a layer WRONG here: two half-alpha fills
    /// inside one group must COMPOUND, because it is a flat multiply with no
    /// isolation. An isolated layer would composite them once and give a
    /// different, lighter result.
    #[test]
    fn overlapping_fills_in_a_group_compound_rather_than_isolate() {
        let buf = draw(4, 4, |p| {
            p.push_group(0.5, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &red(), 1.0);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &red(), 1.0);
            p.pop_group();
        });
        let [_, _, _, a] = px(&buf, 4, 1, 1);
        // 0.5 over 0.5 = 0.75. Isolation would have produced 0.5.
        assert!((a as i32 - 191).abs() <= 2, "expected ~191 (0.75), got {a}");
    }

    #[test]
    fn push_state_restores_the_transform() {
        let t = HeadlessTarget::new(2, 2).unwrap();
        let mut p = Direct2DPainter::new(t.target());
        let ident = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
        let shift = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 5.0, f: 7.0 };
        p.push_state(shift);
        let mut m = Matrix3x2::identity();
        unsafe { t.target().GetTransform(&mut m) };
        assert_eq!((m.M31, m.M32), (5.0, 7.0));
        p.pop_state();
        unsafe { t.target().GetTransform(&mut m) };
        assert_eq!((m.M31, m.M32), (0.0, 0.0), "pop_state restores");
        let _ = ident;
    }

    /// fill_path paints the interior of a closed triangle and nothing outside.
    #[test]
    fn fill_path_paints_a_triangle() {
        let buf = draw(16, 16, |p| {
            p.fill_path(&[
                PathCommand::MoveTo { x: 1.0, y: 1.0 },
                PathCommand::LineTo { x: 15.0, y: 1.0 },
                PathCommand::LineTo { x: 1.0, y: 15.0 },
                PathCommand::ClosePath,
            ], FillRule::NonZero, &red(), 1.0);
        });
        assert_eq!(px(&buf, 16, 3, 3), [0, 0, 255, 255], "well inside the triangle");
        assert_eq!(px(&buf, 16, 14, 14), [0, 0, 0, 0], "the cut-off corner stays clear");
    }

    // -- ROW EG(2): THE GRADIENT HOLE, CLOSED -------------------------------
    //
    // ⭐ jas NAMED THIS BY READING, ON THE OTHER BACKEND, BEFORE I MEASURED IT:
    // "Nothing in the corpus compares gradient pixels, so picking the wrong one
    // would never go red." The Direct2D census confirmed it as a number -- ALL
    // SIX gradient mutants survived the whole 2,732-test native suite.
    //
    // ⛔ THE SPANS ARE DELIBERATELY NARROWER THAN THE SURFACE. D2D clamps
    // outside the gradient span (D2D1_EXTEND_MODE_CLAMP), so a pixel beyond the
    // span carries the stop colour EXACTLY. Sampling inside the ramp instead
    // would mean asserting an interpolated value, and an interpolated value is
    // not exactly representable in 8 bits -- the trap that cost this lane a
    // WARP-vs-hardware false green once already.

    fn stops_rb() -> Vec<crate::painter::ColorStop> {
        vec![
            crate::painter::ColorStop { offset: 0.0, color: Color::rgb(1.0, 0.0, 0.0) },
            crate::painter::ColorStop { offset: 1.0, color: Color::rgb(0.0, 0.0, 1.0) },
        ]
    }

    /// A linear gradient runs from its START to its END, in that order and
    /// along the axis its endpoints describe.
    #[test]
    fn a_linear_gradient_runs_from_its_start_point_to_its_end_point() {
        let g = Brush::Linear(crate::painter::LinearGradient {
            x0: 4.0, y0: 8.0, x1: 12.0, y1: 8.0, stops: stops_rb(),
        });
        let buf = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &g, 1.0)
        });
        // BGRA. Left of the span clamps to the first stop, right of it the last.
        assert_eq!(px(&buf, 16, 1, 8), [0, 0, 255, 255], "before the span: the FIRST stop");
        assert_eq!(px(&buf, 16, 14, 8), [255, 0, 0, 255], "after it: the LAST stop");
        // ⛔ AND THE SPAN STARTS WHERE x0 SAYS. The two clamp assertions above
        // hold for ANY span inside [4,12], so on their own they cannot see a
        // start point read from the wrong field -- a mutant that took X from
        // `y0` survived exactly them. x = 3 is still clamped and x = 4 is not:
        // that pair pins the edge itself.
        assert_eq!(px(&buf, 16, 3, 8), [0, 0, 255, 255], "x=3 is outside the span");
        assert_ne!(px(&buf, 16, 4, 8), [0, 0, 255, 255],
                   "x=4 IS the span's start, so the ramp has begun there");
        // ⛔ AND THE AXIS: the ramp is horizontal, so a vertical move must not
        // change the colour. Without this, reading x from y passes the two
        // assertions above on a gradient running the wrong way.
        assert_eq!(px(&buf, 16, 1, 2), px(&buf, 16, 1, 13),
                   "a horizontal ramp is constant down a column");
    }

    /// A radial gradient is centred on its OUTER circle and carries the inner
    /// circle's offset -- the two are different fields and swapping them is a
    /// plausible picture.
    #[test]
    fn a_radial_gradient_uses_the_outer_radius_and_the_origin_offset() {
        let g = Brush::Radial(crate::painter::RadialGradient {
            x0: 5.0, y0: 8.0, r0: 0.0, x1: 8.0, y1: 8.0, r1: 6.0, stops: stops_rb(),
        });
        let buf = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &g, 1.0)
        });
        // Outside r1 = 6 from (8,8): clamped to the last stop, exactly.
        assert_eq!(px(&buf, 16, 0, 0), [255, 0, 0, 255], "beyond the outer radius");
        // ⛔ THE OFFSET ORIGIN MAKES THE FIELD ASYMMETRIC. The focus sits LEFT
        // of centre, so the ramp is stretched to its right: a point equally far
        // either side of (8,8) is NOT the same colour. Zero the offset and this
        // is the assertion that fails.
        // ⚠️ "REDDER ON THE LEFT" IS NOT ENOUGH, MEASURED: with the offset
        // zeroed the field is still redder on the left of this sample pair,
        // just less so, and that mutant survived the weaker assertion. What
        // distinguishes them is WHERE THE FOCUS SITS -- the reddest point is at
        // x = 5 (the inner circle) and NOT at the centre.
        let focus = px(&buf, 16, 5, 8)[0];
        let centre = px(&buf, 16, 8, 8)[0];
        assert!(focus < centre,
                "the focus at x=5 is nearer the first stop than the centre is;                  zero the origin offset and the centre becomes the extreme                  (focus {focus} vs centre {centre})");
    }

    /// A gradient that goes on is drawn from its one length, however many there
    /// are: 64 of 8 pixels each, where stops said again would be mush. And where
    /// two lengths of 1,000 pixels fill a box, its first column is the first
    /// colour alone, with nothing of the last one that a repeat puts beside it.
    #[test]
    fn a_gradient_that_goes_on_is_its_one_length_repeated() {
        let across = |length: u32, count: u32, mirror: bool| {
            let one = Brush::Linear(crate::painter::LinearGradient { x0: 0.0, y0: 0.0, x1: f64::from(length), y1: 0.0, stops: stops_rb() });
            let g = Brush::Again(Box::new(crate::painter::Again { one, mirror, from: 0, to: i64::from(count) }));
            let w = length * count;
            let buf = draw(w, 2, |p| p.fill_rect(Rect { x: 0.0, y: 0.0, w: f64::from(w), h: 2.0 }, &g, 1.0));
            (0..w).filter_map(|x| {
                let t = (f64::from(x % length) + 0.5) / f64::from(length);
                let t = if mirror && (x / length) % 2 == 1 { 1.0 - t } else { t };
                let (got, want) = (px(&buf, w, x, 0), [(255.0 * t).round() as u8, 0, (255.0 * (1.0 - t)).round() as u8, 255]);
                got.iter().zip(want).any(|(g, w)| g.abs_diff(w) > 3).then(|| format!("{x}: {got:?}, not {want:?}"))
            }).collect::<Vec<_>>()
        };
        for mirror in [false, true] {
            for (length, count) in [(8, 64), (1000, 2)] {
                let off = across(length, count, mirror);
                assert!(off.is_empty(), "mirror {mirror}, {count} of {length}: {} off: {:?}", off.len(), &off[..off.len().min(8)]);
            }
        }
    }

    /// The paint alpha multiplies every gradient STOP, exactly as it multiplies
    /// a solid colour.
    #[test]
    fn a_gradient_honours_the_paint_alpha() {
        let g = Brush::Linear(crate::painter::LinearGradient {
            x0: 4.0, y0: 8.0, x1: 12.0, y1: 8.0, stops: stops_rb(),
        });
        let opaque = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &g, 1.0)
        });
        let half = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &g, 0.5)
        });
        assert_eq!(px(&opaque, 16, 1, 8)[3], 255, "the control is opaque");
        assert_eq!(px(&half, 16, 1, 8)[3], 128,
                   "half alpha reaches the STOPS, not only solid brushes");
    }

    /// ⛔ GRADIENTS INTERPOLATE IN sRGB (`D2D1_GAMMA_2_2`), NOT LINEARLY.
    ///
    /// The file already called this "a divergence pin, not a default" -- CSS
    /// interpolates gamma-encoded and `D2D1_GAMMA_1_0` does not, so the wrong
    /// one is a visibly different ramp on every gradient the app draws. **It
    /// was a pin in prose only: the census mutant that swapped it survived all
    /// 2,732 tests.**
    ///
    /// ⚠️ A THRESHOLD, NOT AN EQUALITY, AND DELIBERATELY SO. A gradient midpoint
    /// is an interpolated value and not exactly representable in 8 bits, so
    /// pinning the exact byte would be the WARP-vs-hardware trap this lane has
    /// already paid for once. Measured here: sRGB gives 144 at the midpoint and
    /// linear gives 197 -- about fifty apart, so a threshold between them is
    /// robust to a device that rounds differently.
    #[test]
    fn a_gradient_interpolates_in_srgb_and_not_linearly() {
        let g = Brush::Linear(crate::painter::LinearGradient {
            x0: 4.0, y0: 8.0, x1: 12.0, y1: 8.0, stops: stops_rb(),
        });
        let buf = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &g, 1.0)
        });
        let mid = px(&buf, 16, 8, 8)[0];
        assert!(mid < 170,
                "sRGB interpolation puts the midpoint near 144; LINEAR puts it                  near 197 (got {mid})");
    }

    // -- ROW EG(2b): THE CENSUS SURVIVORS, CLOSED ---------------------------
    //
    // Each arm below exists because a named mutant lived through the whole
    // native suite. The census script (`scripts/d2d_mutation_census.sh`) is what
    // found them and is what re-checks them.

    /// ⛔ THE TRANSLUCENT-COLOUR FORM — jas's own category name, and the one
    /// that is invisible while every fixture is opaque.
    ///
    /// `Color` carries its own alpha and the paint alpha MULTIPLIES it. Replace
    /// that multiply with an assignment and nothing reds, because `1.0 * a ==
    /// a` for every opaque colour any other arm draws. Two translucent halves
    /// give a quarter, and only a quarter distinguishes the two rules.
    #[test]
    fn a_translucent_colour_multiplies_with_the_paint_alpha() {
        let half_blue = Brush::Solid(Color::new(0.0, 0.0, 1.0, 0.5));
        let buf = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &half_blue, 0.5)
        });
        assert_eq!(px(&buf, 16, 8, 8)[3], 64,
                   "0.5 colour x 0.5 paint = 0.25, not 0.5 and not 1.0");
    }

    /// ⛔ A CLOSED PATH'S CLOSING EDGE IS STROKED. A fill closes an open figure
    /// implicitly, so only a STROKE can see this -- which is why the mutant that
    /// ended every figure OPEN survived a suite full of fills.
    #[test]
    fn a_closed_path_strokes_its_closing_edge() {
        let tri = vec![
            PathCommand::MoveTo { x: 3.0, y: 3.0 },
            PathCommand::LineTo { x: 13.0, y: 3.0 },
            PathCommand::LineTo { x: 13.0, y: 13.0 },
            PathCommand::ClosePath,
        ];
        let st = StrokeStyle {
            width: 3.0, cap: LineCap::Butt, join: LineJoin::Miter,
            miter: 10.0, dash: vec![], dash_offset: 0.0,
        };
        let buf = draw(16, 16, |p| p.stroke_path(&tri, &red(), &st, 1.0));
        // The two drawn edges, as a control that the path reached the sink.
        assert_eq!(px(&buf, 16, 8, 3), [0, 0, 255, 255], "the top edge");
        assert_eq!(px(&buf, 16, 13, 8), [0, 0, 255, 255], "the right edge");
        // ⛔ THE HYPOTENUSE IS THE CLOSING EDGE, drawn only because the figure
        // is CLOSED. Leave it open and this pixel is empty.
        assert_eq!(px(&buf, 16, 8, 8), [0, 0, 255, 255],
                   "the closing edge back to the start");
    }

    /// ⛔ A QUADRATIC'S CONTROL POINT BENDS IT. Point the control at the
    /// endpoint and the curve becomes a straight line -- a plausible shape, and
    /// one no arm could see, because nothing compared a curved pixel.
    #[test]
    fn a_quadratic_bends_towards_its_control_point() {
        let curve = vec![
            PathCommand::MoveTo { x: 2.0, y: 14.0 },
            PathCommand::QuadTo { x1: 8.0, y1: 0.0, x: 14.0, y: 14.0 },
            PathCommand::ClosePath,
        ];
        let buf = draw(16, 16, |p| p.fill_path(&curve, FillRule::NonZero, &red(), 1.0));
        // Under the arch, which the straight-line degenerate case never reaches.
        assert_eq!(px(&buf, 16, 8, 9), [0, 0, 255, 255],
                   "the control at y=0 lifts the curve well above the chord");
    }

    /// ⛔ EVERY BLEND MODE IS ITS OWN MAPPING. The suite covered Multiply and
    /// ColorBurn, so Darken -> Lighten survived: an untested arm of a match is
    /// a mapping nothing checks.
    #[test]
    fn a_darken_group_takes_the_darker_of_the_two() {
        let buf = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 },
                        &Brush::Solid(Color::rgb(0.2, 0.2, 0.2)), 1.0);
            p.push_group(1.0, BlendMode::Darken);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 },
                        &Brush::Solid(Color::rgb(0.8, 0.8, 0.8)), 1.0);
            p.pop_group();
        });
        let v = px(&buf, 16, 8, 8)[0];
        assert!(v < 128,
                "Darken keeps the DARKER backdrop (0.2); Lighten would take                  0.8 and land near 204 (got {v})");
    }

    /// ⛔ A ROUND JOIN IS NOT A MITER JOIN. Every stroke fixture in this file
    /// used `LineJoin::Miter`, which maps to `MITER_OR_BEVEL` -- so forcing that
    /// constant changed nothing anywhere and the mutant lived.
    ///
    /// A right-angle corner stroked thickly: a miter fills the outer square
    /// corner, a round join cuts it away.
    #[test]
    fn a_round_join_rounds_the_corner_a_miter_would_fill() {
        let elbow = vec![
            PathCommand::MoveTo { x: 2.0, y: 8.0 },
            PathCommand::LineTo { x: 8.0, y: 8.0 },
            PathCommand::LineTo { x: 8.0, y: 14.0 },
        ];
        let mk = |join| StrokeStyle {
            width: 6.0, cap: LineCap::Butt, join, miter: 10.0, dash: vec![], dash_offset: 0.0,
        };
        let mitred = draw(16, 16, |p| p.stroke_path(&elbow, &red(), &mk(LineJoin::Miter), 1.0));
        let round = draw(16, 16, |p| p.stroke_path(&elbow, &red(), &mk(LineJoin::Round), 1.0));

        // The outer corner of the elbow is (11,5) for a 6-wide stroke.
        assert_eq!(px(&mitred, 16, 10, 6), [0, 0, 255, 255], "a miter fills the corner");
        assert_ne!(px(&round, 16, 10, 6), px(&mitred, 16, 10, 6),
                   "and a ROUND join does not -- the join must reach the backend");
    }

    /// ⛔ THE MITER LIMIT IS A NUMBER THE CALLER CHOOSES. Every fixture used the
    /// default 10, so hardcoding 10 changed nothing. A spike sharp enough to
    /// exceed a limit of 1 gets bevelled instead, and that is visible.
    #[test]
    fn a_miter_limit_bevels_a_spike_too_sharp_to_keep() {
        let spike = vec![
            PathCommand::MoveTo { x: 2.0, y: 13.0 },
            PathCommand::LineTo { x: 8.0, y: 3.0 },
            PathCommand::LineTo { x: 14.0, y: 13.0 },
        ];
        let mk = |miter| StrokeStyle {
            width: 3.0, cap: LineCap::Butt, join: LineJoin::Miter, miter, dash: vec![], dash_offset: 0.0,
        };
        let kept = draw(16, 16, |p| p.stroke_path(&spike, &red(), &mk(10.0), 1.0));
        let cut = draw(16, 16, |p| p.stroke_path(&spike, &red(), &mk(1.0), 1.0));
        assert_ne!(px(&kept, 16, 8, 1), px(&cut, 16, 8, 1),
                   "a limit of 1 bevels the spike a limit of 10 keeps");
    }

    /// ⛔ D2D DASH LENGTHS ARE MULTIPLES OF THE STROKE WIDTH, not absolute.
    /// The contract's `dash` is absolute (canvas semantics), so it must be
    /// divided by the emitted width -- and at width 1 that division is the
    /// identity, which is why a mutant replacing the divisor with 1.0 survived
    /// a suite whose only dashed fixture was one pixel wide.
    #[test]
    fn a_dash_pattern_is_scaled_by_a_width_other_than_one() {
        let line = vec![
            PathCommand::MoveTo { x: 0.0, y: 8.0 },
            PathCommand::LineTo { x: 16.0, y: 8.0 },
        ];
        let st = StrokeStyle {
            width: 4.0, cap: LineCap::Butt, join: LineJoin::Miter,
            miter: 10.0, dash: vec![4.0, 4.0], dash_offset: 0.0,
        };
        let buf = draw(16, 16, |p| p.stroke_path(&line, &red(), &st, 1.0));
        // 4-on/4-off at width 4 is ONE multiple on, one off: ink 0..4, gap 4..8.
        assert_eq!(px(&buf, 16, 1, 8), [0, 0, 255, 255], "the first dash");
        assert_eq!(px(&buf, 16, 6, 8), [0, 0, 0, 0], "and the first gap");
        // Undivided, the pattern would be 4 DEVICE units at width 4 = 16 units
        // on, which paints the whole line and never reaches a gap.
    }

    /// An out-of-range paint alpha paints an opaque colour rather than
    /// something wild. The trait does not forbid a caller passing one.
    ///
    /// ⚠️ **THIS ARM DOES NOT KILL THE UNCLAMPED MUTANT, AND SAYING SO IS THE
    /// POINT.** I wrote it expecting to, and measured otherwise: removing
    /// `clamp(0.0, 1.0)` leaves this pixel identical, because D2D SATURATES a
    /// `D2D1_COLOR_F` alpha above 1 itself. So the clamp is genuinely
    /// unobservable at the pixel — a real equivalent mutant, established by
    /// trying to kill it rather than by arguing it away.
    ///
    /// The clamp stays: relying on a backend's saturation to hold a contract
    /// invariant is a promise D2D never made, and the next backend need not.
    #[test]
    fn an_out_of_range_paint_alpha_is_clamped_not_passed_through() {
        let buf = draw(16, 16, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 },
                        &Brush::Solid(Color::new(0.0, 0.0, 1.0, 1.0)), 4.0)
        });
        assert_eq!(px(&buf, 16, 8, 8), [255, 0, 0, 255],
                   "alpha 4.0 clamps to 1.0 and paints an opaque blue");
    }

    /// A full-sweep ellipse fills. This is 100% of the recorded traffic.
    #[test]
    fn fill_ellipse_arc_paints_a_full_circle() {
        let arc = EllipseArc {
            cx: 8.0, cy: 8.0, rx: 6.0, ry: 6.0, rotation: 0.0,
            start: 0.0, end: std::f64::consts::TAU, ccw: false,
        };
        let buf = draw(16, 16, |p| p.fill_ellipse_arc(&arc, FillRule::NonZero, &red(), 1.0));
        assert_eq!(px(&buf, 16, 8, 8), [0, 0, 255, 255], "centre filled");
        assert_eq!(px(&buf, 16, 0, 0), [0, 0, 0, 0], "corner outside the circle");
    }

    /// ⭐ ROW EG(1), THE PARTIAL-ARC RULING: **a partial arc is DRAWN AS THE
    /// ARC**, on every port.
    ///
    /// ⚰️ THIS ARM REPLACES A REFUSAL PIN, and the swap is the point. It used to
    /// read *"a partial arc must paint NOTHING"* and asserted an all-transparent
    /// buffer — a defensible pin when nothing could draw an arc, but it pinned
    /// the ABSENCE of a feature, so it would have gone on passing forever while
    /// the arc stayed undrawn.
    ///
    /// ⛔ WHAT SURVIVES FROM IT IS THE PART THAT WAS ALWAYS RIGHT: **never a
    /// full disc.** An arc silently closed into a disc is the "looks almost
    /// right" failure, and the assertion below still catches it — from the
    /// other side, by naming a pixel that must stay clear.
    ///
    /// The sweep 0→π on a y-down surface is the LOWER half. Three points, and
    /// each one is load-bearing: inside the sweep must paint, outside the sweep
    /// must not (that is the "never a disc" half), and outside the radius must
    /// not (or a bug that filled the bounding box would pass the first two).
    #[test]
    fn a_partial_arc_is_drawn_as_the_arc_and_never_as_a_full_disc() {
        let half = EllipseArc {
            cx: 8.0, cy: 8.0, rx: 6.0, ry: 6.0, rotation: 0.0,
            start: 0.0, end: std::f64::consts::PI, ccw: false,
        };
        let buf = draw(16, 16, |p| p.fill_ellipse_arc(&half, FillRule::NonZero, &red(), 1.0));

        assert_eq!(px(&buf, 16, 8, 11), [0, 0, 255, 255],
                   "inside the swept half: painted");
        assert_eq!(px(&buf, 16, 8, 5), [0, 0, 0, 0],
                   "the UNSWEPT half stays clear -- this is 'never a full disc'");
        assert_eq!(px(&buf, 16, 0, 15), [0, 0, 0, 0],
                   "and outside the radius stays clear, so a filled bbox cannot pass");
    }

    /// ⭐ ROW EG(1), THE STROKE HALF: **a stroked partial arc has no chord.**
    ///
    /// ⛔ THIS IS THE ARM THAT MAKES `close` EARN ITS PARAMETER. Filling a
    /// partial arc closes it with a line back to the start; stroking must not
    /// draw that line, or every partial arc wears a bar across its mouth. Both
    /// pictures are plausible in a display list and only one is right, so the
    /// difference is asserted in PIXELS rather than trusted to a flag.
    ///
    /// The chord of a 0→π sweep is the horizontal diameter at y = cy. A point
    /// ON that line but away from the arc itself must stay clear.
    #[test]
    fn a_stroked_partial_arc_draws_no_closing_chord() {
        let half = EllipseArc {
            cx: 8.0, cy: 8.0, rx: 6.0, ry: 6.0, rotation: 0.0,
            start: 0.0, end: std::f64::consts::PI, ccw: false,
        };
        // ⚠️ WIDTH 4, NOT 2, AND THE REASON IS ANTIALIASING. At width 2 the
        // band's edge falls inside the sample pixel and it reads [0,0,235,235]
        // -- 92% coverage, which is the arc being drawn correctly, not a
        // failure. A sample point must sit wholly INSIDE the ink for an
        // equality assertion to mean what it says.
        let st = StrokeStyle {
            width: 4.0, cap: LineCap::Butt, join: LineJoin::Miter,
            miter: 10.0, dash: vec![], dash_offset: 0.0,
        };
        let buf = draw(16, 16, |p| {
            p.stroke_ellipse_arc(&half, &red(), &st, StrokeAlign::Center, 1.0)
        });

        // The arc itself, at its lowest point (cx, cy + r): the band spans
        // y 12..16, so this pixel is fully covered.
        assert_eq!(px(&buf, 16, 8, 14), [0, 0, 255, 255], "the arc is stroked");
        // ⛔ THE CHORD'S SEAT: mid-diameter, y = cy, well inside both endpoints.
        assert_eq!(px(&buf, 16, 8, 8), [0, 0, 0, 0],
                   "no closing chord -- a stroked arc is OPEN");
        // And the unswept half is still untouched.
        assert_eq!(px(&buf, 16, 8, 2), [0, 0, 0, 0], "the unswept half stays clear");
    }

    /// ⭐ A SWEEP GREATER THAN π, which is a DIFFERENT arc from the same two
    /// endpoints — the case `arcSize` exists to disambiguate.
    ///
    /// ⛔ WRITTEN BECAUSE A MUTANT SURVIVED. Forcing `arcSize` to SMALL passed
    /// every other arm here, because the half-circle fixture sweeps exactly π —
    /// the boundary, where SMALL and LARGE describe the same arc. *An arm that
    /// exercises a feature in only one configuration cannot see an error in the
    /// others*, and π was the one configuration that could not tell.
    ///
    /// 0 → 3π/2 clockwise on a y-down surface leaves the UPPER-RIGHT quadrant
    /// unswept. Its chord runs (8,2)→(14,8), i.e. the line y = x − 6.
    #[test]
    fn a_sweep_past_half_a_turn_takes_the_long_way_round() {
        let three_quarters = EllipseArc {
            cx: 8.0, cy: 8.0, rx: 6.0, ry: 6.0, rotation: 0.0,
            start: 0.0, end: 3.0 * std::f64::consts::FRAC_PI_2, ccw: false,
        };
        let buf = draw(16, 16, |p| {
            p.fill_ellipse_arc(&three_quarters, FillRule::NonZero, &red(), 1.0)
        });

        // Inside the swept three-quarters, well clear of the chord.
        assert_eq!(px(&buf, 16, 5, 11), [0, 0, 255, 255], "the long way IS swept");
        // ⛔ (12,4) is inside the circle and ABOVE the chord (4 < 12−6), so it
        // lies in the unswept quadrant. Take the SHORT arc instead and this
        // pixel is the one that fills.
        assert_eq!(px(&buf, 16, 12, 4), [0, 0, 0, 0],
                   "the unswept quadrant stays clear -- a SMALL arc would fill it");
    }

    /// ⭐ A ROTATED PARTIAL ARC HONOURS ITS ROTATION.
    ///
    /// ⛔ WRITTEN BECAUSE A MUTANT SURVIVED: zeroing `rotationAngle` passed all
    /// 79 arms in this backend. Rotation matters MORE than it looks, because
    /// `full_ellipse` refuses a rotated arc — so since row EG(1) every rotated
    /// ellipse reaches the screen through this builder and nothing was
    /// asserting the angle it drew at.
    ///
    /// rx 6 / ry 2 rotated a quarter turn puts the LONG axis vertical. At three
    /// pixels below centre the shape is ~1.7px wide either side of x = 8; drop
    /// the rotation and the same point is far outside a 2px-tall ellipse.
    #[test]
    fn a_rotated_partial_arc_is_drawn_at_its_rotation() {
        let rotated = EllipseArc {
            cx: 8.0, cy: 8.0, rx: 6.0, ry: 2.0,
            rotation: std::f64::consts::FRAC_PI_2,
            start: 0.0, end: std::f64::consts::PI, ccw: false,
        };
        let buf = draw(16, 16, |p| {
            p.fill_ellipse_arc(&rotated, FillRule::NonZero, &red(), 1.0)
        });
        // The shape is a narrow vertical sliver: only x = 6,7 carry ink.
        assert_eq!(px(&buf, 16, 7, 11), [0, 0, 255, 255], "the sliver is drawn");
        // ⛔ AND THE PIXEL THAT ACTUALLY DISCRIMINATES. My first attempt
        // asserted only the line above and the mutant SURVIVED: x = 7 is
        // painted either way. Measured, the zeroed-rotation case makes D2D
        // rescale the radii to reach endpoints it otherwise cannot, and it
        // floods x = 0..7 on every row. This point is the difference.
        assert_eq!(px(&buf, 16, 3, 8), [0, 0, 0, 0],
                   "far from the sliver -- an unrotated fit floods this");
    }

    /// The corpus rounds to 4 decimals, so a full sweep arrives as 6.2832 --
    /// 1.5e-5 short of TAU. A tolerance tuned to f64 would classify every
    /// recorded circle as partial and draw nothing at all. This pins the
    /// tolerance to the corpus's own precision.
    #[test]
    fn a_corpus_rounded_full_sweep_still_counts_as_full() {
        let rounded = EllipseArc {
            cx: 8.0, cy: 8.0, rx: 6.0, ry: 6.0, rotation: 0.0,
            start: 0.0, end: 6.2832, ccw: false,
        };
        let buf = draw(16, 16, |p| p.fill_ellipse_arc(&rounded, FillRule::NonZero, &red(), 1.0));
        assert_eq!(px(&buf, 16, 8, 8), [0, 0, 255, 255],
                   "6.2832 is how the corpus spells a full circle");
    }

    /// clip restricts a later fill, and pop_state undoes it.
    #[test]
    fn clip_restricts_the_fill_and_pop_state_releases_it() {
        let ident = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
        let buf = draw(16, 16, |p| {
            p.push_state(ident);
            p.clip(&[
                PathCommand::MoveTo { x: 0.0, y: 0.0 },
                PathCommand::LineTo { x: 8.0, y: 0.0 },
                PathCommand::LineTo { x: 8.0, y: 8.0 },
                PathCommand::LineTo { x: 0.0, y: 8.0 },
                PathCommand::ClosePath,
            ], FillRule::NonZero);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &red(), 1.0);
            p.pop_state();
        });
        assert_eq!(px(&buf, 16, 4, 4), [0, 0, 255, 255], "inside the clip");
        assert_eq!(px(&buf, 16, 12, 12), [0, 0, 0, 0], "outside the clip is untouched");
    }

    /// `clip` takes a `FillRule` and until now NOTHING exercised it — the one
    /// clip test uses a single square, where NonZero and EvenOdd agree. A
    /// backend that ignored the argument and always used NonZero would have
    /// passed it forever, and the first report would be a clipped group with a
    /// hole in it rendering solid.
    ///
    /// The discriminating shape is a donut whose two rings wind the SAME way:
    /// EvenOdd makes the inner square a hole, NonZero fills it. Both windings
    /// are asserted, so the test states that the argument CHANGES the answer
    /// rather than merely that one value works.
    #[test]
    fn clip_honours_the_winding_rule_it_is_given() {
        let ident = Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
        // Outer ring (2,2)-(14,14) and inner ring (6,6)-(10,10), same direction.
        let donut = [
            PathCommand::MoveTo { x: 2.0, y: 2.0 },
            PathCommand::LineTo { x: 14.0, y: 2.0 },
            PathCommand::LineTo { x: 14.0, y: 14.0 },
            PathCommand::LineTo { x: 2.0, y: 14.0 },
            PathCommand::ClosePath,
            PathCommand::MoveTo { x: 6.0, y: 6.0 },
            PathCommand::LineTo { x: 10.0, y: 6.0 },
            PathCommand::LineTo { x: 10.0, y: 10.0 },
            PathCommand::LineTo { x: 6.0, y: 10.0 },
            PathCommand::ClosePath,
        ];
        let under = |rule: FillRule| {
            draw(16, 16, |p| {
                p.push_state(ident);
                p.clip(&donut, rule);
                p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &red(), 1.0);
                p.pop_state();
            })
        };

        let eo = under(FillRule::EvenOdd);
        assert_eq!(px(&eo, 16, 4, 8), [0, 0, 255, 255], "EvenOdd: the ring paints");
        assert_eq!(px(&eo, 16, 8, 8), [0, 0, 0, 0],
                   "EvenOdd: the inner square must be a HOLE");

        let nz = under(FillRule::NonZero);
        assert_eq!(px(&nz, 16, 4, 8), [0, 0, 255, 255], "NonZero: the ring paints");
        assert_eq!(px(&nz, 16, 8, 8), [0, 0, 255, 255],
                   "NonZero: same-wound inner square is FILLED -- if this matches \
                    the EvenOdd result, clip is ignoring the winding argument");
    }

    /// `stroke_rect` had NO test at all. It is one of the two contract methods
    /// the shared proof scene never exercises, so no painter had been checked
    /// on it in any port.
    ///
    /// The load-bearing property is the one that separates it from `fill_rect`:
    /// it draws a BORDER and leaves the interior alone. A backend that
    /// implemented it as a fill would look right on a small dark shape and
    /// wrong on everything else.
    #[test]
    fn stroke_rect_draws_a_border_and_leaves_the_interior_empty() {
        let s = StrokeStyle {
            width: 2.0, cap: LineCap::Butt, join: LineJoin::Miter,
            miter: 10.0, dash: vec![], dash_offset: 0.0,
        };
        let buf = draw(16, 16, |p| {
            p.stroke_rect(Rect { x: 4.0, y: 4.0, w: 8.0, h: 8.0 }, &red(), &s, 1.0);
        });
        assert_eq!(px(&buf, 16, 4, 8), [0, 0, 255, 255], "the left edge is painted");
        assert_eq!(px(&buf, 16, 8, 8), [0, 0, 0, 0],
                   "the INTERIOR must be untouched -- this is what separates \
                    stroke_rect from fill_rect");
    }

    /// The stroke STRADDLES the edge rather than sitting inside it: a width-2
    /// stroke on an edge at x=4 covers x in [3,5]. Pinned because the three
    /// plausible conventions (centred / inside / outside) differ by exactly
    /// half a stroke width, and Canvas2D's `strokeRect` centres — so a D2D
    /// backend that inset its rectangle would be a silent half-width
    /// divergence, the same shape as the aligned-stroke dash-divisor trap B1
    /// carried into this build.
    #[test]
    fn stroke_rect_straddles_the_edge_it_is_given() {
        let s = StrokeStyle {
            width: 2.0, cap: LineCap::Butt, join: LineJoin::Miter,
            miter: 10.0, dash: vec![], dash_offset: 0.0,
        };
        let buf = draw(16, 16, |p| {
            p.stroke_rect(Rect { x: 4.0, y: 4.0, w: 8.0, h: 8.0 }, &red(), &s, 1.0);
        });
        assert_eq!(px(&buf, 16, 3, 8), [0, 0, 255, 255],
                   "OUTSIDE the geometric edge is painted -- the stroke straddles");
        assert_eq!(px(&buf, 16, 6, 8), [0, 0, 0, 0],
                   "two units inside the edge is clear -- the stroke is not inset");
    }

    /// A dashed `stroke_rect` must actually leave gaps. This is the only test
    /// that drives `dash_multiples` through `stroke_rect`, and the dash-unit
    /// conversion is the trap B1 named: D2D dash entries are MULTIPLES OF THE
    /// STROKE WIDTH while the contract carries user units, so a missing divide
    /// draws one dash the length of the whole side and reads as a solid border.
    ///
    /// Counted rather than pixel-probed, so it does not encode a phase: a
    /// dashed border must paint strictly fewer pixels than a solid one and
    /// strictly more than none.
    #[test]
    fn a_dashed_stroke_rect_leaves_gaps() {
        let base = StrokeStyle {
            width: 2.0, cap: LineCap::Butt, join: LineJoin::Miter,
            miter: 10.0, dash: vec![], dash_offset: 0.0,
        };
        let dashed = StrokeStyle { dash: vec![2.0, 2.0], ..base.clone() };
        let painted = |s: &StrokeStyle| {
            let buf = draw(16, 16, |p| {
                p.stroke_rect(Rect { x: 4.0, y: 4.0, w: 8.0, h: 8.0 }, &red(), s, 1.0);
            });
            (0..16).flat_map(|y| (0..16).map(move |x| (x, y)))
                .filter(|(x, y)| px(&buf, 16, *x, *y)[3] != 0)
                .count()
        };
        let solid_px = painted(&base);
        let dashed_px = painted(&dashed);
        assert!(solid_px > 0, "the solid border painted nothing; the probe is broken");
        assert!(dashed_px > 0,
                "the dashed border painted NOTHING -- a dash pattern that erases \
                 the stroke means the unit conversion overshot");
        assert!(dashed_px < solid_px,
                "the dashed border painted {dashed_px} pixels and the solid one \
                 {solid_px}: no gaps, so the dash array reached D2D without being \
                 divided by the emit width");
    }

    /// ⭐ THE A6 ALPHA LAW, IN PIXELS — defect D-alpha's ratified repair.
    ///
    /// ⛔ THE CROSS-BACKEND FRAMING THAT USED TO BE HERE IS REMOVED, and its
    /// removal is the point rather than tidying. This doc cited a
    /// "pixel-equal to Canvas2D" acceptance that the helm WITHDREW on 08/29:
    /// it named a canvas-lane fixture and a comparison no path in this repo can
    /// execute. A criterion must be written in the terms of the seat that must
    /// execute it — and a retired criterion left quoted in a live comment is a
    /// criterion the next reader inherits as current. (Citation ageing, banked
    /// 08/28: a cited claim becomes the citing document's own the moment it is
    /// written down.)
    ///
    /// What this test asserts stands entirely on its own: **this backend obeys
    /// the ratified A6 alpha law.** It says nothing about any other backend and
    /// never did.
    ///
    /// A 0.5 group around a 0.5 layer around an opaque red fill must land at
    /// **0.25**, i.e. alpha ~= 64/255. Three ways to be wrong and the number
    /// separates all of them:
    ///
    /// * **0.5 (~128)** -- the layer alpha REPLACED the inherited product
    ///   instead of multiplying into it. That was HEAD's behaviour.
    /// * **0.125 (~32)** -- the layer alpha applied TWICE, once into the body
    ///   and again at the blit. That was the other half of D-alpha.
    /// * **1.0 (~255)** -- no alpha applied at all.
    ///
    /// ⛔ A SINGLE-VALUE ASSERT WOULD BE WEAKER THAN IT LOOKS: 0.25 is what you
    /// get from the correct law AND from any implementation that happens to
    /// multiply two halves somewhere. The nesting is what makes it diagnostic --
    /// the group and the layer carry the SAME 0.5, so a replace-bug and a
    /// multiply-bug land on visibly different numbers rather than colliding.
    #[test]
    fn the_layer_alpha_multiplies_into_the_group_product_exactly_once() {
        let t = HeadlessTarget::new(8, 8).unwrap();
        unsafe { t.target().BeginDraw() };
        unsafe {
            t.target().Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        }
        {
            let mut p = Direct2DPainter::new(t.target());
            p.push_group(0.5, BlendMode::Normal);
            p.push_isolated_layer(0.5, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 }, &red(), 1.0);
            p.pop_isolated_layer();
            p.pop_group();
        }
        unsafe { t.target().EndDraw(None, None).unwrap() };

        let a = px(&t.read_bgra().expect("readback"), 8, 4, 4)[3] as i32;
        assert!(
            (a - 64).abs() <= 3,
            "A6 alpha law: 0.5 group x 0.5 layer x opaque fill must be ~64/255, got {a}.              ~128 = the layer alpha replaced the product (HEAD's D-alpha);              ~32 = it applied twice; ~255 = it did not apply."
        );
    }

    /// ⭐ SUPERSEDES `masks_refuse_loudly_pending_the_a6_implementation`.
    ///
    /// That test asserted the refusal MESSAGE, and it was right to: while the
    /// backend could not do masks, the message was the contract, and pinning it
    /// kept a third ledger label from appearing. **The contract has changed --
    /// masks are implemented -- so the test is replaced rather than deleted, and
    /// its replacement asserts the opposite fact against the same op.**
    ///
    /// ⛔ AND IT ASSERTS PIXELS, NOT ABSENCE OF A PANIC. A mask bracket that
    /// opened and did nothing would also not panic. So: a red body, a mask that
    /// covers only the left half, `AlphaClipOut` -- the covered half must be
    /// GONE and the uncovered half must REMAIN. Either alone passes on a broken
    /// implementation: "all gone" is a mask that ate everything, "all there" is
    /// a mask that did nothing.
    #[test]
    fn a_clip_out_mask_removes_the_covered_half_and_keeps_the_rest() {
        let t = HeadlessTarget::new(16, 16).unwrap();
        unsafe { t.target().BeginDraw() };
        unsafe {
            t.target().Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        }
        {
            let mut p = Direct2DPainter::new(t.target());
            p.push_isolated_layer(1.0, BlendMode::Normal);
            // body: red over the whole surface
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, &red(), 1.0);
            // mask: opaque over the LEFT half only
            p.push_mask_layer(Mask::AlphaClipOut);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 16.0 }, &red(), 1.0);
            p.pop_mask_layer();
            p.pop_isolated_layer();
        }
        unsafe { t.target().EndDraw(None, None).unwrap() };

        let buf = t.read_bgra().expect("readback");
        let left = px(&buf, 16, 4, 8);
        let right = px(&buf, 16, 12, 8);
        assert_eq!(left[3], 0, "clip_out must REMOVE the masked half, got alpha {}", left[3]);
        assert!(right[3] > 200, "and must KEEP the unmasked half, got alpha {}", right[3]);
    }

    /// Row 620: THE REVEAL LAW, `AlphaRevealOutsideBbox` -- `alpha * M` INSIDE
    /// the box and nothing changed outside it (`painter/mod.rs`, A6; the web
    /// composites `DestinationIn` clipped to the box, `canvas2d.rs`).
    ///
    /// `fill`: the body; `bbox`: the reveal box; `mask`: what the mask artwork
    /// covers; `frame`: the transform the masked element sits under (the box
    /// and the mask are in THAT frame, as `emit_masked_element` sends them).
    fn revealed(w: u32, h: u32, frame: Option<Transform>, fill: Rect, bbox: Rect, mask: Rect) -> Vec<u8> {
        draw(w, h, |p| {
            if let Some(t) = frame { p.push_state(t); }
            p.push_isolated_layer(1.0, BlendMode::Normal);
            p.fill_rect(fill, &red(), 1.0);
            p.push_mask_layer(Mask::AlphaRevealOutsideBbox { bbox });
            p.fill_rect(mask, &red(), 1.0);
            p.pop_mask_layer();
            p.pop_isolated_layer();
            if frame.is_some() { p.pop_state(); }
        })
    }

    /// The alpha at each `(x, y, kept)`, as a list of the points that are wrong.
    fn wrong_points(buf: &[u8], w: u32, points: &[(u32, u32, bool)]) -> Vec<String> {
        points.iter().filter_map(|&(x, y, kept)| {
            let a = px(buf, w, x, y)[3];
            let right = if kept { a > 200 } else { a < 20 };
            (!right).then(|| format!("({x},{y}) alpha {a}, want {}", if kept { "the body" } else { "nothing" }))
        }).collect()
    }

    /// THREE POINTS, because each wrong law gets two of them right: inside
    /// the mask the body stays; in the box and outside the mask it goes;
    /// outside the box it stays. The law INVERTED inside its box (what this
    /// backend did until row 620: `DESTINATION_OUT`) is wrong at the first
    /// two, a mask that did nothing at the second, and a mask that ignored its
    /// box at the third.
    #[test]
    fn a_reveal_mask_keeps_what_it_covers_in_its_box_and_all_outside_it() {
        let buf = revealed(24, 16, None, Rect { x: 0.0, y: 0.0, w: 24.0, h: 16.0 },
                           Rect { x: 0.0, y: 0.0, w: 16.0, h: 16.0 }, Rect { x: 0.0, y: 0.0, w: 8.0, h: 16.0 });
        let wrong = wrong_points(&buf, 24, &[(4, 8, true), (12, 8, false), (20, 8, true)]);
        assert!(wrong.is_empty(), "the reveal law, at the identity: {wrong:?}");
    }

    /// THE BOX IS IN THE MASKED ELEMENT'S FRAME, not the device's: a group's
    /// move carries it. The frame moves everything 16 to the right, so the box
    /// is 16..24 and the mask 16..20 on the surface. A box read in device space
    /// sits at 0..8, where the mask covers nothing: there it cuts what it must
    /// keep (8) and keeps what it must cut (22).
    #[test]
    fn a_reveal_mask_box_moves_with_the_element() {
        let frame = Transform { e: 16.0, ..Transform::IDENTITY };
        let buf = revealed(32, 16, Some(frame), Rect { x: -16.0, y: 0.0, w: 32.0, h: 16.0 },
                           Rect { x: 0.0, y: 0.0, w: 8.0, h: 16.0 }, Rect { x: 0.0, y: 0.0, w: 4.0, h: 16.0 });
        let wrong = wrong_points(&buf, 32, &[(18, 8, true), (22, 8, false), (8, 8, true), (28, 8, true)]);
        assert!(wrong.is_empty(), "the reveal law, in a moved frame: {wrong:?}");
    }

    /// AND IT TURNS WITH IT, EXACTLY: under a 45-degree frame the box is a
    /// diamond on the surface. Its mask covers the box's left half. A clip to
    /// the diamond's AXIS-ALIGNED bounds (what `PushAxisAlignedClip` makes of
    /// a turned rectangle) would cut the two corners of those bounds that lie
    /// outside the diamond, (8,8) and (23,23), where the law keeps the body.
    /// Pixel centres, carried back into the frame: (13,13) is (12.5,16) in the
    /// mask; (18,18) is (19.5,16), in the box's right half; (8,8) is (5.4,16)
    /// and (23,23) is (26.6,16), both outside the box (8..24).
    #[test]
    fn a_reveal_mask_box_turns_with_the_element_exactly() {
        let (s, c) = (std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2);
        // A 45-degree turn about (16,16).
        let frame = Transform { a: c, b: s, c: -s, d: c, e: 16.0 - 16.0 * (c - s), f: 16.0 - 16.0 * (s + c) };
        let buf = revealed(32, 32, Some(frame), Rect { x: -10.0, y: -10.0, w: 52.0, h: 52.0 },
                           Rect { x: 8.0, y: 8.0, w: 16.0, h: 16.0 }, Rect { x: 8.0, y: 8.0, w: 8.0, h: 16.0 });
        let wrong = wrong_points(&buf, 32, &[(13, 13, true), (18, 18, false), (8, 8, true), (23, 23, true)]);
        assert!(wrong.is_empty(), "the reveal law, in a turned frame: {wrong:?}");
    }

    /// Row 620: A MASK'S LIGHT IS WEIGHED AS THE LAW WEIGHS IT, BT.601:
    /// `M = A * (0.299 R + 0.587 G + 0.114 B)` (`painter/mod.rs`), as the web
    /// (`surface::promote_to_luminance`) and the Mac do. Grey cannot tell two
    /// coefficient sets apart, because each sums to one; pure red, green and
    /// blue can: BT.601 leaves 76, 150 and 29 of 255 where BT.709 leaves 54,
    /// 182 and 18. And `A` multiplies: a white mask faded to half leaves half,
    /// where light weighed on the un-premultiplied colour would leave all.
    #[test]
    fn a_mask_weighs_its_light_as_the_law_does() {
        let mut wrong = vec![];
        for (name, light, want) in [
            ("red", Color::new(1.0, 0.0, 0.0, 1.0), 76),
            ("green", Color::new(0.0, 1.0, 0.0, 1.0), 150),
            ("blue", Color::new(0.0, 0.0, 1.0, 1.0), 29),
            ("white faded to half", Color::new(1.0, 1.0, 1.0, 0.5), 128),
        ] {
            let buf = draw(8, 8, |p| {
                p.push_isolated_layer(1.0, BlendMode::Normal);
                p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 }, &red(), 1.0);
                p.push_mask_layer(Mask::LuminanceClipIn);
                p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 8.0 }, &Brush::Solid(light), 1.0);
                p.pop_mask_layer();
                p.pop_isolated_layer();
            });
            let a = px(&buf, 8, 4, 4)[3] as i32;
            if (a - want).abs() > 2 { wrong.push(format!("{name}: alpha {a}, want {want}")); }
        }
        assert!(wrong.is_empty(), "a mask's light: {wrong:?}");
    }

    // -----------------------------------------------------------------------
    // (b) THE ISOLATED-LAYER BLEND — closing a6_blend.json
    // -----------------------------------------------------------------------

    fn solid_rgb(r: f64, g: f64, b: f64) -> Brush {
        Brush::Solid(Color::new(r, g, b, 1.0))
    }

/// ⭐ ROW CM's LAST GOLDEN: a NON-ISOLATED group blend.
    ///
    /// `group_blend.json` is the one scene that never reached the presented
    /// surface. Its blend rides `push_group`, which is **non-isolated** by
    /// contract — the mode applies to every descendant primitive against the
    /// LIVE backdrop, one primitive at a time. That is what makes it a different
    /// job from the isolated-layer blend (#75): one composite there, a composite
    /// PER PRIMITIVE here.
    ///
    /// `multiply(0.8, 0.5) = 0.40` → 102, exactly as the isolated arm asserts.
    /// The two wrong answers are both plausible pictures: **128** means the
    /// blend was ignored, **204** means the source was dropped.
    #[test]
    fn a_non_isolated_group_multiplies_each_primitive_against_the_backdrop() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(1.0, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
        });
        let [b, g, r, a] = px(&buf, 4, 1, 1);
        assert_eq!(a, 255, "the composite stays opaque, got alpha {a}");
        for (name, v) in [("b", b), ("g", g), ("r", r)] {
            assert!((v as i32 - 102).abs() <= 2,
                    "{name}: multiply(0.8,0.5) must be ~102, got {v} -- 128 means \
                     the blend was IGNORED, 204 means the source was dropped");
        }
    }

    /// ⛔ THE PROPERTY THAT MAKES A GROUP A GROUP AND NOT A LAYER: it is
    /// NON-ISOLATED, so each primitive blends against what the PREVIOUS one
    /// left, not against the group's own start.
    ///
    /// Two multiplies of 0.5 over an 0.8 backdrop compound to
    /// `0.8 · 0.5 · 0.5 = 0.20` → 51. An ISOLATED layer would flatten the two
    /// first and give `0.8 · 0.5 = 0.40` → 102. **That difference is the whole
    /// reason `push_group` could not simply reuse `push_isolated_layer`'s
    /// machinery**, and it is asserted rather than described.
    #[test]
    fn overlapping_primitives_in_a_blended_group_compound_rather_than_isolate() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(1.0, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
        });
        let [b, _, _, a] = px(&buf, 4, 1, 1);
        assert_eq!(a, 255);
        assert!((b as i32 - 51).abs() <= 3,
                "two multiplies must COMPOUND to ~51 (0.20), got {b} -- ~102 means \
                 the group isolated and flattened them first, which is a layer, \
                 not a group");
    }

    /// ⛔ THE NON-COMMUTATIVE ARM, and it exists because the Multiply-only suite
    /// on the isolated path let a swapped-input mutant live. ColorBurn:
    /// `1 − min(1, (1−Cb)/Cs)`. Backdrop 0.8 over source 0.5 → 0.60 → 153;
    /// swapped → 0.375 → 96.
    #[test]
    fn a_non_commutative_group_blend_pins_which_input_is_the_backdrop() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(1.0, BlendMode::ColorBurn);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
        });
        let [b, _, _, _] = px(&buf, 4, 1, 1);
        assert!((b as i32 - 153).abs() <= 3,
                "colour-burn(backdrop 0.8, source 0.5) must be ~153, got {b} -- \
                 ~96 means INPUTS 0 AND 1 ARE SWAPPED");
    }

    /// ⛔ GROUP ALPHA STILL COMPOUNDS UNDER A BLEND. `push_group`'s alpha is a
    /// flat multiply into every descendant's paint alpha (contract D3), and the
    /// blend must not swallow it: a 0.5-alpha multiply group over an opaque 0.8
    /// backdrop lands halfway between the backdrop (204) and the blend (102).
    #[test]
    fn a_blended_groups_alpha_still_multiplies_into_its_primitives() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(0.5, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
        });
        let [b, _, _, a] = px(&buf, 4, 1, 1);
        assert_eq!(a, 255, "an opaque backdrop stays opaque");
        assert!((b as i32 - 153).abs() <= 4,
                "a 0.5-alpha multiply group must land ~153, got {b} -- 102 means \
                 the group alpha was DROPPED, 204 means the blend was");
    }

    /// A group blend must not paint outside its primitives' coverage.
    #[test]
    fn a_group_blend_is_confined_to_what_it_actually_draws() {
        let buf = draw(8, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(1.0, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
        });
        let [left, _, _, _] = px(&buf, 8, 1, 1);
        let [right, _, _, ra] = px(&buf, 8, 6, 1);
        assert!((left as i32 - 102).abs() <= 2, "covered half blends, got {left}");
        assert!((right as i32 - 204).abs() <= 2,
                "uncovered half must be untouched backdrop, got {right}");
        assert_eq!(ra, 255);
    }

    /// ⛔⛔ A NESTED GROUP RESETS THE BLEND — THE INNERMOST WINS — and this arm
    /// exists because a mutation pass proved nothing else asserted it.
    ///
    /// The seam contract is explicit: *"a nested `push_group` resets it and leaf
    /// primitives inherit the innermost group's blend — matching today, where a
    /// Group's own mode is overridden by its children."* A mutant reading the
    /// OUTERMOST blend instead passed all 3,183 tests, because every other arm
    /// here opens exactly one group.
    ///
    /// Outer `Multiply`, inner `Screen`, over an 0.8 backdrop with an 0.5
    /// source:
    /// * screen (correct) — `1 − (1−0.8)(1−0.5)` = **0.90** → 230
    /// * multiply (the outer, wrong) — **0.40** → 102
    ///
    /// 128 levels apart, so no tolerance can confuse them.
    #[test]
    fn a_nested_group_resets_the_blend_and_the_innermost_wins() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(1.0, BlendMode::Multiply);
            p.push_group(1.0, BlendMode::Screen);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
            p.pop_group();
        });
        let [b, _, _, _] = px(&buf, 4, 1, 1);
        assert!((b as i32 - 230).abs() <= 3,
                "the INNER screen must win (~230), got {b} -- ~102 means the                  OUTER multiply was used, which is the wrong end of the stack");
    }

    /// And popping the inner group RESTORES the outer one, rather than clearing
    /// the stack — the other half of "nested".
    #[test]
    fn popping_an_inner_group_restores_the_outer_blend() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(1.0, BlendMode::Multiply);
            p.push_group(1.0, BlendMode::Screen);
            p.pop_group(); // back to Multiply
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
        });
        let [b, _, _, _] = px(&buf, 4, 1, 1);
        assert!((b as i32 - 102).abs() <= 3,
                "after popping the inner Screen the outer Multiply applies (~102),                  got {b} -- ~128 means the stack was cleared, ~230 means Screen                  outlived its group");
    }

    /// ⛔ AND A NORMAL GROUP MUST NOT TAKE THE NEW PATH AT ALL. It has no blend
    /// to apply, and routing it through a per-primitive composite would pay a
    /// surface allocation per draw for nothing.
    #[test]
    fn a_normal_group_still_draws_straight_through() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_group(1.0, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_group();
        });
        let [b, _, _, _] = px(&buf, 4, 1, 1);
        assert!((b as i32 - 128).abs() <= 2,
                "a Normal group is plain source-over (~128), got {b}");
    }

    /// ⭐ THE BLEND ARITHMETIC, ASSERTED AGAINST THE SPEC AND NOT AGAINST
    /// WHATEVER D2D HAPPENS TO RETURN.
    ///
    /// `multiply(Cb, Cs) = Cb x Cs` (W3C compositing §blend-multiply). An opaque
    /// 0.8 backdrop under an opaque 0.5 source must give 0.40 — **not** 0.5
    /// (which is what a `DrawBitmap` source-over produces, i.e. the blend being
    /// silently ignored) and not 0.8 (the source being dropped).
    ///
    /// ⛔ THE TWO WRONG ANSWERS ARE BOTH PLAUSIBLE PICTURES, which is exactly
    /// why this asserts a NUMBER rather than "something changed".
    #[test]
    fn an_isolated_layer_multiplies_against_the_backdrop() {
        let buf = draw(4, 4, |p| {
            // Backdrop: opaque 0.8 grey, drawn straight onto the base target.
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            // Source: an isolated layer holding opaque 0.5 grey, multiplied in.
            p.push_isolated_layer(1.0, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_isolated_layer();
        });
        let [b, g, r, a] = px(&buf, 4, 1, 1);
        assert_eq!(a, 255, "the composite must stay opaque, got alpha {a}");
        // 0.8 * 0.5 = 0.40 -> 102. Tolerance 2 for the 8-bit round trip.
        for (name, v) in [("b", b), ("g", g), ("r", r)] {
            assert!((v as i32 - 102).abs() <= 2,
                    "{name}: multiply(0.8,0.5) must be ~102 (0.40), got {v} \
                     -- 128 means the blend was IGNORED, 204 means the source was dropped");
        }
    }

    /// ⛔⛔ THE ARM THAT GIVES THE INPUT ORDER TEETH — AND IT EXISTS BECAUSE A
    /// MUTATION PASS PROVED THE COMMENT WAS NOT A GUARD.
    ///
    /// `composite_blended` says, in as many words, that swapping inputs 0 and 1
    /// "is invisible for Multiply and Screen — both commutative — and WRONG for
    /// ColorBurn, Overlay, HardLight". I then wrote a Multiply-only test suite.
    /// Measured 2026-09-01: **a mutant that swapped the two inputs passed all
    /// 22 tests.** I had written the warning and left nothing able to enforce it.
    ///
    /// ColorBurn is NOT commutative: `B(Cb,Cs) = 1 - min(1, (1-Cb)/Cs)`.
    /// * right way round — `Cb=0.8, Cs=0.5` → `1 - 0.2/0.5` = **0.60** → 153
    /// * swapped        — `Cb=0.5, Cs=0.8` → `1 - 0.5/0.8` = **0.375** → 96
    ///
    /// Fifty-seven levels apart, so the arm cannot be satisfied by the wrong
    /// pairing. ⇒ **A comment naming a hazard does not test for it; only an
    /// asymmetric fixture does.**
    #[test]
    fn a_non_commutative_blend_pins_which_input_is_the_backdrop() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_isolated_layer(1.0, BlendMode::ColorBurn);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_isolated_layer();
        });
        let [b, _, _, a] = px(&buf, 4, 1, 1);
        assert_eq!(a, 255);
        assert!((b as i32 - 153).abs() <= 3,
                "colour-burn(backdrop 0.8, source 0.5) must be ~153 (0.60), got {b} \
                 -- ~96 means INPUTS 0 AND 1 ARE SWAPPED, 204 means the blend was ignored");
    }

    /// ⛔ THE CONTROL. The SAME scene with `Normal` must NOT be 102 — otherwise
    /// the arm above could be passing on a painter that multiplies everything,
    /// or on one that ignores the mode entirely and happens to land there.
    #[test]
    fn the_same_layer_under_normal_is_not_the_multiplied_answer() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_isolated_layer(1.0, BlendMode::Normal);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_isolated_layer();
        });
        let [b, _, _, a] = px(&buf, 4, 1, 1);
        assert_eq!(a, 255);
        // Normal = source over = the source itself, 0.5 -> 128.
        assert!((b as i32 - 128).abs() <= 2,
                "Normal must still be plain source-over (~128), got {b}");
    }

    /// ⛔ THE LAYER'S OWN ALPHA STILL APPLIES ONCE, UNDER A BLEND TOO. D-alpha's
    /// repair must not be undone by the new path: a half-alpha multiply layer
    /// over an opaque backdrop is the blended colour composited at 0.5, i.e.
    /// halfway between the backdrop (204) and the blend result (102) -> ~153.
    #[test]
    fn a_blended_layers_alpha_is_applied_once_not_twice_and_not_dropped() {
        let buf = draw(4, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_isolated_layer(0.5, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_isolated_layer();
        });
        let [b, _, _, a] = px(&buf, 4, 1, 1);
        assert_eq!(a, 255, "opaque backdrop stays opaque");
        assert!((b as i32 - 153).abs() <= 3,
                "0.5-alpha multiply over 0.8 must be ~153; got {b} \
                 -- 102 means the alpha was DROPPED, ~178 means it applied twice");
    }

    /// A blend must not paint OUTSIDE the layer's own coverage. The backdrop is
    /// full-bleed and the layer covers only the left half; the right half must
    /// be untouched backdrop.
    #[test]
    fn a_blend_is_confined_to_the_layers_coverage() {
        let buf = draw(8, 4, |p| {
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 8.0, h: 4.0 }, &solid_rgb(0.8, 0.8, 0.8), 1.0);
            p.push_isolated_layer(1.0, BlendMode::Multiply);
            p.fill_rect(Rect { x: 0.0, y: 0.0, w: 4.0, h: 4.0 }, &solid_rgb(0.5, 0.5, 0.5), 1.0);
            p.pop_isolated_layer();
        });
        let [left, _, _, _] = px(&buf, 8, 1, 1);
        let [right, _, _, ra] = px(&buf, 8, 6, 1);
        assert!((left as i32 - 102).abs() <= 2, "covered half blends, got {left}");
        assert!((right as i32 - 204).abs() <= 2,
                "uncovered half must be untouched backdrop (~204), got {right}");
        assert_eq!(ra, 255);
    }
    // =======================================================================
    // STROKE ALIGNMENT — the one branch of this backend nothing was driving
    // =======================================================================
    //
    // ⛔ BEFORE THIS BLOCK, `StrokeAlign::Inside` AND `::Outside` APPEARED IN
    // THIS FILE EXACTLY ONCE EACH — in `stroke_ellipse_arc`'s own body. No test
    // passed either value to anything. The backend's half of the alignment
    // lowering (a geometric-mask LAYER plus a DOUBLED width, and for Outside an
    // even-odd complement against a 1e7 rect) was entirely unpinned, while
    // `dash_multiples`'s sibling arm has said since B1 that getting the doubled
    // width wrong is silent and exactly a factor of two.
    //
    // ⭐ THE SHAPE OF EVERY ARM HERE IS A RADIAL RAY WITH FOUR SAMPLES, because
    // one sample cannot tell the three alignments apart. A circle of radius 20
    // stroked 8 wide covers
    //
    //     Center   r 16..24        Inside   r 12..20        Outside  r 20..28
    //
    // so the samples at r = 14, 18, 22, 26 give each alignment a DIFFERENT
    // signature — and each sample sits ~1.5 px clear of every band edge, so no
    // assertion here rests on an antialiased pixel.
    //
    //     r:        14      18      22      26
    //     Center    clear   ink     ink     clear
    //     Inside    ink     ink     clear   clear
    //     Outside   clear   clear   ink     ink
    //
    // Every alignment therefore asserts both what it paints AND what it leaves
    // alone. A backend that ignored `align` would fail Inside at r=14 and
    // Outside at r=26; one that doubled the width and forgot the clip would
    // paint the whole 12..28 span and fail every "clear" line. Both mutants die
    // on a picture, not on an argument.

    /// The full circle these three arms stroke. r 20 at the centre of a 64x64
    /// target, so the widest band (Outside, out to r 28) still has 4 px of
    /// margin and nothing under test touches the edge of the surface.
    fn ring() -> EllipseArc {
        EllipseArc {
            cx: 32.0, cy: 32.0, rx: 20.0, ry: 20.0, rotation: 0.0,
            start: 0.0, end: std::f64::consts::TAU, ccw: false,
        }
    }

    fn ring_stroke() -> StrokeStyle {
        StrokeStyle {
            width: 8.0, cap: LineCap::Butt, join: LineJoin::Miter,
            miter: 10.0, dash: vec![], dash_offset: 0.0,
        }
    }

    /// Sample the ring's band along the +x ray at `r` from the centre.
    fn on_ray(buf: &[u8], r: u32) -> [u8; 4] {
        px(buf, 64, 32 + r, 32)
    }

    /// CONTROL, and the row every other alignment is read against: a centred
    /// stroke straddles the path — half in, half out.
    #[test]
    fn a_centred_stroke_straddles_the_ring() {
        let buf = draw(64, 64, |p| {
            p.stroke_ellipse_arc(&ring(), &red(), &ring_stroke(), StrokeAlign::Center, 1.0)
        });
        assert_eq!(on_ray(&buf, 14), [0, 0, 0, 0], "r=14 is inside the band's inner edge");
        assert_eq!(on_ray(&buf, 18), [0, 0, 255, 255], "r=18 is in the band");
        assert_eq!(on_ray(&buf, 22), [0, 0, 255, 255], "r=22 is in the band");
        assert_eq!(on_ray(&buf, 26), [0, 0, 0, 0], "r=26 is beyond the band");
    }

    /// ⭐ INSIDE: the whole width lies WITHIN the path, so nothing is painted
    /// outside r=20. This is the arm that fails if `align` is ignored — a
    /// centred stroke leaves r=14 clear and paints r=22, the exact opposite of
    /// both assertions below.
    #[test]
    fn an_inside_stroke_paints_only_within_the_ring() {
        let buf = draw(64, 64, |p| {
            p.stroke_ellipse_arc(&ring(), &red(), &ring_stroke(), StrokeAlign::Inside, 1.0)
        });
        assert_eq!(on_ray(&buf, 14), [0, 0, 255, 255], "r=14 IS painted -- the band moved inward");
        assert_eq!(on_ray(&buf, 18), [0, 0, 255, 255], "r=18 is in the band");
        // ⛔ THE TWO THAT KILL THE FORGOTTEN-CLIP MUTANT. Draw at 2x width with
        // no geometric mask and the band runs r 12..28, painting both of these.
        assert_eq!(on_ray(&buf, 22), [0, 0, 0, 0], "nothing outside the ring");
        assert_eq!(on_ray(&buf, 26), [0, 0, 0, 0], "and nothing further out");
    }

    /// ⭐ OUTSIDE: the mirror image, and it drives the OTHER mask — an even-odd
    /// geometry group of a 1e7 rect with the ellipse, which is a different code
    /// path from Inside's bare ellipse mask and would otherwise be untested.
    #[test]
    fn an_outside_stroke_paints_only_beyond_the_ring() {
        let buf = draw(64, 64, |p| {
            p.stroke_ellipse_arc(&ring(), &red(), &ring_stroke(), StrokeAlign::Outside, 1.0)
        });
        assert_eq!(on_ray(&buf, 26), [0, 0, 255, 255], "r=26 IS painted -- the band moved outward");
        assert_eq!(on_ray(&buf, 22), [0, 0, 255, 255], "r=22 is in the band");
        // The complement really is a complement: the interior stays untouched.
        assert_eq!(on_ray(&buf, 18), [0, 0, 0, 0], "nothing inside the ring");
        assert_eq!(on_ray(&buf, 14), [0, 0, 0, 0], "and nothing further in");
    }

    /// ⭐ AND THE SAME QUESTION ON THE PATH ROUTE, THROUGH PRODUCTION CODE.
    ///
    /// The arms above drive `stroke_ellipse_arc`, which carries alignment
    /// itself. Every OTHER shape reaches alignment through
    /// `element_render::emit_aligned_path_stroke`, which lowers Inside/Outside
    /// to `clip` + a doubled `stroke_path`. That lowering is painter-generic and
    /// pinned where it lives — what is NOT pinned is that THIS backend's `clip`
    /// (a D2D geometric-mask LAYER, not an axis-aligned clip) actually restricts
    /// a STROKE. `clip`'s own comment says its whole production traffic is
    /// "four call sites, all stroke-alignment", and the two existing clip arms
    /// both clip a FILL. So the one thing clip is used for was the one thing no
    /// arm covered.
    ///
    /// Driven through the real entry point, `emit_shape`, so the lowering under test is production's, not a
    /// copy of it written into a test.
    ///
    /// A 44x44 rect at (10,10) stroked 8 wide, sampled along y=32 (mid-height,
    /// clear of both corners): Center covers x 6..14, Inside 10..18,
    /// Outside 2..10.
    #[test]
    fn an_inside_aligned_rect_stroke_is_clipped_to_the_rect_on_this_backend() {
        use crate::geometry::element::{Color as GColor, CommonProps, RectElem, Stroke};
        use crate::painter::element_render::emit_shape;

        let mut stroke = Stroke::new(GColor::rgb(1.0, 0.0, 0.0), 8.0);
        stroke.align = StrokeAlign::Inside;
        let e = RectElem {
            x: 10.0, y: 10.0, width: 44.0, height: 44.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: Some(stroke),
            fill_gradient: None, stroke_gradient: None,
            common: CommonProps::default(),
        };
        let e = crate::geometry::element::Element::Rect(e);

        let buf = draw(64, 64, |p| emit_shape(p, &e, 1.0));

        assert_eq!(px(&buf, 64, 16, 32), [0, 0, 255, 255],
                   "x=16 is inside the rect and in the inward band");
        assert_eq!(px(&buf, 64, 12, 32), [0, 0, 255, 255],
                   "x=12 is in the band under every alignment -- reached the sink");
        // ⛔ THE CLIP ITSELF. Without it the doubled 16-wide stroke would run
        // x 2..18 and paint both of these.
        assert_eq!(px(&buf, 64, 8, 32), [0, 0, 0, 0],
                   "x=8 is OUTSIDE the rect -- an inside stroke must not reach it");
        assert_eq!(px(&buf, 64, 4, 32), [0, 0, 0, 0],
                   "and x=4 is further out still");
    }
}
