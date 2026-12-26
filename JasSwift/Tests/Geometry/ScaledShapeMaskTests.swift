import Foundation
import Testing
@testable import JasLib

/// Shared parity corpus for Item 319 (`test_fixtures/algorithms/scaled_shape_mask.json`),
/// covering `wrapScaleOverPaths` on masked `TransformedElem` and SVG mask export
/// (`M^-1` linked / `(W*M)^-1*U` unlinked compensation, Clip-off reveal hole,
/// and resolved drawn bounds for live copies and scaled wrappers).
/// Reference twin: `workspace_interpreter/tests/test_scaled_shape_mask.py`.
/// Rust twin: `jas_dioxus/src/geometry/svg.rs::scaled_shape_mask_corpus`.
struct ScaledShapeMaskTests {
    private static func fixtureURL() -> URL {
        URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .appendingPathComponent("test_fixtures")
            .appendingPathComponent("algorithms/scaled_shape_mask.json")
    }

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
            if abs(gn.doubleValue - en.doubleValue) <= 1e-9 { return nil }
            return "\(path): got \(gn.doubleValue), expected \(en.doubleValue)"
        }
        if let gs = got as? String, let es = expected as? String {
            return gs == es ? nil : "\(path): got \(gs), expected \(es)"
        }
        if let ga = got as? [Any], let ea = expected as? [Any] {
            if ga.count != ea.count {
                return "\(path): array length got \(ga.count), expected \(ea.count)"
            }
            for i in 0..<ga.count {
                if let diff = jsonDiff(ga[i], ea[i], "\(path)[\(i)]") { return diff }
            }
            return nil
        }
        if let gd = got as? [String: Any], let ed = expected as? [String: Any] {
            let keys = Set(gd.keys).union(ed.keys).sorted()
            for k in keys {
                switch (gd[k], ed[k]) {
                case (.some(let gv), .some(let ev)):
                    if let diff = jsonDiff(gv, ev, "\(path).\(k)") { return diff }
                case (nil, .some): return "\(path): missing key `\(k)`"
                case (.some, nil): return "\(path): unexpected key `\(k)`"
                case (nil, nil): break
                }
            }
            return nil
        }
        return "\(path): got \(got), expected \(expected)"
    }

    private static func findMask(_ node: XMLElement) -> XMLElement? {
        if node.localName == "mask", node.attribute(forName: "id")?.stringValue == "jas-m1" {
            return node
        }
        for case let ch as XMLElement in node.children ?? [] {
            if let found = findMask(ch) { return found }
        }
        return nil
    }

    private static func collectHelpers(
        _ node: XMLElement,
        unlinks: inout [String],
        bboxRects: inout [(Double, Double, Double, Double)]
    ) {
        if let h = node.attribute(forName: "data-jas-mask-helper")?.stringValue {
            if h == "unlink" {
                unlinks.append(node.attribute(forName: "transform")?.stringValue ?? "")
            } else if h == "bbox", node.localName == "rect" {
                let g: (String) -> Double = { k in
                    node.attribute(forName: k)?.stringValue.flatMap(Double.init) ?? 0
                }
                bboxRects.append((g("x"), g("y"), g("width"), g("height")))
            }
        }
        for case let ch as XMLElement in node.children ?? [] {
            collectHelpers(ch, unlinks: &unlinks, bboxRects: &bboxRects)
        }
    }

    private static func parseMatrixNums(_ raw: String) -> [Double]? {
        let s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard s.hasPrefix("matrix("), s.hasSuffix(")") else { return nil }
        let inner = s.dropFirst("matrix(".count).dropLast()
        let parts = inner.split { $0 == "," || $0.isWhitespace }.compactMap { Double($0) }
        return parts.count == 6 ? parts : nil
    }

    @Test func scaledShapeMaskCorpus() throws {
        let data = try Data(contentsOf: Self.fixtureURL())
        let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])

        let wrapCases = try #require(root["wrap_cases"] as? [[String: Any]])
        #expect(!wrapCases.isEmpty)
        for c in wrapCases {
            let name = try #require(c["name"] as? String)
            let docData = try JSONSerialization.data(withJSONObject: try #require(c["document"]))
            let docJson = try #require(String(data: docData, encoding: .utf8))
            let doc = testJsonToDocument(docJson)
            let rawPaths = try #require(c["paths"] as? [[NSNumber]])
            let paths: [ElementPath] = rawPaths.map { $0.map { $0.intValue } }
            let m = try #require(c["matrix"] as? [String: Any])
            let matrix = Transform(
                a: try #require((m["a"] as? NSNumber)?.doubleValue),
                b: try #require((m["b"] as? NSNumber)?.doubleValue),
                c: try #require((m["c"] as? NSNumber)?.doubleValue),
                d: try #require((m["d"] as? NSNumber)?.doubleValue),
                e: try #require((m["e"] as? NSNumber)?.doubleValue),
                f: try #require((m["f"] as? NSNumber)?.doubleValue)
            )
            let rawSS = try #require(c["scale_strokes"])
            let scaleStrokes = try #require(Self.isJsonBool(rawSS) ? (rawSS as? Bool) : nil)
            let corners: (Double, Double)?
            if let rawC = c["corners"], !(rawC is NSNull) {
                let arr = try #require(rawC as? [NSNumber])
                corners = (arr[0].doubleValue, arr[1].doubleValue)
            } else {
                corners = nil
            }
            let out = wrapScaleOverPaths(doc, paths, matrix, scaleStrokes: scaleStrokes, corners: corners)
            let emitted = documentToTestJson(out)
            let got = try JSONSerialization.jsonObject(with: try #require(emitted.data(using: .utf8)))
            let expected = try #require(c["expected"])
            let diff = Self.jsonDiff(got, expected, "$")
            #expect(diff == nil, "\(name): \(diff ?? "")")
        }

        let svgCases = try #require(root["svg_mask_cases"] as? [[String: Any]])
        #expect(!svgCases.isEmpty)
        for c in svgCases {
            let name = try #require(c["name"] as? String)
            let docData = try JSONSerialization.data(withJSONObject: try #require(c["document"]))
            let docJson = try #require(String(data: docData, encoding: .utf8))
            let doc = testJsonToDocument(docJson)
            let svg = documentToSvg(doc)
            let xml = try XMLDocument(xmlString: svg, options: [])
            let rootEl = try #require(xml.rootElement(), "\(name): missing SVG root")
            let maskEl = try #require(Self.findMask(rootEl), "\(name): missing jas-m1")
            let attrF: (String) -> Double = { k in
                maskEl.attribute(forName: k)?.stringValue.flatMap(Double.init) ?? 0
            }
            let (mx, my, mw, mh) = (attrF("x"), attrF("y"), attrF("width"), attrF("height"))
            var unlinks: [String] = []
            var bboxRects: [(Double, Double, Double, Double)] = []
            Self.collectHelpers(maskEl, unlinks: &unlinks, bboxRects: &bboxRects)

            if c["expect_unlink_matrix_px"] == nil || c["expect_unlink_matrix_px"] is NSNull {
                #expect(unlinks.isEmpty, "\(name): expected no unlink helper, got \(unlinks)")
            } else {
                let exp = try #require(c["expect_unlink_matrix_px"] as? [NSNumber]).map(\.doubleValue)
                #expect(unlinks.count == 1, "\(name): expected 1 unlink helper, got \(unlinks)")
                let got = try #require(Self.parseMatrixNums(unlinks[0]), "\(name): bad matrix \(unlinks[0])")
                for i in 0..<6 {
                    #expect(abs(got[i] - exp[i]) <= 1e-3, "\(name): unlink[\(i)]=\(got[i]), expected \(exp[i])")
                }
            }

            if let cov = c["expect_mask_covers_px"] as? [NSNumber], cov.count == 4 {
                let (x0, y0, x1, y1) = (cov[0].doubleValue, cov[1].doubleValue, cov[2].doubleValue, cov[3].doubleValue)
                #expect(mx <= x0 + 0.05, "\(name): mask x=\(mx) > \(x0)")
                #expect(my <= y0 + 0.05, "\(name): mask y=\(my) > \(y0)")
                #expect(mx + mw >= x1 - 0.05, "\(name): mask x+w=\(mx + mw) < \(x1)")
                #expect(my + mh >= y1 - 0.05, "\(name): mask y+h=\(my + mh) < \(y1)")
            }

            if let hole = c["expect_bbox_hole_rect_px"] as? [NSNumber], hole.count == 4 {
                #expect(bboxRects.count == 1, "\(name): expected 1 bbox hole rect, got \(bboxRects)")
                let (rx, ry, rw, rh) = bboxRects[0]
                let got = [rx, ry, rw, rh]
                for i in 0..<4 {
                    #expect(abs(got[i] - hole[i].doubleValue) <= 0.05, "\(name): hole[\(i)]=\(got[i]), expected \(hole[i].doubleValue)")
                }
            }

            if let expRt = c["expect_roundtrip_mask"] as? [String: Any] {
                let reopened = svgToDocument(svg)
                let maskOnLayer = (c["mask_on_layer"] as? Bool) ?? false
                let origMask = maskOnLayer ? doc.layers[0].mask : doc.layers[0].children[0].mask
                let backMask = maskOnLayer ? reopened.layers[0].mask : reopened.layers[0].children[0].mask
                let om = try #require(origMask, "\(name): missing orig mask")
                let bm = try #require(backMask, "\(name): mask lost on round-trip")
                #expect(bm.clip == (expRt["clip"] as? Bool))
                #expect(bm.invert == (expRt["invert"] as? Bool))
                #expect(bm.linked == (expRt["linked"] as? Bool))
                let ob = om.subtreeElement.bounds
                let bb = bm.subtreeElement.bounds
                #expect(
                    abs(ob.x - bb.x) <= 1e-2 && abs(ob.y - bb.y) <= 1e-2
                        && abs(ob.width - bb.width) <= 1e-2 && abs(ob.height - bb.height) <= 1e-2,
                    "\(name): subtree bounds changed on round-trip (\(ob) -> \(bb))"
                )
            }
        }
    }
}
