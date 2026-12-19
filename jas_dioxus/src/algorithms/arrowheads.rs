//! The arrowheads of a stroke, as paths (transcripts/STROKE.md, Arrowhead shapes).
//!
//! Each shape is written once, in its own units: the tip at (0, 0), pointing to
//! the right, one unit to a stroke's width. [`heads`] puts one at each armed end
//! of a path: turned to the path, scaled, in the path's own coordinates. Nothing
//! here draws, so every painter draws the same heads.

use crate::algorithms::arrow_trim::head_angles;
use crate::geometry::element::PathCommand::{self, *};
use crate::geometry::element::{ArrowAlign, Stroke, Transform};

/// Whether the shape should be filled, stroked (outline), or both.
#[derive(Clone, Copy)]
enum ShapeStyle {
    Filled,
    Outline,
}

/// A static arrowhead shape definition.
struct ArrowShape {
    cmds: &'static [PathCommand],
    style: ShapeStyle,
    /// How far back from the tip the line ends, in the same units: at the base.
    back: f64,
}

// ---------------------------------------------------------------------------
// Shape definitions — all in unit coordinates, tip at (0,0), pointing right.
// Scale factor of ~4.0 relative to stroke width gives good default size.
// ---------------------------------------------------------------------------

const SIMPLE_ARROW: &[PathCommand] = &[
    MoveTo { x: 0.0, y: 0.0 },
    LineTo { x: -4.0, y: -2.0 },
    LineTo { x: -4.0, y: 2.0 },
    ClosePath,
];

const OPEN_ARROW: &[PathCommand] = &[
    MoveTo { x: -4.0, y: -2.0 },
    LineTo { x: 0.0, y: 0.0 },
    LineTo { x: -4.0, y: 2.0 },
];

const CLOSED_ARROW: &[PathCommand] = &[
    // Filled triangle
    MoveTo { x: 0.0, y: 0.0 },
    LineTo { x: -4.0, y: -2.0 },
    LineTo { x: -4.0, y: 2.0 },
    ClosePath,
    // Bar at base
    MoveTo { x: -4.5, y: -2.0 },
    LineTo { x: -4.5, y: 2.0 },
];

const STEALTH_ARROW: &[PathCommand] = &[
    MoveTo { x: 0.0, y: 0.0 },
    LineTo { x: -4.5, y: -1.8 },
    LineTo { x: -3.0, y: 0.0 },
    LineTo { x: -4.5, y: 1.8 },
    ClosePath,
];

const BARBED_ARROW: &[PathCommand] = &[
    MoveTo { x: 0.0, y: 0.0 },
    CurveTo { x1: -2.0, y1: -0.5, x2: -3.5, y2: -1.5, x: -4.5, y: -2.0 },
    LineTo { x: -3.0, y: 0.0 },
    LineTo { x: -4.5, y: 2.0 },
    CurveTo { x1: -3.5, y1: 1.5, x2: -2.0, y2: 0.5, x: 0.0, y: 0.0 },
    ClosePath,
];

const HALF_ARROW_UPPER: &[PathCommand] = &[
    MoveTo { x: 0.0, y: 0.0 },
    LineTo { x: -4.0, y: -2.0 },
    LineTo { x: -4.0, y: 0.0 },
    ClosePath,
];

const HALF_ARROW_LOWER: &[PathCommand] = &[
    MoveTo { x: 0.0, y: 0.0 },
    LineTo { x: -4.0, y: 0.0 },
    LineTo { x: -4.0, y: 2.0 },
    ClosePath,
];

// Circle: center at (-r, 0), radius r. Approximated with 4 cubic bezier arcs.
const CIRCLE_R: f64 = 2.0;
const K: f64 = 0.5522847498; // bezier circle constant (4/3 * (sqrt(2)-1))
const CIRCLE: &[PathCommand] = &[
    MoveTo { x: 0.0, y: 0.0 },
    CurveTo { x1: 0.0, y1: -CIRCLE_R * K, x2: -CIRCLE_R + CIRCLE_R * K, y2: -CIRCLE_R, x: -CIRCLE_R, y: -CIRCLE_R },
    CurveTo { x1: -CIRCLE_R - CIRCLE_R * K, y1: -CIRCLE_R, x2: -2.0 * CIRCLE_R, y2: -CIRCLE_R * K, x: -2.0 * CIRCLE_R, y: 0.0 },
    CurveTo { x1: -2.0 * CIRCLE_R, y1: CIRCLE_R * K, x2: -CIRCLE_R - CIRCLE_R * K, y2: CIRCLE_R, x: -CIRCLE_R, y: CIRCLE_R },
    CurveTo { x1: -CIRCLE_R + CIRCLE_R * K, y1: CIRCLE_R, x2: 0.0, y2: CIRCLE_R * K, x: 0.0, y: 0.0 },
    ClosePath,
];

