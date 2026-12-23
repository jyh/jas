import AppKit
import SwiftUI
import Testing
@testable import JasLib

// Row 694: with the caret in the Color panel's hex box Cmd+X deleted the selected
// shapes and Cmd+A selected the whole drawing. The Edit commands are the box's
// there. The clipboard of the machine is never touched here: `Box` writes down
// what it is told to do.

private final class Box: NSTextView {
    var told: [String] = []
    override func selectAll(_ sender: Any?) { told.append("selectAll") }
    override func copy(_ sender: Any?) { told.append("copy") }
    override func cut(_ sender: Any?) { told.append("cut") }
    override func pasteAsPlainText(_ sender: Any?) { told.append("paste") }
    override func paste(_ sender: Any?) { told.append("paste, with its look") }
    override func didChangeText() { told.append("changed") }
    let typing = UndoManager()
    override var undoManager: UndoManager? { typing }
}

@MainActor private func box() -> Box { Box(frame: NSRect(x: 0, y: 0, width: 80, height: 20)) }

@MainActor private func window(_ view: NSView) -> NSWindow {
    let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 240, height: 700), styleMask: [.titled],
                     backing: .buffered, defer: false)
    w.isReleasedWhenClosed = false
    w.contentView = view
    return w
}

@MainActor private func press(_ chars: String, _ mods: NSEvent.ModifierFlags, in w: NSWindow,
                              plain: String? = nil, _ type: NSEvent.EventType = .keyDown) throws -> NSEvent {
    try #require(NSEvent.keyEvent(with: type, location: .zero, modifierFlags: mods, timestamp: 0,
                                  windowNumber: w.windowNumber, context: nil, characters: chars,
                                  charactersIgnoringModifiers: plain ?? chars, isARepeat: false, keyCode: 0))
}

/// Every action of the shortcuts table and of the menu bar is asked. Those that
/// edit text do one thing to the box; the rest do nothing to it and are the app's.
@MainActor
@Test func anEditCommandIsTheTextBoxesAndEveryOtherOneTheApps() throws {
    let edits = ["select_all": "selectAll", "copy": "copy", "cut": "cut", "paste": "paste",
                 "paste_in_place": "paste", "paste_preserving_layers": "paste"]
    let rows = try #require(WorkspaceData.load()?.data["shortcuts"] as? [[String: Any]])
    var actions = Set(rows.compactMap { $0["action"] as? String })
    for menu in menuBarModel() {
        for case .action(_, let action, _, _, _, _) in menu.entries { actions.insert(action) }
    }
    #expect(actions.isSuperset(of: edits.keys) && actions.contains("save") && actions.count > 30)
    for action in actions.sorted() {
        let b = box()
        #expect(TextBoxCommands.run(action, in: b) == (edits[action] != nil), "\(action)")
        #expect(b.told == [edits[action]].compactMap { $0 }, "\(action)")
        #expect(!TextBoxCommands.run(action, in: NSView()), "\(action): a view that holds no text")
        #expect(!TextBoxCommands.run(action, in: nil), "\(action): nothing has the keys")
    }
}

