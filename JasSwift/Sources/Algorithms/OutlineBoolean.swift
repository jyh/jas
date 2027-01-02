import Foundation

// Joining and cutting outlines whose curves stay curves
// (specification/BOOLEAN.md, *Where the new outline runs* and *How near is
// touching*).
//
// All operands are laid over each other once, as one net:
//
// 1. **Places.** Anchors of different operands nearer than `touching` become
//    one place, and a side that passes an anchor so near passes through it.
// 2. **Runs.** Pieces of sides between the same two places that are nowhere
//    further apart than `touching` become one run.
// 3. **Crossings** of the runs, less those between which two outlines are
//    nowhere further apart than `touching`: there they only touch.
// 4. For each edge of the net, how often every leaf goes round the points on
//    its two sides.
//
// A result is then a question asked of the operands that cover a point. The
// edges where the answer differs between the two sides are its outline. They
// are joined to rings, and a place in the middle of a side where nothing
// happens to the result is forgotten again, so the side is whole as it was.
//
// The twin of jas_dioxus/src/algorithms/outline_boolean.rs, function by
// function. Rust's `BTreeMap` is walked in the order of its keys, a
// `Dictionary` in no order at all; so wherever one is walked here, its keys are
// sorted first. Both languages' sorting leaves equal ones in their order.

/// Nearer than this is touching.
let touching = 0.01

/// Crossings nearer to each other than this are one.
private let oneCrossing = 5e-5

/// Two sides nearer to each other than this cannot be told apart by the search
/// for crossings.
private let unseen = 1e-4

/// Whose anchors stay on a line that several outlines share.
enum WhoseAnchors: Equatable {
    /// A result of several operands: those of all.
    case all
    /// A result of this operand: its own; on a line of others, all of theirs.
    case one(Int)
}

/// Where a side of a result comes from: the part `t0` to `t1` of a side of a
/// leaf, `t0 > t1` when the result goes the other way.
struct SideSource: Equatable {
    var operand: Int
    /// The leaf among the operand's.
    var leaf: Int
    var ring: Int
    var index: Int
    var t0: Double
    var t1: Double
}

struct ResultSide: Equatable {
    var side: OutlineSide
    /// All sides that run here, those of the undermost operand first.
    var sources: [SideSource]
}

/// The outline of a result.
struct ResultRegion: Equatable {
    var rings: [[ResultSide]] = []

    var isEmpty: Bool {
        rings.isEmpty
    }
    var outline: Outline {
        .evenOdd(rings.map { $0.map(\.side) })
    }

    /// Whether the region's outline is exactly that of this leaf, with the
    /// same anchors and no others.
    func isLeaf(_ operand: Int, _ leaf: Int, _ outline: Outline) -> Bool {
        guard rings.count == outline.rings.count else { return false }
        var seen: [Int] = []
        return rings.allSatisfy { r in
            let whole = wholeRing(r, of: { $0.operand == operand && $0.leaf == leaf }) { ring in
                outline.rings[ring].indices.filter { !outline.rings[ring][$0].isHair }
            }
            guard let (ring, _) = whole else { return false }
            let new = !seen.contains(ring)
            seen.append(ring)
            return new
        }
    }
}

/// The ring of a leaf that these sides are, all of them whole and in their
/// order, and whether they go its own way. `numbers` gives those of the sides
/// that a ring has.
private func wholeRing(
    _ sides: [ResultSide],
    of: (SideSource) -> Bool,
    _ numbers: (Int) -> [Int]
) -> (Int, Bool)? {
    guard let first = sides.first else { return nil }
    for s in first.sources where of(s) {
        let along = s.t0 < s.t1
        let own = numbers(s.ring)
        let n = own.count
        guard let first = own.firstIndex(of: s.index) else { continue }
        let whole = n == sides.count && sides.enumerated().allSatisfy { k, side in
            let index = own[along ? (first + k) % n : (first + n - k % n) % n]
            return side.sources.contains { o in
                of(o) && o.operand == s.operand && o.leaf == s.leaf && o.ring == s.ring && o.index == index
                    && (o.t0, o.t1) == (along ? (0.0, 1.0) : (1.0, 0.0))
            }
        }
        if whole {
            return (s.ring, along)
        }
    }
    return nil
}

private struct NetLeaf {
    var operand: Int
    var leaf: Int
    var rule: BoolFillRule
}

/// A side of a leaf, or one stretch of a side that folds back on itself. Its
/// number is also that of the anchor it begins with.
private struct GivenSide {
    var leaf: Int
    var ring: Int
    var index: Int
    /// Which part of the leaf's side this is.
    var span: (Double, Double)
    var side: OutlineSide
    var next: Int
    var prev: Int
}

/// A side that runs along an edge: the part from `t0` to `t1`, `t0 > t1`
/// when it goes against the edge.
private struct NetMember {
    var given: Int
    var t0: Double
    var t1: Double

    func reversed() -> NetMember {
        NetMember(given: given, t0: t1, t1: t0)
    }
    var way: Int {
        t0 < t1 ? 1 : -1
    }
    /// Whether the side itself ends, or begins, where the member ends.
    var ends: Bool {
        t1 == 0.0 || t1 == 1.0
    }
    func goesOn(_ next: NetMember) -> Bool {
        given == next.given && t1 == next.t0 && way == next.way
    }
}

private struct NetEdge {
    var v: (Int, Int)
    var side: OutlineSide
    var members: [NetMember]
    /// How often each leaf goes along the edge.
    var ways: [(Int, Int)] = []
    var left: [Bool] = []
    var right: [Bool] = []
    /// How far other edges stay away where the two sides were asked.
    var room: Double = 0.0
}

/// An edge in the way a ring goes along it.
private struct NetStep: Equatable {
    var edge: Int
    var along: Bool
}

/// Two numbers as a key, in their order.
private struct Pair: Hashable, Comparable {
    var a: Int
    var b: Int
    init(_ a: Int, _ b: Int) { (self.a, self.b) = (a, b) }
    static func < (x: Pair, y: Pair) -> Bool { (x.a, x.b) < (y.a, y.b) }
}

/// How a net is made.
struct NetLook {
    /// Nearer than this is touching.
    var touch: Double
    /// Where the search for crossings cuts a side in two: no round number, so
    /// that the cut does not fall on a crossing.
    var cut: Double
    /// Whether crossings stay between which two outlines only touch.
    var all: Bool
    /// Whether a border with a gap is closed over the edges whose two sides
    /// could not be told surely, so that a drawing does not vanish for a
    /// fault nobody can see.
    var mend: Bool
}

/// The ways in which a net is tried, one after the other (`withNet`).
let netTries: [NetLook] = [
    NetLook(touch: touching, cut: 0.4871, all: false, mend: false),
    NetLook(touch: 0.0096, cut: 0.5123, all: false, mend: false),
    NetLook(touch: touching, cut: 0.4691, all: true, mend: false),
    NetLook(touch: 0.0096, cut: 0.5307, all: true, mend: false),
    NetLook(touch: 0.0104, cut: 0.4913, all: true, mend: false),
    NetLook(touch: 0.0090, cut: 0.5211, all: true, mend: false),
    NetLook(touch: 0.0110, cut: 0.4577, all: true, mend: false),
    NetLook(touch: 0.0082, cut: 0.4783, all: true, mend: false),
    NetLook(touch: 0.0118, cut: 0.4833, all: true, mend: false),
    NetLook(touch: 1e-6, cut: 0.4871, all: true, mend: false),
    NetLook(touch: touching, cut: 0.4871, all: true, mend: true),
    NetLook(touch: touching, cut: 0.4871, all: false, mend: true),
    NetLook(touch: 1e-6, cut: 0.4871, all: true, mend: true),
]

