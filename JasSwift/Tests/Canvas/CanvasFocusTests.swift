import AppKit
import Testing
@testable import JasLib

// Row 930 (TRANSCRIPT.md: "There is a canvas that has focus"):
// On the Mac, if the window itself holds the keyboard (and no dialog is open),
// a canvas entering the window or taking over on a tab switch takes the
// keyboard without waiting for a canvas click. Never steals focus from a text
// box, a panel field, an open dialog, or another window.
//
// Dialog-interaction tests live in `DialogKeyViewTests` (`DialogKeysTests.swift`)
// so every test that opens a `DialogKeyView` stays serialized on `liveCount`.

private func keyDown(_ c: String, _ code: UInt16, in w: NSWindow) throws -> NSEvent {
    try #require(NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
        windowNumber: w.windowNumber, context: nil, characters: c,
        charactersIgnoringModifiers: c, isARepeat: false, keyCode: code))
}

@MainActor
private func makeWindow() -> NSWindow {
    let w = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 240, height: 140),
        styleMask: [.titled], backing: .buffered, defer: false)
    w.isReleasedWhenClosed = false
    return w
}

@MainActor
private func makeCanvas(tool: Tool = .selection) -> (Model, CanvasNSView) {
    let model = Model(document: Document.newEmptyDocument())
    let view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 160, height: 140))
    view.controller = Controller(model: model)
    view.currentTool = tool
    return (model, view)
}

@Suite(.serialized) struct CanvasFocusTests {

