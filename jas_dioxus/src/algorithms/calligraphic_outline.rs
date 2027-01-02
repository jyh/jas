//! Variable-width outline of a path stroked with a Calligraphic
//! brush. Faithful port of jas_flask/static/js/engine/geometry.mjs
//! `calligraphicOutline`. Produces a closed polygon as a list of
//! (x, y) points; callers fill it on the Canvas2D context to render
//! the brushed stroke.
//!
//! Brush parameters (BRUSHES.md §Brush types > Calligraphic):
//!   angle     - degrees, screen-fixed orientation of the oval major axis
//!   roundness - percent, 100 = circular, < 100 = elongated perpendicular to angle
//!   size      - pt, major-axis length
//!
//! The outline runs where the oval touches the edge of what it sweeps over,
//! the oval's points whose tangent is the path's (STROKES.md, Calligraphic).
//! Their distance from the path is, with φ = θ_brush − (θ_path + π/2),
//!   √((a/2 · cos φ)² + (b/2 · sin φ)²)
//! where a = brush.size, b = brush.size · brush.roundness / 100.
//!
//! Phase 1: fixed variation only. Multi-subpath paths render the
//! first subpath only.

use crate::geometry::element::PathCommand;

#[derive(Debug, Clone, Copy)]
pub struct CalligraphicBrush {
    pub angle: f64,     // degrees, screen-fixed
    pub roundness: f64, // 0..=100
    pub size: f64,      // pt
}

impl CalligraphicBrush {
    /// The place on the tip's edge at the parameter `t` of the oval, seen from
    /// its middle.
    fn edge(&self, t: f64) -> (f64, f64) {
        let a = self.size / 2.0;
        let (u, v) = (a * t.cos(), a * (self.roundness / 100.0) * t.sin());
        let (sin, cos) = self.angle.to_radians().sin_cos();
        (u * cos - v * sin, u * sin + v * cos)
    }

    /// The parameter of the place that lies furthest to the side of the normal
    /// (−sin θ, cos θ) of a path in the direction θ. Half a turn on lies the
    /// one furthest to the other side.
    fn touch(&self, tangent: f64) -> f64 {
        let d = self.angle.to_radians() - tangent;
        (self.roundness / 100.0 * d.cos()).atan2(d.sin())
    }
}

/// The edge of what the tip sweeps over along `commands`, without its two ends.
/// Returns a closed polygon's points (forward on the side of the normal, then
/// back on the other). Empty vec for degenerate input (no segments, single
/// MoveTo).
pub fn calligraphic_outline(commands: &[PathCommand], brush: &CalligraphicBrush) -> Vec<(f64, f64)> {
    outline_of(&sample_stroke_path(commands), brush)
}

fn outline_of(samples: &[Sample], brush: &CalligraphicBrush) -> Vec<(f64, f64)> {
    if samples.len() < 2 {
        return Vec::new();
    }
    let side = |s: &Sample, half_turn: f64| {
        let (x, y) = brush.edge(brush.touch(s.tangent) + half_turn);
        (s.x + x, s.y + y)
    };
    samples.iter().map(|s| side(s, 0.0))
        .chain(samples.iter().rev().map(|s| side(s, std::f64::consts::PI)))
        .collect()
}

/// All that the brush fills for one piece of a path, in one nonzero fill: the
/// outline, and the tip itself at both ends (STROKES.md, Calligraphic), an oval
/// in 32 parts that goes round the way the outline does and begins where that
/// touches it. A closed piece has no ends, and a dot is one tip.
pub fn calligraphic_shapes(commands: &[PathCommand], brush: &CalligraphicBrush) -> Vec<Vec<(f64, f64)>> {
    const PARTS: u32 = 32;
    const DOT: f64 = 1e-6;
    let samples = sample_stroke_path(commands);
    let (Some(first), Some(last)) = (samples.first(), samples.last()) else { return Vec::new() };
    let tip = |s: &Sample| (0..PARTS).map(|k| {
        let (x, y) = brush.edge(brush.touch(s.tangent) - std::f64::consts::TAU * f64::from(k) / f64::from(PARTS));
        (s.x + x, s.y + y)
    }).collect();
    // Not `==`: a place on the curve of a click can be off in its last digit.
    if samples.iter().all(|s| (s.x - first.x).abs() < DOT && (s.y - first.y).abs() < DOT) {
        return vec![tip(first)];
    }
    let mut shapes = vec![outline_of(&samples, brush)];
    if first != last {
        shapes.extend([tip(first), tip(last)]);
    }
    shapes
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    x: f64,
    y: f64,
    tangent: f64, // radians
}

