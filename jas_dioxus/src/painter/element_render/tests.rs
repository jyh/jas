//! The R4 display-list-equivalence gate for the PH1 element surface.
//!
//! A small set of REFERENCE DOCUMENTS — built in code from the document model —
//! render through [`emit_element`](super::emit_element) into a
//! [`RecordingPainter`], and each is asserted against a committed golden under
//! `testdata/ref_*.json`. These goldens are the behavior-lock the production
//! conversion lands behind (contract R4). Floats obey the R7 doc-space
//! 4-decimal round-half-even law; the whole frame rides ONE view transform
//! pushed as a matrix (D2), so paint coordinates stay in document space.
//!
//! Regenerate after a deliberate reference-doc change:
//! `cargo test -p jas_dioxus regenerate_reference_goldens -- --ignored`.

use super::{
    element_needs_legacy, emit_element, emit_shape, resolve_gradient, subtree_needs_legacy,
};
use crate::painter::capability::{Capability, Caps};
use crate::painter::recording::Command;
use crate::geometry::element::{
    Arrowhead, Color, CommonProps, Element, EllipseElem, Fill, FillRule, Gradient,
    GradientStop, GradientType, GroupElem, LineElem, PathCommand, PathElem, PolygonElem,
    PolylineElem, RectElem, Stroke, StrokeAlign, StrokeWidthPoint, Transform,
};
use crate::painter::recording::RecordingPainter;
use crate::painter::Painter;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Small constructors (keep the reference docs readable)
// ---------------------------------------------------------------------------

fn common() -> CommonProps {
    CommonProps::default()
}

fn common_alpha(opacity: f64) -> CommonProps {
    CommonProps { opacity, ..CommonProps::default() }
}

fn fill(color: Color) -> Option<Fill> {
    Some(Fill { color, opacity: 1.0 })
}

fn fill_op(color: Color, opacity: f64) -> Option<Fill> {
    Some(Fill { color, opacity })
}

fn stroke(color: Color, width: f64) -> Stroke {
    Stroke::new(color, width)
}

fn stroke_aligned(color: Color, width: f64, align: StrokeAlign) -> Stroke {
    let mut s = Stroke::new(color, width);
    s.align = align;
    s
}

fn linear_grad(angle: f64) -> Box<Gradient> {
    Box::new(Gradient {
        gtype: GradientType::Linear,
        angle,
        aspect_ratio: 100.0,
        stops: vec![
            GradientStop { color: Color::rgb(1.0, 0.0, 0.0), opacity: 100.0, location: 0.0, midpoint_to_next: 50.0 },
            GradientStop { color: Color::rgb(0.0, 0.0, 1.0), opacity: 80.0, location: 100.0, midpoint_to_next: 50.0 },
        ],
        ..Gradient::default()
    })
}

fn radial_grad() -> Box<Gradient> {
    Box::new(Gradient {
        gtype: GradientType::Radial,
        angle: 0.0,
        aspect_ratio: 100.0,
        stops: vec![
            GradientStop { color: Color::WHITE, opacity: 100.0, location: 0.0, midpoint_to_next: 50.0 },
            GradientStop { color: Color::BLACK, opacity: 100.0, location: 100.0, midpoint_to_next: 50.0 },
        ],
        ..Gradient::default()
    })
}

/// An oval on a stroke is one bracket: the gradient over all that the stroke can
/// reach, under the oval's frame, and the drawing in white as its mask, whole and
/// once. What hides the line inside a hollow arrowhead is white on the page and
/// black in the mask, where white is what shows. A circle needs no bracket.
#[test]
fn an_oval_on_a_stroke_is_drawn_through_its_mask() {
    use crate::painter::{Brush, Mask};
    let painted = |ratio: f64, head: Arrowhead| {
        let mut s = stroke(Color::BLACK, 8.0);
        s.end_arrow = head;
        s.opacity = 0.5;
        let mut p = RecordingPainter::new();
        emit_element(&mut p, &Element::Line(LineElem {
            x1: 40.0, y1: 100.0, x2: 200.0, y2: 100.0, stroke: Some(s), width_points: vec![], common: common(),
            stroke_gradient: Some(Box::new(Gradient { aspect_ratio: ratio, ..*radial_grad() })),
        }), 1.0);
        p.commands().to_vec()
    };
    let white = |c: &Command| matches!(c, Command::FillPath { brush: Brush::Solid(c), .. } if *c == Color::WHITE);
    let black = |c: &Command| matches!(c, Command::FillPath { brush: Brush::Solid(c), .. } if *c == Color::BLACK);

    let circle = painted(100.0, Arrowhead::OpenSquare);
    assert!(!circle.iter().any(|c| matches!(c, Command::PushIsolatedLayer { .. } | Command::PushMaskLayer { .. })), "{circle:?}");

    let oval = painted(50.0, Arrowhead::OpenSquare);
    let at = |f: &dyn Fn(&Command) -> bool| oval.iter().position(|c| f(c)).unwrap_or_else(|| panic!("not there: {oval:?}"));
    let (layer, mask) = (at(&|c| matches!(c, Command::PushIsolatedLayer { alpha, .. } if *alpha == 1.0)), at(&|c| matches!(c, Command::PushMaskLayer { mask: Mask::LuminanceClipIn })));
    assert!(at(&white) < layer, "the white under the layer: {oval:?}");
    let ink = at(&|c| matches!(c, Command::FillPath { brush: Brush::Radial(_), paint_alpha, .. } if *paint_alpha == 1.0));
    assert!(layer < ink && ink < mask, "{oval:?}");
    assert!(oval[mask..].iter().any(black) && !oval[mask..].iter().any(white), "the inside of the head hides in the mask: {oval:?}");
    assert_eq!(oval[mask..].iter().filter(|c| matches!(c, Command::StrokePath { brush: Brush::Solid(c), paint_alpha, .. } if *c == Color::WHITE && *paint_alpha == 0.5)).count(), 2,
               "the line and the head's edge, at the stroke's opacity: {oval:?}");
    assert!(!oval.iter().any(|c| matches!(c, Command::StrokePath { brush: Brush::Radial(_), .. })), "{oval:?}");
    let filled = painted(50.0, Arrowhead::SimpleArrow);
    assert!(matches!(filled.iter().find(|c| white(c) || matches!(c, Command::PushIsolatedLayer { .. })), Some(Command::PushIsolatedLayer { .. })),
            "a filled head hides nothing, so no white is under the layer: {filled:?}");
}

/// A gradient that repeats is said again as far as its shape is painted: a fill to
/// its box, a stroke past it, an oval in its own frame. (The colours are asked from
/// the pixels: `paint/spreads.json`.)
#[test]
fn a_repeated_gradient_is_said_as_far_as_the_shape_is_painted() {
    use crate::painter::Brush;
    use crate::geometry::element::SpreadMethod;
    let brush_of = |fill: bool, g: Gradient| -> Brush {
        let mut e = rect(0.0, 0.0, 100.0, 100.0, Some(Fill::new(Color::BLACK)), (!fill).then(|| Stroke::new(Color::BLACK, 40.0)));
        let Element::Rect(r) = &mut e else { panic!("a rect") };
        if fill { r.fill_gradient = Some(Box::new(g)) } else { (r.fill, r.stroke_gradient) = (None, Some(Box::new(g))) }
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, &e, 1.0);
        rec.commands().iter().find_map(|c| match c {
            Command::FillRect { brush, .. } | Command::StrokeRect { brush, .. } | Command::FillPath { brush, .. } if !matches!(brush, Brush::Solid(_)) => Some(brush.clone()),
            _ => None,
        }).map(|b| match b { Brush::Again(a) => a.said(), b => b }).expect("a gradient")
    };
    let stops = |last: f64| [0.0, last].map(|location| GradientStop { location, ..radial_grad().stops[0] }).to_vec();
    // The box's line is 141.4 long, so one length is 14.1 and the box from 0 to 100 has 7.07 of them.
    let line = |fill| match brush_of(fill, Gradient { gtype: GradientType::Linear, angle: 0.0, stops: stops(10.0), spread_method: SpreadMethod::Repeat, ..Default::default() }) {
        Brush::Linear(l) => l,
        other => panic!("a line, not {other:?}"),
    };
    let (fill, stroke) = (line(true), line(false));
    assert!(fill.x0 <= 0.0 && fill.x1 >= 100.0 && fill.stops.len() > 14, "a fill: {} to {}, {} stops", fill.x0, fill.x1, fill.stops.len());
    assert!(stroke.x0 <= -20.0 && stroke.x1 >= 120.0, "a stroke 20 past the box: {} to {}", stroke.x0, stroke.x1);
    // An oval a tenth as high as it is wide: ten of the box's corners' height more, in its frame.
    let oval = |aspect_ratio| match brush_of(true, Gradient { gtype: GradientType::Radial, aspect_ratio, stops: stops(100.0), spread_method: SpreadMethod::Repeat, ..Default::default() }) {
        Brush::Radial(r) => r.stops.len() / 2,
        other => panic!("a radial, not {other:?}"),
    };
    assert_eq!((oval(100.0), oval(10.0)), (2, 11), "the corner is on circle 1.4, and on oval 10.05");
}

/// A shape for a mask is as opaque as its colours can be, and a gradient that goes
/// on still goes on in it: as far, and turned round where it was.
#[test]
fn a_repeated_gradient_in_a_shape_for_a_mask_is_whole_and_goes_on() {
    use crate::painter::{Again, Brush, ColorStop, RadialGradient};
    let again = |alpha: f64| {
        let stops = [0.0, 1.0].map(|offset| ColorStop { offset, color: Color::new(0.2, 0.4, offset, alpha) }).to_vec();
        let one = Brush::Radial(RadialGradient { x0: 1.0, y0: 2.0, r0: 0.0, x1: 3.0, y1: 4.0, r1: 5.0, stops });
        Brush::Again(Box::new(Again { one, mirror: true, from: -3, to: 7 }))
    };
    assert_eq!(super::OpaqueShape::brush(&again(0.25)), again(1.0));
}

/// A radial is as wide as its radius says, an oval's frame says the rest, and
/// one from a file of before is the circle that it was. (The colours are asked
/// from the pixels: `paint/radials.json`.)
#[test]
fn a_radials_circle_is_as_wide_as_its_numbers_say() {
    let bbox = (10.0, 20.0, 40.0, 30.0);
    let axes = |g: &Gradient| match resolve_gradient(g, bbox, &|| bbox) {
        Some(super::Ink { brush: crate::painter::Brush::Radial(r), frame }) => {
            let m = frame.unwrap_or(Transform::IDENTITY);
            assert_eq!((m.apply_point(r.x0, r.y0), r.r0, m.apply_point(r.x1, r.y1)), ((30.0, 35.0), 0.0, (30.0, 35.0)));
            (r.r1 * m.a.hypot(m.b), r.r1 * m.c.hypot(m.d))
        }
        other => panic!("a radial, not {other:?}"),
    };
    // Half the longer side is 20.
    for (percent, aspect_ratio, want) in [(100.0, 100.0, (20.0, 20.0)), (50.0, 100.0, (10.0, 10.0)), (100.0, 150.0, (20.0, 30.0)), (50.0, 25.0, (10.0, 2.5)), (0.0, 100.0, (0.002, 0.002))] {
        let got = axes(&Gradient { radius: percent, aspect_ratio, ..*radial_grad() });
        assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9, "{percent} and {aspect_ratio}: {got:?}");
    }
    let mut old: serde_json::Value = serde_json::from_str(&crate::geometry::test_json::gradient_json(&radial_grad())).unwrap();
    old["aspect_ratio"] = serde_json::json!(150.0);
    let old = crate::geometry::test_json::parse_gradient(&old).expect("a gradient");
    let got = axes(&old);
    assert!((got.0 - 30.0).abs() < 1e-9 && got.0 == got.1, "a file of before: {got:?}");
}

fn rect(x: f64, y: f64, w: f64, h: f64, f: Option<Fill>, s: Option<Stroke>) -> Element {
    Element::Rect(RectElem {
        x, y, width: w, height: h, rx: 0.0, ry: 0.0,
        fill: f, stroke: s, common: common(),
        fill_gradient: None, stroke_gradient: None,
    })
}

// ---------------------------------------------------------------------------
// Reference documents
// ---------------------------------------------------------------------------

/// Filled + stroked rects (plain and rounded), a circle and an ellipse
/// (fill-then-stroke), and a line.
fn ref_shapes() -> Vec<Element> {
    let blue = Color::rgb(0.2, 0.4, 0.8);
    let red = Color::rgb(0.9, 0.3, 0.1);
    vec![
        rect(10.0, 20.0, 100.0, 60.0, fill(blue), Some(stroke(Color::BLACK, 2.0))),
        Element::Rect(RectElem {
            x: 130.0, y: 20.0, width: 80.0, height: 50.0, rx: 12.0, ry: 8.0,
            fill: fill_op(red, 0.75), stroke: Some(stroke(Color::BLACK, 3.0)),
            common: common(), fill_gradient: None, stroke_gradient: None,
        }),
        Element::Ellipse(EllipseElem {
            cx: 260.0, cy: 60.0, rx: 40.0, ry: 40.0,
            fill: fill(red), stroke: Some(stroke(Color::BLACK, 2.0)),
            common: common(), fill_gradient: None, stroke_gradient: None,
        }),
        Element::Ellipse(EllipseElem {
            cx: 380.0, cy: 60.0, rx: 50.0, ry: 30.0,
            fill: fill(blue), stroke: Some(stroke(Color::rgb(0.1, 0.1, 0.1), 1.5)),
            common: common(), fill_gradient: None, stroke_gradient: None,
        }),
        Element::Line(LineElem {
            x1: 20.0, y1: 120.0, x2: 200.0, y2: 160.0,
            stroke: Some(stroke(Color::rgb(0.0, 0.5, 0.0), 4.0)),
            width_points: vec![], common: common(), stroke_gradient: None,
        }),
    ]
}

/// A bezier path, a quad path, a polygon (fill+stroke), and a polyline.
fn ref_paths() -> Vec<Element> {
    let green = Color::rgb(0.2, 0.6, 0.3);
    let bezier = PathElem {
        d: vec![
            PathCommand::MoveTo { x: 20.0, y: 200.0 },
            PathCommand::CurveTo { x1: 60.0, y1: 120.0, x2: 140.0, y2: 280.0, x: 180.0, y: 200.0 },
            PathCommand::ClosePath,
        ],
        fill: fill(green),
        stroke: Some(stroke(Color::BLACK, 2.0)),
        common: common(),
        ..PathElem::default()
    };
    let quad = PathElem {
        d: vec![
            PathCommand::MoveTo { x: 220.0, y: 200.0 },
            PathCommand::QuadTo { x1: 260.0, y1: 140.0, x: 300.0, y: 200.0 },
        ],
        fill: None,
        stroke: Some(stroke(Color::rgb(0.5, 0.0, 0.5), 3.0)),
        common: common(),
        ..PathElem::default()
    };
    let polygon = Element::Polygon(PolygonElem {
        points: vec![(340.0, 180.0), (400.0, 180.0), (380.0, 240.0), (350.0, 230.0)],
        fill: fill_op(green, 0.6),
        stroke: Some(stroke(Color::BLACK, 2.0)),
        common: common(),
        fill_gradient: None,
        stroke_gradient: None,
    });
    let polyline = Element::Polyline(PolylineElem {
        points: vec![(420.0, 200.0), (450.0, 160.0), (480.0, 210.0), (510.0, 170.0)],
        fill: None,
        stroke: Some(stroke(Color::rgb(0.8, 0.4, 0.0), 2.5)),
        common: common(),
        fill_gradient: None,
        stroke_gradient: None,
    });
    vec![Element::Path(bezier), Element::Path(quad), polygon, polyline]
}

/// Solid vs linear/radial gradient brushes (resolved endpoints cross the seam).
fn ref_gradients() -> Vec<Element> {
    vec![
        Element::Rect(RectElem {
            x: 10.0, y: 10.0, width: 120.0, height: 80.0, rx: 0.0, ry: 0.0,
            fill: fill(Color::WHITE), stroke: None,
            common: common(), fill_gradient: Some(linear_grad(30.0)), stroke_gradient: None,
        }),
        Element::Ellipse(EllipseElem {
            cx: 220.0, cy: 60.0, rx: 50.0, ry: 50.0,
            fill: fill(Color::WHITE), stroke: None,
            common: common(), fill_gradient: Some(radial_grad()), stroke_gradient: None,
        }),
        Element::Rect(RectElem {
            x: 300.0, y: 10.0, width: 120.0, height: 80.0, rx: 0.0, ry: 0.0,
            fill: None, stroke: Some(stroke(Color::BLACK, 6.0)),
            common: common(), fill_gradient: None, stroke_gradient: Some(linear_grad(90.0)),
        }),
    ]
}

/// A dashed line and inside/outside stroke alignment (build-time clip lowering).
fn ref_stroke_styles() -> Vec<Element> {
    let mut dashed = stroke(Color::rgb(0.1, 0.1, 0.1), 3.0);
    dashed.dash_pattern[0] = 8.0;
    dashed.dash_pattern[1] = 4.0;
    dashed.dash_len = 2;
    let dashed_line = Element::Line(LineElem {
        x1: 20.0, y1: 20.0, x2: 200.0, y2: 20.0,
        stroke: Some(dashed), width_points: vec![], common: common(), stroke_gradient: None,
    });
    let inside = PathElem {
        d: super::rounded_rect_path(40.0, 60.0, 80.0, 50.0, 0.0, 0.0),
        fill: fill(Color::rgb(0.7, 0.7, 0.9)),
        stroke: Some(stroke_aligned(Color::BLACK, 6.0, StrokeAlign::Inside)),
        common: common(),
        ..PathElem::default()
    };
    let outside = PathElem {
        d: super::rounded_rect_path(160.0, 60.0, 80.0, 50.0, 0.0, 0.0),
        fill: fill(Color::rgb(0.9, 0.7, 0.7)),
        stroke: Some(stroke_aligned(Color::BLACK, 6.0, StrokeAlign::Outside)),
        common: common(),
        ..PathElem::default()
    };
    vec![dashed_line, Element::Path(inside), Element::Path(outside)]
}

/// Nested groups with non-isolated alpha: an outer group at 0.5 wrapping an
/// inner group at 0.8 wrapping two OVERLAPPING filled rects — the overlaps
/// compound because the alpha folds per-primitive (contract PIN). A transform
/// on the outer group rides one matrix (D2).
fn ref_groups() -> Vec<Element> {
    let red = Color::rgb(0.9, 0.2, 0.2);
    let blue = Color::rgb(0.2, 0.2, 0.9);
    let inner = Element::Group(GroupElem {
        children: vec![
            Rc::new(rect(30.0, 30.0, 60.0, 60.0, fill(red), None)),
            Rc::new(rect(60.0, 60.0, 60.0, 60.0, fill(blue), None)),
        ],
        common: common_alpha(0.8),
        isolated_blending: false,
        knockout_group: false,
    });
    let outer = Element::Group(GroupElem {
        children: vec![Rc::new(inner)],
        common: CommonProps {
            opacity: 0.5,
            transform: Some(Transform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 200.0, f: 10.0 }),
            ..CommonProps::default()
        },
        isolated_blending: false,
        knockout_group: false,
    });
    vec![outer]
}

// ---------------------------------------------------------------------------
// The render harness + golden machinery
// ---------------------------------------------------------------------------

/// Render a reference document under one view transform (D2) and return its
/// canonical JSON.
fn render_doc(elems: &[Element]) -> String {
    // ⭐ ROW CV -- THE PAINT CONTEXT IS PINNED, NOT INHERITED. Live geometry
    // tessellates at the INSTALLED precision, so a golden rendered against
    // whatever the ambient thread-local happened to hold would be a golden of
    // the test runner's state. An empty index is deliberate: these reference
    // documents are self-contained (`ref_live`'s compound shape owns its
    // operands), and a golden that needed a resolver would be pinning the
    // fixture's index as much as the lowering. The by-id paths -- Fork F3 and
    // the dangling-target rule -- are pinned by the assertions below instead.
    //
    // 📌 INERT FOR THE FIVE PRE-CV GOLDENS: none contains a live element, and
    // nothing else reads the context. Their committed bytes are unchanged by
    // this install, which is what `reference_docs_match_goldens` says on the
    // very first run after it.
    let _paint_context = crate::document::id_index::install_paint_context(
        crate::document::id_index::IdIndex::new(),
    );
    let mut rec = RecordingPainter::new();
    // The driver owns the view transform and pushes it as ONE matrix (D2).
    rec.push_state(Transform { a: 1.5, b: 0.0, c: 0.0, d: 1.5, e: 20.0, f: 10.0 });
    for e in elems {
        // The capability router keeps legacy-only elements off the seam. The
        // recorder answers YES to every capability (it materialises every call),
        // which is what keeps these goldens stable across the router flip.
        if !element_needs_legacy(e, Caps::of(&rec)) {
            emit_element(&mut rec, e, 1.0);
        }
    }
    rec.pop_state();
    let mut json = rec.to_canonical_json();
    json.push('\n');
    json
}

/// Each `(name, builder)` pair — one golden file per reference document.
fn reference_docs() -> Vec<(&'static str, Vec<Element>)> {
    vec![
        ("ref_shapes", ref_shapes()),
        ("ref_paths", ref_paths()),
        ("ref_gradients", ref_gradients()),
        ("ref_stroke_styles", ref_stroke_styles()),
        ("ref_groups", ref_groups()),
        ("ref_live", ref_live()),
    ]
}

/// ROW CV's display-list lock: live geometry as the walk actually emits it.
///
/// Three elements, each pinning something the assertions state separately —
/// a filled+stroked UNION (one ring neither operand has), a SUBTRACT whose
/// result is TWO rings emitted into ONE path (the legacy trace opens one path
/// and closes each ring into it), and a live element under an OUTLINED group
/// (hairline, no fill). Self-contained: every operand is owned, so nothing here
/// depends on an installed index.
///
/// ⛔ THE SUBTRACT DOES RENDER A HOLE, AND UNTIL ROW EH IT DID NOT. This
/// comment read "THE SUBTRACT DOES NOT RENDER A HOLE" on 09/02, which was a
/// true report of the tree and a false report of the contract: the rings are
/// co-oriented, so the non-zero rule the walks were using filled the cutter's
/// interior. The rule is the algorithm layer's to declare (BOOLEAN.md clause
/// 4) and it declares EVEN-ODD. See
/// `the_subtract_rings_are_co_oriented_and_are_read_under_the_declared_even_odd_rule`
/// below: both halves are MEASURED off these committed bytes -- the shared
/// orientation and the declared rule -- not assumed from the operation's name.
fn ref_live() -> Vec<Element> {
    let union = live_union(
        overlapping_operands(),
        fill(Color::rgb(0.9, 0.2, 0.1)),
        Some(stroke(Color::rgb(0.0, 0.0, 0.4), 2.5)),
    );
    let hole = Element::Live(LiveVariant::CompoundShape(CompoundShape {
        operation: CompoundOperation::SubtractFront,
        operands: vec![
            Rc::new(rect(200.0, 0.0, 120.0, 120.0, None, None)),
            Rc::new(rect(230.0, 30.0, 60.0, 60.0, None, None)),
        ],
        fill: fill(Color::rgb(0.1, 0.5, 0.9)),
        stroke: None,
        common: common_alpha(0.6),
    }));
    let mut outlined = GroupElem {
        children: vec![Rc::new(live_union(
            vec![
                rect(0.0, 200.0, 80.0, 80.0, None, None),
                rect(40.0, 240.0, 80.0, 80.0, None, None),
            ],
            fill(Color::WHITE),
            None,
        ))],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    };
    outlined.common.visibility = Visibility::Outline;
    vec![union, hole, Element::Group(outlined)]
}

fn golden_path(name: &str) -> String {
    format!("{}/src/painter/testdata/{}.json", env!("CARGO_MANIFEST_DIR"), name)
}

/// The Painter op the production `render.rs` Line arm emits for the fixed
/// convertible line below, recorded canonically. Shared by the gate test and
/// the regenerator so they cannot drift.
fn render_line_convert() -> String {
    let e = LineElem {
        x1: 12.0, y1: 18.0, x2: 140.0, y2: 90.0,
        stroke: Some(stroke(Color::rgb(0.0, 0.5, 0.0), 4.0)),
        width_points: vec![],
        common: common(),
        stroke_gradient: None,
    };
    record_shape(&Element::Line(e), 1.0)
}

/// ON-DEMAND regenerator — rewrites every committed golden. Ignored so it never
/// runs in normal CI.
#[test]
#[ignore = "regeneration tool, not a gate"]
fn regenerate_reference_goldens() {
    for (name, doc) in reference_docs() {
        let json = render_doc(&doc);
        let path = golden_path(name);
        std::fs::write(&path, json).expect("write golden");
        eprintln!("wrote {path}");
    }
    let path = golden_path("ref_line_convert");
    std::fs::write(&path, render_line_convert()).expect("write line-convert golden");
    eprintln!("wrote {path}");
    for (name, sp, alpha) in convert_cases() {
        let path = golden_path(name);
        std::fs::write(&path, record_shape(&sp, alpha)).expect("write convert golden");
        eprintln!("wrote {path}");
    }
}

/// Every reference document serializes to exactly its committed golden.
#[test]
fn reference_docs_match_goldens() {
    for (name, doc) in reference_docs() {
        let json = render_doc(&doc);
        let golden = std::fs::read_to_string(golden_path(name))
            .unwrap_or_else(|_| panic!("missing golden {name}; run regenerate_reference_goldens"));
        assert_eq!(
            json.trim(),
            golden.trim(),
            "reference doc {name} diverged from its committed golden.\n--- got ---\n{json}\n--- end ---"
        );
    }
}

/// The render is deterministic (no emitter nondeterminism).
#[test]
fn reference_docs_are_deterministic() {
    for (name, doc) in reference_docs() {
        assert_eq!(render_doc(&doc), render_doc(&doc), "{name} nondeterministic");
    }
}

// ---------------------------------------------------------------------------
// Capability router + the byte-identical Line helper
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// AMENDMENT A6 — the element bracket, produced from a DOCUMENT
// ---------------------------------------------------------------------------

/// A masked rect: own opacity 0.5, standard opacity mask (clip, not inverted),
/// mask artwork a white rect. Built here rather than in a shared fixture so the
/// numbers the assertions below name are visible beside them.
fn masked_rect(clip: bool, invert: bool) -> Element {
    use crate::geometry::element::Mask;
    let mut r = rect(10.0, 10.0, 40.0, 40.0, fill(Color::rgb(0.9, 0.2, 0.2)), None);
    if let Element::Rect(e) = &mut r {
        e.common.opacity = 0.5;
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(rect(20.0, 20.0, 20.0, 20.0, fill(Color::WHITE), None)),
            clip,
            invert,
            disabled: false,
            linked: true,
            unlink_transform: None,
        }));
    }
    r
}

fn ops(elem: &Element, incoming: f64) -> Vec<Command> {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, elem, incoming);
    rec.commands().to_vec()
}

/// ⛔ THE BRACKET, ASSERTED FROM THE CONTRACT — not captured from HEAD.
///
/// A6 §3.2 fixes the shape; §6.2 fixes the alpha law. Both are asserted here on
/// an op list produced by a real document element, which is what §6.2's
/// scene-level golden could not have: a PRODUCER.
#[test]
fn a6_masked_element_emits_the_bracket() {
    use crate::painter::Mask as PMask;
    let got = ops(&masked_rect(true, false), 1.0);

    // 1. THE GRAMMAR. Exactly one isolated layer, exactly one mask bracket
    //    inside it, and NOTHING between pop_mask_layer and pop_isolated_layer.
    assert!(matches!(got.first(), Some(Command::PushIsolatedLayer { .. })),
            "the bracket must OPEN the emission, got {:?}", got.first());
    assert!(matches!(got.last(), Some(Command::PopIsolatedLayer)),
            "the bracket must CLOSE the emission, got {:?}", got.last());
    let n = got.len();
    assert!(matches!(got[n - 2], Command::PopMaskLayer),
            "nothing may paint between pop_mask_layer and pop_isolated_layer (§3.2)");

    // 2. THE ALPHA LAW (§6.2, defect D-α). The element's own opacity rides the
    //    LAYER and is spent ONCE; the body must NOT carry it as well.
    match &got[0] {
        Command::PushIsolatedLayer { alpha, .. } =>
            assert_eq!(*alpha, 0.5, "the layer carries the element's OWN opacity"),
        c => panic!("expected PushIsolatedLayer, got {c:?}"),
    }
    let body: Vec<_> = got.iter()
        .filter(|c| matches!(c, Command::FillRect { .. }))
        .collect();
    assert_eq!(body.len(), 2, "one body fill + one mask-artwork fill");
    match body[0] {
        Command::FillRect { paint_alpha, .. } => assert_eq!(
            *paint_alpha, 1.0,
            "D-α: the body paints at the INCOMING alpha (1.0 here). 0.25 would \
             be the squared defect; 0.5 would be own-opacity applied twice."),
        c => panic!("expected FillRect, got {c:?}"),
    }
    // 3. The mask artwork is itself isolated at alpha context 1.0 (§3.2).
    match body[1] {
        Command::FillRect { paint_alpha, .. } =>
            assert_eq!(*paint_alpha, 1.0, "the mask bracket is isolated at 1.0"),
        c => panic!("expected FillRect, got {c:?}"),
    }
    // 4. THE LAW, from the ONE truth table: (clip, !invert) -> LuminanceClipIn.
    let law = got.iter().find_map(|c| match c {
        Command::PushMaskLayer { mask } => Some(*mask),
        _ => None,
    });
    assert_eq!(law, Some(PMask::LuminanceClipIn));
}

/// ⛔ THE INCOMING ALPHA IS DISCRIMINATING, and 0.5/0.5 is NOT — the squared
/// defect and the correct law both give 0.25 there, which is the same trap
/// `render.rs`'s own D-α test documents. So this drives 1.0 × 0.5 and 0.25 × 0.5.
#[test]
fn a6_masked_body_carries_ancestors_and_the_layer_carries_own_opacity() {
    for incoming in [1.0_f64, 0.25, 0.8] {
        let got = ops(&masked_rect(true, false), incoming);
        let layer = got.iter().find_map(|c| match c {
            Command::PushIsolatedLayer { alpha, .. } => Some(*alpha),
            _ => None,
        }).expect("a layer");
        let first_fill = got.iter().find_map(|c| match c {
            Command::FillRect { paint_alpha, .. } => Some(*paint_alpha),
            _ => None,
        }).expect("a body fill");
        assert_eq!(layer, 0.5, "own opacity, never the ancestors");
        assert_eq!(first_fill, incoming, "ancestors, never the own opacity");
        // The net the artist sees: each factor exactly ONCE.
        assert_eq!(layer * first_fill, 0.5 * incoming);

        // ⛔ AND THE MASK ARTWORK STAYS AT 1.0 **AT A NON-UNIT INCOMING**. The
        // first version of this suite asserted the artwork's alpha only at
        // incoming = 1.0, where "1.0" and "incoming" are the same number — so a
        // mutant that fed the ancestors into the mask bracket SURVIVED. The
        // mask bracket is isolated (§3.2); ancestor alpha must not reach it, and
        // that is only visible where the two values differ.
        let artwork = got.iter().filter_map(|c| match c {
            Command::FillRect { paint_alpha, .. } => Some(*paint_alpha),
            _ => None,
        }).nth(1).expect("the mask artwork fill");
        assert_eq!(artwork, 1.0,
                   "the mask bracket is isolated at alpha 1.0, whatever the \
                    ancestors carry (incoming={incoming})");
    }
}

/// The reveal law needs a bbox, and a backend never computes bounds (§3.3) —
/// so the producer must pass the MASK SUBTREE's bounds. The artwork here is a
/// 20×20 rect at (20, 20).
#[test]
fn a6_reveal_law_carries_the_mask_subtree_bbox() {
    use crate::painter::Mask as PMask;
    let got = ops(&masked_rect(false, false), 1.0);
    let law = got.iter().find_map(|c| match c {
        Command::PushMaskLayer { mask } => Some(*mask),
        _ => None,
    }).expect("a mask layer");
    match law {
        PMask::AlphaRevealOutsideBbox { bbox } => {
            assert_eq!((bbox.x, bbox.y, bbox.w, bbox.h), (20.0, 20.0, 20.0, 20.0),
                       "the bbox is the MASK SUBTREE's bounds, computed here");
        }
        other => panic!("(clip:false, invert:false) lowers to reveal, got {other:?}"),
    }
}

/// The reveal law's bbox is `bounds(mask_xf · subtree)` (A6 §3.3), and the
/// subtree's OWN transform is part of the subtree: the artwork is painted
/// through it. Here the subtree is a group (the root `make_mask` builds)
/// wearing a quarter turn, `matrix(0, 1, -1, 0, 40, 20)`, around a 20x10 rect
/// at its origin: stored (0, 0, 20, 10), painted at (30, 20)-(40, 40). The body
/// carries no transform and the mask is linked, so `mask_xf` is absent and the
/// box is the painted one. Before row 521 the producer boxed the stored
/// (0, 0, 20, 10), so the reveal law erased the body where no mask was drawn.
#[test]
fn a6_reveal_law_boxes_the_mask_subtree_through_its_own_transform() {
    use crate::geometry::element::{GroupElem, Mask, Transform};
    use crate::painter::Mask as PMask;
    let turn = Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 40.0, f: 20.0 };
    let mut body = rect(10.0, 10.0, 40.0, 40.0, fill(Color::rgb(0.9, 0.2, 0.2)), None);
    if let Element::Rect(e) = &mut body {
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(Element::Group(GroupElem {
                children: vec![Rc::new(rect(0.0, 0.0, 20.0, 10.0, fill(Color::WHITE), None))],
                common: CommonProps { transform: Some(turn), ..CommonProps::default() },
                ..GroupElem::default()
            })),
            clip: false, invert: false, disabled: false, linked: true, unlink_transform: None,
        }));
    }
    let got = ops(&body, 1.0);
    // The control: the artwork IS painted through the turn, so the box below
    // is about where the mask is drawn, not a convention.
    assert!(got.iter().any(|c| matches!(c, Command::PushState { transform } if *transform == turn)),
            "the mask artwork is painted through the subtree's own transform, got {got:?}");
    let law = got.iter().find_map(|c| match c {
        Command::PushMaskLayer { mask } => Some(*mask),
        _ => None,
    }).expect("a mask layer");
    match law {
        PMask::AlphaRevealOutsideBbox { bbox } => {
            assert_eq!((bbox.x, bbox.y, bbox.w, bbox.h), (30.0, 20.0, 10.0, 20.0),
                       "the bbox is where the mask subtree is PAINTED");
        }
        other => panic!("(clip:false, invert:false) lowers to reveal, got {other:?}"),
    }
}

