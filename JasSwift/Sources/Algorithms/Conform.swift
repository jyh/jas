// Conforming: make rings that already sit on one grid meet only at
// shared vertices. The Swift half of jas_dioxus/src/algorithms/conform.rs;
// the reference is jas/algorithms/conform.py.
//
// Why: snap-rounding moves every vertex to a grid point, which bends
// every edge that is not level or upright by up to half a cell. Two edges
// drawn on one slanted line therefore stop being collinear, and they
// cross, or nearly touch, at angles and gaps finer than any fixed
// tolerance can sort out. Until 2026-12-16 the boolean sweep tried to: it
// split such pairs as it met them, and three strips on one turned base
// line sent it into splits that made more splits without end.
//
// What: `conform` is the second half of snap rounding. Every vertex and
// every crossing owns the grid cell it rounds to, and an edge that passes
// through an owned cell is routed through that cell's centre. Afterwards
// two edges either share no interior point or are the SAME edge, so what
// follows compares vertices for equality and needs no tolerance. No edge
// moves by more than a cell's half-diagonal.
//
// Why that is exact, and why it holds: cells are integers; an index is
// below 2^30 because the grid is at least 1e-9 of the diagonal, so a cross
// product stays below 2^62. Cells are half-open, lower and left sides in,
// so every point of the plane is in exactly one. A crossing is therefore in
// one cell; that cell becomes owned; both edges pass through it, so both
// are routed to its centre and share that vertex. When a round changes
// nothing, no two edges cross. (With open cells an edge can run exactly
// through a cell's corner and still cross there; with closed ones two
// diagonals through one corner route each other without end.)

/// A grid cell, by its integer index from the set's lower-left corner.
struct ConformCell: Hashable, Comparable {
    var x: Int
    var y: Int
    static func < (a: ConformCell, b: ConformCell) -> Bool {
        a.x != b.x ? a.x < b.x : a.y < b.y
    }
}

/// The largest index a point can have: 1 / SNAP_RATIO, rounded up to a
/// power of two. A point further out (or not a number) is clamped, so no
/// input can overflow the predicates.
private let maxIndex = 1 << 30

/// Routing can bend an edge into a new crossing, which owns a cell, and so
/// on. Each round only adds cells. Plain shapes settle in two to four, and
/// the worst tangle tried, 18 points within two cells of one slanted line,
/// took nine. The bound is here so that this loop, too, is seen to end.
private let maxRounds = 16

/// Conform `sets` to each other. Every vertex must already be a multiple
/// of `spacing` (see `snapRound`). Rings that collapse to fewer than three
/// vertices are dropped; order and starting vertex are kept.
func conform(_ sets: [BoolPolygonSet], spacing: Double) -> [BoolPolygonSet] {
    var lowX = Double.infinity
    var lowY = Double.infinity
    for set in sets {
        for ring in set {
            for (x, y) in ring {
                if x < lowX { lowX = x }
                if y < lowY { lowY = y }
            }
        }
    }
    func index(_ v: Double, _ from: Double) -> Int {
        let i = ((v - from) / spacing).rounded()
        if !(i > 0) { return 0 }  // not a number lands here too
        return i >= Double(maxIndex) ? maxIndex : Int(i)
    }
    var cells: [[[ConformCell]]] = sets.map { set in
        set.map { ring in ring.map { ConformCell(x: index($0.0, lowX), y: index($0.1, lowY)) } }
    }

    var owned = Set(cells.joined().joined()).sorted()
    for _ in 0..<maxRounds {
        let routed = cells.map { set in
            set.map { conformRoute($0, owned) }.filter { $0.count >= 3 }
        }
        let found = conformCrossings(routed, owned)
        let settled = found.isEmpty && routed == cells
        cells = routed
        if settled { break }
        owned = (owned + found).sorted()
    }

    return cells.map { set in
        set.map { ring in
            ring.map { (lowX + Double($0.x) * spacing, lowY + Double($0.y) * spacing) }
        }
    }
}

/// Does the edge a-b pass through the unit cell centred on `c`, its lower
/// and left sides included? Between the ends on both axes, and either closer
/// to the line than the cell's reach across it, or exactly at that reach
/// with the line through the lower-left corner.
private func passesThrough(_ a: ConformCell, _ b: ConformCell, _ c: ConformCell) -> Bool {
    if c.x < min(a.x, b.x) || c.x > max(a.x, b.x) || c.y < min(a.y, b.y) || c.y > max(a.y, b.y) {
        return false
    }
    let dx = b.x - a.x
    let dy = b.y - a.y
    let off = 2 * (dx * (c.y - a.y) - dy * (c.x - a.x))
    let reach = abs(dx) + abs(dy)
    return abs(off) < reach || (abs(off) == reach && off == dx - dy)
}

