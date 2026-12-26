import class AppKit.NSBitmapImageRep
import Testing
import Foundation
@testable import JasLib

// Artboard gesture-seam tests for the YAML tool runtime. Ports the
// Rust reference seam tests (jas_dioxus/src/tools/yaml_tool.rs,
// artboard_parity_*) 1:1.
//
// The Artboard tool is a self-contained state machine: it reads NO
// app-level state.* (no bridge seeding required, unlike the Magic
// Wand). It operates in SCREEN coords (event.x / event.y). With the
// default identity view (zoom 1, offset 0) screen == doc, so a press
// at screen (100,100) lands at doc (100,100). probe_hit hit-tests
// against the document's artboards, which the YamlTool seam registers
// headlessly on every dispatch (registerDocument). on_mousedown
// latches the hit (empty → create; interior → move-pending;
// alt+interior → duplicate-pending); on_mousemove past the 4 px
// threshold promotes the *_pending mode, snapshots, captures the
// preview baseline, and applies the in-flight effect; on_mouseup
// commits.
//
// These tests DRIVE the tool through the CanvasTool press/move/
// release seam (NOT the effects directly) and assert against the
// document ARTBOARD LIST: model.document.artboards (each Artboard has
// id, name, x, y, width, height — the fields asserted here are
// x / y / width / height and the list length). Expected rects and
// counts are byte-identical to the Rust reference numbers.
//
// RESIZE COVERAGE NOTE: the resize gesture is NOT covered through the
// press-on-handle seam. probe_hit's resize-handle branch only fires
// when active_document.artboards_panel_selection_ids holds exactly
// one id, and the headless CanvasTool dispatch path never carries an
// active_document panel-selection namespace. So a real press on a
// corner cannot transition the machine to resizing here. The resize
// MATH is pinned directly by a separate effect test. Reported, not
// faked — same skip Rust takes.

// MARK: - Loader

/// Load the real Artboard tool from the embedded workspace bundle,
/// the same path the running app uses. Mirrors Rust
/// `artboard_yaml_tool`.
private func artboardTool() -> YamlTool? {
    guard let ws = WorkspaceData.load(),
          let tools = ws.data["tools"] as? [String: Any],
          let spec = tools["artboard"] as? [String: Any] else {
        return nil
    }
    return YamlTool.fromWorkspaceTool(spec)
}

// MARK: - Fixture

/// A document with exactly ONE artboard "A" at (0,0) 200x200 and no
/// document elements. The Document init seeds a default artboard when
/// passed an empty list, so we pass our own explicit single artboard
/// to keep the geometry crisp and the count assertions unambiguous.
/// Identity view → screen coords == doc coords. Mirrors Rust
/// `model_with_one_artboard`.
private func modelWithOneArtboard() -> Model {
    let a = Artboard(
        id: "A", name: "Artboard A",
        x: 0, y: 0, width: 200, height: 200
    )
    let layer = Layer(name: "Layer", children: [])
    // `Model.init` builds an IDENTITY-view model (screen == doc), matching the
    // cross-app convention and Rust's `model_with_one_artboard` — view
    // centering on document-open happens at the canvas/app layer, not in the
    // Model. So no view reset is needed here; the Artboard tool's gesture math
    // is driven in identity-view doc space, exactly like the Rust reference.
    return Model(document: Document(
        layers: [layer], selectedLayer: 0, selection: [],
        artboards: [a]
    ))
}

/// The single artboard's (x, y, w, h) — id "A". Returns nil if absent
/// so a vanished artboard fails an assertion loudly instead of
/// silently skipping. Mirrors Rust `artboard_a_rect`.
private func artboardARect(_ model: Model) -> (Double, Double, Double, Double)? {
    guard let a = model.document.artboards.first(where: { $0.id == "A" }) else {
        return nil
    }
    return (a.x, a.y, a.width, a.height)
}

// Shared ToolContext: no hit-test closures (the YAML tool reads the
// registered document directly), mirroring YamlToolSelectionVariantsTests.
private func makeCtx(model: Model) -> ToolContext {
    ToolContext(
        model: model,
        controller: Controller(model: model),
        hitTestSelection: { _ in false },
        hitTestHandle: { _ in nil },
        hitTestText: { _ in nil },
        hitTestPathCurve: { _, _ in nil },
        requestUpdate: {},
        drawElementOverlay: { _, _, _ in }
    )
}

// MARK: - CREATE

