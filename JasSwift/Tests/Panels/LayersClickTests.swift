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
