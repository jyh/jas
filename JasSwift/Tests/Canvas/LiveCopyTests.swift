import AppKit
import os
import Testing
@testable import JasLib

/// `paint/live_copies.json`: a live copy is drawn, measured, hit and printed as
/// the same drawing without one is (SYMBOLS.md §3). Rust's readers are
/// `a_live_copy_is_what_its_original_is` and, in pixels, `canvas/render.rs`.
@Test func aLiveCopyIsWhatItsOriginalIs() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/live_copies.json"))) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 27, "the live-copy corpus lost cases: \(cases.count)")
    for c in cases {
        let name = c["name"] as? String ?? ""
        func open(_ body: String) throws -> Document {
            svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\" viewBox=\"0 0 400 400\"><defs>\(try #require(c["defs"] as? String))</defs><g>\(body)</g></svg>")
        }
        var copy = try open(#require(c["copy"] as? String))
        if let hex = c["fill"] as? String {
            copy = copy.replaceElement([0, 0], with: withFill(copy.getElement([0, 0]), fill: Fill(color: try #require(Color.fromHex(hex)))))
        }
        var twin = try open(#require(c["same_as"] as? String))
        if let artwork = c["mask"] as? String {
            let mask = Mask(subtreeElement: try open(artwork).getElement([0, 0]), clip: true, invert: false)
            copy = copy.replaceElement([0, 0], with: withMask(copy.getElement([0, 0]), mask: mask))
            twin = twin.replaceElement([0, 0], with: withMask(twin.getElement([0, 0]), mask: mask))
        }
        guard case .live(.reference) = try #require(copy.layers[0].children.first) else {
            Issue.record("\(name): the reader kept no live copy, so this case tests nothing"); continue
        }
        if case .live = try #require(twin.layers[0].children.first) { Issue.record("\(name): the twin holds one too") }

        let a = try pixels(copy), b = try pixels(twin)
        let inked = stride(from: 3, to: b.count, by: 4).filter { b[$0] > 0 }.count
        let off = zip(a, b).filter { abs(Int($0) - Int($1)) > 2 }.count
        #expect(inked >= 50 && off == 0, "\(name): \(off) bytes differ, \(inked) pixels inked")
        // What Detach leaves looks as the copy did.
        let model = Model(document: copy)
        Controller(model: model).detach([0, 0])
        #expect(model.document.layers != copy.layers, "\(name): not detached")
        let d = zip(try pixels(model.document), b).filter { abs(Int($0) - Int($1)) > 2 }.count
        #expect(d == 0, "\(name), detached: \(d) bytes differ")

        if c["drawn_only"] != nil { continue }
        let box = { (d: Document) in resolvedBoundsWith(.layer(d.layers[0]), DocResolver(d)) { $0.bounds } }
        let p = try #require(box(copy), "\(name): no box"), q = try #require(box(twin))
        let far = max(abs(p.x - q.x), abs(p.y - q.y), abs(p.width - q.width), abs(p.height - q.height))
        #expect(far < 1e-6, "\(name): box \(p), twin \(q)")

        let hits = { (d: Document) -> [Int] in
            let registration = registerDocument(d)
            defer { _ = registration }
            return (0..<3600).filter { if case .null = docHitTest(Double(4 * ($0 % 60) + 1), Double(4 * ($0 / 60) + 1)) { return false }; return true }
        }
        let (h, k) = (hits(copy), hits(twin))
        #expect(k.count > 3 && h == k, "\(name): hit at \(h.count) points, the twin at \(k.count)")

        let (u, v) = (try printed(copy), try printed(twin))
        // Neither a gradient nor a live shape is printed yet.
        let shown = !["a_gradient", "a_compound_shape"].contains(name)
        #expect(u == v && v.contains { $0 != 0 } == shown, "\(name): printed")
    }
}

/// A live copy that stands inside its own original stops there, in every reader.
@Test func anOriginalThatDrawsItselfEnds() throws {
    let me = ElementRef("o")
    let loop = Element.group(Group(children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: .black))),
                                              .live(.reference(ReferenceElem(target: me, name: nil)))], id: "o"))
    let doc = Document(layers: [Layer(children: [.live(.reference(ReferenceElem(target: me, name: nil)))])], symbols: [loop])
    #expect(try pixels(doc).contains { $0 > 0 })
    let box = try #require(resolvedBoundsWith(.layer(doc.layers[0]), DocResolver(doc)) { $0.bounds })
    #expect(box.width == 10 && box.height == 10)
    let registration = registerDocument(doc)
    defer { _ = registration }
    #expect(docHitTest(5, 5) == .path([0, 0]))
    #expect(!documentToPdf(doc).isEmpty)
    #expect(elementIntersectsRectWith(doc.layers[0].children[0], 1, 1, 2, 2, DocResolver(doc)))

    // The same through a scale that keeps strokes, which maps what the copy draws.
    let kept = { (e: Element) in Element.live(.transformed(TransformedElem(child: e, matrix: .scale(2, 2), scaleStrokes: false))) }
    let again = Element.group(Group(children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: .black))),
                                               kept(.live(.reference(ReferenceElem(target: me, name: nil))))], id: "o"))
    let nested = Document(layers: [Layer(children: [kept(.live(.reference(ReferenceElem(target: me, name: nil))))])], symbols: [again])
    #expect(try pixels(nested).contains { $0 > 0 })
    #expect(!documentToPdf(nested).isEmpty)
    #expect(paintedBox(nested.layers[0].children[0], DocResolver(nested)) != nil)
}

/// Two paints at once, on two threads, each look their own copies up.
@Test func twoPaintsAtOnceKeepTheirOwnOriginals() throws {
    let drawings = [Color(r: 1, g: 0, b: 0), Color(r: 0, g: 0, b: 1)].map { colour in
        Document(layers: [Layer(children: [.live(.reference(ReferenceElem(target: ElementRef("o"), name: nil)))])],
                 symbols: [.rect(Rect(x: 0, y: 0, width: 300, height: 300, fill: Fill(color: colour), id: "o"))])
    }
    let wrong = OSAllocatedUnfairLock(initialState: 0)
    DispatchQueue.concurrentPerform(iterations: 64) { i in
        let px = (try? pixels(drawings[i % 2])) ?? []
        let right = px.count == 360_000 && px[0] == (i % 2 == 0 ? 255 : 0) && px[2] == (i % 2 == 0 ? 0 : 255)
        if !right { wrong.withLock { $0 += 1 } }
    }
    let count = wrong.withLock { $0 }
    #expect(count == 0, "\(count) of 64 paints took another's original, or none")
}

private func pixels(_ doc: Document) throws -> [UInt8] {
    let n = 300
    let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
    withCanvasRefResolver(DocResolver(doc)) { drawElement(cg, doc.layers[0].children[0]) }
    let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
    return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
}

/// The printed page, as pixels: a PDF's own bytes hold its date.
func printed(_ doc: Document) throws -> [UInt8] {
    let provider = try #require(CGDataProvider(data: documentToPdf(doc) as CFData))
    let page = try #require(CGPDFDocument(provider)?.page(at: 1))
    let n = 300
    let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    // The top of the page, where the drawings are; a page's zero is its foot.
    cg.translateBy(x: 0, y: CGFloat(n) - page.getBoxRect(.mediaBox).height)
    cg.drawPDFPage(page)
    let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
    return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
}
