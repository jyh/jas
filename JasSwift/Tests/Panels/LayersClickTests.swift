import AppKit
import SwiftUI
import Testing
@testable import JasLib

/// The Layers panel in a window of its own, its rows clicked by mouse events.
@MainActor private final class ClickedRows {
    static let panel = "layers_panel_content"
    let model: Model
    private let shell: NSWindow
    private let was = FifoTargets.enabled

    private struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any]
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: ClickedRows.panel,
                                                             opacityPanel: OpacityPanelState()),
                              model: model, panelId: ClickedRows.panel, theme: resolveAppearance("dark_gray"))
                .frame(width: 240)
        }
    }

    init(_ layers: [Layer]) throws {
        let ws = try #require(WorkspaceData.load())
        let content = try #require(ws.panel(ClickedRows.panel)?["content"] as? [String: Any])
        FifoTargets.enabled = true
        model = Model(document: JasLib.Document(layers: layers))
        model.stateStore.initPanel(ClickedRows.panel, defaults: ws.panelStateDefaults(ClickedRows.panel))
        let host = NSHostingView(rootView: Live(model: model, ws: ws, content: content))
        host.frame = NSRect(x: 0, y: 0, width: 240, height: 500)
        shell = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        shell.isReleasedWhenClosed = false
        shell.contentView = host
        shell.orderFrontRegardless()
        wait(0.1)
    }

    func close() {
        shell.orderOut(nil)
        shell.contentView = nil
        FifoTargets.enabled = was
    }

    func wait(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }

    /// A click in the middle of a row, where its name is.
    func click(_ row: ElementPath, _ keys: NSEvent.ModifierFlags = []) throws {
        let f = try #require(FifoTargets.frame("layers_row_" + row.map(String.init).joined(separator: "_")), "\(row) is drawn")
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            NSApplication.shared.sendEvent(try #require(NSEvent.mouseEvent(
                with: type, location: NSPoint(x: f.midX, y: 500 - f.midY), modifierFlags: keys,
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: shell.windowNumber,
                context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
            wait(0.02)
        }
    }

    /// A click on the square at the right end of a row.
    func clickSquare(_ row: ElementPath, _ keys: NSEvent.ModifierFlags = []) throws {
        let f = try #require(FifoTargets.frame("layers_row_" + row.map(String.init).joined(separator: "_")), "\(row) is drawn")
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            NSApplication.shared.sendEvent(try #require(NSEvent.mouseEvent(
                with: type, location: NSPoint(x: f.maxX - 10, y: 500 - f.midY), modifierFlags: keys,
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: shell.windowNumber,
                context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
            wait(0.02)
        }
    }

    /// Where the eye of a row is drawn, from the left of the row.
    func eyeAt(_ row: ElementPath) throws -> CGFloat {
        let id = row.map(String.init).joined(separator: "_")
        let eye = try #require(FifoTargets.frame("layers_eye_" + id)), all = try #require(FifoTargets.frame("layers_row_" + id))
        return eye.minX - all.minX
    }

    var selected: [ElementPath] { model.document.selection.map(\.path) }

    var chosen: Set<ElementPath> { Set(layersPanelSelection(model: model)) }
}

/// The name of a row takes a double click too, and its single click must not
/// wait for the second: a drag of another row, or a Cmd-click, comes sooner.
@MainActor
@Test func aClickOnARowIsTakenAtOnceAndWithItsOwnKeys() throws {
    let rows = try ClickedRows([Layer(name: "L", children: (0..<4).map {
        .rect(Rect(x: Double($0), y: 0, width: 1, height: 1))
    })])
    defer { rows.close() }
    try rows.click([0, 3])
    #expect(rows.chosen == [[0, 3]], "at once")
    try rows.click([0, 1], .command)
    #expect(rows.chosen == [[0, 3], [0, 1]], "and the second beside it")
    try rows.click([0, 0])
    try rows.click([0, 2], .command)
    rows.wait(0.6)
    #expect(rows.chosen == [[0, 0], [0, 2]], "the plain click let the others go, whatever key came next")
}

/// The square of a row (LAYERS.md, Clicks on a row): Command adds or takes out,
/// Shift takes the rows shown from the one last selected to this one, which
/// stays the last member; of a container and what it holds only the container.
@MainActor
@Test func theSquareTakesARangeWithShiftAndOneMoreWithCommand() throws {
    func r(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 1, height: 1)) }
    let rows = try ClickedRows([Layer(name: "L", children: [
        r(0), .group(Group(children: [r(1), r(2)])), r(3), r(4)])])
    defer { rows.close() }
    try rows.clickSquare([0, 2])
    #expect(rows.selected == [[0, 2]])
    try rows.clickSquare([0, 0], .shift)
    #expect(rows.selected == [[0, 0], [0, 1], [0, 2]])
    try rows.clickSquare([0, 3], .shift)
    #expect(rows.selected == [[0, 3], [0, 2]], "again from the row that it began at")
    try rows.clickSquare([0, 0], .command)
    #expect(rows.selected == [[0, 3], [0, 2], [0, 0]])
    try rows.clickSquare([0, 2], .command)
    #expect(rows.selected == [[0, 3], [0, 0]])
    #expect(!rows.model.canUndo, "a selection is no step")
}

/// The eyes stand in one column whatever the depth, and only what is locked, or
/// is under the pointer, or has the focus, shows a lock (LAYERS.md, A row).
@MainActor
@Test func theEyesStandInOneColumnAndAnOpenLockIsBlank() throws {
    let rows = try ClickedRows([Layer(name: "L", children: [
        .group(Group(children: [.rect(Rect(x: 0, y: 0, width: 1, height: 1))]))])])
    defer { rows.close() }
    #expect(try [[0], [0, 0], [0, 0, 0]].map { try rows.eyeAt($0) } == [4, 4, 4])
    #expect(!lockShows(locked: false, hovered: false, focused: false))
    #expect(lockShows(locked: true, hovered: false, focused: false))
    #expect(lockShows(locked: false, hovered: true, focused: false))
    #expect(lockShows(locked: false, hovered: false, focused: true))
}

@Test func everySquareRangeOfTheSharedCorpus() throws {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures/algorithms/layers_square_range.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 8)
    for c in cases {
        let rows = try #require(c["rows"] as? [ElementPath]), had = try #require(c["selected"] as? [ElementPath])
        #expect(layersSquareRange(rows, selected: had, clicked: try #require(c["clicked"] as? ElementPath))
                == c["picks"] as? [ElementPath], "\(c["name"] ?? "")")
    }
}