/// Lay the operands over each other, the undermost first, each a list of leaf
/// outlines of which it is the union, and ask `f` about the net.
///
/// `f` gives nil when the net does not hold together. That happens where two
/// outlines cross so flatly that they only touch, and a third one runs through
/// between them just there. Then the net is made again, with every crossing in
/// it and with another limit of nearness: between 0.008 and 0.012 either is
/// right.
///
/// For operands that all wear one transform `home` is its inverse, and rings of
/// straight sides are chained in their own coordinates.
///
/// A leaf out of `outlineReach` counts as one without a ring.
func withNet<T>(home: Transform? = nil, _ operands: [[Outline]], _ f: (OutlineNet) -> T?) -> T? {
    if operands.contains(where: { $0.contains { !$0.isInReach } }) {
        let near = operands.map { $0.map { $0.isInReach ? $0 : Outline([], rule: $0.rule) } }
        return withNet(home: home, near, f)
    }
    for look in netTries {
        if let got = f(OutlineNet(operands, look, home: home)) {
            return got
        }
    }
    return nil
}

/// One region, by the operands that cover a point.
func outlineRegion(_ operands: [[Outline]], _ keep: ([Bool]) -> Bool, _ whose: WhoseAnchors) -> ResultRegion {
    withNet(operands) { $0.region(keep, whose) } ?? ResultRegion()
}

/// Whether outlines have an area at all, however thin. One out of
/// `outlineReach` has none that could be worked with.
func outlineHasArea(_ leaves: [Outline]) -> Bool {
    let near = leaves.filter(\.isInReach)
    let rings = near.flatMap(\.rings)
    if rings.count == 1 {
        let one = rings[0]
        let size = one.reduce(OutlineBox.empty) { $0.with($1.a).with($1.b) }.size
        if abs(outlineRingArea(one)) > 1e-9 * fmax(size, 1e-3) {
            return true
        }
    }
    let operand = [near]
    let fine = NetLook(touch: 1e-7, cut: 0.4871, all: true, mend: false)
    let first = withNet(operand) { $0.hasSome { $0[0] } } ?? OutlineNet(operand, fine).hasSome { $0[0] } ?? false
    // A thin shape can be nothing but touching sides at the usual limit.
    return first || OutlineNet(operand, fine).hasSome { $0[0] } ?? false
}

/// Sets of numbers that become one.
private struct NumberSets {
    var up: [Int]
    init(_ n: Int) {
        up = Array(0..<n)
    }
    mutating func of(_ start: Int) -> Int {
        var i = start
        while up[i] != i {
            up[i] = up[up[i]]
            i = up[i]
        }
        return i
    }
    /// The lower number stands for both.
    mutating func join(_ i: Int, _ j: Int) {
        let a = of(i), b = of(j)
        up[max(a, b)] = min(a, b)
    }
}

/// The numbers of `xs`, the lowest value first, equal ones as they stand.
private func inOrder(_ xs: [Double]) -> [Int] {
    xs.indices.sorted { i, j in
        let o = xs[i].totalOrder(xs[j])
        return o < 0 || (o == 0 && i < j)
    }
}

/// The pairs of points nearer to each other than `r`, the nearest first.
private func nearPairs(_ points: [Pt], _ r: Double) -> [(Int, Int)] {
    let order = inOrder(points.map(\.0))
    var out: [(Double, Pair)] = []
    for (k, i) in order.enumerated() {
        for j in order[(k + 1)...] {
            if points[j].0 - points[i].0 >= r {
                break
            }
            let d = ptDist(points[i], points[j])
            if d < r {
                out.append((d, Pair(min(i, j), max(i, j))))
            }
        }
    }
    out.sort { x, y in
        let o = x.0.totalOrder(y.0)
        return o < 0 || (o == 0 && x.1 < y.1)
    }
    return out.map { ($0.1.a, $0.1.b) }
}

/// The pairs of boxes that meet, each with the lower number first.
private func meetingBoxes(_ boxes: [OutlineBox]) -> [(Int, Int)] {
    let order = inOrder(boxes.map(\.x0))
    var out: [Pair] = []
    for (k, i) in order.enumerated() {
        for j in order[(k + 1)...] {
            if boxes[j].x0 > boxes[i].x1 {
                break
            }
            if boxes[i].meets(boxes[j]) {
                out.append(Pair(min(i, j), max(i, j)))
            }
        }
    }
    out.sort()
    return out.map { ($0.a, $0.b) }
}

/// Spans of numbers, for the question which of them meet a given one.
private struct Spans {
    /// Lower end, upper end and number, in the order of the lower ends.
    let all: [(Double, Double, Int)]
    /// The highest upper end up to each.
    let top: [Double]

    init(_ spans: [(Double, Double)]) {
        all = inOrder(spans.map(\.0)).map { (spans[$0].0, spans[$0].1, $0) }
        var t = -Double.infinity
        top = all.map { t = fmax(t, $0.1); return t }
    }

    func meeting(_ a: Double, _ b: Double) -> [Int] {
        var out: [Int] = []
        var i = firstIndexPast(all) { $0.0 <= b }
        while i > 0, top[i - 1] >= a {
            i -= 1
            if all[i].1 >= a { out.append(all[i].2) }
        }
        return out
    }
}

/// How many stand at the beginning of `xs` for which `holds` says yes, where
/// all of those stand before all others. Rust's `partition_point`.
private func firstIndexPast<T>(_ xs: [T], _ holds: (T) -> Bool) -> Int {
    var (lo, hi) = (0, xs.count)
    while lo < hi {
        let mid = (lo + hi) / 2
        if holds(xs[mid]) { lo = mid + 1 } else { hi = mid }
    }
    return lo
}

/// What Rust's `BinaryHeap` of reversed pairs gives: the least pair first, by
/// the bits and then by the place.
private struct LeastFirst {
    private var heap: [(bits: UInt64, place: Int)] = []

    private func before(_ i: Int, _ j: Int) -> Bool { heap[i] < heap[j] }

    mutating func push(_ bits: UInt64, _ place: Int) {
        heap.append((bits, place))
        var i = heap.count - 1
        while i > 0, before(i, (i - 1) / 2) {
            heap.swapAt(i, (i - 1) / 2)
            i = (i - 1) / 2
        }
    }

    mutating func pop() -> (bits: UInt64, place: Int)? {
        guard let least = heap.first else { return nil }
        let last = heap.removeLast()
        if heap.isEmpty { return least }
        heap[0] = last
        var i = 0
        while true {
            var least = i
            for k in [2 * i + 1, 2 * i + 2] where k < heap.count && before(k, least) { least = k }
            if least == i { break }
            heap.swapAt(i, least)
            i = least
        }
        return least
    }
}

/// Whether every point of `s` is nearer than `r` to `u`.
private func goesAlong(_ s: OutlineSide, _ u: OutlineSide, _ r: Double) -> Bool {
    let n = 16
    return (1..<n).allSatisfy { u.isNear(s.at(Double($0) / Double(n)), r) }
}

private func runTogether(_ s: OutlineSide, _ u: OutlineSide, _ r: Double) -> Bool {
    (s.isStraight && u.isStraight) || (goesAlong(s, u, r) && goesAlong(u, s, r))
}

/// How far a side gets from its beginning.
private func reach(_ s: OutlineSide) -> Double {
    let n = s.isStraight ? 1 : 16
    return (1...n).reduce(0.0) { fmax($0, ptDist(s.a, s.at(Double($1) / Double(n)))) }
}

/// Two sides that begin at one place: above 0 when `s` lies on the left of
/// `u`, looking from the place, and below when on the right. It is asked where
/// they are first clearly apart, so what they do while they touch is not seen.
private func turnBetween(_ s: OutlineSide, _ u: OutlineSide, _ touch: Double) -> Double {
    let far = 0.999 * fmin(reach(s), reach(u))
    func at(_ g: OutlineSide, _ r: Double) -> Pt { ptSub(g.at(g.leaves(g.a, r) ?? 1.0), g.a) }
    var r = fmin(1.2 * touch, far)
    var best = (0.0, 0.0)
    while true {
        let p = at(s, r), q = at(u, r)
        let d = ptDist(p, q)
        if d > best.0 {
            best = (d, ptCross(q, p))
            // Opposite ways: left and right are the same. Either will do.
        }
        if d > 1.2 * touch || r >= far {
            return best.1
        }
        r = fmin(r * 1.3, far)
    }
}

