// Path-level operations: anchor insertion / deletion, eraser split,
// cubic/quad evaluation + projection. The Swift analogue of
// jas_dioxus/src/geometry/path_ops.rs.
//
// L2 primitives per NATIVE_BOUNDARY.md §5 — path geometry is shared
// across vector-illustration apps. interpreter/YamlToolEffects.swift's
// doc.path.* effects call into this module.

import Foundation

// MARK: - Basic helpers

/// Linear interpolation.
public func lerp(_ a: Double, _ b: Double, _ t: Double) -> Double {
    a + t * (b - a)
}

/// Evaluate a cubic Bezier at parameter t.
public func evalCubic(
    _ x0: Double, _ y0: Double,
    _ x1: Double, _ y1: Double,
    _ x2: Double, _ y2: Double,
    _ x3: Double, _ y3: Double,
    _ t: Double
) -> (Double, Double) {
    let mt = 1 - t
    let x = pow(mt, 3) * x0
        + 3 * pow(mt, 2) * t * x1
        + 3 * mt * pow(t, 2) * x2
        + pow(t, 3) * x3
    let y = pow(mt, 3) * y0
        + 3 * pow(mt, 2) * t * y1
        + 3 * mt * pow(t, 2) * y2
        + pow(t, 3) * y3
    return (x, y)
}

/// Evaluate a quadratic Bezier at parameter t.
public func evalQuad(
    _ x0: Double, _ y0: Double,
    _ x1: Double, _ y1: Double,
    _ x2: Double, _ y2: Double,
    _ t: Double
) -> (Double, Double) {
    let mt = 1 - t
    let x = mt * mt * x0 + 2 * mt * t * x1 + t * t * x2
    let y = mt * mt * y0 + 2 * mt * t * y1 + t * t * y2
    return (x, y)
}

/// Endpoint of a path command (ClosePath has no endpoint → nil).
public func cmdEndpoint(_ cmd: PathCommand) -> (Double, Double)? {
    switch cmd {
    case .moveTo(let x, let y): return (x, y)
    case .lineTo(let x, let y): return (x, y)
    case .curveTo(_, _, _, _, let x, let y): return (x, y)
    case .quadTo(_, _, let x, let y): return (x, y)
    case .smoothCurveTo(_, _, let x, let y): return (x, y)
    case .smoothQuadTo(let x, let y): return (x, y)
    case .arcTo(_, _, _, _, _, let x, let y): return (x, y)
    case .closePath: return nil
    }
}

// MARK: - A path as it is opened: lines and curves that say all they are

/// The same path with no command that leans on the one before it: a curve that
/// carries on from the last (`S`, `T`) with its first handle written out, and an
/// arc (`A`) as one cubic for each quarter turn, or part of one.
///
/// Every way into a document reads its paths through this (the SVG reader, and
/// the reader of work saved inside the app), so what draws, selects, dashes, cuts
/// or prints a path never meets one of the three. Mirrors Rust `plain_segments`.
public func plainSegments(_ commands: [PathCommand]) -> [PathCommand] {
    var out: [PathCommand] = []
    out.reserveCapacity(commands.count)
    var at = (0.0, 0.0), start = (0.0, 0.0)
    // The last handle of the curve just drawn, if that was a cubic, or a
    // quadratic: each carries on from its own kind alone.
    var cubic: (Double, Double)?, quad: (Double, Double)?
    for cmd in commands {
        let (fromCubic, fromQuad) = (cubic, quad)
        (cubic, quad) = (nil, nil)
        func mirrored(_ h: (Double, Double)?) -> (Double, Double) {
            h.map { (2 * at.0 - $0.0, 2 * at.1 - $0.1) } ?? at
        }
        switch cmd {
        case .smoothCurveTo(let x2, let y2, let x, let y):
            let (x1, y1) = mirrored(fromCubic)
            cubic = (x2, y2)
            out.append(.curveTo(x1: x1, y1: y1, x2: x2, y2: y2, x: x, y: y))
        case .smoothQuadTo(let x, let y):
            let (x1, y1) = mirrored(fromQuad)
            quad = (x1, y1)
            out.append(.quadTo(x1: x1, y1: y1, x: x, y: y))
        case .arcTo(let rx, let ry, let rotation, let large, let sweep, let x, let y):
            out += arcCurves(from: at, radii: (rx, ry), rotation: rotation, large: large, sweep: sweep, to: (x, y))
        case .curveTo(_, _, let x2, let y2, _, _):
            cubic = (x2, y2)
            out.append(cmd)
        case .quadTo(let x1, let y1, _, _):
            quad = (x1, y1)
            out.append(cmd)
        case .moveTo, .lineTo, .closePath:
            out.append(cmd)
        }
        at = cmdEndpoint(cmd) ?? start
        if case .moveTo = cmd { start = at }
    }
    return out
}

