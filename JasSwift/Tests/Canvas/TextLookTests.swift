import AppKit
import Testing
@testable import JasLib

/// `paint/text.json`, read from pixels: a text looks as the Character panel says, on
/// a line, in a frame and on a path, each case beside the same letters put there as
/// plain words. Rust's readers are in `canvas/render.rs`, `ffi_paint.rs` and
/// `cross_language_test.rs`.
@MainActor @Test func aTextLooksAsThePanelSays() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/text.json"))) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 42, "the corpus shrank")
    let wrong = try cases.compactMap { c -> String? in
        func pixels(_ side: String) throws -> [UInt8] {
            let body = try #require(c[side] as? String)
            let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><g>\(body)</g></svg>")
            return try overWhite { cg in
                cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
                withCanvasRefResolver(DocResolver(doc)) { for l in doc.layers { drawElement(cg, .layer(l)) } }
            }
        }
        let (a, b) = (try pixels("drawn"), try pixels("same_as"))
        let inked = stride(from: 0, to: b.count, by: 4).filter { b[$0] < 250 }.count
        let off = strays(a, b, 8) + strays(b, a, 8)
        return inked >= 50 && off == 0 ? nil : "\(c["name"] ?? ""): \(off) pixels differ of \(inked) inked"
    }
    #expect(wrong.isEmpty, "\(wrong.count) wrong:\n\(wrong.joined(separator: "\n"))")
}

/// `paint/stroked_text.json`, read from pixels: text is filled then stroked, the
/// stroke over the fill and centred on each letter's edge (row 578), judged by Chrome.
/// Rust's readers are in `canvas/render.rs` (web) and `ffi_paint.rs` (Windows).
@MainActor @Test func strokedTextLooksAsChromeDrawsIt() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/stroked_text.json"))) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 10, "the stroked-text corpus shrank")
    var wrong: [String] = []
    for c in cases {
        let name = try #require(c["name"] as? String)
        let defs = c["defs"] as? String ?? ""
        let body = try #require(c["svg"] as? String)
        let at = try #require(c["at"] as? [[Any]])
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 240 200\"><defs>\(defs)</defs>\(body)</svg>")
        let px = try overWhite { cg in
            cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
            withCanvasRefResolver(DocResolver(doc)) { for l in doc.layers { drawElement(cg, .layer(l)) } }
        }
        for p in at {
            let x = try #require(p[0] as? Int) * 3 / 4, y = try #require(p[1] as? Int) * 3 / 4
            let want = try #require(p[2] as? [Int])
            let got = (0..<3).map { Int(px[(y * 300 + x) * 4 + $0]) }
            if !zip(got, want).allSatisfy({ abs($0 - $1) <= 3 }) {
                wrong.append("\(name): at \(x), \(y) \(got), want \(want)")
            }
        }
    }
    #expect(wrong.isEmpty, "\(wrong.count) wrong:\n\(wrong.joined(separator: "\n"))")
}
