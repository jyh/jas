import Foundation

// The box with handles: which squares it shows, what a press on it takes, and
// what pulling a square does (specification/BOX.md). Twin of jas_dioxus
// `algorithms/box_handles.rs`; the reference is workspace_interpreter/
// box_handles.py, and the corpus the three read is
// test_fixtures/box_tool/handles.json.
//
// Points are the page's. A pull is always asked with the box AS IT WAS AT THE
// PRESS, so it has no memory: a pointer that comes back finds what was there.

typealias BoxPoint = (x: Double, y: Double)

/// Pixels to a square, within which a press takes it.
private let reach = 8.0
/// Pixels to a corner, outside the box, within which a press turns.
private let turnReach = 24.0
/// A side of fewer pixels has no square at its middle.
private let leastForMiddle = 24.0
/// A box whose two sides have fewer pixels has no square at all.
private let leastForAny = 12.0
/// A side shorter than this, on the page, is none.
private let noSide = 1e-9
/// What a pull leaves of a side, on the page.
private let shortest = 0.01
/// And of a text's frame, in its own coordinates.
private let shortestFrame = 1.0

/// Each square's name and place on the box, in the order that settles a tie.
private let places: [(name: String, at: BoxPoint)] = [
    ("nw", (0, 0)), ("ne", (1, 0)), ("se", (1, 1)), ("sw", (0, 1)),
    ("n", (0.5, 0)), ("e", (1, 0.5)), ("s", (0.5, 1)), ("w", (0, 0.5)),
]

private func place(_ name: String) -> BoxPoint? { places.first { $0.name == name }?.at }

/// What a pull does: the factor along each side, about the point `still` in the
/// box's own coordinates.
struct BoxPull {
    let sx: Double
    let sy: Double
    let still: BoxPoint
}

/// A rectangle in its own coordinates, and what carries them to the page: a
/// transform that keeps right angles and has an inverse.
struct HandleBox {
    let toPage: Transform
    let rect: BBox

    /// The lengths of the two sides on the page.
    private var sides: (w: Double, h: Double) {
        (rect.width * hypot(toPage.a, toPage.b), rect.height * hypot(toPage.c, toPage.d))
    }

    /// Where a place on the box, from (0, 0) to (1, 1), stands on the page.
    func at(_ p: BoxPoint) -> BoxPoint {
        toPage.applyPoint(rect.x + rect.width * p.x, rect.y + rect.height * p.y)
    }

    /// The four corners on the page, going round.
    var corners: [BoxPoint] { [at((0, 0)), at((1, 0)), at((1, 1)), at((0, 1))] }

    /// The two ways along the box on the page, each of length 1.
    var directions: (BoxPoint, BoxPoint) {
        func one(_ x: Double, _ y: Double) -> BoxPoint {
            let l = hypot(x, y)
            return l > 0 ? (x / l, y / l) : (0, 0)
        }
        return (one(toPage.a, toPage.b), one(toPage.c, toPage.d))
    }

    /// The squares that the box has at this zoom, corners first, by name and
    /// place on the page.
    func squares(_ zoom: Double) -> [(name: String, at: BoxPoint)] {
        let (w, h) = sides
        if max(w, h) * zoom < leastForAny { return [] }
        return places.filter { p in
            switch p.name {
            case "e", "w": return h < noSide || w >= noSide && h * zoom >= leastForMiddle
            case "n", "s": return h >= noSide && (w < noSide || w * zoom >= leastForMiddle)
            default: return h >= noSide && w >= noSide
            }
        }.map { ($0.name, at($0.at)) }
    }

    /// The square under the page point `p`, or `turn`; nil when the press goes
    /// past the box.
    func press(_ p: BoxPoint, zoom: Double, shift: Bool) -> String? {
        guard let own = toPage.inverse()?.applyPoint(p.x, p.y) else { return nil }
        let far = { (q: BoxPoint) in hypot(q.x - p.x, q.y - p.y) * zoom }
        let inside = rect.x <= own.0 && own.0 <= rect.x + rect.width && rect.y <= own.1 && own.1 <= rect.y + rect.height
        // Inside, a square reaches no further than a quarter of a side that it
        // pulls: a thin shape is still moved by its middle.
        func inTheMiddle(_ name: String) -> Bool {
            guard let f = place(name) else { return false }
            return f.x != 0.5 && abs(own.0 - (rect.x + rect.width * f.x)) > rect.width / 4
                || f.y != 0.5 && abs(own.1 - (rect.y + rect.height * f.y)) > rect.height / 4
        }
        let all = squares(zoom)
        var best: (Double, String)?
        for (name, q) in all where far(q) < reach && far(q) < best?.0 ?? .infinity && !(inside && inTheMiddle(name)) {
            best = (far(q), name)
        }
        if let best { return best.1 }
        return !all.isEmpty && !shift && !inside && corners.contains { far($0) < turnReach } ? "turn" : nil
    }

