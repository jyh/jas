import AppKit
import SwiftUI
import Testing
@testable import JasLib

// PANELS.md, The Artboards panel: rows dragged to another place. Twins of the
// tests in Rust's `row_drag.rs`, and the panel in a window, dragged by mouse
// events.

private let panel = "artboards_panel_content"

/// Five artboards.
private func five() throws -> Model {
    let model = Model(document: Document.newEmptyDocument())
    let ws = try #require(WorkspaceData.load())
    model.stateStore.initPanel(panel, defaults: ws.panelStateDefaults(panel))
    for _ in 0..<4 { LayersPanel.dispatchYamlAction("new_artboard", model: model) }
    return model
}

private func ids(_ m: Model) -> [String] { m.document.artboards.map(\.id) }
private func selected(_ m: Model) -> [String] { artboardsPanelSelection(model: m) }

/// The rows as the panel draws them now.
private func rows(_ m: Model) throws -> [DragRow] {
    let ws = try #require(WorkspaceData.load())
    let node = try #require(ws.panel(panel))
    let ctx = buildPanelBodyContext(ws: ws, model: m, contentId: panel, opacityPanel: OpacityPanelState())
    return DragRow.rows(PanelLayout.renderPlan(node, availW: 228, availH: 0, ctx: ctx).chrome)
}

/// Press on row `from`, over `at` (in rows: 2.25 is the upper half of the
/// third), let go.
private func drag(_ m: Model, _ from: Int, to at: CGFloat) throws {
    var d = try #require(RowDrag.press(try rows(m), at: (CGFloat(from) + 0.5) * 24))
    d.over(try rows(m), at: at * 24, panel: panel, model: m)
    d.release(try rows(m), panel: panel, model: m)
}

@Test func aDraggedArtboardRowLandsWhereTheLineIs() throws {
    let m = try five(), was = ids(m)
    try drag(m, 4, to: 1.25)
    #expect(ids(m) == [0, 4, 1, 2, 3].map { was[$0] }, "the upper half: above the second")
    #expect(selected(m) == [was[4]], "it has become the selected one")
    try drag(m, 1, to: 4.75)
    #expect(ids(m) == was, "the lower half of the last: the end")
    m.undo()
    #expect(ids(m) == [0, 4, 1, 2, 3].map { was[$0] }, "one undo step each")
}

@Test func severalSelectedArtboardRowsGoTogether() throws {
    let m = try five(), was = ids(m)
    m.stateStore.setPanel(panel, "artboards_panel_selection", [was[4], was[0]])
    try drag(m, 0, to: 2.75)
    #expect(ids(m) == [1, 2, 0, 4, 3].map { was[$0] })
    #expect(selected(m).count == 2, "both stay selected")
}

@Test func whatIsNoDragOfAnArtboardRowMovesNothing() throws {
    let m = try five(), was = ids(m), steps = m.journal.count
    try drag(m, 2, to: 2.9)
    #expect(selected(m).isEmpty, "the pointer never left the row")
    try drag(m, 2, to: 3.25)
    try drag(m, 2, to: 1.75)
    #expect(ids(m) == was && m.journal.count == steps, "its own place, from both sides")
    // Let go outside the panel, where no line is.
    var d = try #require(RowDrag.press(try rows(m), at: 12))
    d.over(try rows(m), at: 100, panel: panel, model: m)
    #expect(d.place == 4, "positive control: a drag is under way")
    d.over(try rows(m), at: nil, panel: panel, model: m)
    d.release(try rows(m), panel: panel, model: m)
    #expect(ids(m) == was && m.journal.count == steps)
    // Out and back to the pressed row: the drag goes on, over its own place.
    d = try #require(RowDrag.press(try rows(m), at: 36))
    for y in [100, nil, 30] as [CGFloat?] { d.over(try rows(m), at: y, panel: panel, model: m) }
    #expect(d.place == 1 && d.moving)
    d.over(try rows(m), at: nil, panel: panel, model: m)
    #expect(d.place == nil && d.moving, "Escape ends it out there too")
    m.stateStore.setPanel(panel, "renaming_artboard", was[1])
    #expect(RowDrag.press(try rows(m), at: 12) == nil, "a name is being edited")
}

@Test func theLineStandsBetweenTheRowsAndInsideTheListAtItsEnds() throws {
    let r = try rows(five())
    #expect(r.count == 5)
    #expect([0, 1, 4, 5].map { RowDrag.lineTop(r, $0) } == [0, 23, 95, 118])
    #expect(RowDrag.lineTop([], 0) == nil)
}

/// The panel in a window of its own.
@MainActor private final class DraggedArtboards {
    let model: Model
    private let shell: NSWindow

    private struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any]
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: panel,
                                                             opacityPanel: OpacityPanelState()),
                              model: model, panelId: panel, theme: resolveAppearance("dark_gray"))
                .frame(width: 240, height: 200, alignment: .top)
        }
    }

    init() throws {
        let ws = try #require(WorkspaceData.load())
        model = try five()
        let content = try #require(ws.panel(panel)?["content"] as? [String: Any])
        let host = NSHostingView(rootView: Live(model: model, ws: ws, content: content))
        host.frame = NSRect(x: 0, y: 0, width: 240, height: 200)
        shell = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        shell.isReleasedWhenClosed = false
        shell.contentView = host
        shell.orderFrontRegardless()
        wait(0.1)
    }

    func close() {
        shell.orderOut(nil)
        shell.contentView = nil
    }

    private func wait(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }

    func mouse(_ type: NSEvent.EventType, _ row: CGFloat) throws {
        NSApplication.shared.sendEvent(try #require(NSEvent.mouseEvent(
            with: type, location: NSPoint(x: 80, y: 200 - 24 * row), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: shell.windowNumber,
            context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
        wait(0.03)
    }

    func escape() throws {
        NSApplication.shared.sendEvent(try #require(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: shell.windowNumber, context: nil, characters: "\u{1B}",
            charactersIgnoringModifiers: "\u{1B}", isARepeat: false, keyCode: 53)))
        wait(0.03)
    }
}

@MainActor
@Test func theMouseDragsAnArtboardRow() throws {
    let p = try DraggedArtboards()
    defer { p.close() }
    let was = ids(p.model)
    try p.mouse(.leftMouseDown, 4.5)
    for at in [4.0, 3.0, 2.0, 1.25] { try p.mouse(.leftMouseDragged, at) }
    #expect(selected(p.model) == [was[4]], "it is selected when the drag begins")
    #expect(ids(p.model) == was, "and moves at the end")
    try p.mouse(.leftMouseUp, 1.25)
    #expect(ids(p.model) == [0, 4, 1, 2, 3].map { was[$0] })

    let now = ids(p.model)
    try p.mouse(.leftMouseDown, 0.5)
    for at in [1.0, 2.0, 3.0] { try p.mouse(.leftMouseDragged, at) }
    try p.escape()
    try p.mouse(.leftMouseDragged, 3.5)
    try p.mouse(.leftMouseUp, 3.5)
    #expect(ids(p.model) == now, "Escape ends the drag")
    try p.mouse(.leftMouseDown, 0.5)
    for at in [1.0, 2.0, 3.0] { try p.mouse(.leftMouseDragged, at) }
    try p.mouse(.leftMouseUp, 3)
    #expect(ids(p.model) == [1, 2, 0, 3, 4].map { now[$0] }, "and the next one goes")
}