@Test func artboardParityDragEmptySpaceCreatesArtboard() throws {
    let tool = try #require(artboardTool())
    let model = modelWithOneArtboard()
    let ctx = makeCtx(model: model)
    tool.activate(ctx)
    #expect(model.document.artboards.count == 1) // precondition: one artboard

    // Press in EMPTY space at screen (300,300) — well clear of the
    // 0..200 artboard — then drag to (450,420) (past the 4 px
    // threshold) and release. create_commit builds the rect from
    // press → release: x = min(300,450)=300, y = min(300,420)=300,
    // w = |300-450| = 150, h = |300-420| = 120.
    tool.onPress(ctx, x: 300, y: 300, shift: false, alt: false)
    tool.onMove(ctx, x: 450, y: 420, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 450, y: 420, shift: false, alt: false)

    let abs = model.document.artboards
    #expect(abs.count == 2) // drag-to-create in empty space adds exactly one
    // The original "A" is untouched; the new one carries the drag
    // bounds. Find the non-A artboard.
    let created = try #require(abs.first(where: { $0.id != "A" }))
    #expect(created.x == 300)
    #expect(created.y == 300)
    #expect(created.width == 150)
    #expect(created.height == 120)
    // Original "A" is unchanged at (0,0,200,200).
    if let rect = artboardARect(model) {
        #expect(rect.0 == 0)
        #expect(rect.1 == 0)
        #expect(rect.2 == 200)
        #expect(rect.3 == 200)
    } else {
        Issue.record("artboard A must still be present")
    }
}

// MARK: - MOVE

@Test func artboardParityDragInteriorMovesArtboard() throws {
    let tool = try #require(artboardTool())
    let model = modelWithOneArtboard()
    let ctx = makeCtx(model: model)
    tool.activate(ctx)

    // Press INSIDE artboard A at screen (100,100) → moving_pending
    // (probe_hit latches hit_artboard_id = "A"). Drag by (+50,+30) to
    // (150,130) past threshold → moving + move_apply. Release →
    // move_commit (integer rounding). move_apply / move_commit fall
    // back to hit_artboard_id when panel-selection is empty, so the
    // single-artboard move works end-to-end through the seam.
    tool.onPress(ctx, x: 100, y: 100, shift: false, alt: false)
    tool.onMove(ctx, x: 150, y: 130, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 150, y: 130, shift: false, alt: false)

    #expect(model.document.artboards.count == 1) // a move must not change the count
    // Artboard A shifts by exactly the drag delta (+50,+30); size unchanged.
    if let rect = artboardARect(model) {
        #expect(rect.0 == 50)
        #expect(rect.1 == 30)
        #expect(rect.2 == 200)
        #expect(rect.3 == 200)
    } else {
        Issue.record("artboard A must still be present")
    }
}

// MARK: - DUPLICATE

@Test func artboardParityAltDragInteriorDuplicatesArtboard() throws {
    let tool = try #require(artboardTool())
    let model = modelWithOneArtboard()
    let ctx = makeCtx(model: model)
    tool.activate(ctx)
    #expect(model.document.artboards.count == 1) // precondition: one artboard

    // ALT-press inside A at (100,100) → duplicating_pending. Drag by
    // (+60,+40) past threshold → duplicate_init mints the copy's id, then
    // duplicate_apply / duplicate_commit draw the COPY at the drag's
    // displacement. The source A stays put, and stays put when it is
    // panel-selected too, as every app's press leaves it: the SELECTED
    // artboard moved here until 2026-12-18, and this test could not see it
    // because it handed the tool no facts.
    tool.setDocumentFacts(["artboards_panel_selection_ids": ["A"]])
    tool.onPress(ctx, x: 100, y: 100, shift: false, alt: true)
    tool.onMove(ctx, x: 160, y: 140, shift: false, alt: true, dragging: true)
    tool.onRelease(ctx, x: 160, y: 140, shift: false, alt: true)

    let abs = model.document.artboards
    #expect(abs.count == 2) // alt-drag duplicates: count grows by exactly one
    // Source "A" is unmoved at its origin (0,0,200,200).
    if let rect = artboardARect(model) {
        #expect(rect.0 == 0)
        #expect(rect.1 == 0)
        #expect(rect.2 == 200)
        #expect(rect.3 == 200)
    } else {
        Issue.record("source artboard A must still be present")
    }
    // The copy carries A's size, shifted by the drag delta (+60,+40).
    let copy = try #require(abs.first(where: { $0.id != "A" }))
    #expect(copy.x == 60)
    #expect(copy.y == 40)
    #expect(copy.width == 200)
    #expect(copy.height == 200)
}

// MARK: - NO-OP

