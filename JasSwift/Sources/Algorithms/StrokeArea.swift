import Foundation

// The area that a line covers when it is stroked, as an outline whose curves
// are curves (specification/STROKES.md, *Outline Stroke*).
//
// Each side of the line gives a strip, each corner a wedge, each free end a
// cap. The area is the union of them all, which OutlineBoolean.swift makes. The
// two long edges of a curve's strip are no cubics; they are drawn as cubics
// that leave them nowhere further than `fine`, or a fiftieth of half the width
// if that is less.
//
// The twin of jas_dioxus/src/algorithms/stroke_area.rs, function by function.

/// How far the edge of a strip may lie from where it should, in points.
private let fine = 0.01

/// What a line is drawn with.
struct StrokePen {
    var width: Double
    var join: LineJoin
    var miter: Double
}

/// A line: its sides, whether the last is joined to the first, and the cap of
/// its two ends, which a closed one does not use. One without sides is a dot
/// `at` a place, turned `way`.
struct DrawnLine {
    var sides: [OutlineSide]
    var closed: Bool
    var cap: LineCap
    var at: Pt
    var way: Pt
}

/// The lines of a path, a line for each piece. A piece that goes nowhere is a
/// dot; a mere `M` is nothing.
func linesOf(_ path: [PathCommand], _ cap: LineCap) -> [DrawnLine] {
    pathPieces(path).compactMap { piece in
        guard piece.count > 1 else { return nil }
        let (sides, closed) = pieceSides(piece)
        let at: Pt
        if case let .moveTo(x, y) = piece[0] {
            at = (x, y)
        } else {
            guard let first = sides.first else { return nil }
            at = first.a
        }
        return DrawnLine(sides: closed ? closedRing(sides) : sides, closed: closed, cap: cap, at: at, way: (1.0, 0.0))
    }
}

/// How long a side is: a line exactly, a curve as its 20 chords (STROKES.md,
/// *How a path is measured*).
private struct Measured {
    let side: OutlineSide
    /// The length up to the end of each chord.
    var upto: [Double] = []

    init(_ side: OutlineSide) {
        self.side = side
        let n = side.isStraight ? 1 : 20
        var from = side.a, long = 0.0
        for i in 1...n {
            let to = i == n ? side.b : side.at(Double(i) / Double(n))
            long += ptDist(from, to)
            upto.append(long)
            from = to
        }
    }
    var long: Double {
        upto[upto.count - 1]
    }
    /// The t of the place `s` along it.
    func place(_ s: Double) -> Double {
        let i = upto.firstIndex { $0 > s } ?? upto.count - 1
        let before = i == 0 ? 0.0 : upto[i - 1]
        let share = upto[i] > before ? ((s - before) / (upto[i] - before)).held(0.0, 1.0) : 0.0
        return (Double(i) + share) / Double(upto.count)
    }
}

/// More dashes or stamps of a brush than this are not joined: the time grows
/// with their square, and these take some seconds (STROKES.md, Outline Stroke).
let mostPieces = 5_000

/// About how many dashes `pattern` makes of `lines`.
func dashCount(_ lines: [DrawnLine], _ pattern: [Double]) -> Double {
    let long = sumOf(lines.flatMap { $0.sides.map { Measured($0).long } }), period = sumOf(pattern)
    return period > 1e-9 ? long / period * Double(pattern.count) / 2 : 0
}