const SQUARE_SHAPE: &[PathCommand] = &[
    MoveTo { x: 0.0, y: -2.0 },
    LineTo { x: -4.0, y: -2.0 },
    LineTo { x: -4.0, y: 2.0 },
    LineTo { x: 0.0, y: 2.0 },
    ClosePath,
];

const DIAMOND: &[PathCommand] = &[
    MoveTo { x: 0.0, y: 0.0 },
    LineTo { x: -2.5, y: -2.0 },
    LineTo { x: -5.0, y: 0.0 },
    LineTo { x: -2.5, y: 2.0 },
    ClosePath,
];

const SLASH: &[PathCommand] = &[
    MoveTo { x: 0.5, y: -2.0 },
    LineTo { x: -0.5, y: 2.0 },
];

fn get_shape(name: &str) -> Option<ArrowShape> {
    match name {
        "none" | "" => None,
        "simple_arrow"      => Some(ArrowShape { cmds: SIMPLE_ARROW, style: ShapeStyle::Filled, back: 4.0 }),
        "open_arrow"        => Some(ArrowShape { cmds: OPEN_ARROW, style: ShapeStyle::Outline, back: 4.0 }),
        "closed_arrow"      => Some(ArrowShape { cmds: CLOSED_ARROW, style: ShapeStyle::Filled, back: 4.0 }),
        "stealth_arrow"     => Some(ArrowShape { cmds: STEALTH_ARROW, style: ShapeStyle::Filled, back: 3.0 }),
        "barbed_arrow"      => Some(ArrowShape { cmds: BARBED_ARROW, style: ShapeStyle::Filled, back: 3.0 }),
        "half_arrow_upper"  => Some(ArrowShape { cmds: HALF_ARROW_UPPER, style: ShapeStyle::Filled, back: 4.0 }),
        "half_arrow_lower"  => Some(ArrowShape { cmds: HALF_ARROW_LOWER, style: ShapeStyle::Filled, back: 4.0 }),
        "circle"            => Some(ArrowShape { cmds: CIRCLE, style: ShapeStyle::Filled, back: 2.0 * CIRCLE_R }),
        "open_circle"       => Some(ArrowShape { cmds: CIRCLE, style: ShapeStyle::Outline, back: 2.0 * CIRCLE_R }),
        "square"            => Some(ArrowShape { cmds: SQUARE_SHAPE, style: ShapeStyle::Filled, back: 4.0 }),
        "open_square"       => Some(ArrowShape { cmds: SQUARE_SHAPE, style: ShapeStyle::Outline, back: 4.0 }),
        "diamond"           => Some(ArrowShape { cmds: DIAMOND, style: ShapeStyle::Filled, back: 2.5 }),
        "open_diamond"      => Some(ArrowShape { cmds: DIAMOND, style: ShapeStyle::Outline, back: 2.5 }),
        "slash"             => Some(ArrowShape { cmds: SLASH, style: ShapeStyle::Outline, back: 0.5 }),
        _ => None,
    }
}

/// Where a command leaves the pen.
fn endpoint(c: &PathCommand) -> Option<(f64, f64)> {
    match *c {
        MoveTo { x, y } | LineTo { x, y } | CurveTo { x, y, .. } | QuadTo { x, y, .. }
        | SmoothCurveTo { x, y, .. } | SmoothQuadTo { x, y } | ArcTo { x, y, .. } => Some((x, y)),
        ClosePath => None,
    }
}

impl ArrowShape {
    /// The middle of the shape, along the path: negative, behind the tip.
    fn middle(&self) -> f64 {
        let xs = || self.cmds.iter().filter_map(endpoint).map(|(x, _)| x);
        (xs().fold(f64::MAX, f64::min) + xs().fold(f64::MIN, f64::max)) / 2.0
    }
}

/// One end's arrowhead: its shape, its scale, and how far past the end of the
/// path it is moved (0, or half its length where its middle is to be there).
fn at_end(stroke: &Stroke, name: &str, pct: f64) -> Option<(ArrowShape, f64, f64)> {
    let (shape, scale) = (get_shape(name)?, stroke.width * pct / 100.0);
    let past = if stroke.arrow_align == ArrowAlign::CenterAtEnd { -shape.middle() } else { 0.0 };
    (scale > 0.0).then_some((shape, scale, past))
}

/// How far before each end of the path the line ends, for its arrowhead to take
/// over: `(start, end)`, 0 where there is none.
pub fn setbacks(stroke: &Stroke) -> (f64, f64) {
    let back = |name: &str, pct: f64| at_end(stroke, name, pct).map_or(0.0, |(s, scale, past)| ((s.back - past) * scale).max(0.0));
    (back(stroke.start_arrow.as_str(), stroke.start_arrow_scale), back(stroke.end_arrow.as_str(), stroke.end_arrow_scale))
}

