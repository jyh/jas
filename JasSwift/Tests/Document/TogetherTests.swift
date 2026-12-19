import Testing
import Foundation
@testable import JasLib

// An original and its live copies, moved together (Together.swift). Twin of the
// arms in Rust `document/together.rs`; the shared cases are in
// `operations/move_transform_aware.json` and `paste_live_copies.json`.

private func eightThings() throws -> Document {
    let f = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("test_fixtures/svg/originals_and_copies.svg")
    return svgToDocument(try String(contentsOf: f, encoding: .utf8))
}

/// Where each member of the first layer is drawn on the page.
private func boxes(_ d: Document) throws -> [BBox] {
    try d.layers[0].children.indices.map { try #require(elementEvaluatedBBox(d, [0, $0])) }
}

/// Whatever is selected, everything selected goes as far as it is dragged: every
/// choice of the eight things in `originals_and_copies.svg`.
@Test func everythingSelectedGoesAsFarAsItIsDragged() throws {
    let doc = try eightThings(), before = try boxes(doc), n = before.count
    #expect(n == 8)
    for which in 1..<(1 << n) {
        let model = Model(document: doc.replacing(selection: (0..<n).filter { which >> $0 & 1 == 1 }.map { .all([0, $0]) }))
        Controller(model: model).moveSelection(dx: 12, dy: -7)
        for (i, (a, b)) in zip(before, try boxes(model.document)).enumerated() where which >> i & 1 == 1 {
            #expect(abs(b.x - a.x - 12) < 1e-9 && abs(b.y - a.y + 7) < 1e-9, "selected \(String(which, radix: 2)): \(i) went from \(a) to \(b)")
        }
    }
}

/// Align puts an original and its copies on one edge.
@Test func alignPutsCopiesWhereItPutsOriginals() throws {
    let model = Model(document: try eightThings().replacing(selection: [0, 1, 2, 6, 7].map { .all([0, $0]) }))
    for (op, edge) in [("align_bottom", { $0.y + $0.height }), ("align_right", { $0.x + $0.width })] as [(String, (BBox) -> Double)] {
        applyAlignOperation(model: model, store: model.stateStore, op: op)
        let at = try boxes(model.document)
        for i in [1, 2, 6, 7] { #expect(abs(edge(at[i]) - edge(at[0])) < 1e-9, "\(op): \(i)") }
        let there = model.document
        applyAlignOperation(model: model, store: model.stateStore, op: op)
        #expect(model.document.layers == there.layers, "\(op) again")
    }
}

/// A corner of the original moved is no move of the original: its copy, dragged
/// whole, goes as far as it is dragged.
@Test func aCornerOfAnOriginalBringsItsCopyNothing() throws {
    let model = Model(document: try eightThings().replacing(selection: [.partial([0, 0], [0]), .all([0, 1])]))
    Controller(model: model).moveSelection(dx: 12, dy: -7)
    #expect(model.document.getElement([0, 1]).transform == Transform.identity.translated(42, -7))
}

/// An artboard carries a pair as it carries two shapes.
@Test func anArtboardCarriesCopiesWithTheirOriginals() throws {
    let page = Artboard(id: "aaa00001", name: "Artboard 1", x: -50, y: -50, width: 900, height: 900)
    let doc = try eightThings().replacing(artboards: [page]), before = try boxes(doc)
    let model = Model(document: doc), store = StateStore()
    model.capturePreviewSnapshot()
    store.setTool("artboard", "hit_artboard_id", "aaa00001")
    runEffects([["doc.artboard.move_apply": ["press_x": "0", "press_y": "0", "cursor_x": "80", "cursor_y": "30", "shift_held": "false"]]],
               ctx: [:], store: store, platformEffects: buildYamlToolEffects(model: model))
    for (i, (a, b)) in zip(before, try boxes(model.document)).enumerated() {
        #expect(abs(b.x - a.x - 80) < 1e-9 && abs(b.y - a.y - 30) < 1e-9, "\(i) went from \(a) to \(b)")
    }
}