/// The first position in sorted `cells` whose x is at least `x`.
private func firstAt(_ cells: [ConformCell], x: Int) -> Int {
    var lo = 0
    var hi = cells.count
    while lo < hi {
        let mid = (lo + hi) / 2
        if cells[mid].x < x { lo = mid + 1 } else { hi = mid }
    }
    return lo
}

/// `ring` with every edge routed through the owned cells it passes.
/// `owned` is sorted. Consecutive repeats are dropped, the wrap included.
func conformRoute(_ ring: [ConformCell], _ owned: [ConformCell]) -> [ConformCell] {
    var out: [ConformCell] = []
    out.reserveCapacity(ring.count)
    for i in ring.indices {
        let a = ring[i]
        let b = ring[(i + 1) % ring.count]
        let from = firstAt(owned, x: min(a.x, b.x))
        let to = firstAt(owned, x: max(a.x, b.x) + 1)
        var on: [ConformCell] = []
        for c in owned[from..<to] where c != a && c != b && passesThrough(a, b, c) {
            on.append(c)
        }
        if on.count > 1 {
            func along(_ c: ConformCell) -> Int {
                (c.x - a.x) * (b.x - a.x) + (c.y - a.y) * (b.y - a.y)
            }
            on.sort { p, q in
                let (u, v) = (along(p), along(q))
                return u != v ? u < v : p < q
            }
        }
        if out.last != a { out.append(a) }
        for c in on where out.last != c { out.append(c) }
    }
    while out.count > 1 && out.first == out.last { out.removeLast() }
    return out
}

/// The cells, not yet owned, where two edges cross.
func conformCrossings(_ sets: [[[ConformCell]]], _ owned: [ConformCell]) -> [ConformCell] {
    struct Edge: Hashable {
        let a: ConformCell
        let b: ConformCell
    }
    var unique = Set<Edge>()
    for set in sets {
        for ring in set {
            for i in ring.indices {
                let p = ring[i]
                let q = ring[(i + 1) % ring.count]
                unique.insert(p < q ? Edge(a: p, b: q) : Edge(a: q, b: p))
            }
        }
    }
    let edges = unique.sorted { $0.a != $1.a ? $0.a < $1.a : $0.b < $1.b }
    let known = Set(owned)
    var found = Set<ConformCell>()
    for i in edges.indices {
        let (a, b) = (edges[i].a, edges[i].b)
        for j in edges.index(after: i)..<edges.endIndex {
            let (c, d) = (edges[j].a, edges[j].b)
            if c.x > b.x { break }  // sorted by left end: no later edge reaches back
            if min(c.y, d.y) > max(a.y, b.y) || max(c.y, d.y) < min(a.y, b.y) { continue }
            if let p = conformCrossing(a, b, c, d), !known.contains(p) {
                found.insert(p)
            }
        }
    }
    return found.sorted()
}

/// The cell holding the point where a-b meets c-d, ends included. Parallel
/// edges have none: where they overlap, each other's ends are owned cells
/// already. The rounding is half up and in integers, so that it names the
/// cell the point is in, never its neighbour.
private func conformCrossing(
    _ a: ConformCell, _ b: ConformCell, _ c: ConformCell, _ d: ConformCell
) -> ConformCell? {
    let (ux, uy) = (b.x - a.x, b.y - a.y)
    let (vx, vy) = (d.x - c.x, d.y - c.y)
    let (wx, wy) = (c.x - a.x, c.y - a.y)
    let sign = (ux * vy - uy * vx).signum()
    let den = (ux * vy - uy * vx) * sign
    let s = (wx * vy - wy * vx) * sign
    let t = (wx * uy - wy * ux) * sign
    if den == 0 || s < 0 || s > den || t < 0 || t > den { return nil }
    return ConformCell(x: a.x + halfUp(s, of: den, times: ux), y: a.y + halfUp(s, of: den, times: uy))
}

/// s * u / den to the nearest integer, halves up, for 0 <= s <= den. The
/// product needs more than 64 bits; the quotient is never above |u|.
private func halfUp(_ s: Int, of den: Int, times u: Int) -> Int {
    let (q, r) = den.dividingFullWidth(s.multipliedFullWidth(by: abs(u)))
    if u >= 0 { return 2 * r >= den ? q + 1 : q }
    return 2 * r > den ? -q - 1 : -q
}