@Test func artboardParityPressReleaseNoDragIsANoop() throws {
    let tool = try #require(artboardTool())
    let model = modelWithOneArtboard()
    let ctx = makeCtx(model: model)
    tool.activate(ctx)

    // Snapshot the artboard list before the gesture for an exact
    // no-op proof.
    let before = model.document.artboards

    // Press inside A then release with NO intervening move — a
    // sub-threshold click. `moved` stays false, so on_mouseup's
    // mode-guarded commit arms never fire: no move, no create, no
    // duplicate, no new artboard.
    tool.onPress(ctx, x: 100, y: 100, shift: false, alt: false)
    tool.onRelease(ctx, x: 100, y: 100, shift: false, alt: false)

    #expect(model.document.artboards.count == 1) // a sub-threshold click adds/removes nothing
    // A press+release with no drag leaves the artboard list byte-identical.
    #expect(model.document.artboards == before)

    // Same for a press on EMPTY canvas with no drag — creating mode is
    // latched but the sub-threshold mouseup commits nothing.
    let beforeEmpty = model.document.artboards
    tool.onPress(ctx, x: 400, y: 400, shift: false, alt: false)
    tool.onRelease(ctx, x: 400, y: 400, shift: false, alt: false)
    #expect(model.document.artboards == beforeEmpty) // empty-canvas click creates nothing
}

@Test func row529UpdateWhileDraggingOffLiveFramesChangeNoDocument() throws {
    let tool = try #require(artboardTool(), "artboard tool spec missing from workspace.json")
    let ab = Artboard(id: "A", name: "Artboard A", x: 0, y: 0, width: 200, height: 200)
    let rect = Element.rect(Rect(x: 20, y: 20, width: 40, height: 40))
    let layer = Layer(name: "Layer", children: [rect])
    let opts = ArtboardOptions(fadeRegionOutsideArtboard: true, updateWhileDragging: false)
    let model = Model(document: Document(
        layers: [layer], selectedLayer: 0, selection: [],
        artboards: [ab], artboardOptions: opts
    ))
    let ctx = makeCtx(model: model)
    tool.activate(ctx)
    tool.setDocumentFacts(["artboards_panel_selection_ids": ["A"]])

    let before = documentToTestJson(model.document)

    // 1. Move: live frame writes nothing; release commits; undo restores.
    tool.onPress(ctx, x: 100, y: 100, shift: false, alt: false)
    tool.onMove(ctx, x: 160, y: 140, shift: false, alt: false, dragging: true)
    #expect(documentToTestJson(model.document) == before,
            "move live frame with updateWhileDragging=false must not write the document")
    tool.onRelease(ctx, x: 160, y: 140, shift: false, alt: false)
    let r1 = try #require(artboardARect(model))
    #expect(r1 == (60, 40, 200, 200))
    model.undo()
    #expect(documentToTestJson(model.document) == before)

    // 2. Resize (SE corner at 200,200): live frame writes nothing; release commits.
    tool.onPress(ctx, x: 200, y: 200, shift: false, alt: false)
    tool.onMove(ctx, x: 260, y: 250, shift: false, alt: false, dragging: true)
    #expect(documentToTestJson(model.document) == before,
            "resize live frame with updateWhileDragging=false must not write the document")
    tool.onRelease(ctx, x: 260, y: 250, shift: false, alt: false)
    let r2 = try #require(artboardARect(model))
    #expect(r2 == (0, 0, 260, 250))
    model.undo()
    #expect(documentToTestJson(model.document) == before)

    // 3. Alt-drag duplicate: live frame writes nothing; release commits copy.
    tool.onPress(ctx, x: 100, y: 100, shift: false, alt: true)
    tool.onMove(ctx, x: 160, y: 140, shift: false, alt: true, dragging: true)
    #expect(documentToTestJson(model.document) == before,
            "duplicate live frame with updateWhileDragging=false must not write the document")
    tool.onRelease(ctx, x: 160, y: 140, shift: false, alt: true)
    #expect(model.document.artboards.count == 2)
    let copy = model.document.artboards[1]
    #expect((copy.x, copy.y, copy.width, copy.height) == (60, 40, 200, 200))
    model.undo()
    #expect(documentToTestJson(model.document) == before)

    // 4. Control: with updateWhileDragging=true, live move writes immediately.
    let docOn = model.document.replacing(artboardOptions: ArtboardOptions(fadeRegionOutsideArtboard: true, updateWhileDragging: true))
    model.editDocument(docOn)
    tool.onPress(ctx, x: 100, y: 100, shift: false, alt: false)
    tool.onMove(ctx, x: 160, y: 140, shift: false, alt: false, dragging: true)
    let r4 = try #require(artboardARect(model))
    #expect(r4 == (60, 40, 200, 200),
            "control: updateWhileDragging=true still writes on live move")
    tool.onRelease(ctx, x: 160, y: 140, shift: false, alt: false)
}

