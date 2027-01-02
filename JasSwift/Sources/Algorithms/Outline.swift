import Foundation

// Outlines: closed rings of sides, each side straight or one cubic curve
// (specification/LIVE.md, *From an element to its outline*), and the
// arithmetic of one side or a pair of them that the boolean operations need:
// cutting, crossing, the nearest place, how a side leaves a point.
//
// Which pieces of two outlines a result keeps is in OutlineBoolean.swift; how
// an open line is cut is in LineCut.swift.
//
// The twin of jas_dioxus/src/algorithms/outline.rs, function by function, and
// its numbers are the same to the last digit. Three things of Swift behave
// otherwise and are avoided here:
//
// - `max` and `min` of the standard library answer by the order of their
//   arguments when one is not a number. Rust's answer the other one, and so do
//   `fmax` and `fmin`.
// - `max(by:)` gives the first of equal ones, Rust's `max_by` the last.
// - `<` does not tell -0 from 0 and has no place for what is not a number;
//   Rust sorts these numbers by `total_cmp`, here `totalOrder`.

extension Double {
    /// Below 0, 0 or above 0: this one before, beside or after `o` in the
    /// order of all numbers, -0 before 0 and what is not a number at the ends.
    /// Rust's `f64::total_cmp`.
    func totalOrder(_ o: Double) -> Int {
        func key(_ x: Double) -> Int64 {
            let b = Int64(bitPattern: x.bitPattern)
            return b ^ Int64(bitPattern: UInt64(bitPattern: b >> 63) >> 1)
        }
        let (k, l) = (key(self), key(o))
        return k < l ? -1 : (k == l ? 0 : 1)
    }

    /// Rust's `f64::clamp`: what is not a number stays so.
    func held(_ lo: Double, _ hi: Double) -> Double {
        self < lo ? lo : (self > hi ? hi : self)
    }
}

/// The sum as Rust adds numbers up: it begins with -0, so that the sum of
/// nothing but -0 is -0.
func sumOf(_ xs: [Double]) -> Double {
    xs.reduce(-0.0, +)
}

