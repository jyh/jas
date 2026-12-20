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
