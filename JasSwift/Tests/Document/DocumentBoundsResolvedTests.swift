import Foundation
import Testing
@testable import JasLib

// `Document.bounds` is the box the SVG writer puts in the root `viewBox`, and
// Rust's `Document::bounds` (document/document.rs) is one law for both that and
// Fit in Window: each layer's RESOLVED bounds (a symbol instance measures its
// target), and a layer or element that occupies nothing contributes nothing.
// Swift's Fit in Window path (`documentBounds`) already had that law; this
// property folded every layer's resolver-less box, so an empty layer pulled the
// export's viewBox back to the origin. These are Rust's arms (evaluated_bounds.rs
// FITPHANTOM) on the property, plus the empty layer, which no port pinned.

private let farRect = Element.rect(Rect(x: 100, y: 100, width: 50, height: 50))

private func box(_ b: BBox) -> [Double] { [b.x, b.y, b.width, b.height] }

private func viewBox(_ svg: String) -> String? {
    guard let r = svg.range(of: "viewBox=\"") else { return nil }
    let rest = svg[r.upperBound...]
    guard let end = rest.firstIndex(of: "\"") else { return nil }
    return String(rest[..<end])
}

@Test func documentBoundsSkipsAnEmptyLayerFirstOrLast() {
    let first = Document(layers: [Layer(children: []), Layer(children: [farRect])])
    let last = Document(layers: [Layer(children: [farRect]), Layer(children: [])])
    #expect(box(first.bounds) == [100, 100, 50, 50],
            "an empty layer occupies nothing; it must not pull the box to the origin")
    #expect(box(last.bounds) == [100, 100, 50, 50])
}

@Test func documentBoundsOfOnlyEmptyLayersIsTheZeroBox() {
    let doc = Document(layers: [Layer(children: []), Layer(children: [])])
    #expect(box(doc.bounds) == [0, 0, 0, 0])
}

/// Twin of Rust's `document_bounds_must_not_invent_a_point_at_the_origin`.
@Test func documentBoundsMeasuresAnInstanceByItsTarget() {
    let master = Element.rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1"))
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    let doc = Document(layers: [Layer(children: [instance])], symbols: [master])
    #expect(box(doc.bounds) == [5, 7, 10, 20])
}

/// Twin of Rust's `document_bounds_union_skips_what_resolves_to_nothing`.
@Test func documentBoundsSkipsWhatResolvesToNothing() {
    let master = Element.rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1"))
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    let dangling = Element.live(.reference(ReferenceElem(
        target: ElementRef("gone"), name: nil, id: "i2")))
    let far = Element.rect(Rect(x: 100, y: 100, width: 10, height: 10))
    let doc = Document(layers: [Layer(children: [instance, dangling, far])],
                       symbols: [master])
    #expect(box(doc.bounds) == [5, 7, 105, 103])
}

/// What a user sees: the exported viewBox of a document with an empty layer is
/// the viewBox of the same artwork without it. Control: the two documents' viewBoxes
/// are read (non-nil) before they are compared.
@Test func svgViewBoxIgnoresAnEmptyLayer() {
    let withEmpty = documentToSvg(Document(
        layers: [Layer(children: []), Layer(children: [farRect])], artboards: []))
    let without = documentToSvg(Document(layers: [Layer(children: [farRect])], artboards: []))
    let a = viewBox(withEmpty), b = viewBox(without)
    #expect(a != nil && b != nil, "both documents carry a viewBox")
    #expect(a == b, "viewBox with an empty layer \(a ?? "nil"), without \(b ?? "nil")")
}

/// One law: Fit in Window's box and the export's box agree on every shape above.
@Test func fitInWindowBoxAndDocumentBoundsAreOneLaw() {
    let master = Element.rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1"))
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    let docs = [
        Document(layers: [Layer(children: []), Layer(children: [farRect])]),
        Document(layers: [Layer(children: [instance])], symbols: [master]),
        Document(layers: [Layer(children: [])]),
    ]
    for (i, doc) in docs.enumerated() {
        let f = documentBounds(doc)
        #expect([f.x, f.y, f.w, f.h] == box(doc.bounds), "document \(i)")
    }
}