/// Where `u`, which runs along `s`, passes the place at `t` on `s`. Where the
/// two cross themselves they pass it twice; the one meant is as far along.
private func samePlace(_ s: OutlineSide, _ t: Double, _ u: OutlineSide, _ touch: Double) -> Double {
    let p = s.at(t)
    let near = u.nearest(p, 2.0 * touch)
    if near.count < 2 {
        return u.nearestOfAll(p).0
    }
    func length(_ g: OutlineSide) -> Double {
        let n = 32
        return sumOf((0..<n).map { ptDist(g.at(Double($0) / Double(n)), g.at(Double($0 + 1) / Double(n))) })
    }
    func part(_ g: OutlineSide, _ t: Double) -> Double {
        length(g.part(0.0, t)) / fmax(length(g), Double.leastNormalMagnitude)
    }
    let want = part(s, t)
    func off(_ x: (Double, Double)) -> Double { abs(part(u, x.0) - want) }
    return near.min { off($0).totalOrder(off($1)) < 0 }?.0 ?? t
}

/// Two runs crossing: the runs and the places on them. A run was moved onto
/// the places at its ends, by less than touching. What crosses what is asked of
/// the moved ones, which hold together; where it is, of the sides as they were
/// given.
private struct NetCrossing {
    var e: [Int]
    var t: [Double]
    var p: Pt
    var given: (t: [Double], p: Pt)?
}

/// A crossing is shown where the sides as given have it only as long as the
/// crossings stand on every run in the order that the net has.
private func keepOneOrder(_ crossings: inout [NetCrossing], _ runs: Int) {
    var on: [[(Int, Int)]] = Array(repeating: [], count: runs)
    for (i, c) in crossings.enumerated() {
        for k in 0..<2 { on[c.e[k]].append((i, k)) }
    }
    for r in on.indices {
        on[r].sort { x, y in crossings[x.0].t[x.1].totalOrder(crossings[y.0].t[y.1]) < 0 }
    }
    while true {
        func shown(_ x: (Int, Int)) -> Double {
            crossings[x.0].given.map { $0.t[x.1] } ?? crossings[x.0].t[x.1]
        }
        var wrong: [Int] = []
        for r in on {
            for (x, y) in zip(r, r.dropFirst()) where shown(x) > shown(y) {
                wrong.append(contentsOf: [x.0, y.0].filter { crossings[$0].given != nil })
            }
        }
        if wrong.isEmpty {
            return
        }
        for i in wrong { crossings[i].given = nil }
    }
}

/// All operands laid over each other.
final class OutlineNet {
    private var leaves: [NetLeaf] = []
    private var given: [GivenSide] = []
    private var places: [Pt] = []
    /// The places as a result shows them: the crossings of the sides as given.
    private var shown: [Pt] = []
    private var edges: [NetEdge] = []
    private let touch: Double
    /// Whether to mend a border that is not closed.
    private let mend: Bool
    /// What leads from here into the coordinates in which rings of straight
    /// sides begin at their leftmost point.
    private let home: Transform?

    init(_ operands: [[Outline]], _ look: NetLook, home: Transform? = nil) {
        (touch, mend, self.home) = (look.touch, look.mend, home)
        for (operand, leaves) in operands.enumerated() {
            for (leaf, outline) in leaves.enumerated() {
                for (ring, sides) in outline.rings.enumerated() {
                    takeRing(ring, sides)
                }
                self.leaves.append(NetLeaf(operand: operand, leaf: leaf, rule: outline.rule))
            }
        }
        let placeOf = joinAnchors()
        let runs = self.runs(placeOf)
        let crossings = self.crossings(runs, look)
        cutRuns(runs, crossings)
        askBothSides(operands.count)
    }

    private func takeRing(_ ring: Int, _ sides: [OutlineSide]) {
        let first = given.count
        for (index, side) in sides.enumerated() where !side.isHair {
            let stops = [0.0] + side.folds() + [1.0]
            for (w0, w1) in zip(stops, stops.dropFirst()) {
                let i = given.count
                given.append(GivenSide(leaf: leaves.count, ring: ring, index: index, span: (w0, w1),
                                       side: side.part(w0, w1), next: i + 1, prev: i - 1))
            }
        }
        let n = given.count
        if n > first {
            given[n - 1].next = first
            given[first].prev = n - 1
        }
    }

    private func source(_ m: NetMember) -> SideSource {
        let g = given[m.given]
        let l = leaves[g.leaf]
        func at(_ t: Double) -> Double { t == 1.0 ? g.span.1 : g.span.0 + (g.span.1 - g.span.0) * t }
        return SideSource(operand: l.operand, leaf: l.leaf, ring: g.ring, index: g.index, t0: at(m.t0), t1: at(m.t1))
    }

    private func operand(_ m: NetMember) -> Int {
        leaves[given[m.given].leaf].operand
    }

    /// The sides of its own ring around an anchor that belong to its own
    /// surroundings, however near they come: each with the span of it that
    /// counts so, and the anchors in between.
    private func surroundings(_ anchor: Int) -> ([(Int, Double, Double)], [Int]) {
        let p = given[anchor].side.a
        let r = 1.5 * touch
        var spans: [(Int, Double, Double)] = [], anchors: [Int] = []
        var s = anchor
        while true {
            if let t = given[s].side.leaves(p, r) {
                spans.append((s, 0.0, t))
                break
            }
            spans.append((s, 0.0, 1.0))
            s = given[s].next
            if s == anchor {
                break
            }
            anchors.append(s)
        }
        s = given[anchor].prev
        while true {
            if let t = given[s].side.reversed().leaves(p, r) {
                spans.append((s, 1.0 - t, 1.0))
                break
            }
            spans.append((s, 0.0, 1.0))
            if s == anchor {
                break
            }
            anchors.append(s)
            s = given[s].prev
        }
        return (spans, anchors)
    }

    /// Rule 1 of the places: anchors near each other are one, the undermost's.
    /// The neighbours on one ring stay apart.
    private func joinAnchors() -> [Int] {
        let points = given.map(\.side.a)
        var sets = NumberSets(points.count)
        var members: [Int: [Int]] = [:]
        for (i, j) in nearPairs(points, touch) {
            let a = sets.of(i), b = sets.of(j)
            if a == b {
                continue
            }
            let ma = members[a] ?? [a], mb = members[b] ?? [b]
            let neighbours = ma.contains { m in
                let g = given[m]
                let near = mb.filter { given[$0].leaf == g.leaf && given[$0].ring == g.ring }
                if near.isEmpty {
                    return false
                }
                let own = surroundings(m).1
                return near.contains { own.contains($0) }
            }
            if !neighbours {
                sets.join(a, b)
                members[a] = nil
                members[b] = nil
                members[min(a, b)] = ma + mb
            }
        }
        // Places are numbered in the order of the anchors.
        var number: [Int: Int] = [:]
        return points.indices.map { i in
            let root = sets.of(i)
            if let n = number[root] {
                return n
            }
            places.append(points[root])
            number[root] = places.count - 1
            return places.count - 1
        }
    }

    /// Where each side passes a place, in the order along it.
    private func passes(_ placeOf: [Int]) -> [[(Double, Int)]] {
        let order = inOrder(given.map(\.side.a.0))
        let xs = order.map { given[$0].side.a.0 }
        var own: [[(Int, Double, Double)]?] = Array(repeating: nil, count: given.count)
        var out: [[(Double, Int)]] = []
        out.reserveCapacity(given.count)
        for (s, g) in given.enumerated() {
            let box = g.side.hull.grown(touch)
            var (from, to) = (0, xs.count)
            while from < to {
                let m = (from + to) / 2
                if xs[m] < box.x0 { from = m + 1 } else { to = m }
            }
            var found: [(Double, Double, Int)] = []
            for v in order[from...] {
                let p = given[v].side.a
                if !(p.0 <= box.x1) {
                    break
                }
                if p.1 < box.y0 || p.1 > box.y1 {
                    continue
                }
                for (t, d) in g.side.nearest(p, touch) {
                    if t <= 0.0 || t >= 1.0 {
                        continue
                    }
                    if given[v].leaf == g.leaf && given[v].ring == g.ring {
                        let spans = own[v] ?? surroundings(v).0
                        own[v] = spans
                        if spans.contains(where: { $0.0 == s && t >= $0.1 && t <= $0.2 }) {
                            continue
                        }
                    }
                    // An end that is this place already: only when the side
                    // has been away in between.
                    let r = 1.5 * touch
                    func still(_ e: Int, _ side: OutlineSide, _ t: Double) -> Bool {
                        e == placeOf[v] && (side.leaves(p, r).map { $0 > t } ?? true)
                    }
                    if still(placeOf[s], g.side, t) || still(placeOf[g.next], g.side.reversed(), 1.0 - t) {
                        continue
                    }
                    found.append((t, d, placeOf[v]))
                }
            }
            found.sort { x, y in
                let o = x.0.totalOrder(y.0)
                return o < 0 || (o == 0 && x.2 < y.2)
            }
            var kept: [(Double, Double, Int)] = []
            for f in found {
                if let l = kept.last, l.2 == f.2, g.side.part(l.0, f.0).hull.size < 4.0 * touch {
                    if f.1 < l.1 {
                        kept[kept.count - 1] = f
                    }
                } else {
                    kept.append(f)
                }
            }
            out.append(kept.map { ($0.0, $0.2) })
        }
        return out
    }

