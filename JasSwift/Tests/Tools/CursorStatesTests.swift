import Testing
import Foundation
import AppKit
@testable import JasLib

// Row 528: shared table of tool state -> cursor, and canonical cursor -> Mac cursor.
// Reads test_fixtures/cursor_states/cursor_states.json and drives both the pure
// state-to-cursor rule and live YamlTool gestures (Hand, Zoom, Artboard).

private func loadCursorStatesFixture() throws -> [String: Any] {
    let url = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent() // Tools
        .deletingLastPathComponent() // Tests
        .deletingLastPathComponent() // JasSwift
        .deletingLastPathComponent() // repo root
        .appendingPathComponent("test_fixtures")
        .appendingPathComponent("cursor_states/cursor_states.json")
    let data = try Data(contentsOf: url)
    guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
        throw NSError(domain: "CursorStatesTests", code: 1)
    }
    return obj
}

private func loadWorkspaceTool(_ id: String) -> YamlTool {
    let ws = WorkspaceData.load()!
    let tools = ws.data["tools"] as! [String: Any]
    let spec = tools[id] as! [String: Any]
    return YamlTool.fromWorkspaceTool(spec)!
}

private func makeCursorTestCtx(model: Model) -> ToolContext {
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

private func makeSingleArtboardModel() -> Model {
    let ab = Artboard(id: "A", name: "Artboard 1", x: 0, y: 0, width: 200, height: 200)
    let layer = Layer(name: "Layer", children: [])
    return Model(document: Document(layers: [layer], selectedLayer: 0, selection: [], artboards: [ab]))
}

@Test func row528LiveYamlToolDynamicCursors() throws {
    let model = makeSingleArtboardModel()
    let ctx = makeCursorTestCtx(model: model)

    // Hand: idle -> open_hand, press (panning) -> grabbing, release -> open_hand.
    let hand = loadWorkspaceTool("hand")
    hand.activate(ctx)
    #expect(hand.cursorOverride() == "open_hand")
    hand.onPress(ctx, x: 50, y: 50, shift: false, alt: false)
    #expect(hand.cursorOverride() == "grabbing")
    hand.onRelease(ctx, x: 80, y: 60, shift: false, alt: false)
    #expect(hand.cursorOverride() == "open_hand")

    // Zoom: idle -> zoom_in, move with Alt -> zoom-out, move without Alt -> zoom_in.
    let zoom = loadWorkspaceTool("zoom")
    zoom.activate(ctx)
    #expect(zoom.cursorOverride() == "zoom_in")
    zoom.onMove(ctx, x: 50, y: 50, shift: false, alt: true, dragging: false)
    #expect(zoom.cursorOverride() == "zoom-out")
    zoom.onMove(ctx, x: 60, y: 60, shift: false, alt: false, dragging: false)
    #expect(zoom.cursorOverride() == "zoom_in")

    // Artboard: hover empty / interior / alt+interior / resize handle, and drag states.
    let artboard = loadWorkspaceTool("artboard")
    artboard.activate(ctx)
    artboard.setDocumentFacts(["artboards_panel_selection_ids": ["A"]])

    artboard.onMove(ctx, x: 350, y: 350, shift: false, alt: false, dragging: false)
    #expect(artboard.cursorOverride() == "crosshair")

    artboard.onMove(ctx, x: 100, y: 100, shift: false, alt: false, dragging: false)
    #expect(artboard.cursorOverride() == "move")

    artboard.onMove(ctx, x: 100, y: 100, shift: false, alt: true, dragging: false)
    #expect(artboard.cursorOverride() == "copy")

    // NW corner handle at (0, 0) -> nwse-resize
    artboard.onMove(ctx, x: 0, y: 0, shift: false, alt: false, dragging: false)
    #expect(artboard.cursorOverride() == "nwse-resize")

    // NE corner handle at (200, 0) -> nesw-resize
    artboard.onMove(ctx, x: 200, y: 0, shift: false, alt: false, dragging: false)
    #expect(artboard.cursorOverride() == "nesw-resize")

    // N midpoint handle at (100, 0) -> ns-resize
    artboard.onMove(ctx, x: 100, y: 0, shift: false, alt: false, dragging: false)
    #expect(artboard.cursorOverride() == "ns-resize")

    // E midpoint handle at (200, 100) -> ew-resize
    artboard.onMove(ctx, x: 200, y: 100, shift: false, alt: false, dragging: false)
    #expect(artboard.cursorOverride() == "ew-resize")

    // Press on interior with Alt -> duplicating_pending -> copy
    artboard.onPress(ctx, x: 100, y: 100, shift: false, alt: true)
    #expect(artboard.cursorOverride() == "copy")
    artboard.onRelease(ctx, x: 100, y: 100, shift: false, alt: true)
}

/// The Gradient tool's pointer in a person's hands: a crosshair, over a handle the
/// open hand, on one the closed hand, and the crosshair again beside it.
/// Rust: `the_gradient_tools_pointer_grabs_over_a_handle`.
@Test func theGradientToolsPointerGrabsOverAHandle() throws {
    let gradient = try #require(parseGradient(["type": "linear", "angle": 0]))
    let model = Model(document: Document(layers: [Layer(children: [
        withFillGradient(.rect(Rect(x: 40, y: 40, width: 60, height: 80, fill: Fill(color: .black))), fillGradient: gradient)])],
        selectedLayer: 0, selection: [ElementSelection(path: [0, 0])]))
    let ctx = makeCursorTestCtx(model: model)
    let tool = loadWorkspaceTool("gradient")
    tool.activate(ctx)
    #expect(tool.cursorOverride() == "crosshair")
    // Half the diagonal, 50, to each side of the middle, (70, 80).
    tool.onMove(ctx, x: 120, y: 80, shift: false, alt: false, dragging: false)
    #expect(tool.cursorOverride() == "grab")
    tool.onPress(ctx, x: 120, y: 80, shift: false, alt: false)
    #expect(tool.cursorOverride() == "grabbing")
    tool.onMove(ctx, x: 70, y: 30, shift: false, alt: false, dragging: true)
    #expect(tool.cursorOverride() == "grabbing")
    tool.onRelease(ctx, x: 70, y: 30, shift: false, alt: false)
    #expect(tool.cursorOverride() == "grab")
    tool.onMove(ctx, x: 5, y: 5, shift: false, alt: false, dragging: false)
    #expect(tool.cursorOverride() == "crosshair")
}

@MainActor @Test func row528SharedTableMatchesSwiftRuleAndMacShell() throws {
    let fixture = try loadCursorStatesFixture()
    let rows = try #require(fixture["tool_states"] as? [[String: Any]])
    let shells = try #require(fixture["shell_mappings"] as? [String: [String: Any]])
    #expect(rows.count >= 35)
    #expect(shells.count >= 20)

    for row in rows {
        let id = try #require(row["id"] as? String)
        let tool = try #require(row["tool"] as? String)
        let specCursor = row["spec_cursor"] as? String
        let state = row["state"] as? [String: Any]
        let expected = try #require(row["expected"] as? String)
        let got = cursorForYamlToolState(toolId: tool, specCursor: specCursor, toolState: state)
        #expect(got == expected, "cursor_states.json row \(id): expected \(expected), got \(String(describing: got))")
    }

    for (token, entry) in shells {
        let expectedMac = try #require(entry["macos"] as? String)
        let gotKind = CanvasCursor.kind(for: token)
        #expect(gotKind?.rawValue == expectedMac,
                "macOS cursor for \(token): expected \(expectedMac), got \(String(describing: gotKind?.rawValue))")
    }
    // Every Mac cursor kind must be reachable from the shared table and build
    // a real NSCursor instance without crashing, with distinct dynamic glyphs.
    let coveredKinds = Set(shells.keys.compactMap { CanvasCursor.kind(for: $0) })
    #expect(coveredKinds == Set(CanvasCursorKind.allCases))
    // Before there is an application the system hands out no arrow and no I-beam: a null
    // where Swift takes a cursor, whose picture has no size. So this passed only when
    // another test had made the application first.
    _ = NSApplication.shared
    let view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 400, height: 400))
    for kind in CanvasCursorKind.allCases {
        let cur = view.nsCursor(for: kind)
        #expect(cur.image.size.width > 0 && cur.image.size.height > 0, "cursor for \(kind) has valid image")
    }
    #expect(view.nsCursor(for: .zoomIn) !== view.nsCursor(for: .zoomOut))
    #expect(view.nsCursor(for: .openHand) !== view.nsCursor(for: .closedHand))
    #expect(view.nsCursor(for: .move) !== view.nsCursor(for: .copy))
    #expect(view.nsCursor(for: .nwseResize) !== view.nsCursor(for: .neswResize))
    #expect(view.nsCursor(for: .nsResize) !== view.nsCursor(for: .ewResize))
}
