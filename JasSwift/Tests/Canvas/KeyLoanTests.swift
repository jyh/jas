import AppKit
import Testing
@testable import JasLib

// TOOLS.md, *The key Z lends the Zoom tool*, and the steps that glide. Rust's
// `z_lends_the_zoom_tool_when_the_pointer_is_pressed_meanwhile` and
// `a_step_of_the_view_glides_to_its_end`.

private func key(_ c: String, _ code: UInt16, _ type: NSEvent.EventType, again: Bool = false) throws -> NSEvent {
    try #require(NSEvent.keyEvent(
        with: type, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
        context: nil, characters: c, charactersIgnoringModifiers: c, isARepeat: again, keyCode: code))
}

@MainActor private struct Canvas {
    let model = Model(), view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 100, height: 100))
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 100), styleMask: [.titled], backing: .buffered, defer: false)

    init(_ tool: Tool) {
        window.isReleasedWhenClosed = false
        window.contentView?.addSubview(view)
        view.controller = Controller(model: model)
        view.currentTool = tool
        window.makeFirstResponder(view)
    }
    func asked() -> Tool? {
        guard let id = model.toolRequest?.id, let tool = Tool.allCases.first(where: { yamlToolString($0) == id }) else { return nil }
        model.toolRequest = nil
        view.currentTool = tool
        return tool
    }
    func z(_ type: NSEvent.EventType, again: Bool = false) throws {
        let e = try key("z", 6, type, again: again)
        if type == .keyDown { view.keyDown(with: e) } else { view.keyUp(with: e) }
    }
    func press() throws {
        let e = try #require(NSEvent.mouseEvent(
            with: .leftMouseDown, location: NSPoint(x: 50, y: 50), modifierFlags: [], timestamp: 0,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1))
        view.mouseDown(with: e)
    }
}

@MainActor @Test func zLendsTheZoomToolWhenThePointerIsPressedMeanwhile() throws {
    let c = Canvas(.pen)
    try c.z(.keyDown)
    #expect(c.asked() == .zoom)
    try c.z(.keyUp)
    #expect(c.asked() == nil, "a tap chooses it")

    c.view.currentTool = .pen
    try c.z(.keyDown)
    #expect(c.asked() == .zoom)
    try c.press()
    try c.z(.keyDown, again: true)
    #expect(c.asked() == nil, "a key held down says itself again")
    c.view.keyUp(with: try key("x", 7, .keyUp))
    #expect(c.asked() == nil, "another key goes up")
    try c.z(.keyUp)
    #expect(c.asked() == .pen)
    try c.z(.keyUp)
    #expect(c.asked() == nil, "once")

    try c.z(.keyDown)
    #expect(c.asked() == .zoom)
    try c.press()
    NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: c.window)
    #expect(c.asked() == .pen, "the window loses the keys")

    try c.z(.keyDown)
    #expect(c.asked() == .zoom)
    try c.press()
    c.view.currentTool = .rect
    try c.z(.keyUp)
    #expect(c.asked() == nil, "another tool was chosen meanwhile")

    c.view.currentTool = .pen
    try c.z(.keyDown)
    #expect(c.asked() == .zoom)
    try c.press()
    c.view.keyDown(with: try key(" ", 49, .keyDown))
    #expect(c.asked() == .hand)
    try c.z(.keyUp)
    #expect(c.asked() == nil, "Space has the Hand still")
    c.view.keyUp(with: try key(" ", 49, .keyUp))
    #expect(c.asked() == .pen)
}

@Test func aStepOfTheViewGlidesToItsEnd() {
    let a = ShownView(zoom: 1, x: 10, y: 20), b = ShownView(zoom: 4, x: -290, y: -580)
    let m = Model()
    func put(_ v: ShownView) { (m.zoomLevel, m.viewOffsetX, m.viewOffsetY) = (v.zoom, v.x, v.y) }
    func step() {
        let shown = m.view
        m.finishGlide()
        put(b)
        m.glide(from: shown)
    }
    put(a)
    step()
    #expect(m.view == b && !m.isGliding, "no window: at once")

    m.mayGlide = true
    put(a)
    step()
    #expect(m.view == a && m.isGliding, "nothing has moved yet")
    #expect(m.stepGlide(now: 5000))
    #expect(m.view == a, "the first frame is the start of its clock")
    // Half the time is seven eighths of the way: 4 to the 7/8.
    #expect(m.stepGlide(now: 5080))
    let v = m.view
    #expect(abs(v.zoom - pow(4, 0.875)) < 1e-12)
    // Both views show the point (100, 200) at (110, 220).
    #expect(abs(100 * v.zoom + v.x - 110) < 1e-9 && abs(200 * v.zoom + v.y - 220) < 1e-9)
    // The next step starts at the goal, and glides from what is shown.
    step()
    #expect(m.view == v)
    m.finishGlide()
    #expect(m.view == b && !m.isGliding, "a press: at the end now")
    // The end is exact, and a step that only moves glides too.
    put(ShownView(zoom: 4, x: 0, y: -580))
    step()
    #expect(m.stepGlide(now: 0) && m.stepGlide(now: 80))
    #expect(abs(m.view.x + 290 * 0.875) < 1e-9 && m.view.zoom == 4)
    #expect(!m.stepGlide(now: 161) && !m.stepGlide(now: 200))
    #expect(m.view == b && !m.isGliding)
    step()
    #expect(!m.isGliding, "a step that leads nowhere")
}

