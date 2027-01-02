// Variable-width outline of a path stroked with a Calligraphic brush.
// Faithful port of jas_dioxus/src/algorithms/calligraphic_outline.rs
// (which itself ports jas_flask/static/js/engine/geometry.mjs's
// `calligraphicOutline`).
//
// Brush parameters (BRUSHES.md §Brush types > Calligraphic):
//   angle     — degrees, screen-fixed orientation of the oval major axis
//   roundness — percent, 100 = circular, < 100 = elongated perpendicular to angle
//   size      — pt, major-axis length
//
// Per-point offset distance perpendicular to the path tangent:
//   φ = θ_brush − (θ_path + π/2)
//   d(φ) = √((a/2 · cos φ)² + (b/2 · sin φ)²)
// where a = brush.size, b = brush.size · brush.roundness / 100.
//
// Phase 1 limits: only the `fixed` variation mode is honoured;
// multi-subpath paths render the first subpath only.

import Foundation

public struct CalligraphicBrush: Equatable {
    public let angle: Double      // degrees, screen-fixed
    public let roundness: Double  // 0...100
    public let size: Double       // pt

    public init(angle: Double, roundness: Double, size: Double) {
        self.angle = angle
        self.roundness = roundness
        self.size = size
    }
}

private let SAMPLE_INTERVAL_PT: Double = 1.0
private let CUBIC_SAMPLES: Int = 32
private let QUADRATIC_SAMPLES: Int = 24

extension CalligraphicBrush {
    /// The place on the tip's edge at the parameter `t` of the oval, seen from
    /// its middle.
    fileprivate func edge(_ t: Double) -> (Double, Double) {
        let a = size / 2.0
        let u = a * cos(t), v = a * (roundness / 100.0) * sin(t)
        let turn = angle * (Double.pi / 180)
        return (u * cos(turn) - v * sin(turn), u * sin(turn) + v * cos(turn))
    }

    /// The parameter of the place that lies furthest to the side of the normal
    /// (−sin θ, cos θ) of a path in the direction θ. Half a turn on lies the
    /// one furthest to the other side.
    fileprivate func touch(_ tangent: Double) -> Double {
        let d = angle * (Double.pi / 180) - tangent
        return atan2(roundness / 100.0 * cos(d), sin(d))
    }
}

/// The edge of what the tip sweeps over along `commands`, without its two ends:
/// where the oval touches it, the oval's points whose tangent is the path's
/// (STROKES.md, Calligraphic). Returns the closed polygon's points (forward on
/// the side of the normal, then back on the other). Empty array on degenerate
/// input.
public func calligraphicOutline(_ commands: [PathCommand],
                                _ brush: CalligraphicBrush) -> [(Double, Double)] {
    outline(of: sampleStrokePath(commands), brush)
}

private func outline(of samples: [Sample], _ brush: CalligraphicBrush) -> [(Double, Double)] {
    if samples.count < 2 { return [] }
    func side(_ s: Sample, _ halfTurn: Double) -> (Double, Double) {
        let (x, y) = brush.edge(brush.touch(s.tangent) + halfTurn)
        return (s.x + x, s.y + y)
    }
    return samples.map { side($0, 0) } + samples.reversed().map { side($0, .pi) }
}

/// All that the brush fills for one piece of a path, in one nonzero fill: the
/// outline, and the tip itself at both ends (STROKES.md, Calligraphic), an oval
/// in 32 parts that goes round the way the outline does and begins where that
/// touches it. A closed piece has no ends, and a dot is one tip.
public func calligraphicShapes(_ commands: [PathCommand],
                               _ brush: CalligraphicBrush) -> [[(Double, Double)]] {
    let parts = 32
    let samples = sampleStrokePath(commands)
    guard let first = samples.first, let last = samples.last else { return [] }
    func tip(_ s: Sample) -> [(Double, Double)] {
        (0..<parts).map { k in
            let (x, y) = brush.edge(brush.touch(s.tangent) - 2 * Double.pi * Double(k) / Double(parts))
            return (s.x + x, s.y + y)
        }
    }
    // Not `==`: a place on the curve of a click can be off in its last digit.
    if samples.allSatisfy({ abs($0.x - first.x) < 1e-6 && abs($0.y - first.y) < 1e-6 }) { return [tip(first)] }
    return [outline(of: samples, brush)] + (first == last ? [] : [tip(first), tip(last)])
}

private struct Sample: Equatable {
    let x: Double
    let y: Double
    let tangent: Double // radians
}

