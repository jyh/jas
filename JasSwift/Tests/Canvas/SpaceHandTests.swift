import AppKit
import Testing
@testable import JasLib

// Space lends the Hand tool and gives the tool before it back (HAND_TOOL.md, "Spacebar
// pass-through"; row 838: the tool came back only if the canvas heard Space let go).

private func key(_ c: String, _ code: UInt16, _ type: NSEvent.EventType, _ mods: NSEvent.ModifierFlags = []) throws -> NSEvent {
    try #require(NSEvent.keyEvent(
        with: type, location: .zero, modifierFlags: mods, timestamp: 0, windowNumber: 0,
        context: nil, characters: c, charactersIgnoringModifiers: c, isARepeat: false, keyCode: code))
}
private func space(_ type: NSEvent.EventType) throws -> NSEvent { try key(" ", 49, type) }

/// A canvas with the keys in a window of its own, as the app joins them: the tool a key
/// asks for is the canvas's tool from then on.
@MainActor private struct Canvas {
    let model = Model(), view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 100, height: 100))
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
    let beside = NSTextField(frame: NSRect(x: 100, y: 0, width: 50, height: 20))

    init(_ tool: Tool) {
        window.isReleasedWhenClosed = false
        window.contentView?.addSubview(view); window.contentView?.addSubview(beside)
        view.controller = Controller(model: model)
        view.currentTool = tool
        window.makeFirstResponder(view)
    }
    /// The tool that was asked for since the last time, now the canvas's; nil for none.
    func asked() -> Tool? {
        guard let id = model.toolRequest?.id, let tool = Tool.allCases.first(where: { yamlToolString($0) == id }) else { return nil }
        model.toolRequest = nil
        view.currentTool = tool
        return tool
    }
}

@MainActor @Test func spaceLendsTheHandUntilItIsLetGo() throws {
    let c = Canvas(.pen)
    c.view.keyDown(with: try space(.keyDown))
    #expect(c.asked() == .hand)
    c.view.keyDown(with: try space(.keyDown))
    #expect(c.asked() == nil, "a key held down says itself again")
    c.view.keyUp(with: try space(.keyUp))
    #expect(c.asked() == .pen)
    c.view.keyUp(with: try space(.keyUp))
    #expect(c.asked() == nil, "nothing is lent")
    c.view.keyDown(with: try space(.keyDown))
    #expect(c.asked() == .hand)
    c.view.currentTool = .rect
    c.view.keyDown(with: try space(.keyDown))
    c.view.keyUp(with: try space(.keyUp))
    #expect(c.asked() == .pen, "another tool chosen while Space is down is not the one before it")
}

/// Every way the canvas can lose the keys with Space down: Space is let go where it does not hear.
@MainActor @Test func theToolComesBackWhenTheKeysAreLost() throws {
    let ways: [(String, @MainActor (Canvas) -> Void)] = [
        ("another application or window", { NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: $0.window) }),
        ("a text field beside it", { $0.window.makeFirstResponder($0.beside) }),
    ]
    for (how, lose) in ways {
        let c = Canvas(.pen)
        lose(c)
        #expect(c.asked() == nil, "\(how): no Space, no tool to give back")
        c.window.makeFirstResponder(c.view)
        c.view.keyDown(with: try space(.keyDown))
        #expect(c.asked() == .hand, "\(how): control")
        lose(c)
        #expect(c.asked() == .pen, "\(how)")
        lose(c)
        #expect(c.asked() == nil, "\(how): once")
        // Another tool, and Space again: that one is lent from, and that one comes back.
        c.window.makeFirstResponder(c.view)
        c.view.currentTool = .rect
        c.view.keyDown(with: try space(.keyDown))
        #expect(c.asked() == .hand, "\(how): Space lends again")
        c.view.keyUp(with: try space(.keyUp))
        #expect(c.asked() == .rect, "\(how): the tool of now, not the one of then")
    }
}

