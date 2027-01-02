// The area that an oval tip covers on its way along a line, with an outline
// of curves (specification/TOOLS_DRAWING.md, *Blob brush*).
//
// 1. The plane is stretched until the tip is a circle. Cubic curves stay
//    cubic curves by that, there and back.
// 2. One closed ring goes along the line at the radius on its left side,
//    round the end, back on the other side and round the beginning. Where the
//    line has a corner, **both** sides turn round it by an arc; where it
//    bends more sharply than the circle, the inner side runs back a little.
//    So the ring goes round a point as often as the line comes near it anew:
//    at least once exactly where the tip has been.
// 3. The ring crosses itself. What it goes round at all is the area, and
//    `OutlineNet` finds the outline of that. Idle anchors go.
//
// Ported from jas_dioxus/src/algorithms/tip_sweep.rs, function by function and
// with the sums in the same order, so that both apps give the same numbers.

import Foundation

/// How far the outline may lie from the true one, for a tip that is not small.
private let sweepHair = 0.02

/// A tip less wide than twice this covers nothing that could be seen.
private let sweepThin = 0.005

/// A turn of the line smaller than this is none.
private let straightOn = 1e-4

/// How much a curve turns at most from one sample to the next, in radians.
private let sampleStep = 0.1

/// An oval: half its length, half its width, and how far it is turned,
/// clockwise on the screen, in radians.
struct BrushTip {
    var rx: Double
    var ry: Double
    var turned: Double
}

/// A stretch of the line that goes on smoothly, in the plane where the tip is
/// a circle.
private enum Leg {
    case straight(OutlineSide, way: Pt)
    /// The curve, and the samples of it: where, and which way it goes there.
    case curved(OutlineSide, steps: [(Double, Pt)])

    var ends: ((Pt, Pt), (Pt, Pt)) {
        switch self {
        case .straight(let side, let way): return ((side.a, way), (side.b, way))
        case .curved(let side, let steps):
            let p = steps[0], q = steps[steps.count - 1]
            return ((side.at(p.0), p.1), (side.at(q.0), q.1))
        }
    }
}

/// A place on one side of the line, and the way the outline goes there.
private typealias Mark = (Pt, Pt)

/// A stretch of one of the two sides.
private enum Part {
    case line(OutlineSide)
    /// Round `at`, from the direction `from` on by the angle `by`.
    case arc(at: Pt, from: Pt, by: Double)
    case curve([Mark])
}

private func scaled(_ p: Pt, _ by: Double) -> Pt {
    (p.0 * by, p.1 * by)
}

/// A quarter turn.
private func across(_ p: Pt) -> Pt {
    (-p.1, p.0)
}

private func unit(_ p: Pt) -> Pt? {
    let l = hypot(p.0, p.1)
    return l > 0.0 && l.isFinite ? (p.0 / l, p.1 / l) : nil
}

/// The angle from one direction to another, above −π and up to π.
private func turn(_ from: Pt, _ to: Pt) -> Double {
    let a = atan2(ptCross(from, to), ptDot(from, to))
    return a <= -Double.pi ? Double.pi : a
}

