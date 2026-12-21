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

/// A variable face's named bold instance (Skia on macOS) is chosen by its own
/// weight rather than faked with a thicker stroke, and prints as the canvas draws it.
@MainActor @Test func aVariableFacePicksItsNamedBoldAndPrintsAsDrawn() throws {
    let regular = resolveFace(family: "Skia", weight: "normal", italic: false, size: 20)
    let bold = resolveFace(family: "Skia", weight: "bold", italic: false, size: 20)
    #expect(regular.font.fontName == "Skia-Regular", "regular got \(regular.font.fontName)")
    #expect(bold.font.fontName == "Skia-Regular_Bold", "bold got \(bold.font.fontName) (thicker=\(bold.thicker))")
    #expect(!bold.thicker, "Skia Bold has its own weight and should not fake bold with a thicker stroke")
    let doc = svgToDocument(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\"><g><text x=\"20\" y=\"60\" font-family=\"Skia\" font-size=\"20\" font-weight=\"bold\" fill=\"rgb(30,60,90)\" stroke=\"none\">Skia, its own bold</text></g></svg>"
    )
    let regularDoc = svgToDocument(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\"><g><text x=\"20\" y=\"60\" font-family=\"Skia\" font-size=\"20\" fill=\"rgb(30,60,90)\" stroke=\"none\">Skia, its own bold</text></g></svg>"
    )
    let page = try overWhite { cg in
        let data = try #require(CGDataProvider(data: documentToPdf(doc) as CFData))
        let pdf = try #require(CGPDFDocument(data)?.page(at: 1))
        cg.translateBy(x: 0, y: 300 - pdf.getBoxRect(.mediaBox).height)
        cg.drawPDFPage(pdf)
    }
    let canvas = try overWhite { cg in
        cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
        withCanvasRefResolver(DocResolver(doc)) { for l in doc.layers { drawElement(cg, .layer(l)) } }
    }
    let regularCanvas = try overWhite { cg in
        cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
        withCanvasRefResolver(DocResolver(regularDoc)) { for l in regularDoc.layers { drawElement(cg, .layer(l)) } }
    }
    let inked = stride(from: 0, to: canvas.count, by: 4).filter { canvas[$0] < 250 }.count
    let off = strays(page, canvas, 32) + strays(canvas, page, 32)
    let offFromRegular = strays(page, regularCanvas, 32) + strays(regularCanvas, page, 32)
    #expect(inked >= 50 && off <= 4, "Skia bold page vs canvas: \(off) pixels differ of \(inked) inked")
    #expect(offFromRegular > 100, "Skia bold page should differ markedly from regular (\(offFromRegular) pixels)")
}