/// The dashes of `line`, whose pattern begins `offset` inside itself. A dash of
/// length 0 is a dot, turned along the line. On a closed line a dash that
/// reaches the end goes on in the one that begins there.
func dashesOf(_ line: DrawnLine, _ given: [Double], _ offset: Double) -> [DrawnLine] {
    let none = 1e-9
    let pattern = given.count % 2 == 1 ? given + given : given
    let period = sumOf(pattern)
    if !(period > none) || !offset.isFinite || line.sides.isEmpty {
        return [line]
    }
    let parts = line.sides.map { Measured($0) }.filter { $0.long > none }
    if parts.isEmpty { return [line] }
    var begins = [0.0]
    for m in parts {
        begins.append(begins[begins.count - 1] + m.long)
    }
    let total = begins[parts.count]
    var i = 0
    var left = offset.truncatingRemainder(dividingBy: period)
    if left < 0.0 { left += period }
    while left >= pattern[i] && left > 0.0 {
        left -= pattern[i]
        i = (i + 1) % pattern.count
    }
    var spans: [(Double, Double)] = []
    var at = -left
    while at < total - none {
        let end = at + pattern[i]
        if i % 2 == 0 {
            spans.append((fmax(at, 0.0), fmin(end, total)))
        }
        at = end
        i = (i + 1) % pattern.count
    }
    func between(_ from: Double, _ to: Double) -> [OutlineSide] {
        zip(parts, begins).compactMap { m, b in
            let s0 = fmax(from - b, 0.0), s1 = fmin(to - b, m.long)
            if s1 - s0 <= none { return nil }
            let t0 = s0 <= none ? 0.0 : m.place(s0), t1 = s1 >= m.long - none ? 1.0 : m.place(s1)
            return t0 == 0.0 && t1 == 1.0 ? m.side : m.side.part(t0, t1)
        }
    }
    if spans.count == 1 && spans[0].0 <= none && spans[0].1 >= total - none {
        return [line]
    }
    var out = spans.map { from, to in
        let sides = between(from, to)
        if let first = sides.first {
            return DrawnLine(sides: sides, closed: false, cap: line.cap, at: first.a, way: (1.0, 0.0))
        }
        let k = min(begins.lastIndex { $0 <= from } ?? 0, parts.count - 1)
        let t = parts[k].place(from - begins[k])
        let v = parts[k].side.speed(t)
        let fast = ptDot(v, v).squareRoot()
        return DrawnLine(sides: [], closed: false, cap: line.cap, at: parts[k].side.at(t),
                         way: fast > 0.0 ? scaled(v, 1.0 / fast) : (1.0, 0.0))
    }
    if line.closed && out.count > 1 && spans[0].0 <= none && spans[spans.count - 1].1 >= total - none
        && !out[0].sides.isEmpty && !out[out.count - 1].sides.isEmpty {
        let first = out.removeFirst()
        out[out.count - 1].sides += first.sides
    }
    return out
}

private func scaled(_ p: Pt, _ by: Double) -> Pt {
    (p.0 * by, p.1 * by)
}

/// (−sin θ, cos θ) for the direction θ of `d`, which has length 1.
private func normal(_ d: Pt) -> Pt {
    (-d.1, d.0)
}

/// The direction in which a side leaves its beginning. nil for a side whose
/// points are all one.
private func wayOut(_ s: OutlineSide) -> Pt? {
    let near = 1e-9 * (1.0 + s.hull.size)
    let seen: [Pt] = s.h.map { [$0.0, $0.1, s.b] } ?? [s.b, s.b, s.b]
    return seen.first { ptDist($0, s.a) > near }.map { scaled(ptSub($0, s.a), 1.0 / ptDist($0, s.a)) }
}

/// The direction in which it arrives at its end.
private func wayIn(_ s: OutlineSide) -> Pt? {
    wayOut(s.reversed()).map { scaled($0, -1.0) }
}

/// The second derivative of a curve at `t`.
private func bend(_ s: OutlineSide, _ t: Double) -> Pt {
    guard let (h1, h2) = s.h else { return (0.0, 0.0) }
    let p = ptAdd(ptSub(h2, scaled(h1, 2.0)), s.a), q = ptAdd(ptSub(s.b, scaled(h2, 2.0)), h1)
    return scaled(ptLerp(p, q, t), 6.0)
}

