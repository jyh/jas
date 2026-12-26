import AppKit
import SwiftUI
import Testing
@testable import JasLib

// The keys of an open dialog (SCHEMA.md, "Keys While a Dialog Is Open"; row 733).

private func readFixture(_ rel: String) throws -> [String: Any] {
    let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../../test_fixtures").appendingPathComponent(rel)
    return try #require(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
}

/// The shared corpus, which the reference and Rust run too.
@Test func dialogKeyCorpus() throws {
    let corpus = try readFixture("dialog_keys/dialog_key_answers.json")
    let ws = try #require(WorkspaceData.load())
    var acts = ["dismiss": 0, "press": 0, "": 0]
    for c in try #require(corpus["cases"] as? [[String: Any]]) {
        let name = c["name"] as? String ?? "?"
        let dialog = try #require((c["dialog_spec"] as? [String: Any]) ?? ws.dialog(c["dialog"] as? String ?? ""), "\(name)")
        let ch = try #require(c["chord"] as? [String: Any])
        func flag(_ k: String) -> Bool { ch[k] as? Bool ?? false }
        let chord = KeyChord(key: ch["key"] as? String ?? "", ctrl: flag("ctrl"), shift: flag("shift"),
                             alt: flag("alt"), meta: flag("meta"))
        let got = dialogKey(dialog, chord, isRepeat: flag("repeat"), theControls: flag("the_controls"),
                            context: c["ctx"] as? [String: Any] ?? [:])
        let want = c["expected"] as? [String: Any]
        let act = want?["act"] as? String ?? ""
        acts[act, default: 0] += 1
        switch act {
        case "dismiss": #expect(got == .dismiss, "\(name)")
        case "press": #expect(got == .press(want?["widget"] as? String ?? ""), "\(name)")
        default: #expect(got == .nothing, "\(name)")
        }
    }
    #expect(acts.count == 3 && acts.values.allSatisfy { $0 >= 5 }, "positive control: \(acts)")
}

@MainActor private func press(_ code: UInt16, _ chars: String = "", _ mods: NSEvent.ModifierFlags = [],
                              in w: NSWindow? = nil, held: Bool = false) throws -> NSEvent {
    try #require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: mods, timestamp: 0,
                                  windowNumber: w?.windowNumber ?? 0, context: nil, characters: chars,
                                  charactersIgnoringModifiers: chars, isARepeat: held, keyCode: code))
}

private let enter: UInt16 = 36, escape: UInt16 = 53, backspace: UInt16 = 51, tab: UInt16 = 48, left: UInt16 = 123