/// An arc of an ellipse as cubic curves, one for each quarter turn or part of one
/// (SVG 2, implementation notes B.2). Sizes too small to reach from `from` to `to`
/// are grown until they do; an arc with no size, or that ends where it starts, is
/// the line to its end, as a browser draws it. Mirrors Rust `arc_curves`, sum for
/// sum: the two write the same digits.
private func arcCurves(
    from: (Double, Double), radii: (Double, Double), rotation: Double,
    large: Bool, sweep: Bool, to: (Double, Double)
) -> [PathCommand] {
    let line = [PathCommand.lineTo(to.0, to.1)]
    let (rx, ry) = (abs(radii.0), abs(radii.1))
    if rx == 0 || ry == 0 || from == to { return line }
    let turned = rotation * (Double.pi / 180)
    let (sin, cos) = (Foundation.sin(turned), Foundation.cos(turned))
    // Half the way from end to end, where the ellipse is a circle of radius 1 that
    // stands level.
    let (hx, hy) = ((to.0 - from.0) / 2, (to.1 - from.1) / 2)
    let (ux, uy) = ((cos * hx + sin * hy) / rx, (cos * hy - sin * hx) / ry)
    let reach = (ux * ux + uy * uy).squareRoot()
    // The short way round so large a circle leaves the line by less than a hair of
    // it, and the sums below would lose that hair and more.
    if !large && reach < 1e-7 { return line }
    // The centre is `rise` half-ways off the middle, square to the way. Half a turn
    // is its own case: there the last digit of `reach`, which is not the same on
    // every computer, would move the centre by its square root. It is also the arc
    // whose sizes are grown: round the middle, through both ends.
    var (rise, turn) = (0.0, Double.pi)
    if !(reach > 1 - 1e-12) {
        let short = 2 * asin(reach)
        (rise, turn) = ((1 - reach * reach).squareRoot() / reach, large ? 2 * Double.pi - short : short)
    }
    if large == sweep { rise = -rise }
    let (cx, cy) = (-rise * uy, rise * ux)
    if !sweep { turn = -turn }
    let pieces = max(1, (abs(turn) / (Double.pi / 2) - 1e-6).rounded(.up))
    let handle = 4.0 / 3.0 * tan(turn / pieces / 4)
    // The point of that circle `i` pieces on from the start, as a direction from the
    // centre, and the place on the page of a point beside it.
    let (sx, sy) = (-ux - cx, -uy - cy)
    func on(_ i: Double) -> (Double, Double) {
        let (s, c) = (Foundation.sin(turn * i / pieces), Foundation.cos(turn * i / pieces))
        return (sx * c - sy * s, sx * s + sy * c)
    }
    let (mx, my) = ((from.0 + to.0) / 2, (from.1 + to.1) / 2)
    func place(_ px: Double, _ py: Double) -> (Double, Double) {
        let (x, y) = ((cx + px) * rx, (cy + py) * ry)
        return (mx + cos * x - sin * y, my + sin * x + cos * y)
    }
    var out: [PathCommand] = []
    for i in 0..<Int(pieces) {
        let (a, b) = (on(Double(i)), on(Double(i) + 1))
        let (x1, y1) = place(a.0 - handle * a.1, a.1 + handle * a.0)
        let (x2, y2) = place(b.0 + handle * b.1, b.1 - handle * b.0)
        let (x, y) = i + 1 == Int(pieces) ? to : place(b.0, b.1)
        // Sizes past what a number holds draw nothing anyone could see bend.
        guard [x1, y1, x2, y2, x, y].allSatisfy(\.isFinite) else { return line }
        out.append(.curveTo(x1: x1, y1: y1, x2: x2, y2: y2, x: x, y: y))
    }
    return out
}

// MARK: - Flattening

/// Flatten path commands into a polyline with a parallel cmd-index
/// map. Mirrors Smooth/PathEraser's flatten_with_cmd_map.
public func flattenWithCmdMap(
    _ cmds: [PathCommand]
) -> ([(Double, Double)], [Int]) {
    var pts: [(Double, Double)] = []
    var map: [Int] = []
    var cx: Double = 0
    var cy: Double = 0
    let steps = flattenSteps
    for (cmdIdx, cmd) in cmds.enumerated() {
        switch cmd {
        case .moveTo(let x, let y), .lineTo(let x, let y):
            pts.append((x, y))
            map.append(cmdIdx)
            cx = x; cy = y
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            for i in 1...steps {
                let t = Double(i) / Double(steps)
                let mt = 1 - t
                let px = pow(mt, 3) * cx
                    + 3 * pow(mt, 2) * t * x1
                    + 3 * mt * pow(t, 2) * x2
                    + pow(t, 3) * x
                let py = pow(mt, 3) * cy
                    + 3 * pow(mt, 2) * t * y1
                    + 3 * mt * pow(t, 2) * y2
                    + pow(t, 3) * y
                pts.append((px, py))
                map.append(cmdIdx)
            }
            cx = x; cy = y
        case .quadTo(let x1, let y1, let x, let y):
            for i in 1...steps {
                let t = Double(i) / Double(steps)
                let mt = 1 - t
                let px = pow(mt, 2) * cx + 2 * mt * t * x1 + pow(t, 2) * x
                let py = pow(mt, 2) * cy + 2 * mt * t * y1 + pow(t, 2) * y
                pts.append((px, py))
                map.append(cmdIdx)
            }
            cx = x; cy = y
        case .closePath:
            // skip
            break
        default:
            if let (ex, ey) = cmdEndpoint(cmd) {
                pts.append((ex, ey))
                map.append(cmdIdx)
                cx = ex; cy = ey
            }
        }
    }
    return (pts, map)
}

/// One piece of a path (`pathPieces`) as Smooth and the Paintbrush's edit ask it: its
/// commands, its flattened points where they are drawn, and which command each point is of.
/// Twin of Rust `FlatPiece`.
struct FlatPiece {
    var cmds: [PathCommand]
    let points: [(Double, Double)]
    let of: [Int]

