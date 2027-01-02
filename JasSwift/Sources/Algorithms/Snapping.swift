import Foundation

// Smart Snapping, the geometry: of the lines and points around, which one what
// moves catches on, and what is drawn to show it (specification/SNAPPING.md).
// Twin of jas_dioxus `algorithms/snapping.rs`; the corpus both read is
// test_fixtures/snapping/catch.json. All is in points of the page.

/// Nearer than this two distances are the same.
private let same = 1e-9
/// Nearer than this something lies on a line, or on a way.
private let on = 1e-6

/// Left, top, right, bottom.
struct SnapEdges: Equatable {
    var l: Double, t: Double, r: Double, b: Double

    init(_ l: Double, _ t: Double, _ r: Double, _ b: Double) { (self.l, self.t, self.r, self.b) = (l, t, r, b) }
}

/// An upright or a level line that a thing gives: where it stands, from where to
/// where the thing reaches along it, and whether it goes through its middle.
struct CatchLine: Equatable {
    let at: Double, from: Double, to: Double, middle: Bool
}

/// What can be caught on: upright lines, level ones, and points, the undermost
/// first.
struct SnapAround {
    var upright: [CatchLine] = []
    var level: [CatchLine] = []
    var points: [BoxPoint] = []

    /// The six lines of the thing with this box.
    mutating func add(_ e: SnapEdges) {
        for (at, middle) in [(e.l, false), (mid(e.l, e.r), true), (e.r, false)] {
            upright.append(CatchLine(at: at, from: e.t, to: e.b, middle: middle))
        }
        for (at, middle) in [(e.t, false), (mid(e.t, e.b), true), (e.b, false)] {
            level.append(CatchLine(at: at, from: e.l, to: e.r, middle: middle))
        }
    }
}

/// The middle; of an edge with itself that edge, exactly.
private func mid(_ a: Double, _ b: Double) -> Double { a + (b - a) / 2 }

/// What moves, where it would be without catching.
enum SnapMoved {
    case point(BoxPoint)
    case box(SnapEdges)

    fileprivate var across: [(at: Double, middle: Bool)] {
        switch self {
        case .point(let p): return [(p.x, false)]
        case .box(let e): return [(e.l, false), (mid(e.l, e.r), true), (e.r, false)]
        }
    }

    fileprivate var down: [(at: Double, middle: Bool)] {
        switch self {
        case .point(let p): return [(p.y, false)]
        case .box(let e): return [(e.t, false), (mid(e.t, e.b), true), (e.b, false)]
        }
    }

    /// The same after a step.
    func moved(by d: BoxPoint) -> SnapMoved {
        switch self {
        case .point(let p): return .point((p.x + d.x, p.y + d.y))
        case .box(let e): return .box(SnapEdges(e.l + d.x, e.t + d.y, e.r + d.x, e.b + d.y))
        }
    }
}

/// How far what moves has to go on to lie on what it caught. `to` is the place
/// itself for a point, whose numbers are then exactly those of the line or of the
/// other point.
struct SnapCaught {
    let by: BoxPoint
    let to: BoxPoint?
}

private typealias SnapKey = (far: Double, middles: Int, at: Double)

/// One that is nearer, or as near with fewer middles, or as near and before it.
private func better(_ a: SnapKey, _ b: SnapKey) -> Bool {
    if abs(a.far - b.far) > same { return a.far < b.far }
    return a.middles != b.middles ? a.middles < b.middles : a.at < b.at
}

/// Of all pairs of one of `places` and a line, the nearest: how far, and the line.
/// `stretch`: a step across the lines is so much of the way.
private func nearest(
    _ places: [(at: Double, middle: Bool)], _ lines: [CatchLine], stretch: Double, reach: Double, may: (Double) -> Bool
) -> (far: Double, by: Double, at: Double)? {
    var best: (key: SnapKey, by: Double)?
    for place in places {
        for line in lines {
            let by = line.at - place.at
            let key: SnapKey = (abs(by) * stretch, (place.middle ? 1 : 0) + (line.middle ? 1 : 0), line.at)
            if key.far <= reach + same, may(by), best.map({ better(key, $0.key) }) ?? true { best = (key, by) }
        }
    }
    return best.map { ($0.key.far, $0.by, $0.key.at) }
}

