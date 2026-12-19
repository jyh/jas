import AppKit
import Testing
@testable import JasLib

private let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent()

/// `paint/blend.json`, read from pixels: a thing is blended once, as a whole
/// (OPACITY.md, Blending). Rust's readers of both corpora share
/// `document/paint.rs`'s `blend_corpus`.
@Test func aThingIsBlendedOnceAsAWhole() throws {
    try drawsAsItSays(Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/blend.json")), atLeast: 35)
}

/// `paint/faded.json`, read from pixels: and faded once, as a whole (Fading).
@Test func aThingIsFadedOnceAsAWhole() throws {
    try drawsAsItSays(Data(contentsOf: root.appendingPathComponent("test_fixtures/paint/faded.json")), atLeast: 58)
}

private func drawsAsItSays(_ file: Data, atLeast floor: Int) throws {
    let corpus = try #require(try JSONSerialization.jsonObject(with: file) as? [String: Any])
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
    #expect(read >= floor, "the corpus shrank: \(read)")
}

/// What is drawn apart and put down once: what blends or fades, and may paint
/// one place twice; a group round one thing is that thing. Rust's
/// `what_is_drawn_apart`, row for row.
@Test func whatIsDrawnApart() {
    func square(_ stroke: Stroke?, _ opacity: Double = 1, _ mode: BlendMode = .normal) -> Element {
        .rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: .black), stroke: stroke, opacity: opacity, blendMode: mode))
    }
    let one = square(nil), both = square(Stroke(color: .black, width: 2))
    let group = { (of: [Element]) in Element.group(Group(children: of)) }
    for (name, elem, plain, faded, blended) in [
        ("one paint", one, false, false, false), ("a stroke over a fill", both, false, true, true),
        ("an empty group", group([]), false, false, true), ("a group round one paint", group([one]), false, false, true),
        ("a group round one of two", group([both]), false, true, true), ("a group round a group of two", group([group([one, one])]), false, true, true),
        ("a group round one that blends", group([square(nil, 1, .multiply)]), false, true, true),
    ] {
        func seen(_ opacity: Double, _ mode: BlendMode, _ vis: Visibility) -> Bool {
            isDrawnApart(elem.withCommon(opacity: opacity, blendMode: mode), vis, NullResolver())
        }
        #expect([seen(1, .normal, .preview), seen(0.5, .normal, .preview), seen(1, .multiply, .preview)] == [plain, faded, blended], "\(name)")
        #expect(!seen(0.5, .multiply, .outline), "\(name): an outline")
    }
}

/// The box a thing paints in is no smaller than what it paints (the corpora see
/// to that) and no larger than its stroke can reach. Rust's
/// `the_box_a_thing_paints_in`, row for row.
@Test func theBoxAThingPaintsIn() throws {
    func st(_ width: Double) -> Stroke { Stroke(color: .black, width: width, miterLimit: 4) }
    func square(_ s: Stroke?, _ t: Transform? = nil, _ v: Visibility = .preview) -> Element {
        .rect(Rect(x: 10, y: 20, width: 30, height: 40, fill: Fill(color: .black), stroke: s, transform: t, visibility: v))
    }
    func group(_ of: [Element], _ t: Transform? = nil) -> Element { .group(Group(children: of, transform: t)) }
    func scaled(_ strokes: Bool) -> Element { .live(.transformed(TransformedElem(child: square(st(2)), matrix: .scale(3, 3), scaleStrokes: strokes))) }
    func round(_ r: Double) -> BBox { (10 - r, 20 - r, 30 + 2 * r, 40 + 2 * r) }
    func three(_ r: Double) -> BBox { (30 - r, 60 - r, 90 + 2 * r, 120 + 2 * r) }
    let turn = Transform(a: 0, b: 1, c: -1, d: 0, e: 100, f: 0)
    let bar = Element.rect(Rect(x: -5, y: 30, width: 1, height: 100, fill: Fill(color: .black)))
    let rows: [(String, Element, Double, BBox)] = [
        ("a fill", square(nil), 1, round(0)), ("a stroke", square(st(2)), 1, round(8)),
        ("a stroke in what is scaled", square(st(2)), 0.25, round(32)),
        ("a scaled stroke, as wide as it was", square(st(2), .scale(3, 3)), 1, three(8)),
        ("a turned fill", square(nil, turn), 1, (40, 10, 40, 30)),
        ("a group", group([square(st(2)), bar]), 1, (-5, 12, 53, 118)),
        ("a scaled group", group([square(st(2))], .scale(3, 3)), 1, three(8)), ("an empty group", group([]), 1, (0, 0, 0, 0)),
        ("what the Scale tool scaled", scaled(false), 1, three(8)), ("its stroke too", scaled(true), 1, three(24)),
        ("a head at twice its size", square(Stroke(color: .black, width: 2, miterLimit: 1, endArrow: .simpleArrow, endArrowScale: 200)), 1, round(30)),
    ]
    for (name, e, above, want) in rows {
        let b = try #require(paintedBox(e, above: above, NullResolver()), "\(name): not known")
        #expect([b.x - want.x, b.y - want.y, b.width - want.width, b.height - want.height].allSatisfy { abs($0) < 1e-9 }, "\(name): \(b), want \(want)")
    }
    let bend: [PathCommand] = [.moveTo(0, 0), .quadTo(x1: 5, y1: 9, x: 9, y: 0)]
    let more: [([PathCommand], Bool)] = [
        ([], true), ([.smoothQuadTo(18, 0)], false), ([.smoothCurveTo(x2: 17, y2: 9, x: 18, y: 0)], false),
        ([.arcTo(rx: 5, ry: 5, rotation: 0, largeArc: false, sweep: true, x: 18, y: 0)], false),
    ]
    for (last, known) in more {
        let box = paintedBox(.path(Path(d: bend + last, fill: Fill(color: .black), fillRule: .nonzero)), above: 1, NullResolver())
        #expect((box != nil) == known, "\(last)")
    }
    #expect(paintedBox(group([square(nil), square(nil, nil, .outline)]), above: 1, NullResolver()) == nil, "a hairline is as wide as the view makes it")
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