    /// The piece with every command from the one its point `from` is of to the one its point
    /// `to` is of replaced by curves fitted to `through`. The curves begin where the first of
    /// those commands begins. The move that begins the piece is never replaced: from there, the
    /// first command is the one after it.
    ///
    /// `through` and `error` are said where the path is drawn, as `points` is; `place` leads
    /// there from the path's own coordinates, and `back` leads back.
    func refit(
        from: Int, to: Int, through: [(Double, Double)], error: Double,
        place: ((Double, Double)) -> (Double, Double),
        back: ((Double, Double)) -> (Double, Double)
    ) -> [PathCommand] {
        let first = max(of[from], 1), last = of[to]
        let begin = place(cmdEndpoint(cmds[first - 1]) ?? (0, 0))
        let curves: [PathCommand] = fitCurve(points: [begin] + through, error: error).map { c in
            let h1 = back((c.c1x, c.c1y)), h2 = back((c.c2x, c.c2y)), end = back((c.p2x, c.p2y))
            return .curveTo(x1: h1.0, y1: h1.1, x2: h2.0, y2: h2.1, x: end.0, y: end.1)
        }
        return Array(cmds[..<first]) + curves + Array(cmds[(last + 1)...])
    }

    /// Whether this piece is closed (`closePath` at the end) and the arc
    /// crossing the seam between `lo` and `hi` (`lo <= hi`) is shorter by
    /// flattened length (closing line included) than the arc that does not
    /// cross by more than `1e-9` of the whole ring's perimeter. Ties (within
    /// `1e-9` of the perimeter) go to the non-crossing arc.
    /// Twin of Rust `FlatPiece::shorter_arc_crosses_seam` (same running sum order).
    func shorterArcCrossesSeam(lo: Int, hi: Int) -> Bool {
        guard case .closePath? = cmds.last, points.count >= 2 else { return false }
        func seg(_ a: (Double, Double), _ b: (Double, Double)) -> Double {
            hypot(b.0 - a.0, b.1 - a.1)
        }
        var directLen = 0.0
        for i in lo..<hi {
            directLen += seg(points[i], points[i + 1])
        }
        let last = points.count - 1
        var seamLen = 0.0
        for i in hi..<last {
            seamLen += seg(points[i], points[i + 1])
        }
        seamLen += seg(points[last], points[0])
        for i in 0..<lo {
            seamLen += seg(points[i], points[i + 1])
        }
        return directLen - seamLen > 1e-9 * (directLen + seamLen)
    }

    /// Replace the seam-crossing arc (from `hi` across `closePath` to `lo`,
    /// with `lo < hi` and `of[lo] != of[hi]`) on a closed piece with curves
    /// fitted to `through` (running in the piece's forward direction, from
    /// `hi` across the seam to `lo`). Twin of Rust `FlatPiece::refit_across_seam`.
    func refitAcrossSeam(
        lo: Int, hi: Int, through: [(Double, Double)], error: Double,
        place: ((Double, Double)) -> (Double, Double),
        back: ((Double, Double)) -> (Double, Double)
    ) -> [PathCommand] {
        let cLo = of[lo], cHi = of[hi]
        let atEnd = (hi + 1 == points.count) || (of[hi + 1] != cHi)
        let keepStart = cLo + 1
        let keepEnd = atEnd ? (cHi + 1) : cHi
        let startPt = cmdEndpoint(cmds[cLo]) ?? (0, 0)
        let endPt = cmdEndpoint(cmds[keepEnd - 1]) ?? (0, 0)
        let begin = place(endPt)
        let curves: [PathCommand] = fitCurve(points: [begin] + through, error: error).map { c in
            let h1 = back((c.c1x, c.c1y)), h2 = back((c.c2x, c.c2y)), end = back((c.p2x, c.p2y))
            return .curveTo(x1: h1.0, y1: h1.1, x2: h2.0, y2: h2.1, x: end.0, y: end.1)
        }
        return [.moveTo(startPt.0, startPt.1)] + Array(cmds[keepStart..<keepEnd]) + curves + [.closePath]
    }
}

/// The pieces of `d`, each flattened by itself. `place` says where a point of the path is
/// drawn. Twin of Rust `flat_pieces`.
func flatPieces(_ d: [PathCommand], place: ((Double, Double)) -> (Double, Double)) -> [FlatPiece] {
    pathPieces(d).map { cmds in
        let (points, of) = flattenWithCmdMap(cmds)
        return FlatPiece(cmds: cmds, points: points.map(place), of: of)
    }
}

// MARK: - Projection
//
// Every distance below comes from Foundation's `hypot`, matching Rust's six
// `.hypot` calls in geometry/path_ops.rs. The naive
// `(dx*dx + dy*dy).squareRoot()` squares first and saturates to +inf above
// ~1e154, which turns `closestOnCubic`'s scan and trisection comparisons into
// +inf-against-+inf.

