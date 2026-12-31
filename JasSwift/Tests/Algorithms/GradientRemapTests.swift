import Foundation
import Testing
@testable import JasLib

// Tests of `keptInPlace` (GradientRemap.swift): twins of those in the Rust
// app's `gradient_remap.rs`.

private func stop(_ color: String, _ location: Double) -> GradientStop { GradientStop(color: color, location: location) }
private let red = "#ff0000", green = "#00ff00", blue = "#0000ff"

/// Numbers by chance, the same every time.
private struct Dice {
    var state: UInt64
    mutating func next(_ from: Double, _ to: Double) -> Double {
        state = state &* 6364136223846793005 &+ 1442695040888963407
        return from + (to - from) * (Double(state >> 33) / Double(UInt64(1) << 31))
    }
}

/// Where a place lies on a linear's scale, by CANVAS.md, *Linear*.
private func along(_ g: Gradient, _ b: GradientBBox, _ p: Pt) -> Double {
    let half = hypot(b.2, b.3) / 2, a = g.angle * (Double.pi / 180)
    let x = p.0 - b.0 - b.2 / 2, y = p.1 - b.1 - b.3 / 2
    return 50 + 50 * (x * cos(a) - y * sin(a)) / half
}

/// The same for a radial whose focus is its centre.
private func outward(_ g: Gradient, _ b: GradientBBox, _ p: Pt) -> Double {
    let r = max(b.2, b.3) / 2 * g.radius / 100, a = g.angle * (Double.pi / 180)
    let x = p.0 - b.0 - b.2 * g.centerX, y = p.1 - b.1 - b.3 * g.centerY
    let u = x * cos(a) - y * sin(a), v = x * sin(a) + y * cos(a)
    return 100 * hypot(u / r, v / (r * g.aspectRatio / 100))
}

private func rgb(_ s: GradientStop) -> [Double] {
    let v = Int(s.color.dropFirst(), radix: 16)!
    return [v >> 16, v >> 8 & 255, v & 255].map { Double($0) / 255 }
}

/// The colour at a place of the scale, spread and all; nil beside a hard edge.
private func colour(_ g: Gradient, _ place: Double) -> [Double]? {
    let first = g.stops[0].location, last = g.stops[g.stops.count - 1].location
    let n = ((place - first) / (last - first)).rounded(.down)
    let odd = abs(n.truncatingRemainder(dividingBy: 2)) == 1
    let at = g.spreadMethod == .pad ? place
        : g.spreadMethod == .reflect && odd ? last - (place - first - n * (last - first)) : place - n * (last - first)
    let pairs = Array(zip(g.stops, g.stops.dropFirst()))
    if pairs.contains(where: { $1.location - $0.location < 1e-6 && abs(at - $0.location) < 1e-3 })
        || g.spreadMethod == .repeat && min(at - first, last - at) < 1e-3 { return nil }
    if at <= first { return rgb(g.stops[0]) }
    for (a, b) in pairs where at <= b.location && b.location > a.location {
        let t = (at - a.location) / (b.location - a.location)
        return zip(rgb(a), rgb(b)).map { $0 + t * ($1 - $0) }
    }
    return rgb(g.stops[g.stops.count - 1])
}

@Test func everyPlaceKeepsItsColour() {
    var d = Dice(state: 7), looked = 0, wrong: [String] = []
    for round in 0..<4000 {
        let old: GradientBBox = (d.next(-50, 50), d.next(-50, 50), d.next(5, 90), d.next(5, 90))
        let new: GradientBBox = (d.next(-50, 50), d.next(-50, 50), d.next(5, 90), d.next(5, 90))
        var g = Gradient(angle: d.next(-180, 180))
        g.stops = [stop(red, d.next(0, 45)), stop(green, 50), stop(blue, 50), stop(red, d.next(55, 100))]
        g.spreadMethod = [.pad, .repeat, .reflect][round % 3]
        let radial = round % 2 == 1
        if radial {
            g.type = .radial
            g.spreadMethod = .pad
            g.radius = d.next(20, 300); g.aspectRatio = d.next(10, 200)
            g.centerX = d.next(-0.5, 1.5); g.centerY = d.next(-0.5, 1.5)
        }
        var k: Transform?
        if round % 4 > 1 {
            let t = Transform(a: d.next(-2, 2), b: d.next(-2, 2), c: d.next(-2, 2), d: d.next(-2, 2), e: d.next(-20, 20), f: d.next(-20, 20))
            if abs(t.a * t.d - t.b * t.c) < 0.05 { continue }
            k = t
        }
        let told = keptInPlace(g, old: old, new: new, through: k)
        #expect(told.stops.allSatisfy { (0...100).contains($0.location) }, "\(told)")
        for _ in 0..<20 {
            let there = (new.0 + d.next(0, 1) * new.2, new.1 + d.next(0, 1) * new.3)
            let here = k.map { $0.inverse()!.applyPoint(there.0, there.1) } ?? there
            func on(_ g: Gradient, _ b: GradientBBox, _ p: Pt) -> Double { radial ? outward(g, b, p) : along(g, b, p) }
            guard let was = colour(g, on(g, old, here)), let now = colour(told, on(told, new, there)) else { continue }
            looked += 1
            // A stop's colour here has whole 255ths, so half of one more.
            if zip(was, now).contains(where: { abs($0 - $1) >= 1.51 / 255 }) { wrong.append("\(round): \(was) became \(now)") }
        }
    }
    #expect(wrong.isEmpty, "\(wrong.count): \(wrong.prefix(3))")
    #expect(looked > 60_000, "\(looked)")
}

@Test func aHardEdgeOnAnEndHasTheInnerColour() {
    let g = Gradient(stops: [stop(red, 0), stop(red, 50), stop(blue, 50), stop(blue, 100)])
    // On a box without height the scale runs from side to side.
    let right = keptInPlace(g, old: (0, 0, 100, 0), new: (50, 0, 50, 0), through: nil)
    #expect(right.stops == [stop(blue, 0), stop(blue, 100)])
    let left = keptInPlace(g, old: (0, 0, 100, 0), new: (0, 0, 50, 0), through: nil)
    #expect(left.stops == [stop(red, 0), stop(red, 100)])
}

@Test func whatPaintsNothingAndWhatDoesNotMoveKeepsItsNumbers() {
    let nine: GradientBBox = (0, 0, 9, 9)
    let one = Gradient(stops: [stop(red, 10)])
    #expect(keptInPlace(one, old: nine, new: (0, 0, 5, 9), through: nil) == one)
    let free = Gradient(type: .freeform, stops: [stop(red, 0), stop(blue, 90)])
    #expect(keptInPlace(free, old: nine, new: (0, 0, 5, 9), through: nil) == free)
    let two = Gradient(stops: [stop(red, 10), stop(blue, 90)])
    #expect(keptInPlace(two, old: nine, new: (1e-6, 0, 9, 9), through: nil) == two)
}