/// How fast the edge at the distance `by` runs along with the curve, times the
/// square of the curve's speed: below 0 where the curve turns so tightly that
/// the edge runs backwards.
private func pace(_ s: OutlineSide, _ t: Double, _ by: Double) -> Double {
    let v = s.speed(t)
    return ptDot(v, v) - by * ptCross(v, bend(s, t)) / fmax(ptDot(v, v).squareRoot(), 1e-300)
}

/// The places between its ends where a curve turns as tightly as the pen is
/// wide to one side: there its edge has a point, and no cubic goes over it.
private func pointsOfTheEdge(_ s: OutlineSide, _ half: Double) -> [Double] {
    let n = 32
    var found: [Double] = []
    for by in [half, -half] {
        func at(_ i: Int) -> Double { Double(i) / Double(n) }
        for i in 0..<n {
            var lo = at(i), hi = at(i + 1)
            let low = pace(s, lo, by) < 0.0
            if low == (pace(s, hi, by) < 0.0) { continue }
            for _ in 0..<40 {
                let mid = (lo + hi) / 2.0
                if (pace(s, mid, by) < 0.0) == low { lo = mid } else { hi = mid }
            }
            found.append((lo + hi) / 2.0)
        }
    }
    found = found.filter { $0 > 1e-6 && $0 < 1.0 - 1e-6 }.sorted { $0.totalOrder($1) < 0 }
    var out: [Double] = []
    for t in found where out.isEmpty || t - out[out.count - 1] >= 1e-6 {
        out.append(t)
    }
    return out
}

/// The edge of a curve at the distance `by` along its normal, as one cubic,
/// and how far it strays. It leaves and arrives as the edge does; how far its
/// handles reach is told by the curvature there, and then both are stretched
/// alike until the middle is right.
private func edge(_ s: OutlineSide, _ by: Double, _ out: Pt, _ into: Pt) -> (OutlineSide, Double) {
    let a = ptAdd(s.a, scaled(normal(out), by)), b = ptAdd(s.b, scaled(normal(into), by))
    let chord = ptDist(a, b) / 3.0
    func reach(_ t: Double, _ d: Pt) -> Pt {
        let v = s.speed(t)
        let fast = ptDot(v, v)
        return fast.squareRoot() <= 1e-9 * (1.0 + chord) ? scaled(d, chord)
            : scaled(d, pace(s, t, by) / fast.squareRoot() / 3.0)
    }
    let d0 = reach(0.0, out), d1 = reach(1.0, into)
    func trueAt(_ t: Double) -> (Pt, Pt) {
        let v = s.speed(t)
        let fast = ptDot(v, v).squareRoot()
        let way = fast > 0.0 ? scaled(v, 1.0 / fast) : out
        return (ptAdd(s.at(t), scaled(normal(way), by)), way)
    }
    let pull = ptSub(d0, d1)
    let long = ptDot(pull, pull)
    var stretch = 1.0
    if long > 1e-12 {
        let wanted = ptDot(ptSub(trueAt(0.5).0, ptLerp(a, b, 0.5)), pull) / (0.375 * long)
        if wanted >= 0.5 && wanted <= 2.0 {
            stretch = wanted
        }
    }
    let made = OutlineSide.curve(a, ptAdd(a, scaled(d0, stretch)), ptSub(b, scaled(d1, stretch)), b)
    let strays = [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875].reduce(0.0) { w, t in
        let (p, way) = trueAt(t)
        return fmax(w, abs(ptDot(ptSub(made.at(t), p), normal(way))))
    }
    return (made, strays)
}

/// The ring round what the pen covers along a side, without its ends.
private func strips(_ s: OutlineSide, _ half: Double, _ out: inout [Outline]) {
    guard let d0 = wayOut(s), let d1 = wayIn(s) else { return }
    if s.isStraight {
        let n = scaled(normal(d0), half)
        out.append(Outline(points: [ptAdd(s.a, n), ptAdd(s.b, n), ptSub(s.b, n), ptSub(s.a, n)], rule: .nonzero))
        return
    }
    let cuts = [0.0] + pointsOfTheEdge(s, half) + [1.0]
    for (from, to) in zip(cuts, cuts.dropFirst()) {
        let part = from == 0.0 && to == 1.0 ? s : s.part(from, to)
        strip(part, half, from == 0.0 ? d0 : nil, to == 1.0 ? d1 : nil, 0, &out)
    }
}