/// Closest-point projection onto a line segment. Returns (distance, t).
public func closestOnLine(
    _ x0: Double, _ y0: Double, _ x1: Double, _ y1: Double,
    _ px: Double, _ py: Double
) -> (Double, Double) {
    let dx = x1 - x0
    let dy = y1 - y0
    let lenSq = dx * dx + dy * dy
    if lenSq == 0 {
        let d = hypot(px - x0, py - y0)
        return (d, 0)
    }
    var t = ((px - x0) * dx + (py - y0) * dy) / lenSq
    t = max(0, min(1, t))
    let qx = x0 + t * dx
    let qy = y0 + t * dy
    let d = hypot(px - qx, py - qy)
    return (d, t)
}

/// Closest-point projection onto a cubic. 50-sample coarse pass +
/// 20-iter trisection refinement — native-equivalent.
public func closestOnCubic(
    _ x0: Double, _ y0: Double,
    _ x1: Double, _ y1: Double,
    _ x2: Double, _ y2: Double,
    _ x3: Double, _ y3: Double,
    _ px: Double, _ py: Double
) -> (Double, Double) {
    let steps = 50
    var bestDist = Double.infinity
    var bestT = 0.0
    for i in 0...steps {
        let t = Double(i) / Double(steps)
        let (bx, by) = evalCubic(x0, y0, x1, y1, x2, y2, x3, y3, t)
        let d = hypot(px - bx, py - by)
        if d < bestDist { bestDist = d; bestT = t }
    }
    var lo = max(bestT - 1.0 / Double(steps), 0)
    var hi = min(bestT + 1.0 / Double(steps), 1)
    for _ in 0..<20 {
        let t1 = lo + (hi - lo) / 3
        let t2 = hi - (hi - lo) / 3
        let (bx1, by1) = evalCubic(x0, y0, x1, y1, x2, y2, x3, y3, t1)
        let (bx2, by2) = evalCubic(x0, y0, x1, y1, x2, y2, x3, y3, t2)
        let d1 = hypot(px - bx1, py - by1)
        let d2 = hypot(px - bx2, py - by2)
        if d1 < d2 { hi = t2 } else { lo = t1 }
    }
    bestT = (lo + hi) / 2
    let (bx, by) = evalCubic(x0, y0, x1, y1, x2, y2, x3, y3, bestT)
    bestDist = hypot(px - bx, py - by)
    return (bestDist, bestT)
}

/// Closest-point projection onto a quadratic Bezier. 50-sample coarse +
/// 20-iter trisection refinement. Matches `closestOnCubic`.
public func closestOnQuad(
    _ x0: Double, _ y0: Double,
    _ x1: Double, _ y1: Double,
    _ x2: Double, _ y2: Double,
    _ px: Double, _ py: Double
) -> (Double, Double) {
    let steps = 50
    var bestDist = Double.infinity
    var bestT = 0.0
    for i in 0...steps {
        let t = Double(i) / Double(steps)
        let (bx, by) = evalQuad(x0, y0, x1, y1, x2, y2, t)
        let d = hypot(px - bx, py - by)
        if d < bestDist { bestDist = d; bestT = t }
    }
    var lo = max(bestT - 1.0 / Double(steps), 0)
    var hi = min(bestT + 1.0 / Double(steps), 1)
    for _ in 0..<20 {
        let t1 = lo + (hi - lo) / 3
        let t2 = hi - (hi - lo) / 3
        let (bx1, by1) = evalQuad(x0, y0, x1, y1, x2, y2, t1)
        let (bx2, by2) = evalQuad(x0, y0, x1, y1, x2, y2, t2)
        let d1 = hypot(px - bx1, py - by1)
        let d2 = hypot(px - bx2, py - by2)
        if d1 < d2 { hi = t2 } else { lo = t1 }
    }
    bestT = (lo + hi) / 2
    let (bx, by) = evalQuad(x0, y0, x1, y1, x2, y2, bestT)
    bestDist = hypot(px - bx, py - by)
    return (bestDist, bestT)
}

/// Find which segment of a path `(px, py)` is closest to, plus the
/// t-on-that-segment. Returns `(cmd_idx, t)` — the index refers to
/// the LineTo / CurveTo / QuadTo / ClosePath command that owns the segment.
public func closestSegmentAndT(
    _ d: [PathCommand], _ px: Double, _ py: Double
) -> (Int, Double)? {
    var bestDist = Double.infinity
    var bestSeg = 0
    var bestT = 0.0
    var cx: Double = 0
    var cy: Double = 0
    var sx: Double = 0
    var sy: Double = 0
    for (i, cmd) in d.enumerated() {
        switch cmd {
        case .moveTo(let x, let y):
            cx = x; cy = y; sx = x; sy = y
        case .lineTo(let x, let y):
            let (dist, t) = closestOnLine(cx, cy, x, y, px, py)
            if dist < bestDist { bestDist = dist; bestSeg = i; bestT = t }
            cx = x; cy = y
        case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
            let (dist, t) = closestOnCubic(cx, cy, x1, y1, x2, y2, x, y, px, py)
            if dist < bestDist { bestDist = dist; bestSeg = i; bestT = t }
            cx = x; cy = y
        case .quadTo(let x1, let y1, let x, let y):
            let (dist, t) = closestOnQuad(cx, cy, x1, y1, x, y, px, py)
            if dist < bestDist { bestDist = dist; bestSeg = i; bestT = t }
            cx = x; cy = y
        case .closePath:
            if hypot(sx - cx, sy - cy) > 1e-12 {
                let (dist, t) = closestOnLine(cx, cy, sx, sy, px, py)
                if dist < bestDist { bestDist = dist; bestSeg = i; bestT = t }
            }
            cx = sx; cy = sy
        default:
            if let (ex, ey) = cmdEndpoint(cmd) { cx = ex; cy = ey }
        }
    }
    return bestDist.isFinite ? (bestSeg, bestT) : nil
}

