import Foundation
import Testing
@testable import JasLib

// What lies around that something can catch on (specification/SNAPPING.md, *On
// what*). Twin of the tests in Rust `document/snap.rs`.

private func rect(_ x: Double, stroke: Stroke? = nil, locked: Bool = false, _ visibility: Visibility = .preview) -> Element {
    .rect(Rect(x: x, y: 10, width: 10, height: 20, stroke: stroke, locked: locked, visibility: visibility))
}

/// A rect at 100; a group of one at 200, one at 300 and a hidden one at 400; a
/// hidden one at 500; and in a locked layer a locked one at 600.
private func drawing(_ selection: Selection = []) -> Document {
    let group = Element.group(Group(children: [rect(200), rect(300), rect(400, .invisible)]))
    return Document(layers: [
        Layer(name: "1", children: [rect(100), group, rect(500, .invisible)]),
        Layer(name: "2", children: [rect(600, locked: true)], locked: true),
    ], selection: selection, artboards: [])
}

private func look(
    _ doc: Document, _ moving: [ElementPath] = [], copy: Bool = false, entered: ElementPath? = nil,
    right: Double = 1000, painted: Bool = false
) -> SnapLook {
    SnapLook(doc: doc, moving: moving, copy: copy, entered: entered, window: SnapEdges(0, 0, right, 1000),
             snapping: Snapping(reach: 8, painted: painted), points: true)
}

/// The left edges of the things.
private func lefts(_ look: SnapLook) -> [Double] {
    look.around().upright.enumerated().filter { $0.offset % 3 == 0 }.map(\.element.at)
}

/// The left edges of the shapes that give points.
private func pointed(_ look: SnapLook) -> [Double] {
    Set(look.around().points.map(\.x).filter { $0.truncatingRemainder(dividingBy: 100) == 0 }).sorted()
}

@Test func whatIsSeenCountsAndAGroupIsOneThing() {
    let doc = drawing()
    #expect(lefts(look(doc)) == [100, 200, 600] && pointed(look(doc)) == [100, 200, 300, 600])
    // The hidden member does not make the group's box wider.
    #expect(look(doc).around().upright[5].at == 310)
    // Out of the window nothing counts.
    #expect(lefts(look(doc, right: 250)) == [100, 200] && pointed(look(doc, right: 250)) == [100, 200])
}

@Test func whatMovesGivesNothingButToItsCopy() {
    let doc = drawing()
    #expect(lefts(look(doc, [[0, 0]])) == [200, 600] && pointed(look(doc, [[0, 0]])) == [200, 300, 600])
    #expect(lefts(look(doc, [[0, 0]], copy: true)) == [100, 200, 600])
    #expect(look(doc, [[0, 0], [0, 1, 1]]).moved() == SnapEdges(100, 10, 310, 30))
    // Out of a group: its other members are things by themselves. So in one that
    // a person has entered.
    #expect(lefts(look(doc, [[0, 1, 0]])) == [100, 300, 600])
    #expect(lefts(look(doc, entered: [0, 1])) == [100, 200, 300, 600])
}

@Test func thePointsThatStayCountAndTheShapeDoesNot() {
    // The two left corners are pulled.
    let around = look(drawing([.partial([0, 0], [0, 3])]), [[0, 0]]).around()
    let ofTheFirst = around.points.filter { $0.x < 150 }
    #expect(ofTheFirst.count == 2 && ofTheFirst.allSatisfy { $0.x == 110 })
    #expect(around.upright.allSatisfy { $0.at > 150 })
}

/// A group that was pulled at its box stands in a transformed element.
@Test func thePointsInAPulledGroupCountWhereTheyAreSeen() {
    let group = Element.group(Group(children: [rect(200), rect(400, .invisible)]))
    let pulled = Element.live(.transformed(TransformedElem(child: group, matrix: Transform(a: 2), scaleStrokes: false)))
    let points = look(Document(layers: [Layer(name: "1", children: [pulled])], artboards: [])).around().points
    #expect(points.map(\.x) == [400, 420, 420, 400] && points.map(\.y) == [10, 10, 30, 30])
}

@Test func theWidthOfTheLineCountsOnlyWhenItIsAskedFor() {
    let doc = Document(layers: [Layer(name: "1", children: [rect(100, stroke: Stroke(color: .black, width: 4))])], artboards: [])
    #expect(look(doc).around().upright[0].at == 100)
    #expect(look(doc, painted: true).around().upright[0].at == 98)
}
