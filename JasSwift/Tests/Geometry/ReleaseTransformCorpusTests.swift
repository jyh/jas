import Foundation
import Testing
@testable import JasLib

/// Shared Release Transform parity corpus (`test_fixtures/algorithms/release_transform.json`).
/// Reference twin: `workspace_interpreter/tests/test_release_transform_corpus.py`.
/// Rust twin: `jas_dioxus/src/geometry/test_json.rs::release_transform_corpus_matches_in_every_vector`.
struct ReleaseTransformCorpusTests {
    private static func isJsonBool(_ v: Any) -> Bool {
        guard let n = v as? NSNumber else { return false }
        return CFGetTypeID(n) == CFBooleanGetTypeID()
    }

    private static func jsonDiff(_ got: Any, _ expected: Any, _ path: String) -> String? {
        if got is NSNull || expected is NSNull {
            return (got is NSNull && expected is NSNull)
                ? nil
                : "\(path): got \(got), expected \(expected)"
        }
        if isJsonBool(got) || isJsonBool(expected) {
            if isJsonBool(got), isJsonBool(expected),
               let gb = got as? Bool, let eb = expected as? Bool, gb == eb {
                return nil
            }
            return "\(path): got \(got), expected \(expected)"
        }
        if let gn = got as? NSNumber, let en = expected as? NSNumber {
            let gd = gn.doubleValue
            let ed = en.doubleValue
            if abs(gd - ed) <= 1e-9 {
                return nil
            }
            return "\(path): got \(gd), expected \(ed)"
        }
        if let gs = got as? String, let es = expected as? String {
            return gs == es ? nil : "\(path): got \(gs), expected \(es)"
        }
        if let ga = got as? [Any], let ea = expected as? [Any] {
            if ga.count != ea.count {
                return "\(path): array length got \(ga.count), expected \(ea.count)"
            }
            for i in 0..<ga.count {
                if let diff = jsonDiff(ga[i], ea[i], "\(path)[\(i)]") {
                    return diff
                }
            }
            return nil
        }
        if let gd = got as? [String: Any], let ed = expected as? [String: Any] {
            let keys = Set(gd.keys).union(ed.keys).sorted()
            for k in keys {
                switch (gd[k], ed[k]) {
                case (.some(let gv), .some(let ev)):
                    if let diff = jsonDiff(gv, ev, "\(path).\(k)") {
                        return diff
                    }
                case (nil, .some):
                    return "\(path): missing key `\(k)`"
                case (.some, nil):
                    return "\(path): unexpected key `\(k)`"
                case (nil, nil):
                    break
                }
            }
            return nil
        }
        return "\(path): got \(got), expected \(expected)"
    }

    @Test func releaseTransformCorpusMatchesInEveryVector() throws {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/release_transform.json")
        let data = try Data(contentsOf: url)
        let obj = try JSONSerialization.jsonObject(with: data)
        let corpus = try #require(
            obj as? [String: Any],
            "release_transform.json must be a JSON object"
        )
        let vectors = try #require(
            corpus["vectors"] as? [[String: Any]],
            "release_transform.json must carry a 'vectors' array"
        )
        #expect(
            vectors.count >= 22,
            "expected at least 22 release_transform vectors, got \(vectors.count)"
        )

        var failures: [String] = []
        for vec in vectors {
            let name = vec["name"] as? String ?? "<unnamed>"
            let parsed = parseElement(vec["element"])
            guard case .live(.transformed(let wrapper)) = parsed else {
                failures.append("\(name): element did not parse to TransformedElem")
                continue
            }
            let released = wrapper.released()
            let emitted = elementJson(released)
            guard let emittedData = emitted.data(using: .utf8),
                  let got = try? JSONSerialization.jsonObject(with: emittedData) else {
                failures.append("\(name): emitted invalid test JSON")
                continue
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
            "\(failures.count) of \(vectors.count) release_transform vectors differ:\n\(failures.joined(separator: "\n"))"
        )
    }
}