/// Every kind of key, by what has the focus.
@Test @MainActor func aKeyBehindADialogReachesNothing() throws {
    let line = NSTextView(), lines = NSTextView(), canvas = CanvasNSView()
    line.isFieldEditor = true
    lines.isFieldEditor = false
    typealias Key = (UInt16, String, NSEvent.ModifierFlags)
    // key; then with a one-line box, a box of several lines, no box, the canvas
    let table: [(Key, [DialogKeyStep])] = [
        ((escape, "\u{1b}", []), [.dismiss, .dismiss, .dismiss, .dismiss]),
        ((escape, "\u{1b}", [.capsLock, .function]), [.dismiss, .dismiss, .dismiss, .dismiss]),
        ((escape, "\u{1b}", .shift), [.stop, .stop, .stop, .stop]),
        ((escape, "\u{1b}", .command), [.stop, .stop, .stop, .stop]),
        ((enter, "\r", []), [.enterAndPress, .pass, .enterAndPress, .enterAndPress]),
        ((76, "\u{3}", .numericPad), [.enterAndPress, .pass, .enterAndPress, .enterAndPress]),
        ((enter, "\r", .shift), [.stop, .pass, .stop, .stop]),
        ((enter, "\r", .command), [.stop, .stop, .stop, .stop]),
        ((backspace, "\u{7f}", []), [.pass, .pass, .stop, .stop]),
        ((117, "\u{f728}", []), [.pass, .pass, .stop, .stop]),
        ((9, "v", []), [.pass, .pass, .stop, .stop]),
        ((0, "a", .option), [.pass, .pass, .stop, .stop]),
        ((tab, "\t", []), [.pass, .pass, .pass, .stop]),
        ((49, " ", []), [.pass, .pass, .pass, .stop]),
        ((left, "\u{f702}", []), [.pass, .pass, .pass, .stop]),
        ((left, "\u{f702}", .command), [.pass, .pass, .stop, .stop]),
        ((6, "z", .command), [.stop, .stop, .stop, .stop]),
        ((1, "s", .command), [.stop, .stop, .stop, .stop]),
        ((4, "h", .command), [.pass, .pass, .pass, .pass]),
    ]
    for ((code, chars, mods), want) in table {
        for (focus, step) in zip([line, lines, nil, canvas] as [NSResponder?], want) {
            let got = dialogKeyStep(try press(code, chars, mods), focus: focus)
            #expect(got == step, "\(code) \(chars.debugDescription) \(mods.rawValue) with \(focus.map { "\(type(of: $0))" } ?? "none")")
        }
    }
    for code in [enter, escape] {
        #expect(dialogKeyStep(try press(code, "\r", [], held: true), focus: nil) == .stop, "a held \(code)")
    }
    line.setMarkedText("e", selectedRange: NSRange(location: 1, length: 0), replacementRange: NSRange(location: 0, length: 0))
    #expect(line.hasMarkedText(), "fixture")
    for code in [enter, escape] { #expect(dialogKeyStep(try press(code, "\r"), focus: line) == .pass, "a letter being composed") }
}

/// The X, a press outside the dialog and Escape do what Cancel does. Until row 733
/// they closed the store's dialog alone, and a preview stayed in the drawing.
@Test @MainActor func aDialogDismissedPutsItsPreviewBackAndReturnsToItsParent() throws {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 40, height: 20))
    let m = Model(document: Document(layers: [Layer(children: [rect])]))
    Controller(model: m).selectAll()
    let before = documentToTestJson(m.document)
    let shown = DialogWidgetActions.openToolOptions("rotate_options", model: m)
    let typed: [String: Any] = ["address": ["id": "ro_angle"], "event": "commit", "value": "30"]
    #expect(dialogEventRoute(typed, model: m) == nil)
    #expect(documentToTestJson(m.document) != before, "fixture: the preview is drawn")
    #expect(DialogWidgetActions.dismiss(shown, model: m)?.id == nil)
    #expect(m.stateStore.getDialogId() == nil)
    #expect(documentToTestJson(m.document) == before)

    // Layer Options and the Color Picker over it, by the actions that open them.
    let ws = try #require(WorkspaceData.load())
    func opens(_ action: String, _ params: [String: Any]) -> YamlDialogState? {
        runEffects([["dispatch": ["action": action, "params": params]]], ctx: [:], store: m.stateStore,
                   actions: ws.actions(), dialogs: ws.dialogs())
        return yamlDialogStateFromStore(m.stateStore)
    }
    var parent = opens("open_layer_options", ["mode": "\"create\""])
    parent?.anchor = CGPoint(x: 3, y: 4)
    #expect(DialogWidgetActions.openNow(parent, model: m)?.anchor == CGPoint(x: 3, y: 4), "the same dialog keeps its place")
    let child = opens("open_color_picker", ["target": "\"dialog.color\"", "color": "dialog.color"])
    #expect(child?.id == "color_picker" && m.stateStore.dialogDepth() == 2, "fixture: one is open over the other")
    #expect(DialogWidgetActions.openNow(parent, model: m)?.id == "color_picker", "the one opened over it is shown")
    #expect(DialogWidgetActions.openNow(parent, model: m)?.anchor == nil)
    #expect(DialogWidgetActions.dismiss(child, model: m)?.id == "layer_options", "and its parent after it")
}

/// A text box that says when its own Enter came.
private final class WordBox: NSTextView {
    var told: (() -> Void)?
    override func insertNewline(_ sender: Any?) { told?() }
}

/// A control that counts how often it got the keys.
private final class Stop: NSView {
    var got = 0
    override var acceptsFirstResponder: Bool { true }
    override func becomeFirstResponder() -> Bool { got += 1; return true }
}