// MARK: - Splitting

/// Split a cubic at t. Returns `(first, second)` where each is a
/// tuple of (x1, y1, x2, y2, x, y) — control handles + end point.
public func splitCubic(
    _ x0: Double, _ y0: Double,
    _ x1: Double, _ y1: Double,
    _ x2: Double, _ y2: Double,
    _ x3: Double, _ y3: Double,
    _ t: Double
) -> (
    (Double, Double, Double, Double, Double, Double),
    (Double, Double, Double, Double, Double, Double)
) {
    let a1x = lerp(x0, x1, t), a1y = lerp(y0, y1, t)
    let a2x = lerp(x1, x2, t), a2y = lerp(y1, y2, t)
    let a3x = lerp(x2, x3, t), a3y = lerp(y2, y3, t)
    let b1x = lerp(a1x, a2x, t), b1y = lerp(a1y, a2y, t)
    let b2x = lerp(a2x, a3x, t), b2y = lerp(a2y, a3y, t)
    let mx = lerp(b1x, b2x, t), my = lerp(b1y, b2y, t)
    return (
        (a1x, a1y, b1x, b1y, mx, my),
        (b2x, b2y, a3x, a3y, x3, y3)
    )
}

/// Split a cubic at t, returning two `PathCommand.curveTo` values.
public func splitCubicCmdAt(
    _ p0: (Double, Double),
    _ x1: Double, _ y1: Double, _ x2: Double, _ y2: Double,
    _ x: Double, _ y: Double,
    _ t: Double
) -> (PathCommand, PathCommand) {
    let (first, second) = splitCubic(p0.0, p0.1, x1, y1, x2, y2, x, y, t)
    return (
        .curveTo(x1: first.0, y1: first.1,
                 x2: first.2, y2: first.3,
                 x: first.4, y: first.5),
        .curveTo(x1: second.0, y1: second.1,
                 x2: second.2, y2: second.3,
                 x: second.4, y: second.5)
    )
}

/// Split a quadratic at t, returning two `PathCommand.quadTo` values.
public func splitQuadCmdAt(
    _ p0: (Double, Double),
    _ qx: Double, _ qy: Double, _ x: Double, _ y: Double,
    _ t: Double
) -> (PathCommand, PathCommand) {
    let ax = lerp(p0.0, qx, t), ay = lerp(p0.1, qy, t)
    let bx = lerp(qx, x, t), by = lerp(qy, y, t)
    let cx = lerp(ax, bx, t), cy = lerp(ay, by, t)
    return (
        .quadTo(x1: ax, y1: ay, x: cx, y: cy),
        .quadTo(x1: bx, y1: by, x: x, y: y)
    )
}

// MARK: - Anchor deletion

private func isAnchorCmd(_ cmd: PathCommand) -> Bool {
    switch cmd {
    case .moveTo, .lineTo, .curveTo, .quadTo: return true
    default: return false
    }
}

private func penBefore(_ d: [PathCommand], _ idx: Int) -> (Double, Double) {
    var px = 0.0, py = 0.0, sx = 0.0, sy = 0.0
    for c in d[..<idx] {
        switch c {
        case .moveTo(let x, let y): px = x; py = y; sx = x; sy = y
        case .closePath: px = sx; py = sy
        default:
            if let (ex, ey) = cmdEndpoint(c) { px = ex; py = ey }
        }
    }
    return (px, py)
}

private func isCloseOrMove(_ cmd: PathCommand) -> Bool {
    switch cmd {
    case .closePath, .moveTo: return true
    default: return false
    }
}

private func isSegmentCmd(_ cmd: PathCommand) -> Bool {
    switch cmd {
    case .lineTo, .curveTo, .quadTo: return true
    default: return false
    }
}

private func mergeSegments(
    _ prevPt: (Double, Double),
    _ cmdAt: PathCommand,
    _ cmdAfter: PathCommand
) -> PathCommand {
    if case .lineTo = cmdAt, case .lineTo(let x, let y) = cmdAfter {
        return .lineTo(x, y)
    }
    let (px, py) = prevPt
    let (c1x, c1y): (Double, Double)
    switch cmdAt {
    case .curveTo(let x1, let y1, _, _, _, _): (c1x, c1y) = (x1, y1)
    case .quadTo(let x1, let y1, _, _):
        (c1x, c1y) = (px + (2.0 / 3.0) * (x1 - px), py + (2.0 / 3.0) * (y1 - py))
    default: (c1x, c1y) = (px, py)
    }
    let (c2x, c2y, ex, ey): (Double, Double, Double, Double)
    switch cmdAfter {
    case .curveTo(_, _, let x2, let y2, let x, let y): (c2x, c2y, ex, ey) = (x2, y2, x, y)
    case .quadTo(let x1, let y1, let x, let y):
        (c2x, c2y, ex, ey) = (x + (2.0 / 3.0) * (x1 - x), y + (2.0 / 3.0) * (y1 - y), x, y)
    case .lineTo(let x, let y): (c2x, c2y, ex, ey) = (x, y, x, y)
    default: (c2x, c2y, ex, ey) = (px, py, px, py)
    }
    return .curveTo(x1: c1x, y1: c1y, x2: c2x, y2: c2y, x: ex, y: ey)
}