    /// The pieces of the sides from place to place, those that run together
    /// joined. The line is that of the undermost.
    private func runs(_ placeOf: [Int]) -> [NetEdge] {
        var byEnds: [Pair: [NetEdge]] = [:]
        for (s, passed) in passes(placeOf).enumerated() {
            let g = given[s]
            let stops = [(0.0, placeOf[s])] + passed + [(1.0, placeOf[g.next])]
            for ((t0, v0), (t1, v1)) in zip(stops, stops.dropFirst()) {
                let side = g.side.part(t0, t1).joined(to: places[v0], places[v1])
                if v0 == v1 && side.hull.size < 3.0 * touch {
                    continue
                }
                var run = NetEdge(v: (v0, v1), side: side, members: [NetMember(given: s, t0: t0, t1: t1)])
                if v0 > v1 {
                    run = NetEdge(v: (v1, v0), side: side.reversed(), members: [run.members[0].reversed()])
                }
                let key = Pair(run.v.0, run.v.1)
                var there = byEnds.removeValue(forKey: key) ?? []
                if let i = there.firstIndex(where: { runTogether($0.side, run.side, touch) }) {
                    // On a run from a place to itself the ways can differ.
                    let quarter = there[i].side.at(0.25)
                    let turned = v0 == v1 && ptDist(quarter, side.at(0.25)) > ptDist(quarter, side.at(0.75))
                    there[i].members.append(turned ? run.members[0].reversed() : run.members[0])
                } else {
                    there.append(run)
                }
                byEnds[key] = there
            }
        }
        return byEnds.keys.sorted().flatMap { byEnds[$0]! }
    }

    /// A crossing that is joined to a common place by nothing but touching:
    /// whether the sides as given cross there, the two runs from the place,
    /// and which crossing it is.
    private typealias Held = (real: Bool, a: NetStep, b: NetStep, n: Int)

    private func crossings(_ runs: [NetEdge], _ look: NetLook) -> [NetCrossing] {
        let (touch, cut, all) = (look.touch, look.cut, look.all)
        let boxes = runs.map(\.side.hull)
        var out: [NetCrossing] = []
        var held: [Held] = []
        for (e, run) in runs.enumerated() {
            guard let (t0, t1) = run.side.crossesItself() else { continue }
            if run.side.part(t0, t1).hull.size > 1e-3 {
                let m = run.members[0]
                var real: (t: [Double], p: Pt)?
                if let on = given[m.given].side.crossesItself() {
                    let t = [on.0, on.1].map { ($0 - m.t0) / (m.t1 - m.t0) }.sorted { $0.totalOrder($1) < 0 }
                    if t[0] > 0.0 && t[1] < 1.0 {
                        real = (t, onGiven(run, t[0]))
                    }
                }
                out.append(NetCrossing(e: [e, e], t: [t0, t1], p: run.side.at(t0), given: real))
            }
        }
        for (i, j) in meetingBoxes(boxes) {
            let s = runs[i].side, u = runs[j].side
            let (iv, jv) = ([runs[i].v.0, runs[i].v.1], [runs[j].v.0, runs[j].v.1])
            let shared = iv.filter { jv.contains($0) }
            if s.isStraight && u.isStraight && !shared.isEmpty {
                continue
            }
            var found = sideCrossings(s, u, cut).filter { c in
                shared.allSatisfy { ptDist(s.at(c.0), places[$0]) >= touch }
            }
            // Between two crossings nowhere further apart: only touching.
            func thin(_ c: (Double, Double), _ d: (Double, Double)) -> Bool {
                let x = s.part(c.0, d.0), y = u.part(c.1, d.1)
                return goesAlong(x, y, touch) && goesAlong(y, x, touch)
            }
            // That is said of two outlines. One that crosses itself does so,
            // and what is thin of it goes as a piece.
            func leaf(_ m: NetMember) -> Int { given[m.given].leaf }
            let one = all || runs[i].members.contains { m in runs[j].members.contains { leaf(m) == leaf($0) } }
            // Where two sides leave a common place in one direction they are at
            // first nearer to each other than the search for crossings sees. A
            // crossing found there is the place itself, and so is every one
            // before it: the furthest is asked first.
            for va in 0..<2 {
                for vb in 0..<2 where iv[va] == jv[vb] {
                    let a = Double(va), b = Double(vb)
                    func off(_ c: (Double, Double)) -> (Double, Double) { (abs(c.0 - a), abs(c.1 - b)) }
                    // Equal ones as they stand: Rust's sort keeps their order.
                    let order = found.map(off).enumerated().sorted { x, y in
                        let o = y.element.0.totalOrder(x.element.0)
                        return o < 0 || (o == 0 && x.offset < y.offset)
                    }
                    // What is common to the two up to there: further along `s`
                    // first, so only one that is further along `u` is asked yet.
                    var common: [(Double, Double)] = []
                    for (_, (t, v)) in order {
                        if let c = common.last, v <= c.1 {
                            continue
                        }
                        let x = s.part(a, abs(a - t)), y = u.part(b, abs(b - v))
                        if goesAlong(x, y, unseen) && goesAlong(y, x, unseen) {
                            common.append((t, v))
                        }
                    }
                    found.removeAll { c in common.contains { off(c).0 <= $0.0 && off(c).1 <= $0.1 } }
                }
            }
            var kept: [(Double, Double)] = []
            for c in found {
                if let k = kept.last, !one, thin(k, c) {
                    kept.removeLast()
                } else {
                    kept.append(c)
                }
            }
            // Where the sides as given cross, in the order along `s`. Two that
            // lie on each other cross a thousand times by the rounding of their
            // numbers, so this is worked out once for the pair.
            let unsorted = kept.isEmpty ? [] : asGiven(runs[i], runs[j], cut)
            let crossed = inOrder(unsorted.map(\.0)).map { unsorted[$0] }
            for c in kept {
                // Where the two are nearly in line the sides as given can
                // cross far from here. The nearest that is thin from here is
                // meant: past a few that are not, none is.
                let few = 4
                let p = s.at(c.0)
                func far(_ d: (Double, Double)) -> Double { ptDist(p, s.at(d.0)) }
                let at = firstIndexPast(crossed) { $0.0 < c.0 }
                let before = crossed[..<at].reversed().prefix(few).first { thin(c, $0) }
                let after = crossed[at...].prefix(few).first { thin(c, $0) }
                let real = [before, after].compactMap { $0 }.min { far($0).totalOrder(far($1)) < 0 }
                let n = out.count
                for va in 0..<2 {
                    for vb in 0..<2 where !one && iv[va] == jv[vb] && thin((Double(va), Double(vb)), c) {
                        held.append((real != nil, NetStep(edge: i, along: va == 0), NetStep(edge: j, along: vb == 0), n))
                    }
                }
                let shownAt = real.map { d in (t: [d.0, d.1], p: onGiven(runs[i], d.0)) }
                out.append(NetCrossing(e: [i, j], t: [c.0, c.1], p: p, given: shownAt))
            }
        }
        if !held.isEmpty {
            let gone = Set(onlyTouching(runs, held))
            out = out.enumerated().filter { !gone.contains($0.offset) }.map(\.element)
        }
        return out
    }

    /// The place at `t` of a run, on the side whose line it is as it was given.
    private func onGiven(_ run: NetEdge, _ t: Double) -> Pt {
        let m = run.members[0]
        return given[m.given].side.at(m.t0 + (m.t1 - m.t0) * t)
    }

