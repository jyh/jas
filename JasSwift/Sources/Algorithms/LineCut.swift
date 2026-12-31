import Foundation

// Cutting a line where it crosses the outlines of shapes
// (specification/BOOLEAN.md, *What each operation makes of a line*). The line
// itself never moves: what is left are parts of its own sides.
//
// A place on a piece of a line is a number: 2.25 is a quarter of the way along
// the side with the index 2. On a closed piece a stretch may go on over the
// beginning; then its end is greater than the number of the sides.
//
// The twin of jas_dioxus/src/algorithms/line_cut.rs, function by function.

/// One piece of a line. A closed one has its closing side among its sides.
struct LinePiece: Equatable {
    var sides: [OutlineSide]
    var closed: Bool
}

/// How a stretch of the line lies to one shape.
enum LineCover: Equatable {
    case inside
    case outside
    /// It runs along the outline.
    case on
}

/// A stretch that lies in one way to every shape.
struct LineStretch: Equatable {
    var piece: Int
    var from: Double
    var to: Double
    var covers: [LineCover]
}

/// What is left of a line, or one entry of Divide.
struct LineLeft {
    /// (piece, from, to), in the order along the line.
    var stretches: [(Int, Double, Double)] = []

    /// Whether this is the whole line.
    func isWhole(_ line: [LinePiece]) -> Bool {
        let pieces = line.indices.filter { !line[$0].sides.isEmpty }
        return stretches.count == pieces.count
            && zip(stretches, pieces).allSatisfy { s, i in s.0 == i && isWholePiece(line[i], s) }
    }
}

/// Whether a stretch is all of its piece.
func isWholePiece(_ piece: LinePiece, _ s: (Int, Double, Double)) -> Bool {
    s.1 == 0.0 && s.2 == Double(piece.sides.count)
}

/// The parts of sides between two places of a piece.
func sidesBetween(_ piece: LinePiece, _ from: Double, _ to: Double) -> [OutlineSide] {
    let n = piece.sides.count
    var out: [OutlineSide] = []
    var at = from
    while at < to {
        let i = at.rounded(.down)
        let end = fmin(to, i + 1.0)
        out.append(piece.sides[saturatingInt(i) % n].part(at - i, end - i))
        at = end
    }
    return out
}

