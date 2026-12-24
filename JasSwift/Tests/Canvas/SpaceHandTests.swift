import AppKit
import Testing
@testable import JasLib

// Space lends the Hand tool and gives the tool before it back (HAND_TOOL.md, "Spacebar
// pass-through"; row 838: the tool came back only if the canvas heard Space let go).

private func space(_ type: NSEvent.EventType) throws -> NSEvent {
    try #require(NSEvent.keyEvent(
        with: type, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0,
        context: nil, characters: " ", charactersIgnoringModifiers: " ", isARepeat: false, keyCode: 49))
}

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
