import AppKit
import Testing
@testable import JasLib

/// THE PRINTED PAGE IS THE DRAWING (PRINT.md, What is printed): every case of the
/// painting corpora, drawn on the canvas over white and read from the page as
/// Quartz draws it. Two of them are for this alone: `paint/masks.json` and
/// `paint/printed.json`. Rust's reader is `the_printed_page_is_the_drawing`
/// (cross_language_test.rs), which has no canvas and compares with the twins.
@MainActor @Test func thePrintedPageIsTheDrawing() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    var wrong: [String] = [], compared = 0
    for (url, key) in [
        (root.appendingPathComponent("test_fixtures/paint/strokes.json"), "drawn"),
        (root.appendingPathComponent("test_fixtures/paint/scaled_shapes.json"), "scaled"),
        (root.appendingPathComponent("test_fixtures/paint/live_copies.json"), "copy"),
        (root.appendingPathComponent("test_fixtures/paint/blend.json"), "svg"),
        (root.appendingPathComponent("test_fixtures/paint/faded.json"), "svg"),
        (root.appendingPathComponent("test_fixtures/paint/radials.json"), "svg"),
        (root.appendingPathComponent("test_fixtures/paint/spreads.json"), "svg"),
        (root.appendingPathComponent("test_fixtures/paint/opacity.json"), "svg"),
        (root.appendingPathComponent("test_fixtures/paint/masks.json"), "drawn"),
        (root.appendingPathComponent("test_fixtures/paint/printed.json"), "drawn"),
        (root.appendingPathComponent("test_fixtures/paint/text.json"), "drawn")
    ] {
        let file = url.deletingPathExtension().lastPathComponent
        let corpus = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        for c in try #require(corpus["cases"] as? [[String: Any]]) {
            let name = "\(file): \(c["name"] ?? "")", body = try #require(c[key] as? String)
            let wrap = c["wrap"] as? String
            let wrappedBody: String = {
                if let wrap { return "<g>\(wrap)\(body)</g></g>" }
                return body.hasPrefix("<g") && file == "blend" || file == "faded" ? body : "<g>\(body)</g>"
            }()
            var doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>\(c["defs"] as? String ?? "")</defs>\(wrappedBody)</svg>")
            if let artwork = c["mask"] as? String {
                let targetPath = wrap == nil ? [0, 0] : [0, 0, 0]
                let first = doc.getElement(targetPath)
                let art = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><g>\(artwork)</g></svg>").getElement([0, 0])
                let flags = (clip: c["clip"] as? Bool ?? true, invert: c["invert"] as? Bool ?? false)
                doc = doc.replaceElement(targetPath, with: withMask(first, mask: Mask(subtreeElement: art, clip: flags.clip, invert: flags.invert)))
            }
            // What the screen shows in another way than the page has a twin.
            // For `masks.json` (all plans: clipIn luminance, clipOut/reveal raw
            // alpha per ratified A6), also check against `same_as`.
            let twin = (file == "printed" || file == "masks") ? c["same_as"] as? String : nil
            let seen = twin.map { s in
                let b = wrap.map { "<g>\($0)\(s)</g></g>" } ?? "<g>\(s)</g>"
                return svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><defs>\(c["same_defs"] as? String ?? "")</defs>\(b)</svg>")
            } ?? doc
            let (page, canvas) = try withCanvasBrushRegistry {
                let before = canvasBrushLibrariesSnapshot()
                setCanvasBrushLibraries(corpus["brushes"] as? [String: Any] ?? [:])
                defer { setCanvasBrushLibraries(before) }
                return (try overWhite { cg in
                    let file = try #require(CGDataProvider(data: documentToPdf(doc) as CFData))
                    let pdf = try #require(CGPDFDocument(file)?.page(at: 1))
                    cg.translateBy(x: 0, y: 300 - pdf.getBoxRect(.mediaBox).height)
                    cg.drawPDFPage(pdf)
                }, try overWhite { cg in
                    cg.translateBy(x: 0, y: 300); cg.scaleBy(x: 1, y: -1)
                    withCanvasRefResolver(DocResolver(seen)) { for l in seen.layers { drawElement(cg, .layer(l)) } }
                })
            }
            // Quartz blurs a soft mask by a third of a pixel where it draws it
            // smaller than it is, so an edge of one may show through faintly.
            // A small letter's thin lines are a shade lighter from the page.
            let near = file == "masks" ? 100 : file == "text" ? 32 : 8
            let off = strays(page, canvas, near) + strays(canvas, page, near)
            // A thing with no fill draws nothing, and is for that.
            let empty = c["alpha"] as? Int == 0
            if off > 1 || empty == canvas.contains(where: { $0 < 250 }) { wrong.append("\(name): \(off) pixels differ") }
            compared += 1
        }
    }
    #expect(compared >= 202, "only \(compared) pages compared")
    #expect(wrong.isEmpty, "\(wrong.count) wrong of \(compared):\n\(wrong.joined(separator: "\n"))")
}

/// EXPORT.md, What is drawn: hidden layers and layers that are not for print,
/// looked for on the page as Quartz draws it.
@MainActor @Test func printLayersSaysWhichLayersArePrinted() throws {
    let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: fixtures.appendingPathComponent("print/which_layers.json"))) as? [String: Any])
    let marks = try #require(corpus["marks"] as? [String: [String: Any]])
    let svg = try String(contentsOf: fixtures.appendingPathComponent("svg/\(try #require(corpus["svg"] as? String))"), encoding: .utf8)
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count == 3)
    for c in cases {
        let which = try #require((c["print_layers"] as? String).flatMap(PrintLayers.init(rawValue:)))
        let doc = svgToDocument(svg).replacing(printPreferences: PrintPreferences(printLayers: which))
        let page = try overWhite { cg in
            let file = try #require(CGDataProvider(data: documentToPdf(doc) as CFData))
            let pdf = try #require(CGPDFDocument(file)?.page(at: 1))
            cg.translateBy(x: 0, y: 300 - pdf.getBoxRect(.mediaBox).height)
            cg.drawPDFPage(pdf)
        }
        let printed = try marks.filter { _, m in
            let at = try #require(m["at"] as? [Int]), i = (at[1] * 300 + at[0]) * 4
            return page[i..<(i + 3)].contains { $0 < 200 }
        }
        #expect(printed.keys.sorted() == c["printed"] as? [String], "\(which)")
    }
}

func overWhite(_ draw: (CGContext) throws -> Void) throws -> [UInt8] {
    let n = 300, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                    space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    cg.setFillColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1))
    cg.fill(CGRect(x: 0, y: 0, width: n, height: n))
    try draw(cg)
    let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
    return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
}

/// How many pixels of `a` are neither the colour `b` has there nor one between the
/// colours around it: an edge may be half a pixel off.
func strays(_ a: [UInt8], _ b: [UInt8], _ near: Int) -> Int {
    let n = 300
    return (0..<(n * n)).filter { i in
        (0..<3).contains { c in
            let v = Int(a[i * 4 + c])
            if abs(v - Int(b[i * 4 + c])) <= near { return false }
            let (x, y) = (i % n, i / n)
            var low = 255, high = 0
            for q in max(y - 1, 0)...min(y + 1, n - 1) { for p in max(x - 1, 0)...min(x + 1, n - 1) {
                let w = Int(b[(q * n + p) * 4 + c]); low = min(low, w); high = max(high, w)
            } }
            return v < low - near || v > high + near
        }
    }.count
}