/// An arrowhead on its path.
pub struct Head {
    pub path: Vec<PathCommand>,
    /// Filled with the stroke's colour; else white, with a line around it.
    pub filled: bool,
}

/// The arrowheads of `stroke` on the path `cmds`, in its coordinates.
///
/// ORIENTATION CONTRACT (ARROWFIX2 item 1, the trim-chord law): `cmds` MUST be
/// the ORIGINAL path, never the trimmed one. A head STANDS at the path's own end;
/// it is TURNED to the chord over the length it takes up, from where the line is
/// cut to that end ([`head_angles`]), so that a hook in the last hair of a drawn
/// line cannot swing it.
pub fn heads(cmds: &[PathCommand], stroke: &Stroke) -> Vec<Head> {
    let mut ends = cmds.iter().filter_map(endpoint);
    let Some(start) = ends.next() else { return vec![] };
    let end = ends.last().unwrap_or(start);
    let (start_back, end_back) = setbacks(stroke);
    let (start_angle, end_angle) = head_angles(cmds, start_back, end_back);
    [(stroke.start_arrow.as_str(), stroke.start_arrow_scale, start, start_angle),
     (stroke.end_arrow.as_str(), stroke.end_arrow_scale, end, end_angle)].into_iter().filter_map(|(name, pct, (x, y), angle)| {
        let (shape, scale, past) = at_end(stroke, name, pct)?;
        let (sin, cos) = angle.sin_cos();
        let placed = Transform { a: cos * scale, b: sin * scale, c: -sin * scale, d: cos * scale,
                                 e: x + cos * past * scale, f: y + sin * past * scale };
        Some(Head {
            path: crate::geometry::transformed::map_path_commands(shape.cmds, &placed),
            filled: matches!(shape.style, ShapeStyle::Filled),
        })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(name: &str, align: ArrowAlign) -> Stroke {
        let mut s = Stroke::new(crate::geometry::element::Color::BLACK, 2.0);
        s.end_arrow = crate::geometry::element::Arrowhead::from_str(name);
        s.arrow_align = align;
        s
    }

    /// The line ends inside its head or at its base, whichever shape it is, and
    /// the middle of a centred one stands at the end of the path.
    #[test]
    fn a_head_stands_where_its_stroke_says() {
        let line = [MoveTo { x: 0.0, y: 0.0 }, LineTo { x: 100.0, y: 0.0 }];
        for name in ["simple_arrow", "open_arrow", "closed_arrow", "stealth_arrow", "barbed_arrow", "half_arrow_upper", "half_arrow_lower",
                     "circle", "open_circle", "square", "open_square", "diamond", "open_diamond", "slash"] {
            for align in [ArrowAlign::TipAtEnd, ArrowAlign::CenterAtEnd] {
                let s = arrow(name, align);
                let on = heads(&line, &s);
                assert_eq!(on.len(), 1, "{name}");
                let xs: Vec<f64> = on[0].path.iter().filter_map(endpoint).map(|(x, _)| x).collect();
                let (lo, hi) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
                let cut = 100.0 - setbacks(&s).1;
                assert!(lo - 1e-9 <= cut.max(lo) && cut <= hi + 1e-9, "{name} {align:?}: the line ends at {cut}, the head is {lo} to {hi}");
                if align == ArrowAlign::CenterAtEnd {
                    assert!(((lo + hi) / 2.0 - 100.0).abs() < 1e-9, "{name}: centred on {}", (lo + hi) / 2.0);
                } else if name != "slash" {
                    assert!((hi - 100.0).abs() < 1e-9, "{name}: its tip is at {hi}");
                }
            }
        }
    }

    /// ARROWFIX2: a hook in the last hair of the path does not swing the head.
    #[test]
    fn a_hook_at_the_end_does_not_swing_the_head() {
        let hooked = [MoveTo { x: 0.0, y: 0.0 }, LineTo { x: 40.0, y: 0.0 },
                      CurveTo { x1: 40.3, y1: 0.3, x2: 41.0, y2: 0.0, x: 41.0, y: 0.0 }];
        let mut s = arrow("simple_arrow", ArrowAlign::TipAtEnd);
        s.width = 6.6667;
        s.start_arrow = s.end_arrow;
        let on = heads(&hooked, &s);
        let base = |h: &Head| { let (a, b) = (endpoint(&h.path[1]).unwrap(), endpoint(&h.path[2]).unwrap()); ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0) };
        assert!(base(&on[1]).1.abs() < 1.5, "the end head leans: its base is at {:?}", base(&on[1]));
        assert!(base(&on[0]).0 > 26.0 && base(&on[0]).1.abs() < 1.5, "the start head points back: its base is at {:?}", base(&on[0]));
    }
}