/// The tests with a window: one after the other, for they share the process's
/// count of monitors.
@Suite(.serialized) struct DialogKeyViewTests {

/// The view behind a dialog's body: its monitor is there while the dialog is, once,
/// and it answers for the keys of its own window alone.
@Test @MainActor func theDialogTakesTheKeysOfItsWindowWhileItIsOpen() async throws {
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
    let other = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 50, height: 50), styleMask: [.titled], backing: .buffered, defer: false)
    for win in [w, other] { win.isReleasedWhenClosed = false }
    let root = NSView(), canvas = CanvasNSView(), v = DialogKeyView()
    root.addSubview(canvas)
    w.contentView = root
    defer { w.contentView = nil }
    #expect(w.makeFirstResponder(canvas))
    let base = DialogKeyView.liveCount
    var told: [String] = []
    func acts(_ id: String) -> DialogKeys.Acts {
        .init(dialogId: id, dismiss: { told.append("dismiss \(id)") }, pressTheDefault: { told.append("press \(id)") })
    }
    #expect(!v.takes(try press(backspace, "\u{7f}", in: w)), "none is open")
    v.open(acts("a"))
    root.addSubview(v)
    v.open(acts("a"))
    #expect(DialogKeyView.liveCount == base + 1, "drawn twice, one monitor")
    await MainActor.run {}
    try await Task.sleep(nanoseconds: 1_000_000)
    #expect(w.firstResponder === v, "the focus moved into the dialog")
    #expect(v.takes(try press(backspace, "\u{7f}", in: w)) && told.isEmpty)
    #expect(!v.takes(try press(backspace, "\u{7f}", in: other)), "another window's key")
    #expect(v.takes(try press(escape, "\u{1b}", in: w)) && told == ["dismiss a"])
    #expect(v.takes(try press(enter, "\r", in: w)) && told.count == 1, "the button is asked for a turn later")
    for _ in 0..<50 where told.count < 2 { try await Task.sleep(nanoseconds: 1_000_000) }
    #expect(told == ["dismiss a", "press a"])
    #expect(v.takes(try press(enter, "\r", in: w)))
    #expect(w.makeFirstResponder(canvas))
    v.open(acts("b"))
    try await Task.sleep(nanoseconds: 20_000_000)
    #expect(told.count == 2, "an Enter given to one dialog presses nothing in the next")
    #expect(w.firstResponder === v, "the focus moves into the next dialog too")
    v.removeFromSuperview()
    v.close()
    v.close()
    #expect(DialogKeyView.liveCount == base, "a monitor left behind eats the app's keys")
    for _ in 0..<50 where w.firstResponder !== canvas { try await Task.sleep(nanoseconds: 1_000_000) }
    #expect(w.firstResponder === canvas, "and the canvas has the keys again")
}

