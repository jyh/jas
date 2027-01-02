import AppKit
import Testing
@testable import JasLib

/// `paint/outline_stroke.json` and the drawings of `paint/strokes.json`, read
/// from pixels: with every stroke a shape of its own (Outline Stroke,
/// STROKES.md) each looks as it did, and no stroke is left in it.
@MainActor @Test func anOutlinedStrokeLooksAsTheStroke() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    func corpus(_ data: Data) throws -> [String: Any] {
        try #require(try JSONSerialization.jsonObject(
            with: data) as? [String: Any])
    }
    let strokes = try corpus(Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/strokes.json"))), own = try corpus(Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/outline_stroke.json")))
    let cases = try #require(own["cases"] as? [[String: Any]]) + #require(strokes["cases"] as? [[String: Any]])
    let brushes = try #require(strokes["brushes"] as? [String: Any])
    #expect(cases.count >= 124, "the corpus shrank")
    let n = 300, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    func pixels(_ doc: Document) throws -> [UInt8] {
        let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                        space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
        try withCanvasRefResolver(DocResolver(doc)) { drawElement(cg, try #require(doc.layers[0].children.first)) }
        let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
        return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
    }
    let wrong = try withCanvasBrushRegistry {
        let before = canvasBrushLibrariesSnapshot()
        setCanvasBrushLibraries(brushes)
        defer { setCanvasBrushLibraries(before) }
        return try cases.compactMap { c -> String? in
            let name = c["name"] as? String ?? "", drawn = try #require(c["drawn"] as? String)
            let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>\(c["defs"] as? String ?? "")</defs><g>\(drawn)</g></svg>")
            let elem = try #require(doc.layers[0].children.first)
            guard let new = outlinedStroke(elem, DocResolver(doc), brushes: brushes) else {
                // Nothing of a stroke is seen in these.
                return name.hasSuffix("without_a_stroke") || name.hasSuffix("with_butt_caps") ? nil : "\(name): not outlined"
            }
            var left = false
            new.forEachPart { left = left || $0.stroke != nil }
            let a = try pixels(doc), b = try pixels(doc.replaceElement([0, 0], with: new))
            let inked = stride(from: 3, to: a.count, by: 4).filter { a[$0] > 0 }.count
            if c["not_on_the_mac"] != nil { return left ? "\(name): a stroke is left" : nil }
            // An edge is cut by a clip in one and drawn in the other, so there a pixel
            // may be covered a little more in one. What all of them differ by is less.
            let most = (0..<a.count).map { abs(Int(a[$0]) - Int(b[$0])) }.max() ?? 0
            let sum = (0..<a.count).reduce(0) { $0 + Int(a[$1]) - Int(b[$1]) }
            // Apple's canvas strokes a curve as straight pieces.
            let curved = c["curved"] as? Bool == true || name.contains("round")
            return inked >= 50 && most <= (curved ? 70 : 12) && abs(sum) <= inked * (curved ? 4 : 1) && !left ? nil
                : "\(name): a pixel differs by \(most), all together by \(sum), \(inked) inked\(left ? ", a stroke is left" : "")"
        }
    }
    #expect(wrong.isEmpty, "\(wrong.count) wrong:\n\(wrong.joined(separator: "\n"))")
}

/// `active_document.selection_has_stroke_to_outline`, by
/// `algorithms/has_stroke_to_outline.json`, and that the command does something
/// exactly where it says so.
@Test func hasStrokeToOutlineSaysWhereTheCommandWorks() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/algorithms/has_stroke_to_outline.json"))) as? [String: Any])
    let svg = try String(contentsOf: root.appendingPathComponent("test_fixtures/svg/\(try #require(data["svg"] as? String))"), encoding: .utf8)
    let cases = try #require(data["cases"] as? [[String: Any]])
    #expect(cases.count >= 11)
    for c in cases {
        let paths = try #require(c["selection"] as? [[Int]]), has = try #require(c["has"] as? Bool)
        let doc = svgToDocument(svg).replacing(selection: paths.map { ElementSelection.all($0) })
        #expect(Controller.hasStrokeToOutline(doc) == has, "\(paths)")
        let model = Model(document: doc)
        Controller(model: model).outlineStroke(brushes: [:])
        #expect((documentToTestJson(model.document) != documentToTestJson(doc)) == has, "\(paths): done")
    }
}

/// Outline Stroke joins 5 000 dashes or stamps and leaves a stroke of more as it
/// is. Rust `a_stroke_of_too_many_pieces_is_left`.
@Test func aStrokeOfTooManyPiecesIsLeft() throws {
    for (wears, long, done) in [
        ("stroke-dasharray=\"3 1\"", 4900, true), ("stroke-dasharray=\"3 1\"", 5100, false),
        ("stroke-dasharray=\"3 1 1 3\"", 4900, true), ("stroke-dasharray=\"3 1 1 3\"", 5100, false),
        ("stroke-dasharray=\"3 1\" data-jas-dash-align-anchors=\"true\"", 5100, false),
    ] {
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\"><path d=\"M0,0 L\(4 * long),0\" fill=\"none\" stroke=\"#ff0000\" \(wears)/></svg>")
        let new = outlinedStroke(try #require(doc.layers[0].children.first), DocResolver(doc), brushes: [:])
        #expect((new != nil) == done, "\(wears) along \(long)")
    }
    // Dashes a fiftieth as long as the line is wide, on a ring of 120 corners.
    let ring = (0..<120).map { i in
        let a = Double(i) * .pi / 60
        return String(format: "%@%.2f,%.2f ", i == 0 ? "M" : "L", 20 + 12 * cos(a), 20 + 12 * sin(a))
    }.joined()
    for (dash, done) in [("", true), ("stroke-dasharray=\"8 1 1 7 6\" data-jas-dash-align-anchors=\"true\"", false)] {
        let doc = svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\"><path d=\"\(ring)Z\" fill=\"none\" stroke=\"#ff0000\" stroke-width=\"96\" \(dash)/></svg>")
        let new = outlinedStroke(try #require(doc.layers[0].children.first), DocResolver(doc), brushes: [:])
        #expect((new != nil) == done, "\(dash)")
    }
}

/// A line too short to measure has no dashes to lay, wherever the pattern
/// begins. Rust `a_speck_of_a_line_is_not_dashed`.
@Test func aSpeckOfALineIsNotDashed() {
    let speck = DrawnLine(sides: [.line((10, 10), (10 + 1e-10, 10))], closed: false, cap: .round, at: (10, 10), way: (1, 0))
    for offset in [0.0, 1, 4] { #expect(dashesOf(speck, [3, 2], offset).count == 1, "from \(offset)") }
}

/// An arrowhead that covers nothing does not change how finely a thin line is
/// joined. Rust `what_is_empty_has_no_say`.
@Test func whatIsEmptyHasNoSay() {
    let pen = StrokePen(width: 0.02, join: .round, miter: 10)
    let line = strokePieces(linesOf([.moveTo(30, 150), .curveTo(x1: 30, y1: 30, x2: 180, y2: 30, x: 180, y: 150), .closePath], .round), pen)
    func with(_ beside: [Outline]) -> [PathCommand]? { strokeArea(StrokeCovering(line: line, beside: beside), pen.width)?.toPath() }
    #expect(with([.evenOdd([])]) == with([]))
}
