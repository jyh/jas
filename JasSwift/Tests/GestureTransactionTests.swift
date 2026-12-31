import Testing
import Foundation
@testable import JasLib

// A pointer gesture is one transaction (row 526). What a whole drag leaves is
// the gesture corpus's (`one_drag_one_step.json`, and the law over every drag);
// these are the parts no document golden shows. Mirrors the arms of the same
// names in jas_dioxus/src/document/model.rs.

private func layers(_ n: Int) -> Document {
    Document(layers: (0..<n).map { _ in Layer(name: "A", children: []) })
}

/// A drag between two of its frames: the press took the snapshot, and one frame
/// has written unless `still`.
private func midDrag(still: Bool = false) -> Model {
    let m = Model()
    m.editDocument(layers(3))
    m.undo()
    #expect(m.canRedo && !m.canUndo && !m.isModified, "CONTROL: one edit to redo, nothing else")
    m.beginGesture()
    m.gestureEvent { m.snapshotTxn() }
    if !still { m.gestureEvent { m.editDocument(layers(2)) } }
    return m
}

@Test func theHistoryReadersSeeADragBeforeItsRelease() {
    for (still, undo, redo, modified) in [(true, false, true, false), (false, true, false, true)] {
        let m = midDrag(still: still)
        #expect([m.canUndo, m.canRedo, m.isModified, m.isInTxn] == [undo, redo, modified, false], "still: \(still)")
    }
}

@Test func aPressThatChangesNothingKeepsRedo() {
    let m = midDrag(still: true)
    m.endGesture()
    #expect(m.canRedo && !m.canUndo && m.journalHeadValue == 0)
}

@Test func savingDuringADragSavesTheDragSoFar() {
    let m = midDrag()
    m.markSaved()
    #expect(!m.isModified)
    m.gestureEvent { m.editDocument(layers(3)) }
    #expect(m.isModified, "the rest of the drag is not saved")
    m.endGesture()
    #expect(m.journalHeadValue == 2, "before the save, and after it")
    m.undo()
    #expect(m.document.layers.count == 2 && !m.isModified, "one Undo: the saved document")
}

@Test func aLostReleaseDoesNotSwallowTheNextEdit() {
    // The release never comes. An edit from a menu is its own step, and so is
    // the next drag.
    let m = midDrag()
    m.editDocument(layers(5))
    #expect(m.journalHeadValue == 2)
    m.gestureEvent { m.editDocument(layers(6)) }
    m.beginGesture()
    #expect(m.journalHeadValue == 3, "a press ends the gesture before it")
    m.gestureEvent { m.editDocument(layers(7)) }
    #expect(m.journalHeadValue == 4, "no doc.snapshot in this gesture: each edit is its own step")
}

@Test func redoAndAVersionLabelSettleTheDrag() {
    var m = midDrag()
    m.redo()
    #expect(m.document.layers.count == 2 && m.journalHeadValue == 1, "nothing to redo after the drag's edit")
    m = midDrag()
    m.labelVersion("v")
    #expect(m.journal.first?.label == "v" && m.versions.first?.journalHead == 1)
}

// A transaction still open, as a typing session's is until it ends (row 531).

@Test func anOpenEditCountsAsUnsaved() {
    let m = Model()
    m.beginTxn()
    #expect(!m.isModified && !m.canUndo, "opened, nothing written")
    m.setDocument(layers(2))
    #expect(m.isModified && m.canUndo)
    m.commitTxn()
    #expect(m.isModified && m.canUndo)
}

@Test func savingSavesWhatAnOpenTransactionHolds() {
    let m = Model()
    m.beginTxn()
    m.setDocument(layers(2))
    m.markSaved()
    #expect(!m.isModified, "it is in the file")
    m.beginTxn()
    m.setDocument(layers(3))
    m.commitTxn()
    #expect(m.isModified)
    m.undo()
    #expect(m.document.layers.count == 2 && !m.isModified, "one Undo: the saved document")
}

@Test func undoTakesBackAnOpenEditAndNoMore() {
    let m = Model()
    m.editDocument(layers(2))
    m.markSaved()
    m.beginTxn()
    m.setDocument(layers(3))
    m.undo()
    #expect(m.document.layers.count == 2 && !m.isModified && !m.isInTxn, "the saved document")
    m.redo()
    #expect(m.document.layers.count == 3 && m.isModified)
    m.undo()
    m.undo()
    #expect(m.document.layers.count == 1 && m.isModified && !m.canUndo)
}

@Test func aProposalWaitsForTheRelease() {
    let m = midDrag()
    #expect(m.propose(id: "p", actor: "agent", name: "n", ops: []) == .transactionOpen)
    m.endGesture()
    #expect(m.propose(id: "p", actor: "agent", name: "n", ops: []) == nil)
}