/// Another window's loss is not this canvas's, and the Hand itself is lent by nobody.
@MainActor @Test func theToolStaysLentWhileTheKeysAreHere() throws {
    let c = Canvas(.pen), other = Canvas(.pen)
    c.view.keyDown(with: try space(.keyDown))
    #expect(c.asked() == .hand)
    NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: other.window)
    #expect(c.asked() == nil, "another window")
    c.window.makeFirstResponder(c.view)
    #expect(c.asked() == nil, "a press on the canvas gives it the keys it has")
    c.view.keyUp(with: try space(.keyUp))
    #expect(c.asked() == .pen)

    let hand = Canvas(.hand)
    hand.view.keyDown(with: try space(.keyDown))
    #expect(hand.asked() == nil)
    NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: hand.window)
    #expect(hand.asked() == nil, "the Hand was chosen, so it stays")
}

/// Row 840, HAND_TOOL.md "Edge cases": while Space lends the Hand, another tool's key does
/// nothing. The web's twin is `row840_another_tools_key_does_nothing_while_space_lends_the_hand`.
@MainActor @Test func anotherToolsKeyDoesNothingWhileSpaceLendsTheHand() throws {
    let c = Canvas(.pen)
    c.view.keyDown(with: try key("z", 6, .keyDown))
    #expect(c.asked() == .zoom, "control: with no Space the key takes its tool")
    c.view.currentTool = .pen
    for (k, code, mods) in [("z", 6, []), ("V", 9, .shift), ("h", 4, [])] as [(String, UInt16, NSEvent.ModifierFlags)] {
        c.view.keyDown(with: try space(.keyDown))
        #expect(c.asked() == .hand, "control: Space lends the Hand")
        c.view.keyDown(with: try key(k, code, .keyDown, mods))
        #expect(c.asked() == nil, "\(k): the Hand stays")
        c.view.keyUp(with: try key(k, code, .keyUp, mods))
        #expect(c.asked() == nil, "\(k): its release says nothing")
        c.view.keyUp(with: try space(.keyUp))
        #expect(c.asked() == .pen, "\(k): the tool before Space comes back")
    }
    c.view.keyDown(with: try key("z", 6, .keyDown))
    #expect(c.asked() == .zoom, "after Space the key takes its tool again")
    // The Hand by its own key is lent by nobody.
    c.view.keyDown(with: try key("h", 4, .keyDown))
    #expect(c.asked() == .hand)
    c.view.keyDown(with: try space(.keyDown))
    c.view.keyDown(with: try key("p", 35, .keyDown))
    #expect(c.asked() == .pen)
}

/// A tool's key in the middle of a drag takes the drag back, as Escape does, and
/// leaves no undo step. Rust `another_tool_in_the_middle_of_a_drag_takes_it_back`.
@MainActor @Test func anotherToolInTheMiddleOfADragTakesItBack() throws {
    for tool in [Tool.selection, .interiorSelection, .partialSelection] {
        let c = Canvas(tool)
        let rect = Element.rect(Rect(x: 10, y: 10, width: 20, height: 20, fill: Fill(color: Color(r: 1, g: 0, b: 0))))
        c.model.setDocumentForTest(Document(layers: [Layer(children: [rect])], selectedLayer: 0, selection: []))
        c.view.document = c.model.document
        let ctx = try #require(c.view.toolContext), hand = try #require(c.view.tools[tool])
        let at = tool == .partialSelection ? 10.0 : 20.0
        let before = documentToTestJson(c.model.document), undos = c.model.canUndo
        hand.onPress(ctx, x: at, y: at, shift: false, alt: false)
        hand.onMove(ctx, x: at + 5, y: at + 5, shift: false, alt: false, dragging: true)
        hand.onMove(ctx, x: at + 9, y: at + 9, shift: false, alt: false, dragging: true)
        #expect(documentToTestJson(c.model.document) != before, "\(tool): control, the drag moves it")
        c.view.document = c.model.document
        c.view.keyDown(with: try key("m", 46, .keyDown))
        #expect(c.asked() == .rect, "\(tool): the key asks for the rectangle")
        #expect(c.model.document.layers == Document(layers: [Layer(children: [rect])], selectedLayer: 0, selection: []).layers, "\(tool)")
        #expect(c.model.canUndo == undos, "\(tool): no step")
    }
}
