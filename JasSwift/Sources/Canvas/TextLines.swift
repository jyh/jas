import Foundation

/// The lines under and through letters, where every app draws them: an underline
/// 0.12 of the size below the baseline, a strikethrough 0.3 above it, each 0.07 of
/// the size thick and never under 1. Mirrors Rust `text_runs::decorations`.

/// The lines a range at `size` wears, its element saying `element` of them: how far
/// below the baseline the middle of each is, how thick. Mirrors Rust `lines_worn`.
func linesWorn(_ element: String, _ t: Tspan?, _ size: Double) -> [(below: Double, thick: Double)] {
    let worn = t?.textDecoration ?? element.split(separator: " ").map(String.init)
    return [("underline", 0.12), ("line-through", -0.3)].filter { worn.contains($0.0) }
        .map { (below: $0.1 * size, thick: max(size * 0.07, 1)) }
}

/// A piece of a line worn by letters that follow each other at one size, one
/// height, and one decoration fill, or by one turned letter: from `x0` to `x1`
/// of the element, turned by `angle` radians about where it starts on the
/// letters' baseline.
struct TextLine: Equatable {
    var x0: Double, x1: Double
    let baseline: Double, below: Double, thick: Double, angle: Double
    /// Row 624: the fill of whoever declares `text-decoration` (the tspan's
    /// effective fill when `t.textDecoration != nil`, else the element's fill).
    let fill: Fill?
    /// Row 754: the stroke of whoever declares `text-decoration` (the tspan's
    /// effective stroke when `t.textDecoration != nil`, else the element's stroke).
    let stroke: Stroke?
    /// The range's share of the scales: the line is drawn in a frame of the angle and
    /// then this scale about its beginning, `(x1 - x0) / h` long.
    var h = 1.0, v = 1.0
}

/// The lines of one laid-out line of `v`, its letters drawn at `size` and turned by
/// `turn`. A line goes with its letters, raised and turned as they are, and over a
/// justified line's stretched spaces; not over the space a line is broken at.
/// When `begins` is provided, characters with `begins[idx] == false` continue the
/// previous turned shaped letter (virama-joined conjuncts, Row 710) rather than
/// starting a separate rotated line piece.
func textLines(of v: Text, _ layout: TextLayout, _ line: LineInfo, size: Double, turn: Double, shown: [String]? = nil, begins: [Bool]? = nil) -> [TextLine] {
    let texts = v.tspans.enumerated().map { (i, t) in
        (shown != nil && i < shown!.count) ? shown![i] : t.content
    }
    let rangeEdges = wholeRangeEdges(texts)
    var owner: [Int] = []
    for i in v.tspans.indices {
        owner += Array(repeating: i, count: rangeEdges[i + 1] - rangeEdges[i])
    }
    let glyphs = layout.glyphs[line.glyphStart..<line.glyphEnd].filter { $0.idx < line.end && !$0.isTrailingSpace && $0.idx < owner.count }
    let lineDown = parseBaselineShift(v.baselineShift, fontSize: v.fontSize).1
    var out: [TextLine] = []
    for kind in 0..<2 {
        var open: Int? = nil
        for g in glyphs {
            let t = v.tspans[owner[g.idx]], own = pieceSize(t, text: v.fontSize, drawn: size), scale = pieceScale(v, t)
            let worn = linesWorn(v.textDecoration, t, own).first { ($0.below < 0) == (kind == 1) }
            guard let worn else { open = nil; continue }
            let decoFill: Fill? = t.textDecoration != nil ? t.effectiveFill(v.fill) : v.fill
            let decoStroke: Stroke? = t.textDecoration != nil ? t.effectiveStroke(v.stroke) : v.stroke
            let piece = TextLine(x0: g.x, x1: g.right, baseline: line.baselineY + pieceDown(t, text: v.fontSize, lineDown: lineDown), below: worn.below, thick: worn.thick,
                                 angle: t.rotate.map { $0 * (Double.pi / 180) } ?? turn, fill: decoFill, stroke: decoStroke, h: scale.h, v: scale.v)
            let continuesTurned = begins != nil && g.idx < begins!.count && !begins![g.idx]
            if let i = open,
               out[i].angle == piece.angle, out[i].h == piece.h, out[i].v == piece.v,
               (piece.angle == 0 || continuesTurned),
               out[i].baseline == piece.baseline, out[i].below == piece.below, out[i].fill == piece.fill, out[i].stroke == piece.stroke {
                out[i].x1 = max(out[i].x1, piece.x1)
            } else {
                out.append(piece)
                open = out.count - 1
            }
        }
    }
    return out
}