    /// Where the sides of two runs cross that were moved onto places, before
    /// they were moved: as places on the runs.
    private func asGiven(_ a: NetEdge, _ b: NetEdge, _ cut: Double) -> [(Double, Double)] {
        let m = a.members[0], o = b.members[0]
        func on(_ m: NetMember, _ t: Double) -> Double { (t - m.t0) / (m.t1 - m.t0) }
        return sideCrossings(given[m.given].side, given[o.given].side, cut)
            .map { (on(m, $0.0), on(o, $0.1)) }
            .filter { (0.0...1.0).contains($0.0) && (0.0...1.0).contains($0.1) }
    }

    /// Two outlines that meet in a place and cross near it: which of these
    /// crossings are none, because on the whole the two only touch there, or
    /// because it is in the place itself that they cross.
    private func onlyTouching(_ runs: [NetEdge], _ held: [Held]) -> [Int] {
        typealias Stand = (given: Int, t: Double, step: NetStep)
        // Each ring as it goes along the runs, and where a run stands in it.
        var byRing: [Pair: [Stand]] = [:]
        for (e, run) in runs.enumerated() {
            for m in run.members {
                let g = given[m.given]
                byRing[Pair(g.leaf, g.ring), default: []]
                    .append((m.given, fmin(m.t0, m.t1), NetStep(edge: e, along: m.way > 0)))
            }
        }
        let rings: [[Stand]] = byRing.keys.sorted().map { key in
            byRing[key]!.sorted { x, y in
                x.given < y.given || (x.given == y.given && x.t.totalOrder(y.t) < 0)
            }
        }
        // What comes after a step that leaves a place, looking back through it.
        func behind(_ out: NetStep) -> (ring: [Stand], k: Int, forward: Bool)? {
            for r in rings {
                if let k = r.firstIndex(where: { $0.step.edge == out.edge }) {
                    return (r, k, r[k].step.along == out.along)
                }
            }
            return nil
        }
        func from(_ s: NetStep) -> OutlineSide { s.along ? runs[s.edge].side : runs[s.edge].side.reversed() }
        func back(_ b: (ring: [Stand], k: Int, forward: Bool), _ n: Int) -> NetStep {
            let len = b.ring.count
            let i = b.forward ? (b.k + len * ((n + len - 1) / len) - n) % len : (b.k + n) % len
            let s = b.ring[i].step
            return b.forward ? NetStep(edge: s.edge, along: !s.along) : s
        }
        var gone: [Int] = []
        for (real, a, b, n) in held {
            guard let ra = behind(a), let rb = behind(b) else { continue }
            var other: (NetStep, NetStep)?
            for k in 1...max(ra.ring.count, rb.ring.count) {
                let x = back(ra, k), y = back(rb, k)
                if x.edge != y.edge {
                    other = (x, y)
                    break
                }
            }
            guard let (x, y) = other else { continue }
            let both = held.contains { ($0.a == x && $0.b == y) || ($0.a == y && $0.b == x) }
            let after = turnBetween(from(a), from(b), touch), before = turnBetween(from(x), from(y), touch)
            if both || !real || after * before < 0.0 {
                gone.append(n)
            }
        }
        return gone
    }

    /// The edges: the runs, cut at the crossings.
    private func cutRuns(_ runs: [NetEdge], _ found: [NetCrossing]) {
        var crossings = found
        keepOneOrder(&crossings, runs.count)
        let points = crossings.map(\.p)
        var sets = NumberSets(points.count)
        for (i, j) in nearPairs(points, oneCrossing) {
            sets.join(i, j)
        }
        // A crossing at an end of one of its runs is at that place.
        var place: [Int: Int] = [:]
        for (i, c) in crossings.enumerated() {
            let root = sets.of(i)
            for e in c.e {
                for v in [runs[e].v.0, runs[e].v.1] where ptDist(places[v], c.p) < 1e-6 && place[root] == nil {
                    place[root] = v
                }
            }
        }
        shown = places
        // On each run: the place on the moved one, that on the given one, and
        // the number of the place.
        typealias Cut = (t: Double, shown: Double, v: Int)
        var cuts: [[Cut]] = Array(repeating: [], count: runs.count)
        for (i, c) in crossings.enumerated() {
            let root = sets.of(i)
            let v: Int
            if let there = place[root] {
                v = there
            } else {
                places.append(points[root])
                shown.append(crossings[root].given?.p ?? points[root])
                v = places.count - 1
                place[root] = v
            }
            for k in 0..<2 {
                cuts[c.e[k]].append((c.t[k], c.given?.t[k] ?? c.t[k], v))
            }
        }
        for (run, unsorted) in zip(runs, cuts) {
            var stops: [Cut] = [(0.0, 0.0, run.v.0)]
            for c in unsorted.sorted(by: { $0.t.totalOrder($1.t) < 0 }) {
                let l = stops[stops.count - 1]
                if l.v != c.v || run.side.part(l.t, c.t).hull.size > 1e-3 {
                    stops.append(c)
                }
            }
            if stops.count > 1 {
                let l = stops[stops.count - 1]
                if l.v == run.v.1 && run.side.part(l.t, 1.0).hull.size <= 1e-3 {
                    stops.removeLast()
                }
            }
            stops.append((1.0, 1.0, run.v.1))
            // The places of the cuts on each side that runs here. The first is
            // the one whose line this is.
            let on: [[Double]] = run.members.enumerated().map { k, m in
                stops.enumerated().map { i, stop in
                    if i == 0 {
                        return m.t0
                    } else if i + 1 == stops.count {
                        return m.t1
                    } else if k == 0 {
                        return m.t0 + (m.t1 - m.t0) * stop.shown
                    }
                    let side = given[m.given].side.part(m.t0, m.t1)
                    return m.t0 + (m.t1 - m.t0) * samePlace(run.side, stop.shown, side, touch)
                }
            }
            var ways: [Int: Int] = [:]
            for m in run.members {
                ways[given[m.given].leaf, default: 0] += m.way
            }
            let inTurn = ways.sorted { $0.key < $1.key }.map { ($0.key, $0.value) }
            for (i, (w0, w1)) in zip(stops, stops.dropFirst()).enumerated() {
                let side = run.side.part(w0.t, w1.t).joined(to: places[w0.v], places[w1.v])
                let members = zip(run.members, on).map { m, on in NetMember(given: m.given, t0: on[i], t1: on[i + 1]) }
                edges.append(NetEdge(v: (w0.v, w1.v), side: side, members: members, ways: inTurn))
            }
        }
        joinEqualEdges()
    }

    /// Where several sides cross in nearly one point, short pieces of two of
    /// them can come to lie on each other between the same two places. They are
    /// one edge: neither has a left and a right without the other.
    private func joinEqualEdges() {
        var byEnds: [Pair: [Int]] = [:]
        var kept: [NetEdge] = []
        kept.reserveCapacity(edges.count)
        for e in edges {
            let (a, b) = e.v
            let key = Pair(min(a, b), max(a, b))
            func short(_ s: OutlineSide) -> Bool { s.hull.size < 1e-3 }
            func equal(_ o: NetEdge) -> Bool {
                a != b && ((o.side.isStraight && e.side.isStraight) || (short(o.side) && short(e.side)))
            }
            if let i = (byEnds[key] ?? []).first(where: { equal(kept[$0]) }) {
                let same = kept[i].v == e.v
                kept[i].members.append(contentsOf: e.members.map { same ? $0 : $0.reversed() })
                for (leaf, n) in e.ways {
                    let n = same ? n : -n
                    if let w = kept[i].ways.firstIndex(where: { $0.0 == leaf }) {
                        kept[i].ways[w].1 += n
                    } else {
                        kept[i].ways.append((leaf, n))
                    }
                }
            } else {
                byEnds[key, default: []].append(kept.count)
                kept.append(e)
            }
        }
        for i in kept.indices {
            kept[i].ways.removeAll { $0.1 == 0 }
        }
        edges = kept
    }