/// Delete the anchor at `anchorIdx` from `d`. Returns nil if the
/// result would have < 2 anchors. A subpath that falls below 2 distinct
/// anchors is removed whole (with its `.closePath`), leaving other
/// subpaths intact. In a closed subpath whose closing segment returns to
/// the starting `.moveTo`, start and closing return count as one anchor
/// and deleting either joins the last segment to the first by their outer
/// handles.
public func deleteAnchorFromPath(
    _ d: [PathCommand], _ anchorIdx: Int
) -> [PathCommand]? {
    guard anchorIdx >= 0 && anchorIdx < d.count && isAnchorCmd(d[anchorIdx]) else {
        return d
    }

    var sStart = anchorIdx
    while sStart > 0 {
        if case .moveTo = d[sStart] { break }
        sStart -= 1
    }
    var sEnd = anchorIdx + 1
    while sEnd < d.count {
        if case .moveTo = d[sEnd] { break }
        sEnd += 1
    }

    let sub = Array(d[sStart..<sEnd])
    let localIdx = anchorIdx - sStart
    let subAnchors = sub.enumerated().compactMap { isAnchorCmd($0.element) ? $0.offset : nil }

    let hasClose: Bool
    if case .closePath = sub.last { hasClose = true } else { hasClose = false }
    var closedReturn = false
    if hasClose, subAnchors.count >= 2, subAnchors[subAnchors.count - 1] == sub.count - 2,
       case .moveTo(let sx, let sy) = sub[0] {
        let lastCmd = sub[subAnchors[subAnchors.count - 1]]
        if isSegmentCmd(lastCmd), let (lx, ly) = cmdEndpoint(lastCmd),
           hypot(lx - sx, ly - sy) <= 1e-6 {
            closedReturn = true
        }
    }

    let effectiveCount = subAnchors.count - (closedReturn ? 1 : 0)
    let lastAnchorIdx = subAnchors.last ?? 0
    let newSub: [PathCommand]
    if effectiveCount <= 2 {
        newSub = []
    } else if closedReturn && (localIdx == 0 || localIdx == lastAnchorIdx) {
        let firstSeg = sub[1]
        let lastSeg = sub[lastAnchorIdx]
        if isSegmentCmd(firstSeg), let (nx, ny) = cmdEndpoint(firstSeg) {
            let prevPt = penBefore(sub, lastAnchorIdx)
            let mergedClose = mergeSegments(prevPt, lastSeg, firstSeg)
            var out: [PathCommand] = [.moveTo(nx, ny)]
            out.append(contentsOf: sub[2..<lastAnchorIdx])
            out.append(mergedClose)
            out.append(contentsOf: sub[(lastAnchorIdx + 1)...])
            newSub = out
        } else {
            newSub = []
        }
    } else if localIdx == 0, case .moveTo = sub[0] {
        if sub.count > 1, isSegmentCmd(sub[1]), let (nx, ny) = cmdEndpoint(sub[1]) {
            var out: [PathCommand] = [.moveTo(nx, ny)]
            out.append(contentsOf: sub.dropFirst(2))
            newSub = out
        } else {
            newSub = []
        }
    } else if localIdx == lastAnchorIdx
        || (localIdx + 1 < sub.count && isCloseOrMove(sub[localIdx + 1])) {
        var out = Array(sub[..<localIdx])
        out.append(contentsOf: sub[(localIdx + 1)...])
        newSub = out
    } else {
        let cmdAt = sub[localIdx]
        let cmdAfter = sub[localIdx + 1]
        if isSegmentCmd(cmdAt) && isSegmentCmd(cmdAfter) {
            let merged = mergeSegments(penBefore(sub, localIdx), cmdAt, cmdAfter)
            var out = Array(sub[..<localIdx])
            out.append(merged)
            out.append(contentsOf: sub[(localIdx + 2)...])
            newSub = out
        } else {
            var out = Array(sub[..<localIdx])
            out.append(contentsOf: sub[(localIdx + 1)...])
            newSub = out
        }
    }

    var result = Array(d[..<sStart])
    result.append(contentsOf: newSub)
    result.append(contentsOf: d[sEnd...])
    if result.filter(isAnchorCmd).count < 2 {
        return nil
    }
    return result
}

// MARK: - Anchor insertion

/// Result of inserting an anchor along a segment.
public struct InsertAnchorResult: Equatable {
    public let commands: [PathCommand]
    public let firstNewIdx: Int
    public let anchorX: Double
    public let anchorY: Double
}