private func strip(_ s: OutlineSide, _ half: Double, _ out: Pt?, _ into: Pt?, _ depth: Int, _ found: inout [Outline]) {
    guard let d0 = out ?? wayOut(s), let d1 = into ?? wayIn(s) else { return }
    let (right, r) = edge(s, half, d0, d1), (left, l) = edge(s, -half, d0, d1)
    // Not more than a little over a quarter of the way round in one piece.
    if depth < 10 && (fmax(r, l) > fmin(fine, half / 50.0) || ptDot(d0, d1) < -0.1) {
        let (first, second) = s.split(0.5)
        let v = s.speed(0.5)
        let fast = ptDot(v, v).squareRoot()
        let between = fast > 1e-9 ? scaled(v, 1.0 / fast) : nil
        strip(first, half, d0, between, depth + 1, &found)
        strip(second, half, between, d1, depth + 1, &found)
        return
    }
    let ring: OutlineRing = [right, .line(right.b, left.b), left.reversed(), .line(left.a, right.a)]
    found.append(.nonZero([ring.filter { !$0.isNothing }]))
}

/// The arc round `c` from `c` + `from` to `c` + `to`, the way that is not
/// longer than half a turn; `turn` says which when both are as long.
private func arc(_ c: Pt, _ from: Pt, _ to: Pt, _ turn: Double) -> [OutlineSide] {
    let sine = ptCross(from, to), cosine = ptDot(from, to)
    var angle = atan2(sine, cosine)
    if abs(angle) > Double.pi - 1e-9 {
        angle = copysign(Double.pi, turn)
    }
    let n = Int(fmax((abs(angle) / (Double.pi / 2.0) - 1e-9).rounded(.up), 1.0))
    let step = angle / Double(n)
    let k = 4.0 / 3.0 * tan(step / 4.0)
    func at(_ i: Int) -> Pt {
        if i == n { return to }
        let s = sin(step * Double(i)), c = cos(step * Double(i))
        return (from.0 * c - from.1 * s, from.0 * s + from.1 * c)
    }
    return (0..<n).map { i in
        let p = at(i), q = at(i + 1)
        return .curve(ptAdd(c, p), ptAdd(c, ptAdd(p, scaled(normal(p), k))), ptAdd(c, ptSub(q, scaled(normal(q), k))), ptAdd(c, q))
    }
}

/// What fills the corner at `p` between a side that arrives along `d0` and one
/// that leaves along `d1`.
private func corner(_ p: Pt, _ d0: Pt, _ d1: Pt, _ pen: StrokePen, _ out: inout [Outline]) {
    let half = pen.width / 2.0
    let sine = ptCross(d0, d1), cosine = ptDot(d0, d1)
    if abs(sine) < 1e-7 && cosine > 0.0 { return }
    // The open side of the corner is the one that the line turns away from.
    let side = sine > 0.0 ? -half : half
    let u0 = scaled(normal(d0), side), u1 = scaled(normal(d1), side)
    let a = ptAdd(p, u0), b = ptAdd(p, u1)
    if pen.join == .round {
        out.append(.nonZero([arc(p, u0, u1, -side) + [.line(b, p), .line(p, a)]]))
    } else if pen.join == .miter && 1.0 + cosine > 1e-9 && 2.0 / (1.0 + cosine) <= pen.miter * pen.miter {
        // The point of a mitre is 1/cos(half the turn) half widths away.
        let tip = ptAdd(p, scaled(ptAdd(u0, u1), 1.0 / (1.0 + cosine)))
        out.append(Outline(points: [p, a, tip, b], rule: .nonzero))
    } else {
        out.append(Outline(points: [p, a, b], rule: .nonzero))
    }
}