/// The composite's ORDER: the same turned group root under a linked mask on a
/// body translated by (5, 7), so `mask_xf` is that translate. The subtree is
/// painted through its own turn FIRST, then the mask's translate: stored
/// (0, 0, 20, 10) -> turned (30, 20, 10, 20) -> (35, 27, 10, 20). The other
/// order (translate, then turn) would give (23, 25, 10, 20).
#[test]
fn a6_reveal_law_turns_the_subtree_before_the_masks_transform() {
    use crate::geometry::element::{GroupElem, Mask, Transform};
    use crate::painter::Mask as PMask;
    let turn = Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 40.0, f: 20.0 };
    let mut body = rect(10.0, 10.0, 40.0, 40.0, fill(Color::rgb(0.9, 0.2, 0.2)), None);
    if let Element::Rect(e) = &mut body {
        e.common.transform = Some(Transform::translate(5.0, 7.0));
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(Element::Group(GroupElem {
                children: vec![Rc::new(rect(0.0, 0.0, 20.0, 10.0, fill(Color::WHITE), None))],
                common: CommonProps { transform: Some(turn), ..CommonProps::default() },
                ..GroupElem::default()
            })),
            clip: false, invert: false, disabled: false, linked: true, unlink_transform: None,
        }));
    }
    let got = ops(&body, 1.0);
    let law = got.iter().find_map(|c| match c {
        Command::PushMaskLayer { mask } => Some(*mask),
        _ => None,
    }).expect("a mask layer");
    match law {
        PMask::AlphaRevealOutsideBbox { bbox } => {
            assert_eq!((bbox.x, bbox.y, bbox.w, bbox.h), (35.0, 27.0, 10.0, 20.0),
                       "the subtree's own turn first, then the mask's translate");
        }
        other => panic!("(clip:false, invert:false) lowers to reveal, got {other:?}"),
    }
}

/// `(clip:false, invert:true)` COLLAPSES onto `(true, true)` — A6 §4 says so and
/// the truth table implements it. Pinned through the PRODUCER, not just the table.
#[test]
fn a6_invert_collapses_through_the_producer() {
    use crate::painter::Mask as PMask;
    for clip in [true, false] {
        let got = ops(&masked_rect(clip, true), 1.0);
        let law = got.iter().find_map(|c| match c {
            Command::PushMaskLayer { mask } => Some(*mask),
            _ => None,
        });
        assert_eq!(law, Some(PMask::AlphaClipOut),
                   "invert lowers to AlphaClipOut whatever `clip` says (clip={clip})");
    }
}

/// A DISABLED mask is not a mask: the element renders as if none were attached,
/// and no bracket is emitted at all. Legacy agrees (`mask_plan` returns None).
#[test]
fn a6_disabled_mask_emits_no_bracket() {
    let mut e = masked_rect(true, false);
    if let Element::Rect(r) = &mut e {
        r.common.mask.as_mut().unwrap().disabled = true;
    }
    let got = ops(&e, 1.0);
    assert!(!got.iter().any(|c| matches!(c, Command::PushIsolatedLayer { .. })),
            "a disabled mask must not open a layer, got {got:?}");
    // ...and the body then carries its OWN opacity again, the ordinary fold.
    match got.first() {
        Some(Command::FillRect { paint_alpha, .. }) => assert_eq!(*paint_alpha, 0.5),
        c => panic!("expected a bare body fill, got {c:?}"),
    }
}

/// ⛔ AND IT STILL DOES, WITH A PRODUCER SITTING RIGHT THERE. The bracket tests
/// above prove `emit_element` emits A6's element bracket for this same shape —
/// but `Canvas2dPainter::push_mask_layer` is `unimplemented!()`, so routing
/// production at it would panic. The producer and the routing are two steps and
/// this is the pin that keeps them apart until the PH4 backend lands.
#[test]
fn masked_element_needs_legacy() {
    use crate::geometry::element::Mask;
    let mut r = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    assert!(!element_needs_legacy(&r, Caps::NONE), "plain rect converts on any backend");
    if let Element::Rect(e) = &mut r {
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
            clip: false,
            invert: false,
            disabled: false,
            linked: true,
            unlink_transform: None,
        }));
    }
    assert!(
        element_needs_legacy(&r, Caps::NONE),
        "a masked element stays legacy on a backend that can do neither half -- \
         Direct2D's answer today"
    );
    assert!(
        !element_needs_legacy(&r, Caps::NONE
            .with(Capability::IsolatedLayers)
            .with(Capability::MaskLayers)),
        "a masked element CONVERTS on a backend that executes both halves -- \
         Canvas2D's answer since #55"
    );
}

/// ⭐ THE ARM #56 BOUGHT, AND IT COULD NOT HAVE BEEN WRITTEN BEFORE IT.
///
/// LAYERS BUT NO MASKS is a real backend state, not a hypothetical: it is
/// exactly what `Canvas2dPainter` held from #47 until #55, and it is the state
/// `Direct2DPainter` will pass through if it implements layers before masks —
/// the natural order, since the layer target is the surface a mask eats into.
///
/// Such a backend must stay LEGACY for a masked element: the element bracket
/// needs both halves, and A6 §3.2 makes a mask bracket legal only inside an
/// isolated layer. Until `a6_layer_no_mask.json` landed, no fixture separated
/// the two capabilities, so this state was not expressible in any query derived
/// from the corpus — the query would have said "the A6 bracket" as one unit and
/// this test would have been a lie dressed as a pin.
#[test]
fn a_backend_with_layers_but_no_masks_keeps_a_masked_element_on_legacy() {
    use crate::geometry::element::Mask;
    let mut r = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    if let Element::Rect(e) = &mut r {
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
            clip: false, invert: false, disabled: false, linked: true, unlink_transform: None,
        }));
    }
    let layers_only = Caps::NONE.with(Capability::IsolatedLayers);
    assert!(
        element_needs_legacy(&r, layers_only),
        "half the bracket is not the bracket -- routing here would open a layer \
         and then panic in push_mask_layer"
    );
    // ...and the converse, so this is not just "everything is legacy": the SAME
    // element converts the moment the other half arrives. One variable.
    assert!(!element_needs_legacy(&r, layers_only.with(Capability::MaskLayers)));

    // 📌 THE OTHER HALF OF THE CONJUNCTION, AND ITS STATUS SAID PLAINLY. Masks
    // WITHOUT layers is a legal `Caps` value and the router must handle it, but
    // NO fixture can reach it and no backend can hold it: A6 §3.2 makes a mask
    // bracket legal only inside an isolated layer, which
    // `capability::tests::no_scene_carries_a_mask_outside_an_isolated_layer`
    // asserts over the whole corpus. So this arm is DEFENSIVE, not observed —
    // it is here so the `&&` is driven from both sides rather than half-tested,
    // and it is labelled rather than counted as evidence.
    assert!(
        element_needs_legacy(&r, Caps::NONE.with(Capability::MaskLayers)),
        "masks without layers is not the bracket either"
    );
}

/// A DISABLED mask is not an active one, on ANY backend: the element renders as
/// if none were attached, which is what the legacy `mask_plan` says too.
/// Capability-independent, and asserted at both poles so a future "caps unlock
/// everything" reading cannot take hold.
#[test]
fn a_disabled_mask_is_not_a_capability_question() {
    use crate::geometry::element::Mask;
    let mut r = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    if let Element::Rect(e) = &mut r {
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
            clip: false, invert: false, disabled: true, linked: true, unlink_transform: None,
        }));
    }
    assert!(!element_needs_legacy(&r, Caps::NONE));
    assert!(!element_needs_legacy(&r, all_caps()));
}

#[test]
fn groups_and_shapes_do_not_need_legacy() {
    // Sanity: nested groups and plain shapes route through the seam.
    for (_name, doc) in reference_docs() {
        for e in &doc {
            assert!(!element_needs_legacy(e, Caps::NONE.with(Capability::IsolatedLayers)),
                    "reference-doc element should convert on any backend with a layer to fade it on");
        }
    }
}

/// The convertible-line Painter op is byte-stable: recording the same line's
/// `stroke_path` yields the committed golden `ref_line_convert.json`. This is
/// the PH3 gate — it locks the exact Painter op the production `render.rs` Line
/// arm emits (with `paint_alpha = base_alpha * stroke_op`; here base_alpha 1.0).
#[test]
fn convertible_line_op_matches_golden() {
    let json = render_line_convert();
    let golden = std::fs::read_to_string(golden_path("ref_line_convert"))
        .unwrap_or_else(|_| panic!("missing ref_line_convert golden; run regenerate_reference_goldens"));
    assert_eq!(json.trim(), golden.trim(), "converted line op diverged from golden");
}

// ---------------------------------------------------------------------------
// PH2 — the multi-paint production conversion (per-kind convert goldens +
// capability-exclusion negatives). Each convert golden records exactly the
// Painter ops the production `render.rs` arm emits for a fixed convertible
// element, locking the display-list-equivalent op sequence (contract R4).
// ---------------------------------------------------------------------------

fn freeform_grad() -> Box<Gradient> {
    Box::new(Gradient { gtype: GradientType::Freeform, ..Gradient::default() })
}

fn anchor_dash(width: f64) -> Stroke {
    let mut s = stroke(Color::BLACK, width);
    s.dash_pattern[0] = 6.0;
    s.dash_pattern[1] = 3.0;
    s.dash_len = 2;
    s.dash_align_anchors = true;
    s
}

/// What is painted for one shape, canonically. Shared by the gate test and the
/// regenerator.
fn record_shape(shape: &Element, base_alpha: f64) -> String {
    let mut rec = RecordingPainter::new();
    emit_shape(&mut rec, shape, base_alpha);
    let mut json = rec.to_canonical_json();
    json.push('\n');
    json
}

/// The reference shapes: `(golden name, the shape, base_alpha)`.
fn convert_cases() -> Vec<(&'static str, Element, f64)> {
    vec![
        ("ref_rect_convert", rect_case(), 0.9),
        ("ref_rect_gradstroke_convert", rect_gradstroke_case(), 1.0),
        ("ref_circle_convert", circle_case(), 0.8),
        ("ref_ellipse_convert", ellipse_case(), 1.0),
        ("ref_polyline_convert", polyline_case(), 0.75),
        ("ref_polygon_convert", polygon_case(), 0.6),
        ("ref_path_convert", path_case(), 0.85),
    ]
}

fn path_case() -> Element {
    // A two-subpath EvenOdd path (boolean-op output) with a fill and a solid
    // center stroke — locks the A3 winding riding fill_path.
    let e = PathElem {
        d: vec![
            PathCommand::MoveTo { x: 20.0, y: 200.0 },
            PathCommand::CurveTo { x1: 60.0, y1: 120.0, x2: 140.0, y2: 280.0, x: 180.0, y: 200.0 },
            PathCommand::ClosePath,
            PathCommand::MoveTo { x: 60.0, y: 200.0 },
            PathCommand::LineTo { x: 140.0, y: 200.0 },
            PathCommand::LineTo { x: 100.0, y: 170.0 },
            PathCommand::ClosePath,
        ],
        fill: fill(Color::rgb(0.2, 0.6, 0.3)),
        stroke: Some(stroke(Color::BLACK, 2.0)),
        fill_rule: FillRule::EvenOdd,
        common: common(),
        ..PathElem::default()
    };
    Element::Path(e)
}

fn rect_gradstroke_case() -> Element {
    // A wide gradient STROKE must resolve its gradient on the geometry bbox
    // the legacy Rect arm passes; a stroke-inflated bbox (±10 here) would
    // shift the recorded gradient endpoints and diverge from this golden.
    let e = RectElem {
        x: 15.0, y: 25.0, width: 120.0, height: 70.0, rx: 0.0, ry: 0.0,
        fill: fill(Color::rgb(0.9, 0.9, 0.2)),
        stroke: Some(stroke(Color::BLACK, 20.0)),
        common: common(),
        fill_gradient: None,
        stroke_gradient: Some(linear_grad(0.0)),
    };
    Element::Rect(e)
}

fn polygon_case() -> Element {
    let e = PolygonElem {
        points: vec![(40.0, 180.0), (100.0, 180.0), (80.0, 240.0), (50.0, 230.0)],
        fill: fill_op(Color::rgb(0.2, 0.6, 0.3), 0.9),
        stroke: Some(stroke(Color::BLACK, 2.0)),
        common: common(), fill_gradient: None, stroke_gradient: None,
    };
    Element::Polygon(e)
}

fn polyline_case() -> Element {
    let e = PolylineElem {
        points: vec![(20.0, 200.0), (60.0, 150.0), (110.0, 210.0), (160.0, 160.0)],
        fill: None,
        stroke: Some(stroke(Color::rgb(0.8, 0.4, 0.0), 2.5)),
        common: common(), fill_gradient: None, stroke_gradient: None,
    };
    Element::Polyline(e)
}

fn ellipse_case() -> Element {
    let e = EllipseElem {
        cx: 120.0, cy: 80.0, rx: 60.0, ry: 35.0,
        fill: fill(Color::rgb(0.2, 0.4, 0.8)),
        stroke: Some(stroke(Color::rgb(0.1, 0.1, 0.1), 1.5)),
        common: common(), fill_gradient: None, stroke_gradient: None,
    };
    Element::Ellipse(e)
}

fn circle_case() -> Element {
    let e = EllipseElem {
        cx: 90.0, cy: 70.0, rx: 45.0, ry: 45.0,
        fill: fill_op(Color::rgb(0.9, 0.3, 0.2), 0.7),
        stroke: Some(stroke(Color::BLACK, 2.5)),
        common: common(), fill_gradient: None, stroke_gradient: None,
    };
    Element::Ellipse(e)
}

fn rect_case() -> Element {
    let e = RectElem {
        x: 15.0, y: 25.0, width: 120.0, height: 70.0, rx: 10.0, ry: 6.0,
        fill: fill_op(Color::rgb(0.2, 0.5, 0.8), 0.85),
        stroke: Some(stroke(Color::rgb(0.1, 0.1, 0.1), 3.0)),
        common: common(), fill_gradient: None, stroke_gradient: None,
    };
    Element::Rect(e)
}

/// Every convert case serializes to exactly its committed golden.
#[test]
fn convert_ops_match_goldens() {
    for (name, sp, alpha) in convert_cases() {
        let json = record_shape(&sp, alpha);
        let golden = std::fs::read_to_string(golden_path(name))
            .unwrap_or_else(|_| panic!("missing golden {name}; run regenerate_reference_goldens"));
        assert_eq!(json.trim(), golden.trim(), "convert case {name} diverged from its golden");
    }
}

fn plain_ellipse_elem() -> EllipseElem {
    EllipseElem {
        cx: 120.0, cy: 80.0, rx: 60.0, ry: 35.0,
        fill: fill(Color::rgb(0.2, 0.4, 0.8)),
        stroke: Some(stroke(Color::BLACK, 2.0)),
        common: common(), fill_gradient: None, stroke_gradient: None,
    }
}

/// The commands painted for one shape.
fn painted(shape: Element) -> Vec<Command> {
    let mut rec = RecordingPainter::new();
    emit_shape(&mut rec, &shape, 1.0);
    rec.commands().to_vec()
}

fn a_path(fill_rule: FillRule, stroke: Option<Stroke>) -> PathElem {
    let corner = |x, y| PathCommand::LineTo { x, y };
    PathElem {
        d: vec![PathCommand::MoveTo { x: 20.0, y: 20.0 }, corner(120.0, 20.0), corner(120.0, 100.0), PathCommand::ClosePath],
        fill: fill(Color::rgb(0.2, 0.6, 0.3)), stroke, fill_rule, common: common(), ..PathElem::default()
    }
}

/// A stroke on the inside: the shape's own region, then the line twice as wide.
/// The region is the one its fill rule says, or a hole would be inside.
#[test]
fn a_stroke_on_the_inside_is_clipped_to_what_is_filled() {
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let cmds = painted(Element::Path(PathElem { fill: None, ..a_path(rule, Some(stroke_aligned(Color::BLACK, 3.0, StrokeAlign::Inside))) }));
        match &cmds[..] {
            [Command::PushState { .. }, Command::Clip { winding, .. }, Command::StrokePath { stroke, .. }, Command::PopState] => {
                assert_eq!(*winding, rule);
                assert_eq!(stroke.width, 6.0);
            }
            other => panic!("{other:?}"),
        }
    }
}

/// The fill rule goes with the fill whatever it is painted with, and whatever
/// draws the stroke over it.
#[test]
fn a_fill_keeps_its_rule() {
    let widths = vec![StrokeWidthPoint { t: 0.0, width_left: 1.0, width_right: 1.0 }, StrokeWidthPoint { t: 1.0, width_left: 3.0, width_right: 3.0 }];
    let mut arrowed = stroke(Color::BLACK, 2.0);
    arrowed.end_arrow = Arrowhead::SimpleArrow;
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        for e in [
            a_path(rule, None),
            PathElem { fill_gradient: Some(linear_grad(45.0)), ..a_path(rule, Some(stroke(Color::BLACK, 2.0))) },
            PathElem { width_points: widths.clone(), ..a_path(rule, Some(stroke(Color::BLACK, 2.0))) },
            PathElem { stroke_brush: Some("nowhere/none".into()), ..a_path(rule, Some(anchor_dash(2.0))) },
            a_path(rule, Some(arrowed)),
        ] {
            let gradient = e.fill_gradient.is_some();
            match &painted(Element::Path(e))[0] {
                Command::FillPath { winding, brush, .. } => {
                    assert_eq!(*winding, rule);
                    assert_eq!(matches!(brush, crate::painter::Brush::Linear(_)), gradient, "{brush:?}");
                }
                other => panic!("{other:?}"),
            }
        }
    }
}

/// A freeform gradient is not drawn yet: the shape is in the colour under it.
#[test]
fn a_freeform_gradient_shows_the_colour_under_it() {
    let shape = Element::Path(PathElem { fill_gradient: Some(freeform_grad()), ..a_path(FillRule::NonZero, None) });
    assert!(!element_needs_legacy(&shape, Caps::NONE));
    assert!(matches!(&painted(shape)[..], [Command::FillPath { brush: crate::painter::Brush::Solid(c), .. }] if *c == Color::rgb(0.2, 0.6, 0.3)));
}

// ═══════════════════════════════════════════════════════════════════════════
// ⚖️ THE ROUTER FLIP (council 08/29, row (e) = option (b)) — and the
// BEHAVIOUR CHANGE it carries, stated here rather than slipped past a reader.
// ═══════════════════════════════════════════════════════════════════════════

/// Every capability answered YES — the shape of a backend that can do the whole
/// A6 bracket. Written from `Capability::ALL`, so a capability added later is
/// included here without anyone remembering to.
fn all_caps() -> Caps {
    Capability::ALL.into_iter().fold(Caps::NONE, Caps::with)
}

/// A backend that executes everything EXCEPT what the A6 bracket needs.
///
/// ⛔ IT IS A DELEGATING WRAPPER, NOT A STUB, AND THAT IS THE POINT. It records
/// through a real `RecordingPainter`, so "nothing was emitted" is a measurement
/// of the emit path rather than of a painter that drops calls. Only `supports`
/// differs — ONE VARIABLE against the same test run through the recorder
/// itself, which is what makes the difference attributable to the answer.
struct MaskBlind(RecordingPainter);

impl crate::painter::Painter for MaskBlind {
    fn supports(&self, _c: Capability) -> bool { false }
    fn fill_path(&mut self, p: &[PathCommand], w: FillRule, b: &crate::painter::Brush, a: f64) {
        self.0.fill_path(p, w, b, a)
    }
    fn stroke_path(&mut self, p: &[PathCommand], b: &crate::painter::Brush,
                   s: &crate::painter::StrokeStyle, a: f64) {
        self.0.stroke_path(p, b, s, a)
    }
    fn fill_rect(&mut self, r: crate::painter::Rect, b: &crate::painter::Brush, a: f64) {
        self.0.fill_rect(r, b, a)
    }
    fn stroke_rect(&mut self, r: crate::painter::Rect, b: &crate::painter::Brush,
                   s: &crate::painter::StrokeStyle, a: f64) {
        self.0.stroke_rect(r, b, s, a)
    }
    fn fill_ellipse_arc(&mut self, e: &crate::painter::EllipseArc, w: FillRule,
                        b: &crate::painter::Brush, a: f64) {
        self.0.fill_ellipse_arc(e, w, b, a)
    }
    fn stroke_ellipse_arc(&mut self, e: &crate::painter::EllipseArc, b: &crate::painter::Brush,
                          s: &crate::painter::StrokeStyle,
                          al: crate::painter::StrokeAlign, a: f64) {
        self.0.stroke_ellipse_arc(e, b, s, al, a)
    }
    fn clip(&mut self, p: &[PathCommand], w: FillRule) { self.0.clip(p, w) }
    fn push_state(&mut self, t: Transform) { self.0.push_state(t) }
    fn pop_state(&mut self) { self.0.pop_state() }
    fn push_group(&mut self, a: f64, b: crate::painter::BlendMode) { self.0.push_group(a, b) }
    fn pop_group(&mut self) { self.0.pop_group() }
    fn push_mask_layer(&mut self, m: crate::painter::Mask) { self.0.push_mask_layer(m) }
    fn pop_mask_layer(&mut self) { self.0.pop_mask_layer() }
    fn push_isolated_layer(&mut self, a: f64, b: crate::painter::BlendMode) {
        self.0.push_isolated_layer(a, b)
    }
    fn pop_isolated_layer(&mut self) { self.0.pop_isolated_layer() }
    fn push_knockout_layer(&mut self) { self.0.push_knockout_layer() }
    fn push_knockout_shape(&mut self) { self.0.push_knockout_shape() }
    fn pop_knockout_shape(&mut self) { self.0.pop_knockout_shape() }
    fn pop_knockout_layer(&mut self) { self.0.pop_knockout_layer() }
    fn draw_text_run(&mut self, r: &crate::painter::TextRun, b: &crate::painter::Brush, a: f64) {
        self.0.draw_text_run(r, b, a)
    }
}

/// A 0.5-alpha group holding a 0.5-opacity MASKED rect — A6 §6.2's shape, the
/// one where HEAD and the contract disagree.
fn group_with_a_masked_child() -> Element {
    use crate::geometry::element::Mask;
    let mut child = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    if let Element::Rect(e) = &mut child {
        e.common.opacity = 0.5;
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
            clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
        }));
    }
    Element::Group(GroupElem {
        children: vec![Rc::new(child)],
        common: common_alpha(0.5),
        isolated_blending: false,
        knockout_group: false,
    })
}

/// ⛔ THE FLIP ITSELF, AND IT IS A RATIFIED BEHAVIOUR CHANGE — A6 §6.2.
///
/// Before this commit the router asked only about the ELEMENT, so a masked
/// child of a group was skipped by every backend, forever, including the one
/// that has executed both halves since #55. It now asks the BACKEND, and a
/// mask-capable backend emits the element bracket.
///
/// ⚠️ WHAT THIS TEST OBSERVES is the SHAPE of the emission and the alpha each
/// op carries — the layer takes the element's own opacity, the body paints at
/// the ancestor product. That is the contract, and it is what belongs here.
///
/// ⛔ WHAT IT DOES NOT OBSERVE, corrected 2026-08-30. This comment used to end
/// "HEAD's legacy path gives `own²` with the ancestors DISCARDED … so a
/// 0.5-opacity element in a 0.5-alpha group came out at 0.25". That was D-α,
/// and it had been repaired in `canvas/render.rs` five days before this test
/// was written (`c59e5349`). Worse, the example it named
/// gives 0.25 under the defect AND under the law — the commit that fixed D-α
/// says so in as many words — so the witness could not have separated them.
/// ⇒ **A DISPLAY-LIST TEST CANNOT SEE THE LEGACY PATH AT ALL**, and a claim
/// about what the other path does had no business being asserted from here.
/// The real difference is which factor is ISOLATED, it needs a body that
/// overlaps itself to show up, and it is measured where it can be:
/// `canvas::render::ph4_conversion_tests`, in a browser, both paths, both
/// directions.
#[test]
fn a_mask_capable_backend_now_emits_the_bracket_for_a_masked_group_child() {
    let g = group_with_a_masked_child();
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &g, 1.0);
    let json = rec.to_canonical_json();
    assert!(json.contains("push_isolated_layer"),
            "the mask-capable backend must now receive the A6 bracket:\n{json}");
    assert!(json.contains("push_mask_layer"), "…including the mask half:\n{json}");

    // ⛔ AND THE ALPHA LAW IS VISIBLE IN IT, because "the bracket was emitted"
    // is not the same claim as "each factor applied once". The layer carries the
    // element's own 0.5; the body paints at the ANCESTOR product (0.5), not at
    // 0.25. HEAD's `own²` would have put 0.25 on the body and nothing on the
    // ancestors.
    let ops: serde_json::Value = serde_json::from_str(&json).expect("canonical JSON");
    let ops = ops.as_array().expect("an array of commands");
    let alpha_of = |cmd: &str| -> f64 {
        ops.iter()
            .find(|o| o["cmd"] == cmd)
            .unwrap_or_else(|| panic!("no {cmd} in:\n{json}"))["alpha"]
            .as_f64()
            .unwrap_or_else(|| panic!("{cmd} carries no alpha"))
    };
    // The LAYER carries the element's own 0.5, spent once at the composite.
    assert_eq!(alpha_of("push_isolated_layer"), 0.5, "the layer carries own opacity");
    // The BODY paints at the ANCESTOR product (the group's 0.5) — NOT at
    // own × ancestors, and NOT at own². HEAD gives 0.25 here and discards the
    // group entirely; that difference IS the ratified §6.2 behaviour change.
    assert_eq!(alpha_of("fill_rect"), 0.5,
               "the body paints at the ancestor product; 0.25 would be HEAD's \
                own-squared, the law this bracket replaces:\n{json}");
    // The mask artwork is itself isolated: fresh surface, alpha context 1.0.
    let mask_art = ops.iter().skip_while(|o| o["cmd"] != "push_mask_layer")
        .find(|o| o["cmd"] == "fill_rect")
        .expect("mask artwork");
    assert_eq!(mask_art["alpha"].as_f64(), Some(1.0),
               "the mask bracket is isolated at alpha 1.0 (A6 §3.2)");
}

/// ...and the SAME document through a backend that answers NO emits NOTHING for
/// that child — it stays legacy, exactly as Direct2D will.
///
/// ONE VARIABLE. The two arms differ only in the `supports` answer: same
/// element, same emit path, same recorder underneath. Differing outputs prove
/// an arm CAN fire; holding everything else fixed is what makes the difference
/// attributable to the query rather than to the two arms being two programs.
#[test]
fn a_backend_that_answers_no_still_gets_nothing_for_a_masked_child() {
    let g = group_with_a_masked_child();
    let mut blind = MaskBlind(RecordingPainter::new());
    emit_element(&mut blind, &g, 1.0);
    let json = blind.0.to_canonical_json();
    assert!(!json.contains("push_mask_layer"),
            "a backend without masks must not be handed a mask bracket -- \
             push_mask_layer is `unimplemented!()` there:\n{json}");
    assert!(!json.contains("push_isolated_layer"),
            "…nor half of one:\n{json}");
    assert!(!json.contains("fill_rect"),
            "the masked child paints nothing on a legacy-routed backend, as it \
             did before this commit:\n{json}");
}

/// ⛔ AND THE PRECONDITION IS ENFORCED ONE FRAME IN, NOT ONLY AT THE GROUP LOOP.
///
/// The test above enters through a GROUP, so what protects the backend there is
/// the child-loop's router call. A caller reaching `emit_element` DIRECTLY with
/// a masked element used to be told "assumes `!element_needs_legacy`" in a doc
/// comment — a duty dischargeable only while the answer was constant. It is not
/// constant any more, so the check moved into the function. Without this arm the
/// enforcement inside `emit_element` would be uncovered, and an uncovered guard
/// is indistinguishable from an absent one.
#[test]
fn emit_element_refuses_to_hand_the_bracket_to_a_backend_that_answers_no() {
    use crate::geometry::element::Mask;
    let mut child = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    if let Element::Rect(e) = &mut child {
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
            clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
        }));
    }
    let mut blind = MaskBlind(RecordingPainter::new());
    emit_element(&mut blind, &child, 1.0);
    let emitted: serde_json::Value =
        serde_json::from_str(&blind.0.to_canonical_json()).expect("canonical JSON");
    assert_eq!(emitted.as_array().map(Vec::len), Some(0),
               "a direct call must emit NOTHING rather than a bracket the \
                backend cannot execute, got {emitted}");

    // One variable: the same element, the same call, a backend that says yes.
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &child, 1.0);
    assert!(rec.to_canonical_json().contains("push_mask_layer"),
            "…and the arm must be able to differ, or it proves nothing");
}

/// ⛔ THE RESPONSIBILITY THAT MOVED MUST STILL BE DISCHARGED, AND BY THE NEW
/// OWNER. The group-children loop used to filter legacy-only children itself;
/// that filter is gone, because `emit_element` now asks the router for every
/// element. This is the arm that proves the filtering did not go with it — a
/// CAPABILITY-INDEPENDENT legacy child (a text no painter draws) inside a group must still paint nothing,
/// while its plain sibling paints.
///
/// Without this, moving the check would have been verified only for masks, and
/// the other clauses of the router would have been silently unguarded inside
/// groups — the half of a change that nobody looks at.
#[test]
fn a_legacy_only_child_paints_nothing_even_though_the_loop_no_longer_filters() {
    let g = Element::Group(GroupElem {
        children: vec![
            Rc::new(super::unpaintable_text()),
            Rc::new(rect(50.0, 50.0, 4.0, 4.0, fill(Color::BLACK), None)),
        ],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    });

    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &g, 1.0);
    let json = rec.to_canonical_json();
    let ops: serde_json::Value = serde_json::from_str(&json).expect("canonical JSON");
    let fills: Vec<_> = ops.as_array().unwrap().iter()
        .filter(|o| o["cmd"] == "fill_rect").collect();
    assert_eq!(fills.len(), 1,
               "exactly the non-legacy sibling paints -- the legacy-only \
                child must be routed away by `emit_element` now that the loop \
                does not:\n{json}");
    assert_eq!(fills[0]["rect"]["x"].as_f64(), Some(50.0),
               "…and it is the SIBLING that survived, not the other child");
}

/// ⭐ THE ROUTING END OF CONDITION (i), AND IT DESCRIBES A REAL BACKEND.
///
/// `Caps` with layers + masks but NOT the blend is exactly what Direct2D
/// answers once its A6 ops land: it opens isolated layers and mask brackets,
/// and it has no effect graph for the 15 non-Normal modes. A masked element
/// carrying `multiply` must therefore STAY LEGACY there — because
/// `emit_masked_element` puts the element's own mode on the layer, and a
/// backend that opens the layer without reading its blend would DISCARD the
/// multiply with nothing reporting it.
///
/// ⛔ The point is that the two capabilities do not absorb each other. The SAME
/// element converts the moment the blend answer arrives, and a Normal-mode
/// sibling converts without it — one variable each way, so this cannot pass by
/// refusing everything.
#[test]
fn a_masked_element_with_a_non_normal_blend_needs_the_effect_graph_too() {
    use crate::geometry::element::Mask;
    use crate::painter::BlendMode;

    let masked = |mode: BlendMode| {
        let mut r = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
        if let Element::Rect(e) = &mut r {
            e.common.mode = mode;
            e.common.mask = Some(Box::new(Mask {
                subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
                clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
            }));
        }
        r
    };

    // Direct2D's answer once (a) lands: the bracket, but no effect graph.
    let bracket_no_blend = Caps::NONE
        .with(Capability::IsolatedLayers)
        .with(Capability::MaskLayers);

    assert!(
        element_needs_legacy(&masked(BlendMode::Multiply), bracket_no_blend),
        "a multiply-blended masked element must NOT be routed at a backend with \
         no effect graph -- the layer would open and the multiply would vanish"
    );
    assert!(
        !element_needs_legacy(&masked(BlendMode::Normal), bracket_no_blend),
        "…while a Normal-mode masked element converts there, or the blend \
         requirement has welded itself to the bracket and every mask is legacy"
    );
    assert!(
        !element_needs_legacy(&masked(BlendMode::Multiply), all_caps()),
        "…and the SAME multiply element converts once the blend answer arrives"
    );
}

// ---------------------------------------------------------------------------
// PH4 PRODUCTION ROUTING — the router is SHALLOW, and production is where that
// becomes content loss
// ---------------------------------------------------------------------------

/// A masked GROUP whose body subtree holds one convertible child and one
/// legacy-only child. The group itself carries nothing legacy — which is the
/// whole point.
fn masked_group_with_a_legacy_child() -> Element {
    use crate::geometry::element::Mask;
    let mut g = GroupElem {
        children: vec![
            Rc::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None)),
            Rc::new(super::unpaintable_text()),
        ],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    };
    g.common.mask = Some(Box::new(Mask {
        subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
        clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
    }));
    Element::Group(g)
}

/// A masked rect whose MASK ARTWORK is legacy-only. The body is ordinary.
fn masked_rect_with_a_legacy_mask() -> Element {
    use crate::geometry::element::Mask;
    let mut r = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    if let Element::Rect(e) = &mut r {
        e.common.mask = Some(Box::new(Mask {
            subtree: Box::new(super::unpaintable_text()),
            clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
        }));
    }
    r
}

/// ⛔ THE HAZARD, MEASURED RATHER THAN ASSERTED FROM READING.
///
/// [`element_needs_legacy`] answers about ONE NODE. That is correct for the
/// reference renderer, whose corpora are PH1-expressible by construction, and
/// it is the reason the guard below has to exist for production: a document is
/// not a corpus. This test drives the bracket at a document the shallow router
/// says yes to and counts what reaches the painter.
///
/// It asserts the LOSS deliberately. A guard whose hazard is only described in
/// prose is indistinguishable from one guarding nothing; this is the arm that
/// makes [`subtree_needs_legacy`]'s red legible if someone ever deletes it.
#[test]
fn the_shallow_router_says_yes_to_a_masked_group_that_would_lose_a_child() {
    let g = masked_group_with_a_legacy_child();

    // 1. The shallow router — the one the REFERENCE renderer asks — says convert.
    assert!(!element_needs_legacy(&g, all_caps()),
            "the node itself carries nothing legacy; that is why the shallow \
             answer cannot be the production answer");

    // 2. …and the emission drops the legacy child ENTIRELY. The GROUP has two
    //    children; the BODY span (everything before `PushMaskLayer`) carries
    //    exactly one paint. That gap of one IS the loss, and nothing in the op
    //    stream marks it.
    assert_eq!(g.children().map(<[_]>::len), Some(2), "the document has two body children");
    let got = ops(&g, 1.0);
    let body_paints = got
        .iter()
        .take_while(|c| !matches!(c, Command::PushMaskLayer { .. }))
        .filter(|c| matches!(c, Command::FillRect { .. }))
        .count();
    assert_eq!(body_paints, 1,
               "two body children, one paint: the legacy-only child is gone and \
                the bracket closed over the hole:\n{got:#?}");
}

