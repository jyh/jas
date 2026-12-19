import AppKit
import Testing
@testable import JasLib

/// A colour is drawn as it is written: the numbers of the panel, of the file and
/// of every other program are sRGB's. `CGColor(red:green:blue:alpha:)` takes
/// them for another space's, where the middle tones are lighter: (240, 200, 80)
/// came out (244, 208, 98), beside a text of the same colour that was right.
@Test func everyPaintIsTheColourItSays() throws {
    let c = "rgb(240,200,80)"
    let cases: [(String, String)] = [
        ("a fill", "<rect x=\"0\" y=\"0\" width=\"100\" height=\"100\" fill=\"\(c)\" stroke=\"none\"/>"),
        ("a stroke", "<line x1=\"0\" y1=\"50\" x2=\"100\" y2=\"50\" stroke=\"\(c)\" stroke-width=\"90\"/>"),
        ("a path's stroke", "<path d=\"M0,50 L100,50\" fill=\"none\" stroke=\"\(c)\" stroke-width=\"90\"/>"),
        ("a gradient", "<defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"\(c)\"/><stop offset=\"1\" stop-color=\"\(c)\"/></linearGradient></defs><rect x=\"0\" y=\"0\" width=\"100\" height=\"100\" fill=\"url(#g)\" stroke=\"none\"/>"),
        ("an arrowhead", "<path d=\"M-400,50 L100,50\" fill=\"none\" stroke=\"\(c)\" stroke-width=\"60\" jas:end-arrow=\"simple_arrow\"/>"),
        ("a varying width", "<path d=\"M0,50 L100,50\" fill=\"none\" stroke=\"\(c)\" stroke-width=\"90\" jas:width-points=\"0,45,45 1,45,45\"/>"),
        ("a compound shape", "<g data-jas-live=\"compound_shape\" data-jas-operation=\"union\" fill=\"\(c)\" stroke=\"none\"><rect x=\"0\" y=\"0\" width=\"100\" height=\"100\" fill=\"\(c)\" stroke=\"none\"/><rect x=\"0\" y=\"0\" width=\"50\" height=\"50\" fill=\"\(c)\" stroke=\"none\"/></g>"),
        ("a text", "<text x=\"0\" y=\"90\" font-family=\"Menlo\" font-size=\"120\" fill=\"\(c)\" stroke=\"none\">\u{2588}\u{2588}</text>"),
    ]
    for (name, svg) in cases {
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 100 100\"><g>\(svg)</g></svg>")
        #expect(try colour(at: 30, 37, { drawElement($0, .layer(doc.layers[0])) }) == [240, 200, 80], "\(name)")
        let provider = try #require(CGDataProvider(data: documentToPdf(doc) as CFData))
        let page = try #require(CGPDFDocument(provider)?.page(at: 1))
        let printed = try colour(at: 30, 37) { cg in
            cg.translateBy(x: 0, y: 100); cg.scaleBy(x: 1, y: -1)
            cg.translateBy(x: 0, y: 100 - page.getBoxRect(.mediaBox).height)
            cg.drawPDFPage(page)
        }
        // Not printed yet: a gradient and a live shape (PDF.swift's own list).
        if name != "a gradient" && name != "a compound shape" { #expect(printed == [240, 200, 80], "\(name), printed") }
    }
}

/// The same for whatever is written next.
@Test func noColourIsMadeInAnotherSpace() throws {
    let sources = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().appendingPathComponent("Sources")
    let files = try #require(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil))
    var read = 0, found: [String] = []
    for case let url as URL in files where url.pathExtension == "swift" {
        read += 1
        let text = try String(contentsOf: url, encoding: .utf8).filter { !$0.isWhitespace }
        if text.contains("CGColor(red:") { found.append(url.lastPathComponent) }
    }
    #expect(read > 100 && found.isEmpty, "\(read) files; use CGColor(srgbRed:green:blue:alpha:) in \(found)")
}

private func colour(at x: Int, _ y: Int, _ draw: (CGContext) -> Void) throws -> [Int] {
    let n = 100, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                    space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
    draw(cg)
    let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
    return (0..<3).map { Int(px[(y * n + x) * 4 + $0]) }
}

/// Row 588: `paint/named_colors.json` — a 148-square SVG (one square per CSS
/// Color 4 named color) renders every square to the exact sRGB pixel Chrome draws.
@Test func everyCssNamedColorSquareDrawsAsChromeDoes() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("paint/named_colors.json"))
    let fixture = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let colors = try #require(fixture["colors"] as? [[String: Any]])
    #expect(colors.count == 148)

    // 16 cols x 10 rows of 16px (= 12pt) squares on a 256x160 px (= 192x120 pt) canvas.
    let cols = 16, cellPx = 16, wPx = 256, hPx = 160
    var rects = "<rect x=\"0\" y=\"0\" width=\"\(wPx)\" height=\"\(hPx)\" fill=\"rgb(255,255,255)\" stroke=\"none\"/>"
    for (idx, entry) in colors.enumerated() {
        let name = try #require(entry["name"] as? String)
        let x = (idx % cols) * cellPx
        let y = (idx / cols) * cellPx
        rects += "<rect id=\"\(name)\" x=\"\(x)\" y=\"\(y)\" width=\"\(cellPx)\" height=\"\(cellPx)\" fill=\"\(name)\" stroke=\"none\"/>"
    }
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 \(wPx) \(hPx)\" width=\"\(wPx)\" height=\"\(hPx)\">\(rects)</svg>"
    let doc = svgToDocument(svg)

    let wPt = wPx * 3 / 4, hPt = hPx * 3 / 4, cellPt = cellPx * 3 / 4
    let srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let cg = try #require(CGContext(data: nil, width: wPt, height: hPt, bitsPerComponent: 8, bytesPerRow: wPt * 4,
                                    space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    cg.translateBy(x: 0, y: CGFloat(hPt)); cg.scaleBy(x: 1, y: -1)
    for layer in doc.layers { drawElement(cg, .layer(layer)) }
    let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: wPt * hPt * 4)

    for (idx, entry) in colors.enumerated() {
        let name = try #require(entry["name"] as? String)
        let want = try #require(entry["rgb"] as? [Int])
        let cx = (idx % cols) * cellPt + cellPt / 2
        let cy = (idx / cols) * cellPt + cellPt / 2
        let off = (cy * wPt + cx) * 4
        let got = [Int(px[off]), Int(px[off + 1]), Int(px[off + 2])]
        #expect(got == want, "rendered pixel mismatch for '\(name)': got \(got), want \(want)")
    }
}