/// Insert an anchor at parameter `t` along the segment at `segIdx`.
/// Returns the new command list plus the new anchor's position.
public func insertPointInPath(
    _ d: [PathCommand], _ segIdx: Int, _ t: Double
) -> InsertAnchorResult {
    var result: [PathCommand] = []
    var cx: Double = 0
    var cy: Double = 0
    var sx: Double = 0
    var sy: Double = 0
    var firstNewIdx = 0
    var anchorX = 0.0
    var anchorY = 0.0
    for (i, cmd) in d.enumerated() {
        if i == segIdx {
            switch cmd {
            case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
                let (first, second) = splitCubic(cx, cy, x1, y1, x2, y2, x, y, t)
                firstNewIdx = result.count
                anchorX = first.4; anchorY = first.5
                result.append(.curveTo(
                    x1: first.0, y1: first.1,
                    x2: first.2, y2: first.3,
                    x: first.4, y: first.5))
                result.append(.curveTo(
                    x1: second.0, y1: second.1,
                    x2: second.2, y2: second.3,
                    x: second.4, y: second.5))
                cx = x; cy = y
                continue
            case .quadTo(let x1, let y1, let x, let y):
                let (q1, q2) = splitQuadCmdAt((cx, cy), x1, y1, x, y, t)
                firstNewIdx = result.count
                if let (mx, my) = cmdEndpoint(q1) {
                    anchorX = mx; anchorY = my
                }
                result.append(q1)
                result.append(q2)
                cx = x; cy = y
                continue
            case .lineTo(let x, let y):
                let mx = lerp(cx, x, t), my = lerp(cy, y, t)
                firstNewIdx = result.count
                anchorX = mx; anchorY = my
                result.append(.lineTo(mx, my))
                result.append(.lineTo(x, y))
                cx = x; cy = y
                continue
            case .closePath:
                let mx = lerp(cx, sx, t), my = lerp(cy, sy, t)
                firstNewIdx = result.count
                anchorX = mx; anchorY = my
                result.append(.lineTo(mx, my))
                result.append(.closePath)
                cx = sx; cy = sy
                continue
            default: break
            }
        }
        switch cmd {
        case .moveTo(let x, let y): cx = x; cy = y; sx = x; sy = y
        case .closePath: cx = sx; cy = sy
        default:
            if let (ex, ey) = cmdEndpoint(cmd) { cx = ex; cy = ey }
        }
        result.append(cmd)
    }
    return InsertAnchorResult(
        commands: result, firstNewIdx: firstNewIdx,
        anchorX: anchorX, anchorY: anchorY)
}

// MARK: - Eraser

/// First half of a command split at `t` (LineTo/CurveTo/QuadTo aware).
/// For segments without a native split representation, falls back to a
/// LineTo to the interpolated endpoint.
public func entryCmd(
    _ cmd: PathCommand, _ start: (Double, Double), _ t: Double
) -> PathCommand {
    switch cmd {
    case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
        return splitCubicCmdAt(start, x1, y1, x2, y2, x, y, t).0
    case .quadTo(let qx, let qy, let x, let y):
        return splitQuadCmdAt(start, qx, qy, x, y, t).0
    default:
        let end = cmdEndpoint(cmd) ?? start
        return .lineTo(start.0 + t * (end.0 - start.0),
                       start.1 + t * (end.1 - start.1))
    }
}

/// Second half of a command split at `t`.
public func exitCmd(
    _ cmd: PathCommand, _ start: (Double, Double), _ t: Double
) -> PathCommand {
    switch cmd {
    case .curveTo(let x1, let y1, let x2, let y2, let x, let y):
        return splitCubicCmdAt(start, x1, y1, x2, y2, x, y, t).1
    case .quadTo(let qx, let qy, let x, let y):
        return splitQuadCmdAt(start, qx, qy, x, y, t).1
    default:
        let end = cmdEndpoint(cmd) ?? start
        return .lineTo(end.0, end.1)
    }
}

/// A place on a path: a command, and how far along it.
private typealias PathPlace = (cmd: Int, t: Double)

/// The part of the line from `a` to `b` that is inside `rect` (left, top, right, bottom;
/// its edges are inside), as how far along the line it begins and ends. Nil for a line
/// that misses `rect`, and for one that only touches it in a point. Twin of Rust
/// `line_inside`.
private func lineInside(
    _ a: (Double, Double), _ b: (Double, Double), _ rect: (Double, Double, Double, Double)
) -> (Double, Double)? {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1)
    var (from, to) = (0.0, 1.0)
    for (p, q) in [(-dx, a.0 - rect.0), (dx, rect.2 - a.0), (-dy, a.1 - rect.1), (dy, rect.3 - a.1)] {
        if p == 0 {
            // The line runs beside this edge: all of it is on one side.
            if q < 0 { return nil }
        } else if p < 0 {
            from = max(from, q / p)
        } else {
            to = min(to, q / p)
        }
    }
    return from < to ? (from, to) : nil
}

/// The commands of a path between two places on it, as a path that begins with a move.
/// Twin of Rust `stretch`.
private func stretch(_ cmds: [PathCommand], from: PathPlace, to: PathPlace) -> [PathCommand] {
    func part(_ k: Int, _ a: Double, _ b: Double) -> PathCommand {
        let start = cmdEndpoint(cmds[k - 1]) ?? (0, 0)
        let cut = b < 1 ? entryCmd(cmds[k], start, b) : cmds[k]
        return a > 0 ? exitCmd(cut, start, a / b) : cut
    }
    let (x, y) = cmdEndpoint(part(from.cmd, 0, from.t)) ?? (0, 0)
    var out: [PathCommand] = [.moveTo(x, y)]
    for k in from.cmd...to.cmd {
        let a = k == from.cmd ? from.t : 0
        let b = k == to.cmd ? to.t : 1
        if a < b { out.append(part(k, a, b)) }
    }
    return out
}