    /// For each edge, which operands cover its left and its right side.
    private func askBothSides(_ operands: Int) {
        let hulls = edges.map(\.side.hull)
        let across = Spans(hulls.map { ($0.x0, $0.x1) }), along = Spans(hulls.map { ($0.y0, $0.y1) })
        let answers: [([Bool], [Bool], Double)] = edges.indices.map { i in
            let e = edges[i]
            let (t, room) = clearest(i, hulls, across)
            let p = e.side.at(t), way = e.side.speed(t)
            let down = abs(way.1) < abs(way.0)
            var around = Array(repeating: 0, count: leaves.count)
            for j in down ? across.meeting(p.0, p.0) : along.meeting(p.1, p.1) {
                let b = hulls[j]
                let beyond = down ? b.y1 >= p.1 : b.x1 >= p.0
                if !beyond || edges[j].ways.isEmpty {
                    continue
                }
                let n = i == j ? ownRay(edges[j].side, t, p, down: down) : sideRay(edges[j].side, p, down: down)
                if n != 0 {
                    for (l, w) in edges[j].ways { around[l] += n * w }
                }
            }
            // `around` is asked just beyond the edge, on the ray. On the
            // other side the ray crosses the edge itself too.
            let own = down ? (way.0 < 0.0 ? 1 : -1) : (way.1 > 0.0 ? 1 : -1)
            let beyond = covered(around, operands)
            for (l, w) in e.ways { around[l] += own * w }
            let before = covered(around, operands)
            // Left of a way to the right is below on the screen's own
            // numbers (y grows), so where the ray downward goes.
            let beyondIsLeft = down ? way.0 > 0.0 : way.1 < 0.0
            return beyondIsLeft ? (beyond, before, room) : (before, beyond, room)
        }
        for (i, (left, right, room)) in answers.enumerated() {
            (edges[i].left, edges[i].right, edges[i].room) = (left, right, room)
        }
    }

    private func covered(_ around: [Int], _ operands: Int) -> [Bool] {
        var c = Array(repeating: false, count: operands)
        for (l, n) in zip(leaves, around) where ruleSaysInside(l.rule, n) {
            c[l.operand] = true
        }
        return c
    }

    /// A place on the edge that no other edge comes near to, or the one that
    /// has the most room.
    private func clearest(_ i: Int, _ hulls: [OutlineBox], _ across: Spans) -> (Double, Double) {
        let tries = [0.5, 0.3, 0.7, 0.15, 0.85, 0.4, 0.6, 0.05, 0.95, 0.22, 0.78, 0.01, 0.99, 0.35, 0.65]
        let side = edges[i].side
        let r = 1.5 * touch
        var best = (tries[0], -1.0)
        let long = side.hull.size
        // Where it is crowded many places are tried. Then all that comes near to
        // the side is looked up once.
        var close: [Int]?
        for (k, t) in tries.enumerated() {
            // In a cusp a side has no left and no right.
            let v = side.speed(t)
            if hypot(v.0, v.1) < 1e-2 * long {
                continue
            }
            let p = side.at(t)
            if k == 2 {
                let wide = hulls[i].grown(r)
                close = across.meeting(wide.x0, wide.x1).filter { $0 != i && wide.meets(hulls[$0]) }
            }
            let others = (close ?? across.meeting(p.0 - r, p.0 + r)).filter { $0 != i && hulls[$0].from(p) < r }
            let own = side.ownRoom(t, r)
            if own >= r && others.allSatisfy({ !edges[$0].side.isNear(p, r) }) {
                return (t, .infinity)
            }
            let room = others.reduce(own) { fmin($0, edges[$1].side.nearestOfAll(p).1) }
            if room > best.1 {
                best = (t, room)
            }
        }
        return best
    }

    /// Whether any point at all is covered so. Nil when the net is broken.
    func hasSome(_ keep: ([Bool]) -> Bool) -> Bool? {
        border(keep).map { !$0.isEmpty }
    }

    /// All sets of operands that cover some point together.
    func covers() -> [[Bool]] {
        func before(_ x: [Bool], _ y: [Bool]) -> Bool {
            x.lexicographicallyPrecedes(y) { !$0 && $1 }
        }
        var sets: [[Bool]] = []
        for s in edges.flatMap({ [$0.left, $0.right] }).sorted(by: before) where s.contains(true) && sets.last != s {
            sets.append(s)
        }
        return sets
    }

    /// The edges on the border of what `keep` says, with the inside on the left.
    private func steps(_ keep: ([Bool]) -> Bool) -> [NetStep] {
        edges.enumerated().compactMap { edge, e in
            switch (keep(e.left), keep(e.right)) {
            case (true, false): return NetStep(edge: edge, along: true)
            case (false, true): return NetStep(edge: edge, along: false)
            default: return nil
            }
        }
    }

    private func ends(_ s: NetStep) -> (Int, Int) {
        let (a, b) = edges[s.edge].v
        return s.along ? (a, b) : (b, a)
    }

    private func side(_ s: NetStep) -> OutlineSide {
        let side = edges[s.edge].side
        return s.along ? side : side.reversed()
    }

    /// The steps, if they make closed ways: as many must come to every place
    /// as leave it.
    private func border(_ keep: ([Bool]) -> Bool) -> [NetStep]? {
        let steps = self.steps(keep)
        var over = Array(repeating: 0, count: places.count)
        for s in steps {
            let (a, b) = ends(s)
            over[a] += 1
            over[b] -= 1
        }
        if over.allSatisfy({ $0 == 0 }) {
            return steps
        }
        return mend ? mended(steps, over) : nil
    }

    /// The steps with their gaps closed over edges whose two sides could not
    /// be told surely, on the ways that change the least area. `over` says how
    /// many more steps leave a place than come to it. Nil when there is no
    /// such way.
    private func mended(_ steps: [NetStep], _ tooMany: [Int]) -> [NetStep]? {
        var over = tooMany
        var way = Array(repeating: 0, count: edges.count)
        for s in steps {
            way[s.edge] = s.along ? 1 : -1
        }
        let sure = 1.5 * fmax(touch, touching)
        let costs: [Double?] = edges.map { e in
            let size = e.side.hull.size
            return e.room < sure || size < sure ? size * fmin(e.room, sure) + 1e-12 : nil
        }
        var at: [[Int]] = Array(repeating: [], count: over.count)
        for (i, e) in edges.enumerated() where costs[i] != nil {
            at[e.v.0].append(i)
            at[e.v.1].append(i)
        }
        while let from = over.firstIndex(where: { $0 < 0 }) {
            // The cheapest way from here to a place that more steps leave. No
            // cost is below 0 or no number, so its bits stand in its own order.
            var best: [(Double, NetStep?)] = Array(repeating: (.infinity, nil), count: over.count)
            best[from].0 = 0.0
            var next = LeastFirst()
            next.push(0, from)
            var to: Int
            while true {
                guard let (bits, a) = next.pop() else { return nil }
                if bits != best[a].0.bitPattern {
                    continue
                }
                if over[a] > 0 {
                    to = a
                    break
                }
                for edge in at[a] {
                    let s = NetStep(edge: edge, along: edges[edge].v.0 == a)
                    let b = ends(s).1
                    let cost = best[a].0 + (costs[edge] ?? .infinity)
                    if way[edge] != (s.along ? 1 : -1) && cost < best[b].0 {
                        best[b] = (cost, s)
                        next.push(cost.bitPattern, b)
                    }
                }
            }
            over[to] -= 1
            while let s = best[to].1 {
                way[s.edge] += s.along ? 1 : -1
                to = ends(s).0
            }
            over[from] += 1
        }
        return way.indices.filter { way[$0] != 0 }.map { NetStep(edge: $0, along: way[$0] > 0) }
    }

    /// The region of the points for whose covering operands `keep` says yes.
    /// Nil when the net does not hold together there.
    func region(_ keep: ([Bool]) -> Bool, _ whose: WhoseAnchors) -> ResultRegion? {
        guard var steps = border(keep) else { return nil }
        // Pieces first, then holes and gaps, into which no circle fits.
        for inner in [true, false] {
            var gone: [NetStep] = []
            for l in loops(steps, { pairWedges($0, inner) }) {
                let sides = l.map(side)
                let area = outlineRingArea(sides)
                if (area > 0.0) == inner && isThin(sides, area) {
                    gone.append(contentsOf: l)
                }
            }
            steps.removeAll { gone.contains($0) }
        }
        let straight = steps.allSatisfy { edges[$0.edge].side.isStraight }
        let loops = (straight ? chained(steps) : nil) ?? self.loops(steps, pairBest)
        return ResultRegion(rings: loops.map { ring($0, whose) })
    }

