import Testing
import Foundation
@testable import JasLib

// What counts as saved: the star on the tab, and the question before a changed
// drawing closes, both read `Model.isModified`. Mirrors the arms of the same
// names in jas_dioxus (document/model.rs, workspace/app_state.rs, session.rs).

private func addLayer(_ m: Model, _ name: String) {
    m.editDocument(m.document.replacing(layers: m.document.layers + [Layer(name: name, children: [])]))
}

/// Save, undo a step, make another edit: as many steps as when it was saved,
/// and another drawing. Until 2026-12-30 only the steps were counted, so it
/// read as saved and closed without a question.
@Test func anotherEditAfterUndoingTheSavedStepIsModified() {
    let m = Model()
    addLayer(m, "a")
    m.markSaved()
    m.undo()
    #expect(m.isModified, "CONTROL: undone past the saved point")
    addLayer(m, "b")
    #expect(m.isModified, "the file holds a, the drawing b")
    m.undo()
    #expect(m.isModified, "neither is what is left the file's")
    m.redo()
    #expect(m.isModified)
    m.markSaved()
    #expect(!m.isModified, "saved again")
}

/// An edit that changes nothing cuts nothing off: redo still leads back to the
/// saved drawing.
@Test func anEmptyEditAfterUndoKeepsTheSavedPoint() {
    let m = Model()
    addLayer(m, "a")
    m.markSaved()
    m.undo()
    m.withTxn {}
    #expect(m.isModified)
    m.redo()
    #expect(!m.isModified, "redone to the saved drawing")
}

/// Nudge, save, nudge on: the second run is a step of its own, for the file
/// holds the first.
@Test func aNudgeAfterASaveIsModifiedAndOneUndoLeadsBack() {
    let m = Model(document: Document(layers: [Layer(children: [
        .rect(Rect(x: 10, y: 20, width: 30, height: 40)),
    ])]))
    Controller(model: m).selectAll()
    let nudge = { LayersPanel.dispatchYamlAction("nudge_selection", model: m, params: ["dx": 1, "dy": 0]) }
    let before = m.journalHeadValue
    nudge(); nudge()
    #expect(m.journalHeadValue == before + 1, "CONTROL: a run is one step")
    m.markSaved()
    nudge(); nudge()
    #expect(m.isModified, "the file does not hold these")
    #expect(m.journalHeadValue == before + 2, "and they are one step again")
    m.undo()
    #expect(!m.isModified, "one undo: the saved drawing")
}

/// A drawing that was unsaved when the app was left is unsaved when it comes
/// back; an index from before that was written down counts as unsaved.
@Test func aRestoredDocumentIsAsUnsavedAsItWas() throws {
    for (stored, modified) in [(true, true), (false, false)] {
        let data = try JSONEncoder().encode(SessionTab(filename: "a", binFile: "tab0.jasbin", modified: stored))
        let tab = try JSONDecoder().decode(SessionTab.self, from: data)
        #expect(WorkspaceState.sessionModel(Document(), tab).isModified == modified)
    }
    let old = try JSONDecoder().decode(SessionTab.self, from: Data(#"{"filename":"a","binFile":"tab0.jasbin"}"#.utf8))
    let m = WorkspaceState.sessionModel(Document(), old)
    #expect(m.isModified && m.filename == "a")
    m.markSaved()
    #expect(!m.isModified)
}
