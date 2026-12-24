import AppKit
import Testing
@testable import JasLib

/// `paint/strokes.json`, read from pixels: a stroke looks as the Stroke panel
/// says, on every kind of shape. Rust's readers are in `canvas/render.rs` and
/// `ffi_paint.rs`.
@MainActor @Test func aStrokeLooksAsThePanelSays() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/strokes.json"))) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]]), brushes = try #require(corpus["brushes"] as? [String: Any])
    #expect(cases.count >= 85, "the corpus shrank")
    let wrong = try withCanvasBrushRegistry {
        let before = canvasBrushLibrariesSnapshot()
        setCanvasBrushLibraries(brushes)
        defer { setCanvasBrushLibraries(before) }
        return try cases.compactMap { c -> String? in
            func pixels(_ defs: String, _ body: String) throws -> [UInt8] {
                let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>\(defs)</defs><g>\(body)</g></svg>")
                let n = 300, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
                let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                                space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
                cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
                try withCanvasRefResolver(DocResolver(doc)) { drawElement(cg, try #require(doc.layers[0].children.first)) }
                let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
                return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
            }
            let defs = c["defs"] as? String ?? ""
            let sameDefs = c["same_defs"] as? String ?? defs
            let a = try pixels(defs, #require(c["drawn"] as? String)), b = try pixels(sameDefs, #require(c["same_as"] as? String))
            let inked = stride(from: 3, to: b.count, by: 4).filter { b[$0] > 0 }.count
            let near = c["curved"] as? Bool == true ? 140 : 2
            let off = stride(from: 0, to: a.count, by: 4).filter { i in (0..<4).contains { abs(Int(a[i + $0]) - Int(b[i + $0])) > near } }.count
            return inked >= 50 && off == 0 ? nil : "\(c["name"] ?? ""): \(off) pixels differ of \(inked) inked"
        }
    }
    #expect(wrong.isEmpty, "\(wrong.count) wrong:\n\(wrong.joined(separator: "\n"))")
}

/// Row 598: a bristle brush carries its element's stroke gradient (red on the
/// left end, blue on the right end) on both the canvas and the printed page.
@MainActor @Test func bristleBrushKeepsStrokeGradient() throws {
    let libs: [String: Any] = ["t": ["brushes": [
        ["slug": "br", "type": "bristle", "size": 1.5, "density": 80, "thickness": 80, "opacity": 80]
    ]]]
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 400">
      <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="40" y1="0" x2="200" y2="0"><stop offset="0" stop-color="rgb(220,20,60)"/><stop offset="1" stop-color="rgb(20,70,200)"/></linearGradient></defs>
      <g><path d="M40,100 L200,100" fill="none" stroke="url(#g)" stroke-width="16" jas:stroke-brush="t/br"/></g>
    </svg>
    """
    let doc = svgToDocument(svg)
    let (canvasPx, pdfPx) = try withCanvasBrushRegistry {
        let before = canvasBrushLibrariesSnapshot()
        setCanvasBrushLibraries(libs)
        defer { setCanvasBrushLibraries(before) }
        let n = 300, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                        space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
        try withCanvasRefResolver(DocResolver(doc)) { drawElement(cg, try #require(doc.layers[0].children.first)) }
        let raw = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
        let canvas = Array(UnsafeBufferPointer(start: raw, count: n * n * 4))
        let pdf = try overWhite { c in
            let file = try #require(CGDataProvider(data: documentToPdf(doc) as CFData))
            let page = try #require(CGPDFDocument(file)?.page(at: 1))
            c.translateBy(x: 0, y: 300 - page.getBoxRect(.mediaBox).height)
            c.drawPDFPage(page)
        }
        return (canvas, pdf)
    }
    func avgRGB(_ px: [UInt8], xRange: ClosedRange<Int>, onWhite: Bool) -> (r: Double, g: Double, b: Double, count: Int) {
        var r = 0.0, g = 0.0, b = 0.0, cnt = 0
        for y in 60...90 {
            for x in xRange {
                let i = (y * 300 + x) * 4
                let hit = onWhite ? (px[i] < 245 || px[i+1] < 245 || px[i+2] < 245) : (px[i+3] > 20)
                if hit {
                    r += Double(px[i]); g += Double(px[i+1]); b += Double(px[i+2]); cnt += 1
                }
            }
        }
        return cnt == 0 ? (0, 0, 0, 0) : (r / Double(cnt), g / Double(cnt), b / Double(cnt), cnt)
    }
    for (label, px, onWhite) in [("canvas", canvasPx, false), ("pdf", pdfPx, true)] {
        let left = avgRGB(px, xRange: 35...60, onWhite: onWhite)
        let right = avgRGB(px, xRange: 120...145, onWhite: onWhite)
        #expect(left.count > 20 && right.count > 20, "\(label): bristle drew too few pixels (\(left.count), \(right.count))")
        #expect(left.r > left.b + 40, "\(label): left bristle pixels should be red from gradient, got \(left)")
        #expect(right.b > right.r + 40, "\(label): right bristle pixels should be blue from gradient, got \(right)")
    }
}

/// Row 592(a): nested `<svg>` and boxed `<symbol>` clip at their viewport
/// edges unless `overflow="visible"`.
@MainActor @Test func nestedSvgAndBoxedSymbolClipAtTheirEdges() throws {
    let cases: [(String, String, String, String)] = [
        (
            "nested_svg_default",
            "",
            #"<svg x="40" y="40" width="80" height="80"><rect x="-20" y="-20" width="160" height="160" fill="rgb(220,40,40)" stroke="none"/></svg>"#,
            #"<rect x="40" y="40" width="80" height="80" fill="rgb(220,40,40)" stroke="none"/>"#
        ),
        (
            "nested_svg_overflow_visible",
            "",
            #"<svg x="40" y="40" width="80" height="80" overflow="visible"><rect x="-20" y="-20" width="160" height="160" fill="rgb(220,40,40)" stroke="none"/></svg>"#,
            #"<rect x="20" y="20" width="160" height="160" fill="rgb(220,40,40)" stroke="none"/>"#
        ),
        (
            "nested_svg_viewbox_meet",
            "",
            #"<svg x="20" y="40" width="160" height="80" viewBox="0 0 40 40"><rect x="-30" y="0" width="100" height="40" fill="rgb(220,40,40)" stroke="none"/></svg>"#,
            #"<rect x="20" y="40" width="160" height="80" fill="rgb(220,40,40)" stroke="none"/>"#
        ),
        (
            "boxed_symbol_default",
            ##"<symbol id="s" viewBox="0 0 40 40"><rect x="-10" y="-10" width="80" height="80" fill="rgb(220,40,40)" stroke="none"/></symbol>"##,
            ##"<use href="#s" x="40" y="40" width="80" height="80"/>"##,
            ##"<rect x="40" y="40" width="80" height="80" fill="rgb(220,40,40)" stroke="none"/>"##
        ),
        (
            "boxed_symbol_overflow_visible",
            ##"<symbol id="s" viewBox="0 0 40 40" overflow="visible"><rect x="-10" y="-10" width="80" height="80" fill="rgb(220,40,40)" stroke="none"/></symbol>"##,
            ##"<use href="#s" x="40" y="40" width="80" height="80"/>"##,
            ##"<rect x="20" y="20" width="160" height="160" fill="rgb(220,40,40)" stroke="none"/>"##
        ),
        (
            "unsized_symbol_origin_clip",
            ##"<symbol id="s"><rect x="-20" y="-20" width="100" height="100" fill="rgb(220,40,40)" stroke="none"/></symbol>"##,
            ##"<use href="#s" x="40" y="40"/>"##,
            ##"<rect x="40" y="40" width="80" height="80" fill="rgb(220,40,40)" stroke="none"/>"##
        ),
        (
            "unsized_symbol_overflow_visible",
            ##"<symbol id="s" overflow="visible"><rect x="-20" y="-20" width="100" height="100" fill="rgb(220,40,40)" stroke="none"/></symbol>"##,
            ##"<use href="#s" x="40" y="40"/>"##,
            ##"<rect x="20" y="20" width="100" height="100" fill="rgb(220,40,40)" stroke="none"/>"##
        ),
        (
            "unsized_symbol_overflow_auto",
            ##"<symbol id="s" overflow="auto"><rect x="-20" y="-20" width="100" height="100" fill="rgb(220,40,40)" stroke="none"/></symbol>"##,
            ##"<use href="#s" x="40" y="40"/>"##,
            ##"<rect x="20" y="20" width="100" height="100" fill="rgb(220,40,40)" stroke="none"/>"##
        ),
        (
            "unsized_symbol_far_edge_clip",
            ##"<symbol id="s"><rect x="160" y="20" width="160" height="40" fill="rgb(220,40,40)" stroke="none"/></symbol>"##,
            ##"<use href="#s" transform="scale(0.5)"/>"##,
            ##"<rect x="80" y="10" width="40" height="20" fill="rgb(220,40,40)" stroke="none"/>"##
        ),
    ]
    func render(_ defs: String, _ body: String) throws -> [UInt8] {
        let doc = svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 240" width="240" height="240"><defs>\#(defs)</defs><g>\#(body)</g></svg>"#)
        let n = 200, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                        space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
        try withCanvasRefResolver(DocResolver(doc)) { drawElement(cg, try #require(doc.layers[0].children.first)) }
        let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
        return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
    }
    let wrong: [String] = try cases.compactMap { name, defs, drawn, same in
        let a = try render(defs, drawn), b = try render("", same)
        let inked = stride(from: 3, to: b.count, by: 4).filter { b[$0] > 0 }.count
        let off = stride(from: 0, to: a.count, by: 4).filter { i in (0..<4).contains { abs(Int(a[i + $0]) - Int(b[i + $0])) > 2 } }.count
        return inked >= 50 && off == 0 ? nil : "\(name): \(off) pixels differ of \(inked) inked"
    }
    #expect(wrong.isEmpty, "\(wrong.count) wrong:\n\(wrong.joined(separator: "\n"))")
}
