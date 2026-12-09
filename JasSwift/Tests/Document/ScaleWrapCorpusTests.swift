import Foundation
import Testing
@testable import JasLib

/// Shared Scale parity corpus (`test_fixtures/algorithms/scale_wrap.json`),
/// covering `drag_to_scale_factors` and `wrap_scale_over_paths`.
/// Reference twin: `workspace_interpreter/tests/test_scale_wrap_corpus.py`.
/// Rust twins:
/// - `jas_dioxus/src/interpreter/effects.rs::scale_drag_corpus_matches_in_every_vector`
/// - `jas_dioxus/src/document/op_apply.rs::scale_wrap_corpus_matches_in_every_vector`
struct ScaleWrapCorpusTests {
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

    private static func loadVectors() throws -> [[String: Any]] {
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let url = root.appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/scale_wrap.json")
        let data = try Data(contentsOf: url)
        let obj = try JSONSerialization.jsonObject(with: data)
        let corpus = try #require(
            obj as? [String: Any],
            "scale_wrap.json must be a JSON object"
        )
        return try #require(
            corpus["vectors"] as? [[String: Any]],
            "scale_wrap.json must carry a 'vectors' array"
        )
    }

    @Test func scaleDragCorpusMatchesInEveryVector() throws {
        let vectors = try Self.loadVectors()
        let dragVectors = vectors.filter { ($0["function"] as? String) == "drag_to_scale_factors" }
        #expect(
            dragVectors.count >= 9,
            "expected at least 9 drag_to_scale_factors vectors, got \(dragVectors.count)"
        )

        var failures: [String] = []
        for vec in dragVectors {
            let name = vec["name"] as? String ?? "<unnamed>"
            let args = try #require(vec["args"] as? [Any], "\(name): missing args array")
            try #require(args.count == 7, "\(name): expected 7 args")
            let px = try #require((args[0] as? NSNumber)?.doubleValue, "\(name): px")
            let py = try #require((args[1] as? NSNumber)?.doubleValue, "\(name): py")
            let cx = try #require((args[2] as? NSNumber)?.doubleValue, "\(name): cx")
            let cy = try #require((args[3] as? NSNumber)?.doubleValue, "\(name): cy")
            let rx = try #require((args[4] as? NSNumber)?.doubleValue, "\(name): rx")
            let ry = try #require((args[5] as? NSNumber)?.doubleValue, "\(name): ry")
            let shift = try #require(
                Self.isJsonBool(args[6]) ? (args[6] as? Bool) : nil,
                "\(name): shift"
            )

            let expected = try #require(vec["expected"] as? [Any], "\(name): missing expected array")
            try #require(expected.count == 2, "\(name): expected 2 factors")
            let expSx = try #require((expected[0] as? NSNumber)?.doubleValue, "\(name): expected[0]")
            let expSy = try #require((expected[1] as? NSNumber)?.doubleValue, "\(name): expected[1]")

            let (gotSx, gotSy) = dragToScaleFactors(
                px: px, py: py, cx: cx, cy: cy, rx: rx, ry: ry, shift: shift
            )
            let ok = abs(gotSx - expSx) <= 1e-12
                && abs(gotSy - expSy) <= 1e-12
                && gotSx.sign == expSx.sign
                && gotSy.sign == expSy.sign
            if !ok {
                failures.append(
                    "\(name): got (\(gotSx), \(gotSy)) [signs (\(gotSx.sign), \(gotSy.sign))], "
                    + "expected (\(expSx), \(expSy)) [signs (\(expSx.sign), \(expSy.sign))]"
                )
            }
        }

        #expect(
            failures.isEmpty,
            "\(failures.count) of \(dragVectors.count) drag_to_scale_factors vectors differ:\n\(failures.joined(separator: "\n"))"
        )
    }

    @Test func scaleWrapCorpusMatchesInEveryVector() throws {
        let vectors = try Self.loadVectors()
        let wrapVectors = vectors.filter { ($0["function"] as? String) == "wrap_scale_over_paths" }
        #expect(
            wrapVectors.count >= 13,
            "expected at least 13 wrap_scale_over_paths vectors, got \(wrapVectors.count)"
        )

        var failures: [String] = []
        for vec in wrapVectors {
            let name = vec["name"] as? String ?? "<unnamed>"
            let docObj = try #require(vec["document"], "\(name): missing document")
            let docData = try JSONSerialization.data(withJSONObject: docObj)
            let docStr = try #require(
                String(data: docData, encoding: .utf8),
                "\(name): document not UTF-8"
            )
            let doc = testJsonToDocument(docStr)

            let rawPaths = try #require(vec["paths"] as? [[NSNumber]], "\(name): missing paths")
            let paths: [ElementPath] = rawPaths.map { $0.map { $0.intValue } }

            let m = try #require(vec["matrix"] as? [String: Any], "\(name): missing matrix")
            let matrix = Transform(
                a: try #require((m["a"] as? NSNumber)?.doubleValue, "\(name): matrix.a"),
                b: try #require((m["b"] as? NSNumber)?.doubleValue, "\(name): matrix.b"),
                c: try #require((m["c"] as? NSNumber)?.doubleValue, "\(name): matrix.c"),
                d: try #require((m["d"] as? NSNumber)?.doubleValue, "\(name): matrix.d"),
                e: try #require((m["e"] as? NSNumber)?.doubleValue, "\(name): matrix.e"),
                f: try #require((m["f"] as? NSNumber)?.doubleValue, "\(name): matrix.f")
            )

            let rawScaleStrokes = try #require(vec["scale_strokes"], "\(name): missing scale_strokes")
            let scaleStrokes = try #require(
                Self.isJsonBool(rawScaleStrokes) ? (rawScaleStrokes as? Bool) : nil,
                "\(name): scale_strokes"
            )

            let corners: (Double, Double)?
            if let rawCorners = vec["corners"], !(rawCorners is NSNull) {
                let arr = try #require(rawCorners as? [NSNumber], "\(name): corners")
                try #require(arr.count == 2, "\(name): corners count")
                corners = (arr[0].doubleValue, arr[1].doubleValue)
            } else {
                corners = nil
            }

            let out = wrapScaleOverPaths(
                doc, paths, matrix, scaleStrokes: scaleStrokes, corners: corners
            )
            let emitted = documentToTestJson(out)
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
            "\(failures.count) of \(wrapVectors.count) wrap_scale_over_paths vectors differ:\n\(failures.joined(separator: "\n"))"
        )
    }
}