@Test func row529OutlinePreviewTracksMoveDuplicateAndResize() {
    let a = Artboard(id: "A", name: "Artboard A", x: 0, y: 0, width: 200, height: 200)
    let b = Artboard(id: "B", name: "Artboard B", x: 300, y: 0, width: 100, height: 100)
    let doc = Document(layers: [Layer(name: "Layer", children: [])], selectedLayer: 0, selection: [], artboards: [a, b])

    // Single move
    let rMove = artboardOutlinePreviewRects(
        doc: doc, mode: "moving", hitId: "A", dupSourceId: "", panelSelection: ["A"],
        handlePos: "", docPress: (100, 100), docCursor: (160, 140), shiftHeld: false, altHeld: false)
    #expect(rMove.count == 1 && rMove[0] == (60, 40, 200, 200))

    // Shift-constrained multi-select move (|dx|=60 > |dy|=20 -> dy=0)
    let rMulti = artboardOutlinePreviewRects(
        doc: doc, mode: "moving", hitId: "A", dupSourceId: "", panelSelection: ["A", "B"],
        handlePos: "", docPress: (100, 100), docCursor: (160, 120), shiftHeld: true, altHeld: false)
    #expect(rMulti.count == 2 && rMulti[0] == (60, 0, 200, 200) && rMulti[1] == (360, 0, 100, 100))

    // Duplicate: hitId is the minted copy not yet in doc.artboards; resolves dupSourceId "A".
    let rDup = artboardOutlinePreviewRects(
        doc: doc, mode: "duplicating", hitId: "minted_copy_id", dupSourceId: "A", panelSelection: ["A"],
        handlePos: "", docPress: (100, 100), docCursor: (160, 140), shiftHeld: false, altHeld: true)
    #expect(rDup.count == 1 && rDup[0] == (60, 40, 200, 200))

    // Resize SE corner to (260, 250)
    let rResize = artboardOutlinePreviewRects(
        doc: doc, mode: "resizing", hitId: "A", dupSourceId: "", panelSelection: ["A"],
        handlePos: "se", docPress: (200, 200), docCursor: (260, 250), shiftHeld: false, altHeld: false)
    #expect(rResize.count == 1 && rResize[0] == (0, 0, 260, 250))
}

/// The frame shows the artboard that is selected NOW (row 643). The tool was handed the
/// panel's facts before an event only, so the frame after an Alt-drag, or after a click in
/// the Artboards panel, had the handles of before. Rust twin: step 7 of
/// `the_artboard_tool_on_the_pointer_route_sees_and_writes_the_panel_selection`.
@MainActor @Test func theHandlesAreOnTheArtboardSelectedWhenTheFrameIsDrawn() throws {
    let model = Model(document: Document(layers: [Layer(name: "Layer", children: [])], selectedLayer: 0, selection: [], artboards: [
        Artboard(id: "aaaa0000", name: "One", x: 20, y: 20, width: 100, height: 60),
        Artboard(id: "bbbb0000", name: "Two", x: 200, y: 150, width: 100, height: 60)]))
    let view = CanvasNSView()
    view.frame = NSRect(x: 0, y: 0, width: 400, height: 300)
    (model.viewportW, model.viewportH, model.zoomLevel, model.viewOffsetX, model.viewOffsetY) = (400, 300, 1, 0, 0)
    model.viewportMeasured = true
    view.document = model.document
    view.controller = Controller(model: model)
    view.onToolRead = { .artboard }
    let store = model.stateStore
    store.initPanel("artboards", defaults: WorkspaceData.load()?.panelStateDefaults("artboards_panel_content") ?? [:])
    /// Whether the south-east corner of each has a handle: its blue rim is 3 to 5 points off the corner.
    /// Drawn at `scale` pixels a point, not at the screen's: at 1, a CI runner's, the rim is a pixel
    /// that is part white, and the first form of this test found no handle there.
    func handled(_ scale: Int) throws -> [Bool] {
        let rep = try #require(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 400 * scale, pixelsHigh: 300 * scale, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        rep.size = view.bounds.size
        view.cacheDisplay(in: view.bounds, to: rep)
        let k = Double(scale)
        return model.document.artboards.map { ab in
            (-6...6).contains { dx in
                guard let c = rep.colorAt(x: Int((ab.x + ab.width + Double(dx)) * k), y: Int((ab.y + ab.height + 2) * k))?.usingColorSpace(.sRGB)
                else { return false }
                return c.blueComponent - c.redComponent > 0.4
            }
        }
    }
    for scale in [1, 2] {
        store.setPanel("artboards", "artboards_panel_selection", [String]())
        #expect(try handled(scale) == [false, false], "at \(scale)x, the control: nothing is selected")
        store.setPanel("artboards", "artboards_panel_selection", ["bbbb0000"])
        #expect(try handled(scale) == [false, true], "at \(scale)x, a choice in the panel, and no event on the canvas")
        store.setPanel("artboards", "artboards_panel_selection", ["aaaa0000"])
        #expect(try handled(scale) == [true, false], "at \(scale)x")
    }
}