/// THE GUARD. Production must ask about the WHOLE subtree, both halves.
#[test]
fn production_routing_refuses_a_masked_element_whose_body_subtree_needs_legacy() {
    let g = masked_group_with_a_legacy_child();
    assert!(subtree_needs_legacy(&g, all_caps()),
            "a masked element with a legacy-only DESCENDANT must stay legacy in \
             production, or that descendant is silently dropped");
}

/// ⛔ THE WORSE ARM, AND IT IS A DIFFERENT FAILURE, NOT A BIGGER ONE.
///
/// A dropped body child loses that child. A dropped MASK ARTWORK loses the
/// WHOLE ELEMENT: `LuminanceClipIn` is `α_S ← α_S · M`, and artwork that paints
/// nothing gives `M = 0` everywhere. The element disappears rather than
/// degrades — so the mask subtree needs the same check, and it needs its own
/// arm because a guard that walked only the body would pass every assertion
/// above.
#[test]
fn production_routing_refuses_a_masked_element_whose_mask_subtree_needs_legacy() {
    let r = masked_rect_with_a_legacy_mask();
    assert!(!element_needs_legacy(&r, all_caps()),
            "the shallow router does not look inside the mask either");
    assert!(subtree_needs_legacy(&r, all_caps()),
            "legacy-only MASK ARTWORK must keep the element on legacy; \
             empty artwork means M = 0 and the element vanishes");
}

/// THE POSITIVE CONTROL. A guard that only ever refuses converts nothing and
/// cannot be told from a `return true`.
#[test]
fn production_routing_accepts_a_fully_convertible_masked_element() {
    assert!(!subtree_needs_legacy(&masked_rect(true, false), all_caps()),
            "a masked element whose body AND mask are PH1-expressible must \
             convert, or the production router is a constant");
    // …and the backend answer still governs, deep or not.
    assert!(subtree_needs_legacy(&masked_rect(true, false), Caps::NONE),
            "the capability question survives the deep walk");
}

/// A live copy has no children, and draws what its original draws: what the
/// original needs, a copy of it needs, masked by one or masking with one.
#[test]
fn a_live_copy_needs_the_painter_its_original_needs() {
    let refused = |id: &str| {
        let mut text = super::unpaintable_text();
        text.common_mut().id = Some(id.into());
        text
    };
    let copy_of = |id: &str| Element::Live(LiveVariant::Reference(ReferenceElem::new(ElementRef(id.into()), common())));
    let holding = |child: Element| Element::Group(crate::geometry::element::GroupElem {
        children: vec![Rc::new(child)], common: common(), isolated_blending: false, knockout_group: false });
    let mut plain = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    plain.common_mut().id = Some("plain".into());
    let mut chain = copy_of("refused");
    chain.common_mut().id = Some("chain".into());
    let mut itself = holding(copy_of("itself"));
    itself.common_mut().id = Some("itself".into());
    let mut index = IdIndex::new();
    for e in [refused("refused"), plain, chain, itself] {
        index = index.insert(e.common().id.clone().unwrap(), Rc::new(e));
    }
    let _originals = install_paint_context(index);

    assert!(!subtree_needs_legacy(&copy_of("plain"), all_caps()), "the control");
    assert!(!subtree_needs_legacy(&copy_of("nobody"), all_caps()), "a copy of nothing draws nothing");
    assert!(!subtree_needs_legacy(&copy_of("itself"), all_caps()), "and one that draws itself ends");
    assert!(subtree_needs_legacy(&copy_of("refused"), all_caps()));
    assert!(subtree_needs_legacy(&copy_of("chain"), all_caps()), "a copy of a copy");
    assert!(subtree_needs_legacy(&holding(copy_of("refused")), all_caps()), "one in a group");
    let scaled = |child: Element| Element::Live(LiveVariant::Transformed(
        crate::geometry::live::TransformedElem::new(Rc::new(child), crate::geometry::element::Transform::scale(2.0, 1.0), false)));
    assert!(subtree_needs_legacy(&scaled(copy_of("refused")), all_caps()), "and one under a scale");
    assert!(!subtree_needs_legacy(&scaled(copy_of("plain")), all_caps()));
    let mut masked = masked_rect(true, false);
    masked.common_mut().mask.as_mut().unwrap().subtree = Box::new(copy_of("refused"));
    assert!(subtree_needs_legacy(&masked, all_caps()), "one that is the mask");
}

/// The deep walk must not change the answer for anything WITHOUT a mask — it is
/// the masked path's guard, not a second router.
#[test]
fn the_deep_walk_agrees_with_the_shallow_one_on_the_reference_docs() {
    for (name, doc) in reference_docs() {
        for e in &doc {
            assert_eq!(subtree_needs_legacy(e, all_caps()), element_needs_legacy(e, all_caps()),
                       "{name}: the deep walk must not reclassify an unmasked \
                        reference element");
        }
    }
}

/// ⭐ OUTLINE MODE CONVERTS NOW — and this arm is the RETIREMENT of its opposite.
///
/// It used to read `outline_visibility_needs_legacy_on_every_backend`, with this
/// stated ground: *"there is no such lowering on the seam — so a converted
/// outline element would render its NORMAL paints, which is a wrong picture
/// rather than a missing one."*
///
/// ⛔ THE GROUND IS GONE, NOT MERELY INCONVENIENT. `emit_outline_body` is that
/// lowering (node 2, ported from `render.rs::apply_outline_style`), so the
/// premise the old assertion rested on is false. A clause kept past its reason
/// is one nothing drives, and a test that pins it turns a stale rule into a
/// requirement.
///
/// What replaces it is the same question asked of the NEW behaviour: does a
/// masked subtree with an outlined descendant still render CORRECTLY, rather
/// than merely render?
#[test]
fn an_outline_element_converts_and_an_outlined_descendant_no_longer_forces_legacy() {
    use crate::geometry::element::Visibility;
    let mut r = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    r.common_mut().visibility = Visibility::Outline;
    assert!(!element_needs_legacy(&r, all_caps()),
            "the seam has an outline lowering now");
    assert!(!subtree_needs_legacy(&r, all_caps()));

    // The descendant case the old arm was really about: an outline child inside
    // a masked group. It used to force the whole bracket to legacy because the
    // child would have been painted with its NORMAL fill. Now it is outlined.
    let mut child = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    child.common_mut().visibility = Visibility::Outline;
    let mut g = GroupElem {
        children: vec![Rc::new(child)],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    };
    g.common.mask = Some(Box::new(crate::geometry::element::Mask {
        subtree: Box::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
        clip: true, invert: false, disabled: false, linked: true, unlink_transform: None,
    }));
    let g = Element::Group(g);
    assert!(!subtree_needs_legacy(&g, all_caps()),
            "an outlined descendant is now lowerable, so it must not force legacy");

    // ⛔ AND IT MUST ACTUALLY DRAW AS AN OUTLINE UNDER THE BRACKET, which is the
    // half "it converts" does not prove. `subtree_needs_legacy` returning false
    // only says the walk will not bail; if the child then painted its black
    // FILL we would have traded a missing picture for a wrong one -- exactly the
    // trade the old arm existed to prevent.
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &g, 1.0);
    let cmds = rec.commands();
    let body_fills = cmds.iter()
        .take_while(|c| !matches!(c, Command::PushMaskLayer { .. }))
        .filter(|c| matches!(c, Command::FillRect { .. } | Command::FillPath { .. }))
        .count();
    assert_eq!(body_fills, 0,
               "the outlined child must not fill inside the bracket: {cmds:?}");

    // ⭐ AND THE MASK ARTWORK MUST STILL FILL. It is COVERAGE, not picture: an
    // outline applied to it would replace the shape that defines the mask with a
    // hairline tracing its silhouette -- a different mask, not a differently
    // drawn one. This arm is why `emit_masked_element` passes `Preview` for the
    // subtree rather than the element's own visibility.
    let mask_fills = cmds.iter()
        .skip_while(|c| !matches!(c, Command::PushMaskLayer { .. }))
        .filter(|c| matches!(c, Command::FillRect { .. } | Command::FillPath { .. }))
        .count();
    assert!(mask_fills >= 1,
            "the mask subtree must still paint its coverage: {cmds:?}");

    // THE CONTROL: the same shapes at normal visibility convert and DO fill.
    let mut plain = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    plain.common_mut().visibility = Visibility::Preview;
    assert!(!element_needs_legacy(&plain, all_caps()));
    let mut rec2 = RecordingPainter::new();
    emit_element(&mut rec2, &plain, 1.0);
    assert_eq!(fills(&rec2.commands()), 1,
               "…or the outline arms above pass because NOTHING ever fills");
}

// ---------------------------------------------------------------------------
// NODE 2 — THE OUTLINE DELTA, ported from `canvas::render` (never the reverse)
// ---------------------------------------------------------------------------
//
// `render.rs`'s `apply_outline_style` is the whole lowering: no fill, a BLACK
// 1px butt/miter stroke with no dash and miter limit 10, at the element's
// inherited alpha. Its `draw_element_scaled` computes
// `effective = min(ancestor_vis, elem.visibility())`, so outline is INHERITED —
// which is exactly the state `emit_element` could not see, and exactly why
// `draw_masked_element_through_the_seam`'s condition 1 refuses to convert
// anything whose `ancestor_vis` is not `Preview`.

use super::emit_element_with_vis;
use crate::geometry::element::Visibility;
use crate::painter::{Brush, StrokeStyle};

/// The stroke `apply_outline_style` installs, as this seam expresses it.
fn outline_style_of(cmds: &[Command]) -> Vec<(&Brush, &StrokeStyle, f64)> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::StrokePath { brush, stroke, paint_alpha, .. }
            | Command::StrokeRect { brush, stroke, paint_alpha, .. } => {
                Some((brush, stroke, *paint_alpha))
            }
            _ => None,
        })
        .collect()
}

fn fills(cmds: &[Command]) -> usize {
    cmds.iter()
        .filter(|c| matches!(c,
            Command::FillPath { .. } | Command::FillRect { .. } | Command::FillEllipseArc { .. }))
        .count()
}

fn outline_rect() -> Element {
    let mut e = rect(10.0, 20.0, 100.0, 60.0,
                     fill(Color::rgb(0.2, 0.4, 0.8)),
                     Some(stroke(Color::rgb(1.0, 0.0, 0.0), 7.0)));
    e.common_mut().visibility = Visibility::Outline;
    e
}

/// ⛔ OUTLINE REPLACES BOTH PAINTS, IT DOES NOT ADD ONE. The element below has a
/// blue fill AND a fat red stroke; outline mode must emit NEITHER, and exactly
/// one black hairline in their place.
#[test]
fn an_outline_element_strokes_a_black_hairline_and_does_not_fill() {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &outline_rect(), 1.0);
    let cmds = rec.commands();

    assert_eq!(fills(&cmds), 0,
               "outline mode replaces the fill with `transparent`; it must not paint one");

    let strokes = outline_style_of(&cmds);
    assert_eq!(strokes.len(), 1, "exactly one stroke, got {}", strokes.len());
    let (brush, style, alpha) = strokes[0];
    assert_eq!(*brush, Brush::Solid(Color::rgb(0.0, 0.0, 0.0)),
               "render.rs sets stroke_style_str('rgb(0,0,0)')");
    assert_eq!(style.width, 1.0, "set_line_width(1.0)");
    assert!(style.dash.is_empty(), "set_line_dash([]) -- the element's dash is DROPPED");
    assert_eq!(alpha, 1.0, "outline carries no stroke opacity of its own");
}

/// A stroke of width 0 paints no line (CANVAS.md). The browser takes no 0 for
/// a line's width, so a stroke that was sent with it showed 1 pt wide (bug 36).
#[test]
fn a_stroke_of_no_width_paints_no_line() {
    let red = fill(Color::rgb(1.0, 0.0, 0.0));
    let strokes = |cmds: &[Command]| cmds.iter()
        .filter(|c| matches!(c, Command::StrokePath { .. } | Command::StrokeRect { .. } | Command::StrokeEllipseArc { .. })).count();
    for width in [0.0, 2.0] {
        for align in [StrokeAlign::Center, StrokeAlign::Inside, StrokeAlign::Outside] {
            for dashed in [false, true] {
                let mut s = Stroke::new(Color::BLACK, width);
                s.align = align;
                s.end_arrow = Arrowhead::from_str("open_arrow");
                if dashed { (s.dash_pattern[0], s.dash_pattern[1], s.dash_len) = (4.0, 2.0, 2); }
                let line = vec![PathCommand::MoveTo { x: 0.0, y: 0.0 }, PathCommand::LineTo { x: 90.0, y: 40.0 }];
                let path = PathElem { d: line, stroke: Some(s), fill: red, ..Default::default() };
                let ellipse = EllipseElem { cx: 9.0, cy: 9.0, rx: 9.0, ry: 5.0, stroke: Some(s), fill: red,
                                            common: common(), fill_gradient: None, stroke_gradient: None };
                for e in [rect(0.0, 0.0, 9.0, 9.0, red, Some(s)), Element::Ellipse(ellipse), Element::Path(path)] {
                    let mut rec = RecordingPainter::new();
                    emit_element(&mut rec, &e, 1.0);
                    assert_eq!(strokes(rec.commands()) > 0, width > 0.0, "{width} {align:?} {dashed} {e:?}");
                }
            }
        }
    }
}

/// ⭐ THE INHERITED HALF, AND IT IS THE REASON THIS NEEDED A NEW ENTRY POINT.
/// `render.rs` takes `min(ancestor_vis, own)`, so a group in outline mode drags
/// every descendant into it — including children whose own visibility is
/// `Preview`. An `emit_element` that only reads the element in its hand cannot
/// express that, which is what production's condition 1 refuses over.
#[test]
fn outline_is_inherited_by_children_that_are_themselves_preview() {
    let child = rect(0.0, 0.0, 10.0, 10.0, fill(Color::rgb(1.0, 0.0, 0.0)), None);
    assert_eq!(child.visibility(), Visibility::Preview, "the child is NOT outline itself");

    let mut g = GroupElem {
        children: vec![Rc::new(child)],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    };
    g.common.visibility = Visibility::Outline;

    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Group(g), 1.0);
    let cmds = rec.commands();

    assert_eq!(fills(&cmds), 0, "the child's fill must be suppressed by the ANCESTOR's mode");
    assert_eq!(outline_style_of(&cmds).len(), 1, "and it must be outlined instead");
}

/// The other direction: a `Preview` ancestor does not un-outline a child that
/// asked for it. `min` is not "the ancestor wins".
#[test]
fn a_preview_ancestor_does_not_cancel_a_childs_own_outline() {
    let g = GroupElem {
        children: vec![Rc::new(outline_rect())],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    };
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Group(g), 1.0);
    assert_eq!(fills(&rec.commands()), 0, "the child chose outline; the group does not veto it");
}

/// ⛔ AND AN INVISIBLE CAP STILL STOPS EVERYTHING. `Invisible` orders BELOW
/// `Outline`, so an invisible ancestor must not be turned into an outlined one
/// by the new inheritance -- the failure would be a document that draws its
/// hidden layers as wireframe.
#[test]
fn an_invisible_ancestor_still_paints_nothing() {
    let mut rec = RecordingPainter::new();
    emit_element_with_vis(&mut rec, &outline_rect(), 1.0, Visibility::Invisible);
    assert!(rec.commands().is_empty(),
            "an invisible cap outranks outline: {:?}", rec.commands());
}

/// The router must stop sending outline elements to legacy -- otherwise the
/// lowering above is dead code that no production path can reach.
#[test]
fn the_router_no_longer_routes_outline_to_legacy() {
    let caps = Caps::NONE
        .with(Capability::IsolatedLayers)
        .with(Capability::MaskLayers);
    assert!(!element_needs_legacy(&outline_rect(), caps),
            "outline is lowered on the seam now; routing it to legacy would \
             leave the lowering unreachable");
}

/// ⛔ THE ALPHA STILL RIDES. Outline drops the element's own fill/stroke
/// opacities, but NOT the inherited paint alpha -- `render.rs` uses
/// `base_alpha * stroke_op` with `stroke_op = 1.0`, and `base_alpha` still
/// carries every ancestor's opacity.
#[test]
fn outline_rides_the_inherited_alpha_but_drops_the_elements_own_paint_opacities() {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &outline_rect(), 0.5);
    let strokes = outline_style_of(&rec.commands());
    assert_eq!(strokes.len(), 1);
    assert_eq!(strokes[0].2, 0.5, "the incoming alpha must survive outline mode");
}

// ---------------------------------------------------------------------------
// ROW CV — LIVE ELEMENTS THROUGH THE ROUTER
// ---------------------------------------------------------------------------
//
// ⭐ THE RULING (helm, 2026-09-01 17:24:10): a Live element off the web IS ITS
// EVALUATED OUTPUT THROUGH THE CORE'S OWN CONTRACT — the four `evaluate_with`
// arms `canvas::render` already takes per variant — drawn through the Painter
// as geometry. NEVER a baked snapshot, NEVER a native-specific generator, and a
// generator that cannot complete yields EMPTY (LIVE_ELEMENTS.md §2's uniform
// failure rule).
//
// ⛔ THE ARM THAT ALREADY LOOKED RIGHT WAS RIGHT FOR THE WRONG REASON.
// `emit_element_body`'s `Element::Live(_) => {}` painted nothing before this
// row too — not because the element evaluated to nothing, but because Live was
// unimplemented and the router kept it away. An empty result and an absent
// implementation are indistinguishable from the outside, which is why the
// dangling-reference test below is not redundant with the arm existing: it is
// the only one that can tell them apart.

use crate::document::id_index::{install_paint_context, IdIndex};
use crate::geometry::live::{
    CompoundOperation, CompoundShape, ElementRef, LiveVariant, ReferenceElem,
};

/// A compound shape with its own paint, as an `Element`.
fn live_union(operands: Vec<Element>, f: Option<Fill>, s: Option<Stroke>) -> Element {
    Element::Live(LiveVariant::CompoundShape(CompoundShape {
        operation: CompoundOperation::Union,
        operands: operands.into_iter().map(Rc::new).collect(),
        fill: f,
        stroke: s,
        common: common(),
    }))
}

/// Two overlapping rects — a union with ONE ring and a shape neither operand
/// has, so a lowering that painted an operand instead of the evaluated output
/// would be visible in the vertex list rather than only in the paint.
fn overlapping_operands() -> Vec<Element> {
    vec![
        rect(0.0, 0.0, 100.0, 100.0, fill(Color::rgb(1.0, 1.0, 0.0)), None),
        rect(50.0, 50.0, 100.0, 100.0, fill(Color::rgb(0.0, 1.0, 1.0)), None),
    ]
}

fn fill_paths(cmds: &[Command]) -> Vec<(&Vec<PathCommand>, &Brush, f64)> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::FillPath { path, brush, paint_alpha, .. } => Some((path, brush, *paint_alpha)),
            _ => None,
        })
        .collect()
}

fn stroke_paths(cmds: &[Command]) -> Vec<(&Vec<PathCommand>, &Brush, &StrokeStyle, f64)> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::StrokePath { path, brush, stroke, paint_alpha } => {
                Some((path, brush, stroke, *paint_alpha))
            }
            _ => None,
        })
        .collect()
}

/// The router must stop sending live geometry to legacy — otherwise the
/// lowering below is unreachable and the Windows app, whose ONLY renderer is
/// `emit_element`, keeps refusing every document that carries one.
///
/// ⚠️ AND TEXT MUST STAY. The clause being edited names three kinds in one
/// `matches!`; deleting the whole clause would silently put `Text` and
/// `TextPath` on a seam that has no shaping vocabulary for them (PH3, not this
/// row). Both halves are asserted so the edit cannot be wider than the ruling.
#[test]
fn the_router_no_longer_routes_live_to_legacy_and_text_still_is() {
    let caps = Caps::NONE
        .with(Capability::IsolatedLayers)
        .with(Capability::MaskLayers);
    let live = live_union(overlapping_operands(), fill(Color::rgb(1.0, 0.0, 0.0)), None);
    assert!(
        !element_needs_legacy(&live, caps),
        "live geometry is lowered on the seam now; routing it to legacy would \
         leave the lowering unreachable and the native walk blind"
    );
    // ⭐ AND THE TEXT CLAUSE HAS NARROWED AGAIN — row DA, 2026-09-01. This arm
    // used to assert that ALL text stayed legacy, with the message "the clause
    // must narrow, not vanish". DA is that narrowing: FLAT AND FEATURE-FREE text
    // converts; everything else still does not. The arm keeps its intent by
    // asserting BOTH SIDES of the new boundary rather than one side of the old.
    let flat = Element::Text(crate::geometry::element::TextElem::from_string(
        // POINT text (no box): a 10 x 12 box made this area text, which since
        // node 25 lowers only through the layout, where a real measurer exists.
        1.0, 2.0, "hi", "Arial", 12.0, "normal", "normal", "none", 0.0, 0.0, None, None,
        common(),
    ));
    assert!(
        !element_needs_legacy(&flat, caps),
        "flat, feature-free text lowers on the seam now (row DA); routing it to \
         legacy would leave the lowering unreachable and the Windows app blind \
         to every plain <text> in the corpus"
    );

    // ⛔ "none" IS THE ABSENT VALUE FOR DECORATION, and this element proves the
    // arm above is not passing by accident: `from_string` is handed "none",
    // which a naive `!is_empty()` reads as "has a decoration" -- the bug that
    // kept all four DA documents refusing on the first cut.
    let mut underlined = match flat.clone() {
        Element::Text(t) => t,
        _ => unreachable!(),
    };
    underlined.text_decoration = "underline".into();
    // In a box, as this arm always was: since node 20 an underlined POINT text
    // lowers where a real measurer exists, and since 2026-10-20 decorated AREA
    // text does too (the 10-20 sitting, finding 10: what the per-line draw lacks takes the shared plan (`takes_the_runs`)). The clause narrowed again; what still refuses is
    // what the plan cannot read.
    (underlined.width, underlined.height) = (10.0, 12.0);
    let has_real = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some();
    assert_eq!(
        element_needs_legacy(&Element::Text(underlined), caps),
        !has_real,
        "decorated AREA text takes the plan where a real measurer exists"
    );

    let _ = flat;
    // POINT text: tracked AREA text stays legacy (it wraps by widths the
    // spacing changes; `unreadable_or_anchored_tracking_stays_legacy`).
    let mut tracked = flat_text(12.0);
    tracked.letter_spacing = "0.025em".into();
    // ⭐ NODE 15 (jas section 397) NARROWS IT AGAIN: flat text with a tracking
    // the legacy renderer can read lowers, its spacing carried on the run.
    assert!(
        !element_needs_legacy(&Element::Text(tracked), caps),
        "flat tracked text lowers on the seam now (node 15); routing it to legacy \
         leaves the native walk refusing the whole document"
    );
}

/// POINT text (no wrap box): `from_string`'s width and height of 0.
fn flat_text(size: f64) -> crate::geometry::element::TextElem {
    let mut t = crate::geometry::element::TextElem::from_string(
        1.0, 2.0, "Hello", "Arial", size, "normal", "normal", "none", 0.0, 0.0, None, None,
        common(),
    );
    t.fill = fill(Color::BLACK);
    t
}

/// The letter spacing of each recorded FastRun, in order.
fn run_spacings(cmds: &[Command]) -> Vec<f64> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::DrawTextRun {
                run: crate::painter::TextRun::FastRun { letter_spacing, .. }, ..
            } => Some(*letter_spacing),
            _ => None,
        })
        .collect()
}

/// ⭐ NODE 15: the run carries the legacy renderer's spacing, not 0.0. The
/// legacy renderer (`canvas/render.rs`) sets the canvas `letterSpacing` to
/// `(tracking + kerning) em-thousandths × font size / 1000` px; `0.1em` at 20
/// is 2.0 per glyph.
#[test]
fn flat_tracked_text_carries_its_spacing_on_the_run() {
    let mut t = flat_text(20.0);
    t.letter_spacing = "0.1em".into();
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    let got = run_spacings(rec.commands());
    assert_eq!(got.len(), 1, "one run: {:?}", rec.commands());
    assert!((got[0] - 2.0).abs() < 1e-9, "0.1em at size 20 is 2.0 per glyph, got {}", got[0]);
}

/// ⛔ THE FLAT RUN'S BASELINE IS `y + 0.8 x size`, as the legacy renderer's
/// (`canvas/render.rs`: `let baseline = e.y + e.font_size * 0.8`) and the
/// segmented lowering's are: `TextElem.y` is the TOP of the box (SVG import
/// subtracts the 0.8-em ascent). Drawing at `y` put every flat text one ascent
/// high -- on `text_basic.svg`, above the canvas top -- which is why the WinUI
/// certificate of a tracking change read the same frame as before it.
#[test]
fn a_flat_run_sits_on_the_baseline_not_the_box_top() {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(flat_text(20.0)), 1.0);
    let ys: Vec<f64> = rec.commands().iter().filter_map(|c| match c {
        Command::DrawTextRun { run: crate::painter::TextRun::FastRun { y, .. }, .. } => Some(*y),
        _ => None,
    }).collect();
    assert_eq!(ys.len(), 1);
    assert!((ys[0] - (2.0 + 0.8 * 20.0)).abs() < 1e-9, "baseline = y + 0.8 x size = 18, got {}", ys[0]);
}

/// Numeric kerning folds into the same uniform advance, as the legacy renderer
/// folds it (Canvas 2D has no per-pair kerning): they open together because
/// they are one number.
#[test]
fn numeric_kerning_folds_into_the_same_spacing() {
    let mut t = flat_text(20.0);
    t.letter_spacing = "0.1em".into();
    t.kerning = "0.025em".into();
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    let got = run_spacings(rec.commands());
    assert!((got[0] - 2.5).abs() < 1e-9, "(100 + 25)/1000 em at 20 is 2.5, got {got:?}");
}

/// CONTROL: untracked flat text still draws with no spacing.
#[test]
fn untracked_flat_text_still_draws_with_no_spacing() {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(flat_text(20.0)), 1.0);
    assert_eq!(run_spacings(rec.commands()), vec![0.0]);
}

/// ⛔ A SCALE OR ROTATION THE WALK DOES NOT DRAW IS REFUSED, NEVER DROPPED
/// (STATUS-flask section 411). The legacy renderer wraps the draw in
/// `scale(h, v)` and rotates each glyph; the seam lowered the element and
/// IGNORED the fields, so on WinUI a 150% horizontal scale drew unscaled and
/// the frame after the commit equalled the frame before it. Until a lowering
/// carries them, a value that transforms keeps the element on legacy (an honest
/// DOCUMENT INCOMPLETE); the identity values (100, 100, 0) and absent ones lower.
#[test]
fn a_text_scale_or_rotation_the_walk_does_not_draw_stays_legacy() {
    let legacy = |f: &dyn Fn(&mut crate::geometry::element::TextElem)| {
        let mut t = flat_text(20.0);
        f(&mut t);
        crate::painter::element_render::text_needs_legacy(&t)
    };
    // ⭐ NODE 19 (jas section 414) LOWERS THE FLAT CASE: a readable scale on
    // flat text draws through a transform frame now. An unreadable value still
    // refuses, and the identity and absent values lower as before.
    assert!(!legacy(&|t| t.horizontal_scale = "150".into()), "a 150% horizontal scale on flat text lowers (node 19)");
    assert!(!legacy(&|t| t.vertical_scale = "50".into()), "a 50% vertical scale on flat text lowers (node 19)");
    assert!(legacy(&|t| t.horizontal_scale = "wide".into()), "an unreadable scale stays legacy");
    assert!(legacy(&|t| t.rotate = "x".into()), "an unreadable rotation stays legacy");
    assert!(!legacy(&|t| { t.horizontal_scale = "100".into(); t.vertical_scale = "100".into(); t.rotate = "0".into(); }),
            "CONTROL: the identity values draw nothing different and lower");
    assert!(!legacy(&|_| {}), "CONTROL: absent values lower");
}

/// ⭐ NODE 19: a flat text's scale is the legacy frame, `translate(x, y) ·
/// scale(h, v) · translate(-x, -y)` around the box's top-left
/// (`canvas/render.rs`), pushed around the run and popped after it.
#[test]
fn a_flat_text_scale_draws_inside_the_legacy_scale_frame() {
    let mut t = flat_text(20.0);
    t.horizontal_scale = "150".into();
    t.vertical_scale = "50".into();
    let (x, y) = (t.x, t.y);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    let cmds = rec.commands();
    let push = cmds.iter().position(|c| matches!(c, Command::PushState { .. })).expect("a scale frame is pushed");
    let run = cmds.iter().position(|c| matches!(c, Command::DrawTextRun { .. })).expect("the run is drawn");
    let pop = cmds.iter().rposition(|c| matches!(c, Command::PopState)).expect("the frame is popped");
    assert!(push < run && run < pop, "push, run, pop in that order: {cmds:?}");
    match &cmds[push] {
        Command::PushState { transform: tr } => {
            assert!((tr.a - 1.5).abs() < 1e-9 && (tr.d - 0.5).abs() < 1e-9, "scale (1.5, 0.5): {tr:?}");
            assert!(tr.b.abs() < 1e-9 && tr.c.abs() < 1e-9, "no shear: {tr:?}");
            assert!((tr.e - (x - 1.5 * x)).abs() < 1e-9 && (tr.f - (y - 0.5 * y)).abs() < 1e-9,
                    "about the box top-left ({x}, {y}): {tr:?}");
        }
        _ => unreachable!(),
    }
}

/// CONTROL: unscaled flat text pushes no frame at all.
#[test]
fn an_unscaled_flat_text_pushes_no_frame() {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(flat_text(20.0)), 1.0);
    assert!(!rec.commands().iter().any(|c| matches!(c, Command::PushState { .. })), "{:?}", rec.commands());
}

/// A Windows window is blank while its document holds one text the walk refuses, so
/// the walk refuses only what does not read: every look of the Character panel is
/// drawn beside every other, on a line, in a frame, in ranges and along a path, and
/// so is a range moved along or with a transform of its own. The page's measurer
/// stands in for Direct2D's, so that any machine can ask.
#[test]
fn no_look_beside_another_refuses_a_text() {
    use crate::geometry::element::{TextElem, TextPathElem};
    use crate::text_measure::{on_a_page, page_measurer};
    type Look = fn(&mut TextElem);
    let looks: [(&str, Look); 12] = [
        ("underlined", |t| t.text_decoration = "underline".into()), ("spaced", |t| t.letter_spacing = "0.1em".into()),
        ("kerned", |t| t.kerning = "0.05em".into()), ("turned", |t| t.rotate = "30".into()),
        ("widened", |t| t.horizontal_scale = "150".into()), ("heightened", |t| t.vertical_scale = "150".into()),
        ("anchored", |t| t.text_anchor = "middle".into()), ("raised", |t| t.baseline_shift = "super".into()),
        ("in capitals", |t| t.text_transform = "uppercase".into()), ("leaded", |t| t.line_height = "30pt".into()),
        ("a range moved along", |t| t.tspans.last_mut().unwrap().dx = Some(0.5)),
        ("a range transformed", |t| t.tspans.last_mut().unwrap().transform = Some(Transform { a: 2.0, ..Transform::IDENTITY })),
    ];
    let unread: [(&str, Look); 5] = [
        ("spacing", |t| t.letter_spacing = "wide".into()), ("kerning", |t| t.kerning = "tight".into()), ("a turn", |t| t.rotate = "tilt".into()),
        ("a scale", |t| t.horizontal_scale = "wide".into()), ("a raise", |t| t.baseline_shift = "high".into()),
    ];
    let Element::Text(styled) = segmented(vec![tspan("Hello ", None, None), tspan("world", Some("bold"), None)]) else { unreachable!() };
    let framed = |t: &TextElem| TextElem { width: 60.0, height: 90.0, ..t.clone() };
    let plain = flat_text(20.0);
    let on_path = |t: &TextElem| {
        let Element::TextPath(p) = text_path(flat_path(400.0), t.tspans.clone()) else { unreachable!() };
        Element::TextPath(TextPathElem {
            text_decoration: t.text_decoration.clone(), letter_spacing: t.letter_spacing.clone(), kerning: t.kerning.clone(), rotate: t.rotate.clone(),
            horizontal_scale: t.horizontal_scale.clone(), baseline_shift: t.baseline_shift.clone(), text_transform: t.text_transform.clone(), ..p })
    };
    on_a_page(page_measurer, || for (kind, text) in [("plain", plain.clone()), ("styled", styled.clone()), ("framed", framed(&plain)), ("styled, framed", framed(&styled))] {
        for (a, first) in looks {
            for (b, second) in looks {
                let mut t = text.clone();
                first(&mut t);
                second(&mut t);
                assert!(!element_needs_legacy(&Element::Text(t.clone()), all_caps()), "{kind}: {a}, {b}");
                assert!(!element_needs_legacy(&on_path(&t), all_caps()), "on a path: {a}, {b}");
            }
        }
        for (name, set) in unread {
            let mut t = text.clone();
            set(&mut t);
            assert!(element_needs_legacy(&Element::Text(t.clone()), all_caps()), "{kind}: {name} that does not read");
            assert!(!element_needs_legacy(&on_path(&t), all_caps()), "on a path {name} that does not read is none");
        }
    });
    // And what there is nothing to measure with is refused, if a width places it.
    if crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_none() {
        assert!(!element_needs_legacy(&Element::Text(plain.clone()), all_caps()), "one plain run is placed by nothing");
        let anchored = TextElem { text_anchor: "end".into(), ..plain.clone() };
        for t in [Element::Text(styled), Element::Text(framed(&plain)), Element::Text(anchored), on_path(&plain)] {
            assert!(element_needs_legacy(&t, all_caps()), "{t:?}");
        }
    }
    let tspans = plain.tspans.clone();
    assert!(element_needs_legacy(&text_path(vec![], tspans), all_caps()), "a path with no length has no place for a letter");
}

