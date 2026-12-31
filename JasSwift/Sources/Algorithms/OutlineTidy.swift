import Foundation

// Idle anchors (specification/BOOLEAN.md, *The options*): those without
// which an outline would be the same. The option *Remove Redundant Points*
// takes them out. The twin of jas_dioxus/src/algorithms/outline_tidy.rs.

/// Nearer than this is the same.
private let sameWithin = 1e-3

/// `ring` without its idle anchors.
func withoutIdle(_ ring: OutlineRing) -> OutlineRing {
    let n = ring.count
    let idle = (0..<n).map { n > 1 && joinedSides([ring[($0 + n - 1) % n], ring[$0]]) != nil }
    // Begin with an anchor that stays. A ring all of idle ones stays as it is.
    guard let first = idle.firstIndex(of: false) else { return ring }
    let turned = (0..<n).map { ring[(first + $0) % n] }
    let marks = (1..<n).map { idle[(first + $0) % n] }
    var out = runsJoined(turned, marks)
    if out.count < 3 && ring.allSatisfy(\.isStraight) {
        return ring
    }
    // The first anchor stays the first one, if it is there still.
    if let k = out.firstIndex(where: { $0.a == ring[0].a }) {
        out = Array(out[k...] + out[..<k])
    }
    return out
}

/// An open piece without its idle anchors; its two ends are none.
func openWithoutIdle(_ sides: [OutlineSide]) -> [OutlineSide] {
    runsJoined(sides, zip(sides, sides.dropFirst()).map { joinedSides([$0, $1]) != nil })
}

/// `idle[i]`: the anchor between side i and side i + 1 is idle. Idle ones that
/// follow one another go together or stay together.
private func runsJoined(_ sides: [OutlineSide], _ idle: [Bool]) -> [OutlineSide] {
    var out: [OutlineSide] = []
    var i = 0
    while i < sides.count {
        var j = i
        while j < idle.count && idle[j] {
            j += 1
        }
        if let one = joinedSides(Array(sides[i...j])) {
            out.append(one)
        } else {
            out.append(contentsOf: sides[i...j])
        }
        i = j + 1
    }
    return out
}

/// The one side that all these are parts of, if there is one.
private func joinedSides(_ sides: [OutlineSide]) -> OutlineSide? {
    guard let first = sides.first, let end = sides.last else { return nil }
    if sides.count == 1 {
        return first
    }
    if sides.allSatisfy(\.isStraight) {
        let line = OutlineSide.line(first.a, end.b)
        let way = ptSub(line.b, line.a)
        let length = ptDot(way, way)
        var last = 0.0
        let on = { (s: OutlineSide) -> Bool in
            let d = ptSub(s.b, line.a)
            let t = ptDot(d, way) / length
            let beside = abs(ptCross(way, d)) / length.squareRoot()
            let ok = beside < sameWithin && t > last && t < 1.0
            last = t
            return ok
        }
        return length > 0.0 && sides.dropLast().allSatisfy(on) ? line : nil
    }
    guard sides.allSatisfy({ !$0.isStraight }) else { return nil }
    // The first with the second, that with the third, and so on.
    var one = first
    var cuts: [Double] = []
    for next in sides.dropFirst() {
        guard let (h, before) = one.h, let (after, k) = next.h else { return nil }
        let a = ptDist(before, one.b), b = ptDist(next.a, after)
        if !(a > 0.0 && b > 0.0) {
            return nil
        }
        let s = a / (a + b)
        cuts = cuts.map { $0 * s } + [s]
        func longer(_ end: Pt, _ handle: Pt, _ by: Double) -> Pt {
            let d = ptSub(handle, end)
            return ptAdd(end, (d.0 / by, d.1 / by))
        }
        one = .curve(one.a, longer(one.a, h, s), longer(next.b, k, 1.0 - s), next.b)
    }
    func same(_ s: OutlineSide, _ u: OutlineSide) -> Bool {
        guard let h = s.h, let k = u.h else { return false }
        return zip([s.a, h.0, h.1, s.b], [u.a, k.0, k.1, u.b]).allSatisfy { ptDist($0, $1) < sameWithin }
    }
    let all = sides.enumerated().allSatisfy { i, s in
        same(one.part(i == 0 ? 0.0 : cuts[i - 1], i == cuts.count ? 1.0 : cuts[i]), s)
    }
    return all ? one : nil
}
