import AppKit
import Testing
@testable import JasLib

// Shift or Alt pressed or let go while the pointer rests is seen at once, also in the
// middle of a drag (TOOLS.md, "Keys", `follows_modifiers`). What the keys do is the
// gesture corpus's; this is the way of the Mac's own events to the tool.

private func mouse(_ type: NSEvent.EventType, _ x: Double, _ y: Double, _ mods: NSEvent.ModifierFlags, in window: NSWindow) throws -> NSEvent {
    try #require(NSEvent.mouseEvent(
        with: type, location: NSPoint(x: x, y: y), modifierFlags: mods, timestamp: 0, windowNumber: window.windowNumber,
        context: nil, eventNumber: 0, clickCount: 1, pressure: type == .leftMouseUp ? 0 : 1))
}
private func flags(_ mods: NSEvent.ModifierFlags, in window: NSWindow) throws -> NSEvent {
    try #require(NSEvent.keyEvent(
        with: .flagsChanged, location: .zero, modifierFlags: mods, timestamp: 0, windowNumber: window.windowNumber,
        context: nil, characters: "", charactersIgnoringModifiers: "", isARepeat: false, keyCode: 56))
}

@MainActor private struct Canvas {
    let model = Model(), view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 200, height: 200))
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 200), styleMask: [.titled], backing: .buffered, defer: false)
    let tool: YamlTool

    init(_ kind: Tool, _ document: Document) throws {
        window.isReleasedWhenClosed = false
        window.contentView?.addSubview(view)
        model.editDocument(document)
        view.controller = Controller(model: model)
        view.currentTool = kind
        window.makeFirstResponder(view)
        tool = try #require(view.activeTool as? YamlTool)
    }
    func number(_ name: String) -> Double? { (tool.toolState(name) as? NSNumber)?.doubleValue }
    /// Where the only element of the first layer stands.
    var rects: [Double] { model.document.layers[0].children.compactMap { if case .rect(let r) = $0 { r.x } else { nil } } }
}

@MainActor @Test func aLineSnapsToItsStepWhenShiftGoesDown() throws {
    let c = try Canvas(.line, Document(layers: [Layer(children: [])], selectedLayer: 0, selection: []))
    c.view.mouseDown(with: try mouse(.leftMouseDown, 20, 100, [], in: c.window))
    c.view.mouseDragged(with: try mouse(.leftMouseDragged, 120, 110, [], in: c.window))
    let (start, free) = (try #require(c.number("start_y")), try #require(c.number("cur_y")))
    #expect(abs(start - free) == 10, "control: the line is free")
    c.view.flagsChanged(with: try flags(.shift, in: c.window))
    #expect(c.number("cur_y") == start, "Shift goes down: level, without a move of the pointer")
    c.view.flagsChanged(with: try flags([], in: c.window))
    #expect(c.number("cur_y") == free, "Shift is let go: under the pointer again")
    c.view.flagsChanged(with: try flags([.shift, .option], in: c.window))
    #expect(c.number("cur_y") == start)
    c.view.mouseUp(with: try mouse(.leftMouseUp, 120, 110, [.shift, .option], in: c.window))
    guard case .line(let line)? = c.model.document.layers[0].children.first else { Issue.record("no line"); return }
    #expect(line.y1 == line.y2 && line.x1 == -80 + line.x2 - 120, "level, twice as long as the drag")
}

@MainActor @Test func altInTheMiddleOfAMoveLeavesTheOriginalAtOnce() throws {
    let rect = Element.rect(Rect(x: 20, y: 20, width: 40, height: 40, fill: Fill(color: .black)))
    let c = try Canvas(.selection, Document(layers: [Layer(children: [rect])], selectedLayer: 0, selection: []))
    // The view may be flipped: the middle of the rect lies 40 below its top.
    let top = c.view.isFlipped ? 160.0 : 40.0
    c.view.mouseDown(with: try mouse(.leftMouseDown, 40, top, [], in: c.window))
    c.view.mouseDragged(with: try mouse(.leftMouseDragged, 90, top, [], in: c.window))
    #expect(c.rects == [70], "control: the rect itself moves")
    c.view.flagsChanged(with: try flags(.option, in: c.window))
    #expect(c.rects == [20, 70], "Alt goes down: the rect is back, a copy is at the pointer")
    c.view.flagsChanged(with: try flags([], in: c.window))
    #expect(c.rects == [70], "Alt is let go: no copy")
    c.view.mouseUp(with: try mouse(.leftMouseUp, 90, top, [], in: c.window))
    #expect(c.rects == [70])
}