/// The cap on an end at `p`, from which the line goes the other way than `d`.
private func addCap(_ p: Pt, _ d: Pt, _ cap: LineCap, _ half: Double, _ out: inout [Outline]) {
    let n = scaled(normal(d), half)
    let right = ptAdd(p, n), left = ptSub(p, n), far = scaled(d, half)
    switch cap {
    case .butt: break
    case .square:
        out.append(Outline(points: [right, left, ptAdd(left, far), ptAdd(right, far)], rule: .nonzero))
    case .round:
        out.append(.nonZero([arc(p, n, far, -1.0) + arc(p, far, scaled(n, -1.0), -1.0) + [.line(left, right)]]))
    }
}

/// The pieces whose union is the area of a line.
private func pieces(_ line: DrawnLine, _ pen: StrokePen, _ out: inout [Outline]) {
    let half = pen.width / 2.0
    let sides: [(OutlineSide, Pt, Pt)] = line.sides.compactMap { s in
        guard let from = wayOut(s), let to = wayIn(s) else { return nil }
        return (s, from, to)
    }
    guard let first = sides.first, let last = sides.last else {
        addCap(line.at, scaled(line.way, -1.0), line.cap, half, &out)
        addCap(line.at, line.way, line.cap, half, &out)
        return
    }
    for (s, _, _) in sides {
        strips(s, half, &out)
        for t in s.folds() {
            // A curve that turns back on its own line has a corner there.
            let (before, after) = s.split(t)
            if let d0 = wayIn(before), let d1 = wayOut(after) {
                corner(s.at(t), d0, d1, pen, &out)
            }
        }
    }
    for (one, next) in zip(sides, sides.dropFirst()) {
        corner(next.0.a, one.2, next.1, pen, &out)
    }
    if line.closed {
        corner(first.0.a, last.2, first.1, pen, &out)
    } else {
        addCap(first.0.a, scaled(first.1, -1.0), line.cap, half, &out)
        addCap(last.0.b, last.2, line.cap, half, &out)
    }
}

/// What a stroke covers.
struct StrokeCovering {
    /// The shapes whose union is the line: `strokePieces`, or the outline of a
    /// width profile.
    var line: [Outline] = []
    /// Where the line may be; nil for everywhere.
    var within: Outline?
    /// Where it may not be.
    var without: [Outline] = []
    /// What is joined to it after that: the filled arrowheads.
    var beside: [Outline] = []
}

/// The shapes whose union is the area of the lines.
func strokePieces(_ lines: [DrawnLine], _ pen: StrokePen) -> [Outline] {
    var all: [Outline] = []
    for line in lines {
        pieces(line, pen, &all)
    }
    return all.filter { !$0.isEmpty }
}

/// The area of a stroke of about the width `width`, without idle anchors. nil
/// when there is nothing, or when it lies farther out than can be reckoned.
///
/// The arithmetic calls two places one that are nearer than a hundredth of a
/// point; a thin line is therefore made large first, until it is `large` wide.
func strokeArea(_ c: StrokeCovering, _ width: Double) -> Outline? {
    let large = 20.0
    let given = c.line + (c.within.map { [$0] } ?? []) + c.without + c.beside
    guard given.allSatisfy({ $0.isFinite && $0.isInReach }), width > 0.0 else { return nil }
    let far = given.filter { !$0.isEmpty }.map(boxOf).reduce(1.0) { fmax(fmax(fmax(fmax($0, abs($1.x0)), abs($1.y0)), abs($1.x1)), abs($1.y1)) }
    let by = fmax(fmin(large / width, 0.5 * outlineReach / far), 1.0)
    let up = Transform.scale(by, by)
    func all(_ from: [Outline]) -> [Outline] { from.filter { !$0.isEmpty }.map { $0.mapped(up) } }
    guard var line = union(all(c.line)) else { return nil }
    if let within = c.within {
        line = outlineRegion([[line], [within.mapped(up)]], { $0[0] && $0[1] }, .all).outline
    }
    let without = all(c.without), beside = all(c.beside)
    if !without.isEmpty {
        line = outlineRegion([[line], without], { $0[0] && !$0[1] }, .all).outline
    }
    if !beside.isEmpty {
        line = outlineRegion([[line] + beside], { $0[0] }, .all).outline
    }
    let rings = line.rings.map(withoutIdle)
    return rings.isEmpty ? nil : Outline.evenOdd(rings).mapped(.scale(1.0 / by, 1.0 / by))
}

