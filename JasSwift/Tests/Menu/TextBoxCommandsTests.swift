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

/// The Color panel's own hex box in a window, with its real field editor, over a
/// drawing whose first rect is blue and chosen. The caret is nowhere until `click`.
@MainActor final class HexBox {
    static let panel = "color_panel_content"
    let model: Model
    let shell: NSWindow
    let field: NSTextField
    private let host: NSView

    private struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any]
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: HexBox.panel,
                                                             opacityPanel: OpacityPanelState()),
                              model: model, panelId: HexBox.panel, theme: resolveAppearance("dark_gray"))
                .frame(width: 240)
        }
    }

    init(fill: JasLib.Color = Color(r: 0, g: 0, b: 1)) throws {
        let ws = try #require(WorkspaceData.load())
        let content = try #require(ws.panel(HexBox.panel)?["content"] as? [String: Any])
        model = Model(document: Document(layers: [Layer(name: "L", children: [
            .rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: fill))),
            .rect(Rect(x: 20, y: 0, width: 10, height: 10))])],
            selectedLayer: 0, selection: [ElementSelection.all([0, 0])]))
        model.fillOnTop = true
        model.stateStore.initPanel(HexBox.panel, defaults: ws.panelStateDefaults(HexBox.panel))
        host = NSHostingView(rootView: Live(model: model, ws: ws, content: content))
        host.frame = NSRect(x: 0, y: 0, width: 240, height: 700)
        shell = window(host)
        HexBox.settle(host)
        field = try #require(HexBox.boxes(host).first { $0.placeholderString == "000000" })
        #expect(field.stringValue == fill.toHex(), "fixture: the box shows the colour")
    }

    func close() { shell.contentView = nil }

    private static func settle(_ v: NSView) {
        v.layoutSubtreeIfNeeded(); RunLoop.main.run(until: Date().addingTimeInterval(0.05)); v.layoutSubtreeIfNeeded()
    }
    private static func boxes(_ v: NSView) -> [NSTextField] {
        ((v as? NSTextField).map { $0.isEditable ? [$0] : [] } ?? []) + v.subviews.flatMap(boxes)
    }
    func settle() { HexBox.settle(host) }

    /// The drawing's fill, and a word that another box of the panel shows.
    var fill: String? { model.document.getElement([0, 0]).fill?.color.toHex() }
    func shownElsewhere() throws -> String {
        try #require(HexBox.boxes(host).first { !$0.stringValue.isEmpty && $0 !== field && $0.stringValue != field.stringValue }).stringValue
    }

    /// The colour changes and nobody typed it.
    func paint(_ r: Double, _ g: Double, _ b: Double) {
        model.editDocument(model.document.replaceElement([0, 0], with:
            .rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: Color(r: r, g: g, b: b))))))
        settle()
    }

    /// SwiftUI hears of the caret a moment later, long before a person types.
    @discardableResult func click() throws -> NSTextView {
        #expect(shell.makeFirstResponder(field), "the box takes the caret")
        settle()
        return try editor()
    }
    /// The caret goes to another box of the panel.
    func leave() throws {
        let other = try #require(HexBox.boxes(host).first { $0 !== field && $0.isEnabled })
        #expect(shell.makeFirstResponder(other), "another box takes the caret")
        settle()
    }
    func editor() throws -> NSTextView { try #require(field.currentEditor() as? NSTextView) }
    func shows() throws -> String { try editor().string }
    func type(_ word: String) throws {
        let e = try editor()
        e.insertText(word, replacementRange: NSRange(location: 0, length: (e.string as NSString).length))
        settle()
    }
    func enter() throws { try editor().doCommand(by: #selector(NSResponder.insertNewline(_:))); settle() }
    func takes(_ key: String, _ mods: NSEvent.ModifierFlags = .command) throws -> Bool {
        defer { settle() }
        return TextBoxCommands.takes(try press(key, mods, in: shell))
    }
}

/// The panel's own hex box, with its real field editor: Cmd+A chooses the word and
/// Cmd+Z takes back the typing, which Enter then does not enter. A value the app
/// puts there itself (the box is clicked into and the colour changes, a word is
/// entered, a word is refused) is no typing: Cmd+Z is the drawing's.
@MainActor
@Test func theHexBoxTakesItsChordsAndGivesTheUndoBackAfterEnter() throws {
    let box = try HexBox()
    defer { box.close() }
    let editor = try box.click()
    editor.setSelectedRange(NSRange(location: 0, length: 0))
    #expect(try box.takes("a"))
    #expect(editor.selectedRange() == NSRange(location: 0, length: 6), "the word is chosen: \(editor.selectedRange())")
    #expect(box.model.document.selection.count == 1, "and the drawing's selection stands")

    box.paint(0, 1, 0)
    #expect(editor.string == "00ff00", "fixture: the box shows the new colour: \(editor.string)")
    #expect(!(try box.takes("z")) && editor.string == "00ff00", "only clicked into: the undo is the drawing's")

    try box.type("12ab34")
    #expect(editor.string == "12ab34" && box.fill == "00ff00", "fixture: typed, not entered")
    #expect(try box.takes("z"), "the box has typing to take back")
    #expect(editor.string == "00ff00", "the word as it was: \(editor.string)")
    try box.enter()
    #expect(box.fill == "00ff00" && box.field.stringValue == "00ff00", "a word taken back is not entered: \(box.fill ?? "none")")

    try box.click()
    try box.type("12ab34")
    #expect(try box.takes("z"))
    #expect(try box.takes("z", [.command, .shift]), "and it can be given again")
    try box.enter()
    #expect(box.fill == "12ab34" && box.field.stringValue == "12ab34", "the word given again is entered: \(box.fill ?? "none")")
    #expect(!(try box.takes("z")), "after Enter the undo is the drawing's")
    try box.click()
    #expect(!(try box.takes("z")), "and when the box is clicked into again")

    try box.type("zzz")
    try box.enter()
    #expect(box.fill == "12ab34" && box.field.stringValue == "12ab34", "fixture: a word that names no colour: \(box.field.stringValue)")
    try box.click()
    #expect(!(try box.takes("z")), "after a refused word too")
}

/// What is typed first after the app wrote is typing, whatever word it is. The box
/// forgets the app's words at the first one typed, so each word here has a box of
/// its own: a second typing in the same box would ask nothing.
@MainActor
@Test func aWordTheAppWroteOnceIsTypingWhenItIsTypedFirst() throws {
    func typedFirst(_ word: String, in box: HexBox, _ which: Comment) throws {
        let was = try box.shows()
        #expect(was != word, "fixture: \(which)")
        try box.type(word)
        #expect(try box.shows() == word, "fixture: \(which)")
        #expect(try box.takes("z"), which)
        #expect(try box.shows() == was, which)
    }
    let before = try HexBox()
    defer { before.close() }
    before.paint(0, 1, 0)
    try before.click()
    try typedFirst("0000ff", in: before, "painted with the caret elsewhere: the colour before it")

    let elsewhere = try HexBox()
    defer { elsewhere.close() }
    elsewhere.paint(0, 1, 0)
    try elsewhere.click()
    try typedFirst(try elsewhere.shownElsewhere(), in: elsewhere, "painted with the caret elsewhere: what another box shows")

    let twice = try HexBox()
    defer { twice.close() }
    try twice.click()
    twice.paint(0, 1, 0)
    twice.paint(1, 0, 0)
    #expect(try twice.shows() == "ff0000", "fixture: the box shows the second")
    try typedFirst("00ff00", in: twice, "painted twice with the caret in the box: the first of the two")
}