/// What `moved` catches on within `reach`; nil when nothing is so near. With
/// `way`, which leads from a fixed point to where it is now, it stays on that way
/// and never goes back to the fixed point or past it.
func snapCatch(_ around: SnapAround, _ moved: SnapMoved, way: BoxPoint?, reach: Double) -> SnapCaught? {
    var point: BoxPoint?
    if case .point(let p) = moved {
        point = p
        var best: (far: Double, at: BoxPoint)?
        for q in around.points {
            let (dx, dy) = (q.x - p.x, q.y - p.y)
            let far = hypot(dx, dy)
            let onTheWay = way.map { a in
                let long = hypot(a.x, a.y)
                return long > same && abs(dx * a.y - dy * a.x) / long <= on && (a.x + dx) * a.x + (a.y + dy) * a.y > same
            } ?? true
            if far <= reach + same, onTheWay, best.map({ far <= $0.far + same }) ?? true { best = (far, q) }
        }
        if let q = best?.at { return SnapCaught(by: (q.x - p.x, q.y - p.y), to: q) }
    }
    guard let a = way else {
        let x = nearest(moved.across, around.upright, stretch: 1, reach: reach) { _ in true }
        let y = nearest(moved.down, around.level, stretch: 1, reach: reach) { _ in true }
        if x == nil && y == nil { return nil }
        return SnapCaught(by: (x?.by ?? 0, y?.by ?? 0), to: point.map { (x?.at ?? $0.x, y?.at ?? $0.y) })
    }
    let long = hypot(a.x, a.y)
    if long <= same { return nil }
    // Not back past the start: what is left of the way stays above nothing.
    let forward = { (dx: Double, dy: Double) in (a.x + dx) * a.x + (a.y + dy) * a.y > same }
    let x = abs(a.x) > on * long
        ? nearest(moved.across, around.upright, stretch: long / abs(a.x), reach: reach) { forward($0, $0 * a.y / a.x) } : nil
    let y = abs(a.y) > on * long
        ? nearest(moved.down, around.level, stretch: long / abs(a.y), reach: reach) { forward($0 * a.x / a.y, $0) } : nil
    if let y, x.map({ y.far < $0.far - same }) ?? true {
        let by: BoxPoint = (y.by * a.x / a.y, y.by)
        return SnapCaught(by: by, to: point.map { ($0.x + by.x, y.at) })
    }
    guard let x else { return nil }
    let by: BoxPoint = (x.by, x.by * a.y / a.x)
    return SnapCaught(by: by, to: point.map { (x.at, $0.y + by.y) })
}

/// What shows that it caught, on the page.
enum SnapMark {
    case line(BoxPoint, BoxPoint)
    case cross(BoxPoint)
}

/// The marks for `moved` where it lies after catching: a line for each upright
/// and each level one that an edge or a middle of it lies on, through all that
/// give this line; and a cross where a point lies on a point. Across a way that
/// cannot change it nothing is shown.
func snapMarks(_ around: SnapAround, _ moved: SnapMoved, way: BoxPoint?) -> [SnapMark] {
    let e: SnapEdges
    switch moved {
    case .point(let p): e = SnapEdges(p.x, p.y, p.x, p.y)
    case .box(let b): e = b
    }
    let goes = { (a: Double, other: Double) in abs(a) > on * hypot(a, other) }
    var out: [SnapMark] = []
    for (may, places, lines, from, to, upright) in [
        (way.map { goes($0.x, $0.y) } ?? true, moved.across, around.upright, e.t, e.b, true),
        (way.map { goes($0.y, $0.x) } ?? true, moved.down, around.level, e.l, e.r, false),
    ] where may {
        var done: [Double] = []
        for (at, _) in places where !done.contains(where: { abs($0 - at) <= on }) {
            let hit = lines.filter { abs($0.at - at) <= on }
            guard let first = hit.first else { continue }
            done.append(at)
            let lo = hit.reduce(from) { min($0, $1.from) }, hi = hit.reduce(to) { max($0, $1.to) }
            out.append(upright ? .line((first.at, lo), (first.at, hi)) : .line((lo, first.at), (hi, first.at)))
        }
    }
    if case .point(let p) = moved, around.points.contains(where: { hypot($0.x - p.x, $0.y - p.y) <= on }) {
        out.append(.cross(p))
    }
    return out
}

/// Where Shift holds the way `d`, by the name of the rule.
func snapHeld(_ hold: String, _ d: BoxPoint) -> BoxPoint {
    switch hold {
    case "direction":
        return hold45(d.x, d.y)
    case "square":
        let side = max(abs(d.x), abs(d.y))
        return (d.x >= 0 ? side : -side, d.y >= 0 ? side : -side)
    case "axis":
        return abs(d.x) > abs(d.y) ? (d.x, 0) : (0, d.y)
    default:
        return d
    }
}
