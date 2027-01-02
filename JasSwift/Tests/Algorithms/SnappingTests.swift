import Foundation
import Testing
@testable import JasLib

// Smart Snapping, the geometry (specification/SNAPPING.md), against
// test_fixtures/snapping/catch.json, which Rust reads too.

private let corpus: [String: Any] = {
    let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures").appendingPathComponent("snapping/catch.json")
    return (try? JSONSerialization.jsonObject(with: Data(contentsOf: url))) as? [String: Any] ?? [:]
}()

private func numbers(_ v: Any?) -> [Double] { (v as? [Any])?.compactMap { ($0 as? NSNumber)?.doubleValue } ?? [] }

private func pair(_ v: Any?) -> BoxPoint? { let n = numbers(v); return n.count == 2 ? (n[0], n[1]) : nil }

private func near(_ got: [Double], _ want: [Double]) -> Bool {
    got.count == want.count && zip(got, want).allSatisfy { abs($0 - $1) <= 1e-9 }
}

@Test func catchingDoesWhatTheCorpusSays() throws {
    let cases = corpus["cases"] as? [[String: Any]] ?? []
    #expect(cases.count >= 24, "the corpus is whole")
    for c in cases {
        let name = c["name"] as? String ?? ""
        var around = SnapAround()
        for thing in c["things"] as? [Any] ?? [] {
            let b = numbers(thing)
            around.add(SnapEdges(b[0], b[1], b[2], b[3]))
        }
        around.points = (c["points"] as? [Any] ?? []).compactMap(pair)
        let what = try #require(c["moved"] as? [String: Any]), b = numbers(what["box"])
        let moved = b.count == 4 ? SnapMoved.box(SnapEdges(b[0], b[1], b[2], b[3])) : .point(try #require(pair(what["point"])))
        let way = pair(c["way"]), want = c["expected"] as? [String: Any]
        guard let got = snapCatch(around, moved, way: way, reach: (c["reach"] as? NSNumber)?.doubleValue ?? 0) else {
            #expect(want == nil, "\(name): nothing was caught")
            continue
        }
        #expect(near([got.by.x, got.by.y], numbers(want?["by"])), "\(name): \(got)")
        // Of a point the numbers are those of what caught it, to the last bit.
        let to = pair(want?["to"])
        #expect(got.to?.x == to?.x && got.to?.y == to?.y, "\(name): \(got)")
        let shown = snapMarks(around, got.to.map { .point($0) } ?? moved.moved(by: got.by), way: way)
        let wanted = want?["marks"] as? [[Any]] ?? []
        #expect(shown.count == wanted.count, "\(name): \(shown)")
        for (mark, w) in zip(shown, wanted) {
            switch mark {
            case .line(let a, let b): #expect(w[0] as? String == "line" && near([a.x, a.y, b.x, b.y], numbers(w)), "\(name): \(mark)")
            case .cross(let p): #expect(w[0] as? String == "cross" && near([p.x, p.y], numbers(w)), "\(name): \(mark)")
            }
        }
    }
}

@Test func shiftHoldsTheWayAsTheCorpusSays() throws {
    let cases = corpus["held"] as? [[String: Any]] ?? []
    #expect(cases.count >= 9)
    for c in cases {
        let got = snapHeld(c["hold"] as? String ?? "", try #require(pair(c["way"])))
        #expect(near([got.x, got.y], numbers(c["expected"])), "\(c): \(got)")
    }
}