/// ⭐ NODE 19: per-glyph rotation, as legacy draws it -- one run per glyph, each
/// in its own `translate(cx, baseline) · rotate(θ)` frame, the pen advancing by
/// the glyph's measured width. Gated on the backend that has a real measurer.
#[test]
fn a_flat_text_rotation_draws_one_rotated_frame_per_glyph() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut t = flat_text(20.0);
    t.rotate = "90".into();
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    let cmds = rec.commands();
    let runs: Vec<&str> = cmds.iter().filter_map(|c| match c {
        Command::DrawTextRun { run: crate::painter::TextRun::FastRun { text, .. }, .. } => Some(text.as_str()),
        _ => None,
    }).collect();
    assert_eq!(runs, vec!["H", "e", "l", "l", "o"], "one run per glyph: {cmds:?}");
    let frames: Vec<&crate::painter::Transform> = cmds.iter().filter_map(|c| match c {
        Command::PushState { transform } => Some(transform),
        _ => None,
    }).collect();
    assert_eq!(frames.len(), 5, "one frame per glyph");
    for f in &frames {
        assert!((f.a - 0.0).abs() < 1e-9 && (f.b - 1.0).abs() < 1e-9, "rotate 90: {f:?}");
        assert!((f.f - (2.0 + 0.8 * 20.0)).abs() < 1e-9, "each glyph sits on the baseline: {f:?}");
    }
    assert!(frames.windows(2).all(|w| w[1].e > w[0].e), "the pen advances left to right");
})
}

/// The stroked decoration lines a recording holds, as `(y, x0, x1, width)`.
fn decoration_lines(cmds: &[Command]) -> Vec<(f64, f64, f64, f64)> {
    cmds.iter().filter_map(|c| match c {
        Command::StrokePath { path, stroke, .. } => match path.as_slice() {
            [PathCommand::MoveTo { x: x0, y: y0 }, PathCommand::LineTo { x: x1, y: y1 }] if (y0 - y1).abs() < 1e-9 =>
                Some((*y0, *x0, *x1, stroke.width)),
            _ => None,
        },
        _ => None,
    }).collect()
}

/// ⭐ NODE 20 (jas section 414): a flat POINT text's underline and line-through
/// lower, where a real measurer gives the line its length. Still legacy, by
/// name: decoration with no real measurer, on AREA text (legacy draws one per
/// wrapped line), with letter spacing or a glyph rotation (whether legacy's
/// measured width includes them is not measured here).
#[test]
fn flat_decoration_lowers_only_where_its_length_is_measured() {
    let has_real = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some();
    let mut u = flat_text(20.0);
    u.text_decoration = "underline".into();
    assert_eq!(crate::painter::element_render::text_needs_legacy(&u), !has_real,
               "an underlined flat point text lowers exactly where a real measurer exists");
    let mut spaced = u.clone();
    spaced.letter_spacing = "0.1em".into();
    assert_eq!(crate::painter::element_render::text_needs_legacy(&spaced), !has_real, "decoration with spacing takes the plan");
    let mut rotated = u.clone();
    rotated.rotate = "30".into();
    assert_eq!(crate::painter::element_render::text_needs_legacy(&rotated), !has_real, "decoration with rotation takes the plan");
    let mut area = crate::geometry::element::TextElem::from_string(
        1.0, 2.0, "Hello", "Arial", 20.0, "normal", "normal", "underline", 10.0, 12.0, None, None, common(),
    );
    area.fill = fill(Color::BLACK);
    assert!(area.is_area_text(), "control: the fixture is area text");
    // Since 2026-10-20 (the 10-20 sitting, finding 10: what the per-line draw lacks takes the shared plan (`takes_the_runs`)): area text is laid out, so its decoration takes
    // the plan's decoration lines. Point text above is not laid out and keeps
    // node 20's rules.
    assert_eq!(crate::painter::element_render::text_needs_legacy(&area), !has_real,
               "decorated AREA text takes the plan where a real measurer exists");
}

/// ⭐ NODE 20: the lines, as `canvas/render.rs::draw_text_decorations` draws
/// them -- an underline at `baseline + 0.12 x size`, a line-through at
/// `baseline - 0.3 x size`, each from the run's x across its measured width, a
/// line `max(0.07 x size, 1)` wide in the fill. Gated on the real measurer.
#[test]
fn flat_decoration_draws_the_legacy_lines() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut t = flat_text(20.0);
    t.text_decoration = "underline line-through".into();
    let (x, baseline) = (t.x, t.y + 0.8 * 20.0);
    let width = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).unwrap()("Hello");
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    let lines = decoration_lines(rec.commands());
    assert_eq!(lines.len(), 2, "an underline and a line-through: {:?}", rec.commands());
    let ys: Vec<f64> = lines.iter().map(|l| l.0).collect();
    assert!(ys.iter().any(|y| (y - (baseline + 0.12 * 20.0)).abs() < 1e-9), "the underline at baseline + 0.12 x size: {ys:?}");
    assert!(ys.iter().any(|y| (y - (baseline - 0.3 * 20.0)).abs() < 1e-9), "the line-through at baseline - 0.3 x size: {ys:?}");
    for (_, x0, x1, w) in &lines {
        assert!((x0 - x).abs() < 1e-9 && (x1 - (x + width)).abs() < 1e-9, "from x across the measured width");
        assert!((w - (0.07f64 * 20.0).max(1.0)).abs() < 1e-9, "the legacy thickness");
    }
})
}

/// CONTROL: undecorated flat text strokes no line.
#[test]
fn undecorated_flat_text_strokes_no_line() {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(flat_text(20.0)), 1.0);
    assert!(decoration_lines(rec.commands()).is_empty(), "{:?}", rec.commands());
}

/// What node 15 did NOT take stays legacy, by name: a tracking the legacy
/// renderer cannot read (it would draw it as 0, the seam must not guess), and
/// anchored tracked text (the anchor shifts by a measured width, and whether
/// that width includes the spacing is not measured here).
#[test]
fn tracking_that_does_not_read_stays_legacy() {
    let mut bad = flat_text(20.0);
    bad.letter_spacing = "wide".into();
    assert!(crate::painter::element_render::text_needs_legacy(&bad),
            "an unreadable tracking stays legacy");
    let mut area = crate::geometry::element::TextElem::from_string(
        1.0, 2.0, "Hello", "Arial", 20.0, "normal", "normal", "none", 10.0, 12.0, None, None,
        common(),
    );
    area.letter_spacing = "0.1em".into();
    assert!(area.is_area_text(), "control: the fixture is area text");
    // Since 2026-10-20 (the 10-20 sitting, finding 10: what the per-line draw lacks takes the shared plan (`takes_the_runs`)): the plan wraps by widths that carry the spacing
    // (`text_runs::plan`, each character's width plus the spacing).
    let has_real = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some();
    assert_eq!(crate::painter::element_render::text_needs_legacy(&area), !has_real,
               "tracked AREA text takes the plan where a real measurer exists");
    let mut kern_word = flat_text(20.0);
    kern_word.kerning = "tight".into();
    assert!(crate::painter::element_render::text_needs_legacy(&kern_word),
            "an unreadable kerning stays legacy");
    for word in ["Auto", "Optical", "metrics"] {
        kern_word.kerning = word.into();
        assert!(!crate::painter::element_render::text_needs_legacy(&kern_word), "{word} reads, and adds nothing");
    }
}

/// ⭐ THE EVALUATED OUTPUT, NOT THE OPERANDS. The union of two overlapping
/// rects is a single 8-vertex ring belonging to NEITHER operand, so this
/// assertion cannot be satisfied by painting an operand and cannot be satisfied
/// by painting a bounding box.
#[test]
fn a_live_compound_shape_paints_its_evaluated_geometry_through_the_painter() {
    // The empty index at the default precision these arms always ran under,
    // now INSTALLED, as a host must (row 202).
    let _ctx = install_paint_context(IdIndex::new());
    let elem = live_union(
        overlapping_operands(),
        fill(Color::rgb(1.0, 0.0, 0.0)),
        Some(stroke(Color::rgb(0.0, 0.0, 1.0), 3.0)),
    );
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let cmds = rec.commands();

    let fills = fill_paths(cmds);
    assert_eq!(fills.len(), 1, "one fill for the evaluated ring: {cmds:?}");
    assert_eq!(*fills[0].1, Brush::Solid(Color::rgb(1.0, 0.0, 0.0)),
               "the compound's OWN fill, not an operand's yellow or cyan");

    // The union's outline: 8 corners, closed. A lowering that drew an operand
    // would emit 4, and one that drew both would emit two rings.
    let moves = fills[0].0.iter().filter(|c| matches!(c, PathCommand::MoveTo { .. })).count();
    let lines = fills[0].0.iter().filter(|c| matches!(c, PathCommand::LineTo { .. })).count();
    assert_eq!(moves, 1, "the union is ONE ring: {:?}", fills[0].0);
    assert_eq!(lines, 7, "an L-shaped union has 8 vertices: {:?}", fills[0].0);
    assert!(matches!(fills[0].0.last(), Some(PathCommand::ClosePath)),
            "legacy closes every ring before filling: {:?}", fills[0].0);

    let strokes = stroke_paths(cmds);
    assert_eq!(strokes.len(), 1, "one stroke over the same ring: {cmds:?}");
    assert_eq!(strokes[0].0, fills[0].0, "fill and stroke trace ONE path (legacy traces once)");
    assert_eq!(strokes[0].2.width, 3.0);
}

/// A live element with NO paint at all paints nothing — `render.rs` fills only
/// `if live_fill.is_some()` and strokes only `if live_stroke.is_some()`.
/// Without this arm a lowering could emit a transparent fill and no test would
/// see the extra op.
///
/// ⚠️ GREEN AT HEAD TOO, for the same reason as the dangling-reference arm
/// below: "unimplemented" and "nothing to paint" are the same picture. Driven
/// by mutation (emit an unconditional fill), not by red-first.
#[test]
fn a_live_element_with_no_paint_emits_no_ops() {
    // The empty index at the default precision these arms always ran under,
    // now INSTALLED, as a host must (row 202).
    let _ctx = install_paint_context(IdIndex::new());
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &live_union(overlapping_operands(), None, None), 1.0);
    assert!(rec.commands().is_empty(), "no paint, no ops: {:?}", rec.commands());
}

/// ⛔ THE UNIFORM FAILURE RULE (LIVE_ELEMENTS.md §2): a reference to an id
/// nothing indexes evaluates to EMPTY, so nothing is painted — not a bounding
/// box, not a placeholder, and NOT a panic.
///
/// ⚠️ THIS ARM IS GREEN AT HEAD AND I AM SAYING SO. Before the row, `Live` was
/// routed to legacy and the body arm painted nothing; after it, the reference
/// resolves to nothing and the body arm paints nothing. The two states AGREE
/// here, so this test is red-first for nothing and proves nothing on its own —
/// it is the tame example, kept and labelled rather than mistaken for evidence.
/// What drives it is the MUTATION pass (an arm that paints a bbox for an
/// unresolvable target, or one that panics), and what makes it meaningful is
/// the tests above it, which force the lowering to exist in the first place.
#[test]
fn a_dangling_reference_paints_nothing() {
    let elem = Element::Live(LiveVariant::Reference(ReferenceElem {
        target: ElementRef("no-such-id".into()),
        transform: None,
        fill: fill(Color::rgb(1.0, 0.0, 0.0)),
        stroke: Some(stroke(Color::rgb(0.0, 0.0, 1.0), 2.0)),
        common: common(),
    }));
    let _guard = install_paint_context(IdIndex::new());
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    assert!(rec.commands().is_empty(),
            "a dangling target yields EMPTY, and empty geometry paints nothing: {:?}",
            rec.commands());
}

/// A resolvable target, installed through the SAME core service `canvas::render`
/// installs — this is the row's second half: the router USES the caller-owned
/// paint context rather than carrying an index of its own.
fn indexed(target: Element) -> IdIndex {
    let mut idx = IdIndex::new();
    let id = target.common().id.clone().expect("the fixture's target carries an id");
    idx = idx.insert(id, Rc::new(target));
    idx
}

/// FORK F3: a live copy with no paint of its own wears its original's, and one
/// with a paint wears that. Both are drawn by the original's own arm: a
/// rectangle's copy is a rectangle, whose stroke rides whole.
#[test]
fn a_live_copy_wears_its_originals_paint_or_its_own() {
    let mut target = rect(10.0, 10.0, 40.0, 40.0,
                          fill(Color::rgb(0.0, 1.0, 0.0)),
                          Some(stroke(Color::rgb(1.0, 0.0, 1.0), 5.0)));
    target.common_mut().id = Some("m1".into());
    let _guard = install_paint_context(indexed(target));
    for (own, want) in [(None, Color::rgb(0.0, 1.0, 0.0)), (fill(Color::rgb(1.0, 0.0, 0.0)), Color::rgb(1.0, 0.0, 0.0))] {
        let mut copy = ReferenceElem::new(ElementRef("m1".into()), common());
        copy.fill = own;
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, &Element::Live(LiveVariant::Reference(copy)), 1.0);
        match rec.commands() {
            [Command::FillRect { brush: f, .. }, Command::StrokeRect { brush: s, stroke, .. }] => {
                assert_eq!((f, s), (&Brush::Solid(want), &Brush::Solid(Color::rgb(1.0, 0.0, 1.0))));
                assert_eq!(stroke.width, 5.0);
            }
            other => panic!("a filled, stroked rectangle, got {other:?}"),
        }
    }
}

/// A live copy that stands inside its own original stops there, in every reader.
#[test]
fn an_original_that_draws_itself_ends() {
    use crate::document::id_index::DocResolver;
    use crate::geometry::element::{resolved_bounds_with, GroupElem, LayerElem};
    let me = || Element::Live(LiveVariant::Reference(ReferenceElem::new(ElementRef("o".into()), common())));
    let mut original = Element::Group(GroupElem {
        children: vec![Rc::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None)), Rc::new(me())],
        common: common(), isolated_blending: false, knockout_group: false,
    });
    original.common_mut().id = Some("o".into());
    let doc = crate::document::document::Document {
        layers: vec![Element::Layer(LayerElem { children: vec![Rc::new(me())], ..LayerElem::default() })],
        symbols: vec![original],
        ..crate::document::document::Document::default()
    };
    let mut rec = RecordingPainter::new();
    crate::document::paint::emit_document(&mut rec, &doc);
    assert_eq!(rec.commands().iter().filter(|c| matches!(c, Command::FillRect { .. })).count(), 1);
    let resolver = DocResolver::new(&doc);
    assert_eq!(resolved_bounds_with(&doc.layers[0], &resolver, Element::bounds), Some((0.0, 0.0, 10.0, 10.0)));
    assert!(crate::algorithms::hit_test::element_intersects_rect_with(&me(), 1.0, 1.0, 2.0, 2.0, &resolver));
    let _doc = crate::interpreter::doc_primitives::register_document(doc.clone());
    assert_eq!(crate::interpreter::doc_primitives::hit_test(5.0, 5.0), crate::interpreter::expr_types::Value::Path(vec![0, 0]));
    assert!(!crate::geometry::pdf::document_to_pdf(&doc).is_empty());
}

/// A live shape is painted with its curves: a circle is four of them, however
/// large it is shown (LIVE.md: it shows the curves, not corners).
#[test]
fn the_live_arm_paints_curves() {
    let circle = vec![Element::Ellipse(EllipseElem {
        cx: 60.0, cy: 60.0, rx: 50.0, ry: 50.0,
        fill: None, stroke: None, common: common(),
        fill_gradient: None, stroke_gradient: None,
    })];
    let _guard = install_paint_context(IdIndex::new());
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &live_union(circle, fill(Color::WHITE), None), 1.0);
    let drawn = &fill_paths(rec.commands())[0].0;
    let curves = drawn.iter().filter(|c| matches!(c, PathCommand::CurveTo { .. })).count();
    assert_eq!(curves, 4, "{drawn:?}");
    assert!(!drawn.iter().any(|c| matches!(c, PathCommand::LineTo { .. })), "{drawn:?}");
}

/// Row 202: A LIVE ELEMENT PAINTED WITH NO CONTEXT INSTALLED IS LOUD. The
/// uninstalled default is an empty index, so every reference dangles and the
/// element paints NOTHING with no error (`document::paint`'s module docs): a
/// new host that loops `emit_element` without `emit_document` would ship that
/// silence. In a debug build the live arm now asserts an install; the
/// control paints the same element under one.
#[test]
#[cfg(debug_assertions)]
fn a_live_element_painted_with_no_context_installed_panics_in_a_debug_build() {
    let shape = || live_union(vec![rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)], fill(Color::WHITE), None);
    {
        let _guard = install_paint_context(IdIndex::new());
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, &shape(), 1.0);
        assert!(!fill_paths(rec.commands()).is_empty(), "CONTROL: installed, it paints");
    }
    let caught = std::panic::catch_unwind(|| {
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, &shape(), 1.0);
    });
    // A panic payload is a `String` (formatted) or a `&str` (a bare literal).
    let msg = caught.err().map(|e| e.downcast_ref::<String>().cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()).unwrap_or_default();
    assert!(msg.contains("no paint context installed"), "uninstalled, the live arm must refuse loudly: {msg:?}");
}

/// ⛔ OUTLINE MODE REACHES LIVE GEOMETRY TOO. `render.rs`'s Live arm branches on
/// `outline` exactly as every other arm does: `apply_outline_style`, then NO
/// fill and a stroke over the evaluated rings. Before this row the outline arm
/// listed `Live` among the kinds that "fall through silently" and justified it
/// by saying the router sent them to legacy — a reason this row removes.
#[test]
fn a_live_element_in_outline_mode_is_one_black_hairline_and_no_fill() {
    // The empty index at the default precision these arms always ran under,
    // now INSTALLED, as a host must (row 202).
    let _ctx = install_paint_context(IdIndex::new());
    let mut elem = live_union(
        overlapping_operands(),
        fill(Color::rgb(1.0, 0.0, 0.0)),
        Some(stroke(Color::rgb(0.0, 0.0, 1.0), 9.0)),
    );
    elem.common_mut().visibility = Visibility::Outline;

    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let cmds = rec.commands();

    assert_eq!(fills(cmds), 0, "outline REPLACES the fill: {cmds:?}");
    let strokes = stroke_paths(cmds);
    assert_eq!(strokes.len(), 1, "exactly one hairline: {cmds:?}");
    assert_eq!(*strokes[0].1, Brush::Solid(Color::rgb(0.0, 0.0, 0.0)),
               "outline is black, not the element's blue");
    assert_eq!(strokes[0].2.width, 1.0, "outline is a 1px hairline, not the element's 9");
    assert!(strokes[0].2.dash.is_empty(), "outline clears the dash");
    let lines = strokes[0].0.iter().filter(|c| matches!(c, PathCommand::LineTo { .. })).count();
    assert_eq!(lines, 7, "the hairline traces the EVALUATED union, not a bbox");
}

/// The inherited half: a live element inside an OUTLINED group outlines too.
/// `emit_element_body` dispatches outline before the leaf arms, so this is the
/// route production actually takes for a Live layer under an outlined group.
#[test]
fn a_live_element_under_an_outlined_group_outlines() {
    // The empty index at the default precision these arms always ran under,
    // now INSTALLED, as a host must (row 202).
    let _ctx = install_paint_context(IdIndex::new());
    let live = live_union(overlapping_operands(), fill(Color::rgb(1.0, 0.0, 0.0)), None);
    let mut g = GroupElem {
        children: vec![Rc::new(live)],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    };
    g.common.visibility = Visibility::Outline;
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Group(g), 1.0);
    assert_eq!(fills(rec.commands()), 0, "the group's outline reaches the live child");
    assert_eq!(stroke_paths(rec.commands()).len(), 1, "and gives it a hairline");
}

/// The paint alpha compounds through live geometry exactly as it does through a
/// rect: `render.rs` uses `base_alpha * fill_op` / `base_alpha * stroke_op`.
#[test]
fn live_geometry_rides_the_inherited_alpha_and_its_own_paint_opacities() {
    // The empty index at the default precision these arms always ran under,
    // now INSTALLED, as a host must (row 202).
    let _ctx = install_paint_context(IdIndex::new());
    let elem = live_union(
        overlapping_operands(),
        fill_op(Color::rgb(1.0, 0.0, 0.0), 0.5),
        Some({
            let mut s = stroke(Color::rgb(0.0, 0.0, 1.0), 3.0);
            s.opacity = 0.25;
            s
        }),
    );
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 0.4);
    let cmds = rec.commands();
    assert!((fill_paths(cmds)[0].2 - 0.4 * 0.5).abs() < 1e-12,
            "fill alpha = incoming * fill opacity: {:?}", fill_paths(cmds)[0].2);
    assert!((stroke_paths(cmds)[0].3 - 0.4 * 0.25).abs() < 1e-12,
            "stroke alpha = incoming * stroke opacity: {:?}", stroke_paths(cmds)[0].3);
}

/// ⛔ AND THE SUBTREE ROUTER FOLLOWS. `subtree_needs_legacy` is the PRODUCTION
/// router: a masked group holding a live child used to force the whole subtree
/// to legacy, which is how the web app renders it today. After this row it
/// converts — a named production route change, not a discovered one.
#[test]
fn a_subtree_holding_a_live_element_no_longer_forces_legacy() {
    let caps = Caps::NONE
        .with(Capability::IsolatedLayers)
        .with(Capability::MaskLayers);
    let g = GroupElem {
        children: vec![
            Rc::new(rect(0.0, 0.0, 10.0, 10.0, fill(Color::WHITE), None)),
            Rc::new(live_union(overlapping_operands(), fill(Color::WHITE), None)),
        ],
        common: common(),
        isolated_blending: false,
        knockout_group: false,
    };
    assert!(!subtree_needs_legacy(&Element::Group(g), caps),
            "a live descendant no longer drags its whole subtree to legacy");
}

/// ⛔ ROW EH — THE RULE THE RINGS ARE READ UNDER, AND WHY IT IS NOT NON-ZERO.
///
/// This test was written on 09/02 as a measured NEGATIVE: `ref_live`'s
/// `SubtractFront` evaluates to two CO-ORIENTED rings, so it asserted that the
/// seam emits `NonZero` and the shape paints solid. That reading of the
/// ORIENTATION was correct and is kept below — the rings really do share a
/// winding direction, and that is exactly why the rule matters here. What was
/// wrong was the conclusion: it treated "both walks agree" as the whole
/// contract and left the shared answer unexamined.
///
/// ⚖️ THE RULE IS NOT THE RENDERER'S TO PICK. BOOLEAN.md's carried-rule law
/// (RULED 2026-07-26, clause 4) makes a generated boolean result declare
/// EVEN-ODD, named by `boolean::RESULT_FILL_RULE`, precisely so a hole survives
/// a sweep that emits inconsistent winding. Every ring set reaching a live
/// element's paint comes out of that layer. So co-orientation is not evidence
/// that the shape is solid — under the rule its producer declares, two nested
/// co-oriented rings are a HOLE, and reading them under non-zero refills it.
///
/// ⛔ THE OLD COMMENT'S "`CompoundShape` carries no `fill_rule` field for either
/// path to consult" WAS THE FINDING, READ AS AN EXCUSE. It is true, and it is
/// the reason the 07/26 wave — which repaired the destructive boolean by
/// stamping the constant onto the `Path` element it emits — could not reach
/// this arm. A live compound emits no element to stamp. The rule therefore has
/// to come from the constant directly, which is what the seam now does.
///
/// This test states the golden's meaning rather than leaving it inferred: if
/// the evaluator ever starts reversing hole rings, or the declared rule moves,
/// this reds and says which of the two changed.
#[test]
fn the_subtract_rings_are_co_oriented_and_are_read_under_the_declared_even_odd_rule() {
    // The empty index at the default precision these arms always ran under,
    // now INSTALLED, as a host must (row 202).
    let _ctx = install_paint_context(IdIndex::new());
    /// Twice the signed area — positive and negative are opposite orientations.
    fn signed_area2(ring: &[(f64, f64)]) -> f64 {
        let mut a = 0.0;
        for i in 0..ring.len() {
            let (x0, y0) = ring[i];
            let (x1, y1) = ring[(i + 1) % ring.len()];
            a += x0 * y1 - x1 * y0;
        }
        a
    }
    let hole = Element::Live(LiveVariant::CompoundShape(CompoundShape {
        operation: CompoundOperation::SubtractFront,
        operands: vec![
            Rc::new(rect(200.0, 0.0, 120.0, 120.0, None, None)),
            Rc::new(rect(230.0, 30.0, 60.0, 60.0, None, None)),
        ],
        fill: fill(Color::WHITE),
        stroke: None,
        common: common(),
    }));
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &hole, 1.0);
    let cmds = rec.commands();
    let fills = fill_paths(cmds);
    assert_eq!(fills.len(), 1, "two rings, ONE path, one fill: {cmds:?}");
    let winding = cmds.iter().find_map(|c| match c {
        Command::FillPath { winding, .. } => Some(*winding),
        _ => None,
    });
    assert_eq!(
        winding, Some(FillRule::from(crate::algorithms::boolean::RESULT_FILL_RULE)),
        "the seam must declare the rule the ALGORITHM LAYER declares for its own \
         output (BOOLEAN.md clause 4), not the one its language's bare fill \
         happens to default to"
    );

    // Rebuild the rings from the emitted path and compare their orientations.
    let mut rings: Vec<Vec<(f64, f64)>> = Vec::new();
    for c in fills[0].0 {
        match c {
            PathCommand::MoveTo { x, y } => rings.push(vec![(*x, *y)]),
            PathCommand::LineTo { x, y } => rings.last_mut().unwrap().push((*x, *y)),
            _ => {}
        }
    }
    assert_eq!(rings.len(), 2, "an outer ring and an inner one: {rings:?}");
    let (outer, inner) = (signed_area2(&rings[0]), signed_area2(&rings[1]));
    assert!(
        outer * inner > 0.0,
        "MEASURED: the subtract's rings share an orientation (outer={outer}, \
         inner={inner}). That is WHY the declared rule is load-bearing: under \
         even-odd these two rings are a ring and a hole, and under non-zero the \
         inner one has winding ±2 and fills. If this ever flips — the evaluator \
         starting to reverse hole rings — the rule stops being the only thing \
         holding the hole open, and the goldens must be re-photographed."
    );
}

/// ⛔ A ONE-POINT RING IS SKIPPED, AND THIS ARM EXISTS BECAUSE A MUTANT SURVIVED
/// WITHOUT IT. `live_rings_path` skips any ring with fewer than two points —
/// `render.rs` skips the same ones with the same test — and weakening that to
/// `is_empty()` changed NO test in the first mutation pass. So the guard was a
/// faithful port of legacy that nothing drove, which is the state a guard rots
/// in.
///
/// 📌 IT IS REACHABLE, MEASURED RATHER THAN ASSUMED: a `Polygon` operand with a
/// single point evaluates to `[[(5,5)]]` — the boolean evaluator hands the ring
/// through rather than collapsing it — so the skip is live code on both walks.
/// A degenerate `MoveTo`+`ClosePath` would otherwise reach the backend as a real
/// fill op, and Direct2D and Canvas2D need not agree on what they do with one.
///
/// ⚠️ Green at HEAD as well (the arm painted nothing there either), so this is
/// not red-first for anything — it is the mutation's fixture, and it is labelled
/// as such rather than counted as a red.
#[test]
fn a_ring_with_one_point_is_skipped_and_emits_no_degenerate_path() {
    // The empty index at the default precision these arms always ran under,
    // now INSTALLED, as a host must (row 202).
    let _ctx = install_paint_context(IdIndex::new());
    use crate::geometry::element::PolygonElem;
    let single_point = Element::Polygon(PolygonElem {
        points: vec![(5.0, 5.0)],
        fill: None,
        stroke: None,
        common: common(),
        fill_gradient: None,
        stroke_gradient: None,
    });
    let elem = live_union(vec![single_point], fill(Color::WHITE), None);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    assert!(
        rec.commands().is_empty(),
        "a one-point ring has no edge to trace; emitting MoveTo+ClosePath would \
         hand the backend a degenerate fill: {:?}",
        rec.commands()
    );
}

// ---------------------------------------------------------------------------
// RP3 — the non-centre ellipse stroke (ruled 2026-09-01, option (a))
// ---------------------------------------------------------------------------

use super::ELLIPSE_KAPPA;

/// One point on a cubic at parameter `t`.
fn cubic_at(p0: (f64, f64), c1: (f64, f64), c2: (f64, f64), p3: (f64, f64), t: f64) -> (f64, f64) {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (a * p0.0 + b * c1.0 + c * c2.0 + d * p3.0,
     a * p0.1 + b * c1.1 + c * c2.1 + d * p3.1)
}




/// ⚰️ **RP3's TOMBSTONE.** This arm used to assert the OPPOSITE of what it now
/// asserts, and the rename is deliberate so the diff shows the exception dying
/// rather than a test quietly disappearing.
///
/// It read: *"a non-centre stroke cannot be an arc — it needs the clip"*, and
/// it pinned the four-cubic ring plus a clip at 2× width. The 2026-09-02
/// council ruling (EXACT ELLIPSE EVERYWHERE) retired that: the align rides the
/// arc and the backend clips with its own exact conic.
///
/// ⭐ WHAT SURVIVES UNCHANGED IS THE ROUTING ASSERTION, and it is the reason
/// this test was converted rather than deleted: a non-centre ellipse must NOT
/// go to legacy. That claim is independent of how the stroke is expressed, and
/// deleting the file's only copy of it would have been a silent loss.
#[test]
fn a_non_centre_ellipse_is_lowered_and_keeps_the_exact_conic() {
    let e = EllipseElem {
        cx: 50.0, cy: 50.0, rx: 40.0, ry: 25.0,
        fill: fill(Color::rgb(0.2, 0.4, 0.8)),
        stroke: Some(stroke_aligned(Color::BLACK, 6.0, StrokeAlign::Inside)),
        common: common(), fill_gradient: None, stroke_gradient: None,
    };
    let elem = Element::Ellipse(e.clone());
    assert!(!element_needs_legacy(&elem, all_caps()),
            "a non-centre ellipse is lowered on the seam; routing it to legacy              leaves the lowering unreachable");

    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let cmds = rec.commands();

    assert_eq!(cmds.iter().filter(|c| matches!(c, Command::FillEllipseArc { .. })).count(), 1,
               "the fill was always an exact arc: {cmds:?}");
    assert_eq!(cmds.iter().filter(|c| matches!(c, Command::StrokeEllipseArc { .. })).count(), 1,
               "and NOW SO IS THE STROKE -- this is the line that flipped: {cmds:?}");
    assert!(!cmds.iter().any(|c| matches!(c, Command::Clip { .. })),
            "no clip crosses the seam any more -- amendment A5 stands: {cmds:?}");
}


// ---------------------------------------------------------------------------
// ROW DR capability 1 — segmented text (tspans)
// ---------------------------------------------------------------------------

fn tspan(content: &str, weight: Option<&str>, size: Option<f64>) -> crate::geometry::tspan::Tspan {
    let mut t = crate::geometry::tspan::Tspan::default_tspan();
    t.content = content.to_string();
    t.font_weight = weight.map(|w| w.to_string());
    t.font_size = size;
    t
}

fn segmented(tspans: Vec<crate::geometry::tspan::Tspan>) -> Element {
    let mut e = crate::geometry::element::TextElem::from_string(
        // POINT text (no box): a 10 x 12 box made this AREA text, which since
        // node 33 takes the laid-out-runs path; these arms are about the
        // single-baseline segmented lowering.
        10.0, 20.0, "", "sans-serif", 12.0, "normal", "normal", "none", 0.0, 0.0, None, None,
        common(),
    );
    e.fill = fill(Color::BLACK);
    e.tspans = tspans;
    Element::Text(e)
}

/// The x of each recorded FastRun, in order.
fn run_origins(cmds: &[Command]) -> Vec<f64> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::DrawTextRun { run: crate::painter::TextRun::FastRun { x, .. }, .. } => Some(*x),
            _ => None,
        })
        .collect()
}

/// ⭐ ROW DR capability 1: a segmented text emits ONE RUN PER TSPAN, and the
/// second starts where the first ends.
///
/// ⛔ GATED ON THE BACKEND THAT HAS A REAL MEASURER, and the gate is the POINT
/// rather than a convenience. Row DR routes segmented text on the presence of
/// `try_make_measurer`, which is `None` off Direct2D BY CONSTRUCTION — so on
/// every other platform the correct behaviour is to REFUSE, and that is
/// asserted by `segmented_stays_legacy_without_a_real_measurer` below.
///
/// 📌 Measured the hard way: the first cut of these arms was ungated and went
/// green on this box while failing on the ubuntu and macOS lanes. Tests written
/// where the author is are exactly the class this seat keeps finding in other
/// people's instruments.
#[test]
fn segmented_text_emits_one_run_per_tspan_at_measured_offsets() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let elem = segmented(vec![tspan("Hello ", None, None), tspan("world", Some("bold"), None)]);
    assert!(!element_needs_legacy(&elem, all_caps()),
            "feature-free tspans with a resolvable face lower on the seam now");

    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let xs = run_origins(rec.commands());
    assert_eq!(xs.len(), 2, "one run per tspan: {:?}", rec.commands());
    assert_eq!(xs[0], 10.0, "the first run starts at the element's x");
    assert!(xs[1] > xs[0] + 20.0,
            "the second run must start a MEASURED distance along ({:?}) -- \
             equal to the first means the pen never advanced", xs);
})
}

