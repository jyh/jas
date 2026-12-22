import Foundation
import Testing
@testable import JasLib

// The Gradient tool's arithmetic (transcripts/GRADIENT_TOOL.md) against
// test_fixtures/gradient_tool/handles.json, which the reference
// (workspace_interpreter/gradient_handles.py) writes and Rust reads too.

private let corpus: [String: Any] = {
    let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures").appendingPathComponent("gradient_tool/handles.json")
    return (try? JSONSerialization.jsonObject(with: Data(contentsOf: url))) as? [String: Any] ?? [:]
}()

private func cases(_ section: String) -> [[String: Any]] { corpus[section] as? [[String: Any]] ?? [] }

private func point(_ v: Any?) -> GradientPoint {
    let n = (v as? [NSNumber])?.map(\.doubleValue) ?? []
    return (n[0], n[1])
}

private func box(_ v: Any?) -> GradientBBox {
    let n = (v as? [NSNumber])?.map(\.doubleValue) ?? []
    return (n[0], n[1], n[2], n[3])
}

/// The case's gradient with the fields that the case expects; nil when it
/// expects none.
private func expected(_ c: [String: Any]) -> Gradient? {
    let fields = c["expected"] as? [String: Any] ?? [:]
    guard !fields.isEmpty, var g = parseGradient(c["gradient"]) else { return nil }
    for (k, v) in fields {
        let n = (v as? NSNumber)?.doubleValue
        switch k {
        case "angle": g.angle = n!
        case "radius": g.radius = n!
        case "aspect_ratio": g.aspectRatio = n!
        case "center_x": g.centerX = n!
        case "center_y": g.centerY = n!
        case "focus_x": g.focusX = n
        case "focus_y": g.focusY = n
        default: Issue.record("\(k)")
        }
    }
    return g
}

@Test func theGradientHandleCorpusIsWhole() {
    #expect(cases("places").count >= 11 && cases("drags").count >= 31)
    #expect(cases("anew").count >= 6 && cases("hits").count >= 10)
}

@Test func aGradientHandleStandsWhereTheCorpusSays() throws {
    for c in cases("places") {
        let got = gradientHandles(try #require(parseGradient(c["gradient"])), box(c["box"]))
        let want = c["expected"] as? [String: Any] ?? [:]
        #expect(Set(got.keys.map(\.rawValue)) == Set(want.keys), "\(c["name"]!)")
        for (h, at) in got {
            let to = point(want[h.rawValue])
            #expect(hypot(at.x - to.x, at.y - to.y) <= 1e-6, "\(c["name"]!): \(h) at \(at), not \(to)")
        }
    }
}

@Test func aGradientDragWritesWhatTheCorpusSays() throws {
    let near = try #require(corpus["near"] as? NSNumber).doubleValue
    for c in cases("drags") {
        let handle = try #require(GradientHandle(rawValue: c["handle"] as? String ?? ""))
        let got = gradientDrag(try #require(parseGradient(c["gradient"])), box(c["box"]), handle,
                               press: point(c["press"]), to: point(c["pointer"]), shift: c["shift"] as? Bool ?? false, near: near)
        #expect(got == expected(c), "\(c["name"]!)")
    }
}

@Test func aGradientDragOnNoHandleWritesWhatTheCorpusSays() throws {
    for c in cases("anew") {
        let got = gradientAnew(try #require(parseGradient(c["gradient"])), box(c["box"]),
                               press: point(c["press"]), to: point(c["pointer"]), shift: c["shift"] as? Bool ?? false)
        #expect(got == expected(c), "\(c["name"]!)")
    }
}

@Test func aPressTakesTheGradientHandleTheCorpusSays() throws {
    for c in cases("hits") {
        var places: [GradientHandle: GradientPoint] = [:]
        for (k, v) in c["places"] as? [String: Any] ?? [:] { places[try #require(GradientHandle(rawValue: k))] = point(v) }
        let got = gradientHandleHit(places, point(c["pointer"]), reach: (c["reach"] as? NSNumber)?.doubleValue ?? 0, alt: c["alt"] as? Bool ?? false)
        #expect(got?.rawValue == c["expected"] as? String, "\(c["name"]!)")
    }
}