    /// The steps as closed loops. `pair` is asked where more than two meet:
    /// it gets them in their order around the place and says which step that
    /// arrives goes on with which that leaves.
    private func loops(_ steps: [NetStep], _ pair: ([NetTurn]) -> [(Int, Int)]) -> [[NetStep]] {
        var at: [Int: [(Int, Bool)]] = [:]
        for (i, s) in steps.enumerated() {
            let (a, b) = ends(s)
            at[a, default: []].append((i, true))
            at[b, default: []].append((i, false))
        }
        var next: [Int?] = Array(repeating: nil, count: steps.count)
        for key in at.keys.sorted() {
            let meet = at[key]!
            if meet.count == 2 {
                let (i, o) = meet[0].1 ? (meet[1].0, meet[0].0) : (meet[0].0, meet[1].0)
                next[i] = o
                continue
            }
            let around = self.around(steps, meet)
            var free = Array(around.indices)
            for (i, o) in pair(around) {
                next[around[i].step] = around[o].step
                free.removeAll { $0 == i || $0 == o }
            }
            // What the order around the place left over goes as it comes.
            while let k = free.firstIndex(where: { !around[$0].leaves }) {
                let i = free.remove(at: k)
                guard let o = free.firstIndex(where: { around[$0].leaves }) else { break }
                next[around[i].step] = around[free.remove(at: o)].step
            }
        }
        var used = Array(repeating: false, count: steps.count)
        var out: [[NetStep]] = []
        for i in steps.indices {
            var l: [NetStep] = []
            var k: Int? = i
            while let here = k, !used[here] {
                used[here] = true
                l.append(steps[here])
                k = next[here]
            }
            if !l.isEmpty {
                out.append(l)
            }
        }
        return out
    }

    /// The rings of straight sides alone, as the polygon arithmetic chains them
    /// (BOOLEAN.md, *The arithmetic on polygons*, 5 and 6): each begins at its
    /// leftmost point and goes clockwise as a rule. Nil when two of them
    /// would cross in a place where they meet.
    private func chained(_ steps: [NetStep]) -> [[NetStep]]? {
        struct End {
            var step: Int
            var place: Int
            var left: Bool
            var slope: Double
            var p: Pt
        }
        // Brought home, equal numbers may differ in their last digits.
        func round(_ x: Double) -> Double { (x * 1e9).rounded() / 1e9 }
        func point(_ v: Int) -> Pt {
            guard let home else { return places[v] }
            let p = home.applyPoint(places[v].0, places[v].1)
            return (round(p.0), round(p.1))
        }
        var ends: [End] = []
        ends.reserveCapacity(2 * steps.count)
        for (step, s) in steps.enumerated() {
            let (a, b) = edges[s.edge].v
            let p = point(a), q = point(b)
            let (l, r) = p <= q ? (a, b) : (b, a)
            let (pl, pr) = p <= q ? (p, q) : (q, p)
            let d = ptSub(pr, pl)
            let slope = d.0 == 0.0 ? .infinity : d.1 / d.0
            ends.append(End(step: step, place: l, left: true, slope: slope, p: pl))
            ends.append(End(step: step, place: r, left: false, slope: slope, p: pr))
        }
        ends.sort { x, y in
            var o = x.p.0.totalOrder(y.p.0)
            if o == 0 { o = x.p.1.totalOrder(y.p.1) }
            if o != 0 { return o < 0 }
            if x.left != y.left { return !x.left }
            o = x.slope.totalOrder(y.slope)
            return o < 0 || (o == 0 && x.step < y.step)
        }
        var at: [Int: [Int]] = [:]
        // Of each step its right end, then its left one.
        var other = Array(repeating: [-1, -1], count: steps.count)
        for (i, e) in ends.enumerated() {
            at[e.place, default: []].append(i)
            other[e.step][e.left ? 1 : 0] = i
        }
        var used = Array(repeating: false, count: ends.count)
        var out: [[NetStep]] = []
        for start in ends.indices where !used[start] {
            var ring: [NetStep] = []
            var i = start
            while true {
                let step = ends[i].step, to = other[step][ends[i].left ? 0 : 1]
                (used[i], used[to]) = (true, true)
                let edge = steps[step].edge
                ring.append(NetStep(edge: edge, along: edges[edge].v.0 == ends[i].place))
                let there = at[ends[to].place]!
                guard let j = there.first(where: { $0 > to && !used[$0] })
                    ?? there.last(where: { $0 < to && !used[$0] }) else { break }
                i = j
            }
            withoutRepeats(ring, &out)
        }
        return noneCross(out) ? out : nil
    }

    /// A ring that comes to a place twice is two: the part between goes first.
    private func withoutRepeats(_ whole: [NetStep], _ out: inout [[NetStep]]) {
        var ring = whole
        while true {
            var seen: [Int: Int] = [:]
            var twice: (Int, Int)?
            for (j, s) in ring.enumerated() {
                if let i = seen.updateValue(j, forKey: ends(s).0) {
                    twice = (i, j)
                    break
                }
            }
            guard let (i, j) = twice else { break }
            let part = Array(ring[i..<j])
            ring.removeSubrange(i..<j)
            withoutRepeats(part, &out)
        }
        out.append(ring)
    }

    /// Whether rings that meet in a place only touch there.
    private func noneCross(_ rings: [[NetStep]]) -> Bool {
        var at: [Int: [(Double, Double)]] = [:]
        for ring in rings {
            for (i, s) in ring.enumerated() {
                let v = ends(s).0
                let p = places[v]
                func angle(_ q: Pt) -> Double { atan2(q.1 - p.1, q.0 - p.0) }
                let a = angle(side(ring[(i + ring.count - 1) % ring.count]).a), b = angle(side(s).b)
                at[v, default: []].append((fmin(a, b), fmax(a, b)))
            }
        }
        return at.values.allSatisfy { w in
            func apart(_ x: (Double, Double), _ y: (Double, Double)) -> Bool {
                func within(_ t: Double) -> Bool { x.0 < t && t < x.1 }
                return within(y.0) == within(y.1)
            }
            return w.indices.allSatisfy { i in ((i + 1)..<w.count).allSatisfy { apart(w[i], w[$0]) } }
        }
    }

    /// What meets in a place, in the order around it.
    private func around(_ steps: [NetStep], _ meet: [(Int, Bool)]) -> [NetTurn] {
        var turns: [NetTurn] = meet.map { step, leaves in
            let side = self.side(steps[step])
            let members = self.members(steps[step])
            return NetTurn(step: step, leaves: leaves, out: leaves ? side : side.reversed(),
                           members: leaves ? members : members.map { $0.reversed() }, angle: 0.0)
        }
        let r = 0.9 * turns.reduce(Double.infinity) { fmin($0, reach($1.out)) }
        for i in turns.indices {
            let out = turns[i].out
            let d = ptSub(out.at(out.leaves(out.a, r) ?? 1.0), out.a)
            turns[i].angle = atan2(d.1, d.0)
        }
        turns.sort { x, y in
            let o = x.angle.totalOrder(y.angle)
            return o < 0 || (o == 0 && x.step < y.step)
        }
        // Two that still touch there are asked again further on.
        let n = turns.count
        for i in 0..<n {
            let j = (i + 1) % n
            var gap = (turns[j].angle - turns[i].angle).truncatingRemainder(dividingBy: 2.0 * Double.pi)
            if gap < 0.0 { gap += 2.0 * Double.pi }
            if gap * r < 1.5 * touch && turnBetween(turns[j].out, turns[i].out, touch) < 0.0 {
                turns.swapAt(i, j)
            }
        }
        return turns
    }

    /// The members of an edge in the way of the step.
    private func members(_ s: NetStep) -> [NetMember] {
        let m = edges[s.edge].members
        return s.along ? m : m.map { $0.reversed() }
    }