/// ⛔⛔ THE MEASURER MUST USE EACH TSPAN'S OWN FONT — AND THIS ARM EXISTS
/// BECAUSE A MUTATION PASS PROVED THE COMMENT WAS NOT A GUARD.
///
/// `emit_segmented_text` says, in as many words, that hoisting one measurer out
/// of the loop "would reintroduce" the weight-blindness row DQ measured in the
/// stub. I then wrote a suite in which **a mutant that hoisted the PARENT
/// font's measurer passed all 3,169 tests** — because both corpus fixtures put
/// the OVERRIDE on the SECOND tspan, whose width nothing advances by.
///
/// ⇒ The fixture has to put the override FIRST. Here tspan[0] is 36pt against a
/// 12pt parent: measured with its own font it advances ~3× further than measured
/// with the parent's, so the second run's origin separates the two readings by a
/// wide margin.
#[test]
fn the_pen_advances_by_each_tspans_own_font_not_the_parents() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    // tspan[0] is THREE TIMES the parent size; tspan[1] inherits.
    let elem = segmented(vec![tspan("MMMM", None, Some(36.0)), tspan("x", None, None)]);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let xs = run_origins(rec.commands());
    assert_eq!(xs.len(), 2);

    // What the parent's 12pt font would have advanced by, for the same text.
    let parent_advance = crate::text_measure::try_make_measurer("normal normal sans-serif", 12.0)
        .expect("resolve")("MMMM");
    let own_advance = crate::text_measure::try_make_measurer("normal normal sans-serif", 36.0)
        .expect("resolve")("MMMM");
    assert!(own_advance > parent_advance * 2.0,
            "the fixture must separate the two readings: own={own_advance:.3} \
             parent={parent_advance:.3}");

    let actual = xs[1] - xs[0];
    assert!((actual - own_advance).abs() < 1.0,
            "the pen advanced {actual:.3}; tspan[0]'s OWN font gives \
             {own_advance:.3} and the parent's gives {parent_advance:.3} -- \
             matching the parent means one measurer was hoisted out of the loop");
})
}

/// ⛔ "FEATURE-FREE" DOES NOT MEAN "NO OVERRIDES AT ALL". `render_is_flat()` is
/// true when EVERY tspan has no overrides, so a two-tspan text with none is
/// still FLAT and never reaches the segmented walk. The fixtures below give the
/// second tspan a benign FONT override -- exactly what the corpus does
/// (`text_with_tspans.svg`, `setup_text_ab_bold_b.svg` both use
/// `font-weight="bold"`) -- which makes them genuinely segmented while carrying
/// none of the five features row DR left on legacy.
///
/// 📌 Found by running the non-d2d lane locally after CI red: my first
/// "feature-free segmented" fixture had no overrides, so it was flat, converted
/// as flat, and the arm asserting it stays legacy failed for a reason that had
/// nothing to do with the measurer.
///
/// The control for the arm above, where a real measurer exists: without any of
/// those features a segmented text DOES convert — or that loop would be passing
/// because segmented text is refused wholesale.
#[test]
fn a_feature_free_segmented_text_converts_where_a_measurer_exists() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let plain = segmented(vec![tspan("Hello ", None, None), tspan("world", Some("bold"), None)]);
    assert!(!matches!(&plain, Element::Text(t) if t.render_is_flat()),
            "the fixture must actually BE segmented, or this arm tests the flat path");
    assert!(!element_needs_legacy(&plain, all_caps()));
})
}

/// ⛔ AND THE OTHER SIDE OF THE SAME RULE: with NO real measurer, segmented text
/// STAYS LEGACY.
///
/// This is row DR's fail-closed law expressed as a platform property rather than
/// as a `cfg` nobody checks. A segmented walk POSITIONS by measured widths, so a
/// backend without metrics must not attempt it — and off Direct2D
/// `try_make_measurer` is `None` by construction, which is what keeps the web
/// build on its legacy path with no `cfg` in the router at all.
#[cfg(not(all(feature = "d2d", windows)))]
#[test]
fn segmented_stays_legacy_without_a_real_measurer() {
    let plain = segmented(vec![tspan("Hello ", None, None), tspan("world", Some("bold"), None)]);
    assert!(!matches!(&plain, Element::Text(t) if t.render_is_flat()),
            "the fixture must actually BE segmented, or this arm tests the flat path");
    assert!(element_needs_legacy(&plain, all_caps()),
            "with no real measurer, segmented text must stay legacy rather than              lay runs out against metrics that do not exist");
}

// ---------------------------------------------------------------------------
// ROW DR capability 2 — type on a path
// ---------------------------------------------------------------------------

fn text_path(d: Vec<PathCommand>, tspans: Vec<crate::geometry::tspan::Tspan>) -> Element {
    Element::TextPath(crate::geometry::element::TextPathElem {
        d,
        tspans,
        start_offset: 0.0,
        font_family: "sans-serif".into(),
        font_size: 16.0,
        font_weight: "normal".into(),
        font_style: "normal".into(),
        // "none" is the CSS keyword for NO decoration -- the same convention row
        // DA had to learn the hard way, and the same one `draws_decoration_str`
        // tests for by token.
        text_decoration: "none".into(),
        text_transform: String::new(),
        font_variant: String::new(),
        baseline_shift: String::new(),
        line_height: String::new(),
        letter_spacing: String::new(),
        xml_lang: String::new(),
        aa_mode: String::new(),
        rotate: String::new(),
        horizontal_scale: String::new(),
        vertical_scale: String::new(),
        kerning: String::new(),
        text_anchor: String::new(),
        fill: fill(Color::BLACK),
        stroke: None,
        common: common(),
    })
}

/// A straight horizontal segment — the simplest possible carrier.
fn flat_path(len: f64) -> Vec<PathCommand> {
    vec![
        PathCommand::MoveTo { x: 0.0, y: 50.0 },
        PathCommand::LineTo { x: len, y: 50.0 },
    ]
}

/// Every `push_state` transform recorded, in order — one per placed glyph.
fn glyph_frames(cmds: &[Command]) -> Vec<Transform> {
    cmds.iter()
        .filter_map(|c| match c {
            Command::PushState { transform } => Some(*transform),
            _ => None,
        })
        .collect()
}

/// ⭐ THE STRAIGHT-LINE ARM ROW DQ NAMED, AND IT COMES FIRST DELIBERATELY: on a
/// horizontal segment the tangent is constant, so a failure here names the
/// MEASURER and not the tangent maths. Isolating the two is the whole reason
/// this arm exists beside the curved one.
#[test]
fn glyphs_on_a_straight_path_advance_by_their_own_measured_widths() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut t = crate::geometry::tspan::Tspan::default_tspan();
    t.content = "il".into(); // a narrow glyph then a taller one
    let elem = text_path(flat_path(400.0), vec![t]);
    assert!(!element_needs_legacy(&elem, all_caps()),
            "a single-font, feature-free type-on-path lowers now");

    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let frames = glyph_frames(rec.commands());
    assert_eq!(frames.len(), 2, "one frame per glyph: {:?}", rec.commands());
    // Its baseline is on the curve (TYPE_TOOL.md).
    for c in rec.commands() {
        if let Command::DrawTextRun { run: crate::painter::TextRun::FastRun { y, .. }, .. } = c { assert_eq!(*y, 0.0); }
    }

    // The tangent is constant on a straight run, so every frame is a pure
    // translation: a == 1, b == 0.
    for f in &frames {
        assert!((f.a - 1.0).abs() < 1e-6 && f.b.abs() < 1e-6,
                "a horizontal path must give an unrotated frame, got {f:?}");
    }

    // ⛔ AND THE SECOND GLYPH SITS A MEASURED DISTANCE ALONG, not a constant.
    // 'i' is one of the narrowest glyphs there is; the old stub gave every
    // character font_size * 0.55 = 8.8 at this size.
    let m = crate::text_measure::try_make_measurer("normal normal sans-serif", 16.0)
        .expect("resolve");
    let (wi, wl) = (m("i"), m("l"));
    // Each glyph is centred on its own span, so the gap between frame origins is
    // half of each: (wi + wl) / 2.
    let gap = frames[1].e - frames[0].e;
    assert!((gap - (wi + wl) / 2.0).abs() < 0.5,
            "glyph 2 sits {gap:.3} along; its own metrics give {:.3}. The stub \
             would give 8.800 for BOTH glyphs.", (wi + wl) / 2.0);

    // ⛔⛔ EACH GLYPH SITS ON ITS OWN MIDPOINT, NOT ITS LEADING EDGE — and this
    // assertion exists because a mutation pass proved nothing else caught it.
    //
    // The reference places at `(offset + w/2) / total`, centring the glyph on
    // the span it occupies. Placing at `offset / total` instead shifts every
    // glyph half its own width back along the path — and on a curve changes the
    // tangent each is rotated by. A mutant doing exactly that passed all 3,177
    // tests: the GAP between consecutive glyphs is identical either way, so only
    // the FIRST glyph's ABSOLUTE position can see it.
    //
    // This path starts at x = 0, so glyph one belongs at half its own width.
    assert!((frames[0].e - wi / 2.0).abs() < 0.5,
            "glyph 1 sits at {:.3}; centred on its own span it belongs at {:.3} \
             (half of 'i'). ~0 means it was placed at its LEADING EDGE and the \
             whole run is half a glyph out.", frames[0].e, wi / 2.0);
})
}

/// ⛔ ON A CURVE THE FRAMES MUST ROTATE, and each differently. A lowering that
/// placed glyphs at the right points but never read the tangent would pass the
/// straight-line arm above and fail here — which is exactly why both exist.
#[test]
fn glyphs_on_a_curve_are_rotated_to_the_tangent_and_no_two_alike() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut t = crate::geometry::tspan::Tspan::default_tspan();
    t.content = "Hello Path".into();
    // text_path_basic.svg's own arch.
    let arch = vec![
        PathCommand::MoveTo { x: 0.0, y: 66.6667 },
        PathCommand::CurveTo {
            x1: 0.0, y1: 0.0, x2: 133.3333, y2: 0.0, x: 133.3333, y: 66.6667,
        },
    ];
    let elem = text_path(arch, vec![t]);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let frames = glyph_frames(rec.commands());
    assert!(frames.len() >= 8, "most of the run must fit: {} frames", frames.len());

    // The first glyph climbs, the last descends: their tangents have opposite
    // vertical sense. That is the arch, and no constant rotation can produce it.
    // ⛔ THE TANGENT MUST SWEEP, MONOTONICALLY. Measured on this arch at 16pt,
    // "Hello Path" occupies the early CLIMBING half, so every frame leans the
    // same way (`b < 0`) while flattening toward the apex: b runs -0.986 to
    // -0.258 and `e` advances the whole time.
    //
    // ⚠️ MY FIRST DRAFT ASSERTED THE LAST GLYPH DESCENDS (`b > 0`) and was
    // simply wrong — the run covers ~39 % of the path and never reaches the far
    // side. Asserting the SWEEP instead is both true and stronger: a lowering
    // that read the tangent once and reused it gives an identical b every time,
    // which no tolerance can hide.
    for f in &frames {
        assert!(f.b < 0.0, "every glyph leans up the climbing half, got b={:.4}", f.b);
    }
    for w in frames.windows(2) {
        assert!(w[1].b > w[0].b,
                "the tangent must flatten monotonically: {:.4} then {:.4}", w[0].b, w[1].b);
        assert!(w[1].e > w[0].e,
                "and the pen must advance: {:.3} then {:.3}", w[0].e, w[1].e);
    }
    let sweep = frames.last().unwrap().b - frames.first().unwrap().b;
    assert!(sweep > 0.5,
            "the frames must actually rotate across the run (sweep {sweep:.3}); a              tangent read once and reused gives a sweep of 0");

    // ⛔ AND THE FRAMES MUST BE DISTINCT. Identical rotations would mean the
    // tangent was read once and reused.
    for w in frames.windows(2) {
        assert!((w[0].b - w[1].b).abs() > 1e-9 || (w[0].e - w[1].e).abs() > 1e-9,
                "two consecutive glyph frames are identical: {:?}", w);
    }
})
}

/// ⭐ THE UNION CASE — `text_path_with_tspans.svg`. Per-tspan fonts on a path:
/// the measurer is needed at RUN granularity to pick each tspan's font AND at
/// GLYPH granularity to place along the curve, and the pen carries ACROSS runs.
#[test]
fn a_tspan_font_override_on_a_path_changes_where_later_glyphs_land() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mk = |second_size: Option<f64>| {
        let mut a = crate::geometry::tspan::Tspan::default_tspan();
        a.content = "MMMM".into();
        a.font_size = second_size; // the FIRST run carries the override
        let mut b = crate::geometry::tspan::Tspan::default_tspan();
        b.content = "x".into();
        text_path(flat_path(2000.0), vec![a, b])
    };
    let frames_of = |e: &Element| {
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, e, 1.0);
        glyph_frames(rec.commands())
    };

    let plain = frames_of(&mk(None));
    let big = frames_of(&mk(Some(48.0)));
    assert_eq!(plain.len(), 5, "MMMM + x");
    assert_eq!(big.len(), 5);

    // The final glyph belongs to the SECOND tspan, whose font is unchanged; only
    // the pen it starts from differs, because the FIRST run got wider.
    let plain_last = plain.last().unwrap().e;
    let big_last = big.last().unwrap().e;
    assert!(big_last > plain_last * 2.0,
            "a 48pt first run must push the final glyph far further along \
             ({big_last:.3} vs {plain_last:.3}) -- equal means one measurer was \
             used for every tspan");
})
}

/// ⭐ EMPTY CONTENT ON A REAL PATH LOWERS, to nothing at all
/// (STATUS-flask 886). The Type on a Path tool converts a path to an EMPTY
/// text_path on its first click, and the router sent that to legacy, so the
/// Windows walk refused the WHOLE frame: the canvas stayed pixel-identical to
/// before (the old path, selected, no caret) until the first key, measured at
/// 300 ms and 2.8 s. The curve is no part of the artwork (TYPE_TOOL.md), so
/// neither walk draws a line for it. No measurer is needed: there is nothing to
/// measure.
#[test]
fn an_empty_text_path_on_a_real_path_lowers_to_nothing_drawn() {
    let empty = crate::geometry::tspan::Tspan::default_tspan();
    let e = text_path(flat_path(100.0), vec![empty]);
    assert!(!element_needs_legacy(&e, all_caps()), "empty content on a real path lowers");
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &e, 1.0);
    let cmds = rec.commands();
    let strokes = cmds.iter().filter(|c| matches!(c, Command::StrokePath { .. })).count();
    assert_eq!(strokes, 0, "no line along the curve: {cmds:?}");
    assert!(glyph_frames(&cmds).is_empty(), "no glyph is placed: {cmds:?}");
    assert!(!cmds.iter().any(|c| matches!(c, Command::DrawTextRun { .. })), "{cmds:?}");
}

// -- RP3, retired ------------------------------------------------------------

/// ⭐ THE CAPTAIN'S RULING, AS AN ARM: **EXACT ELLIPSE EVERYWHERE.** A
/// non-centre-aligned ellipse stroke must describe the SAME CONIC a centre one
/// does -- no bézier ring anywhere above the rasteriser.
///
/// ⚖️ THIS ARM IS R4's EXCEPTION BEING SPENT DOWN TO ZERO. RP3 (ruled
/// 2026-09-01) granted exactly one place where the seam changes WHAT SHAPE is
/// drawn rather than how ops are expressed, bounded at
/// `ELLIPSE_BEZIER_MAX_RADIAL_DEVIATION`. The 09/02 council ruling supersedes
/// it: the approximation belongs at the RASTERISER, invisible above it, and
/// both live backends can clip to a true ellipse natively. So the exception is
/// retired rather than re-bounded, and R4 goes back to having none.
///
/// ⛔ THE CENTRE CASE IS THE POSITIVE CONTROL. Without it this arm would pass
/// on a seam that had stopped emitting ellipse arcs altogether.
#[test]
fn a_non_centre_ellipse_stroke_describes_the_same_conic_as_a_centre_one() {
    fn arc_of(align: StrokeAlign) -> crate::painter::EllipseArc {
        let mut e = plain_ellipse_elem();
        e.stroke = Some(stroke_aligned(Color::BLACK, 6.0, align));
        let cmds = ops(&Element::Ellipse(e), 1.0);
        let arcs: Vec<_> = cmds.iter().filter_map(|c| match c {
            Command::StrokeEllipseArc { arc, .. } => Some(*arc),
            _ => None,
        }).collect();
        assert!(
            !cmds.iter().any(|c| matches!(c, Command::StrokePath { .. })),
            "{align:?}: an ellipse stroke must not lower to a PATH -- that is              the bézier ring the ruling forbids above the rasteriser. Got {cmds:?}"
        );
        assert_eq!(arcs.len(), 1, "{align:?}: exactly one stroked arc, got {cmds:?}");
        arcs[0]
    }

    let centre = arc_of(StrokeAlign::Center);
    let inside = arc_of(StrokeAlign::Inside);
    let outside = arc_of(StrokeAlign::Outside);

    assert_eq!(inside, centre, "an inside stroke describes the same conic");
    assert_eq!(outside, centre, "and so does an outside one");

    // And it is the ELEMENT's conic, not some derived one: the offset curve of
    // an ellipse is NOT an ellipse, so a seam that tried to bake the alignment
    // into the radii would be wrong in a way equality alone would not catch.
    let e = plain_ellipse_elem();
    assert_eq!((centre.cx, centre.cy, centre.rx, centre.ry), (e.cx, e.cy, e.rx, e.ry));
}

/// ⛔ AND THE ALIGNMENT MUST STILL BE CARRIED — retiring the ring must not
/// quietly retire the alignment with it.
///
/// ⚠️ THIS ARM ENCODED THE WRONG DESIGN ON ITS FIRST WRITING, and the red is
/// what showed me. I first asserted a VISIBLE `push_state · clip · stroke at 2×
/// · pop_state` in the display list — which is option (a) of my fork, an
/// ellipse-clip entry that repeals A5. The recommendation I filed and am
/// building is (c): the align rides the ARC, A5 survives verbatim, and the
/// clip-then-double happens inside the backend where an exact conic already
/// lives. Two arms cannot encode two designs, so this one moved to (c).
///
/// ⇒ **The display list for an aligned ellipse stroke is ONE command.** The 2×
/// width and the clip are the backend's business and are not expressible here,
/// which is precisely what keeps `Painter::clip` path-only.
#[test]
fn a_non_centre_ellipse_stroke_carries_its_align_and_nothing_else() {
    for align in [StrokeAlign::Inside, StrokeAlign::Outside] {
        let mut e = plain_ellipse_elem();
        e.stroke = Some(stroke_aligned(Color::BLACK, 6.0, align));
        let cmds = ops(&Element::Ellipse(e), 1.0);

        assert!(!cmds.iter().any(|c| matches!(c, Command::Clip { .. })),
                "{align:?}: no clip crosses the seam for an ellipse -- A5 stands: {cmds:?}");
        let (w, a) = cmds.iter().find_map(|c| match c {
            Command::StrokeEllipseArc { stroke, align, .. } => Some((stroke.width, *align)),
            _ => None,
        }).expect("a stroked arc");
        assert_eq!(w, 6.0,
                   "{align:?}: the AUTHORED width crosses, not a doubled one --                     doubling is the backend's half of the lowering");
        assert_eq!(a, align, "and the align is what tells it to do that half");
    }
}

/// ⛔ THE CROSS-LANGUAGE COMPATIBILITY DECISION, PINNED — because a mutant that
/// emitted `align` UNCONDITIONALLY survived every other arm in this file.
///
/// This display list serialises to the corpus JSON the Swift port replays.
/// Every scene pinned before 2026-09-02 is centre-aligned, so emitting the new
/// key always would rewrite all of them and red another port's lane over a
/// value carrying no new information. The rule is: **centre emits nothing, and
/// only a non-centre align appears.**
///
/// Nothing else tested that. The lane that would have caught it is on another
/// platform and reds a day later, in someone else's PR.
#[test]
fn a_centre_align_adds_no_key_to_the_corpus_json() {
    fn json_of(align: StrokeAlign) -> String {
        let mut e = plain_ellipse_elem();
        e.stroke = Some(stroke_aligned(Color::BLACK, 6.0, align));
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, &Element::Ellipse(e), 1.0);
        rec.to_canonical_json()
    }
    assert!(!json_of(StrokeAlign::Center).contains("align"),
            "a centre stroke must serialise EXACTLY as it did before this node");
    assert!(json_of(StrokeAlign::Inside).contains("\"align\""),
            "and a non-centre one must carry the key, or the picture is lost");
    assert!(json_of(StrokeAlign::Inside).contains("inside"));
    assert!(json_of(StrokeAlign::Outside).contains("outside"));
}

/// ⛔ AN OUTLINED ELLIPSE'S GEOMETRY, WHICH NOTHING ASSERTED.
///
/// Found by a mutant, not by reading: scaling `rx` by 0.9 in the outline arm of
/// `emit_element` passed **the entire suite** — 2,728 tests on the native lane,
/// zero reds. Outline mode drew an ellipse of any size it liked.
///
/// It is pre-existing and not RP3's doing (the outline arm predates it), but it
/// is exactly the shape of the "no pixel can fail" census, and closing it cost
/// less than writing it up.
#[test]
fn an_outlined_ellipse_draws_the_elements_own_conic() {
    let mut e = plain_ellipse_elem();
    e.common.visibility = Visibility::Outline;
    let src = e.clone();
    let cmds = ops(&Element::Ellipse(e), 1.0);

    let arcs: Vec<_> = cmds.iter().filter_map(|c| match c {
        Command::StrokeEllipseArc { arc, .. } => Some(*arc),
        _ => None,
    }).collect();
    assert_eq!(arcs.len(), 1, "an outlined ellipse is one stroked arc: {cmds:?}");
    assert_eq!(
        (arcs[0].cx, arcs[0].cy, arcs[0].rx, arcs[0].ry),
        (src.cx, src.cy, src.rx, src.ry),
        "outline draws the ELEMENT's conic, not a rescaled one",
    );
    // An outline is a hairline preview, so it must NOT carry the element's own
    // paint -- that is what makes it an outline rather than a thin copy.
    assert!(!cmds.iter().any(|c| matches!(c, Command::FillEllipseArc { .. })),
            "an outlined ellipse is not filled: {cmds:?}");
}

/// An ANCHORED point text positions by a measured width, so it lowers only
/// where a real measurer exists, the same fail-closed rule as segmented text:
/// off Direct2D it stays on the legacy renderer, which applies the anchor.
#[test]
fn anchored_text_stays_legacy_without_a_real_measurer() {
    let mut e = crate::geometry::element::TextElem::from_string(
        10.0, 20.0, "Hi", "sans-serif", 12.0, "normal", "normal", "", 0.0, 0.0,
        fill(Color::BLACK), None, crate::geometry::element::CommonProps::default());
    assert!(!crate::painter::element_render::text_needs_legacy(&e), "control: plain flat text lowers");
    e.text_anchor = "middle".into();
    let has_real = crate::text_measure::try_make_measurer("normal normal sans-serif", 12.0).is_some();
    assert_eq!(crate::painter::element_render::text_needs_legacy(&e), !has_real,
               "anchored text lowers exactly when a real measurer exists");
}

/// Where a real measurer exists the anchored run LOWERS, and its origin is
/// `x + anchor_shift(measured width)`: `x - w/2` for middle.
#[test]
fn an_anchored_flat_run_starts_at_its_anchored_left() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut e = crate::geometry::element::TextElem::from_string(
        100.0, 20.0, "Hello", "sans-serif", 12.0, "normal", "normal", "", 0.0, 0.0,
        fill(Color::BLACK), None, crate::geometry::element::CommonProps::default());
    e.text_anchor = "middle".into();
    let m = crate::text_measure::try_make_measurer("normal normal sans-serif", 12.0)
        .expect("Direct2D measures sans-serif");
    let w = m("Hello");
    let elem = Element::Text(e);
    assert!(!element_needs_legacy(&elem, all_caps()), "an anchored run lowers where it can be measured");
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &elem, 1.0);
    let xs = run_origins(rec.commands());
    assert_eq!(xs.len(), 1, "{:?}", rec.commands());
    assert!((xs[0] - (100.0 - w / 2.0)).abs() < 1e-9, "origin {} != {}", xs[0], 100.0 - w / 2.0);
})
}

// ---------------------------------------------------------------------------
// The live scale operation: `Transformed { child, matrix, scale_strokes }`
// (council 2026-10-16, ruling 4; route 4)
// ---------------------------------------------------------------------------

/// Every stroked EDGE in the display list, in DEVICE space, as
/// `(drawn_thickness, (x0, y0), (x1, y1))`.
///
/// The thickness is the width as drawn across the edge under the CTM: for a
/// linear map M and an edge of unit direction u, a stroke of width w draws
/// `w * |det M| / |M u|` thick. That is exact for a non-uniform scale, where
/// `w * sqrt|det M|` (the uniform rule) is not: under 2 x 3 a horizontal edge
/// is drawn 3 times thicker and a vertical one 2 times.
///
/// Only straight edges are measured; a curve in a stroked path PANICS, so a
/// case that grows one cannot pass by being skipped.
fn drawn_edges(cmds: &[Command]) -> Vec<(f64, (f64, f64), (f64, f64))> {
    let mut stack = vec![Transform::IDENTITY];
    let mut out = vec![];
    let mut edge = |m: &Transform, w: f64, a: (f64, f64), b: (f64, f64), out: &mut Vec<_>| {
        let (ux, uy) = (b.0 - a.0, b.1 - a.1);
        let len = (ux * ux + uy * uy).sqrt();
        if len == 0.0 {
            return;
        }
        let (mx, my) = (m.a * ux / len + m.c * uy / len, m.b * ux / len + m.d * uy / len);
        let det = (m.a * m.d - m.b * m.c).abs();
        out.push((w * det / (mx * mx + my * my).sqrt(), m.apply_point(a.0, a.1), m.apply_point(b.0, b.1)));
    };
    for c in cmds {
        match c {
            Command::PushState { transform } => {
                let top = *stack.last().unwrap();
                stack.push(top.multiply(transform));
            }
            Command::PopState => {
                stack.pop();
            }
            Command::StrokeRect { rect, stroke, .. } => {
                let m = *stack.last().unwrap();
                let (x0, y0, x1, y1) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
                for (a, b) in [((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))] {
                    edge(&m, stroke.width, a, b, &mut out);
                }
            }
            Command::StrokePath { path, stroke, .. } => {
                let m = *stack.last().unwrap();
                let (mut start, mut cur) = ((0.0, 0.0), (0.0, 0.0));
                for pc in path {
                    match *pc {
                        PathCommand::MoveTo { x, y } => {
                            start = (x, y);
                            cur = (x, y);
                        }
                        PathCommand::LineTo { x, y } => {
                            edge(&m, stroke.width, cur, (x, y), &mut out);
                            cur = (x, y);
                        }
                        PathCommand::ClosePath => {
                            edge(&m, stroke.width, cur, start, &mut out);
                            cur = start;
                        }
                        ref other => panic!("drawn_edges measures straight edges only, got {other:?}"),
                    }
                }
            }
            Command::StrokeEllipseArc { .. } => panic!("drawn_edges cannot measure an ellipse"),
            _ => {}
        }
    }
    out
}

/// His arm (council 2026-10-16, ruling 4): a 200 % x 300 % scale of a 1 pt
/// rectangle. Scale Strokes OFF: "the stroke should stay 1pt", on all four
/// edges. ON: "identical to converting the stroke to outlines, then scaling",
/// so the vertical edges draw 2 pt and the horizontal ones 3 pt.
///
/// ⛔ THE WIDTHS ALONE CANNOT TELL OFF FROM "THE MATRIX WAS DROPPED": an
/// unscaled 1 pt rect also reads 1 pt on every edge. So both cases also assert
/// WHERE the edges are drawn: the 10 x 10 rect at the origin must land on
/// 0..20 x 0..30 in device space.
#[test]
fn a_transformed_rect_draws_its_stroke_by_scale_strokes() {
    use crate::geometry::live::{LiveVariant, TransformedElem};
    let rect = Element::Rect(RectElem {
        x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
        fill: None,
        stroke: Some(stroke(Color::rgb(0.0, 0.0, 0.0), 1.0)),
        common: common(),
        fill_gradient: None,
        stroke_gradient: None,
    });
    let mut wrong = vec![];
    for (scale_strokes, want) in [(false, [1.0, 1.0, 1.0, 1.0]), (true, [2.0, 2.0, 3.0, 3.0])] {
        let elem = Element::Live(LiveVariant::Transformed(TransformedElem::new(
            Rc::new(rect.clone()),
            Transform::scale(2.0, 3.0),
            scale_strokes,
        )));
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, &elem, 1.0);
        let edges = drawn_edges(rec.commands());
        let mut widths: Vec<f64> = edges.iter().map(|e| e.0).collect();
        widths.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut xs = vec![];
        let mut ys = vec![];
        for (_, a, b) in &edges {
            xs.extend([a.0, b.0]);
            ys.extend([a.1, b.1]);
        }
        let fold = |v: &[f64], f: fn(f64, f64) -> f64, z: f64| v.iter().copied().fold(z, f);
        let bbox = (
            fold(&xs, f64::min, f64::INFINITY), fold(&ys, f64::min, f64::INFINITY),
            fold(&xs, f64::max, f64::NEG_INFINITY), fold(&ys, f64::max, f64::NEG_INFINITY),
        );
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let widths_ok = widths.len() == 4 && widths.iter().zip(want).all(|(g, w)| near(*g, w));
        let bbox_ok = near(bbox.0, 0.0) && near(bbox.1, 0.0) && near(bbox.2, 20.0) && near(bbox.3, 30.0);
        if !widths_ok || !bbox_ok {
            wrong.push(format!(
                "scale_strokes={scale_strokes}: widths {widths:?} (want {want:?}), drawn over {bbox:?} (want (0, 0, 20, 30))"
            ));
        }
    }
    assert!(wrong.is_empty(), "a 200 % x 300 % Transformed 1 pt rect: {wrong:?}");
}

/// The stack order decides the case (council 2026-10-16, ruling 4): a scale
/// with strokes OFF, then a scale with strokes ON, is the OFF result scaled
/// with its stroke. 1 pt under OFF 2 x 3 stays 1 pt; the ON 2 x 2 above it
/// doubles that on every edge, and the geometry lands on 0..40 x 0..60.
#[test]
fn an_off_wrapper_inside_an_on_wrapper_scales_the_kept_stroke() {
    use crate::geometry::live::{LiveVariant, TransformedElem};
    let rect = Element::Rect(RectElem {
        x: 0.0, y: 0.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
        fill: None,
        stroke: Some(stroke(Color::rgb(0.0, 0.0, 0.0), 1.0)),
        common: common(),
        fill_gradient: None,
        stroke_gradient: None,
    });
    let off = Element::Live(LiveVariant::Transformed(TransformedElem::new(
        Rc::new(rect), Transform::scale(2.0, 3.0), false)));
    let on = Element::Live(LiveVariant::Transformed(TransformedElem::new(
        Rc::new(off), Transform::scale(2.0, 2.0), true)));
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &on, 1.0);
    let edges = drawn_edges(rec.commands());
    let widths: Vec<f64> = edges.iter().map(|e| e.0).collect();
    let xs: Vec<f64> = edges.iter().flat_map(|e| [e.1 .0, e.2 .0]).collect();
    let ys: Vec<f64> = edges.iter().flat_map(|e| [e.1 .1, e.2 .1]).collect();
    let max = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert_eq!(widths.len(), 4, "{:?}", rec.commands());
    assert!(widths.iter().all(|w| (w - 2.0).abs() < 1e-9), "widths {widths:?}, want 2 on every edge");
    assert!((max(&xs) - 40.0).abs() < 1e-9 && (max(&ys) - 60.0).abs() < 1e-9, "drawn to ({}, {})", max(&xs), max(&ys));
}

/// RELEASE TRANSFORM LEAVES THE PICTURE UNCHANGED (EDIT_SEMANTICS_FREEZE §3.4:
/// an unwrap composes the container into the child where composition is
/// exact). Every stroked edge, its device position and its drawn thickness,
/// is the same before and after, for both Scale Strokes values, over a
/// non-uniform scale, a rotated one and a shear, with and without a wrapper
/// transform, and for a rect, a rotated rect, a polygon and a line.
#[test]
fn releasing_a_transformed_wrapper_leaves_the_drawing_unchanged() {
    use crate::geometry::live::{LiveVariant, TransformedElem};
    let black = Color::rgb(0.0, 0.0, 0.0);
    let rect = |t: Option<Transform>| Element::Rect(RectElem {
        x: 2.0, y: 1.0, width: 10.0, height: 4.0, rx: 0.0, ry: 0.0,
        fill: None, stroke: Some(stroke(black, 1.5)),
        common: CommonProps { transform: t, ..common() },
        fill_gradient: None, stroke_gradient: None,
    });
    let children = [
        ("rect", rect(None)),
        ("rotated rect", rect(Some(Transform::rotate(30.0)))),
        ("polygon", Element::Polygon(PolygonElem {
            points: vec![(0.0, 0.0), (6.0, 1.0), (3.0, 5.0)], fill: None,
            stroke: Some(stroke(black, 2.0)), common: common(),
            fill_gradient: None, stroke_gradient: None,
        })),
        ("line", Element::Line(LineElem {
            x1: 1.0, y1: 1.0, x2: 9.0, y2: 4.0, stroke: Some(stroke(black, 1.0)),
            width_points: vec![], common: common(), stroke_gradient: None,
        })),
    ];
    let mats = [
        ("scale 2x3", Transform::scale(2.0, 3.0)),
        ("rotate*scale", Transform::rotate(30.0).multiply(&Transform::scale(2.0, 0.5))),
        ("shear", Transform::shear(0.4, 0.0)),
    ];
    let key = |e: &(f64, (f64, f64), (f64, f64))| {
        let (a, b) = if (e.1 .0, e.1 .1) <= (e.2 .0, e.2 .1) { (e.1, e.2) } else { (e.2, e.1) };
        [a.0, a.1, b.0, b.1, e.0]
    };
    let picture = |el: &Element| {
        let mut rec = RecordingPainter::new();
        emit_element(&mut rec, el, 1.0);
        let mut v: Vec<[f64; 5]> = drawn_edges(rec.commands()).iter().map(key).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v
    };
    let mut wrong = vec![];
    let mut cases = 0;
    for (cname, child) in &children {
        for (mname, m) in &mats {
            for scale_strokes in [false, true] {
                for outer in [None, Some(Transform::translate(5.0, 7.0))] {
                    let mut t = TransformedElem::new(Rc::new(child.clone()), *m, scale_strokes);
                    t.common.transform = outer;
                    let released = t.released();
                    let (before, after) = (picture(&Element::Live(LiveVariant::Transformed(t))), picture(&released));
                    cases += 1;
                    let same = before.len() == after.len() && !before.is_empty()
                        && before.iter().zip(&after).all(|(a, b)| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9));
                    if !same {
                        wrong.push(format!("{cname} / {mname} / scale_strokes={scale_strokes} / outer={}: before {before:?} after {after:?}", outer.is_some()));
                    }
                }
            }
        }
    }
    assert_eq!(cases, 48);
    assert!(wrong.is_empty(), "{} of {cases} releases changed the picture: {wrong:#?}", wrong.len());
}