    @Test @MainActor func aCanvasPutIntoAWindowTakesTheKeyboardWithoutClicking() throws {
        let w = makeWindow()
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
        w.contentView = root
        defer { w.contentView = nil; w.close() }
        #expect(w.firstResponder === w, "control: a fresh window holds the keyboard itself")

        let (model, canvas) = makeCanvas(tool: .selection)
        root.addSubview(canvas)
        #expect(w.firstResponder === canvas, "row 930: entering the window gives the canvas focus")

        // Pressing 'h' on the window's current firstResponder switches to Hand
        // without any prior mouseDown on the canvas.
        w.firstResponder?.keyDown(with: try keyDown("h", 4, in: w))
        #expect(model.toolRequest?.id == yamlToolString(.hand),
                "tool letter H reaches the canvas straight after opening")
    }

    @Test @MainActor func aFocusedTextFieldKeepsTheKeyboardWhenACanvasEnters() async throws {
        let w = makeWindow()
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
        let field = NSTextField(frame: NSRect(x: 170, y: 10, width: 60, height: 22))
        root.addSubview(field)
        w.contentView = root
        defer { w.contentView = nil; w.close() }

        #expect(w.makeFirstResponder(field), "control: the text field takes focus")
        let editor = w.firstResponder
        #expect(editor !== w, "the field (or its field editor) holds focus")

        let (_, canvas) = makeCanvas()
        root.addSubview(canvas)
        try await Task.sleep(nanoseconds: 20_000_000)

        #expect(w.firstResponder !== canvas, "entering canvas must never steal from a focused field")
        #expect(w.firstResponder === editor, "the field being typed in keeps the keyboard")
    }

    @Test @MainActor func switchingToASecondTabGivesTheNewCanvasTheKeyboard() async throws {
        let w = makeWindow()
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
        w.contentView = root
        defer { w.contentView = nil; w.close() }

        // Order A: outgoing tab leaves before incoming tab enters.
        let (model1, tab1) = makeCanvas(tool: .selection)
        let (model2, tab2) = makeCanvas(tool: .selection)
        root.addSubview(tab1)
        #expect(w.firstResponder === tab1)

        tab1.removeFromSuperview()
        root.addSubview(tab2)
        #expect(w.firstResponder === tab2, "tab switch (remove then add): second tab takes focus")
        w.firstResponder?.keyDown(with: try keyDown("h", 4, in: w))
        #expect(model2.toolRequest?.id == yamlToolString(.hand))
        #expect(model1.toolRequest == nil)

        // Order B: incoming tab enters BEFORE outgoing tab leaves (SwiftUI diff order).
        let (model3, tab3) = makeCanvas(tool: .selection)
        root.addSubview(tab3)
        #expect(w.firstResponder === tab2, "tab3 must not steal while tab2 still holds focus")
        tab2.removeFromSuperview()
        for _ in 0..<50 where w.firstResponder !== tab3 {
            try await Task.sleep(nanoseconds: 1_000_000)
        }
        #expect(w.firstResponder === tab3, "tab switch (add then remove): new tab takes focus after old tab leaves")
        w.firstResponder?.keyDown(with: try keyDown("h", 4, in: w))
        #expect(model3.toolRequest?.id == yamlToolString(.hand))

        // Order C: a focused field keeps focus across a tab switch.
        let field = NSTextField(frame: NSRect(x: 170, y: 10, width: 60, height: 22))
        root.addSubview(field)
        #expect(w.makeFirstResponder(field))
        let editor = w.firstResponder
        let (_, tab4) = makeCanvas(tool: .selection)
        tab3.removeFromSuperview()
        root.addSubview(tab4)
        try await Task.sleep(nanoseconds: 20_000_000)
        #expect(w.firstResponder === editor, "a panel field being typed in keeps focus across a tab switch")
        #expect(w.firstResponder !== tab4)
    }

    /// Guards the `else if let prior` hand-over in `viewDidMoveToWindow()`:
    /// let the incoming tab's own `giveCanvasTheKeysLater` finish while the old
    /// tab still holds focus, THEN remove the old tab.
    @Test @MainActor func removingTheOldCanvasATurnLaterHandsFocusToTheStayingCanvas() async throws {
        let w = makeWindow()
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
        w.contentView = root
        defer { w.contentView = nil; w.close() }

        let (_, tab1) = makeCanvas(tool: .selection)
        let (model2, tab2) = makeCanvas(tool: .selection)
        root.addSubview(tab1)
        root.addSubview(tab2)
        // Drain tab2's initial async turn while tab1 still owns focus.
        try await Task.sleep(nanoseconds: 20_000_000)
        #expect(w.firstResponder === tab1, "control: tab1 still holds focus after tab2's own turn")

        tab1.removeFromSuperview()
        for _ in 0..<50 where w.firstResponder !== tab2 {
            try await Task.sleep(nanoseconds: 1_000_000)
        }
        #expect(w.firstResponder === tab2, "removing tab1 a turn later hands focus to tab2 via prior-window hand-over")
        w.firstResponder?.keyDown(with: try keyDown("h", 4, in: w))
        #expect(model2.toolRequest?.id == yamlToolString(.hand))
    }

    /// Guards `!view.isHidden` in `firstVisibleCanvas(in:)`: a hidden canvas
    /// never takes focus, and a visible canvas added beside it does.
    @Test @MainActor func aHiddenCanvasDoesNotTakeTheKeyboardAndAShownOneDoes() async throws {
        let w = makeWindow()
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
        w.contentView = root
        defer { w.contentView = nil; w.close() }
        #expect(w.firstResponder === w, "control: fresh window holds focus")

        let (_, hidden) = makeCanvas(tool: .selection)
        hidden.isHidden = true
        root.addSubview(hidden)
        try await Task.sleep(nanoseconds: 20_000_000)
        #expect(w.firstResponder === w, "a hidden canvas must not take the keyboard")

        let (_, shown) = makeCanvas(tool: .selection)
        root.addSubview(shown)
        try await Task.sleep(nanoseconds: 20_000_000)
        #expect(w.firstResponder === shown, "the visible canvas takes the keyboard once added")
    }

    @Test @MainActor func anotherWindowsFocusIsUntouched() async throws {
        let w1 = makeWindow(), w2 = makeWindow()
        let r1 = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
        let r2 = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
        let field = NSTextField(frame: NSRect(x: 10, y: 10, width: 80, height: 22))
        r1.addSubview(field)
        w1.contentView = r1
        w2.contentView = r2
        defer { w1.contentView = nil; w2.contentView = nil; w1.close(); w2.close() }

        #expect(w1.makeFirstResponder(field))
        let editor = w1.firstResponder
        let (_, canvas2) = makeCanvas()
        r2.addSubview(canvas2)
        try await Task.sleep(nanoseconds: 20_000_000)

        #expect(w2.firstResponder === canvas2, "w2's canvas takes focus in w2")
        #expect(w1.firstResponder === editor, "w1's focused field is untouched")
    }
}
