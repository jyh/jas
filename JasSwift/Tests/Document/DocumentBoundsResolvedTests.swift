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

/// The union keeps its EXTREMES (min x, min y, max x, max y) and takes the width
/// and height once, at the end, as `resolvedChildrenBounds` does one level down
/// and as the reference's `Document.bounds` does. A running (x, y, w, h) re-derives
/// each max as x + width, and from the third occupied layer on that can land an
/// ulp off: here 35.925 + 175.425 = 211.35000000000002 at the third layer, so the
/// width read 190.50000000000003 where the extremes give 211.35 - 20.85 = 190.5.
/// The boxes are `three_layer_row.svg`'s in pt (each survives the test-JSON round
/// trip, so the reference reads the same doubles). Fit in Window frames this box
/// (`documentBounds`), so the shared corpus case
/// `fit_in_window_unions_three_layers_by_their_extremes` pins the same law.
@Test func documentBoundsKeepsTheUnionsExtremes() {
    let doc = Document(layers: [
        Layer(children: [.rect(Rect(x: 35.925, y: 0, width: 25.125, height: 30))]),
        Layer(children: [.rect(Rect(x: 132.075, y: 0, width: 79.275, height: 30))]),
        Layer(children: [.rect(Rect(x: 20.85, y: 0, width: 30.375, height: 30))]),
    ])
    #expect(box(doc.bounds) == [20.85, 0, 190.5, 30],
            "the width is the extremes' difference, 190.5, not a re-derived max's")
}