/// The length of a side between two places on it.
func sideLength(_ s: OutlineSide, _ t0: Double, _ t1: Double) -> Double {
    if s.isStraight {
        return ptDist(s.a, s.b) * abs(t1 - t0)
    }
    // Five places of Gauss in each of sixteen parts.
    let gauss: [(Double, Double)] = [
        (0.0, 0.568_888_888_888_888_9),
        (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
        (0.906_179_845_938_664, 0.236_926_885_056_189_1),
        (-0.906_179_845_938_664, 0.236_926_885_056_189_1),
    ]
    let n = 16
    let h = (t1 - t0) / Double(n)
    let parts = (0..<n).map { k -> Double in
        let mid = t0 + (Double(k) + 0.5) * h
        return sumOf(gauss.map { x, w in
            let v = s.speed(mid + 0.5 * h * x)
            return w * ptDot(v, v).squareRoot()
        })
    }
    return abs(sumOf(parts) * 0.5 * h)
}

private func placeOn(_ piece: LinePiece, _ u: Double) -> Pt {
    let n = piece.sides.count
    let i = min(max(saturatingInt(u.rounded(.down)), 0), piece.closed ? Int.max : n - 1)
    return piece.sides[i % n].at(u - Double(i))
}

private func stretchLength(_ piece: LinePiece, _ from: Double, _ to: Double) -> Double {
    sumOf(sidesBetween(piece, from, to).map { sideLength($0, 0.0, 1.0) })
}

/// The outline of one shape, of one or more leaves: only what lies between its
/// area and the rest.
private func plainOutline(_ leaves: [Outline]) -> Outline {
    outlineRegion([leaves], { $0[0] }, .all).outline
}

/// The line cut into stretches that lie in one way to each of the shapes.
func lineStretches(_ line: [LinePiece], _ shapes: [[Outline]]) -> [LineStretch] {
    let outlines = shapes.map(plainOutline)
    var out: [LineStretch] = []
    for (i, piece) in line.enumerated() where !piece.sides.isEmpty {
        let n = Double(piece.sides.count)
        let each = outlines.map { coversAlong(piece, $0) }
        var cuts: [Double] = []
        for c in (each.joined().map(\.0) + [0.0]).sorted(by: { $0.totalOrder($1) < 0 }) where cuts.last != c {
            cuts.append(c)
        }
        for (k, from) in cuts.enumerated() {
            let to = k + 1 < cuts.count ? cuts[k + 1] : n
            let covers = each.map { e in e.last { $0.0 <= from }?.1 ?? .outside }
            out.append(LineStretch(piece: i, from: from, to: to, covers: covers))
        }
    }
    return out
}

/// How a piece lies to one outline: from each of these places on, in this way.
/// The first place is 0.
private func coversAlong(_ piece: LinePiece, _ outline: Outline) -> [(Double, LineCover)] {
    let n = piece.sides.count
    let end = Double(n)
    func raw(_ p: Pt) -> Bool { ruleSaysInside(.evenodd, ringWinding(outline.rings, p, down: false)) }
    if outline.isEmpty {
        return [(0.0, .outside)]
    }
    func near(_ p: Pt) -> Bool { outline.sides.contains { $0.isNear(p, touching) } }
    // The places where something can happen, and whether it is an anchor that
    // touches there or a crossing.
    var marks: [(Double, Bool)] = []
    for k in 0..<(piece.closed ? n : n + 1) where near(placeOn(piece, Double(k))) {
        marks.append((Double(k), true))
    }
    for (index, s) in piece.sides.enumerated() {
        let i = Double(index)
        let hull = s.hull.grown(touching)
        for o in outline.sides where o.hull.meets(hull) {
            marks.append(contentsOf: sideCrossings(s, o, 0.4871).map { (i + $0.0, false) })
            marks.append(contentsOf: s.nearest(o.a, touching).map { (i + $0.0, true) })
        }
    }
    // A crossing or a place beside an anchor of the line is at that anchor.
    for m in marks.indices {
        let u = marks[m].0
        let k = u.rounded()
        if u != k && ptDist(placeOn(piece, u), placeOn(piece, k)) < touching
            && stretchLength(piece, fmin(u, k), fmax(u, k)) < 2.0 * touching {
            marks[m].0 = k
        }
        if piece.closed && marks[m].0 == end {
            marks[m].0 = 0.0
        }
    }
    marks.sort { a, b in
        let o = a.0.totalOrder(b.0)
        return o < 0 || (o == 0 && a.1 && !b.1)
    }

    // The intervals between them. On a closed piece the last one goes on to
    // the first place.
    var cuts: [(Double, Bool)] = []
    for m in marks where cuts.last?.0 != m.0 {
        cuts.append(m)
    }
    if !piece.closed {
        if cuts.first.map({ $0.0 > 0.0 }) ?? true {
            cuts.insert((0.0, false), at: 0)
        }
        if cuts.last.map({ $0.0 < end }) ?? true {
            cuts.append((end, false))
        }
    } else if cuts.isEmpty {
        cuts.append((0.0, false))
    }
    let count = piece.closed ? cuts.count : cuts.count - 1
    func interval(_ i: Int) -> (Double, Double) {
        (cuts[i].0, i + 1 < cuts.count ? cuts[i + 1].0 : cuts[0].0 + end)
    }
    // The way each lies, and nil where it is nowhere further off than touching.
    let looks = 32
    let ways: [LineCover?] = (0..<count).map { i in
        let (from, to) = interval(i)
        for k in 0..<looks {
            let p = placeOn(piece, from + (to - from) * ((Double(k) + 0.5) / Double(looks)))
            if !near(p) {
                return raw(p) ? .inside : .outside
            }
        }
        return nil
    }
    func middle(_ i: Int) -> LineCover {
        let (from, to) = interval(i)
        return raw(placeOn(piece, from + (to - from) * 0.493)) ? .inside : .outside
    }
    var said = ways
    // Rows of such near ones.
    let begin = piece.closed ? ways.firstIndex { $0 != nil } ?? 0 : 0
    var k = 0
    while k < count {
        if ways[(begin + k) % count] != nil {
            k += 1
            continue
        }
        var m = 1
        while k + m < count && ways[(begin + k + m) % count] == nil {
            m += 1
        }
        let row = (k..<(k + m)).map { (begin + $0) % count }
        let around = m == count
        // Between the first and the last anchor in it the line runs along.
        func place(_ j: Int) -> Bool { j < m ? cuts[row[j]].1 : cuts[(row[m - 1] + 1) % cuts.count].1 }
        var on = 0..<0
        if let f = (0...m).first(where: place), let l = (0...m).last(where: place) {
            if around && piece.closed {
                on = 0..<(f < l ? m : 0)
            } else {
                let long = sumOf((f..<l).map { j in
                    let (a, b) = interval(row[j])
                    return stretchLength(piece, a, b)
                })
                on = long < touching ? 0..<0 : f..<l
            }
        }
        let before = piece.closed && !around || k > 0 ? ways[(row[0] + count - 1) % count] : nil
        let after = piece.closed && !around || k + m < count ? ways[(row[m - 1] + 1) % count] : nil
        for (j, i) in row.enumerated() {
            if on.contains(j) {
                said[i] = .on
                continue
            }
            // It only touches: it goes with what is beside it.
            let touches = on.isEmpty
            if touches, let b = before, let a = after, a == b {
                said[i] = a
            } else if touches, let w = before ?? after, before == nil || after == nil {
                said[i] = w
            } else if !touches, let w = before, j < on.lowerBound {
                said[i] = w
            } else if !touches, let w = after, j >= on.upperBound {
                said[i] = w
            } else {
                // The two sides differ: the crossing is where it is.
                said[i] = middle(i)
            }
        }
        k += m
    }
    var all = (0..<count).map { (cuts[$0].0, said[$0] ?? .outside) }
    if all[0].0 > 0.0 {
        all.insert((0.0, all[all.count - 1].1), at: 0)
    }
    var out: [(Double, LineCover)] = []
    for c in all where out.last?.1 != c.1 {
        out.append(c)
    }
    return out
}

/// Stretches of one label put together. `label` tells to which entry a stretch
/// belongs, nil for what goes. The entries stand in the order in which the
/// line first meets them.
func joinedStretches(_ line: [LinePiece], _ stretches: [LineStretch], _ label: (LineStretch) -> Int?) -> [(Int, LineLeft)] {
    typealias Run = (label: Int?, from: Double, to: Double)
    var out: [(Int, LineLeft)] = []
    for (i, piece) in line.enumerated() {
        // The runs of the piece.
        let all: [Run] = stretches.filter { $0.piece == i }.map { (label($0), $0.from, $0.to) }
        if all.isEmpty {
            continue
        }
        let n = Double(piece.sides.count)
        func join(_ each: [Run]) -> [Run] {
            var runs: [Run] = []
            for r in each {
                if let l = runs.last, l.label == r.label {
                    runs[runs.count - 1].to = r.to
                } else {
                    runs.append(r)
                }
            }
            // Over the beginning of a closed piece.
            if piece.closed && runs.count > 1 && runs[0].label == runs[runs.count - 1].label {
                let first = runs.removeFirst()
                runs[runs.count - 1].to = first.to + n
            }
            return runs
        }
        var runs = join(all)
        // A gap that is no gap, then what is too short.
        let count = runs.count
        func short(_ r: Run) -> Bool { stretchLength(piece, r.from, r.to) < touching }
        if count > 1 {
            let was = runs
            var k = 0
            while k < count {
                var m = 0
                while k + m < count && short(was[k + m]) {
                    m += 1
                }
                if m == 0 {
                    k += 1
                    continue
                }
                // Nil where nothing is beside it; else the label there, or none.
                func beside(_ j: Int) -> Int?? {
                    piece.closed || j < count ? .some(was[j % count].label) : nil
                }
                let before: Int?? = k > 0 ? beside(k - 1) : (piece.closed ? beside(count - 1) : nil)
                let after: Int?? = beside(k + m)
                let total = sumOf(was[k..<(k + m)].map { stretchLength(piece, $0.from, $0.to) })
                if total < touching, case .some(let there) = before, case .some(let then) = after, there == then {
                    for j in k..<(k + m) { runs[j].label = there }
                }
                k += m
            }
            runs = join(runs)
            if runs.count > 1 {
                for j in runs.indices where short(runs[j]) { runs[j].label = nil }
            }
        }
        let isAll = runs.count == 1
        for r in runs {
            guard let l = r.label else { continue }
            let one = isAll ? (i, 0.0, n) : (i, r.from, r.to)
            if let e = out.firstIndex(where: { $0.0 == l }) {
                out[e].1.stretches.append(one)
            } else {
                out.append((l, LineLeft(stretches: [one])))
            }
        }
    }
    return out
}

/// What is left of a line when only the stretches stay of which `keep` says so.
func keptOfLine(_ line: [LinePiece], _ stretches: [LineStretch], _ keep: ([LineCover]) -> Bool) -> LineLeft {
    joinedStretches(line, stretches) { keep($0.covers) ? 0 : nil }.last?.1 ?? LineLeft()
}
