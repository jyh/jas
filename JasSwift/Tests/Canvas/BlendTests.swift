import AppKit
import Testing
@testable import JasLib

/// `paint/blend.json`, read from pixels: a thing is blended once, as a whole
/// (OPACITY.md, Blending). Rust's readers share `document/paint.rs`'s
/// `blend_corpus`.
@Test func aThingIsBlendedOnceAsAWhole() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let corpus = try #require(try JSONSerialization.jsonObject(
        with: Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/blend.json"))) as? [String: Any])
    func open(_ body: String) -> Document {
        svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><g><rect width=\"100\" height=\"100\" fill=\"rgb(255,255,255)\" stroke=\"none\"/></g>\(body)</svg>")
    }
    let cover = open("<g><rect x=\"-500\" y=\"-500\" width=\"1000\" height=\"1000\" fill=\"rgb(255,255,255)\" stroke=\"none\"/></g>").getElement([1, 0])
    var read = 0
    for c in try #require(corpus["cases"] as? [[String: Any]]) {
        let name = try #require(c["name"] as? String), at = try #require(c["at"] as? [[Any]])
        let doc = open(try #require(c["svg"] as? String))
        var drawings = [(name, doc)]
        if c["unmasked"] == nil {
            let last = [doc.layers.count - 1, try #require(doc.layers.last).children.count - 1]
            let masked = withMask(doc.getElement(last), mask: Mask(subtreeElement: cover))
            drawings.append(("\(name), masked", doc.replaceElement(last, with: masked)))
        }
        // What Detach leaves of a live copy looks as the copy did.
        for (name, doc) in drawings {
            let last = [doc.layers.count - 1, try #require(doc.layers.last).children.count - 1]
            guard case .live(.reference) = doc.getElement(last) else { continue }
            let model = Model(document: doc)
            Controller(model: model).detach(last)
            if case .live = model.document.getElement(last) { Issue.record("\(name): not detached") }
            drawings.append(("\(name), detached", model.document))
        }
        for (name, doc) in drawings {
            let px = try blendPixels(doc)
            for p in at {
                // Pixels in the file, points on the page.
                let x = try #require(p[0] as? Int) * 3 / 4, y = try #require(p[1] as? Int) * 3 / 4, want = try #require(p[2] as? [Int])
                let got = (0..<3).map { Int(px[(y * 100 + x) * 4 + $0]) }
                #expect(zip(got, want).allSatisfy { abs($0 - $1) <= 3 }, "\(name): at \(x), \(y) \(got), want \(want)")
            }
            read += 1
        }
    }
    #expect(read >= 35, "the corpus shrank: \(read)")
}

/// An outline shows the shape and not its looks: a black hairline screened onto
/// a white page would be no line. Rust's twin is in `canvas/render.rs`.
@Test func anOutlineIsNotBlendedOnThePage() throws {
    let cover = Mask(subtreeElement: .rect(Rect(x: 0, y: 0, width: 100, height: 100, fill: Fill(color: .white))))
    for (stroke, mask) in [(nil, nil), (Stroke(color: .black), nil), (nil, cover)] as [(Stroke?, Mask?)] {
        let page = Element.rect(Rect(x: 0, y: 0, width: 100, height: 100, fill: Fill(color: .white)))
        // Outlined itself, and by the layer it is in: a mask is how much is seen
        // of a thing and not a part of the picture, so it is never outlined.
        for itself in [true, false] {
            let shape = Element.rect(Rect(x: 20, y: 20, width: 60, height: 40, fill: Fill(color: Color(r: 1, g: 0, b: 0)), stroke: stroke,
                                          visibility: itself ? .outline : .preview, blendMode: .screen, mask: mask))
            let px = try blendPixels(Document(layers: [Layer(children: [page]), Layer(children: [shape], visibility: itself ? .preview : .outline)]))
            let dark = stride(from: 0, to: px.count, by: 4).filter { px[$0] < 200 }.count
            #expect(dark > 100, "stroke \(stroke != nil), mask \(mask != nil), itself \(itself): \(dark) dark pixels")
        }
    }
}

/// A mask, which a file does not hold yet, goes where the mode goes when a copy
/// is detached: on the original when it has none and stands plainly, or on a
/// group round it. Rust's twin is `detach_keeps_the_copys_mask`.
@Test func detachKeepsTheCopysMask() throws {
    func mask(_ x: Double) -> Mask { Mask(subtreeElement: .rect(Rect(x: x, y: 0, width: 5, height: 5))) }
    for (ownMask, ownTurn, inAGroup) in [(nil, nil, false), (mask(1), nil, true), (nil, Transform.rotate(20), true)] as [(Mask?, Transform?, Bool)] {
        let original = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, transform: ownTurn, mask: ownMask, id: "o"))
        let copy = withMask(.live(.reference(ReferenceElem(target: ElementRef("o"), name: nil))), mask: mask(2))
        let model = Model(document: Document(layers: [Layer(children: [copy])], symbols: [original]))
        Controller(model: model).detach([0, 0])
        let left = try #require(model.document.layers[0].children.first)
        #expect(left.mask == mask(2))
        guard case .group(let g) = left else { #expect(!inAGroup); continue }
        #expect(inAGroup && g.children[0].mask == ownMask && g.children[0].transform == ownTurn)
    }
}

private func blendPixels(_ doc: Document) throws -> [UInt8] {
    let n = 100, srgb = try #require(CGColorSpace(name: CGColorSpace.sRGB))
    let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                    space: srgb, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
    withCanvasRefResolver(DocResolver(doc)) { for layer in doc.layers { drawElement(cg, .layer(layer)) } }
    let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
    return Array(UnsafeBufferPointer(start: px, count: n * n * 4))
}
