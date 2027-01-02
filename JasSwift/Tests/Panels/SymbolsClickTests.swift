import AppKit
import SwiftUI
import Testing
@testable import JasLib

/// The Symbols panel in a window of its own, clicked by mouse events.
@MainActor private final class ClickedSymbols {
    static let panel = "symbols_panel_content"
    let model: Model
    private let shell: NSWindow

    private struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any]
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: ClickedSymbols.panel,
                                                             opacityPanel: OpacityPanelState()),
                              model: model, panelId: ClickedSymbols.panel, theme: resolveAppearance("dark_gray"))
                .frame(width: 240)
        }
    }

    init() throws {
        let ws = try #require(WorkspaceData.load())
        let content = try #require(ws.panel(ClickedSymbols.panel)?["content"] as? [String: Any])
        let fixture = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("test_fixtures/svg/symbols_panel.svg")
        model = Model(document: svgToDocument(try String(contentsOf: fixture, encoding: .utf8)))
        model.stateStore.initPanel(ClickedSymbols.panel, defaults: ws.panelStateDefaults(ClickedSymbols.panel))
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

    func wait(_ seconds: Double) { RunLoop.main.run(until: Date().addingTimeInterval(seconds)) }

    /// A click `x` from the left and `y` from the top of the window, which is
    /// as high as the panel.
    private func click(_ x: CGFloat, _ y: CGFloat) throws {
        let high = try #require(shell.contentView).frame.height
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            NSApplication.shared.sendEvent(try #require(NSEvent.mouseEvent(
                with: type, location: NSPoint(x: x, y: high - y), modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: shell.windowNumber,
                context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
            wait(0.02)
        }
        wait(0.05)
    }

    /// A click in row `row`, `x` points from its left edge. The rows are 24
    /// high and begin 6 points from the edge of the dock.
    func clickRow(_ row: Int, _ x: CGFloat) throws { try click(6 + x, 24 * CGFloat(row) + 12) }

    /// A press on a button of the foot, by its place there: 20 points from one
    /// to the next, under the rows and the line.
    func press(_ button: String) throws {
        let place = try #require(["sym_new", "sym_place", "sym_redefine", "sym_duplicate", "sym_detach", "sym_delete"].firstIndex(of: button))
        try click(22 + 20 * CGFloat(place), 24 * CGFloat(model.document.symbols.count) + 15)
    }

    var chosen: String? { model.stateStore.getPanel(ClickedSymbols.panel, "selected_symbol") as? String }
}

/// PANELS.md, The Symbols panel: a click anywhere in a row selects its master,
/// on the picture, on the name, between them and on the number.
@MainActor
@Test func aClickAnywhereInASymbolsRowSelectsItsMaster() throws {
    let panel = try ClickedSymbols()
    defer { panel.close() }
    for (row, x, id) in [(0, 18, "m1"), (1, 18, "m2"), (0, 45, "m1"), (1, 150, "m2"), (0, 218, "m1")] as [(Int, CGFloat, String)] {
        try panel.clickRow(row, x)
        #expect(panel.chosen == id, "row \(row) at \(x)")
    }
    #expect(!panel.model.canUndo, "a choice in the panel is no step")
}

/// The three buttons, pressed: each is one undo step, and one that is disabled
/// does nothing.
@MainActor
@Test func theSymbolsPanelsNewButtonsDoWhatTheySay() throws {
    let panel = try ClickedSymbols()
    defer { panel.close() }
    let model = panel.model, before = documentToTestJson(model.document)
    for button in ["sym_redefine", "sym_duplicate", "sym_detach"] { try panel.press(button) }
    #expect(documentToTestJson(model.document) == before && !model.canUndo, "nothing is selected")

    try panel.clickRow(0, 18)
    try panel.press("sym_duplicate")
    #expect(model.document.symbols.map(\.name) == ["Star", "Star copy", nil])
    #expect(panel.chosen == model.document.symbols[1].id, "the copy is the panel's master")
    model.undo()
    #expect(documentToTestJson(model.document) == before)

    Controller(model: model).setSelection([.all([0, 1])])
    panel.wait(0.05)
    try panel.clickRow(0, 18)
    try panel.press("sym_redefine")
    if case .ellipse = model.document.symbols[0] {} else { Issue.record("Star is the circle") }
    #expect(model.document.symbols[0].name == "Star")
    try panel.press("sym_detach")
    #expect(model.document.layers[0].children[1].id == "d1")
    if case .live = model.document.layers[0].children[1] { Issue.record("the instance is a drawing of its own again") }
    model.undo()
    model.undo()
    #expect(documentToTestJson(model.document.replacing(selection: [])) == before)
}

/// Thirty masters, each of two instances of the next: 2^30 rects if all were
/// drawn. Twin of Rust's `a_picture_unfolds_only_so_much`. On the main thread, as
/// the app: the stack of the others is small for thirty levels in a debug build.
@MainActor @Test func aPictureUnfoldsOnlySoMuch() throws {
    let chain = (0..<30).map { i in
        let next = Element.live(.reference(ReferenceElem(target: ElementRef("m\(i + 1)"), name: nil, id: nil)))
        return Element.group(Group(children: [next, next], id: "m\(i)"))
    }
    let doc = Document(layers: [Layer(children: [])],
                       symbols: chain + [.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "m30"))])
    func rects(_ e: Element) -> Int {
        if case .rect = e { return 1 }
        if case .group(let g) = e { return g.children.reduce(0) { $0 + rects($1) } }
        return 0
    }
    #expect(SymbolsPanel.pictureElement(doc, "m27").map(rects) == 8)
    #expect(try #require(SymbolsPanel.pictureElement(doc, "m0").map(rects)) <= SymbolsPanel.pictureParts)
}