@Test func aCancelledGestureTakesNoMoreStepsTogether() {
    // After Escape the gesture holds nothing; a tool that went on editing would
    // do it step by step, as with no snapshot.
    let m = midDrag()
    m.gestureEvent { m.abortTxn() }
    #expect(m.document.layers.count == 1 && m.journalHeadValue == 0 && m.canRedo)
    m.gestureEvent { m.editDocument(layers(3)) }
    #expect(m.journalHeadValue == 1)
}

/// Undo in the middle ends the drag, and Redo still leads to where it was.
@Test func theRestOfAnUndoneDragWritesNothingAndKeepsRedo() {
    let m = midDrag()
    m.undo()
    m.gestureEvent { m.editDocument(layers(3)) }
    m.gestureEvent { m.snapshotTxn(); m.editDocument(layers(4)) }
    #expect(m.document.layers.count == 1 && m.journalHeadValue == 0 && !m.canUndo && m.canRedo)
    m.endGesture()
    m.redo()
    #expect(m.document.layers.count == 2 && !m.canRedo, "the drag as far as it had come")
    // The next press is a new drag.
    m.beginGesture()
    m.gestureEvent { m.snapshotTxn(); m.editDocument(layers(5)) }
    m.endGesture()
    #expect(m.document.layers.count == 5 && m.journalHeadValue == 2)
}

@Test func aGestureInsideAnOpenTransactionJoinsIt() {
    let m = Model()
    m.beginTxn()
    m.beginGesture()
    m.gestureEvent { m.snapshotTxn(); m.editDocument(layers(3)) }
    m.gestureEvent { m.editDocument(layers(2)) }
    m.endGesture()
    #expect(m.isInTxn, "the caller's to commit")
    m.commitTxn()
    #expect(m.journalHeadValue == 1)
}

/// The record of a drag is one move, and it replays: Alt pressed and let go
/// again restores the preview, which undoes the ops since it was captured.
@Test func aDragsRecordIsOneMoveAndReplays() {
    let svg = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../test_fixtures/svg/two_ided_rects.svg")
    func start() -> Model { Model(document: svgToDocument(try! String(contentsOf: svg, encoding: .utf8))) }
    func apply(_ m: Model, _ op: [String: Any]) { #expect(opApply(m, Controller(model: m), op) == nil) }
    func move(_ name: String, _ dx: Double) -> [String: Any] { ["op": name, "dx": dx, "dy": 0.0] }
    let select: [String: Any] = ["op": "select_by_ids", "ids": ["a"]]
    let m = start()
    apply(m, select)
    m.beginGesture()
    // One move before the preview is captured, two after it, then back.
    m.gestureEvent { m.snapshotTxn(); apply(m, move("move_selection", 1)); m.capturePreviewSnapshot() }
    m.gestureEvent { apply(m, move("move_selection", 2)) }
    m.gestureEvent { apply(m, move("move_selection", 4)) }
    m.gestureEvent { m.restorePreviewSnapshot(); apply(m, move("copy_selection", 8)) }
    m.gestureEvent { apply(m, move("move_selection", 16)) }
    m.gestureEvent { m.restorePreviewSnapshot(); apply(m, move("move_selection", 32)) }
    m.gestureEvent { apply(m, move("move_selection", 64)) }
    m.endGesture()
    #expect(m.journal.count == 1)
    let ops = m.journal.last?.ops ?? []
    #expect(ops.map(\.op) == ["move_selection", "move_selection"])
    #expect(ops.map { ($0.params["dx"] as? NSNumber)?.doubleValue } == [1, 96],
            "a move from before the preview is not added to: a restore must be able to drop the rest")
    let replay = start()
    apply(replay, select)
    for o in ops { apply(replay, o.params) }
    #expect(documentToTestJson(replay.document) == documentToTestJson(m.document))
}

/// Another tool chosen during a smoothing drag keeps the work, as one step
/// committed THEN: a gesture left in flight would take the next tool's edits into
/// it. Mirrors Rust `leaving_the_tool_ends_its_gesture` (tools/yaml_tool.rs).
@Test func leavingTheToolEndsItsGesture() throws {
    let svg = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../test_fixtures/svg/zigzag_path.svg")
    let model = Model(document: svgToDocument(try String(contentsOf: svg, encoding: .utf8)))
    let controller = Controller(model: model)
    controller.selectElement([0, 0])
    let workspace = try #require(WorkspaceData.load())
    let tool = try #require(loadYamlTool("smooth", in: workspace))
    let ctx = ToolContext(
        model: model, controller: controller, hitTestSelection: { _ in false }, hitTestHandle: { _ in nil },
        hitTestText: { _ in nil }, hitTestPathCurve: { _, _ in nil }, requestUpdate: {},
        drawElementOverlay: { _, _, _ in })
    tool.activate(ctx)
    tool.onPress(ctx, x: -60, y: 27, shift: false, alt: false)
    tool.onMove(ctx, x: -30, y: 27, shift: false, alt: false, dragging: true)
    #expect(model.journal.isEmpty, "CONTROL: the drag is in flight")
    tool.deactivate(ctx)
    #expect(model.journal.count == 1)
}