func ptSub(_ p: Pt, _ q: Pt) -> Pt {
    (p.0 - q.0, p.1 - q.1)
}
func ptAdd(_ p: Pt, _ q: Pt) -> Pt {
    (p.0 + q.0, p.1 + q.1)
}
func ptCross(_ p: Pt, _ q: Pt) -> Double {
    p.0 * q.1 - p.1 * q.0
}
func ptDot(_ p: Pt, _ q: Pt) -> Double {
    p.0 * q.0 + p.1 * q.1
}
func ptDist(_ p: Pt, _ q: Pt) -> Double {
    hypot(p.0 - q.0, p.1 - q.1)
}
func ptLerp(_ p: Pt, _ q: Pt, _ t: Double) -> Pt {
    (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
}

/// A box: left, top, right, bottom.
struct OutlineBox: Equatable {
    var x0: Double, y0: Double, x1: Double, y1: Double

    static let empty = OutlineBox(x0: .infinity, y0: .infinity, x1: -.infinity, y1: -.infinity)

    func with(_ p: Pt) -> OutlineBox {
        OutlineBox(x0: fmin(x0, p.0), y0: fmin(y0, p.1), x1: fmax(x1, p.0), y1: fmax(y1, p.1))
    }
    func grown(_ by: Double) -> OutlineBox {
        OutlineBox(x0: x0 - by, y0: y0 - by, x1: x1 + by, y1: y1 + by)
    }
    func meets(_ o: OutlineBox) -> Bool {
        x0 <= o.x1 && o.x0 <= x1 && y0 <= o.y1 && o.y0 <= y1
    }
    /// The distance from a point to the box, 0 inside.
    func from(_ p: Pt) -> Double {
        let dx = fmax(fmax(x0 - p.0, p.0 - x1), 0.0)
        let dy = fmax(fmax(y0 - p.1, p.1 - y1), 0.0)
        return hypot(dx, dy)
    }
    var size: Double {
        hypot(x1 - x0, y1 - y0)
    }
}

/// Nearer than this two points are one in every number that jas writes.
private let hair = 1e-7

/// What reaches farther than this from the origin takes no part in a boolean
/// operation. It is 350 metres. The operations tell places apart by hundredths
/// and ten thousandths of a point, whatever the size; for two curves many
/// millions of points long that is less than their numbers can hold together.
let outlineReach = 1e6

/// One side of a ring: from `a` to `b`, straight, or by the cubic curve with
/// the two handles `h`.
struct OutlineSide {
    var a: Pt
    var h: (Pt, Pt)?
    var b: Pt

    static func line(_ a: Pt, _ b: Pt) -> OutlineSide {
        OutlineSide(a: a, h: nil, b: b)
    }
    static func curve(_ a: Pt, _ h1: Pt, _ h2: Pt, _ b: Pt) -> OutlineSide {
        OutlineSide(a: a, h: (h1, h2), b: b)
    }
    var isStraight: Bool {
        h == nil
    }

    func at(_ t: Double) -> Pt {
        guard let (h, k) = h else { return ptLerp(a, b, t) }
        let m = 1.0 - t
        let c0 = m * m * m, c1 = 3.0 * m * m * t, c2 = 3.0 * m * t * t, c3 = t * t * t
        return (
            c0 * a.0 + c1 * h.0 + c2 * k.0 + c3 * b.0,
            c0 * a.1 + c1 * h.1 + c2 * k.1 + c3 * b.1
        )
    }

    /// The derivative at `t`.
    func speed(_ t: Double) -> Pt {
        guard let (h, k) = h else { return ptSub(b, a) }
        let m = 1.0 - t
        let u = ptSub(h, a), v = ptSub(k, h), w = ptSub(b, k)
        let c0 = 3.0 * m * m, c1 = 6.0 * m * t, c2 = 3.0 * t * t
        return (c0 * u.0 + c1 * v.0 + c2 * w.0, c0 * u.1 + c1 * v.1 + c2 * w.1)
    }

    /// De Casteljau's cut at `t`.
    func split(_ t: Double) -> (OutlineSide, OutlineSide) {
        guard let (h, k) = h else {
            let m = ptLerp(a, b, t)
            return (.line(a, m), .line(m, b))
        }
        let p = ptLerp(a, h, t), q = ptLerp(h, k, t), r = ptLerp(k, b, t)
        let u = ptLerp(p, q, t), v = ptLerp(q, r, t)
        let m = ptLerp(u, v, t)
        return (.curve(a, p, u, m), .curve(m, v, r, b))
    }

    /// The part from `t0` to `t1`; against the side's own way when `t0 > t1`.
    /// A whole side keeps its numbers.
    func part(_ t0: Double, _ t1: Double) -> OutlineSide {
        if t0 > t1 {
            return part(t1, t0).reversed()
        }
        var s = self
        if t1 < 1.0 {
            s = s.split(t1).0
        }
        if t0 > 0.0 {
            s = s.split(t1 > 0.0 ? t0 / t1 : 0.0).1
        }
        return s
    }

    func reversed() -> OutlineSide {
        OutlineSide(a: b, h: h.map { ($0.1, $0.0) }, b: a)
    }

    /// The same side between two other ends near its own: a handle goes along
    /// with its end.
    func joined(to a: Pt, _ b: Pt) -> OutlineSide {
        let da = ptSub(a, self.a), db = ptSub(b, self.b)
        return OutlineSide(a: a, h: h.map { (ptAdd($0.0, da), ptAdd($0.1, db)) }, b: b)
    }

    func mapped(_ t: Transform) -> OutlineSide {
        func m(_ p: Pt) -> Pt { t.applyPoint(p.0, p.1) }
        return OutlineSide(a: m(a), h: h.map { (m($0.0), m($0.1)) }, b: m(b))
    }

    /// The box of the ends and the handles. The side lies inside it.
    var hull: OutlineBox {
        let box = OutlineBox.empty.with(a).with(b)
        guard let (h, k) = h else { return box }
        return box.with(h).with(k)
    }

    var isFinite: Bool {
        func f(_ p: Pt) -> Bool { p.0.isFinite && p.1.isFinite }
        guard f(a) && f(b) else { return false }
        return h.map { f($0.0) && f($0.1) } ?? true
    }

    /// Whether the side lies where the arithmetic holds (`outlineReach`). What is
    /// no number does not.
    var isInReach: Bool {
        func f(_ p: Pt) -> Bool { abs(p.0) <= outlineReach && abs(p.1) <= outlineReach }
        guard f(a) && f(b) else { return false }
        return h.map { f($0.0) && f($0.1) } ?? true
    }

    /// So short that its two ends are one place in every number that jas
    /// writes. A round rect whose radius is half a side has such sides, by the
    /// rounding of its numbers.
    var isHair: Bool {
        hull.size < hair
    }

    /// A side without length: all its points are one.
    var isNothing: Bool {
        a == b && (h.map { $0.0 == a && $0.1 == a } ?? true)
    }

    /// Where the x (`0`) or the y (`1`) of the side turns round, between its ends.
    func turns(_ axis: Int) -> [Double] {
        guard let (h, k) = h else { return [] }
        func c(_ p: Pt) -> Double { axis == 0 ? p.0 : p.1 }
        let p0 = c(self.a), p1 = c(h), p2 = c(k), p3 = c(self.b)
        let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3
        let b = 2.0 * p0 - 4.0 * p1 + 2.0 * p2
        let e = p1 - p0
        var ts = quadraticRoots(a, b, e).filter { $0 > 0.0 && $0 < 1.0 }
        ts.sort { $0.totalOrder($1) < 0 }
        return ts
    }

    /// Where a curve whose handles lie in line with its ends turns back along
    /// that line.
    func folds() -> [Double] {
        guard let (h, k) = h else { return [] }
        let three = [h, k, b]
        // The last of the furthest, as Rust's `max_by` has it.
        var far = three[0]
        for p in three.dropFirst() where ptDist(a, p).totalOrder(ptDist(a, far)) >= 0 {
            far = p
        }
        let d = ptSub(far, a)
        let l = hypot(d.0, d.1)
        if l == 0.0 || three.contains(where: { abs(ptCross(d, ptSub($0, a))) > 1e-6 * l }) {
            return []
        }
        func on(_ p: Pt) -> Pt { (ptDot(d, ptSub(p, a)) / l, 0.0) }
        let line = OutlineSide.curve(on(a), on(h), on(k), on(b))
        let turns = line.turns(0)
        // One that only stands still for a moment goes on the same way, and one
        // that stands still at an end, as at a corner of the Pen, turns there
        // only by the rounding of its numbers: all of it up to the end is a hair.
        if turns.count == 2, abs(line.at(turns[0]).0 - line.at(turns[1]).0) < 1e-6 {
            return []
        }
        return turns.filter { !line.part(0.0, $0).isHair && !line.part($0, 1.0).isHair }
    }

    /// The box of the side itself.
    var bounds: OutlineBox {
        var box = OutlineBox.empty.with(a).with(b)
        for axis in 0..<2 {
            for t in turns(axis) {
                box = box.with(at(t))
            }
        }
        return box
    }

    /// Twice the area between the side and the origin, exactly.
    var sweep: Double {
        guard let (h, k) = h else { return ptCross(a, b) }
        // In steps, for the sake of the compiler; the order is Rust's.
        let first: Double = 6.0 * ptCross(a, h) + 3.0 * ptCross(a, k) + ptCross(a, b)
        let all: Double = first + 3.0 * ptCross(h, k) + 3.0 * ptCross(h, b) + 6.0 * ptCross(k, b)
        return 0.1 * all
    }

    /// Whether the side goes nearly evenly along its chord, within `eps`.
    fileprivate func isFlat(_ eps: Double) -> Bool {
        guard let (h, k) = h else { return true }
        func d(_ x0: Double, _ x1: Double, _ x2: Double, _ x3: Double) -> Double {
            let u = 3.0 * x1 - 2.0 * x0 - x3
            let v = 3.0 * x2 - x0 - 2.0 * x3
            return fmax(u * u, v * v)
        }
        return d(a.0, h.0, k.0, b.0) + d(a.1, h.1, k.1, b.1) <= 16.0 * eps * eps
    }

    /// The points of the side from its beginning, without its end, no further
    /// from it than about `eps`.
    func corners(_ eps: Double, _ out: inout [Pt]) {
        func go(_ s: OutlineSide, _ depth: Int, _ out: inout [Pt]) {
            if depth == 0 || s.isFlat(eps) {
                out.append(s.a)
                return
            }
            let (l, r) = s.split(0.5)
            go(l, depth - 1, &out)
            go(r, depth - 1, &out)
        }
        go(self, 12, &out)
    }

    /// The two halves, for a search that goes on in them. The box of a half is
    /// at most 7/8 as wide and as high as that of the whole. Nil where it is
    /// not smaller: the numbers are so large that none lies between two
    /// neighbours, or are none, and the search would not end.
    private func halves() -> (OutlineSide, OutlineSide)? {
        let (u, v) = split(0.5)
        let most = 0.9 * hull.size
        return most.isFinite && u.hull.size <= most && v.hull.size <= most ? (u, v) : nil
    }

    /// Whether a point of the side lies nearer than `r` to `p`.
    func isNear(_ p: Pt, _ r: Double) -> Bool {
        let box = hull
        if box.from(p) >= r {
            return false
        }
        if h == nil {
            return ptDist(at(foot(p)), p) < r
        }
        if ptDist(a, p) < r || ptDist(b, p) < r {
            return true
        }
        if box.size < 0.01 * r {
            return false
        }
        guard let (u, v) = halves() else { return false }
        return u.isNear(p, r) || v.isNear(p, r)
    }

    /// The nearest place on the chord, for a straight side its nearest place.
    private func foot(_ p: Pt) -> Double {
        let d = ptSub(b, a)
        let l = ptDot(d, d)
        return l == 0.0 ? 0.0 : (ptDot(ptSub(p, a), d) / l).held(0.0, 1.0)
    }

    /// The places where the side comes nearest to `p`, one for each time it
    /// comes nearer than `r`, and how near.
    func nearest(_ p: Pt, _ r: Double) -> [(Double, Double)] {
        if hull.from(p) >= r {
            return []
        }
        if h == nil {
            let t = foot(p)
            let d = ptDist(at(t), p)
            return d < r ? [(t, d)] : []
        }
        var spans: [(Double, Double)] = []
        func go(_ s: OutlineSide, _ t0: Double, _ t1: Double) {
            let hull = s.hull
            if hull.from(p) >= r {
                return
            }
            let ends = hull.size < 0.5 * r || t1 - t0 < 1e-9
            guard let (u, v) = ends ? nil : s.halves() else {
                if let l = spans.last, l.1 == t0 {
                    spans[spans.count - 1].1 = t1
                } else {
                    spans.append((t0, t1))
                }
                return
            }
            let m = 0.5 * (t0 + t1)
            go(u, t0, m)
            go(v, m, t1)
        }
        go(self, 0.0, 1.0)
        return spans
            .map { t0, t1 in
                let t = nearestWithin(p, t0, t1)
                return (t, ptDist(at(t), p))
            }
            .filter { $0.1 < r }
    }

    /// The nearest place to `p` between `t0` and `t1`, a span in which the
    /// distance falls and then rises.
    private func nearestWithin(_ p: Pt, _ t0: Double, _ t1: Double) -> Double {
        let n = 16
        func place(_ i: Int) -> Double { t0 + (t1 - t0) * Double(i) / Double(n) }
        var best = 0
        var least = ptDist(at(place(0)), p)
        for i in 1...n {
            let d = ptDist(at(place(i)), p)
            if d.totalOrder(least) < 0 {
                (best, least) = (i, d)
            }
        }
        // Where the way to `p` stands across the side the distance is least.
        func f(_ t: Double) -> Double { ptDot(ptSub(at(t), p), speed(t)) }
        var lo = place(max(best - 1, 0)), hi = place(min(best + 1, n))
        if f(lo) >= 0.0 {
            return lo
        }
        if f(hi) <= 0.0 {
            return hi
        }
        for _ in 0..<60 {
            let m = 0.5 * (lo + hi)
            if f(m) < 0.0 { lo = m } else { hi = m }
        }
        return 0.5 * (lo + hi)
    }

    /// How near the side comes to its own place at `t` again, once it has gone
    /// away from it. `r` when no nearer than that. Where it turns back at once
    /// it is there still: 0.
    func ownRoom(_ t: Double, _ r: Double) -> Double {
        guard let (h, k) = h else { return r }
        // The speed is everywhere a mean of the three legs. Where no two of them
        // go against each other, no two speeds do, and it never comes back.
        let u = ptSub(h, a), v = ptSub(k, h), w = ptSub(b, k)
        if ptDot(u, v) >= 0.0 && ptDot(v, w) >= 0.0 && ptDot(u, w) >= 0.0 {
            return r
        }
        let p = at(t), way = speed(t)
        var room = r
        for on in [true, false] {
            let all = on ? 1.0 - t : t
            func place(_ d: Double) -> Double { on ? t + d : t - d }
            var d = r / fmax(hypot(way.0, way.1), 1e-12)
            while d < all && ptDist(at(place(d)), p) < 1.5 * r {
                d *= 1.5
            }
            if d >= all {
                continue
            }
            if ptDot(speed(place(d)), way) <= 0.0 {
                return 0.0
            }
            let rest = on ? part(place(d), 1.0) : part(0.0, place(d))
            room = fmin(room, rest.nearestOfAll(p).1)
        }
        return room
    }

    /// The nearest place of all, with its distance.
    func nearestOfAll(_ p: Pt) -> (Double, Double) {
        if h == nil {
            let t = foot(p)
            return (t, ptDist(at(t), p))
        }
        let n = 48
        let ds = (0...n).map { ptDist(at(Double($0) / Double(n)), p) }
        var best = (0.0, ds[0])
        for i in 0...n {
            let l = max(i - 1, 0), r = min(i + 1, n)
            if ds[i] <= ds[l] && ds[i] <= ds[r] {
                let t = nearestWithin(p, Double(l) / Double(n), Double(r) / Double(n))
                let e = ptDist(at(t), p)
                if e < best.1 {
                    best = (t, e)
                }
            }
        }
        return best
    }

    /// Where the side, going from its beginning, first gets further than `r`
    /// from `c`. Nil when it never does.
    func leaves(_ c: Pt, _ r: Double) -> Double? {
        func out(_ t: Double) -> Bool { ptDist(at(t), c) > r }
        if hull.with(c).size <= r {
            return nil
        }
        let n = h == nil ? 1 : 64
        var lo = 0.0
        // A side can leave close to its beginning: begin with small steps.
        for i in 0..<(12 + n) {
            let t = i < 12
                ? 1.0 / (Double(n) * Double(sign: .plus, exponent: 12 - i, significand: 1.0))
                : Double(i - 11) / Double(n)
            if out(t) {
                var hi = t
                for _ in 0..<50 {
                    let m = 0.5 * (lo + hi)
                    if out(m) { hi = m } else { lo = m }
                }
                return hi
            }
            lo = t
        }
        return nil
    }

    /// Where a cubic crosses itself: the two places.
    func crossesItself() -> (Double, Double)? {
        guard let (h, k) = h else { return nil }
        let p0 = self.a
        let c = (3.0 * (h.0 - p0.0), 3.0 * (h.1 - p0.1))
        let b = (3.0 * (p0.0 - 2.0 * h.0 + k.0), 3.0 * (p0.1 - 2.0 * h.1 + k.1))
        let a = (self.b.0 - p0.0 + 3.0 * (h.0 - k.0), self.b.1 - p0.1 + 3.0 * (h.1 - k.1))
        // a(s² − q) + b·s + c = 0 for the sum s and the product q of the two.
        let ba = ptCross(b, a)
        let aa = ptDot(a, a)
        if aa == 0.0 || ba == 0.0 {
            return nil
        }
        let s = -ptCross(c, a) / ba
        let q = s * s + (ptDot(b, a) * s + ptDot(c, a)) / aa
        let disc = s * s - 4.0 * q
        if !(disc > 0.0) {
            return nil
        }
        let r = disc.squareRoot()
        let t0 = 0.5 * (s - r), t1 = 0.5 * (s + r)
        return t0 > 0.0 && t1 < 1.0 && t1 - t0 > 1e-9 ? (t0, t1) : nil
    }

    /// The path command that draws the side from where it begins.
    var command: PathCommand {
        guard let (h, k) = h else { return .lineTo(b.0, b.1) }
        return .curveTo(x1: h.0, y1: h.1, x2: k.0, y2: k.1, x: b.0, y: b.1)
    }
}

extension OutlineSide: Equatable {
    static func == (s: OutlineSide, u: OutlineSide) -> Bool {
        guard s.a == u.a && s.b == u.b else { return false }
        switch (s.h, u.h) {
        case (nil, nil): return true
        case (let x?, let y?): return x.0 == y.0 && x.1 == y.1
        default: return false
        }
    }
}

/// The real roots of a·t² + b·t + c.
private func quadraticRoots(_ a: Double, _ b: Double, _ c: Double) -> [Double] {
    let scale = fmax(fmax(abs(a), abs(b)), abs(c))
    if scale == 0.0 {
        return []
    }
    if abs(a) < 1e-14 * scale {
        return b == 0.0 ? [] : [-c / b]
    }
    let disc = b * b - 4.0 * a * c
    if disc < 0.0 {
        return []
    }
    // The form that loses no digits when b² is much larger than 4ac.
    let q = -0.5 * (b + (b < 0.0 ? -disc.squareRoot() : disc.squareRoot()))
    return q == 0.0 ? [0.0] : [q / a, c / q]
}

/// How straight a piece must be before its chord stands for it. Two sides that
/// cross twice within less than this are not seen to cross, which is far below
/// what counts as touching.
private let flatEnough = 2e-5

/// The places where two sides cross, as (place on `s`, place on `u`), in the
/// order along `s`.
///
/// Each side stands for a fixed row of chords, and a crossing is one of two
/// chords; so two sides that end on different sides of each other are always
/// seen to cross an odd number of times. The place is then worked out to the
/// last digits on the curves themselves. `cut` says where the pieces of `u` are
/// halved: not in the middle, so that two equal discs do not have a corner of
/// both rows exactly where they cross.
func sideCrossings(_ s: OutlineSide, _ u: OutlineSide, _ cut: Double) -> [(Double, Double)] {
    struct Part {
        var s: OutlineSide
        var t0: Double
        var t1: Double
        var flat: Bool
        init(_ s: OutlineSide, _ t0: Double, _ t1: Double) {
            (self.s, self.t0, self.t1) = (s, t0, t1)
            flat = t1 - t0 < 1e-7 || s.isFlat(flatEnough)
        }
        func halves(_ at: Double) -> (Part, Part) {
            let (l, r) = s.split(at)
            let m = t0 + (t1 - t0) * at
            return (Part(l, t0, m), Part(r, m, t1))
        }
    }
    func chords(_ p: Part, _ q: Part) -> (Double, Double)? {
        let a = p.s.a, b = p.s.b, c = q.s.a, d = q.s.b
        func left(_ o: Pt, _ e: Pt, _ x: Pt) -> Bool {
            ptCross(ptSub(e, o), ptSub(x, o)) >= 0.0
        }
        if left(c, d, a) == left(c, d, b) || left(a, b, c) == left(a, b, d) {
            return nil
        }
        let den = ptCross(ptSub(b, a), ptSub(d, c))
        if den == 0.0 {
            return nil
        }
        let x = (ptCross(ptSub(c, a), ptSub(d, c)) / den).held(0.0, 1.0)
        let y = (ptCross(ptSub(c, a), ptSub(b, a)) / den).held(0.0, 1.0)
        return (p.t0 + (p.t1 - p.t0) * x, q.t0 + (q.t1 - q.t0) * y)
    }
    var found: [(Double, Double)] = []
    func go(_ p: Part, _ q: Part) {
        let hp = p.s.hull, hq = q.s.hull
        if !hp.meets(hq) {
            return
        }
        if p.flat && q.flat {
            if let c = chords(p, q) { found.append(c) }
        } else if !p.flat && (q.flat || hp.size >= hq.size) {
            let (l, r) = p.halves(0.5)
            go(l, q)
            go(r, q)
        } else {
            let (l, r) = q.halves(cut)
            go(p, l)
            go(p, r)
        }
    }
    go(Part(s, 0.0, 1.0), Part(u, 0.0, 1.0))
    var out = s.isStraight && u.isStraight ? found : found.map { exactly(s, u, $0) }
    out.sort { x, y in
        let o = x.0.totalOrder(y.0)
        return o < 0 || (o == 0 && x.1.totalOrder(y.1) < 0)
    }
    // Two that come out as one place are a touch.
    var kept: [(Double, Double)] = []
    for c in out {
        if let k = kept.last, abs(k.0 - c.0) < 1e-9 && abs(k.1 - c.1) < 1e-9 {
            kept.removeLast()
        } else {
            kept.append(c)
        }
    }
    return kept
}

/// Newton's way from a crossing of two chords to that of the curves. Where it
/// goes astray (the curves almost touch) the crossing of the chords stands.
private func exactly(_ s: OutlineSide, _ u: OutlineSide, _ seed: (Double, Double)) -> (Double, Double) {
    var (t, v) = seed
    func gap(_ t: Double, _ v: Double) -> Double { ptDist(s.at(t), u.at(v)) }
    let first = gap(t, v)
    for _ in 0..<30 {
        let r = ptSub(u.at(v), s.at(t))
        let ds = s.speed(t), du = u.speed(v)
        let den = ptCross(ds, du)
        if den == 0.0 {
            break
        }
        let dt = ptCross(r, du) / den, dv = ptCross(r, ds) / den
        if !dt.isFinite || !dv.isFinite {
            break
        }
        t = (t + dt).held(0.0, 1.0)
        v = (v + dv).held(0.0, 1.0)
        if abs(dt) < 1e-16 && abs(dv) < 1e-16 {
            break
        }
    }
    let near = ptDist(s.at(t), s.at(seed.0)) < 0.01
    return near && gap(t, v) <= first ? (t, v) : seed
}

/// A closed chain of sides: each begins where the one before it ends.
typealias OutlineRing = [OutlineSide]

/// One piece of a path as a chain of sides, and whether it has a `Z`. The
/// closing side is not in it. `C` is a curve, `Q` the cubic that is the same
/// curve; `S`, `T` and `A` are straight, as they are painted.
func pieceSides(_ piece: [PathCommand]) -> ([OutlineSide], Bool) {
    var at = piece.first?.endpoint ?? (0.0, 0.0)
    var sides: [OutlineSide] = []
    var closed = false
    for c in piece.dropFirst() {
        guard let end = c.endpoint else {
            closed = true
            continue
        }
        let side: OutlineSide
        switch c {
        case let .curveTo(x1, y1, x2, y2, _, _):
            side = .curve(at, (x1, y1), (x2, y2), end)
        case let .quadTo(x1, y1, _, _):
            side = .curve(at, ptLerp(at, (x1, y1), 2.0 / 3.0), ptLerp(end, (x1, y1), 2.0 / 3.0), end)
        default:
            side = .line(at, end)
        }
        if !side.isNothing {
            sides.append(side)
        }
        at = end
    }
    return (sides, closed)
}

/// A chain of sides closed by a straight one where it is open.
func closedRing(_ sides: [OutlineSide]) -> OutlineRing {
    guard let first = sides.first, let last = sides.last, first.a != last.b else { return sides }
    return sides + [.line(last.b, first.a)]
}

func ringOfPoints(_ points: [Pt]) -> OutlineRing {
    closedRing(zip(points, points.dropFirst()).filter { $0 != $1 }.map { .line($0, $1) })
}

/// Rings and the rule that says what is inside them.
struct Outline: Equatable {
    var rings: [OutlineRing]
    var rule: BoolFillRule

    init(_ rings: [OutlineRing] = [], rule: BoolFillRule = .evenodd) {
        self.rings = rings
        self.rule = rule
    }
    static func evenOdd(_ rings: [OutlineRing]) -> Outline {
        Outline(rings, rule: .evenodd)
    }
    static func nonZero(_ rings: [OutlineRing]) -> Outline {
        Outline(rings, rule: .nonzero)
    }
    init(path d: [PathCommand], rule: BoolFillRule) {
        self.init(pathPieces(d).map { closedRing(pieceSides($0).0) }.filter { !$0.isEmpty }, rule: rule)
    }
    init(points: [Pt], rule: BoolFillRule) {
        let ring = ringOfPoints(points)
        self.init(ring.isEmpty ? [] : [ring], rule: rule)
    }
    var isEmpty: Bool {
        rings.isEmpty
    }
    var sides: FlattenSequence<[OutlineRing]> {
        rings.joined()
    }
    func mapped(_ t: Transform) -> Outline {
        Outline(rings.map { $0.map { $0.mapped(t) } }, rule: rule)
    }
    var isFinite: Bool {
        sides.allSatisfy(\.isFinite)
    }
    var isInReach: Bool {
        sides.allSatisfy(\.isInReach)
    }
    var isStraight: Bool {
        sides.allSatisfy(\.isStraight)
    }
    /// The box of the curves themselves; nil without a ring.
    var bounds: OutlineBox? {
        var box: OutlineBox?
        for s in sides {
            let c = s.bounds
            box = box.map { $0.with((c.x0, c.y0)).with((c.x1, c.y1)) } ?? c
        }
        return box
    }
    /// The anchors, ring by ring.
    var anchors: BoolPolygonSet {
        rings.map { $0.map(\.a) }
    }
    /// The rings made of corners, no further from the curves than about `eps`:
    /// for hit tests, never for a result.
    func corners(_ eps: Double) -> BoolPolygonSet {
        rings.map { ring in
            var out: [Pt] = []
            ring.forEach { $0.corners(eps, &out) }
            return out
        }
    }
    /// Each ring `M … Z`; a last side that is straight is drawn by the `Z` alone.
    func toPath() -> [PathCommand] {
        var d: [PathCommand] = []
        for ring in rings {
            guard let first = ring.first else { continue }
            d.append(.moveTo(first.a.0, first.a.1))
            for (i, s) in ring.enumerated() where i + 1 < ring.count || !s.isStraight {
                d.append(s.command)
            }
            d.append(.closePath)
        }
        return d
    }
}

/// How often the rings go round a point, asked along a ray to the right, or
/// downward when `down`. The point must not lie on a side.
func ringWinding(_ rings: [OutlineRing], _ p: Pt, down: Bool) -> Int {
    rings.joined().reduce(0) { $0 + sideRay($1, p, down: down) }
}

/// The crossings of a side with the ray from `p`, each counted with its way.
func sideRay(_ s: OutlineSide, _ p: Pt, down: Bool) -> Int {
    // Along the ray is `u`, across it `v`.
    func uv(_ q: Pt) -> Pt { down ? (q.1, q.0) : (q.0, q.1) }
    let (pu, pv) = uv(p)
    let hull = s.hull
    let (u1, v0, v1) = down ? (hull.y1, hull.x0, hull.x1) : (hull.x1, hull.y0, hull.y1)
    if u1 < pu || v1 < pv || v0 > pv {
        return 0
    }
    let cuts = [0.0] + s.turns(down ? 0 : 1) + [1.0]
    var n = 0
    for (w0, w1) in zip(cuts, cuts.dropFirst()) {
        func end(_ t: Double) -> Pt { uv(t == 0.0 ? s.a : (t == 1.0 ? s.b : s.at(t))) }
        let e0 = end(w0), e1 = end(w1)
        // Half open, so that two sides count a common end once.
        let up = e0.1 <= pv && e1.1 > pv
        if !up && !(e1.1 <= pv && e0.1 > pv) {
            continue
        }
        let u: Double
        if s.isStraight {
            u = e0.0 + (e1.0 - e0.0) * (pv - e0.1) / (e1.1 - e0.1)
        } else {
            var lo = w0, hi = w1
            for _ in 0..<60 {
                let m = 0.5 * (lo + hi)
                if (uv(s.at(m)).1 <= pv) == up { lo = m } else { hi = m }
            }
            u = uv(s.at(0.5 * (lo + hi))).0
        }
        if u > pu {
            n += up ? 1 : -1
        }
    }
    // Downward the same way round has the other sign.
    return down ? -n : n
}

/// Whether the rule says inside for this winding.
func ruleSaysInside(_ rule: BoolFillRule, _ winding: Int) -> Bool {
    switch rule {
    case .evenodd: return winding & 1 == 1
    case .nonzero: return winding != 0
    }
}

/// The signed area of a ring.
func outlineRingArea(_ ring: [OutlineSide]) -> Double {
    guard let first = ring.first else { return 0.0 }
    // About a point of the ring, so that a small one far out keeps its digits.
    let o = first.a
    func back(_ p: Pt) -> Pt { ptSub(p, o) }
    return 0.5 * sumOf(ring.map { s in
        OutlineSide(a: back(s.a), h: s.h.map { (back($0.0), back($0.1)) }, b: back(s.b)).sweep
    })
}