private func boxOf(_ o: Outline) -> OutlineBox {
    o.sides.reduce(.empty) { b, s in
        let h = s.hull
        return b.with((h.x0, h.y0)).with((h.x1, h.y1))
    }
}

/// The union of shapes. What lies apart is joined apart, so that a thousand
/// dashes are a thousand small tasks. Nil when it is too crowded.
private func union(_ all: [Outline]) -> Outline? {
    var rings: [[OutlineSide]] = []
    for group in apart(all.map(boxOf), touching) {
        guard let one = joined(group.map { all[$0] }) else { return nil }
        rings += one.rings
    }
    return .evenOdd(rings)
}

/// The union of leaves that follow each other along a line: first of a few
/// neighbours, then of what came out, and so on. The work grows with the
/// square of how many are laid over each other at once. Nil when it is too
/// crowded.
private func joined(_ given: [Outline]) -> Outline? {
    let atOnce = 24
    var leaves = given
    while true {
        let last = leaves.count <= atOnce
        let heaps = stride(from: 0, to: leaves.count, by: atOnce).map { Array(leaves[$0..<min($0 + atOnce, leaves.count)]) }
        if heaps.contains(where: isCrowded) { return nil }
        leaves = heaps.map { outlineRegion([$0], { $0[0] }, .all).outline }
        if last { return leaves.last ?? Outline() }
    }
}

/// Whether so many sides of these outlines meet sides of others, by their boxes,
/// that to join them would take longer than some seconds: dashes much finer than
/// the line is wide, round many corners.
private func isCrowded(_ few: [Outline]) -> Bool {
    let most = 300_000
    let sides = few.enumerated().flatMap { k, o in o.rings.flatMap { $0.map { (k, $0.hull) } } }.sorted { $0.1.x0 < $1.1.x0 }
    var met = 0
    for (i, (k, b)) in sides.enumerated() {
        for (n, o) in sides[(i + 1)...] {
            if !(o.x0 <= b.x1) { break }
            if n != k && b.meets(o) { met += 1 }
        }
        if met > most { return true }
    }
    return false
}

/// The numbers of the boxes, in heaps that do not meet each other, each in its
/// order, by their first.
private func apart(_ boxes: [OutlineBox], _ near: Double) -> [[Int]] {
    var heap = Array(boxes.indices)
    func top(_ start: Int) -> Int {
        var i = start
        while heap[i] != i {
            heap[i] = heap[heap[i]]
            i = heap[i]
        }
        return i
    }
    let byLeft = boxes.indices.sorted {
        let order = boxes[$0].x0.totalOrder(boxes[$1].x0)
        return order < 0 || order == 0 && $0 < $1
    }
    for (k, i) in byLeft.enumerated() {
        let wide = boxes[i].grown(near)
        for j in byLeft[(k + 1)...] {
            if !(boxes[j].x0 <= wide.x1) { break }
            if wide.meets(boxes[j]) {
                let a = top(i), b = top(j)
                heap[max(a, b)] = min(a, b)
            }
        }
    }
    var heaps: [Int: [Int]] = [:]
    for i in boxes.indices {
        heaps[top(i), default: []].append(i)
    }
    return heaps.keys.sorted().map { heaps[$0]! }
}
