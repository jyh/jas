import Testing
@testable import JasLib

// Revert's model-pure half, driven the way Rust's `revert_tests`
// (`jas_dioxus/src/workspace/clipboard.rs`) drives `apply_revert`. The menu's
// `revert()` keeps the confirmation alert and the file read; everything after
// "the artist said Revert" lives in `MenuActions.applyRevert`, so it has an arm.

/// A baseline with IDENTIFIABLE content: an empty `<svg/>` parses to the same
/// one-empty-layer shape the dirtying edit produces, and could not tell the
/// two states apart.
private let saved = #"<svg xmlns="http://www.w3.org/2000/svg"><rect x="1" y="2" width="3" height="4"/></svg>"#

/// A file that states its paper on its root and declares no pages: Open puts
/// it on a 5 x 7 in sheet, the bare codec read leaves it with no artboard.
private let sheet = #"<svg xmlns="http://www.w3.org/2000/svg" width="5in" height="7in" viewBox="0 0 360 504"><rect x="1" y="2" width="3" height="4"/></svg>"#

/// A model that has a saved version on disk (a non-`Untitled-` filename) and
/// has been edited since.
private func dirtyModel(filename: String = "/tmp/hull.svg") -> Model {
    let model = Model(document: documentForOpen(saved), filename: filename)
    model.markSaved()
    model.editDocument(Document(layers: [Layer(name: "L0", children: [])]))
    return model
}

/// Artboards without their ids: the artboard invariant mints a fresh random id
/// on every read of a page-less file, so two reads of one file differ only there.
private func sheets(_ doc: Document) -> [[Double]] {
    doc.artboards.map { [$0.x, $0.y, $0.width, $0.height] }
}

/// The artwork, compared in canonical SVG with the artboards set aside.
private func artwork(_ doc: Document) -> String {
    documentToSvg(doc.replacing(artboards: []))
}

@Test func revertIsOfferedOnlyWithChangesAndASavedVersion() {
    let clean = Model(document: documentForOpen(saved), filename: "/tmp/hull.svg")
    clean.markSaved()
    #expect(!MenuActions.canRevert(clean), "an unmodified document has nothing to revert")

    let untitled = dirtyModel(filename: "Untitled-3")
    #expect(!MenuActions.canRevert(untitled), "a never-saved document has no baseline")

    #expect(MenuActions.canRevert(dirtyModel()))
}

@Test func revertRestoresTheBaselineAsOneUndoableStep() {
    let model = dirtyModel()
    let edited = artwork(model.document)
    #expect(edited != artwork(documentForOpen(saved)), "control: the edit must change the artwork")

    #expect(MenuActions.applyRevert(model, svg: saved))

    #expect(!model.isModified, "a completed revert leaves the document clean")
    #expect(artwork(model.document) == artwork(documentForOpen(saved)),
            "the edit is gone and the saved rect is back")
    model.undo()
    #expect(artwork(model.document) == edited,
            "ONE undo takes the revert back, to the edited document -- Rust's one transaction")
}

@Test func revertLandsOnTheSheetOpenGives() {
    let opened = documentForOpen(sheet)
    #expect(sheets(opened) != sheets(svgToDocument(sheet)),
            "control: Open and the codec must differ on this file")

    let model = dirtyModel()
    #expect(MenuActions.applyRevert(model, svg: sheet))
    #expect(sheets(model.document) == sheets(opened), "Revert must land on the sheet Open gives")
}

@Test func aRefusedRevertChangesNothing() {
    let model = dirtyModel(filename: "Untitled-3")
    let before = artwork(model.document)
    #expect(!MenuActions.applyRevert(model, svg: saved))
    #expect(model.isModified, "a refused revert leaves the changes intact")
    #expect(artwork(model.document) == before)
}

/// THE ORDER of the one law (row 374, `MenuActions.revertDocument`; Rust
/// `effects::revert_document`, the reference's `StateStore.revert_document`):
/// an edit whose transaction is still OPEN is committed first, as its own
/// step. Joined, one undo would take back the edit and the revert together. The
/// saved version is read only once the document is modified.
@Test func revertDocumentCommitsAnOpenEditAsItsOwnStep() {
    let model = Model(document: documentForOpen(saved), filename: "/tmp/hull.svg")
    model.markSaved()
    let opened = artwork(model.document)
    model.beginTxn()
    model.setDocument(Document(layers: [Layer(name: "L0", children: [])]))
    let edited = artwork(model.document)
    #expect(model.isInTransaction && model.journal.isEmpty,
            "control: the edit's transaction is open, so the cursor has not moved")
    #expect(MenuActions.revertDocument(model, saved: { saved }))
    #expect(!model.isInTransaction)
    #expect(!model.isModified, "reverted: clean")
    #expect(artwork(model.document) == opened)
    model.undo()
    #expect(artwork(model.document) == edited, "the first undo takes back the revert only")
    model.undo()
    #expect(artwork(model.document) == opened, "the second, the edit")

    // Unmodified: the saved version is never read.
    var read = 0
    let clean = Model(document: documentForOpen(saved), filename: "/tmp/hull.svg")
    clean.markSaved()
    #expect(!MenuActions.revertDocument(clean, saved: { read += 1; return saved }))
    #expect(read == 0, "an unmodified revert never reads the saved version (on the Mac, the disk)")
}

/// A file damaged since it was opened: an empty drawing in place of this one
/// would lose it, so nothing changes (Rust `no_saved_version_or_no_edit_reverts_to_nothing`).
@Test func aSavedVersionThatDoesNotOpenRevertsToNothing() {
    let model = Model(document: documentForOpen(saved))
    model.editDocument(Document(layers: [Layer(name: "edited", children: [])]))
    let edited = documentToTestJson(model.document)
    #expect(!MenuActions.revertDocument(model, saved: { String(saved.dropLast(8)) }))
    #expect(documentToTestJson(model.document) == edited)
    #expect(model.isModified)
    #expect(MenuActions.revertDocument(model, saved: { saved }), "CONTROL: the whole file reverts")
}