/// The menu's steps glide where they may, and end where they end without it.
@Test func theStepsOfTheViewMenuGlide() {
    for name in ViewActions.names where name != "fit_selection" {
        let board = Artboard(id: "ab000001", name: "Artboard 1", x: 0, y: 0, width: 612, height: 792,
                             fill: .transparent, showCenterMark: false, showCrossHairs: false,
                             showVideoSafeAreas: false, videoRulerPixelAspectRatio: 1.0)
        let doc = Document(layers: [Layer(children: [])], selectedLayer: 0, selection: [], artboards: [board])
        let still = Model(document: doc), gliding = Model(document: doc)
        for m in [still, gliding] { (m.zoomLevel, m.viewOffsetX, m.viewOffsetY) = (3, 100, 50) }
        gliding.mayGlide = true
        ViewActions.dispatch(name, model: still)
        ViewActions.dispatch(name, model: gliding)
        #expect(still.view != ShownView(zoom: 3, x: 100, y: 50), "\(name): control")
        #expect(gliding.isGliding && gliding.view == ShownView(zoom: 3, x: 100, y: 50), "\(name)")
        gliding.finishGlide()
        #expect(gliding.view == still.view, "\(name)")
    }
}

/// Zoom to Selection on a flat box: the side there is decides, and a point
/// comes to the middle at the zoom there is. Rust's `zoom_to_a_flat_selection`.
@Test func zoomToAFlatSelection() {
    for (y2, want) in [(400.0, ShownView(zoom: 560 / 300, x: 400 - 500 * (560.0 / 300), y: 300 - 250 * (560.0 / 300))),
                       (100.0, ShownView(zoom: 4, x: -1600, y: -100))] {
        let line = Element.line(Line(x1: 500, y1: 100, x2: 500, y2: y2))
        let m = Model(document: Document(layers: [Layer(children: [line])], selectedLayer: 0, selection: [ElementSelection.all([0, 0])]))
        (m.viewportW, m.viewportH, m.zoomLevel) = (800, 600, 4)
        ViewActions.dispatch("fit_selection", model: m)
        #expect(abs(m.zoomLevel - want.zoom) < 1e-9 && abs(m.viewOffsetX - want.x) < 1e-9 && abs(m.viewOffsetY - want.y) < 1e-9, "\(m.view)")
    }
}

/// The arrow keys are the polygon's and the star's only while one is drawn;
/// else they nudge the selection.
@Test func theArrowsAreTakenOnlyWhileAPolygonIsDrawn() throws {
    let tools = try #require(WorkspaceData.load()?.data["tools"] as? [String: Any])
    for id in ["polygon", "star"] {
        let spec = try #require(tools[id] as? [String: Any])
        let tool = try #require(YamlTool.fromWorkspaceTool(spec))
        let m = Model()
        let ctx = ToolContext(model: m, controller: Controller(model: m),
                              hitTestSelection: { _ in false }, hitTestHandle: { _ in nil },
                              hitTestText: { _ in nil }, hitTestPathCurve: { _, _ in nil },
                              requestUpdate: {}, drawElementOverlay: { _, _, _ in })
        #expect(!tool.claimsKey("ArrowUp"), "\(id): idle")
        tool.onPress(ctx, x: 10, y: 10, shift: false, alt: false)
        #expect(tool.claimsKey("ArrowUp") && tool.claimsKey("ArrowDown"), "\(id)")
        #expect(!tool.claimsKey("ArrowLeft"), "\(id)")
        tool.onRelease(ctx, x: 60, y: 60, shift: false, alt: false)
        #expect(!tool.claimsKey("ArrowUp"), "\(id): drawn")
    }
}