private func turnedBy(_ p: Pt, _ by: Double) -> Pt {
    let s = sin(by), c = cos(by)
    return (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
}

/// What the tip covers on its way along `line`, each side of which begins where
/// the one before it ends. A line of one side without length is a click.
func sweptArea(_ line: [OutlineSide], _ tip: BrushTip) -> Outline {
    // A place of the pointer in the middle of a straight stretch is no anchor.
    Outline.evenOdd(covered(line, tip).rings.map(withoutIdle))
}

private func covered(_ line: [OutlineSide], _ tip: BrushTip) -> Outline {
    guard let round = wayRound(line, tip) else { return Outline.evenOdd([]) }
    let ring = Outline.nonZero([round])
    if ring.isEmpty || !ring.isInReach { return Outline.evenOdd([]) }
    let pieces = piecesOf(ring.rings[0])
    return pieces > 1 && line.count > 1 ? inPieces(line, tip, pieces) : united([ring])
}

private func united(_ leaves: [Outline]) -> Outline {
    withNet([leaves], { $0.region({ $0[0] }, .all) })?.outline ?? Outline.evenOdd([])
}

private func inPieces(_ line: [OutlineSide], _ tip: BrushTip, _ pieces: Int) -> Outline {
    if pieces < 2 || line.count < 2 { return covered(line, tip) }
    let half = line.count / 2
    return united([inPieces(Array(line[..<half]), tip, pieces / 2), inPieces(Array(line[half...]), tip, pieces / 2)])
}

/// In how many pieces a stroke is done the quickest, by the ring round it. Who
/// fills a place by going back and forth over it crosses the stroke thousands
/// of times. What lies under paint in a piece is no longer there when the
/// pieces are joined.
private func piecesOf(_ ring: OutlineRing) -> Int {
    /// How many others a side meets, all in all, before it is worth it. Its
    /// neighbours and a stroke that crosses itself now and then are far below.
    let many = 4
    let most = 64
    let boxes = ring.map(\.hull).sorted { $0.x0 < $1.x0 }
    let enough = most * many * ring.count
    var met = 0
    for (i, b) in boxes.enumerated() {
        for o in boxes[(i + 1)...] {
            if o.x0 > b.x1 { break }
            if b.meets(o) { met += 1 }
        }
        if met > enough { return most }
    }
    var n = 1
    while n * many * ring.count < met { n *= 2 }
    return n
}

/// The ring round the line that `sweptArea` begins with.
func wayRound(_ line: [OutlineSide], _ tip: BrushTip) -> OutlineRing? {
    let rx = tip.rx, ry = tip.ry, angle = tip.turned
    // Farther out the samples of a curve would have no end.
    guard rx.isFinite, ry.isFinite, angle.isFinite, rx >= sweepThin, ry >= sweepThin,
          fmax(rx, ry) <= outlineReach,
          let first = line.first, line.allSatisfy(\.isInReach) else { return nil }
    let s = sin(angle), c = cos(angle)
    let flat = ry / rx
    // From the plane where the tip is a circle to the page, and back.
    let toPage = Transform(a: c, b: s, c: -s * flat, d: c * flat, e: first.a.0, f: first.a.1)
    func round(_ p: Pt) -> Pt {
        let (x, y) = ptSub(p, first.a)
        return (x * c + y * s, (y * c - x * s) / flat)
    }
    let sides = line.map(straightened).map { side -> OutlineSide in
        guard let (h, k) = side.h else { return .line(round(side.a), round(side.b)) }
        return .curve(round(side.a), round(h), round(k), round(side.b))
    }
    // A very flat tip stretches the plane.
    if sides.contains(where: { $0.hull.size > 100.0 * outlineReach }) { return nil }
    let pen = Pen(r: rx, flat: flat, near: fmin(sweepHair, ry / 50.0))
    return pen.ring(pen.legs(sides)).map { $0.mapped(toPage) }
}

/// A curve that goes straight from end to end as the straight side it is.
private func straightened(_ s: OutlineSide) -> OutlineSide {
    guard let (h, k) = s.h, let way = unit(ptSub(s.b, s.a)) else { return s }
    let p = ptSub(h, s.a), q = ptSub(k, s.a)
    let beside = fmax(abs(ptCross(way, p)), abs(ptCross(way, q)))
    let on = ptDot(way, p), then = ptDot(way, q)
    return beside < 1e-6 && 0.0 <= on && on <= then && then <= ptDist(s.a, s.b) ? .line(s.a, s.b) : s
}

/// The way a side goes at `t`. Where it stands still, the way it goes on, or
/// at its end the way it came.
private func way(_ s: OutlineSide, _ t: Double) -> Pt? {
    guard let (h, k) = s.h else { return unit(ptSub(s.b, s.a)) }
    let size = s.hull.size
    func long(_ d: Pt) -> Pt? { hypot(d.0, d.1) > 1e-9 * size ? unit(d) : nil }
    if t <= 0.0 {
        return long(ptSub(h, s.a)) ?? long(ptSub(k, s.a)) ?? long(ptSub(s.b, s.a))
    }
    if t >= 1.0 {
        return long(ptSub(s.b, k)) ?? long(ptSub(s.b, h)) ?? long(ptSub(s.b, s.a))
    }
    return long(s.speed(t)) ?? long(s.speed(fmin(t + 1e-6, 1.0)))
}

/// The second derivative of a side at `t`.
private func bend(_ s: OutlineSide, _ t: Double) -> Pt {
    guard let (h, k) = s.h else { return (0.0, 0.0) }
    func two(_ p: Pt, _ q: Pt, _ r: Pt) -> Pt { ptAdd(ptSub(p, scaled(q, 2.0)), r) }
    return scaled(ptLerp(two(s.a, h, k), two(h, k, s.b), t), 6.0)
}

/// The circle, in its plane.
private struct Pen {
    var r: Double
    /// How much shorter the second axis is on the page.
    var flat: Double
    /// How far the outline may lie from the true one on the page.
    var near: Double

    func legs(_ sides: [OutlineSide]) -> [Leg] {
        var out: [Leg] = []
        for side in sides {
            // What is shorter than any number that jas writes is no way.
            if side.hull.size < 1e-9 { continue }
            if side.isStraight {
                if let way = way(side, 0.0) { out.append(.straight(side, way: way)) }
                continue
            }
            guard let first = way(side, 0.0) else { continue }
            var steps = [(0.0, first)]
            let parts = 8
            for i in 0..<parts {
                let end = Double(i + 1) / Double(parts)
                guard let last = way(side, end) else { continue }
                sample(side, steps[steps.count - 1], (end, last), 34) { at, sharp in
                    if sharp {
                        // The curve turns on the spot.
                        out.append(.curved(side, steps: steps))
                        steps = []
                    }
                    steps.append(at)
                }
            }
            out.append(.curved(side, steps: steps))
        }
        // What is left on either side of a turn on the spot can be one place.
        return out.filter { leg in
            if case .curved(_, let steps) = leg { return steps.count >= 2 }
            return true
        }
    }

    /// Tell `put` the samples after `from` up to `to`, so close that nothing
    /// hides between them, and before which of them the curve turns on the spot.
    func sample(_ s: OutlineSide, _ from: (Double, Pt), _ to: (Double, Pt), _ depth: Int,
                _ put: ((Double, Pt), Bool) -> Void) {
        let t = 0.5 * (from.0 + to.0)
        guard let mid = way(s, t) else { return put(to, false) }
        let by = abs(turn(from.1, mid)) + abs(turn(mid, to.1))
        // The outline between two samples bows out by an eighth of this.
        let bow = by * (ptDist(s.at(from.0), s.at(to.0)) + by * r)
        if by <= sampleStep && bow <= 4.0 * near { return put(to, false) }
        if depth == 0 { return put(to, true) }
        sample(s, from, (t, mid), depth - 1, put)
        sample(s, (t, mid), to, depth - 1, put)
    }

    func ring(_ legs: [Leg]) -> OutlineRing {
        let half = -Double.pi
        guard let first = legs.first, let last = legs.last else {
            // A click: the tip itself.
            return arc((0.0, 0.0), (1.0, 0.0), -2.0 * half)
        }
        let (from, out) = first.ends.0, (to, on) = last.ends.1
        var ring = beside(legs, 1.0)
        ring += arc(to, across(on), half)
        ring += beside(legs, -1.0).reversed().map { $0.reversed() }
        ring += arc(from, scaled(across(out), -1.0), half)
        // Every side begins exactly where the one before it ends.
        for i in ring.indices {
            let a = ring[(i + ring.count - 1) % ring.count].b
            ring[i] = ring[i].joined(to: a, ring[i].b)
        }
        ring.removeAll { $0.isNothing }
        return ring
    }

    /// An arc of curves, none longer than a quarter.
    func arc(_ at: Pt, _ from: Pt, _ by: Double) -> [OutlineSide] {
        let quarter = Double.pi / 2
        let n = Int(fmax((abs(by) / quarter - 1e-9).rounded(.up), 1.0))
        let each = by / Double(n)
        let k = 4.0 / 3.0 * tan(each / 4.0)
        func dir(_ i: Int) -> Pt {
            if abs(abs(each) - quarter) < 1e-12 {
                let q = each > 0.0 ? across(from) : scaled(across(from), -1.0)
                return [from, q, scaled(from, -1.0), scaled(q, -1.0)][i % 4]
            }
            return turnedBy(from, each * Double(i))
        }
        return (0..<n).map { i in
            let u = dir(i), v = dir(i + 1)
            func on(_ d: Pt) -> Pt { ptAdd(at, scaled(d, r)) }
            func handle(_ d: Pt, _ by: Double) -> Pt { ptAdd(on(d), scaled(across(d), by * r)) }
            return .curve(on(u), handle(u, k), handle(v, -k), on(v))
        }
    }

    /// The outline beside the line, on its left for 1, on its right for −1.
    func beside(_ legs: [Leg], _ hand: Double) -> [OutlineSide] {
        let off = r * hand
        var parts: [Part] = []
        var before: Pt?
        // How much of the next straight leg the corner before it takes.
        var cut = 0.0
        for (i, leg) in legs.enumerated() {
            let (at, out) = leg.ends.0, on = leg.ends.1.1
            if let came = before {
                let by = turn(came, out)
                if abs(by) > straightOn && cut == 0.0 {
                    parts.append(.arc(at: at, from: scaled(across(came), hand), by: by))
                }
            }
            before = on
            switch leg {
            case .straight(let side, let way):
                let aside = scaled(across(way), off)
                let a = ptAdd(ptAdd(side.a, aside), scaled(way, cut))
                cut = i + 1 < legs.count ? corner(leg, legs[i + 1], hand) : 0.0
                let b = ptAdd(ptAdd(side.b, aside), scaled(way, -cut))
                parts.append(.line(.line(a, b)))
            case .curved(let side, let steps):
                for marks in marks(side, steps, off) {
                    // On a smooth joint the outline goes on, unless it runs back.
                    if case .curve(let last)? = parts.last, let m = last.last, ptDot(m.1, marks[0].1) > 0.0 {
                        parts[parts.count - 1] = .curve(last + marks[1...])
                    } else {
                        parts.append(.curve(marks))
                    }
                }
            }
        }
        var out: [OutlineSide] = []
        for part in parts {
            switch part {
            case .line(let s): out.append(s)
            case .arc(let at, let from, let by): out += arc(at, from, by)
            case .curve(let marks): out += fitted(marks)
            }
        }
        return out
    }

    /// How much shorter two straight legs become on this side when they are
    /// led to where they cross, in place of an arc: where that is the same
    /// outline, or as good as the same. Less than 0: longer. 0: an arc.
    func corner(_ one: Leg, _ next: Leg, _ hand: Double) -> Double {
        guard case .straight(let s, let w) = one, case .straight(let u, let v) = next else { return 0.0 }
        let by = turn(w, v)
        if abs(by) <= straightOn || abs(by) > 3.0 { return 0.0 }
        let take = r * tan(abs(by) / 2.0)
        if by * hand > 0.0 {
            // The inner side. Each leg gives at most its half.
            return 2.0 * take <= fmin(ptDist(s.a, s.b), ptDist(u.a, u.b)) ? take : 0.0
        }
        return r * (1.0 / cos(by / 2.0) - 1.0) <= near / 4.0 ? -take : 0.0
    }

    /// The places beside a curve, cut where the outline begins to run back or
    /// forth again. Each stretch begins where the one before it ends.
    func marks(_ side: OutlineSide, _ steps: [(Double, Pt)], _ off: Double) -> [[Mark]] {
        // Whether the outline goes the way of the curve at `t`.
        func forth(_ t: Double) -> Bool {
            let v = side.speed(t), a = bend(side, t)
            let l = hypot(v.0, v.1)
            return l * l * l - off * ptCross(v, a) >= 0.0
        }
        func mark(_ t: Double, _ way: Pt, _ forth: Bool) -> Mark {
            (ptAdd(side.at(t), scaled(across(way), off)), forth ? way : scaled(way, -1.0))
        }
        func middle(_ i: Int) -> Double { 0.5 * (steps[i].0 + steps[i + 1].0) }
        var out: [[Mark]] = []
        var on = forth(middle(0))
        var run = [mark(steps[0].0, steps[0].1, on)]
        for i in 1..<(steps.count - 1) {
            let (t, here) = steps[i]
            var lo = middle(i - 1), hi = middle(i)
            if forth(hi) == on {
                run.append(mark(t, here, on))
                continue
            }
            for _ in 0..<50 {
                let m = 0.5 * (lo + hi)
                if forth(m) == on { lo = m } else { hi = m }
            }
            let turning = way(side, lo) ?? here
            if lo > t { run.append(mark(t, here, on)) }
            run.append(mark(lo, turning, on))
            out.append(run)
            on.toggle()
            run = [mark(lo, turning, on)]
            if lo < t { run.append(mark(t, here, on)) }
        }
        let last = steps[steps.count - 1]
        run.append(mark(last.0, last.1, on))
        out.append(run)
        return out
    }

    /// As few curves as go through a stretch of marks within `near`.
    func fitted(_ marks: [Mark]) -> [OutlineSide] {
        var best = greedy(marks, near)
        // The same number of curves, as near as can be: so the last one is not
        // a small rest.
        var lo = 0.0, hi = near
        for _ in 0..<5 {
            let m = 0.5 * (lo + hi)
            let other = greedy(marks, m)
            if other.count <= best.count {
                best = other
                hi = m
            } else {
                lo = m
            }
        }
        return best
    }

    /// Curves each of which goes as far as it can.
    func greedy(_ marks: [Mark], _ near: Double) -> [OutlineSide] {
        let last = marks.count - 1
        var out: [OutlineSide] = []
        var i = 0
        while i < last {
            // `good` can be reached with one curve, `bad` cannot.
            var good = (i + 1, oneCurve(marks[i...(i + 1)], .infinity))
            var bad = last + 1
            var stride = 2
            while good.0 + 1 < bad {
                let j = bad > last ? min(i + stride, last) : (good.0 + bad) / 2
                stride *= 2
                if let s = oneCurve(marks[i...j], near) { good = (j, s) } else { bad = j }
            }
            out.append(good.1 ?? .line(marks[i].0, marks[good.0].0))
            i = good.0
        }
        return out
    }

    /// The curve from the first mark to the last that leaves and comes the way
    /// they say, by least squares; nil if a mark lies further from it.
    func oneCurve(_ marks: ArraySlice<Mark>, _ near: Double) -> OutlineSide? {
        let marks = Array(marks)
        let first = marks[0], last = marks[marks.count - 1]
        let a = first.0, b = last.0, t0 = first.1, t1 = scaled(last.1, -1.0)
        var at = [0.0]
        for i in 1..<marks.count { at.append(at[i - 1] + ptDist(marks[i - 1].0, marks[i].0)) }
        let long = at[at.count - 1]
        if !(long > 0.0) { return nil }
        if marks.count == 2 {
            return .curve(a, ptAdd(a, scaled(t0, long / 3.0)), ptAdd(b, scaled(t1, long / 3.0)), b)
        }
        var around = 0.0
        for i in 1..<marks.count { around += abs(turn(marks[i - 1].1, marks[i].1)) }
        if around > 1.7 { return nil }
        for i in at.indices { at[i] /= long }
        // On the page the second axis is shorter.
        func page(_ p: Pt) -> Pt { (p.0, p.1 * flat) }
        let e0 = page(t0), e1 = page(t1)
        for round in 0..<12 {
            var c00 = 0.0, c01 = 0.0, c11 = 0.0, x0 = 0.0, x1 = 0.0
            for (m, u) in zip(marks, at) {
                let v = 1.0 - u
                let b0 = v * v * v, b1 = 3.0 * u * v * v, b2 = 3.0 * u * u * v, b3 = u * u * u
                let rest = page(ptSub(m.0, ptAdd(scaled(a, b0 + b1), scaled(b, b2 + b3))))
                c00 += b1 * b1 * ptDot(e0, e0)
                c01 += b1 * b2 * ptDot(e0, e1)
                c11 += b2 * b2 * ptDot(e1, e1)
                x0 += b1 * ptDot(e0, rest)
                x1 += b2 * ptDot(e1, rest)
            }
            let d = c00 * c11 - c01 * c01
            var l0 = long / 3.0, l1 = long / 3.0
            if d > 1e-12 * c00 * c11 {
                l0 = (x0 * c11 - x1 * c01) / d
                l1 = (c00 * x1 - c01 * x0) / d
            }
            if !(l0 > 0.0 && l1 > 0.0 && l0 < long && l1 < long) {
                l0 = long / 3.0
                l1 = long / 3.0
            }
            let s = OutlineSide.curve(a, ptAdd(a, scaled(t0, l0)), ptAdd(b, scaled(t1, l1)), b)
            var off = 0.0
            for (i, m) in marks.enumerated() {
                let d = page(ptSub(s.at(at[i]), m.0)), v = page(s.speed(at[i])), w = page(bend(s, at[i]))
                off = fmax(off, hypot(d.0, d.1))
                let by = ptDot(v, v) + ptDot(d, w)
                if by > 0.0 { at[i] = (at[i] - ptDot(d, v) / by).held(0.0, 1.0) }
            }
            if off <= near {
                // Between two marks the curve keeps to the line from one to the other.
                let keeps = (1..<marks.count).allSatisfy { i in
                    let p = page(marks[i - 1].0), q = page(marks[i].0)
                    let d = ptSub(page(s.at(0.5 * (at[i - 1] + at[i]))), p)
                    return (unit(ptSub(q, p)).map { abs(ptCross($0, d)) } ?? hypot(d.0, d.1)) <= self.near
                }
                return keeps ? s : nil
            }
            // Too far to come near by moving along the curve.
            if round == 3 && off > 20.0 * near { return nil }
        }
        return nil
    }
}