/// Tab goes round inside the dialog, both ways, and nothing behind it has the keys
/// on the way (row 738).
@Test @MainActor func tabGoesRoundInsideADialog() async throws {
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
    w.isReleasedWhenClosed = false
    w.autorecalculatesKeyViewLoop = false
    let root = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
    let v = DialogKeyView(frame: NSRect(x: 0, y: 0, width: 100, height: 60))
    let end = DialogKeysEndView(frame: NSRect(x: 100, y: 0, width: 0, height: 0))
    let before = Stop(frame: NSRect(x: 120, y: 0, width: 80, height: 40)), after = Stop(frame: NSRect(x: 120, y: 50, width: 80, height: 40))
    let one = Stop(frame: NSRect(x: 5, y: 5, width: 20, height: 20)), two = Stop(frame: NSRect(x: 35, y: 5, width: 20, height: 20))
    func ring(_ views: [NSView]) {
        root.subviews = views
        for (a, b) in zip(views, views.dropFirst() + views.prefix(1)) { a.nextKeyView = b }
    }
    ring([before, v, one, two, end, after])
    w.contentView = root
    defer { v.close(); w.contentView = nil }
    /// A Tab in the window: the dialog's, or the window's own step.
    func tabbed(back: Bool = false) async throws -> NSResponder? {
        if !v.takes(try press(tab, back ? "\u{19}" : "\t", back ? .shift : [], in: w)) {
            if back { w.selectPreviousKeyView(nil) } else { w.selectNextKeyView(nil) }
        }
        try await Task.sleep(nanoseconds: 20_000_000)
        return w.firstResponder
    }
    v.open(.init(dialogId: "a", dismiss: {}, pressTheDefault: {}))
    try await Task.sleep(nanoseconds: 20_000_000)
    #expect(w.firstResponder === v, "control: the dialog has the keys")
    for want in [one, two, one] { #expect(try await tabbed() === want, "on") }
    for want in [two, one, two] { #expect(try await tabbed(back: true) === want, "back") }
    #expect(w.makeFirstResponder(v))
    #expect(try await tabbed(back: true) === two, "back from the start: the last control")
    #expect(w.makeFirstResponder(end))
    #expect(try await tabbed() === one, "a focus left on the mark at the end")
    #expect(before.got == 0 && after.got == 0, "nothing behind the dialog had the keys")
    #expect(!end.isHidden && end.acceptsFirstResponder && end.bounds.isEmpty, "the mark is in the ring, and draws nothing")
    ring([before, v, end, after])
    #expect(w.makeFirstResponder(v))
    for back in [false, true, false] {
        #expect(try await tabbed(back: back) === v, "with no control the dialog keeps the keys")
    }
    #expect(before.got == 0 && after.got == 0)
}

/// The dialog's own view stands before its controls and the mark after them: the
/// ring goes by that order.
@Test @MainActor func theMarksStandAroundTheDialogsControls() throws {
    let acts = DialogKeys.Acts(dialogId: "a", dismiss: {}, pressTheDefault: {})
    let host = NSHostingView(rootView: VStack { TextField("one", text: .constant("")); TextField("two", text: .constant("")) }
        .holdsTheKeys(acts))
    host.frame = NSRect(x: 0, y: 0, width: 200, height: 100)
    host.layoutSubtreeIfNeeded()
    func all(_ v: NSView) -> [NSView] { [v] + v.subviews.flatMap(all) }
    let order = all(host).compactMap { v -> String? in
        v is DialogKeyView ? "start" : v is DialogKeysEndView ? "end" : (v as? NSTextField)?.placeholderString
    }
    #expect(order == ["start", "one", "two", "end"], "\(order)")
}

/// In a dialog's text box: the word goes in before the button is pressed, an Edit
/// chord is the box's, and a focus that went behind the dialog comes back.
@Test @MainActor func aWordInADialogIsEnteredBeforeItsButtonIsPressed() async throws {
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 100), styleMask: [.titled], backing: .buffered, defer: false)
    w.isReleasedWhenClosed = false
    let root = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
    let v = DialogKeyView(frame: NSRect(x: 0, y: 0, width: 100, height: 60))
    let box = WordBox(frame: NSRect(x: 10, y: 10, width: 50, height: 20))
    let behind = CanvasNSView(frame: NSRect(x: 120, y: 0, width: 80, height: 100))
    let end = DialogKeysEndView(frame: NSRect(x: 100, y: 0, width: 0, height: 0))
    w.autorecalculatesKeyViewLoop = false
    for view in [behind, v, box, end] { root.addSubview(view) }
    for (a, b) in [(behind, v), (v, box), (box, end), (end, behind)] as [(NSView, NSView)] { a.nextKeyView = b }
    w.contentView = root
    defer { v.close(); w.contentView = nil }
    var told: [String] = []
    box.told = { told.append("word") }
    v.open(.init(dialogId: "a", dismiss: {}, pressTheDefault: { told.append("press") }))
    try await Task.sleep(nanoseconds: 20_000_000)
    box.string = "word"
    box.isFieldEditor = true
    #expect(w.makeFirstResponder(box))
    #expect(v.takes(try press(enter, "\r", in: w)) && told == ["word"])
    for _ in 0..<50 where told.count < 2 { try await Task.sleep(nanoseconds: 1_000_000) }
    #expect(told == ["word", "press"])
    box.isFieldEditor = false   // or the window would ask its delegate for the control
    box.setSelectedRange(NSRange(location: 0, length: 0))
    #expect(v.takes(try press(0, "a", .command, in: w)) && box.selectedRange().length == 4, "Select All is the box's")
    #expect(!v.takes(try press(tab, "\t", in: w)), "Tab is the control's")
    try await Task.sleep(nanoseconds: 20_000_000)
    #expect(w.firstResponder === box, "a focus inside the dialog stays")
    #expect(!v.takes(try press(tab, "\t", in: w)))
    #expect(w.makeFirstResponder(behind))
    for _ in 0..<50 where w.firstResponder !== box { try await Task.sleep(nanoseconds: 1_000_000) }
    #expect(w.firstResponder === box, "one that went behind the dialog comes back")
}