const SAMPLE_INTERVAL_PT: f64 = 1.0;
const CUBIC_SAMPLES: u32 = 32;
const QUADRATIC_SAMPLES: u32 = 24;

fn sample_stroke_path(commands: &[PathCommand]) -> Vec<Sample> {
    let mut out = Vec::new();
    let mut cx = 0.0_f64;
    let mut cy = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut started = false;
    // S-4's guard, and it cannot be `out.is_empty()` the way the art
    // flattener's is: `out` here holds SAMPLES, which a bare MoveTo does not
    // emit, so an empty accumulator does not mean "no current point". This
    // flag is exactly "a current point has been established", which is what
    // `flatten_path_commands`' `!pts.is_empty()` means in a walk whose
    // accumulator holds vertices.
    let mut has_current = false;

    for cmd in commands {
        match cmd {
            PathCommand::MoveTo { x, y } => {
                if started {
                    return out;
                }
                cx = *x;
                cy = *y;
                sx = cx;
                sy = cy;
                has_current = true;
            }
            PathCommand::LineTo { x, y } => {
                sample_line(&mut out, cx, cy, *x, *y);
                cx = *x;
                cy = *y;
                started = true;
                has_current = true;
            }
            PathCommand::CurveTo { x1, y1, x2, y2, x, y } => {
                sample_cubic(&mut out, cx, cy, *x1, *y1, *x2, *y2, *x, *y);
                cx = *x;
                cy = *y;
                started = true;
                has_current = true;
            }
            PathCommand::QuadTo { x1, y1, x, y } => {
                sample_quadratic(&mut out, cx, cy, *x1, *y1, *x, *y);
                cx = *x;
                cy = *y;
                started = true;
                has_current = true;
            }
            PathCommand::ClosePath => {
                // S-4: a LEADING ClosePath is a no-op (JYH, fleet council
                // 2026-07-27). This is the FOURTH first-subpath walker in the
                // tree and the second one that got the ruling wrong: without
                // the guard it returned the still-empty sample list, so the
                // CALLIGRAPHIC brush -- the Phase-1 default -- drew nothing at
                // all on a path whose `d` begins with Z. Wrong identically in
                // both ports, so no equivalence gate could see it; gated now
                // by test_fixtures/algorithms/calligraphic_outline.json.
                //
                // NOT `cx == sx && cy == sy`: at a MoveTo-then-Z degenerate
                // subpath those are equal too, and there the close is REAL --
                // it ends the subpath instead of letting the walk run on into
                // the next one.
                if !has_current {
                    continue;
                }
                if cx != sx || cy != sy {
                    sample_line(&mut out, cx, cy, sx, sy);
                }
                // On to the first place, as at any other corner.
                out.extend(out.first().copied());
                return out;
            }
            // Smooth/short variants — flatten via the helper if needed.
            // Treat conservatively: convert smooth cubic / quadratic to
            // their explicit forms by reusing the previous control
            // reflection. For Phase 1, the seed Pencil/Paintbrush tools
            // emit only M, C, Z so this branch is unreached in
            // practice.
            _ => {
                // Unsupported in Phase 1; bail.
                return out;
            }
        }
    }
    out
}

fn sample_line(out: &mut Vec<Sample>, x0: f64, y0: f64, x1: f64, y1: f64) {
    let len = (x1 - x0).hypot(y1 - y0);
    if len == 0.0 {
        return;
    }
    let tangent = (y1 - y0).atan2(x1 - x0);
    let n = ((len / SAMPLE_INTERVAL_PT).ceil() as u32).max(1);
    let start_i = if out.is_empty() { 0 } else { 1 };
    for i in start_i..=n {
        let t = i as f64 / n as f64;
        out.push(Sample {
            x: x0 + (x1 - x0) * t,
            y: y0 + (y1 - y0) * t,
            tangent,
        });
    }
}