    /// For a square that is pulled: its place on the page, whether it is the
    /// middle of a side, and the place that stays.
    func taken(_ name: String, alt: Bool) -> (at: BoxPoint, ofASide: Bool, still: BoxPoint)? {
        guard let f = place(name) else { return nil }
        return (at(f), f.x == 0.5 || f.y == 0.5, at(alt ? (0.5, 0.5) : (1 - f.x, 1 - f.y)))
    }

    /// What pulling the square `name` from `start` to `p` does. `frame`: the box
    /// is a text's frame, which is never mirrored.
    func pull(_ name: String, from start: BoxPoint, to p: BoxPoint, shift: Bool, alt: Bool, frame: Bool) -> BoxPull? {
        guard let f = place(name), let back = toPage.inverse() else { return nil }
        // A place in the middle of a side does not pull along that side.
        let pulls = [f.x != 0.5, f.y != 0.5]
        let fixed = alt ? [0.5, 0.5] : [1 - f.x, 1 - f.y]
        let (at, to) = (back.applyPoint(start.x, start.y), back.applyPoint(p.x, p.y))
        let way = [to.0 - at.0, to.1 - at.1]
        var factor = [1.0, 1.0], least = [0.0, 0.0]
        for (i, (side, page)) in [(rect.width, sides.w), (rect.height, sides.h)].enumerated() where page >= noSide {
            least[i] = min(frame ? shortestFrame / side : shortest / page, 1)
            if pulls[i] {
                factor[i] = 1 + way[i] / (([f.x, f.y][i] - fixed[i]) * side)
                if frame { factor[i] = max(factor[i], least[i]) }
            }
        }
        if shift {
            let size = pulls[0] && pulls[1] ? abs(factor[0] * factor[1]).squareRoot() : abs(factor[pulls[0] ? 0 : 1])
            let floor = max(least[0], least[1])
            for i in 0..<2 {
                let mirrored = pulls[i] && factor[i] < 0 && size >= floor
                factor[i] = mirrored ? -size : max(size, floor)
            }
        } else {
            for i in 0..<2 where abs(factor[i]) < least[i] { factor[i] = least[i] }
        }
        return BoxPull(sx: factor[0], sy: factor[1],
                       still: (rect.x + rect.width * fixed[0], rect.y + rect.height * fixed[1]))
    }

    /// `pull` as a transform of the page.
    func pulled(_ pull: BoxPull) -> Transform {
        let m = toPage, sx = pull.sx, sy = pull.sy
        let (cx, cy) = m.applyPoint(pull.still.x, pull.still.y)
        var (a, b, c, d) = (sx, 0.0, 0.0, sy)
        // An upright box: exactly the two factors, with nothing lost on the way
        // through the box's own coordinates.
        if m.b != 0 || m.c != 0 {
            let det = m.a * m.d - m.b * m.c
            a = (m.a * sx * m.d - m.c * sy * m.b) / det
            b = (m.b * sx * m.d - m.d * sy * m.b) / det
            c = (m.c * sy * m.a - m.a * sx * m.c) / det
            d = (m.d * sy * m.a - m.b * sx * m.c) / det
        }
        return Transform(a: a, b: b, c: c, d: d, e: cx - a * cx - c * cy, f: cy - b * cx - d * cy)
    }

    /// The pointer over a square: the double arrow nearest to the way it pulls.
    func cursor(_ name: String) -> String? {
        if name == "turn" { return "rotate" }
        guard let f = place(name) else { return nil }
        let m = toPage
        let one = { (v: Double) in v == 0 ? 1 : v }
        // The unit way outward: along one side, or half way between the two.
        let kx = (f.x * 2 - 1) / one(hypot(m.a, m.b)), ky = (f.y * 2 - 1) / one(hypot(m.c, m.d))
        let angle = atan2(m.b * kx + m.d * ky, m.a * kx + m.c * ky) * (180 / Double.pi)
        let step = Int((angle / 45 + 0.5).rounded(.down))
        return ["ew-resize", "nwse-resize", "ns-resize", "nesw-resize"][((step % 4) + 4) % 4]
    }
}