private func sampleStrokePath(_ commands: [PathCommand]) -> [Sample] {
    var out: [Sample] = []
    var cx: Double = 0.0, cy: Double = 0.0
    var sx: Double = 0.0, sy: Double = 0.0
    var started = false
    // S-4's guard, and it cannot be `out.isEmpty` the way the art flattener's
    // is: `out` here holds SAMPLES, which a bare moveTo does not emit, so an
    // empty accumulator does not mean "no current point". This flag is exactly
    // "a current point has been established", which is what
    // `flattenPathCommands`' non-empty check means in a walk whose accumulator
    // holds vertices.
    var hasCurrent = false

    for cmd in commands {
        switch cmd {
        case .moveTo(let x, let y):
            if started { return out }
            cx = x; cy = y; sx = x; sy = y
            hasCurrent = true
        case .lineTo(let x, let y):
            sampleLine(&out, x0: cx, y0: cy, x1: x, y1: y)
            cx = x; cy = y; started = true; hasCurrent = true
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            sampleCubic(&out, x0: cx, y0: cy, x1: x1, y1: y1,
                        x2: x2, y2: y2, x3: x, y3: y)
            cx = x; cy = y; started = true; hasCurrent = true
        case .quadTo(let x1, let y1, let x, let y):
            sampleQuadratic(&out, x0: cx, y0: cy, x1: x1, y1: y1, x2: x, y2: y)
            cx = x; cy = y; started = true; hasCurrent = true
        case .closePath:
            // S-4: a LEADING ClosePath is a no-op (JYH, fleet council
            // 2026-07-27). This is the FOURTH first-subpath walker in the tree
            // and the second one that got the ruling wrong: without the guard
            // it returned the still-empty sample list, so the CALLIGRAPHIC
            // brush -- the Phase-1 default -- drew nothing at all on a path
            // whose `d` begins with Z. Wrong identically in both ports, so no
            // equivalence gate could see it; gated now by
            // test_fixtures/algorithms/calligraphic_outline.json.
            //
            // NOT `cx == sx && cy == sy`: at a moveTo-then-Z degenerate subpath
            // those are equal too, and there the close is REAL -- it ends the
            // subpath instead of letting the walk run on into the next one.
            if !hasCurrent { continue }
            if cx != sx || cy != sy {
                sampleLine(&out, x0: cx, y0: cy, x1: sx, y1: sy)
            }
            // On to the first place, as at any other corner.
            if let first = out.first { out.append(first) }
            return out
        default:
            // Smooth/arc variants unsupported in Phase 1; bail.
            return out
        }
    }
    return out
}

private func sampleLine(_ out: inout [Sample],
                        x0: Double, y0: Double, x1: Double, y1: Double) {
    let len = ((x1 - x0) * (x1 - x0) + (y1 - y0) * (y1 - y0)).squareRoot()
    if len == 0.0 { return }
    let tangent = atan2(y1 - y0, x1 - x0)
    // `if len == 0.0` above is FALSE for NaN, so a NaN coordinate reaches this
    // conversion, where `Int(_:)` was a precondition failure. Rust's
    // `.ceil() as u32` yields 0 for NaN and `max(1, …)` lifts it to one
    // interval; saturatingInt agrees at THAT end, which is the end that is
    // reachable and gated (both ports assert a four-point polygon). It does not
    // agree at the top: a huge finite length saturates to Int.max here and
    // u32::MAX there, and both ports then loop on a count no renderer could
    // consume. Risk R9; the top end is banked, not fixed.
    let n = max(1, saturatingInt((len / SAMPLE_INTERVAL_PT).rounded(.up)))
    let startI = out.isEmpty ? 0 : 1
    for i in startI...n {
        let t = Double(i) / Double(n)
        out.append(Sample(
            x: x0 + (x1 - x0) * t,
            y: y0 + (y1 - y0) * t,
            tangent: tangent))
    }
}

private func sampleCubic(_ out: inout [Sample],
                         x0: Double, y0: Double, x1: Double, y1: Double,
                         x2: Double, y2: Double, x3: Double, y3: Double) {
    let startI = out.isEmpty ? 0 : 1
    for i in startI...CUBIC_SAMPLES {
        let t = Double(i) / Double(CUBIC_SAMPLES)
        let u = 1.0 - t
        let x = u*u*u * x0 + 3*u*u*t * x1 + 3*u*t*t * x2 + t*t*t * x3
        let y = u*u*u * y0 + 3*u*u*t * y1 + 3*u*t*t * y2 + t*t*t * y3
        let dx = 3*u*u * (x1 - x0) + 6*u*t * (x2 - x1) + 3*t*t * (x3 - x2)
        let dy = 3*u*u * (y1 - y0) + 6*u*t * (y2 - y1) + 3*t*t * (y3 - y2)
        let tangent: Double
        if dx == 0.0 && dy == 0.0 {
            tangent = atan2(y3 - y0, x3 - x0)
        } else {
            tangent = atan2(dy, dx)
        }
        out.append(Sample(x: x, y: y, tangent: tangent))
    }
}

private func sampleQuadratic(_ out: inout [Sample],
                             x0: Double, y0: Double, x1: Double, y1: Double,
                             x2: Double, y2: Double) {
    let startI = out.isEmpty ? 0 : 1
    for i in startI...QUADRATIC_SAMPLES {
        let t = Double(i) / Double(QUADRATIC_SAMPLES)
        let u = 1.0 - t
        let x = u*u * x0 + 2*u*t * x1 + t*t * x2
        let y = u*u * y0 + 2*u*t * y1 + t*t * y2
        let dx = 2*u * (x1 - x0) + 2*t * (x2 - x1)
        let dy = 2*u * (y1 - y0) + 2*t * (y2 - y1)
        let tangent: Double
        if dx == 0.0 && dy == 0.0 {
            tangent = atan2(y2 - y0, x2 - x0)
        } else {
            tangent = atan2(dy, dx)
        }
        out.append(Sample(x: x, y: y, tangent: tangent))
    }
}