/// A chord in the box's own window: Command with the table's key.
@MainActor
@Test func aChordTypedInATextBoxGoesNoFurtherWhenItEditsText() throws {
    let b = box(), other = NSView(frame: NSRect(x: 0, y: 30, width: 80, height: 20)), root = NSView()
    root.addSubview(b); root.addSubview(other)
    let w = window(root)
    defer { w.contentView = nil }
    #expect(w.makeFirstResponder(b))
    #expect(try press("a", .command, in: w).window === w, "fixture: the event names its window")
    let its: [(String, NSEvent.ModifierFlags, String)] = [
        ("a", .command, "selectAll"), ("c", .command, "copy"), ("x", .command, "cut"), ("v", .command, "paste"),
        ("v", [.command, .shift], "paste"), ("V", [.command, .shift], "paste"), ("A", [.command, .capsLock], "selectAll"),
    ]
    for (key, mods, want) in its {
        b.told = []
        #expect(TextBoxCommands.takes(try press(key, mods, in: w)) && b.told == [want], "\(key) \(mods.rawValue): \(b.told)")
    }
    b.told = []
    #expect(TextBoxCommands.takes(try press("c", .command, in: w, plain: "\u{0441}")) && b.told == ["copy"], "a Russian keyboard")
    b.told = []
    let apps: [(String, NSEvent.ModifierFlags)] = [
        ("s", .command), ("g", .command), ("0", .command), ("a", []), ("a", .shift), ("a", .control),
        ("a", [.command, .control]), ("a", [.command, .shift]), ("v", [.command, .option]), ("", .command),
    ]
    for (key, mods) in apps { #expect(!TextBoxCommands.takes(try press(key, mods, in: w)), "\(key) \(mods.rawValue)") }
    #expect(!TextBoxCommands.takes(try press("a", .command, in: w, .keyUp)), "the key going up")
    w.makeFirstResponder(other)
    #expect(!TextBoxCommands.takes(try press("a", .command, in: w)), "the caret is elsewhere")
    #expect(b.told.isEmpty, "\(b.told)")
}

/// An undo with typing to take back is the box's, and the box is told of it; with
/// none it is the drawing's, and the redo that follows it is the drawing's too.
@MainActor
@Test func anUndoIsTheTextBoxesOnlyWhileThereIsTypingToTakeBack() {
    let b = box()
    final class Word { var text = "a" }
    let word = Word()
    func set(_ t: String) {
        let old = word.text
        b.typing.registerUndo(withTarget: word) { _ in set(old) }
        word.text = t
    }
    #expect(!TextBoxCommands.run("undo", in: b) && !TextBoxCommands.run("redo", in: b), "nothing typed")
    b.typing.groupsByEvent = false
    b.typing.beginUndoGrouping(); set("ab"); b.typing.endUndoGrouping()
    #expect(!TextBoxCommands.run("redo", in: b) && word.text == "ab")
    #expect(TextBoxCommands.run("undo", in: b) && word.text == "a" && b.told == ["changed"], "\(b.told)")
    #expect(TextBoxCommands.run("redo", in: b) && word.text == "ab" && b.told == ["changed", "changed"], "\(b.told)")
    #expect(TextBoxCommands.run("undo", in: b) && word.text == "a")
    #expect(!TextBoxCommands.run("undo", in: b) && word.text == "a")
    #expect(!TextBoxCommands.run("redo", in: b) && word.text == "a", "the drawing's undo was the last one")
    #expect(b.told.count == 3)
}

/// The panel's own hex box, with its real field editor: Cmd+A chooses the word and
/// Cmd+Z takes back the typing, which Enter then does not enter. A value the app
/// puts there itself (the box is clicked into and the colour changes, a word is
/// entered, a word is refused) is no typing: Cmd+Z is the drawing's.
@MainActor
@Test func theHexBoxTakesItsChordsAndGivesTheUndoBackAfterEnter() throws {
    let id = "color_panel_content", ws = try #require(WorkspaceData.load())
    let content = try #require(ws.panel(id)?["content"] as? [String: Any])
    let model = Model(document: Document(layers: [Layer(name: "L", children: [
        .rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: Color(r: 0, g: 0, b: 1)))),
        .rect(Rect(x: 20, y: 0, width: 10, height: 10))])],
        selectedLayer: 0, selection: [ElementSelection.all([0, 0])]))
    model.fillOnTop = true
    model.stateStore.initPanel(id, defaults: ws.panelStateDefaults(id))
    struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any], id: String
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: id, opacityPanel: OpacityPanelState()),
                              model: model, panelId: id, theme: resolveAppearance("dark_gray"))
                .frame(width: 240)
        }
    }
    let host = NSHostingView(rootView: Live(model: model, ws: ws, content: content, id: id))
    host.frame = NSRect(x: 0, y: 0, width: 240, height: 700)
    let w = window(host)
    defer { w.contentView = nil }
    func settle() { host.layoutSubtreeIfNeeded(); RunLoop.main.run(until: Date().addingTimeInterval(0.05)); host.layoutSubtreeIfNeeded() }
    settle()
    func boxes(_ v: NSView) -> [NSTextField] {
        ((v as? NSTextField).map { $0.isEditable ? [$0] : [] } ?? []) + v.subviews.flatMap(boxes)
    }
    let fill = { model.document.getElement([0, 0]).fill?.color.toHex() }
    let field = try #require(boxes(host).first { $0.placeholderString == "000000" })
    #expect(w.makeFirstResponder(field))
    let editor = try #require(field.currentEditor() as? NSTextView)
    func type(_ word: String) {
        editor.insertText(word, replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
        settle()
    }
    func enter() { editor.doCommand(by: #selector(NSResponder.insertNewline(_:))); settle() }
    func takesUndo() throws -> Bool { defer { settle() }; return TextBoxCommands.takes(try press("z", .command, in: w)) }
    func takesRedo() throws -> Bool { defer { settle() }; return TextBoxCommands.takes(try press("z", [.command, .shift], in: w)) }
    editor.setSelectedRange(NSRange(location: 0, length: 0))
    #expect(TextBoxCommands.takes(try press("a", .command, in: w)))
    #expect(editor.selectedRange() == NSRange(location: 0, length: 6), "the word is chosen: \(editor.selectedRange())")
    #expect(model.document.selection.count == 1, "and the drawing's selection stands")

    model.editDocument(model.document.replaceElement([0, 0], with:
        .rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: Color(r: 0, g: 1, b: 0))))))
    settle()
    #expect(editor.string == "00ff00", "fixture: the box shows the new colour: \(editor.string)")
    #expect(!(try takesUndo()) && editor.string == "00ff00", "only clicked into: the undo is the drawing's")

    // The first typing after the app wrote into every box: what another box shows
    // is this box's typing all the same, and so is a word that it showed before.
    let other = try #require(boxes(host).first { !$0.stringValue.isEmpty && $0 !== field && $0.stringValue != "00ff00" })
    for word in [other.stringValue, "0000ff"] {
        type(word)
        #expect(try takesUndo() && editor.string == "00ff00", "typed \(word): \(editor.string)")
    }

    type("12ab34")
    #expect(editor.string == "12ab34" && fill() == "00ff00", "fixture: typed, not entered")
    #expect(try takesUndo(), "the box has typing to take back")
    #expect(editor.string == "00ff00", "the word as it was: \(editor.string)")
    enter()
    #expect(fill() == "00ff00" && editor.string == "00ff00", "a word taken back is not entered: \(fill() ?? "none")")

    type("12ab34")
    #expect(try takesUndo())
    #expect(try takesRedo(), "and it can be given again")
    enter()
    #expect(fill() == "12ab34" && editor.string == "12ab34", "the word given again is entered: \(fill() ?? "none")")
    #expect(!(try takesUndo()), "after Enter the undo is the drawing's")

    type("zzz")
    enter()
    #expect(fill() == "12ab34" && editor.string == "12ab34", "fixture: a word that names no colour: \(editor.string)")
    #expect(!(try takesUndo()), "after a refused word too")
}