fn sample_cubic(
    out: &mut Vec<Sample>,
    x0: f64, y0: f64, x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64,
) {
    let start_i = if out.is_empty() { 0 } else { 1 };
    for i in start_i..=CUBIC_SAMPLES {
        let t = i as f64 / CUBIC_SAMPLES as f64;
        let u = 1.0 - t;
        let x = u*u*u * x0 + 3.0*u*u*t * x1 + 3.0*u*t*t * x2 + t*t*t * x3;
        let y = u*u*u * y0 + 3.0*u*u*t * y1 + 3.0*u*t*t * y2 + t*t*t * y3;
        let dx = 3.0*u*u * (x1 - x0) + 6.0*u*t * (x2 - x1) + 3.0*t*t * (x3 - x2);
        let dy = 3.0*u*u * (y1 - y0) + 6.0*u*t * (y2 - y1) + 3.0*t*t * (y3 - y2);
        let tangent = if dx == 0.0 && dy == 0.0 {
            (y3 - y0).atan2(x3 - x0)
        } else {
            dy.atan2(dx)
        };
        out.push(Sample { x, y, tangent });
    }
}

fn sample_quadratic(
    out: &mut Vec<Sample>,
    x0: f64, y0: f64, x1: f64, y1: f64, x2: f64, y2: f64,
) {
    let start_i = if out.is_empty() { 0 } else { 1 };
    for i in start_i..=QUADRATIC_SAMPLES {
        let t = i as f64 / QUADRATIC_SAMPLES as f64;
        let u = 1.0 - t;
        let x = u*u * x0 + 2.0*u*t * x1 + t*t * x2;
        let y = u*u * y0 + 2.0*u*t * y1 + t*t * y2;
        let dx = 2.0*u * (x1 - x0) + 2.0*t * (x2 - x1);
        let dy = 2.0*u * (y1 - y0) + 2.0*t * (y2 - y1);
        let tangent = if dx == 0.0 && dy == 0.0 {
            (y2 - y0).atan2(x2 - x0)
        } else {
            dy.atan2(dx)
        };
        out.push(Sample { x, y, tangent });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn move_to(x: f64, y: f64) -> PathCommand { PathCommand::MoveTo { x, y } }
    fn line_to(x: f64, y: f64) -> PathCommand { PathCommand::LineTo { x, y } }

    #[test]
    fn a_round_brush_ends_round_and_a_click_makes_a_dot() {
        let brush = CalligraphicBrush { angle: 0.0, roundness: 100.0, size: 10.0 };
        let reach = |d: &[PathCommand]| calligraphic_shapes(d, &brush).concat().iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.0), hi.max(p.0)));
        assert_eq!(reach(&[move_to(0.0, 0.0), line_to(20.0, 0.0)]), (-5.0, 25.0));
        let here = PathCommand::CurveTo { x1: 7.0, y1: 3.0, x2: 7.0, y2: 3.0, x: 7.0, y: 3.0 };
        assert_eq!(reach(&[move_to(7.0, 3.0), here]), (2.0, 12.0));
        // Most places are no whole number, and a place on the curve is then off
        // in its last digit.
        let (x, y) = (120.3, 100.7);
        let here = PathCommand::CurveTo { x1: x, y1: y, x2: x, y2: y, x, y };
        assert_eq!(calligraphic_shapes(&[move_to(x, y), here], &brush).len(), 1, "a click is one tip");
        assert_eq!(reach(&[move_to(x, y), here]), (x - 5.0, x + 5.0));
        assert!(calligraphic_shapes(&[move_to(7.0, 3.0)], &brush).is_empty(), "no stroke, no tip");
        let closed = [move_to(0.0, 0.0), line_to(20.0, 0.0), line_to(20.0, 20.0), PathCommand::ClosePath];
        assert_eq!(calligraphic_shapes(&closed, &brush).len(), 1, "a closed piece has no ends");
    }

    /// The tip keeps its angle on the page, and goes round as the outline does:
    /// in a nonzero fill the two would else cut each other out.
    #[test]
    fn the_tip_lies_at_its_angle_and_goes_round_with_the_outline() {
        let brush = CalligraphicBrush { angle: 90.0, roundness: 20.0, size: 10.0 };
        let line = [move_to(0.0, 0.0), line_to(20.0, 0.0)];
        let shapes = calligraphic_shapes(&line, &brush);
        let most = |f: fn(&(f64, f64)) -> f64| shapes[1].iter().map(f).fold(f64::MIN, f64::max);
        assert!((most(|p| p.0) - 1.0).abs() < 1e-9 && (most(|p| p.1) - 5.0).abs() < 1e-9);
        let sign = |s: &[(f64, f64)]| (0..s.len()).map(|i| {
            let (p, q) = (s[i], s[(i + 1) % s.len()]);
            p.0 * q.1 - q.0 * p.1
        }).sum::<f64>().signum();
        assert_eq!(shapes.iter().map(|s| sign(s)).collect::<Vec<_>>(), [-1.0; 3]);
        // A tip askew to the line: its edge runs into the tips' without a corner
        // that sticks out. All of it is within the oval at one end or the other.
        let brush = CalligraphicBrush { angle: 40.0, roundness: 20.0, size: 10.0 };
        let shapes = calligraphic_shapes(&line, &brush);
        for end in [0, 20, 21, 41] {
            assert!(shapes[1].iter().chain(&shapes[2]).any(|p| (p.0 - shapes[0][end].0).hypot(p.1 - shapes[0][end].1) < 1e-9));
        }
        let (sin, cos) = 40f64.to_radians().sin_cos();
        for (i, p) in shapes[0].iter().enumerate() {
            let x = p.0 - if i <= 20 { i } else { 41 - i } as f64;
            let (u, v) = ((x * cos + p.1 * sin) / 5.0, (p.1 * cos - x * sin) / 1.0);
            assert!((u * u + v * v - 1.0).abs() < 1e-9, "point {i} is not on the tip's edge");
        }
    }

    #[test]
    fn empty_input_returns_empty() {
        let brush = CalligraphicBrush { angle: 0.0, roundness: 100.0, size: 4.0 };
        assert!(calligraphic_outline(&[], &brush).is_empty());
    }

    #[test]
    fn single_move_returns_empty() {
        let brush = CalligraphicBrush { angle: 0.0, roundness: 100.0, size: 4.0 };
        let cmds = vec![move_to(0.0, 0.0)];
        assert!(calligraphic_outline(&cmds, &brush).is_empty());
    }

    /// `if len == 0.0` is FALSE for a NaN length, so a NaN coordinate reaches
    /// the sample-count cast. `(nan / SAMPLE_INTERVAL_PT).ceil() as u32` is 0
    /// and `.max(1)` lifts it to one interval: two samples, a four-point
    /// polygon. The coordinates themselves are NaN, so the COUNT is what the
    /// two ports agree on and all this asserts. JasSwift's twin is
    /// `R9CallSitePinTests.calligraphicOutlineSurvivesANaNCoordinate`, where
    /// the same expression was a precondition failure before risk R9.
    #[test]
    fn nan_coordinate_yields_two_samples() {
        let brush = CalligraphicBrush { angle: 0.0, roundness: 100.0, size: 4.0 };
        let cmds = vec![move_to(0.0, 0.0), line_to(f64::NAN, 0.0)];
        assert_eq!(calligraphic_outline(&cmds, &brush).len(), 4);
    }

    #[test]
    fn horizontal_line_with_circular_brush() {
        // Half-width perpendicular to a horizontal line with a circular
        // tip of size 4 is 2; ys should be ±2 throughout.
        let brush = CalligraphicBrush { angle: 0.0, roundness: 100.0, size: 4.0 };
        let cmds = vec![move_to(0.0, 0.0), line_to(10.0, 0.0)];
        let pts = calligraphic_outline(&cmds, &brush);
        for &(_, y) in &pts {
            assert!((y.abs() - 2.0).abs() < 1e-3, "y={}", y);
        }
        let xs: Vec<f64> = pts.iter().map(|p| p.0).collect();
        let min_x = xs.iter().cloned().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x - 0.0).abs() < 1e-9);
        assert!((max_x - 10.0).abs() < 1e-9);
    }

    #[test]
    fn brush_angle_parallel_uses_minor_axis() {
        // Horizontal path, brush angle 0° (major horizontal),
        // roundness 50% → effective half-width = b/2 = 1.
        let brush = CalligraphicBrush { angle: 0.0, roundness: 50.0, size: 4.0 };
        let cmds = vec![move_to(0.0, 0.0), line_to(10.0, 0.0)];
        let pts = calligraphic_outline(&cmds, &brush);
        for &(_, y) in &pts {
            assert!((y.abs() - 1.0).abs() < 1e-3, "y={}", y);
        }
    }

    #[test]
    fn brush_angle_perpendicular_uses_major_axis() {
        let brush = CalligraphicBrush { angle: 90.0, roundness: 50.0, size: 4.0 };
        let cmds = vec![move_to(0.0, 0.0), line_to(10.0, 0.0)];
        let pts = calligraphic_outline(&cmds, &brush);
        for &(_, y) in &pts {
            assert!((y.abs() - 2.0).abs() < 1e-3, "y={}", y);
        }
    }

    #[test]
    fn circular_brush_independent_of_path_direction() {
        // 45° path, circular tip; perpendicular distance from each
        // outline point to line x = y is half-width = 2.
        let brush = CalligraphicBrush { angle: 30.0, roundness: 100.0, size: 4.0 };
        let cmds = vec![move_to(0.0, 0.0), line_to(10.0, 10.0)];
        let pts = calligraphic_outline(&cmds, &brush);
        for &(x, y) in &pts {
            let dist = (x - y).abs() / std::f64::consts::SQRT_2;
            assert!((dist - 2.0).abs() < 1e-3, "dist={}", dist);
        }
    }

    #[test]
    fn cubic_curve_sampled_and_outlined() {
        let brush = CalligraphicBrush { angle: 0.0, roundness: 100.0, size: 4.0 };
        let cmds = vec![
            move_to(0.0, 0.0),
            PathCommand::CurveTo { x1: 3.0, y1: 5.0, x2: 7.0, y2: 5.0, x: 10.0, y: 0.0 },
        ];
        let pts = calligraphic_outline(&cmds, &brush);
        assert!(pts.len() > 50, "expected >50 outline points, got {}", pts.len());
        let max_y = pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        assert!(max_y > 3.0, "outline should reach above curve");
        assert!(min_y < -0.5, "outline should dip below path baseline");
    }

    // ── S-4: a leading ClosePath is a no-op ──────────────────────────────
    //
    // Ruled by JYH at the fleet council, 2026-07-27. `sample_stroke_path` is
    // the FOURTH first-subpath walker in the tree and the SECOND one that got
    // the ruling wrong (the art flattener was the first). The consequence here
    // is louder: Calligraphic is the Phase-1 DEFAULT brush, so a path whose `d`
    // begins with Z stroked nothing at all. Cross-language pin:
    // test_fixtures/algorithms/calligraphic_outline.json.

    /// THE CONSEQUENCE, as an equality: a leading Z changes nothing.
    #[test]
    fn calligraphic_outline_ignores_a_leading_close() {
        let brush = CalligraphicBrush { angle: 30.0, roundness: 40.0, size: 6.0 };
        let with_z = calligraphic_outline(
            &[PathCommand::ClosePath, move_to(0.0, 0.0), line_to(4.0, 0.0)],
            &brush,
        );
        let without_z =
            calligraphic_outline(&[move_to(0.0, 0.0), line_to(4.0, 0.0)], &brush);
        assert_eq!(with_z, without_z, "a leading Z changed the outline");
        // MANDATORY GEOMETRY PAIRING: equality to a possibly-empty value proves
        // nothing, so say where the ribbon is. A 4pt horizontal line sampled at
        // 1pt gives 5 samples, so 10 outline points, and every one of them sits
        // at a constant offset from the baseline y = 0 (the brush angle is
        // fixed in screen space and the tangent never turns).
        assert_eq!(with_z.len(), 10, "5 samples -> 10 outline points");
        let off = with_z[0].1;
        assert!(off.abs() > 1.0, "the ribbon must have real width, got {off}");
        for (i, &(x, y)) in with_z.iter().enumerate() {
            assert!(
                (-3.0..=7.0).contains(&x),
                "point {i} is further from the path than the tip reaches: {x}"
            );
            assert!(
                (y.abs() - off.abs()).abs() < 1e-9,
                "point {i} is not at the constant offset {off}: {y}"
            );
        }
    }

    /// SCOPE BOUNDARY, and why the guard is "a current point has been
    /// established" and NOT `cx == sx && cy == sy`: at `M(5,5) Z` those
    /// coordinates are equal exactly as at a leading close, but the close is
    /// REAL and ends the subpath. A guard on the coordinates would fall through
    /// and sample the SECOND subpath — this asserts it does not.
    #[test]
    fn calligraphic_moveto_then_immediate_close_does_not_sample_the_next_subpath() {
        let brush = CalligraphicBrush { angle: 30.0, roundness: 40.0, size: 6.0 };
        let pts = calligraphic_outline(
            &[
                move_to(5.0, 5.0),
                PathCommand::ClosePath,
                move_to(50.0, 50.0),
                line_to(54.0, 50.0),
            ],
            &brush,
        );
        assert!(
            pts.is_empty(),
            "a zero-length first subpath outlines to nothing; got {} points \
             starting at {:?} — the walk ran on into the second subpath",
            pts.len(),
            pts.first()
        );
    }
}