/// What the eraser leaves of one piece of a path (`pathPieces`): the stretches that were
/// not inside `rect`, each an open path, in the piece's own order. Nil when nothing of the
/// piece was inside. A stretch no larger than `size`, the eraser at rest, across and down,
/// goes as well: nobody wants the specks beside a cut.
///
/// `place` says where a point of the piece is drawn; `rect` and `size` are said there. A closed piece is
/// cut as a line that comes back to its start, the side its close draws included: the stretch
/// that goes over the start is one stretch, and the last. Where a curve is cut is read off its
/// flattened parts; the curve itself is split, so what is left of it bends as it did.
/// Twin of Rust `erase_piece`.
func erasePiece(
    _ piece: [PathCommand],
    place: (Double, Double) -> (Double, Double),
    rect: (Double, Double, Double, Double), size: Double
) -> [[PathCommand]]? {
    guard let first = piece.first, let start = cmdEndpoint(first) else { return nil }
    var cmds = piece
    cmds[0] = .moveTo(start.0, start.1)
    var closed = false
    if case .closePath? = cmds.last {
        closed = true
        cmds.removeLast()
        // The side the close draws, if it draws one; a move and a close alone are a dot.
        let end = cmds.last.flatMap(cmdEndpoint)
        if cmds.count == 1 || end?.0 != start.0 || end?.1 != start.1 {
            cmds.append(.lineTo(start.0, start.1))
        }
    }
    func drawn(_ d: [PathCommand]) -> [(Double, Double)] { flattenPathCommands(d).map { place($0.0, $0.1) } }
    let flat = drawn(cmds)
    // What is under the eraser, line by line, from one place on the piece to another. Where one
    // goes on from the one before, nothing is between them, and that goes below as a speck.
    var under: [(from: PathPlace, to: PathPlace)] = []
    var at = 0
    for k in cmds.indices.dropFirst() {
        let parts: Int
        switch cmds[k] {
        case .curveTo, .quadTo: parts = elementFlattenSteps
        default: parts = 1
        }
        for i in 0..<parts {
            if let (a, b) = lineInside(flat[at], flat[at + 1], rect) {
                let from: PathPlace = (k, (Double(i) + a) / Double(parts))
                let to: PathPlace = (k, (Double(i) + b) / Double(parts))
                under.append((from, to))
            }
            at += 1
        }
    }
    guard let one = under.first, let last = under.last else { return nil }
    let head = stretch(cmds, from: (1, 0), to: one.from)
    var tail = stretch(cmds, from: last.to, to: (cmds.count - 1, 1))
    var kept = zip(under, under.dropFirst()).map { stretch(cmds, from: $0.to, to: $1.from) }
    if closed {
        tail += head.dropFirst()
    } else {
        kept.insert(head, at: 0)
    }
    kept.append(tail)
    return kept.filter { d in
        let points = drawn(d)
        return points.contains { a in points.contains { b in a.0 - b.0 > size || a.1 - b.1 > size } }
    }
}

// MARK: - Path ↔ PolygonSet adapters
//
// Blob Brush's commit path needs to hand PathElem geometry to the
// Algorithms/Boolean module (which speaks in `BoolPolygonSet` /
// `BoolRing` terms) and then convert the unioned / subtracted result
// back to `[PathCommand]` for the new element's `d` field. The
// algorithm module is deliberately geometry-only; this pair is the
// element-level bridge.
//
// `BoolPolygonSet` is `[BoolRing]`, `BoolRing` is `[(Double, Double)]`
// — same shape as `flattenPathToRings`, which we reuse verbatim for
// the forward direction. The reverse direction emits
// `MoveTo` + LineTos + `ClosePath` per ring.

/// Flatten a `PathCommand` list to the `BoolPolygonSet` shape expected
/// by Algorithms/Boolean. Alias for `flattenPathToRings`, named to
/// match BLOB_BRUSH_TOOL.md §Commit pipeline.
public func pathToPolygonSet(_ d: [PathCommand]) -> BoolPolygonSet {
    flattenPathToRings(d)
}

/// Emit a `[PathCommand]` from a `BoolPolygonSet`. One
/// `MoveTo` + LineTos + `ClosePath` subpath per ring. Rings with
/// fewer than 3 vertices are dropped (a 1- or 2-vertex "ring" has
/// no interior).
public func polygonSetToPath(_ ps: BoolPolygonSet) -> [PathCommand] {
    var out: [PathCommand] = []
    for ring in ps {
        if ring.count < 3 { continue }
        out.append(.moveTo(ring[0].0, ring[0].1))
        for i in 1..<ring.count {
            out.append(.lineTo(ring[i].0, ring[i].1))
        }
        out.append(.closePath)
    }
    return out
}

/// Push a `BoolPolygonSet` through an affine matrix, vertex by vertex.
///
/// The Blob Brush merge needs this because its two inputs live in different
/// spaces: the swept region arrives in DOCUMENT space from the point buffer,
/// while an element's `d` is in the element's own LOCAL space, related to the
/// document by `transform`. Comparing them raw makes the merge match on where
/// the artwork is STORED rather than where it is DRAWN.
/// Ring order and vertex order are preserved; a mirroring matrix flips
/// winding, which the boolean layer re-derives, so nothing here depends on it.
/// Mirrors Rust `transform_polygon_set`. See BLOB_BRUSH_TOOL.md §Transform.
public func transformPolygonSet(_ ps: BoolPolygonSet,
                                _ t: Transform) -> BoolPolygonSet {
    ps.map { ring in ring.map { t.applyPoint($0.0, $0.1) } }
}
