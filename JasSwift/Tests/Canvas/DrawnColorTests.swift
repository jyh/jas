import AppKit
import Testing
@testable import JasLib

// TOOLS.md, *The Eyedropper*: Shift and a click take the colour of the drawing
// at the point.

private func rect(_ x: Double, _ color: Color, opacity: Double = 1) -> Element {
    .rect(Rect(x: x, y: 0, width: 20, height: 20, fill: Fill(color: color, opacity: opacity)))
}
private func same(_ a: Color?, _ r: Double, _ g: Double, _ b: Double) -> Bool {
    guard let (x, y, z, _) = a?.toRgba() else { return false }
    return abs(x * 255 - r) <= 1 && abs(y * 255 - g) <= 1 && abs(z * 255 - b) <= 1
}

/// Three squares of 20 pt off any artboard, seen at zoom 2 from (10, 0): one
/// plain, one half red, and a selected one at the end.
@MainActor private func canvas(knockoutPage: Bool = false) -> CanvasNSView {
    let doc = Document(layers: [Layer(children: [
        rect(0, Color(r: 200.0 / 255, g: 90.0 / 255, b: 30.0 / 255)), rect(20, Color(r: 1, g: 0, b: 0), opacity: 0.5),
        rect(40, Color(r: 0, g: 0, b: 1))])], selectedLayer: 0, selection: [ElementSelection.all([0, 2])],
                       documentSetup: DocumentSetup(pageKnockoutGroup: knockoutPage))
    let model = Model(document: doc)
    (model.zoomLevel, model.viewOffsetX, model.viewOffsetY) = (2, 10, 0)
    let view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 300, height: 100))
    view.controller = Controller(model: model)
    view.document = doc
    return view
}

@MainActor @Test func theDrawingHasAColourAtAPoint() {
    let view = canvas()
    #expect(same(view.drawnColor(at: NSPoint(x: 12, y: 2)), 200, 90, 30))
    #expect(same(view.drawnColor(at: NSPoint(x: 70, y: 38)), 255, 127.5, 127.5), "on white paper")
    #expect(same(view.drawnColor(at: NSPoint(x: 91, y: 1)), 0, 0, 255), "without the handle at the corner")
    #expect(view.drawnColor(at: NSPoint(x: 5, y: 10)) == nil, "nothing is drawn there")
    #expect(view.drawnColor(at: NSPoint(x: 12, y: 42)) == nil)
}

/// A knockout page lays each layer on what is under the page. Here that is
/// nothing: the grey of the pasteboard is no part of the drawing.
@MainActor @Test func aKnockoutPageBringsNoPasteboardIntoTheColour() {
    let view = canvas(knockoutPage: true)
    #expect(view.drawnColor(at: NSPoint(x: 5, y: 10)) == nil, "nothing is drawn there")
    #expect(same(view.drawnColor(at: NSPoint(x: 70, y: 38)), 255, 127.5, 127.5), "on white paper")
}

@MainActor @Test func shiftAndAClickOfTheEyedropperTakeTheColour() throws {
    let view = canvas(), model = try #require(view.controller?.model)
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = view
    func press(_ x: Double, _ y: Double, _ tool: Tool, _ mods: NSEvent.ModifierFlags) throws {
        view.currentTool = tool
        let e = try #require(NSEvent.mouseEvent(
            with: .leftMouseDown, location: view.convert(NSPoint(x: x, y: y), to: nil), modifierFlags: mods, timestamp: 0,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
        view.mouseDown(with: e)
        view.document = model.document
    }
    func fill() -> Color? { model.document.getElement([0, 2]).fill?.color }
    try press(12, 2, .eyedropper, [.shift])
    #expect(same(fill(), 200, 90, 30), "the selected one gets it")
    #expect(same(model.defaultFill?.color, 200, 90, 30), "and the next ones")
    #expect(model.canUndo)
    try press(5, 10, .eyedropper, [.shift])
    #expect(same(fill(), 200, 90, 30), "nothing is drawn there")
    model.undo()
    #expect(same(fill(), 0, 0, 255), "one step")
}
