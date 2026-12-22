import Foundation

// A gradient that goes on past its last stop, `repeat` or `reflect` (GRADIENT.md,
// *How it is drawn*): what is kept of one that another program wrote, and the plain
// stops that the canvas, whose gradients only pad, draws it with. Twin of Rust's
// `algorithms/gradient_spread.rs`.

private extension GradientStop {
    func moved(to location: Double) -> GradientStop {
        GradientStop(color: color, opacity: opacity, location: location, midpointToNext: midpointToNext)
    }
}

/// The stops of a linear gradient that repeats or reflects, whose one length goes
/// from `lo` to `hi` on the line it has here: with a stop at each end of the
/// length, moved along by whole lengths where it lies outside the line. One that no
/// move brings inside is longer than half the line, and at most two of it are seen:
/// they are said, as a pad.
func spreadLinear(_ stops: [GradientStop], _ spread: SpreadMethod, from lo: Double, to hi: Double) -> ([GradientStop], SpreadMethod) {
    guard let first = stops.first, let last = stops.last else { return (stops, spread) }
    var said = stops
    if first.location > 0 { said.insert(first.moved(to: 0), at: 0) }
    if last.location < 100 { said.append(last.moved(to: 100)) }
    let back = said.reversed().map { $0.moved(to: 100 - $0.location) }
    let length = hi - lo
    func say(_ start: Double, _ turn: Double) -> [GradientStop] {
        let one = spread == .reflect && isOdd(turn) ? back : said
        return one.map { $0.moved(to: start + length * $0.location / 100) }
    }
    if lo >= -1e-9 && hi <= 100 + 1e-9 { return (say(lo, 0), spread) }
    let turn = (lo / length).rounded(.down)
    let start = lo - turn * length
    if start + length <= 100 + 1e-9 { return (say(start, turn), spread) }
    var two = start > 0 ? say(start - length, turn + 1) : []
    // A reflection goes on with the colour that the length before ends with.
    let again = !two.isEmpty && spread == .reflect ? 1 : 0
    two += say(start, turn).dropFirst(again)
    return (cutToLine(two), .pad)
}

private func isOdd(_ n: Double) -> Bool { abs(n.truncatingRemainder(dividingBy: 2)) == 1 }

/// The most lengths that are drawn. The colour that the last one ends with goes on.
private let mostLengths = 256.0

/// The line from `p` to `q`, whose stops are `stops`, and those stops, drawn as
/// `spread` says over all of `seen` (the corners of what is painted) with stops
/// alone: they are said again for each length.
func saidAgain(_ stops: [GradientStop], _ spread: SpreadMethod, from p: (x: Double, y: Double), to q: (x: Double, y: Double),
               seen: [(x: Double, y: Double)]) -> (from: (x: Double, y: Double), to: (x: Double, y: Double), stops: [GradientStop]) {
    let dx = q.x - p.x, dy = q.y - p.y, line = dx * dx + dy * dy
    guard spread != .pad, let first = stops.first, let last = stops.last,
          last.location - first.location > 1e-7, line > 0 else { return (p, q, stops) }
    let a = first.location / 100, length = last.location / 100 - a
    // Which length each corner is in; the first one is number 0.
    var lo = 0.0, hi = 1.0
    for c in seen {
        let along: Double = ((c.x - p.x) * dx + (c.y - p.y) * dy) / line
        let t: Double = (along - a) / length
        lo = min(lo, t.rounded(.down))
        hi = max(hi, t.rounded(.up))
    }
    lo = max(lo, -mostLengths / 2)
    hi = min(hi, mostLengths / 2)
    func at(_ n: Double) -> (x: Double, y: Double) { (p.x + (a + n * length) * dx, p.y + (a + n * length) * dy) }
    let one = stops.map { $0.moved(to: ($0.location / 100 - a) / length) }
    return (at(lo), at(hi), lengths(one, spread, Int(lo), Int(hi)))
}

/// The same of a radial, from its focus out to its circle. One whose focus is not
/// inside its circle is left as it is.
func saidAgain(_ stops: [GradientStop], _ spread: SpreadMethod, focus: (x: Double, y: Double), center: (x: Double, y: Double),
               radius: Double, seen: [(x: Double, y: Double)]) -> (center: (x: Double, y: Double), radius: Double, stops: [GradientStop]) {
    let dx = center.x - focus.x, dy = center.y - focus.y, k = radius * radius - dx * dx - dy * dy
    guard spread != .pad, let first = stops.first, let last = stops.last, last.location > 1e-7, k > 0 else { return (center, radius, stops) }
    let length = last.location / 100
    // The circles go from the focus outwards; a corner is on number t.
    var far = 0.0
    for c in seen {
        let wx = c.x - focus.x, wy = c.y - focus.y
        let along: Double = wx * dx + wy * dy
        let root: Double = (along * along + k * (wx * wx + wy * wy)).squareRoot()
        far = max(far, (root - along) / k)
    }
    let n = min(max((far / length).rounded(.up), 1), mostLengths)
    var one = stops.map { $0.moved(to: $0.location / last.location) }
    if first.location > 0 { one.insert(first.moved(to: 0), at: 0) }
    let out = n * length
    return ((focus.x + out * dx, focus.y + out * dy), out * radius, lengths(one, spread, 0, Int(n)))
}

/// `one` length's stops, from 0 to 1, said for each length from `lo` up to `hi`:
/// locations from 0 to 100.
private func lengths(_ one: [GradientStop], _ spread: SpreadMethod, _ lo: Int, _ hi: Int) -> [GradientStop] {
    let back = one.reversed().map { $0.moved(to: 1 - $0.location) }
    let count = Double(hi - lo)
    return (lo..<hi).flatMap { m -> [GradientStop] in
        let stops = spread == .reflect && m % 2 != 0 ? back : one
        let before = Double(m - lo)
        return stops.map { $0.moved(to: min(max((before + $0.location) / count, 0), 1) * 100) }
    }
}