/// Release keeps the element's KIND wherever the kind can hold the result: an
/// axis-aligned OFF scale of a rect is a rect (corner radii per axis), a
/// rotated one is a path; ON keeps the rect and composes the matrix into its
/// transform; the child's id survives and the wrapper's does not.
#[test]
fn a_released_wrapper_keeps_its_childs_kind_where_it_can() {
    use crate::geometry::live::TransformedElem;
    let r = Element::Rect(RectElem {
        x: 1.0, y: 1.0, width: 4.0, height: 2.0, rx: 1.0, ry: 0.5,
        fill: None, stroke: Some(stroke(Color::rgb(0.0, 0.0, 0.0), 1.0)),
        common: CommonProps { id: Some("child".into()), ..common() },
        fill_gradient: None, stroke_gradient: None,
    });
    let mut off = TransformedElem::new(Rc::new(r.clone()), Transform::scale(2.0, 3.0), false);
    off.common.id = Some("wrapper".into());
    match off.released() {
        Element::Rect(e) => {
            assert_eq!((e.x, e.y, e.width, e.height, e.rx, e.ry), (2.0, 3.0, 8.0, 6.0, 2.0, 1.5));
            assert_eq!(e.stroke.unwrap().width, 1.0, "OFF keeps the authored width");
            assert_eq!(e.common.transform, None);
            assert_eq!(e.common.id.as_deref(), Some("child"));
        }
        other => panic!("OFF axis-aligned should stay a rect: {other:?}"),
    }
    let rot = TransformedElem::new(Rc::new(r.clone()), Transform::rotate(30.0), false);
    assert!(matches!(rot.released(), Element::Path(_)), "a rotated rect is a path");
    let on = TransformedElem::new(Rc::new(r), Transform::scale(2.0, 3.0), true);
    match on.released() {
        Element::Rect(e) => {
            assert_eq!((e.x, e.width), (1.0, 4.0), "ON leaves the geometry");
            assert_eq!(e.common.transform, Some(Transform::scale(2.0, 3.0)));
        }
        other => panic!("ON should stay a rect: {other:?}"),
    }
}

/// A mask that keeps what is outside its box: under a scale that keeps strokes
/// the box is the scaled artwork's, as the artwork itself is.
#[test]
fn the_box_of_a_mask_is_scaled_with_it() {
    let mut masked = rect(2.0, 2.0, 10.0, 10.0, fill(Color::BLACK), None);
    masked.common_mut().mask = Some(Box::new(crate::geometry::element::Mask {
        subtree: Box::new(rect(3.0, 4.0, 5.0, 6.0, fill(Color::WHITE), None)),
        clip: false, invert: false, disabled: false, linked: true, unlink_transform: None,
    }));
    let t = crate::geometry::live::TransformedElem::new(std::rc::Rc::new(masked), Transform::scale(2.0, 3.0), false);
    let mut rec = RecordingPainter::new();
    super::emit_transformed(&mut rec, &t, 1.0, Visibility::Preview);
    let boxes: Vec<_> = rec.commands().iter().filter_map(|c| match c {
        Command::PushMaskLayer { mask: crate::painter::Mask::AlphaRevealOutsideBbox { bbox } } => Some((bbox.x, bbox.y, bbox.w, bbox.h)),
        _ => None,
    }).collect();
    assert_eq!(boxes, vec![(6.0, 12.0, 10.0, 18.0)], "{:?}", rec.commands());
}

/// A plain scale scales the stroke (SCALE_TOOL.md, Apply behavior, clause 2):
/// 1 pt under a stored scale(2, 2) is drawn 2 pt on every edge. The Mac's twin
/// is `aStoredScaleScalesTheStroke`; both are cases of `paint/scaled_shapes.json`.
/// Measured at the display list: the pixels of Direct2D are the Windows lane's.
#[test]
fn a_stored_scale_strokes_at_the_scaled_width_in_the_native_seam() {
    let r = Element::Rect(RectElem {
        x: 2.0, y: 2.0, width: 10.0, height: 10.0, rx: 0.0, ry: 0.0,
        fill: None, stroke: Some(stroke(Color::rgb(0.0, 0.0, 0.0), 1.0)),
        common: CommonProps { transform: Some(Transform::scale(2.0, 2.0)), ..common() },
        fill_gradient: None, stroke_gradient: None,
    });
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &r, 1.0);
    let widths: Vec<f64> = drawn_edges(rec.commands()).iter().map(|e| e.0).collect();
    assert_eq!(widths, vec![2.0, 2.0, 2.0, 2.0], "{:?}", rec.commands());
}

// ── NODE 25 (flask section 431): paragraph layout in the walk ──────────────

/// A paragraph wrapper tspan carrying `set`, ahead of the text's body.
fn with_paragraph(mut t: crate::geometry::element::TextElem, set: impl FnOnce(&mut crate::geometry::tspan::Tspan)) -> crate::geometry::element::TextElem {
    let mut w = crate::geometry::tspan::Tspan::default();
    w.jas_role = Some("paragraph".into());
    set(&mut w);
    t.tspans.insert(0, w);
    t
}

fn area_text(content: &str, width: f64) -> crate::geometry::element::TextElem {
    let mut t = crate::geometry::element::TextElem::from_string(
        1.0, 2.0, content, "Arial", 20.0, "normal", "normal", "none", width, 200.0, None, None,
        common(),
    );
    t.fill = fill(Color::BLACK);
    t
}

/// Every text run the walk emits, as `(text, x, y)`.
fn text_runs(cmds: &[Command]) -> Vec<(String, f64, f64)> {
    cmds.iter().filter_map(|c| match c {
        Command::DrawTextRun { run: crate::painter::TextRun::FastRun { text, x, y, .. }, .. } => Some((text.clone(), *x, *y)),
        _ => None,
    }).collect()
}

fn runs_of(t: crate::geometry::element::TextElem) -> Vec<(String, f64, f64)> {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    text_runs(rec.commands())
}

/// The flat lines are drawn where the plan puts a styled text's (TYPE_TOOL.md,
/// Where the lines and the caret are): the first 0.8 of the size down, whatever
/// the leading and the small letters of a superscript.
#[test]
fn flat_lines_are_drawn_on_the_layouts_baselines() {
    use crate::geometry::element::{CommonProps, TextElem};
    use crate::painter::element_render::emit_measured_lines;
    let text = |leading: &str, shift: &str| {
        let mut t = TextElem::from_string(1.0, 2.0, "ab\ncd", "Arial", 20.0, "normal", "normal", "none", 0.0, 0.0, Some(crate::geometry::element::Fill::new(crate::geometry::element::Color::BLACK)), None, CommonProps::default());
        t.line_height = leading.into();
        t.baseline_shift = shift.into();
        let mut rec = RecordingPainter::new();
        emit_measured_lines(&mut rec, &t, "Arial", 1.0, &|s| s.len() as f64);
        text_runs(rec.commands()).into_iter().map(|(_, _, y)| y).collect::<Vec<_>>()
    };
    for (leading, shift, want) in [("", "", [18.0, 42.0]), ("50pt", "", [18.0, 68.0]), ("10pt", "", [18.0, 28.0]), ("50pt", "super", [11.0, 61.0])] {
        let got = text(leading, shift);
        assert!(got.len() == 2 && got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-9), "leading {leading:?} {shift}: {got:?}, not {want:?}");
    }
}

/// A line whose letters a face sets closer is one run, as a justified line alone is
/// cut at its words; and turned letters stand where the line has them.
#[test]
fn a_kerned_line_is_one_run() {
    use crate::painter::element_render::emit_measured_lines;
    use crate::text_measure::{kerning_measurer, on_a_page};
    let words = |align: Option<&str>| {
        let t = with_paragraph(area_text("ab cd ef", 70.0), |w| w.text_align = align.map(String::from));
        let mut rec = RecordingPainter::new();
        emit_measured_lines(&mut rec, &t, "Arial", 1.0, &*kerning_measurer("", t.font_size));
        text_runs(rec.commands()).into_iter().map(|(text, _, _)| text).collect::<Vec<_>>()
    };
    let (plain, justified) = (words(None), words(Some("justify")));
    assert!(plain.len() < justified.len() && plain.iter().any(|t| t.contains(' ')) && !justified[0].contains(' '), "{plain:?} {justified:?}");
    if crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some() { return; } // A host with faces of its own lends none.
    let mut turned = flat_text(20.0);
    turned.rotate = "30".into();
    let mut rec = RecordingPainter::new();
    on_a_page(kerning_measurer, || emit_element(&mut rec, &Element::Text(turned.clone()), 1.0));
    let at: Vec<f64> = rec.commands().iter().filter_map(|c| match c { Command::PushState { transform } => Some(transform.e), _ => None }).collect();
    let content = turned.content();
    let want: Vec<f64> = (0..content.chars().count()).map(|i| {
        let upto: String = content.chars().take(i + 1).collect();
        let face = kerning_measurer("", 20.0);
        turned.x + face(&upto) - face(&upto[i..])
    }).collect();
    assert!(at.len() == want.len() && at.len() > 3 && at.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-9), "{at:?} {want:?}");
}

/// ⛔ THE DEFECT: `render_is_flat` counts an empty paragraph wrapper as flat
/// whatever it carries, and the flat arm drew ONE line at `y + 0.8 x size`, so
/// ten area-text scripts with ten paragraph settings drew ONE frame on the box,
/// and nothing wrapped. Legacy lays the text out (`layout_with_paragraphs`).
/// Without a real measurer there is no layout to mirror: such text refuses.
#[test]
fn text_that_needs_layout_lowers_only_with_a_real_measurer() {
    use crate::painter::element_render::text_needs_legacy;
    let has_real = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some();
    let indented = with_paragraph(area_text("Hello World", 120.0), |w| w.jas_left_indent = Some(12.0));
    assert_eq!(text_needs_legacy(&indented), !has_real, "indented area text lowers exactly where a real measurer exists");
    let mut upper = flat_text(20.0);
    upper.text_transform = "uppercase".into();
    assert_eq!(text_needs_legacy(&upper), !has_real, "uppercase is a layout input");
    // Still legacy, by name, even with a measurer: list markers, and what the
    // per-line draw does not carry (spacing, decoration, glyph rotation).
    let listed = with_paragraph(area_text("Hello World", 120.0), |w| w.jas_list_style = Some("bullet-disc".into()));
    // NODE 28: a list marker lowers with the layout now (see
    // `the_walk_draws_list_markers_as_legacy_does`).
    assert_eq!(text_needs_legacy(&listed), !has_real, "a list marker lowers exactly where a real measurer exists");
    let mut rotated = indented.clone();
    rotated.rotate = "30".into();
    assert_eq!(text_needs_legacy(&rotated), !has_real, "a laid-out rotation takes the plan where a real measurer exists");
    // jas section 432: each feature the per-line draw does not carry never
    // drops. Until 2026-10-20 each REFUSED; since then (the 10-20 sitting, finding 10: what the per-line draw lacks takes the shared plan (`takes_the_runs`)) each takes the
    // plan, which carries them, and only what the plan cannot read refuses.
    // Area text and an indented POINT text both.
    let indented_point = with_paragraph(flat_text(20.0), |w| w.jas_left_indent = Some(12.0));
    for (label, t) in [("area", area_text("Hello World", 120.0)), ("indented point", indented_point)] {
        type Set = fn(&mut crate::geometry::element::TextElem);
        let plan_carries: [(&str, Set); 5] = [
            ("tracking", |t| t.letter_spacing = "0.1em".into()),
            ("kerning", |t| t.kerning = "20".into()),
            ("underline", |t| t.text_decoration = "underline".into()),
            ("line-through", |t| t.text_decoration = "line-through".into()),
            ("rotation", |t| t.rotate = "30".into()),
        ];
        for (name, set) in plan_carries {
            let mut x = t.clone();
            set(&mut x);
            assert_eq!(text_needs_legacy(&x), !has_real, "laid-out {label} text with {name} takes the plan");
        }
        let mut x = t.clone();
        x.baseline_shift = "high".into();
        assert!(text_needs_legacy(&x), "laid-out {label} text with an unreadable baseline shift stays legacy");
    }
}

/// jas section 432: the case transform and small caps run before the layout,
/// as legacy does (`render.rs`, content_str), so the walk draws the
/// transformed string, and a hard break is a layout input too.
#[test]
fn the_walk_lays_out_the_transformed_string() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut lower = flat_text(20.0);
    lower.tspans[0].content = "HeLLo".into();
    lower.text_transform = "lowercase".into();
    assert_eq!(runs_of(lower)[0].0, "hello", "lowercase");
    let mut caps = flat_text(20.0);
    caps.font_variant = "small-caps".into();
    assert_eq!(runs_of(caps)[0].0, "HELLO", "small caps draws uppercase, as legacy does");
    let mut broken = flat_text(20.0);
    broken.tspans[0].content = "Hello
World".into();
    let r = runs_of(broken);
    assert_eq!(r.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["Hello", "World"], "a hard break draws two lines: {r:?}");
    assert!(r[1].2 > r[0].2, "the second line below the first: {r:?}");
    // CONTROL: "none" is the absent value and keeps the one-run path.
    let mut none = flat_text(20.0);
    none.text_transform = "none".into();
    assert_eq!(runs_of(none), vec![("Hello".to_string(), 1.0, 2.0 + 0.8 * 20.0)]);
})
}

/// The layout's own law, mirrored line for line where a measurer exists.
#[test]
fn the_walk_draws_the_paragraph_layout() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let m = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).unwrap();
    let base = runs_of(area_text("Hello World", 300.0));
    assert_eq!(base.len(), 1, "control: one line: {base:?}");
    let (x0, y0) = (base[0].1, base[0].2);
    assert!((x0 - 1.0).abs() < 1e-9, "control: an unindented line starts at x: {base:?}");

    let left = runs_of(with_paragraph(area_text("Hello World", 300.0), |w| w.jas_left_indent = Some(12.0)));
    assert!((left[0].1 - (x0 + 12.0)).abs() < 1e-9, "a left indent moves the line by 12: {left:?}");
    let first = runs_of(with_paragraph(area_text("Hello World", 300.0), |w| w.text_indent = Some(24.0)));
    assert!((first[0].1 - (x0 + 24.0)).abs() < 1e-9, "a first-line indent moves the line by 24: {first:?}");

    let w = m("Hello World");
    let centre = runs_of(with_paragraph(area_text("Hello World", 300.0), |p| {
        p.text_align = Some("justify".into()); p.text_align_last = Some("center".into());
    }));
    assert!((centre[0].1 - (x0 + (300.0 - w) / 2.0)).abs() < 0.5, "justify-center centres the last line: {centre:?} w={w}");
    let right = runs_of(with_paragraph(area_text("Hello World", 300.0), |p| p.text_align = Some("right".into())));
    assert!((right[0].1 - (x0 + 300.0 - w)).abs() < 0.5, "right puts the line at the right edge: {right:?}");

    // Wrapping: a box too narrow for both words draws two lines, one below the other.
    let wrapped = runs_of(area_text("Hello World", m("Hello ").max(m("World")) + 5.0));
    assert_eq!(wrapped.len(), 2, "two lines: {wrapped:?}");
    assert!(wrapped[1].2 > wrapped[0].2, "the second line is below the first: {wrapped:?}");

    // Justify-all stretches the glue: the words are placed one by one, and the
    // last word ends at the right edge.
    let all = runs_of(with_paragraph(area_text("Hello World", 300.0), |p| {
        p.text_align = Some("justify".into()); p.text_align_last = Some("justify".into());
    }));
    assert_eq!(all.len(), 2, "justify-all draws word by word: {all:?}");
    assert!((all[1].1 + m("World") - (x0 + 300.0)).abs() < 0.5, "the last word ends at the right edge: {all:?}");

    let mut upper = flat_text(20.0);
    upper.text_transform = "uppercase".into();
    assert_eq!(runs_of(upper)[0].0, "HELLO", "uppercase draws the transformed string");
    let _ = y0;
})
}

/// CONTROL: plain flat point text keeps its certified one-run path, byte for byte.
#[test]
fn plain_point_text_keeps_one_run() {
    let r = runs_of(flat_text(20.0));
    assert_eq!(r, vec![("Hello".to_string(), 1.0, 2.0 + 0.8 * 20.0)]);
}

/// Row 554 (TYPE_TOOL.md, Where the lines and the caret are): a leading is the
/// distance from one line to the next, and moves no first line. (Node 26 had it
/// put the first baseline at `0.8 x leading`, as legacy then did.)
#[test]
fn a_set_leading_moves_the_second_line_and_not_the_first() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut t = flat_text(20.0);
    t.line_height = "24pt".into();
    t.tspans[0].content = "Hello\nthere".into();
    let r = runs_of(t);
    assert_eq!(r.len(), 2, "{r:?}");
    assert!((r[0].2 - (2.0 + 0.8 * 20.0)).abs() < 1e-9, "the first at y + 0.8 x size: {r:?}");
    assert!((r[1].2 - r[0].2 - 24.0).abs() < 1e-9, "the second a leading further down: {r:?}");
})
}

/// The router side: a leading is a layout input wherever a real measurer exists.
#[test]
fn a_set_leading_needs_the_layout() {
    let mut t = flat_text(20.0);
    t.line_height = "24pt".into();
    assert!(crate::painter::element_render::needs_layout(&t));
    assert!(!crate::painter::element_render::needs_layout(&flat_text(20.0)), "control: no leading, no layout");
}

/// Every text run the walk emits, as `(text, size, x, y)`.
fn sized_runs(t: crate::geometry::element::TextElem) -> Vec<(String, f64, f64, f64)> {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    rec.commands().iter().filter_map(|c| match c {
        Command::DrawTextRun { run: crate::painter::TextRun::FastRun { text, size, x, y, .. }, .. } => Some((text.clone(), *size, *x, *y)),
        _ => None,
    }).collect()
}

/// ⭐ NODE 27 (jas section 440): a flat text's baseline shift, as legacy
/// draws it (`canvas/render.rs`, flat branch): `super` at 0.7 x size and
/// 0.35 x size up, `sub` at 0.7 x size and 0.2 x size down, `Npt` N up at full
/// size. The scaled size feeds the measurer and the auto leading; the first
/// baseline is 0.8 x the element's own size and the shift is added on top. Three refusals (character.baseline_shift, superscript, subscript)
/// shared this one cause.
#[test]
fn the_walk_draws_a_baseline_shift_as_legacy_does() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let y = 2.0;
    for (shift, size, baseline) in [
        ("super", 14.0, y + 0.8 * 20.0 - 0.35 * 20.0),
        ("sub", 14.0, y + 0.8 * 20.0 + 0.2 * 20.0),
        ("5pt", 20.0, y + 0.8 * 20.0 - 5.0),
    ] {
        let mut t = flat_text(20.0);
        t.baseline_shift = shift.into();
        let r = sized_runs(t);
        assert_eq!(r.len(), 1, "{shift}: {r:?}");
        assert!((r[0].1 - size).abs() < 1e-9, "{shift}: drawn at size {size}: {r:?}");
        assert!((r[0].3 - baseline).abs() < 1e-9, "{shift}: the baseline at {baseline}: {r:?}");
    }
})
}

/// The router: a readable baseline shift lowers where a real measurer exists;
/// an unreadable one stays legacy (legacy would draw it as no shift, and the
/// walk must not guess). A tspan-level shift on segmented text stays legacy.
#[test]
fn a_readable_baseline_shift_lowers_with_a_real_measurer() {
    use crate::painter::element_render::text_needs_legacy;
    let has_real = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some();
    for shift in ["super", "sub", "5pt"] {
        let mut t = flat_text(20.0);
        t.baseline_shift = shift.into();
        assert_eq!(text_needs_legacy(&t), !has_real, "{shift} lowers exactly where a real measurer exists");
    }
    let mut bad = flat_text(20.0);
    bad.baseline_shift = "high".into();
    assert!(text_needs_legacy(&bad), "an unreadable shift stays legacy");
    let mut decorated = flat_text(20.0);
    decorated.baseline_shift = "super".into();
    decorated.text_decoration = "underline".into();
    // Since 2026-10-20 (the 10-20 sitting, finding 10: what the per-line draw lacks takes the shared plan (`takes_the_runs`)), whose decoration lines sit on the shifted baseline.
    assert_eq!(text_needs_legacy(&decorated), !has_real, "a shifted decoration takes the plan where a real measurer exists");
}

/// ⭐ NODE 28 (flask section 441): list markers, legacy's Phase 6 pass
/// (`canvas/render.rs`): every sub-paragraph start (the first line, and any
/// line after a hard break) of a list paragraph draws
/// `marker_text(style, counter)` at `x + left_indent` on that line's baseline.
/// Consecutive same-style `num-*` sub-paragraphs count up; anything else
/// resets. The body is pushed right by the layout's marker gap.
#[test]
fn the_walk_draws_list_markers_as_legacy_does() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    use crate::algorithms::text_layout_paragraph::marker_text;
    let bullets = runs_of(with_paragraph(area_text("Hello World", 300.0), |w| w.jas_list_style = Some("bullet-disc".into())));
    let body = bullets.iter().find(|r| r.0 == "Hello World").expect("the body line");
    let marker = bullets.iter().find(|r| r.0 == marker_text("bullet-disc", 0)).unwrap_or_else(|| panic!("a bullet: {bullets:?}"));
    assert!((marker.1 - 1.0).abs() < 1e-9, "the bullet at x + left_indent: {bullets:?}");
    assert!((marker.2 - body.2).abs() < 1e-9, "on the line's baseline: {bullets:?}");
    assert!(body.1 > marker.1 + 1.0, "the body pushed right by the marker gap: {bullets:?}");

    let mut numbered = with_paragraph(area_text("", 300.0), |w| {
        w.jas_list_style = Some("num-decimal".into());
        w.jas_left_indent = Some(10.0);
    });
    numbered.tspans[1].content = "one
two".into();
    let r = runs_of(numbered);
    let one = r.iter().find(|x| x.0 == marker_text("num-decimal", 1)).unwrap_or_else(|| panic!("1: {r:?}"));
    let two = r.iter().find(|x| x.0 == marker_text("num-decimal", 2)).unwrap_or_else(|| panic!("2: {r:?}"));
    assert!((one.1 - 11.0).abs() < 1e-9 && (two.1 - 11.0).abs() < 1e-9, "each at x + left_indent: {r:?}");
    assert!(two.2 > one.2, "the second sub-paragraph's marker on the second line: {r:?}");

    // CONTROL: no list style, no marker.
    let plain = runs_of(with_paragraph(area_text("Hello World", 300.0), |w| w.jas_left_indent = Some(10.0)));
    assert_eq!(plain.len(), 1, "{plain:?}");
})
}

// ── NODE 33 (jas section 454): the walk's half of the shared laid-out-runs plan ──

/// Area text with styled runs: wrapper, plain, bold, plain, in a `width` box.
fn styled_area(width: f64) -> crate::geometry::element::TextElem {
    let mut e = crate::geometry::element::TextElem::from_string(
        1.0, 2.0, "", "Arial", 20.0, "normal", "normal", "none", width, 200.0, None, None,
        common(),
    );
    e.fill = fill(Color::BLACK);
    let mut w = crate::geometry::tspan::Tspan::default();
    w.jas_role = Some("paragraph".into());
    e.tspans = vec![w, tspan("One fine day ", None, None), tspan("extraordinarily patiently", Some("bold"), None), tspan(" sat", None, None)];
    e
}

/// Every run as `(text, font, x, y)`.
fn font_runs(t: crate::geometry::element::TextElem) -> Vec<(String, String, f64, f64)> {
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(t), 1.0);
    rec.commands().iter().filter_map(|c| match c {
        Command::DrawTextRun { run: crate::painter::TextRun::FastRun { text, font, x, y, .. }, .. } => Some((text.clone(), font.clone(), *x, *y)),
        _ => None,
    }).collect()
}

/// ⛔ THE DEFECT, frozen as paragraph.align_center_styled_wrap: non-flat AREA
/// text took the segmented lowering, ONE baseline at y + 0.8 x size, no wrap,
/// so Align center moved nothing. Through the shared plan, each character is
/// measured in its tspan's font, the content is laid out once
/// (`layout_with_paragraphs_widths`), and each line is drawn as its runs
/// (`text_runs::line_runs`), each run in its own tspan's font.
#[test]
fn styled_area_text_wraps_and_draws_each_run_in_its_font() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let wide = font_runs(styled_area(2000.0));
    let ys: std::collections::BTreeSet<i64> = wide.iter().map(|r| (r.3 * 1000.0) as i64).collect();
    assert_eq!(ys.len(), 1, "control: a wide box is one line: {wide:?}");
    let narrow = font_runs(styled_area(140.0));
    let ys: std::collections::BTreeSet<i64> = narrow.iter().map(|r| (r.3 * 1000.0) as i64).collect();
    assert!(ys.len() >= 2, "a narrow box wraps the styled text onto several lines: {narrow:?}");
    assert!(narrow.iter().any(|r| r.1.contains("bold") && r.0.contains("extraordinarily")), "the bold run draws in its own font: {narrow:?}");
    assert!(narrow.iter().filter(|r| !r.1.contains("bold")).all(|r| !r.0.contains("extraordinarily")), "and only the bold run does: {narrow:?}");
    // Each run starts where the characters before it end, EACH MEASURED IN ITS
    // OWN TSPAN'S FONT: " sat" sits after the plain run and the BOLD run.
    let plain = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).unwrap();
    let bold = crate::text_measure::try_make_measurer("normal bold Arial", 20.0).unwrap();
    let per_char = |m: &dyn Fn(&str) -> f64, s: &str| s.chars().map(|c| m(&c.to_string())).sum::<f64>();
    let want = 1.0 + per_char(&*plain, "One fine day ") + per_char(&*bold, "extraordinarily patiently");
    let sat = wide.iter().find(|r| r.0 == " sat").expect("the last run");
    assert!((sat.2 - want).abs() < 1e-6, "the last run at the per-font sum: {} vs {want}", sat.2);
    // A centred paragraph moves its first line right of the box's left edge.
    let mut centred = styled_area(2000.0);
    centred.tspans[0].text_align = Some("center".into());
    let c = font_runs(centred);
    assert!(c[0].2 > wide[0].2 + 1.0, "Align center moves the line: {:?} vs {:?}", c[0], wide[0]);
})
}

/// The router: non-flat area text lowers through the runs path where every
/// tspan's font measures; what that first cut does not draw stays legacy, by
/// name (jas section 454's scope, and the draw's own limits).
#[test]
fn styled_area_text_lowers_only_where_the_runs_path_draws_it() {
    use crate::painter::element_render::text_needs_legacy;
    let has_real = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some();
    assert_eq!(text_needs_legacy(&styled_area(140.0)), !has_real, "styled area text lowers exactly where a real measurer exists");
    type Set = fn(&mut crate::geometry::element::TextElem);
    let cases: [(&str, Set); 2] = [
        ("a kerning that does not read", |e| e.kerning = "tight".into()),
        ("a baseline shift that does not read", |e| e.baseline_shift = "high".into()),
    ];
    for (name, set) in cases {
        let mut e = styled_area(140.0);
        set(&mut e);
        assert!(text_needs_legacy(&e), "styled area text with {name} stays legacy");
    }
}

/// The plan's exclusions with no measurer in them, which the legacy canvas
/// routes by: on every platform, styled area text is admitted and each named
/// exclusion keeps it out. (The router arm above can see these only where a
/// real measurer exists, so off Windows it reads `true` for all of them.)
#[test]
fn the_plan_excludes_the_same_cases_on_every_platform() {
    use crate::painter::element_render::{needs_layout, runs_plan_excludes};
    assert!(needs_layout(&styled_area(140.0)) && !runs_plan_excludes(&styled_area(140.0)), "styled area text takes the plan");
    type Set = fn(&mut crate::geometry::element::TextElem);
    let cases: [(&str, Set); 4] = [
        ("a kerning that does not read", |e| e.kerning = "tight".into()),
        ("a baseline shift that does not read", |e| e.baseline_shift = "high".into()),
        ("a scale that does not read", |e| e.horizontal_scale = "wide".into()),
        ("a rotation that does not read", |e| e.rotate = "tilt".into()),
    ];
    // The plan draws a justified or hyphenated paragraph (it cuts a
    // stretched line into words and adds the hyphen), so neither excludes.
    type Admit = fn(&mut crate::geometry::element::TextElem);
    let admitted: [(&str, Admit); 23] = [
        // A decoration beside a shift or a turn: it is drawn in its glyph's
        // frame (TSPAN.md "Decoration beside a shift or a turn"), which the
        // plan's decoration lines draw.
        ("a shifted tspan's own decoration", |e| {
            e.tspans[2].baseline_shift = Some(3.0);
            e.tspans[2].text_decoration = Some(vec!["underline".into()]);
        }),
        ("a shifted tspan's inherited decoration", |e| {
            e.tspans[2].baseline_shift = Some(3.0);
            e.text_decoration = "line-through".into();
        }),
        ("a rotated tspan's decoration", |e| {
            e.tspans[2].rotate = Some(10.0);
            e.text_decoration = "underline".into();
        }),
        ("an element rotation with a tspan's decoration", |e| {
            e.rotate = "20".into();
            e.tspans[1].text_decoration = Some(vec!["underline".into()]);
        }),
        ("an element rotation with its own decoration", |e| {
            e.rotate = "20".into();
            e.text_decoration = "line-through".into();
        }),
        ("a horizontal scale", |e| e.horizontal_scale = "150".into()),
        ("a vertical scale", |e| e.vertical_scale = "80".into()),
        ("an element rotation", |e| e.rotate = "20".into()),
        ("a tspan's rotate", |e| e.tspans[2].rotate = Some(10.0)),
        ("an anchor", |e| e.text_anchor = "middle".into()),
        ("a tspan's baseline shift", |e| e.tspans[2].baseline_shift = Some(3.0)),
        ("a shifted tspan beside a decorated one", |e| {
            e.tspans[2].baseline_shift = Some(3.0);
            e.tspans[1].text_decoration = Some(vec!["underline".into()]);
        }),
        ("tracking", |e| e.letter_spacing = "0.1em".into()),
        ("numeric kerning", |e| e.kerning = "0.05em".into()),
        ("a super baseline shift", |e| e.baseline_shift = "super".into()),
        ("a numeric baseline shift", |e| e.baseline_shift = "3pt".into()),
        ("a case transform", |e| e.text_transform = "uppercase".into()),
        ("small caps", |e| e.font_variant = "small-caps".into()),
        ("a per-tspan size", |e| e.tspans[2].font_size = Some(30.0)),
        ("justify", |e| e.tspans[0].text_align = Some("justify".into())),
        ("hyphenation", |e| e.tspans[0].jas_hyphenate = Some(true)),
        ("an element decoration", |e| e.text_decoration = "underline".into()),
        ("a tspan decoration", |e| e.tspans[2].text_decoration = Some(vec!["line-through".into()])),
    ];
    for (name, set) in admitted {
        let mut e = styled_area(140.0);
        set(&mut e);
        assert!(!runs_plan_excludes(&e), "styled area text with {name} takes the plan");
    }
    for (name, set) in cases {
        let mut e = styled_area(140.0);
        set(&mut e);
        assert!(runs_plan_excludes(&e), "styled area text with {name} is excluded from the plan");
    }
    // An anchor on POINT text is drawn too (the plan moves each line by its
    // width): two lines of styled point text, centred.
    let mut point = styled_area(140.0);
    (point.width, point.height) = (0.0, 0.0);
    point.tspans[1].content = "One\nfine day ".into();
    point.text_anchor = "middle".into();
    assert!(needs_layout(&point) && !runs_plan_excludes(&point), "anchored point text takes the plan");
}

/// Styled POINT text with a turn takes the plan, which turns EACH glyph about
/// its own origin (TSPAN.md "Rotation"); the segmented path turned a range as
/// ONE block about its first glyph, and ignored the element's rotation. Only
/// the turned case moves: styled point text without a turn keeps the
/// segmented path, and FLAT text is not touched.
#[test]
fn styled_point_text_with_a_turn_takes_the_plan() {
    use crate::painter::element_render::{needs_layout, runs_plan_excludes};
    let point = || {
        let mut e = styled_area(140.0);
        (e.width, e.height) = (0.0, 0.0);
        e
    };
    let plain = point();
    assert!(!plain.is_area_text() && !plain.render_is_flat(), "precondition: styled point text");
    assert!(!needs_layout(&plain), "CONTROL: styled point text without a turn keeps the segmented path");
    let mut range = point();
    range.tspans[2].rotate = Some(30.0);
    assert!(needs_layout(&range) && !runs_plan_excludes(&range), "a turned range takes the plan");
    let mut whole = point();
    whole.rotate = "20".into();
    assert!(needs_layout(&whole) && !runs_plan_excludes(&whole), "a turned element takes the plan");
    let mut zero = point();
    zero.tspans[2].rotate = Some(0.0);
    assert!(!needs_layout(&zero), "a zero turn is no turn");
    // FLAT text with a turn is not routed by this clause.
    let mut flat = crate::geometry::element::TextElem::from_string(
        1.0, 2.0, "flat", "Arial", 20.0, "normal", "normal", "none", 0.0, 0.0, None, None,
        Default::default(),
    );
    flat.rotate = "20".into();
    assert!(flat.render_is_flat() && !needs_layout(&flat), "flat text is untouched");
}

/// The walk strokes the plan's decoration lines: a tspan's underline is one
/// horizontal stroke under its run, at baseline + 0.12 x size, ending where
/// the run's measured width ends.
#[test]
fn a_styled_runs_underline_is_stroked_under_it() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut e = styled_area(2000.0);
    e.tspans[2].text_decoration = Some(vec!["underline".into()]);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(e.clone()), 1.0);
    let strokes: Vec<(f64, f64, f64)> = rec.commands().iter().filter_map(|c| match c {
        Command::StrokePath { path, .. } => match path.as_slice() {
            [PathCommand::MoveTo { x: x0, y }, PathCommand::LineTo { x: x1, .. }] => Some((*x0, *x1, *y)),
            _ => None,
        },
        _ => None,
    }).collect();
    assert_eq!(strokes.len(), 1, "one underline: {strokes:?}");
    let runs = font_runs(e);
    let bold = runs.iter().find(|r| r.0 == "extraordinarily patiently").expect("the bold run");
    let m = crate::text_measure::try_make_measurer("normal bold Arial", 20.0).unwrap();
    let w: f64 = "extraordinarily patiently".chars().map(|c| m(&c.to_string())).sum();
    assert!((strokes[0].0 - bold.2).abs() < 1e-6 && (strokes[0].1 - (bold.2 + w)).abs() < 1e-6, "{strokes:?} vs {bold:?}");
    assert!((strokes[0].2 - (bold.3 + 20.0 * 0.12)).abs() < 1e-6, "{strokes:?}");
})
}