    /// Which goes on with which, so that no two ways cross: a side goes on as
    /// itself where it can, else an outline as itself.
    private func pairBest(_ around: [NetTurn]) -> [(Int, Int)] {
        let n = around.count
        if n > 24 {
            return pairWedges(around, true)
        }
        func value(_ i: Int, _ j: Int) -> Int? {
            let x = around[i], y = around[j]
            if x.leaves == y.leaves {
                return nil
            }
            let (a, l) = x.leaves ? (y, x) : (x, y)
            if a.members.contains(where: { m in l.members.contains { m.reversed().goesOn($0) } }) {
                return 40
            }
            let ring = a.members.contains { back in
                let m = back.reversed()
                let next = m.way > 0 ? given[m.given].next : given[m.given].prev
                return m.ends && l.members.contains { $0.given == next && $0.way == m.way && ($0.t0 == 0.0 || $0.t0 == 1.0) }
            }
            return ring ? 20 : (isWedge(around, i, j) ? 1 : 0)
        }
        // best[i][j]: the best pairing of those from i to before j.
        var best: [[(Int, Int)?]] = Array(repeating: Array(repeating: nil, count: n + 1), count: n + 1)
        for i in 0...n { best[i][i] = (0, 0) }
        for len in stride(from: 2, through: n, by: 2) {
            for i in 0...(n - len) {
                let j = i + len
                for k in stride(from: i + 1, to: j, by: 2) {
                    guard let v = value(i, k), let (a, _) = best[i + 1][k], let (b, _) = best[k + 1][j] else { continue }
                    if best[i][j].map({ v + a + b > $0.0 }) ?? true {
                        best[i][j] = (v + a + b, k)
                    }
                }
            }
        }
        var out: [(Int, Int)] = []
        var open = [(0, n)]
        while let (i, j) = open.popLast() {
            if i >= j {
                continue
            }
            guard let (_, k) = best[i][j] else { return pairWedges(around, true) }
            out.append(around[i].leaves ? (k, i) : (i, k))
            open.append((i + 1, k))
            open.append((k + 1, j))
        }
        return out
    }

    /// Whether no circle of the diameter of touching fits into the loop. The
    /// inside is on the left where the area is above 0.
    private func isThin(_ sides: [OutlineSide], _ area: Double) -> Bool {
        let half = 0.5 * touch
        let round = sumOf(sides.map { s in
            let n = s.isStraight ? 1 : 8
            return sumOf((0..<n).map { ptDist(s.at(Double($0) / Double(n)), s.at(Double($0 + 1) / Double(n))) })
        })
        // Every point inside is nearer to the border than the largest circle's
        // radius, so the area is at most this radius along the whole border.
        if abs(area) > 1.1 * half * round {
            return false
        }
        let boxes = sides.map(\.hull)
        let r = 0.95 * half
        return !sides.contains { s in
            let n = saturatingInt((s.hull.size / (2.0 * touch)).held(32.0, 400.0))
            return (0...n).contains { i in
                let t = Double(i) / Double(n)
                let way = s.speed(t)
                let l = hypot(way.0, way.1)
                if l == 0.0 {
                    return false
                }
                let k = copysign(r, area) / l
                let c = ptAdd(s.at(t), (-way.1 * k, way.0 * k))
                return zip(sides, boxes).allSatisfy { o, b in b.from(c) >= 0.99 * r || !o.isNear(c, 0.99 * r) }
                    && sides.reduce(0) { $0 + sideRay($1, c, down: false) } != 0
            }
        }
    }

    /// One ring of a result: which places on it are anchors, and the sides
    /// between them.
    private func ring(_ steps: [NetStep], _ whose: WhoseAnchors) -> [ResultSide] {
        let n = steps.count
        let members = steps.map(self.members)
        // Whether there is an anchor after step i.
        let stays: [Bool] = (0..<n).map { i in
            let a = members[i], b = members[(i + 1) % n]
            func own(_ m: NetMember) -> Bool {
                switch whose {
                case .all: return true
                case .one(let o): return operand(m) == o
                }
            }
            let someOwn = a.contains(where: own) || b.contains(where: own)
            func counts(_ m: NetMember) -> Bool { !someOwn || own(m) }
            let ends = a.contains { counts($0) && $0.ends } || b.contains { counts($0) && $0.reversed().ends }
            return ends || !a.contains { m in counts(m) && b.contains { m.goesOn($0) } }
        }
        // A ring begins where it began, if that is an anchor.
        let first = stays[n - 1] ? 0 : (stays.firstIndex(of: true).map { ($0 + 1) % n } ?? 0)
        var out: [ResultSide] = []
        // The sides that ran along everything since the last anchor.
        var run: [NetMember] = []
        var begin = 0
        for k in 0..<n {
            let i = (first + k) % n
            if k == 0 || stays[(i + n - 1) % n] {
                (run, begin) = (members[i], i)
            } else {
                let on: [NetMember] = run.compactMap { m in
                    members[i].first { m.goesOn($0) }.map { NetMember(given: m.given, t0: m.t0, t1: $0.t1) }
                }
                if on.isEmpty {
                    out.append(resultSide(run, steps[begin], steps[(i + n - 1) % n]))
                    (run, begin) = (members[i], i)
                } else {
                    run = on
                }
            }
            if stays[i] || k + 1 == n {
                out.append(resultSide(run, steps[begin], steps[i]))
                run = []
            }
        }
        return withOwnNumbers(out)
    }

    private func resultSide(_ unsorted: [NetMember], _ first: NetStep, _ last: NetStep) -> ResultSide {
        let run = unsorted.sorted { $0.given < $1.given }
        let m = run[0]
        let a = shown[ends(first).0], b = shown[ends(last).1]
        return ResultSide(side: given[m.given].side.part(m.t0, m.t1).joined(to: a, b), sources: run.map(source))
    }

    /// A ring neither cut nor joined to another has the numbers it had.
    private func withOwnNumbers(_ cut: [ResultSide]) -> [ResultSide] {
        var ring = cut
        func isOf(_ g: GivenSide, _ leaf: (Int, Int)) -> Bool {
            let l = leaves[g.leaf]
            return (l.operand, l.leaf) == leaf
        }
        for leaf in (ring.first?.sources ?? []).map({ ($0.operand, $0.leaf) }) {
            func of(_ s: SideSource) -> Bool { (s.operand, s.leaf) == leaf }
            let whole = wholeRing(ring, of: of) { r in
                given.filter { isOf($0, leaf) && $0.ring == r }.map(\.index)
            }
            if whole == nil {
                continue
            }
            for i in ring.indices {
                guard let s = ring[i].sources.first(where: of) else { continue }
                let own = given.first { isOf($0, leaf) && $0.ring == s.ring && $0.index == s.index }
                if let g = own {
                    ring[i].side = s.t0 < s.t1 ? g.side : g.side.reversed()
                }
            }
            break
        }
        return ring
    }
}

/// The rays of an edge from a place on itself, without that place.
private func ownRay(_ side: OutlineSide, _ t: Double, _ p: Pt, down: Bool) -> Int {
    if side.isStraight {
        return 0
    }
    // The part around the place that goes one way crosses the ray only there.
    let turns = side.turns(down ? 0 : 1)
    let lo = turns.filter { $0 <= t }.reduce(0.0, fmax)
    let hi = turns.filter { $0 > t }.reduce(1.0, fmin)
    var n = 0
    if lo > 0.0 {
        n += sideRay(side.part(0.0, lo), p, down: down)
    }
    if hi < 1.0 {
        n += sideRay(side.part(hi, 1.0), p, down: down)
    }
    return n
}

/// One of the edges that meet in a place, looked at from there.
private struct NetTurn {
    var step: Int
    var leaves: Bool
    var out: OutlineSide
    var members: [NetMember]
    var angle: Double
}

/// Whether the inside lies between these two, side by side around the place.
private func isWedge(_ around: [NetTurn], _ i: Int, _ j: Int) -> Bool {
    let (l, a) = around[i].leaves ? (i, j) : (j, i)
    return a == (l + 1) % around.count
}

/// Pairs that hold the inside between them (`inner`), or the outside.
private func pairWedges(_ around: [NetTurn], _ inner: Bool) -> [(Int, Int)] {
    let n = around.count
    return (0..<n).compactMap { i in
        let o = inner ? (i + n - 1) % n : (i + 1) % n
        return !around[i].leaves && around[o].leaves ? (i, o) : nil
    }
}