/// Row 930: an entering canvas must not steal focus while a dialog is open
/// (including immediately on `addSubview`, before the dialog's async focus turn),
/// and takes focus once the dialog closes. Lives in `DialogKeyViewTests` so its
/// `DialogKeyView.liveCount` changes stay serialized with the monitor-count test.
@Test @MainActor func anOpenDialogKeepsTheKeyboardUntilItCloses() async throws {
    let base = DialogKeyView.liveCount
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 240, height: 140), styleMask: [.titled], backing: .buffered, defer: false)
    w.isReleasedWhenClosed = false
    let root = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
    let dialog = DialogKeyView(frame: NSRect(x: 10, y: 10, width: 100, height: 80))
    root.addSubview(dialog)
    w.contentView = root
    defer { dialog.close(); w.contentView = nil; w.close() }

    dialog.open(.init(dialogId: "open_dlg", dismiss: {}, pressTheDefault: {}))
    let canvas = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 160, height: 140))
    root.addSubview(canvas)
    // Immediate check before the dialog's async focus turn: guards `hasOpenDialog`.
    #expect(w.firstResponder !== canvas, "entering canvas must not take focus while a dialog is open, before the dialog's turn")

    for _ in 0..<50 where w.firstResponder !== dialog { try await Task.sleep(nanoseconds: 1_000_000) }
    try await Task.sleep(nanoseconds: 20_000_000)
    #expect(w.firstResponder === dialog, "an open dialog keeps focus even when a canvas enters")

    dialog.removeFromSuperview()
    dialog.close()
    #expect(DialogKeyView.liveCount == base, "dialog monitor closed cleanly")
    for _ in 0..<50 where w.firstResponder !== canvas {
        try await Task.sleep(nanoseconds: 1_000_000)
    }
    #expect(w.firstResponder === canvas, "once the dialog closes, the shared law hands focus to the canvas")
}

/// Row 930: closing a child dialog while a parent dialog is still open must not
/// hand the keyboard to the canvas behind them (`hasOpenDialog`); closing the
/// parent then hands focus back to the canvas.
@Test @MainActor func aParentDialogStillOpenKeepsTheCanvasFromTakingFocusWhenAChildCloses() async throws {
    let base = DialogKeyView.liveCount
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 240, height: 140), styleMask: [.titled], backing: .buffered, defer: false)
    w.isReleasedWhenClosed = false
    let root = NSView(frame: NSRect(x: 0, y: 0, width: 240, height: 140))
    let canvas = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 160, height: 140))
    let parent = DialogKeyView(frame: NSRect(x: 10, y: 10, width: 100, height: 80))
    let child = DialogKeyView(frame: NSRect(x: 20, y: 20, width: 80, height: 60))
    w.contentView = root
    defer { child.close(); parent.close(); w.contentView = nil; w.close() }

    root.addSubview(canvas)
    #expect(w.firstResponder === canvas, "control: canvas starts with focus")

    root.addSubview(parent)
    parent.open(.init(dialogId: "parent_dlg", dismiss: {}, pressTheDefault: {}))
    for _ in 0..<50 where w.firstResponder !== parent { try await Task.sleep(nanoseconds: 1_000_000) }
    #expect(w.firstResponder === parent, "control: parent dialog takes focus")

    root.addSubview(child)
    child.open(.init(dialogId: "child_dlg", dismiss: {}, pressTheDefault: {}))
    for _ in 0..<50 where w.firstResponder !== child { try await Task.sleep(nanoseconds: 1_000_000) }
    #expect(w.firstResponder === child, "control: child dialog takes focus")

    child.removeFromSuperview()
    child.close()
    try await Task.sleep(nanoseconds: 20_000_000)
    #expect(w.firstResponder !== canvas, "a parent dialog still open keeps the canvas from taking focus")

    parent.removeFromSuperview()
    parent.close()
    #expect(DialogKeyView.liveCount == base, "both dialog monitors closed cleanly")
    for _ in 0..<50 where w.firstResponder !== canvas {
        try await Task.sleep(nanoseconds: 1_000_000)
    }
    #expect(w.firstResponder === canvas, "once the last dialog closes, the canvas takes focus")
}

}
