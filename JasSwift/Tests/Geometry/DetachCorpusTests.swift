import Foundation
import Testing
@testable import JasLib

/// Shared Detach parity corpus (`test_fixtures/algorithms/detach.json`).
/// Reference twin: `workspace_interpreter/tests/test_detach_corpus.py`.
/// Rust twin: `jas_dioxus/src/geometry/test_json.rs::detach_corpus_matches_in_every_vector`.
struct DetachCorpusTests {
    private struct MapResolver: ElementResolver {
        let targets: [String: Element]
        func resolve(_ id: ElementRef) -> Element? { targets[id.id] }
    }

    private static func jsonDiff(_ got: Any, _ expected: Any, _ path: String) -> String? {
        if got is NSNull && expected is NSNull { return nil }
        if let ga = got as? NSNumber, let ea = expected as? NSNumber {
            let gb = CFGetTypeID(ga) == CFBooleanGetTypeID()
            let eb = CFGetTypeID(ea) == CFBooleanGetTypeID()
            if gb || eb {
                if gb == eb && ga.boolValue == ea.boolValue { return nil }
                return "\(path): got \(got), expected \(expected)"
            }
            if abs(ga.doubleValue - ea.doubleValue) <= 1e-9 { return nil }
            return "\(path): got \(ga.doubleValue), expected \(ea.doubleValue)"
        }
        if let gs = got as? String, let es = expected as? String {
            return gs == es ? nil : "\(path): got \(gs), expected \(es)"
        }
        if let ga = got as? [Any], let ea = expected as? [Any] {
            if ga.count != ea.count {
                return "\(path): array length got \(ga.count), expected \(ea.count)"
            }
            for i in 0..<ga.count {
                if let d = jsonDiff(ga[i], ea[i], "\(path)[\(i)]") { return d }
            }
            return nil
        }
        if let gm = got as? [String: Any], let em = expected as? [String: Any] {
            let keys = Set(gm.keys).union(em.keys).sorted()
            for k in keys {
                switch (gm[k], em[k]) {
                case let (gv?, ev?):
                    if let d = jsonDiff(gv, ev, "\(path).\(k)") { return d }
                case (nil, _?):
                    return "\(path): missing key `\(k)`"
                case (_?, nil):
                    return "\(path): unexpected key `\(k)`"
                case (nil, nil):
                    break
                }
            }
            return nil
        }
        return "\(path): got \(got), expected \(expected)"
    }

    @Test("shared detach corpus matches in every vector")
    func detachCorpusMatchesInEveryVector() throws {
        let fixturesDir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // Geometry
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // JasSwift
            .deletingLastPathComponent() // repo root
            .appendingPathComponent("test_fixtures")
        let corpusUrl = fixturesDir
            .appendingPathComponent("algorithms/detach.json")
        let data = try Data(contentsOf: corpusUrl)
        let root = try #require(
            try JSONSerialization.jsonObject(with: data) as? [String: Any],
            "detach.json must be a JSON object"
        )
        let vectors = try #require(
            root["vectors"] as? [[String: Any]],
            "detach.json must carry a 'vectors' array"
        )
        #expect(vectors.count >= 26, "expected at least 26 detach vectors, got \(vectors.count)")

        var failures: [String] = []
        for vec in vectors {
            let name = vec["name"] as? String ?? "<unnamed>"
            let rawTargets = vec["targets"] as? [String: Any] ?? [:]
            var targets: [String: Element] = [:]
            for (k, v) in rawTargets {
                targets[k] = parseElement(v)
            }
            let parsed = parseElement(vec["element"])
            guard case .live(.reference(let instance)) = parsed else {
                failures.append("\(name): element did not parse to ReferenceElem")
                continue
            }
            let detached = instance.detached(MapResolver(targets: targets))
            let got: Any
            if let elem = detached {
                let emitted = elementJson(elem)
                guard let emittedData = emitted.data(using: .utf8),
                      let parsedGot = try? JSONSerialization.jsonObject(with: emittedData) else {
                    failures.append("\(name): emitted invalid test JSON")
                    continue
                }
                got = parsedGot
            } else {
                got = NSNull()
            }
            guard let expected = vec["expected"] else {
                failures.append("\(name): missing expected")
                continue
            }
            if let diff = Self.jsonDiff(got, expected, "$") {
                failures.append("\(name): \(diff)")
            }
        }

        #expect(
            failures.isEmpty,
            "\(failures.count) of \(vectors.count) detach vectors differ:\n\(failures.joined(separator: "\n"))"
        )
    }
}
