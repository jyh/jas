import Foundation
import Testing
@testable import JasLib

// The box with handles (specification/BOX.md) against
// test_fixtures/box_tool/handles.json, which the reference
// (workspace_interpreter/box_handles.py) writes and Rust reads too.

private let corpus: [String: Any] = {
    let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures").appendingPathComponent("box_tool/handles.json")
    return (try? JSONSerialization.jsonObject(with: Data(contentsOf: url))) as? [String: Any] ?? [:]
}()

private func cases(_ section: String) -> [[String: Any]] { corpus[section] as? [[String: Any]] ?? [] }

private func numbers(_ v: Any?) -> [Double] { (v as? [NSNumber])?.map(\.doubleValue) ?? [] }

private func point(_ v: Any?) -> BoxPoint { let n = numbers(v); return (n[0], n[1]) }

private func boxed(_ c: [String: Any]) throws -> HandleBox {
    let b = try #require((corpus["boxes"] as? [String: Any])?[c["box"] as? String ?? ""] as? [Any])
    let m = numbers(b[0]), r = numbers(b[1])
    return HandleBox(toPage: Transform(a: m[0], b: m[1], c: m[2], d: m[3], e: m[4], f: m[5]), rect: (r[0], r[1], r[2], r[3]))
}

private func near(_ got: [Double], _ want: [Double]) -> Bool {
    got.count == want.count && zip(got, want).allSatisfy { abs($0 - $1) <= 1e-6 }
}

@Test func theBoxCorpusIsWhole() {
    #expect(cases("shown").count >= 16 && cases("presses").count >= 25 && cases("pulls").count >= 36)
}

@Test func theSquaresOfTheBoxStandWhereTheCorpusSays() throws {
    for c in cases("shown") {
        let box = try boxed(c), want = c["expected"] as? [String: Any] ?? [:], cursors = c["cursors"] as? [String: String] ?? [:]
        let got = box.squares((c["zoom"] as? NSNumber)?.doubleValue ?? 0)
        #expect(Set(got.map(\.name)) == Set(want.keys), "\(c)")
        for (name, at) in got {
            #expect(near([at.x, at.y], numbers(want[name])), "\(name): \(c)")
            #expect(box.cursor(name) == cursors[name], "\(name): \(c)")
        }
        #expect(box.cursor("turn") == "rotate")
    }
}

@Test func aPressOnTheBoxTakesWhatTheCorpusSays() throws {
    for c in cases("presses") {
        let got = try boxed(c).press(point(c["pointer"]), zoom: (c["zoom"] as? NSNumber)?.doubleValue ?? 0, shift: c["shift"] as? Bool ?? false)
        #expect(got == c["expected"] as? String, "\(c)")
    }
}

@Test func pullingTheBoxDoesWhatTheCorpusSays() throws {
    for c in cases("pulls") {
        let box = try boxed(c), want = c["expected"] as? [String: Any] ?? [:], still = point(want["still"])
        let got = try #require(box.pull(c["handle"] as? String ?? "", from: point(c["start"]), to: point(c["pointer"]),
                                        shift: c["shift"] as? Bool ?? false, alt: c["alt"] as? Bool ?? false, frame: c["frame"] as? Bool ?? false))
        let m = box.pulled(got)
        #expect(near([got.sx, got.sy, got.still.x, got.still.y],
                     [(want["sx"] as? NSNumber)?.doubleValue ?? .nan, (want["sy"] as? NSNumber)?.doubleValue ?? .nan, still.x, still.y]), "\(c)")
        #expect(near([m.a, m.b, m.c, m.d, m.e, m.f], numbers(want["matrix"])), "\(c)")
    }
}