/// Row 624: a decoration line takes the fill colour and opacity of whoever
/// declares `text-decoration` — the word's when the tspan declares it, the
/// element's when inherited, one of each when both declare it — on both the
/// runs path and the segmented (`dx`) path, including when the element itself
/// has `fill: None`.
#[test]
fn row624_decoration_colour_follows_whoever_declares_text_decoration() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
        let blue = Color::new(0.0, 0.0, 1.0, 1.0);
        let red = Color::new(1.0, 0.0, 0.0, 1.0);
        let deco_brushes = |e: &crate::geometry::element::TextElem| -> Vec<(Brush, f64)> {
            let mut rec = RecordingPainter::new();
            emit_element(&mut rec, &Element::Text(e.clone()), 1.0);
            rec.commands().iter().filter_map(|c| match c {
                Command::StrokePath { brush, paint_alpha, .. } => Some((brush.clone(), *paint_alpha)),
                _ => None,
            }).collect()
        };
        let make = |elem_fill: Option<Fill>, elem_deco: &str, tspan_deco: Option<Vec<String>>, dx: Option<f64>| {
            let mut e = styled_area(2000.0);
            e.fill = elem_fill;
            e.text_decoration = elem_deco.into();
            e.tspans[2].fill = Some(crate::geometry::tspan::TspanFill::Paint(Fill { color: red, opacity: 0.5 }));
            e.tspans[2].text_decoration = tspan_deco;
            e.tspans[2].dx = dx;
            e
        };
        // 1. Word declares underline -> red at 0.5 opacity.
        let word_only = make(Some(Fill::new(blue)), "none", Some(vec!["underline".into()]), None);
        assert_eq!(deco_brushes(&word_only), vec![(Brush::Solid(red), 0.5)], "word declares underline");
        // 2. Text declares underline -> blue across the whole line.
        let text_only = make(Some(Fill::new(blue)), "underline", None, None);
        assert_eq!(deco_brushes(&text_only), vec![(Brush::Solid(blue), 1.0)], "text declares underline");
        // 3. Both declare underline -> blue, then red, then blue (three pieces, not merged).
        let both = make(Some(Fill::new(blue)), "underline", Some(vec!["underline".into()]), None);
        assert_eq!(
            deco_brushes(&both),
            vec![(Brush::Solid(blue), 1.0), (Brush::Solid(red), 0.5), (Brush::Solid(blue), 1.0)],
            "both declare underline"
        );
        // 4. Segmented (`dx`) path (point text: width=0, height=0): word declares
        //    line-through -> red at 0.5 opacity; text declares underline -> blue
        //    across all three non-empty runs (kills "always word's fill").
        let mut nudged = make(Some(Fill::new(blue)), "none", Some(vec!["line-through".into()]), Some(0.5));
        (nudged.width, nudged.height) = (0.0, 0.0);
        assert_eq!(deco_brushes(&nudged), vec![(Brush::Solid(red), 0.5)], "segmented dx word declares strike");
        let mut nudged_text = make(Some(Fill::new(blue)), "underline", None, Some(0.5));
        (nudged_text.width, nudged_text.height) = (0.0, 0.0);
        assert_eq!(
            deco_brushes(&nudged_text),
            vec![(Brush::Solid(blue), 1.0), (Brush::Solid(blue), 1.0), (Brush::Solid(blue), 1.0)],
            "segmented dx text declares underline"
        );
        // 5. Unfilled text (`fill: None`): coloured word's own underline still draws in red.
        let unfilled = make(None, "none", Some(vec!["underline".into()]), None);
        assert_eq!(deco_brushes(&unfilled), vec![(Brush::Solid(red), 0.5)], "unfilled text with coloured underlined word");
    })
}

/// The walk draws a tspan's own baseline shift: its run sits `shift` above the
/// line's baseline (y down), the other runs on it, and the x does not move.
#[test]
fn a_tspans_own_baseline_shift_raises_its_run() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let plain = font_runs(styled_area(2000.0));
    let mut e = styled_area(2000.0);
    e.tspans[2].baseline_shift = Some(3.0);
    let runs = font_runs(e);
    assert_eq!(runs.len(), plain.len(), "{runs:?}");
    assert!(runs.iter().any(|r| r.0 == "extraordinarily patiently"), "the shifted run is drawn: {runs:?}");
    for (r, p) in runs.iter().zip(&plain) {
        let want = if r.0 == "extraordinarily patiently" { p.3 - 3.0 } else { p.3 };
        assert!((r.2 - p.2).abs() < 1e-9 && (r.3 - want).abs() < 1e-9, "{r:?} vs {p:?}");
    }
})
}

/// The same in a line of point text (`x²`), which the single-baseline lowering
/// draws when nothing is raised: raising one tspan moves that run up and
/// nothing else, so the two lowerings agree on every other run.
#[test]
fn a_raised_tspan_in_point_text_moves_up_and_nothing_else_moves() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let runs = |shift: Option<f64>| {
        let mut second = tspan("2", None, Some(6.0));
        second.baseline_shift = shift;
        let Element::Text(t) = segmented(vec![tspan("x", None, None), second, tspan(" + 1", None, None)]) else { panic!("a text") };
        font_runs(t)
    };
    let (plain, raised) = (runs(None), runs(Some(3.0)));
    assert_eq!(raised.len(), plain.len(), "{raised:?} vs {plain:?}");
    for (r, p) in raised.iter().zip(&plain) {
        let want = if r.0 == "2" { p.3 - 3.0 } else { p.3 };
        assert!(r.0 == p.0 && (r.2 - p.2).abs() < 1e-6 && (r.3 - want).abs() < 1e-6, "{r:?} vs {p:?}");
    }
})
}

/// The walk draws a tspan's own rotation one glyph per frame: " sat" rotated
/// 15 degrees draws four glyphs, each a run at (0, 0) inside a
/// `translate(x, baseline) · rotate(15°)` frame, the frames' x increasing and
/// sharing the line's baseline; the unrotated runs draw outside any frame.
#[test]
fn a_tspans_own_rotation_draws_each_glyph_in_a_rotated_frame() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut e = styled_area(2000.0);
    e.tspans[3].rotate = Some(15.0);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(e), 1.0);
    let (sin, cos) = 15f64.to_radians().sin_cos();
    let mut frames = Vec::new();
    let cmds = rec.commands();
    for (i, c) in cmds.iter().enumerate() {
        if let Command::PushState { transform: t } = c {
            if (t.a - cos).abs() < 1e-12 && (t.b - sin).abs() < 1e-12 {
                match &cmds[i + 1] {
                    Command::DrawTextRun { run: crate::painter::TextRun::FastRun { text, x, y, .. }, .. } => {
                        assert_eq!((*x, *y), (0.0, 0.0));
                        frames.push((text.clone(), t.e, t.f));
                    }
                    other => panic!("a rotated frame draws its glyph next: {other:?}"),
                }
                assert!(matches!(cmds[i + 2], Command::PopState), "and closes");
            }
        }
    }
    let texts: Vec<&str> = frames.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(texts, [" ", "s", "a", "t"], "{frames:?}");
    assert!(frames.windows(2).all(|w| w[1].1 > w[0].1 && w[1].2 == w[0].2), "{frames:?}");
})
}

/// The walk strokes a decoration in its glyph's frame (TSPAN.md
/// "Decoration beside a shift or a turn"): under " sat" turned 15 degrees, the
/// element's underline is four pieces, each a stroke at (0, 0.12 x size) in a
/// `translate(x, baseline) · rotate(15°)` frame at its glyph's own origin; and
/// under a tspan raised 3 pt, that run's piece is 3 above the others.
#[test]
fn a_decoration_is_stroked_in_its_glyphs_frame() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut e = styled_area(2000.0);
    e.text_decoration = "underline".into();
    e.tspans[3].rotate = Some(15.0);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(e), 1.0);
    let (sin, cos) = 15f64.to_radians().sin_cos();
    let cmds = rec.commands();
    let (mut glyphs, mut pieces) = (Vec::new(), Vec::new());
    for (i, c) in cmds.iter().enumerate() {
        let Command::PushState { transform: t } = c else { continue };
        if (t.a - cos).abs() > 1e-12 || (t.b - sin).abs() > 1e-12 { continue; }
        match &cmds[i + 1] {
            Command::DrawTextRun { .. } => glyphs.push((t.e, t.f)),
            Command::StrokePath { path, .. } => match path.as_slice() {
                [PathCommand::MoveTo { x: x0, y: y0 }, PathCommand::LineTo { x: w, y: y1 }] => {
                    assert!(*x0 == 0.0 && (y0 - 20.0 * 0.12).abs() < 1e-9 && y0 == y1 && *w > 0.0, "{path:?}");
                    pieces.push((t.e, t.f));
                }
                other => panic!("a turned piece is one stroke from its origin: {other:?}"),
            },
            other => panic!("a turned frame draws a glyph or a piece: {other:?}"),
        }
        assert!(matches!(cmds[i + 2], Command::PopState), "and closes");
    }
    assert_eq!(glyphs.len(), 4, "{glyphs:?}");
    assert_eq!(pieces, glyphs, "each piece turns about its own glyph's origin");
    // CONTROL beside it: a tspan raised 3 pt; its piece is 3 above the others.
    let mut raised = styled_area(2000.0);
    raised.text_decoration = "underline".into();
    raised.tspans[2].baseline_shift = Some(3.0);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(raised), 1.0);
    let ys: Vec<f64> = rec.commands().iter().filter_map(|c| match c {
        Command::StrokePath { path, .. } => match path.as_slice() {
            [PathCommand::MoveTo { y, .. }, PathCommand::LineTo { .. }] => Some(*y),
            _ => None,
        },
        _ => None,
    }).collect();
    assert_eq!(ys.len(), 3, "three pieces: {ys:?}");
    assert!((ys[0] - ys[2]).abs() < 1e-9 && (ys[1] - (ys[0] - 3.0)).abs() < 1e-9, "{ys:?}");
})
}

/// The walk turns EACH glyph of a turned range on POINT text in its own
/// frame, as it does on area text: " sat" turned 15 degrees on point text
/// draws four glyph frames, x increasing on one baseline. (The segmented
/// lowering refused a tspan's `rotate`; the web canvas's legacy path turned
/// the range as one block, measured in pixels by
/// `a_turned_range_on_point_text_turns_each_glyph`.)
#[test]
fn a_turned_range_on_point_text_draws_each_glyph_in_its_own_frame() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let mut e = styled_area(2000.0);
    (e.width, e.height) = (0.0, 0.0);
    e.tspans[3].rotate = Some(15.0);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(e), 1.0);
    let (sin, cos) = 15f64.to_radians().sin_cos();
    let cmds = rec.commands();
    let mut frames = Vec::new();
    for (i, c) in cmds.iter().enumerate() {
        if let Command::PushState { transform: t } = c {
            if (t.a - cos).abs() < 1e-12 && (t.b - sin).abs() < 1e-12 {
                if let Command::DrawTextRun { run: crate::painter::TextRun::FastRun { text, .. }, .. } = &cmds[i + 1] {
                    frames.push((text.clone(), t.e, t.f));
                }
            }
        }
    }
    let texts: Vec<&str> = frames.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(texts, [" ", "s", "a", "t"], "{frames:?}");
    assert!(frames.windows(2).all(|w| w[1].1 > w[0].1 && w[1].2 == w[0].2), "{frames:?}");
})
}

/// The walk draws styled text's scale in the flat arm's frame around the whole
/// plan: a 150 % x 80 % scale pushes `scale(1.5, 0.8)` about the box's
/// top-left before the first run, every run inside it at its unscaled
/// position, and pops it after the last.
#[test]
fn styled_texts_scale_is_one_frame_around_the_plan() {
    crate::text_measure::on_a_page(crate::text_measure::page_measurer, || {
    let plain = font_runs(styled_area(2000.0));
    let mut e = styled_area(2000.0);
    e.horizontal_scale = "150".into();
    e.vertical_scale = "80".into();
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Text(e.clone()), 1.0);
    let cmds = rec.commands();
    let first_run = cmds.iter().position(|c| matches!(c, Command::DrawTextRun { .. })).expect("a run is drawn");
    let push = cmds[..first_run].iter().rposition(|c| matches!(c, Command::PushState { .. })).expect("a frame before the runs");
    match &cmds[push] {
        Command::PushState { transform: t } => {
            assert_eq!((t.a, t.b, t.c, t.d), (1.5, 0.0, 0.0, 0.8));
            assert!((t.e - (e.x - 1.5 * e.x)).abs() < 1e-12 && (t.f - (e.y - 0.8 * e.y)).abs() < 1e-12, "{t:?}");
        }
        _ => unreachable!(),
    }
    let last_run = cmds.iter().rposition(|c| matches!(c, Command::DrawTextRun { .. })).unwrap();
    assert!(cmds[last_run..].iter().any(|c| matches!(c, Command::PopState)), "the frame closes after the last run");
    assert_eq!(font_runs(e), plain, "the runs inside the frame are the unscaled runs");
})
}

/// ⭐ A STACKED STYLE TAKES THE PLAN (the 10-20 feel sitting, finding 10,
/// measured on the box as 1,223 `DOCUMENT INCOMPLETE` repaints). A baseline
/// shift, a case or a leading makes flat text `needs_layout`, and the per-line
/// draw that lays it out carries no decoration, spacing or glyph rotation, so
/// superscript + underline went to legacy and the Windows walk refused the
/// WHOLE frame. What the line draw cannot carry now takes the shared plan,
/// which draws all three; what it can carry keeps the line draw, so no frame
/// at a single style moves. A host has no measurer of its own; a page lends one.
#[test]
fn a_flat_laid_out_text_with_what_the_line_draw_lacks_takes_the_plan() {
    use super::{takes_the_runs, text_needs_legacy};
    let refused = |t: &crate::geometry::element::TextElem| crate::text_measure::on_a_page(crate::text_measure::page_measurer, || text_needs_legacy(t));
    let has_real = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).is_some();
    let svg = std::fs::read_to_string("../test_fixtures/svg/text_basic.svg").expect("fixture");
    let doc = crate::geometry::svg::svg_to_document(&svg);
    let base = match &doc.layers[0] {
        Element::Layer(l) => match &*l.children[0] {
            Element::Text(t) => t.clone(),
            other => panic!("expected Text, got {other:?}"),
        },
        other => panic!("expected Layer, got {other:?}"),
    };
    let with = |f: &dyn Fn(&mut crate::geometry::element::TextElem)| { let mut t = base.clone(); f(&mut t); t };
    let sup = with(&|t| t.baseline_shift = "super".into());
    assert!(super::needs_layout(&sup) && sup.render_is_flat(), "the subject: flat text the shift lays out");
    // What the line draw carries keeps it: superscript alone, all caps under a shift.
    for t in [sup.clone(), with(&|t| { t.baseline_shift = "super".into(); t.text_transform = "uppercase".into(); })] {
        assert_eq!((takes_the_runs(&t), refused(&t)), (false, false));
    }
    // What it lacks takes the plan: a decoration, a glyph rotation, tracking.
    for (name, t) in [
        ("super + underline", with(&|t| { t.baseline_shift = "super".into(); t.text_decoration = "underline".into(); })),
        ("sub + line-through", with(&|t| { t.baseline_shift = "sub".into(); t.text_decoration = "line-through".into(); })),
        ("shift + rotation", with(&|t| { t.baseline_shift = "4pt".into(); t.rotate = "30".into(); })),
        ("caps + underline", with(&|t| { t.text_transform = "uppercase".into(); t.text_decoration = "underline".into(); })),
        ("super + tracking", with(&|t| { t.baseline_shift = "super".into(); t.letter_spacing = "0.1em".into(); })),
        ("a frame + underline", with(&|t| { (t.width, t.height) = (200.0, 100.0); t.text_decoration = "underline".into(); })),
    ] {
        assert_eq!((takes_the_runs(&t), refused(&t)), (true, false), "{name}");
        // And without a real measurer nothing lowers: the layout breaks by widths.
        assert_eq!(text_needs_legacy(&t), !has_real, "{name}, no measurer");
    }
    // What neither draws stays legacy: a shift that does not read.
    assert!(refused(&with(&|t| { t.baseline_shift = "high".into(); t.text_decoration = "underline".into(); })));
    assert!(refused(&with(&|t| { t.baseline_shift = "super".into(); t.rotate = "a bit".into(); })));
    // Nor tracking the plan cannot read (`runs_plan_excludes`), which the line
    // draw lacks too.
    let unread = with(&|t| { t.baseline_shift = "super".into(); t.letter_spacing = "wide".into(); });
    assert!(super::runs_plan_excludes(&unread), "the subject: the plan refuses it");
    assert!(refused(&unread));
}

/// STATUS-jas row 195: an unmasked leaf with a non-Normal mode is emitted under
/// `push_group(1.0, mode)`, so a backend that cannot composite a group blend
/// would discard it silently. The router refuses to route it there, as it does
/// for a masked non-Normal element without `NonNormalBlend`. One variable: the
/// SAME element routes the moment the capability arrives, and a Normal one
/// never needed it.
#[test]
fn an_unmasked_blended_leaf_needs_a_backend_that_composites_group_blends() {
    let mut r = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    r.common_mut().mode = crate::painter::BlendMode::Multiply;
    let without = Capability::ALL.into_iter()
        .filter(|c| *c != Capability::NonNormalGroupBlend)
        .fold(Caps::NONE, Caps::with);
    assert!(element_needs_legacy(&r, without), "a dropped Multiply must not route");
    assert!(!element_needs_legacy(&r, all_caps()), "the same element routes with the capability");
    let normal = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), None);
    assert!(!element_needs_legacy(&normal, without), "a Normal leaf never needed it");
    // One that may paint a place twice takes a layer, and needs what a layer needs.
    let mut both = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), Some(stroke(Color::BLACK, 2.0)));
    both.common_mut().mode = crate::painter::BlendMode::Multiply;
    assert!(!element_needs_legacy(&both, without));
    for cap in [Capability::IsolatedLayers, Capability::NonNormalBlend] {
        let without = Capability::ALL.into_iter().filter(|c| *c != cap).fold(Caps::NONE, Caps::with);
        assert!(element_needs_legacy(&both, without), "{cap:?}");
        assert!(!element_needs_legacy(&r, without), "one paint needs no layer: {cap:?}");
    }
}

/// What is drawn apart before it is blended: anything that may paint one place
/// twice, kind by kind, and nothing else.
#[test]
fn what_may_paint_a_place_twice() {
    use crate::geometry::element::may_paint_a_place_twice as twice;
    let (f, s) = (fill(Color::BLACK), Some(stroke(Color::BLACK, 2.0)));
    let square = |f, s| rect(0.0, 0.0, 10.0, 10.0, f, s);
    assert!(!twice(&square(f, None)) && !twice(&square(None, s)), "one paint");
    assert!(twice(&square(f, s)), "a stroke over a fill");
    let graded = |fill_too: bool, stroke_too: bool| {
        let mut e = square(None, None);
        if let Element::Rect(r) = &mut e {
            r.fill_gradient = fill_too.then(|| linear_grad(0.0));
            r.stroke_gradient = stroke_too.then(|| linear_grad(0.0));
        }
        e
    };
    assert!(!twice(&graded(true, false)) && !twice(&graded(false, true)) && twice(&graded(true, true)), "gradients are paints");
    let line = |arrow: Arrowhead| {
        let mut st = stroke(Color::BLACK, 2.0);
        st.end_arrow = arrow;
        Element::Line(LineElem { x1: 0.0, y1: 0.0, x2: 9.0, y2: 0.0, stroke: Some(st), width_points: vec![], common: common(), stroke_gradient: None })
    };
    assert!(!twice(&line(Arrowhead::None)) && twice(&line(Arrowhead::SimpleArrow)), "a head over its line");
    for (name, doc) in reference_docs() {
        for e in &doc {
            if matches!(e, Element::Group(_) | Element::Layer(_) | Element::Text(_) | Element::TextPath(_)) { assert!(twice(e), "{name}"); }
        }
    }
    let copy = Element::Live(LiveVariant::Reference(ReferenceElem::new(ElementRef("o".into()), common())));
    assert!(twice(&copy), "a live copy may be of any of these");
}

/// What is drawn apart and put down once: what blends or fades, and may paint
/// one place twice; a group round one thing is that thing.
#[test]
fn what_is_drawn_apart() {
    use crate::geometry::element::{is_drawn_apart, Visibility::{Outline, Preview}};
    use crate::painter::BlendMode::{Multiply, Normal};
    let (f, s) = (fill(Color::BLACK), Some(stroke(Color::BLACK, 2.0)));
    let square = |f, s| rect(0.0, 0.0, 10.0, 10.0, f, s);
    let with = |mut e: Element, opacity: f64, mode| { (e.common_mut().opacity, e.common_mut().mode) = (opacity, mode); e };
    let group = |of: Vec<Element>| Element::Group(GroupElem { children: of.into_iter().map(std::rc::Rc::new).collect(), common: common(), isolated_blending: false, knockout_group: false });
    let (one, both) = (square(f, None), square(f, s));
    let on_the_stroke = |aspect_ratio: f64| {
        let mut e = square(None, s);
        if let Element::Rect(r) = &mut e {
            let radial = Gradient { gtype: crate::geometry::element::GradientType::Radial, aspect_ratio, ..linear_grad(0.0).as_ref().clone() };
            r.stroke_gradient = Some(Box::new(radial));
        }
        e
    };
    for (name, elem, plain, faded, blended) in [
        ("one paint", one.clone(), false, false, false),
        ("a stroke over a fill", both.clone(), false, true, true),
        // It goes down as a layer, which would cover and not blend.
        ("an oval gradient on the stroke", on_the_stroke(50.0), false, false, true),
        ("a round one", on_the_stroke(100.0), false, false, false),
        ("an empty group", group(vec![]), false, false, true),
        ("a group round one paint", group(vec![one.clone()]), false, false, true),
        ("a group round one of two", group(vec![both.clone()]), false, true, true),
        ("a group round a group of two", group(vec![group(vec![one.clone(), one.clone()])]), false, true, true),
        ("a group round one that blends", group(vec![with(one.clone(), 1.0, Multiply)]), false, true, true),
    ] {
        let seen = |opacity, mode, vis| is_drawn_apart(&with(elem.clone(), opacity, mode), vis);
        assert_eq!((seen(1.0, Normal, Preview), seen(0.5, Normal, Preview), seen(1.0, Multiply, Preview)), (plain, faded, blended), "{name}");
        assert!(!seen(0.5, Multiply, Outline), "{name}: an outline");
    }
}

/// A backend with no layer is not given a thing that is faded as a whole: it
/// would show its parts through each other and nothing would say so.
#[test]
fn a_faded_thing_needs_a_layer() {
    let faded = |s| { let mut e = rect(0.0, 0.0, 10.0, 10.0, fill(Color::BLACK), s); e.common_mut().opacity = 0.5; e };
    assert!(!element_needs_legacy(&faded(None), Caps::NONE), "one paint needs none");
    let both = faded(Some(stroke(Color::BLACK, 2.0)));
    assert!(element_needs_legacy(&both, Caps::NONE));
    assert!(!element_needs_legacy(&both, Caps::NONE.with(Capability::IsolatedLayers)));
}

/// The box a thing paints in is no smaller than what it paints (the corpora
/// see to that) and no larger than its stroke can reach.
#[test]
fn the_box_a_thing_paints_in() {
    use crate::geometry::element::{painted_box, Transform};
    use crate::geometry::live::TransformedElem;
    let st = |width: f64| Some(Stroke { width, miter_limit: 4.0, ..stroke(Color::BLACK, 1.0) });
    let turned = |mut e: Element, t| { e.common_mut().transform = Some(t); e };
    let square = |s| rect(10.0, 20.0, 30.0, 40.0, fill(Color::BLACK), s);
    let by = |k: f64| Transform { a: k, d: k, ..Default::default() };
    let group = |of: Vec<Element>| Element::Group(GroupElem { children: of.into_iter().map(std::rc::Rc::new).collect(), common: common(), isolated_blending: false, knockout_group: false });
    let scaled = |strokes| Element::Live(LiveVariant::Transformed(TransformedElem::new(std::rc::Rc::new(square(st(2.0))), by(3.0), strokes)));
    let round = |r: f64| (10.0 - r, 20.0 - r, 30.0 + 2.0 * r, 40.0 + 2.0 * r);
    let three = |r: f64| (30.0 - r, 60.0 - r, 90.0 + 2.0 * r, 120.0 + 2.0 * r);
    for (name, e, want) in [
        ("a fill", square(None), round(0.0)),
        ("a stroke", square(st(2.0)), round(8.0)),
        ("a scaled stroke", turned(square(st(2.0)), by(3.0)), three(24.0)),
        ("a turned fill", turned(square(None), Transform { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: 100.0, f: 0.0 }), (40.0, 10.0, 40.0, 30.0)),
        ("a group", group(vec![square(st(2.0)), rect(-5.0, 30.0, 1.0, 100.0, fill(Color::BLACK), None)]), (-5.0, 12.0, 53.0, 118.0)),
        ("a scaled group", turned(group(vec![square(st(2.0))]), by(3.0)), three(24.0)),
        ("an empty group", group(vec![]), (0.0, 0.0, 0.0, 0.0)),
        ("what the Scale tool scaled", scaled(false), three(8.0)),
        ("its stroke too", scaled(true), three(24.0)),
    ] {
        let b = painted_box(&e).unwrap_or_else(|| panic!("{name}: not known"));
        assert!([b.0 - want.0, b.1 - want.1, b.2 - want.2, b.3 - want.3].iter().all(|d| d.abs() < 1e-9), "{name}: {b:?}, want {want:?}");
    }
    let mut arrow = stroke(Color::BLACK, 2.0);
    (arrow.end_arrow, arrow.end_arrow_scale, arrow.miter_limit) = (Arrowhead::SimpleArrow, 200.0, 1.0);
    assert_eq!(painted_box(&square(Some(arrow))), Some(round(30.0)), "a head at twice its size");
    let doc = crate::geometry::svg::svg_to_document(r#"<svg xmlns="http://www.w3.org/2000/svg"><g><path d="M0,0 Q5,9 9,0" fill="red"/></g></svg>"#);
    for (last, known) in [
        (None, true), (Some(PathCommand::SmoothQuadTo { x: 18.0, y: 0.0 }), false),
        (Some(PathCommand::SmoothCurveTo { x2: 17.0, y2: 9.0, x: 18.0, y: 0.0 }), false),
        (Some(PathCommand::ArcTo { rx: 5.0, ry: 5.0, x_rotation: 0.0, large_arc: false, sweep: true, x: 18.0, y: 0.0 }), false),
    ] {
        let mut path = doc.layers[0].children().unwrap()[0].as_ref().clone();
        let Element::Path(p) = &mut path else { panic!("a path: {path:?}") };
        p.d.extend(last);
        assert_eq!(painted_box(&path).is_some(), known, "{last:?}");
    }
    let mut outlined = square(None);
    outlined.common_mut().visibility = Visibility::Outline;
    assert_eq!(painted_box(&group(vec![square(None), outlined])), None, "a hairline is as wide as the view makes it");
}

/// Row 586: `painted_box` knows brushes, area text (letters in a frame),
/// text on a path, and compound shapes.
#[test]
fn the_box_for_brushes_text_and_compounds() {
    use crate::algorithms::brush_json::register_brush_libraries;
    use crate::geometry::element::{painted_box, PathElem, TextElem, TextPathElem, Transform};
    use crate::geometry::live::{CompoundOperation, CompoundShape, LiveVariant};
    use crate::geometry::tspan::Tspan;

    // 1. Compound shape: union of (10,20,30,40) and (25,30,30,40) => (10,20,45,50), plus stroke reach.
    let compound = Element::Live(LiveVariant::CompoundShape(CompoundShape {
        operation: CompoundOperation::Union,
        operands: vec![
            std::rc::Rc::new(rect(10.0, 20.0, 30.0, 40.0, fill(Color::BLACK), None)),
            std::rc::Rc::new(rect(25.0, 30.0, 30.0, 40.0, fill(Color::BLACK), None)),
        ],
        fill: fill(Color::BLACK),
        stroke: Some(Stroke { width: 2.0, miter_limit: 4.0, ..stroke(Color::BLACK, 1.0) }),
        common: common(),
    }));
    let cb = painted_box(&compound).expect("compound shape painted_box must be known");
    let want_c = (2.0, 12.0, 61.0, 66.0);
    assert!([cb.0 - want_c.0, cb.1 - want_c.1, cb.2 - want_c.2, cb.3 - want_c.3].iter().all(|d| d.abs() < 1e-6),
        "compound shape: {cb:?}, want {want_c:?}");
    let empty_compound = Element::Live(LiveVariant::CompoundShape(CompoundShape {
        operation: CompoundOperation::Union,
        operands: vec![],
        fill: fill(Color::BLACK),
        stroke: Some(stroke(Color::BLACK, 2.0)),
        common: common(),
    }));
    assert_eq!(painted_box(&empty_compound), Some((0.0, 0.0, 0.0, 0.0)), "empty compound shape paints nothing");

    // 2. Area text (letters in a frame): known, and covers overflowing lines below `height`.
    let mut area_t = TextElem::from_string(
        10.0, 20.0, "alpha beta gamma delta epsilon zeta", "sans-serif", 16.0,
        "normal", "normal", "none", 40.0, 10.0, fill(Color::BLACK), None, common(),
    );
    area_t.width = 40.0;
    area_t.height = 10.0;
    let area = Element::Text(area_t);
    let ab = painted_box(&area).expect("area text painted_box must be known");
    assert!(ab.0 <= 10.0 && ab.1 <= 20.0 && ab.0 + ab.2 >= 50.0 && ab.1 + ab.3 > 70.0,
        "area text must cover frame and overflowing wrapped lines: {ab:?}");

    // 3. Text on a path: known for straight/cubic paths, None for smooth/arc segments.
    let tp = Element::TextPath(TextPathElem {
        d: vec![PathCommand::MoveTo { x: 10.0, y: 50.0 }, PathCommand::LineTo { x: 110.0, y: 50.0 }],
        tspans: vec![Tspan { content: "hello".into(), ..Tspan::default_tspan() }],
        start_offset: 0.0, font_family: "sans-serif".into(), font_size: 14.0,
        font_weight: "normal".into(), font_style: "normal".into(),
        text_decoration: "none".into(), text_transform: String::new(), font_variant: String::new(),
        baseline_shift: String::new(), line_height: String::new(), letter_spacing: String::new(),
        xml_lang: String::new(), aa_mode: String::new(), rotate: String::new(),
        horizontal_scale: String::new(), vertical_scale: String::new(), kerning: String::new(),
        text_anchor: String::new(),
        fill: fill(Color::BLACK), stroke: None, common: common(),
    });
    let tpb = painted_box(&tp).expect("text on a path painted_box must be known");
    assert!((tpb.0 - (10.0 - 28.0)).abs() < 1e-6 && (tpb.1 - (50.0 - 28.0)).abs() < 1e-6
        && (tpb.2 - (100.0 + 56.0)).abs() < 1e-6 && (tpb.3 - 56.0).abs() < 1e-6,
        "text on a path: {tpb:?}");
    let mut tp_arc = tp.clone();
    if let Element::TextPath(e) = &mut tp_arc {
        e.d.push(PathCommand::ArcTo { rx: 10.0, ry: 10.0, x_rotation: 0.0, large_arc: false, sweep: true, x: 130.0, y: 50.0 });
    }
    assert_eq!(painted_box(&tp_arc), None, "text on an arc path stays unknown");

    // 4. Brushed path: known when brush is registered (calligraphic, art, pattern, bristle); None when missing.
    let _libs = register_brush_libraries(serde_json::json!({
        "lib": { "brushes": [
            { "slug": "cal", "type": "calligraphic", "angle": 0.0, "roundness": 100.0, "size": 20.0 },
            { "slug": "art", "type": "art", "scale": 200.0, "artwork": { "width": 100.0, "height": 20.0, "polygons": [[[0.0, 0.0], [100.0, 0.0], [100.0, 20.0], [0.0, 20.0]]] } },
            { "slug": "pat", "type": "pattern", "scale": 150.0, "spacing": 0.0, "tiles": { "side": { "width": 50.0, "height": 10.0, "polygons": [[[0.0, 0.0], [50.0, 0.0], [50.0, 10.0], [0.0, 10.0]]] } } },
            { "slug": "bri", "type": "bristle", "size": 10.0, "density": 50.0, "thickness": 30.0, "opacity": 40.0 }
        ] }
    }));
    let mk_brushed = |slug: &str, width: f64| Element::Path(PathElem {
        d: vec![PathCommand::MoveTo { x: 20.0, y: 30.0 }, PathCommand::LineTo { x: 80.0, y: 30.0 }],
        fill: None, stroke: Some(stroke(Color::BLACK, width)), width_points: vec![],
        common: common(), fill_gradient: None, stroke_gradient: None, fill_rule: FillRule::NonZero,
        stroke_brush: Some(slug.into()), stroke_brush_overrides: None,
    });
    // Calligraphic size 20 -> reach 10 => (10, 20, 80, 20)
    let cal_b = painted_box(&mk_brushed("lib/cal", 1.0)).expect("calligraphic brush painted_box");
    assert!((cal_b.0 - 10.0).abs() < 1e-6 && (cal_b.1 - 20.0).abs() < 1e-6 && (cal_b.2 - 80.0).abs() < 1e-6 && (cal_b.3 - 20.0).abs() < 1e-6, "cal: {cal_b:?}");
    // Art scale 200% * weight 5 = ribbon 10 -> half 5
    let art_b = painted_box(&mk_brushed("lib/art", 5.0)).expect("art brush painted_box");
    assert!((art_b.0 - 15.0).abs() < 1e-6 && (art_b.1 - 25.0).abs() < 1e-6 && (art_b.2 - 70.0).abs() < 1e-6 && (art_b.3 - 10.0).abs() < 1e-6, "art: {art_b:?}");
    // Pattern scale 150% * weight 4 = ribbon 6 -> half 3
    let pat_b = painted_box(&mk_brushed("lib/pat", 4.0)).expect("pattern brush painted_box");
    assert!((pat_b.0 - 17.0).abs() < 1e-6 && (pat_b.1 - 27.0).abs() < 1e-6 && (pat_b.2 - 66.0).abs() < 1e-6 && (pat_b.3 - 6.0).abs() < 1e-6, "pat: {pat_b:?}");
    // Bristle size 10 * weight 2 = width 20 -> half 10 + bristle line_width miter reach
    let bri_b = painted_box(&mk_brushed("lib/bri", 2.0)).expect("bristle brush painted_box");
    assert!(bri_b.0 <= 10.0 && bri_b.1 <= 20.0 && bri_b.0 + bri_b.2 >= 90.0 && bri_b.1 + bri_b.3 >= 40.0, "bri: {bri_b:?}");
    // Unregistered brush slug stays None
    assert_eq!(painted_box(&mk_brushed("lib/missing", 2.0)), None, "unregistered brush slug stays unknown");
    // Transformed brushed path maps cleanly
    let mut scaled_cal = mk_brushed("lib/cal", 1.0);
    scaled_cal.common_mut().transform = Some(Transform { a: 2.0, d: 2.0, ..Default::default() });
    let sc_b = painted_box(&scaled_cal).expect("transformed calligraphic brush");
    assert!((sc_b.0 - 20.0).abs() < 1e-6 && (sc_b.1 - 40.0).abs() < 1e-6 && (sc_b.2 - 160.0).abs() < 1e-6 && (sc_b.3 - 40.0).abs() < 1e-6, "scaled cal: {sc_b:?}");
}

/// Row 578: a stroked text paints past its letters, so the box it paints in grows by
/// what its stroke can reach (its width times its miter limit), on every side, for
/// each kind of text: one at a point, one in a frame, one on a path. The stroke is
/// wide beside the size (30 against 10) so that two ems alone would not hold it.
/// Swift's twin is `aStrokeWidensTheBoxTextPaintsIn`.
#[test]
fn a_stroke_widens_the_box_text_paints_in() {
    use crate::geometry::element::{painted_box, TextElem, TextPathElem};
    let wide = Stroke { width: 30.0, miter_limit: 4.0, ..stroke(Color::BLACK, 1.0) };
    let reach = 30.0 * 4.0;
    let point = TextElem::from_string(10.0, 20.0, "Hi", "sans-serif", 10.0, "normal", "normal", "none", 0.0, 0.0, fill(Color::BLACK), None, common());
    let mut framed = TextElem::from_string(10.0, 20.0, "alpha beta gamma", "sans-serif", 10.0, "normal", "normal", "none", 40.0, 10.0, fill(Color::BLACK), None, common());
    (framed.width, framed.height) = (40.0, 10.0);
    let on_a_path = TextPathElem::from_string(
        vec![PathCommand::MoveTo { x: 10.0, y: 50.0 }, PathCommand::LineTo { x: 110.0, y: 50.0 }],
        "hello", 0.0, "sans-serif", 10.0, "normal", "normal", "none", fill(Color::BLACK), None, common(),
    );
    let stroked_point = TextElem { stroke: Some(wide.clone()), ..point.clone() };
    let stroked_framed = TextElem { stroke: Some(wide.clone()), ..framed.clone() };
    let stroked_path = TextPathElem { stroke: Some(wide.clone()), ..on_a_path.clone() };
    for (name, plain, stroked) in [
        ("text at a point", Element::Text(point), Element::Text(stroked_point)),
        ("text in a frame", Element::Text(framed), Element::Text(stroked_framed)),
        ("text on a path", Element::TextPath(on_a_path), Element::TextPath(stroked_path)),
    ] {
        let p = painted_box(&plain).unwrap_or_else(|| panic!("{name}: not known"));
        let s = painted_box(&stroked).unwrap_or_else(|| panic!("{name}, stroked: not known"));
        let want = (p.0 - reach, p.1 - reach, p.2 + 2.0 * reach, p.3 + 2.0 * reach);
        assert!([s.0 - want.0, s.1 - want.1, s.2 - want.2, s.3 - want.3].iter().all(|d| d.abs() < 1e-9),
            "{name}: stroked {s:?}, want the unstroked {p:?} grown by {reach} = {want:?}");
    }
}

/// ⭐ ROW 591: A ROUND CORNER IS A QUARTER OF AN ELLIPSE, as the Mac and Chrome draw it,
/// not one quadratic, which falls 6 % of the radius inside it at its middle (so a
/// square whose corners are half its side was a circle on the Mac alone). Each corner
/// is asked at nine points along it, and each must lie on the ellipse of that corner
/// within 0.05 % of its radius (the four-cubic ellipse's own error is 0.027 %).
#[test]
fn a_round_corner_is_a_quarter_of_an_ellipse() {
    let Element::Rect(mut r) = rect(10.0, 20.0, 200.0, 100.0, fill(Color::BLACK), None) else { unreachable!() };
    (r.rx, r.ry) = (40.0, 25.0);
    let mut rec = RecordingPainter::new();
    emit_element(&mut rec, &Element::Rect(r.clone()), 1.0);
    let path = rec.commands().iter().find_map(|c| match c { Command::FillPath { path, .. } => Some(path.clone()), _ => None }).expect("a filled path");
    assert_eq!(path, super::rect_geometry_path(&r), "the outline drawn is the one Release Transform maps");
    // In the order the outline turns them: top right, bottom right, bottom left, top left.
    let centres = [(r.x + r.width - r.rx, r.y + r.ry), (r.x + r.width - r.rx, r.y + r.height - r.ry),
                   (r.x + r.rx, r.y + r.height - r.ry), (r.x + r.rx, r.y + r.ry)];
    let (mut pen, mut corners) = ((0.0, 0.0), 0);
    let mut on_its_ellipse = |points: &dyn Fn(f64) -> (f64, f64), corner: usize| {
        let centre = centres[corner];
        for i in 0..=8 {
            let (px, py) = points(i as f64 / 8.0);
            let off = (((px - centre.0) / r.rx).powi(2) + ((py - centre.1) / r.ry).powi(2)).sqrt() - 1.0;
            assert!(off.abs() < 5e-4, "corner {corner} at t={}: {off:+.4} of its radius off the ellipse", i as f64 / 8.0);
        }
    };
    for c in &path {
        match *c {
            PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => pen = (x, y),
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                on_its_ellipse(&|t| cubic_at(pen, (x1, y1), (x2, y2), (x, y), t), corners);
                (pen, corners) = ((x, y), corners + 1);
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                let p0 = pen;
                on_its_ellipse(&|t| {
                    let u = 1.0 - t;
                    (u * u * p0.0 + 2.0 * u * t * x1 + t * t * x, u * u * p0.1 + 2.0 * u * t * y1 + t * t * y)
                }, corners);
                (pen, corners) = ((x, y), corners + 1);
            }
            PathCommand::ClosePath => {}
            ref other => panic!("a round rectangle is lines and quarters of an ellipse, not {other:?}"),
        }
    }
    assert_eq!(corners, 4, "{path:?}");
}

