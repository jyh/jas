import Foundation

// MARK: - Path text layout
//
// Walks the arc length of a flattened path and places one glyph per
// character at the center of its arc-length interval. Mirrors
// `path_text_layout.rs` / `.ml` / `.py`.

public struct PathGlyph {
    public let idx: Int
    public let offset: Double
    public let width: Double
    /// The spacing after it.
    public let after: Double
    public let cx: Double
    public let cy: Double
    public let angle: Double
    public let overflow: Bool
}

public struct PathTextLayout {
    public let glyphs: [PathGlyph]
    public let totalLength: Double
    public let fontSize: Double
    public let charCount: Int
    /// Row 112: the (x, y, tangent angle) at `startOffset`, so an EMPTY layout
    /// still has a caret position (`cursorPos(0)`); nil on a degenerate path.
    public let start: (Double, Double, Double)?
}

private func arcLengths(_ pts: [(Double, Double)]) -> [Double] {
    if pts.isEmpty { return [0.0] }
    var out: [Double] = [0.0]
    var prev = pts[0]
    for i in 1..<pts.count {
        let (x, y) = pts[i]
        let dx = x - prev.0, dy = y - prev.1
        out.append(out.last! + (dx * dx + dy * dy).squareRoot())
        prev = pts[i]
    }
    return out
}

private func sampleAtArc(_ pts: [(Double, Double)], _ lens: [Double], _ arcIn: Double)
    -> (Double, Double, Double) {
    let n = pts.count
    if n < 2 {
        let (x, y) = n == 1 ? pts[0] : (0.0, 0.0)
        return (x, y, 0.0)
    }
    let arc = max(0.0, arcIn)
    for i in 1..<n {
        if lens[i] >= arc {
            let seg = lens[i] - lens[i - 1]
            let t = seg > 0 ? (arc - lens[i - 1]) / seg : 0.0
            let (ax, ay) = pts[i - 1]
            let (bx, by) = pts[i]
            return (ax + t * (bx - ax), ay + t * (by - ay), atan2(by - ay, bx - ax))
        }
    }
    let last = n - 1
    let (ax, ay) = pts[last - 1]
    let (bx, by) = pts[last]
    return (bx, by, atan2(by - ay, bx - ax))
}

/// Layout `content` along the curve described by `d`, starting at the
/// fractional `startOffset` (0…1) along the path's arc length, with `spacing`
/// after each letter. `startOffset` is unclamped: an anchored line may begin
/// before the path.
public func layoutPathText(_ d: [PathCommand],
                           content: String,
                           startOffset: Double,
                           fontSize: Double,
                           spacing: Double = 0,
                           measure: @escaping (String) -> Double) -> PathTextLayout {
    let after = shapedSpacingAfterRuns([content], [measure], spacing: spacing)
    return layoutAt(d, fontSize: fontSize, letters: Array(zip(letterWidths(content, measure), after))) { total in startOffset * total }
}

/// Lay out `tp`'s letters from the exact starting arc length the painter uses
/// (`tp.startArc(total:advance:)`). `letters`: each one's own width and the spacing
/// after it, as they are drawn (`pathLetterWidths`). Mirrors Rust `layout_path_element`.
public func layoutPathElement(_ tp: TextPath, letters: [(width: Double, after: Double)]) -> PathTextLayout {
    let advance = letters.reduce(0.0) { $0 + $1.width + $1.after }
    return layoutAt(tp.d, fontSize: tp.fontSize, letters: letters) { total in
        tp.startArc(total: total, advance: advance)
    }
}

private func layoutAt(_ d: [PathCommand], fontSize: Double, letters: [(width: Double, after: Double)],
                      startArcForTotal: (Double) -> Double) -> PathTextLayout {
    let pts = flattenPathCommands(d)
    let lens = arcLengths(pts)
    let total = lens.last ?? 0.0
    let n = letters.count
    if total <= 0 || pts.isEmpty {
        return PathTextLayout(glyphs: [], totalLength: total, fontSize: fontSize, charCount: n,
                              start: nil)
    }
    let startArc = startArcForTotal(total)
    let start = sampleAtArc(pts, lens, startArc)
    var curArc = startArc
    var glyphs: [PathGlyph] = []
    for (i, (width, after)) in letters.enumerated() {
        // The letter's own middle, as it is painted: the spacing after it is
        // no part of it (SVG 2, text on a path; TYPE_TOOL.md).
        let centerArc = curArc + width / 2
        let overflow = centerArc < 0.0 || centerArc > total
        let (cx, cy, angle) = sampleAtArc(pts, lens, min(centerArc, total))
        glyphs.append(PathGlyph(idx: i, offset: curArc, width: width, after: after,
                                cx: cx, cy: cy, angle: angle, overflow: overflow))
        curArc += width + after
    }
    return PathTextLayout(glyphs: glyphs, totalLength: total, fontSize: fontSize, charCount: n,
                          start: start)
}

public extension PathTextLayout {
    /// Caret position (x, y, tangent angle) for `cursor`. With no glyphs it is
    /// the start point along the tangent (row 112); nil only on a degenerate path.
    func cursorPos(_ cursor: Int) -> (Double, Double, Double)? {
        let n = glyphs.count
        if n == 0 { return start }
        if cursor == 0 {
            let g = glyphs[0]
            let dx = -cos(g.angle) * g.width / 2
            let dy = -sin(g.angle) * g.width / 2
            return (g.cx + dx, g.cy + dy, g.angle)
        }
        if cursor >= n {
            let g = glyphs[n - 1]
            let right = g.width / 2 + g.after
            let dx = cos(g.angle) * right
            let dy = sin(g.angle) * right
            return (g.cx + dx, g.cy + dy, g.angle)
        }
        let g = glyphs[cursor]
        let dx = -cos(g.angle) * g.width / 2
        let dy = -sin(g.angle) * g.width / 2
        return (g.cx + dx, g.cy + dy, g.angle)
    }

    func hitTest(_ x: Double, _ y: Double) -> Int {
        let n = glyphs.count
        if n == 0 { return 0 }
        var bestIdx = 0
        var bestDist = Double.infinity
        for i in 0..<n {
            let g = glyphs[i]
            if g.overflow { continue }  // not drawn, so not clicked
            let half = g.width / 2
            let bx = g.cx - cos(g.angle) * half
            let by = g.cy - sin(g.angle) * half
            let ax = g.cx + cos(g.angle) * (half + g.after)
            let ay = g.cy + sin(g.angle) * (half + g.after)
            let db = ((x - bx) * (x - bx) + (y - by) * (y - by)).squareRoot()
            let da = ((x - ax) * (x - ax) + (y - ay) * (y - ay)).squareRoot()
            if db < bestDist { bestDist = db; bestIdx = i }
            if da < bestDist { bestDist = da; bestIdx = i + 1 }
        }
        return bestIdx
    }
}
