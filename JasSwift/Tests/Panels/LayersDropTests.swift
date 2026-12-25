import Testing
@testable import JasLib

// The Layers panel's drag-and-drop (`LayersPanel.dropped`), row 306.
//
// The M9 blind sitting (2026-11-28) crashed the control build on one drag:
// with Window B1 selected, he dragged Window B2 below Wall B. The drop moved
// B2 out of its group and left the canvas selection's PATH as it was, so the
// selection pointed through Wall B (a rect) and `Document.getElement`
// trapped (EXC_BREAKPOINT) in the Fill/Stroke widget's next redraw. The
// fork kept the selection on Window B1, which he noted as expected.

private func r(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 1, height: 1)) }
private func g(_ children: [Element]) -> Element { .group(Group(children: children)) }

/// Block B of the sitting's fixture (m9-street.svg), each leaf told apart by
/// its x: [0,0] Block B = [Wall B (x 100), Windows B [B1 (1), B2 (2), B3 (3)],
/// Door B (200)].
private func blockB(selecting paths: [ElementPath]) -> Document {
    Document(layers: [Layer(children: [g([r(100), g([r(1), r(2), r(3)]), r(200)])])],
             selection: paths.map { ElementSelection.all($0) })
}

private func x(_ e: Element?) -> Double? {
    if case .rect(let rect)? = e { return rect.x }
    return nil
}

/// The x of each selected element, in selection order; nil where a selected
/// path no longer resolves (the shape that trapped).
private func selectedXs(_ doc: Document) -> [Double?] {
    doc.selection.map { x(doc.tryGetElement($0.path)) }
}

@Test func theM9DragKeepsTheCanvasSelectionOnItsElement() throws {
    let before = blockB(selecting: [[0, 0, 1, 0]])          // Window B1
    let out = try #require(LayersPanel.dropped(before, src: [0, 0, 1, 1], onto: [0, 0, 0]))
    #expect(selectedXs(out) == [1], "the selection must still be Window B1, at its new path")
    // Window B2 left Windows B and sits in Block B beside Wall B.
    #expect(x(out.tryGetElement([0, 0, 0])) == 100 || x(out.tryGetElement([0, 0, 1])) == 100)
    if selectedXs(out).allSatisfy({ $0 != nil }) {
        // The reader that trapped in the sitting answers instead.
        #expect(selectionFillSummary(out) == .uniform(nil))
    }
}

@Test func aSelectedElementThatIsDraggedStaysSelectedWhereItLands() throws {
    let before = blockB(selecting: [[0, 0, 1, 1]])          // Window B2, the one dragged
    let out = try #require(LayersPanel.dropped(before, src: [0, 0, 1, 1], onto: [0, 0, 0]))
    #expect(selectedXs(out) == [2])
}

@Test func everySelectedElementKeepsItsSelectionThroughADrop() throws {
    // B1, B3 and Door B: one before the source, one after it in the same
    // group, and one in a later sibling of the source's group.
    let before = blockB(selecting: [[0, 0, 1, 0], [0, 0, 1, 2], [0, 0, 2]])
    let out = try #require(LayersPanel.dropped(before, src: [0, 0, 1, 1], onto: [0, 0, 0]))
    #expect(Set(selectedXs(out).compactMap { $0 }) == [1, 3, 200])
    #expect(selectedXs(out).count == 3)
}

@Test func aTargetInsideALaterSiblingOfTheSourceIsReadAfterTheRemoval() throws {
    // Drag Wall B onto Window B3's row: removing Wall B moves Windows B from
    // [0,0,1] to [0,0,0], so the target is Window B3 at [0,0,0,2] by then.
    let before = blockB(selecting: [[0, 0, 2]])             // Door B
    let out = try #require(LayersPanel.dropped(before, src: [0, 0, 0], onto: [0, 0, 1, 2]))
    let windows = try #require(out.tryGetElement([0, 0, 0]))
    guard case .group(let grp) = windows else {
        Issue.record("Windows B should be Block B's first child after the drop: \(windows)")
        return
    }
    #expect(grp.children.compactMap { x($0) }.sorted() == [1, 2, 3, 100],
            "Wall B lands inside Windows B")
    #expect(selectedXs(out) == [200], "Door B stays selected")
}

/// Row 359: a shape dropped on a top-level LAYER row would land at the root,
/// where only layers live (layers.yaml, Drag-and-Drop: "elements cannot be
/// dragged to the root level unless they are layers"). The app trapped there,
/// read live on main 5cb7c1ae: `insertElementAfter` "Inserting at layer level
/// requires a .layer element", under `performDrop`. The drop is refused
/// instead. Where such a drop SHOULD land (the web drops it into the layer)
/// is the landing rule, row 310's.
@Test func aShapeDroppedOnALayerRowIsRefusedNotLandedAtTheRoot() {
    let before = Document(layers: [Layer(children: [r(1)]), Layer(children: [r(2)])],
                          selection: [ElementSelection.all([1, 0])])
    #expect(LayersPanel.dropped(before, src: [1, 0], onto: [0]) == nil,
            "a shape on another layer's row would land at the root")
    #expect(LayersPanel.dropped(before, src: [1, 0], onto: [1]) == nil,
            "a shape on its own layer's row would land at the root")
    // The control: a LAYER dropped on a layer row still moves, since layers live at the root.
    #expect(LayersPanel.dropped(before, src: [1], onto: [0]) != nil)
}

@Test func aRefusedDropChangesNothing() {
    let before = blockB(selecting: [[0, 0, 1, 0]])
    #expect(LayersPanel.dropped(before, src: [0, 0, 1], onto: [0, 0, 1, 0]) == nil,
            "a group cannot drop into its own child")
    #expect(LayersPanel.dropped(before, src: [0, 0, 0], onto: [0, 0, 0]) == nil)
}

/// No operation of the shared corpus selects single points, so `moved` is
/// asked for them here. Twin: Rust
/// `an_element_with_some_points_selected_keeps_them_through_a_move`.
@Test func anElementWithSomePointsSelectedKeepsThemThroughAMove() throws {
    let before = blockB(selecting: []).replacing(selection: [.partial([0, 0, 1, 1], [1, 2])])
    guard case .moved(let out, let landed) = LayersPanel.moved(before, [[0, 0, 1, 1]], under: [0, 0], at: 0) else {
        Issue.record("it may move")
        return
    }
    #expect(landed == [[0, 0, 0]])
    #expect(out.selection.map(\.path) == [[0, 0, 0]])
    #expect(out.selection.map(\.kind) == [.partial(SortedCps([1, 2]))])
}