/// Row 827: a width profile runs over each piece of a path as if the piece were alone,
/// and all of them are one fill, so that a faded stroke is no darker where two cross
/// (STROKE.md, Stroke profile). The pixels are `a_width_profile_on_*` and
/// `a_faded_width_profile_whose_pieces_cross` of `paint/strokes.json`.
#[test]
fn a_width_profile_on_a_path_in_pieces_is_one_fill_of_an_outline_a_piece() {
    use PathCommand::{ClosePath as Z, LineTo, MoveTo};
    let (m, l) = (|x, y| MoveTo { x, y }, |x, y| LineTo { x, y });
    let paint = |d: Vec<PathCommand>| -> Vec<PathCommand> {
        let widths = vec![
            StrokeWidthPoint { t: 0.0, width_left: 1.0, width_right: 2.0 },
            StrokeWidthPoint { t: 1.0, width_left: 6.0, width_right: 4.0 },
        ];
        let mut p = RecordingPainter::new();
        let path = PathElem { d, width_points: widths, ..a_path(FillRule::EvenOdd, Some(Stroke { opacity: 0.5, ..stroke(Color::BLACK, 2.0) })) };
        emit_element(&mut p, &Element::Path(PathElem { fill: None, ..path }), 1.0);
        let fills: Vec<_> = p.commands().iter().filter_map(|c| match c {
            Command::FillPath { path, winding, paint_alpha, .. } => Some((path.clone(), *winding, *paint_alpha)),
            _ => None,
        }).collect();
        match &fills[..] {
            [] => vec![],
            [(path, FillRule::NonZero, alpha)] if *alpha == 0.5 => path.clone(),
            other => panic!("not one fill: {other:?}"),
        }
    };
    let (across, back) = (vec![m(40.0, 60.0), l(200.0, 60.0)], vec![m(200.0, 140.0), l(40.0, 140.0)]);
    let ring = vec![m(0.0, 0.0), l(30.0, 0.0), l(30.0, 40.0), Z];
    let dot = vec![m(5.0, 5.0), l(5.0, 5.0)];
    for (name, whole, alone) in [
        ("two lines", [&across[..], &back].concat(), vec![across.clone(), back.clone()]),
        ("a ring, then a line from where it began", [&ring[..], &[l(0.0, 90.0)]].concat(), vec![ring.clone(), vec![m(0.0, 0.0), l(0.0, 90.0)]]),
        ("a piece of no length between two", [&across[..], &dot, &back].concat(), vec![across.clone(), back.clone()]),
        ("a piece of no length alone", dot, vec![]),
    ] {
        let wanted: Vec<PathCommand> = alone.into_iter().flat_map(&paint).collect();
        assert_eq!(paint(whole), wanted, "{name}");
    }
}

/// Row 598: a stroke gradient survives width profile, arrowheads (filled and
/// hollow), and all four brush types (calligraphic, art, pattern, bristle).
#[test]
fn stroke_gradient_survives_width_profile_brush_and_arrowheads() {
    use crate::painter::Brush;
    let _libs = crate::algorithms::brush_json::register_brush_libraries(serde_json::json!({
        "g98": {"brushes": [
            {"slug": "cal", "type": "calligraphic", "angle": 0, "roundness": 100, "size": 12},
            {"slug": "art", "type": "art", "artwork": {"width": 100, "height": 10, "polygons": [[[0,0],[100,0],[100,10],[0,10]]]}},
            {"slug": "pat", "type": "pattern", "tiles": {"side": {"width": 25, "height": 10, "polygons": [[[0,0],[25,0],[25,10],[0,10]]]}}},
            {"slug": "bri", "type": "bristle", "size": 10, "density": 50, "thickness": 50, "opacity": 60}
        ]}
    }));
    let paint = |e: &Element| -> Vec<Command> {
        let mut p = RecordingPainter::new();
        emit_element(&mut p, e, 1.0);
        p.commands().to_vec()
    };
    let line_pts = vec![
        StrokeWidthPoint { t: 0.0, width_left: 6.0, width_right: 6.0 },
        StrokeWidthPoint { t: 1.0, width_left: 6.0, width_right: 6.0 },
    ];
    // 1. Width profile on a Line
    let wp_line = Element::Line(LineElem {
        x1: 40.0, y1: 100.0, x2: 200.0, y2: 100.0,
        stroke: Some(stroke(Color::BLACK, 16.0)),
        width_points: line_pts.clone(),
        common: common(),
        stroke_gradient: Some(linear_grad(0.0)),
    });
    let wp_cmds = paint(&wp_line);
    assert!(wp_cmds.iter().any(|c| matches!(c, Command::FillPath { brush: Brush::Linear(_), .. })),
        "width profile on line dropped stroke gradient: {wp_cmds:?}");

    // 2. Filled arrowhead on a Line
    let mut arrow_st = stroke(Color::BLACK, 8.0);
    arrow_st.end_arrow = Arrowhead::SimpleArrow;
    let arrow_line = Element::Line(LineElem {
        x1: 40.0, y1: 100.0, x2: 200.0, y2: 100.0,
        stroke: Some(arrow_st),
        width_points: vec![],
        common: common(),
        stroke_gradient: Some(linear_grad(0.0)),
    });
    let arrow_cmds = paint(&arrow_line);
    assert!(arrow_cmds.iter().any(|c| matches!(c, Command::FillPath { brush: Brush::Linear(_), .. })),
        "filled arrowhead dropped stroke gradient: {arrow_cmds:?}");

    // 3. Hollow (outline) arrowhead: interior stays white, border takes gradient
    let mut hollow_st = stroke(Color::BLACK, 8.0);
    hollow_st.end_arrow = Arrowhead::OpenSquare;
    let hollow_line = Element::Line(LineElem {
        x1: 40.0, y1: 100.0, x2: 200.0, y2: 100.0,
        stroke: Some(hollow_st),
        width_points: vec![],
        common: common(),
        stroke_gradient: Some(linear_grad(0.0)),
    });
    let hollow_cmds = paint(&hollow_line);
    assert!(hollow_cmds.iter().any(|c| matches!(c, Command::FillPath { brush: Brush::Solid(c), .. } if *c == Color::WHITE)),
        "hollow arrowhead should keep white fill: {hollow_cmds:?}");
    let stroked_linear = hollow_cmds.iter().filter(|c| matches!(c, Command::StrokePath { brush: Brush::Linear(_), .. })).count();
    assert_eq!(stroked_linear, 2, "both shaft and hollow arrowhead outline must use stroke gradient: {hollow_cmds:?}");

    // 4. All four brush types on a Path
    let base_path = |slug: &str| Element::Path(PathElem {
        d: vec![PathCommand::MoveTo { x: 40.0, y: 100.0 }, PathCommand::LineTo { x: 200.0, y: 100.0 }],
        fill: None,
        stroke: Some(stroke(Color::BLACK, 16.0)),
        fill_rule: FillRule::NonZero,
        width_points: vec![],
        stroke_brush: Some(format!("g98/{slug}")),
        stroke_brush_overrides: None,
        common: common(),
        fill_gradient: None,
        stroke_gradient: Some(linear_grad(0.0)),
    });
    for slug in ["cal", "art", "pat"] {
        let cmds = paint(&base_path(slug));
        assert!(cmds.iter().any(|c| matches!(c, Command::FillPath { brush: Brush::Linear(_), .. })),
            "{slug} brush dropped stroke gradient: {cmds:?}");
        assert!(!cmds.iter().any(|c| matches!(c, Command::FillPath { brush: Brush::Solid(_), .. })),
            "{slug} brush fell back to solid stroke color: {cmds:?}");
    }
    let bri_cmds = paint(&base_path("bri"));
    assert!(bri_cmds.iter().any(|c| matches!(c, Command::StrokePath { brush: Brush::Linear(_), paint_alpha, .. } if *paint_alpha < 0.99)),
        "bristle brush dropped stroke gradient or bristle alpha: {bri_cmds:?}");
    assert!(!bri_cmds.iter().any(|c| matches!(c, Command::StrokePath { brush: Brush::Solid(_), .. })),
        "bristle brush fell back to solid stroke color: {bri_cmds:?}");
}

/// A text run's outline as one box per run (half an em a letter, 0.7 em high on the
/// baseline), lent to the stroked-text arms below: a host has no glyph outlines.
fn fake_outline(_font: &str, size: f64, text: &str, _ls: f64, x: f64, y: f64) -> Option<Vec<PathCommand>> {
    if text.is_empty() { return Some(vec![]); }
    let w = text.chars().count() as f64 * size * 0.5;
    Some(vec![
        PathCommand::MoveTo { x, y: y - size * 0.7 },
        PathCommand::LineTo { x: x + w, y: y - size * 0.7 },
        PathCommand::LineTo { x: x + w, y },
        PathCommand::LineTo { x, y },
        PathCommand::ClosePath,
    ])
}

/// Row 578: stroked text lowers through glyph outlines on the frozen `Painter`
/// seam (fill then stroke, stroke over fill; stroke-only without fill; unstroked
/// stays on `draw_text_run`; without an outliner `text_needs_legacy` refuses it, but on
/// a page, whose letters are stroked themselves).
#[test]
fn stroked_text_emits_fill_then_stroke_outlines() {
    use crate::geometry::element::{Color, CommonProps, Element, Fill, PathCommand, Stroke, TextElem, TextPathElem};
    use crate::painter::recording::{Command, RecordingPainter};
    use crate::painter::element_render::{emit_element, text_needs_legacy};
    use crate::text_measure::{on_a_page, page_measurer, with_test_outliner};

    let yellow = Color::new(1.0, 210.0 / 255.0, 60.0 / 255.0, 1.0);
    let blue = Color::new(0.0, 70.0 / 255.0, 200.0 / 255.0, 1.0);
    let stroked_flat = TextElem::from_string(
        40.0, 10.0, "HI", "Arial", 100.0, "bold", "normal", "none", 0.0, 0.0,
        Some(Fill::new(yellow)), Some(Stroke::new(blue, 12.0)), CommonProps::default(),
    );
    #[cfg(not(all(feature = "d2d", windows)))]
    assert!(text_needs_legacy(&stroked_flat), "without an outliner, stroked text must fall back to legacy");
    // On a page both are drawn (row 678): the letters, and then their edges, which say
    // whether the letters were drawn under them.
    #[cfg(not(all(feature = "d2d", windows)))]
    on_a_page(page_measurer, || {
        let on_a_path = |stroke| TextPathElem::from_string(
            vec![PathCommand::MoveTo { x: 20.0, y: 100.0 }, PathCommand::LineTo { x: 220.0, y: 100.0 }],
            "I", 0.0, "Arial", 100.0, "bold", "normal", "none", Some(Fill::new(yellow)), stroke, CommonProps::default(),
        );
        let hollow = TextElem { fill: None, ..stroked_flat.clone() };
        for (name, e, want) in [
            ("flat", Element::Text(stroked_flat.clone()), vec![None, Some((12.0, true))]),
            ("no fill", Element::Text(hollow), vec![Some((12.0, false))]),
            ("on a path", Element::TextPath(on_a_path(Some(Stroke::new(blue, 12.0)))), vec![None, Some((12.0, true))]),
            ("on a path, no stroke", Element::TextPath(on_a_path(None)), vec![None]),
        ] {
            assert!(!super::element_needs_legacy(&e, crate::painter::capability::Caps::NONE), "{name}");
            let mut rec = RecordingPainter::new();
            emit_element(&mut rec, &e, 1.0);
            let runs: Vec<_> = rec.commands().iter().filter_map(|c| match c {
                Command::DrawTextRun { run: crate::painter::TextRun::Edge { of, stroke, said }, brush, .. } => {
                    assert!(matches!(**of, crate::painter::TextRun::FastRun { .. }) && *brush == crate::painter::Brush::Solid(blue), "{name}: {c:?}");
                    Some(Some((stroke.width, *said)))
                }
                Command::DrawTextRun { .. } => Some(None),
                _ => None,
            }).collect();
            assert_eq!(runs, want, "{name}: {:?}", rec.commands());
        }
    });

    with_test_outliner(fake_outline, || {
        on_a_page(page_measurer, || {
            // 1. Filled + stroked flat text -> FillPath then StrokePath (no DrawTextRun)
            assert!(!text_needs_legacy(&stroked_flat));
            let mut rec = RecordingPainter::new();
            emit_element(&mut rec, &Element::Text(stroked_flat.clone()), 1.0);
            let kinds: Vec<&str> = rec.commands().iter().filter_map(|c| match c {
                Command::FillPath { .. } => Some("fill"),
                Command::StrokePath { .. } => Some("stroke"),
                Command::DrawTextRun { .. } => Some("run"),
                _ => None,
            }).collect();
            assert_eq!(kinds, vec!["fill", "stroke"], "filled+stroked flat text must fill then stroke: {:?}", rec.commands());

            // 2. Stroke-only (no fill) -> StrokePath only
            let mut stroke_only = stroked_flat.clone();
            stroke_only.fill = None;
            let mut rec = RecordingPainter::new();
            emit_element(&mut rec, &Element::Text(stroke_only), 1.0);
            let kinds: Vec<&str> = rec.commands().iter().filter_map(|c| match c {
                Command::FillPath { .. } => Some("fill"),
                Command::StrokePath { .. } => Some("stroke"),
                Command::DrawTextRun { .. } => Some("run"),
                _ => None,
            }).collect();
            assert_eq!(kinds, vec!["stroke"], "stroke-only text must emit StrokePath without FillPath");

            // 3. Unstroked control -> stays on DrawTextRun
            let mut unstroked = stroked_flat.clone();
            unstroked.stroke = None;
            let mut rec = RecordingPainter::new();
            emit_element(&mut rec, &Element::Text(unstroked), 1.0);
            let kinds: Vec<&str> = rec.commands().iter().filter_map(|c| match c {
                Command::FillPath { .. } => Some("fill"),
                Command::StrokePath { .. } => Some("stroke"),
                Command::DrawTextRun { .. } => Some("run"),
                _ => None,
            }).collect();
            assert_eq!(kinds, vec!["run"], "unstroked text stays on DrawTextRun");

            // 4. Stroked TextPath -> FillPath then StrokePath per glyph
            let tp = Element::TextPath(TextPathElem::from_string(
                vec![PathCommand::MoveTo { x: 20.0, y: 100.0 }, PathCommand::LineTo { x: 220.0, y: 100.0 }],
                "I", 0.0, "Arial", 100.0, "bold", "normal", "none",
                Some(Fill::new(yellow)), Some(Stroke::new(blue, 12.0)), CommonProps::default(),
            ));
            let mut rec = RecordingPainter::new();
            emit_element(&mut rec, &tp, 1.0);
            let kinds: Vec<&str> = rec.commands().iter().filter_map(|c| match c {
                Command::FillPath { .. } => Some("fill"),
                Command::StrokePath { .. } => Some("stroke"),
                Command::DrawTextRun { .. } => Some("run"),
                _ => None,
            }).collect();
            assert_eq!(kinds, vec!["fill", "stroke"], "stroked TextPath must fill then stroke");
        });
    });
}

/// Row 578: every case of `paint/stroked_text.json` strokes its letters on the painter
/// seam on every host (an outliner lent), not only where Windows draws its pixels
/// (`ffi_paint::stroked_text_looks_as_chrome_draws_it`): a flat text, one turned, one on
/// a path, ranges styled, laid out or moved, and one kept at a scale; and four more
/// that no case of the corpus reaches (no pixels, so no colours to judge): letters
/// turned one by one, a text in a frame of one style, a turned range in a frame, and a
/// bulleted paragraph. Each case strokes at least once, draws no run (a piece whose
/// stroke went missing is a run, a fill alone), and fills its letters exactly where it
/// has a fill (the page's own rect is a `FillRect`, not a path).
#[test]
fn every_stroked_text_case_strokes_its_letters_on_the_seam() {
    use crate::text_measure::{on_a_page, page_measurer, with_test_outliner};
    let mut cases: Vec<(String, crate::document::document::Document)> = crate::document::paint::stroked_text_corpus::cases()
        .into_iter().map(|(name, doc, _)| (name, doc)).collect();
    let paint = r#"font-family="Arial" font-size="40" fill="rgb(255,210,60)" stroke="rgb(0,70,200)" stroke-width="4""#;
    let framed = r#"style="inline-size: 200px; white-space: pre-wrap;" jas:box-height="160""#;
    for (name, body) in [
        ("letters_turned_one_by_one", format!(r#"<text x="20" y="60" rotate="30" {paint}>Hi</text>"#)),
        ("a_frame_of_one_style", format!(r#"<text x="20" y="60" {framed} {paint}>Hi there</text>"#)),
        ("a_turned_range_in_a_frame", format!(r#"<text x="20" y="60" {framed} {paint}><tspan rotate="30">Hi</tspan></text>"#)),
        ("a_bulleted_paragraph", format!(r#"<text x="20" y="60" {framed} {paint}><tspan jas:role="paragraph" jas:list-style="bullet-disc"></tspan><tspan font-weight="bold">ab</tspan></text>"#)),
    ] {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 240 200">{body}</svg>"#);
        cases.push((name.to_string(), crate::geometry::svg::svg_to_document(&svg)));
    }
    with_test_outliner(fake_outline, || on_a_page(page_measurer, || {
        for (name, doc) in &cases {
            let mut rec = RecordingPainter::new();
            for layer in &doc.layers {
                emit_element(&mut rec, layer, 1.0);
            }
            let count = |want: fn(&Command) -> bool| rec.commands().iter().filter(|c| want(c)).count();
            let fills = count(|c| matches!(c, Command::FillPath { .. }));
            let strokes = count(|c| matches!(c, Command::StrokePath { .. }));
            let runs = count(|c| matches!(c, Command::DrawTextRun { .. }));
            let has_fill = !matches!(name.as_str(), "stroke_only" | "tspan_stroke_only_hollow");
            let has_stroke = name.as_str() != "tspan_stroke_none_in_stroked_text";
            if has_stroke {
                assert!(strokes >= 1 && runs == 0 && (fills >= 1) == has_fill,
                    "{name}: fills {fills}, strokes {strokes}, runs {runs}: {:?}", rec.commands());
            } else {
                assert!(strokes == 0 && (fills >= 1 || runs >= 1),
                    "{name}: expected unstroked fill, got fills {fills}, strokes {strokes}, runs {runs}: {:?}", rec.commands());
            }
        }
    }));
}

/// A word is drawn in its own colour, and one that says `none` is not drawn, at every
/// place that draws letters: a word turned or not, in a frame, on a line of its own, and
/// nudged. The pixel corpus asks the web's canvas and the Mac; Windows and the printed
/// page draw through these.
#[test]
fn a_word_is_drawn_in_its_own_colour_wherever_letters_are_drawn() {
    use crate::{geometry::element::Color, painter::{Brush, TextRun}};
    let framed = r#"style="inline-size: 200px; white-space: pre-wrap;" jas:box-height="160""#;
    for (place, on_text, on_word) in [
        ("on a line", "", ""), ("turned on a line", "", r#"rotate="30""#),
        ("nudged", "", r#"dx="0.5em""#), ("nudged and turned", "", r#"dx="0.5em" rotate="30""#),
        ("in a frame", framed, ""), ("turned in a frame", framed, r#"rotate="30""#),
    ] {
        for (text_fill, word_fill) in [("rgb(0,0,0)", "rgb(255,0,0)"), ("rgb(0,0,0)", "none"), ("none", "rgb(255,0,0)")] {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 240 200"><text x="20" y="60" {on_text} font-family="Arial" font-size="40" fill="{text_fill}" stroke="none">aa<tspan {on_word} fill="{word_fill}">bb</tspan></text></svg>"#);
            let mut rec = RecordingPainter::new();
            crate::text_measure::on_a_page(crate::text_measure::page_measurer, || for layer in &crate::geometry::svg::svg_to_document(&svg).layers {
                emit_element(&mut rec, layer, 1.0);
            });
            let drawn = |of: Color| rec.commands().iter().filter_map(|c| match c {
                Command::DrawTextRun { run: TextRun::FastRun { text, .. }, brush: Brush::Solid(c), .. } if *c == of => Some(text.as_str()),
                _ => None,
            }).collect::<String>();
            let want = |fill: &str, letters: &'static str| if fill == "none" { "" } else { letters };
            assert_eq!((drawn(Color::BLACK).as_str(), drawn(Color::rgb(1.0, 0.0, 0.0)).as_str()), (want(text_fill, "aa"), want(word_fill, "bb")),
                "{place}, the text {text_fill}, the word {word_fill}: {:?}", rec.commands());
        }
    }
}

/// A letter made of several characters is turned as one, spaced once.
#[test]
fn a_flat_turned_letter_of_several_characters_is_drawn_whole() {
    use crate::painter::TextRun;
    use unicode_segmentation::UnicodeSegmentation;
    fn whole(_: &str, size: f64) -> Box<dyn Fn(&str) -> f64> {
        Box::new(move |s| s.graphemes(true).count() as f64 * size)
    }
    let mut t = flat_text(20.0);
    t.rotate = "90".into();
    t.letter_spacing = "0.25em".into();
    t.tspans[0].content = "e\u{301}क्षिx".into();
    let x = t.x;
    let mut rec = RecordingPainter::new();
    // Windows measures by its own face whatever a test lends: each letter stands past the
    // widths of those before it and a spacing of 5 for each.
    let after = crate::text_measure::on_a_page(whole, || {
        let measure = crate::text_measure::try_make_measurer("normal normal Arial", 20.0).unwrap();
        let widths = crate::algorithms::text_layout::letter_widths("e\u{301}क्षिx", &*measure);
        emit_element(&mut rec, &Element::Text(t), 1.0);
        (widths[0] + 5.0, widths[0] + 5.0 + widths[2] + 5.0)
    });
    if !cfg!(all(feature = "d2d", windows)) { assert_eq!(after, (25.0, 50.0)); }
    let at: Vec<f64> = rec.commands().iter().filter_map(|c| if let Command::PushState { transform } = c { Some(transform.e - x) } else { None }).collect();
    let drawn: Vec<&str> = rec.commands().iter().filter_map(|c| match c {
        Command::DrawTextRun { run: TextRun::FastRun { text, .. }, .. } => Some(text.as_str()),
        _ => None,
    }).collect();
    assert_eq!((drawn, at), (vec!["e\u{301}", "क्षि", "x"], vec![0.0, after.0, after.1]), "{:?}", rec.commands());
}

/// Row 754 (TSPAN.md): per-tspan strokes paint fill-then-stroke per range,
/// underlines paint (fill + stroke) before letters, and strike-throughs paint
/// (fill + stroke) after letters using whoever declared `text-decoration`.
#[test]
fn tspan_stroke_paints_per_range_and_strokes_decorations_in_order() {
    use crate::text_measure::{on_a_page, page_measurer, with_test_outliner};
    use crate::{geometry::element::Color, painter::Brush};
    let red = Color::rgb(1.0, 0.0, 0.0);
    let green = Color::rgb(0.0, 1.0, 0.0);
    let blue = Color::rgb(0.0, 0.0, 1.0);
    let yellow = Color::rgb(1.0, 1.0, 0.0);
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 120">
        <text x="10" y="60" font-family="Arial" font-size="40" fill="rgb(255,255,0)" stroke="rgb(0,0,255)" stroke-width="4" text-decoration="underline">A<tspan fill="rgb(0,255,0)" stroke="rgb(255,0,0)" stroke-width="6" text-decoration="line-through">B</tspan></text>
    </svg>"#;
    let doc = crate::geometry::svg::svg_to_document(svg);
    let mut rec = RecordingPainter::new();
    with_test_outliner(fake_outline, || on_a_page(page_measurer, || {
        for layer in &doc.layers {
            emit_element(&mut rec, layer, 1.0);
        }
    }));
    // Collect (kind, color) sequence of FillPath / StrokePath commands.
    let seq: Vec<(&str, Color)> = rec.commands().iter().filter_map(|c| match c {
        Command::FillPath { brush: Brush::Solid(col), .. } => Some(("fill", *col)),
        Command::StrokePath { brush: Brush::Solid(col), .. } => Some(("stroke", *col)),
        _ => None,
    }).collect();
    // Order must be:
    // 1) Underline bar for A (parent declared text-decoration="underline" -> yellow fill + blue stroke)
    // 2) Range A letters (yellow fill + blue stroke)
    // 3) Range B letters (green fill + red stroke)
    // 4) Strike-through bar for B (tspan declared text-decoration="line-through" -> green fill + red stroke)
    assert_eq!(
        seq,
        vec![
            ("fill", yellow), ("stroke", blue),
            ("fill", yellow), ("stroke", blue),
            ("fill", green), ("stroke", red),
            ("fill", green), ("stroke", red),
        ],
        "unexpected paint order: {seq:?}"
    );

    // TextPath per-tspan stroke: parent has blue stroke, second tspan has red stroke, third has none.
    let tp_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 120">
        <defs><path id="p" d="M10,60 L280,60"/></defs>
        <text font-family="Arial" font-size="30" fill="rgb(255,255,0)" stroke="rgb(0,0,255)" stroke-width="4"><textPath href="#p">A<tspan stroke="rgb(255,0,0)">B</tspan><tspan stroke="none">C</tspan></textPath></text>
    </svg>"##;
    let tp_doc = crate::geometry::svg::svg_to_document(tp_svg);
    let mut tp_rec = RecordingPainter::new();
    with_test_outliner(fake_outline, || on_a_page(page_measurer, || {
        for layer in &tp_doc.layers {
            emit_element(&mut tp_rec, layer, 1.0);
        }
    }));
    let tp_strokes: Vec<Color> = tp_rec.commands().iter().filter_map(|c| match c {
        Command::StrokePath { brush: Brush::Solid(col), .. } => Some(*col),
        _ => None,
    }).collect();
    assert_eq!(tp_strokes, vec![blue, red], "TextPath per-tspan strokes: {tp_strokes:?}");
}

/// Type on a path paints each range in its own fill, and a line in the paint of whoever
/// declares it, also where the text itself has no fill (TSPAN.md; the pixels are
/// `text_path_range_fill*` of `paint/stroked_text.json`).
#[test]
fn a_range_on_a_path_is_painted_in_its_own_fill() {
    use crate::text_measure::{on_a_page, page_measurer, with_test_outliner};
    use crate::{geometry::element::Color, painter::Brush};
    let (yellow, green) = (Color::rgb(1.0, 1.0, 0.0), Color::rgb(0.0, 1.0, 0.0));
    let fills = |text_fill: &str, lines: (&str, &str)| -> Vec<Color> {
        let doc = crate::geometry::svg::svg_to_document(&format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 120"><defs><path id="p" d="M10,60 L280,60"/></defs>
            <text font-family="Arial" font-size="30" fill="{text_fill}" stroke="rgb(0,0,255)" {}><textPath href="#p">A<tspan fill="rgb(0,255,0)" {}>B</tspan></textPath></text></svg>"##,
            lines.0, lines.1));
        let mut rec = RecordingPainter::new();
        with_test_outliner(fake_outline, || on_a_page(page_measurer, || {
            for layer in &doc.layers { emit_element(&mut rec, layer, 1.0); }
        }));
        rec.commands().iter().filter_map(|c| match c {
            Command::FillPath { brush: Brush::Solid(col), .. } => Some(*col),
            _ => None,
        }).collect()
    };
    let line = r#"text-decoration="underline""#;
    assert_eq!(fills("rgb(255,255,0)", ("", "")), vec![yellow, green], "each range in its own");
    assert_eq!(fills("none", ("", "")), vec![green], "a hollow text with a filled range");
    // The line first, then its letter: the range's own line is the range's, the text's is the text's.
    assert_eq!(fills("rgb(255,255,0)", ("", line)), vec![yellow, green, green]);
    assert_eq!(fills("rgb(255,255,0)", (line, "")), vec![yellow, yellow, yellow, green]);
}
