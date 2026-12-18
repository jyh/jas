import AppKit
import Combine
import Foundation
import Testing
@testable import JasLib

// Row 532 (TYPE_TOOL.md, Edit commands while typing): while text is being typed
// an Edit command is the session's, from its menu item as from its key. The menu
// sent every one of them to the document: Cut took the whole text object, Undo
// took every letter at once, Paste made a second object. Rust's two readers of
// the same table are in `ffi.rs` and `menu_bar.rs`.

private func context(_ model: Model) -> ToolContext {
    ToolContext(model: model, controller: Controller(model: model),
                hitTestSelection: { _ in false }, hitTestHandle: { _ in nil }, hitTestText: { _ in nil },
                hitTestPathCurve: { x, y in hitTestPathCurve(in: model.document, x: x, y: y) }, requestUpdate: {}, drawElementOverlay: { _, _, _ in })
}

private func texts(_ model: Model) -> [String] {
    model.document.layers.flatMap(\.children).compactMap { e in
        switch e {
        case .text(let t): return t.content
        case .textPath(let t): return t.content
        default: return nil
        }
    }
}

private func fixturePath(_ rel: String) -> String {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = ((testsDir as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    let root = ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
    return "\(root)/test_fixtures/\(rel)"
}

private func readFixture(_ rel: String) throws -> [String: Any] {
    let path = fixturePath(rel)
    let data = try #require(FileManager.default.contents(atPath: path), "read \(path)")
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

private func corpusCases() throws -> [[String: Any]] {
    try #require(try readFixture("text_session/edit_commands.json")["cases"] as? [[String: Any]])
}

/// Every case, by both doors, on `tool` with its session opened by `open`;
/// `again` is a point on that text, to open it again.
private func run(_ what: String, again: (x: Double, y: Double), tool: @autoclosure () -> any CanvasTool, pasteboard: (any CanvasTool, NSPasteboard) -> Void,
                 open: (any CanvasTool, ToolContext) -> Void) throws {
    let cases = try corpusCases()
    #expect(cases.count >= 11, "the corpus shrank")
    for c in cases {
        let name = try #require(c["name"] as? String)
        for door in ["key", "menu"] {
            let tool = tool(), model = Model(), ctx = context(model)
            let pb = NSPasteboard(name: NSPasteboard.Name(rawValue: "jas.tests.typing.\(UUID().uuidString)"))
            pasteboard(tool, pb)
            open(tool, ctx)
            #expect(tool.isEditing(), "\(what): the gesture opened a session")
            func type(_ s: String) { for ch in s { _ = tool.onKeyEvent(ctx, String(ch), KeyMods()) } }
            type(try #require(c["typed"] as? String))
            for (i, st) in try #require(c["steps"] as? [[String: Any]]).enumerated() {
                let at = "\(what) \(name) by \(door), step \(i)"
                if st["save"] as? Bool == true { model.markSaved() }
                if st["reopen"] as? Bool == true {
                    _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
                    tool.onPress(ctx, x: again.x, y: again.y, shift: false, alt: false)
                    tool.onRelease(ctx, x: again.x, y: again.y, shift: false, alt: false)
                    _ = tool.onKeyEvent(ctx, "Home", KeyMods())
                }
                if let s = st["type"] as? String { type(s) }
                if let action = st["do"] as? String {
                    let before = pb.changeCount
                    let chord = try #require(commandChord(action), "\(action) has a command chord")
                    let took = door == "menu" ? MenuActions.runInTextSession(action, model: model)
                        : tool.onKeyEvent(ctx, chord.key, KeyMods(shift: chord.shift, cmd: true))
                    #expect(took, "\(at): the session took it")
                    if let want = st["clipboard"] {
                        let got = pb.changeCount == before ? nil : pb.string(forType: .string)
                        #expect(got == want as? String, "\(at): clipboard")
                    }
                }
                #expect(texts(model) == [st["text"] as? String], "\(at): text")
                let facts = try #require(buildMenuContext(model: model, tabCount: 1, hasSelection: nil, canUndo: nil,
                                                          canRedo: nil, workspace: nil)["active_document"] as? [String: Any])
                #expect(facts["can_undo"] as? Bool == st["can_undo"] as? Bool, "\(at): can_undo")
                #expect(facts["can_redo"] as? Bool == st["can_redo"] as? Bool, "\(at): can_redo")
            }
            // What is not the session's stays the document's.
            // `delete_selection` has a key and no command chord: it would delete a letter.
            let before = texts(model)
            for other in ["save", "group", "select_tool", "nudge_selection", "delete_selection", ""] {
                #expect(!MenuActions.runInTextSession(other, model: model), "\(other) is not a typing session's")
            }
            #expect(texts(model) == before && model.currentEditSession?.content == before.first, "and none of them touched the text")
            // The session ends: the commands and the menu's facts are the document's again.
            _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
            #expect(!MenuActions.runInTextSession("undo", model: model), "\(what) \(name): no session, no session's undo")
            #expect(model.editHistory == (model.canUndo, model.canRedo), "\(what) \(name): the document's history")
        }
    }
}

@Test func anEditCommandWhileTypingIsTheSessionsByKeyAndByMenu() throws {
    try run("type", again: (310, 304), tool: TypeTool(), pasteboard: { ($0 as? TypeTool)?.pasteboard = $1 }) { tool, ctx in
        tool.onPress(ctx, x: 300, y: 300, shift: false, alt: false)
        tool.onRelease(ctx, x: 300, y: 300, shift: false, alt: false)
    }
}

@Test func anEditCommandWhileTypingOnAPathIsTheSessionsByKeyAndByMenu() throws {
    try run("type_on_path", again: (400, 300), tool: TypeOnPathTool(), pasteboard: { ($0 as? TypeOnPathTool)?.pasteboard = $1 }) { tool, ctx in
        tool.onPress(ctx, x: 100, y: 300, shift: false, alt: false)
        tool.onMove(ctx, x: 300, y: 300, shift: false, alt: false, dragging: true)
        tool.onRelease(ctx, x: 400, y: 300, shift: false, alt: false)
    }
}

/// The canvas's own right-click menu is a second door to the same commands. Its
/// items are run through the live view, with a clipboard of the test's own.
@MainActor @Test func theCanvasContextMenuWhileTypingIsTheSessions() throws {
    let cases: [(items: [CanvasContextMenu.Item], text: String, clipboard: String?)] = [
        ([.selectAll, .copy], "abc", "abc"), ([.selectAll, .cut], "", "abc"), ([.selectAll, .cut, .paste, .paste], "abcabc", "abc"),
        ([.copy], "abc", nil), ([.cut], "abc", nil), ([.selectAll, .delete], "", nil), ([.selectAll, .copy, .paste], "abc", "abc"),
    ]
    for c in cases {
        let pb = NSPasteboard(name: NSPasteboard.Name(rawValue: "jas.tests.ctx.\(UUID().uuidString)"))
        pb.clearContents()
        let model = Model(), ctx = context(model), tool = TypeTool(), view = CanvasNSView()
        tool.pasteboard = pb; view.pasteboard = pb; view.controller = Controller(model: model)
        tool.onPress(ctx, x: 300, y: 300, shift: false, alt: false)
        tool.onRelease(ctx, x: 300, y: 300, shift: false, alt: false)
        for ch in "abc" { _ = tool.onKeyEvent(ctx, String(ch), KeyMods()) }
        let event = try #require(NSEvent.mouseEvent(with: .rightMouseDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                    windowNumber: 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 0))
        let menu = try #require(view.menu(for: event))
        for item in c.items {
            let row = try #require(menu.items.first { $0.title == CanvasContextMenu.title(item) }, "\(item) is on the menu")
            _ = view.perform(try #require(row.action), with: row)
        }
        #expect(texts(model) == [c.text], "\(c.items): the text")
        #expect(pb.string(forType: .string) == c.clipboard, "\(c.items): the clipboard")
        #expect(tool.isEditing(), "\(c.items): still typing")
        _ = tool.onKeyEvent(ctx, "d", KeyMods())
        #expect(texts(model).first?.hasSuffix("d") == true, "\(c.items): the next letter lands")
    }
}

/// Every Paste item is the typing session's: its text goes in at the caret.
@Test func everyPasteWhileTypingIsTheSessions() throws {
    for action in ["paste", "paste_in_place", "paste_preserving_layers"] {
        let (tool, model, _) = typingOnEmptyCanvas("abc")
        let pb = NSPasteboard(name: NSPasteboard.Name(rawValue: "jas.tests.typing.\(UUID().uuidString)"))
        pb.clearContents(); pb.setString("XY", forType: .string)
        tool.pasteboard = pb
        #expect(MenuActions.runInTextSession(action, model: model), "\(action)")
        #expect(texts(model) == ["abcXY"], "\(action)")
    }
}

// MARK: - Row 533 (TYPE_TOOL.md, Other commands while typing)

private func typingOnEmptyCanvas(_ typed: String, _ model: Model = Model()) -> (TypeTool, Model, ToolContext) {
    let ctx = context(model), tool = TypeTool()
    tool.onPress(ctx, x: 300, y: 300, shift: false, alt: false)
    tool.onRelease(ctx, x: 300, y: 300, shift: false, alt: false)
    for ch in typed { _ = tool.onKeyEvent(ctx, String(ch), KeyMods()) }
    return (tool, model, ctx)
}

/// The document as `other_commands.json` reads it. Rust `describe_for_test`.
private func describe(_ doc: Document) throws -> [String] {
    let canon = try #require(try JSONSerialization.jsonObject(with: Data(documentToTestJson(doc).utf8)) as? [String: Any])
    let layers = try #require(canon["layers"] as? [[String: Any]])
    return try doc.layers.enumerated().flatMap { li, layer in
        try layer.children.enumerated().map { i, e in
            let row = try #require((layers[li]["children"] as? [[String: Any]])?[i])
            var word: String
            switch e {
            case .text(let t): word = "text:\(t.content)"
            case .textPath(let t): word = "text:\(t.content)"
            default: word = try #require(row["kind"] as? String ?? row["type"] as? String)
            }
            if doc.effectiveVisibility([li, i]) == .invisible { word += " hidden" }
            if doc.effectiveLocked([li, i]) { word += " locked" }
            return word
        }
    }
}

/// `text_session/other_commands.json`: a command that is not the typing
/// session's is an undo step of its own, after the text typed before it, and
/// typing goes on only while that text is there to type in. Rust's two readers
/// are in `ffi.rs` and `menu_bar.rs`.
@Test func anotherCommandWhileTypingIsItsOwnStep() throws {
    let cases = try #require(try readFixture("text_session/other_commands.json")["cases"] as? [[String: Any]])
    #expect(cases.count >= 13, "the corpus shrank")
    let svg = try String(contentsOfFile: fixturePath("svg/rect_with_stroke.svg"), encoding: .utf8)
    for c in cases {
        for onPath in [false, true] {
            let at = "\(onPath ? "type_on_path" : "type") \(try #require(c["name"] as? String))"
            let model = Model(document: svgToDocument(svg)), ctx = context(model)
            let tool: any CanvasTool = onPath ? TypeOnPathTool() : TypeTool()
            let x: Double = onPath ? 700 : 500
            tool.onPress(ctx, x: 500, y: 500, shift: false, alt: false)
            tool.onMove(ctx, x: x, y: 500, shift: false, alt: false, dragging: true)
            tool.onRelease(ctx, x: x, y: 500, shift: false, alt: false)
            for ch in "abc" { _ = tool.onKeyEvent(ctx, String(ch), KeyMods()) }
            #expect(tool.isEditing(), "\(at): CONTROL, the gesture opened a session")
            let pb = NSPasteboard.withUniqueName()
            (tool as? TypeTool)?.pasteboard = pb
            (tool as? TypeOnPathTool)?.pasteboard = pb
            for act in try #require(c["do"] as? [[String: Any]]) {
                // As the menu: the session is asked first.
                if let clip = act["clipboard"] as? String, let action = act["action"] as? String {
                    pb.clearContents(); pb.setString(clip, forType: .string)
                    if !MenuActions.runInTextSession(action, model: model) { EditClipboard.paste(action: action, model: model, pasteboard: pb) }
                    continue
                }
                LayersPanel.dispatchYamlAction(try #require(act["action"] as? String), model: model,
                                               params: act["params"] as? [String: Any] ?? [:])
            }
            #expect(tool.isEditing() == (c["goes_on"] as? Bool), "\(at): typing goes on")
            #expect((model.currentEditSession != nil) == tool.isEditing(), "\(at): the Model says the same")
            _ = tool.onKeyEvent(ctx, "d", KeyMods())
            #expect(try describe(model.document) == (c["after"] as? [String]), "\(at): after")
            _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
            var undone: [[String]] = []
            while model.canUndo && undone.count < 9 { model.undo(); undone.append(try describe(model.document)) }
            #expect(undone == (c["undo"] as? [[String]]), "\(at): undo")
        }
    }
}

/// The text at [0, 0] with other letters.
private func typedOver(_ doc: Document, _ letters: String) -> Element {
    guard case .text(let t) = doc.getElement([0, 0]) else { return doc.getElement([0, 0]) }
    return .text(t.withTspans(reconcileTspanContent(t.tspans, letters)))
}

private func hiding(_ doc: Document) -> Document {
    doc.replaceElement([0, 0], with: doc.getElement([0, 0]).withVisibility(.invisible))
}

/// The arms no action of the corpus reaches, as Rust's in `type_tool.rs`.
@Test func aKeyThatChangesNothingIsNoEdit() {
    let (first, model, ctx) = typingOnEmptyCanvas("hello")
    _ = first.onKeyEvent(ctx, "Escape", KeyMods())
    model.markSaved()
    let tool = TypeTool()
    tool.onPress(ctx, x: 300, y: 305, shift: false, alt: false)
    tool.onRelease(ctx, x: 300, y: 305, shift: false, alt: false)
    let steps = model.journalHeadValue
    _ = tool.onKeyEvent(ctx, "Home", KeyMods())
    _ = tool.onKeyEvent(ctx, "Backspace", KeyMods())
    _ = tool.onKeyEvent(ctx, "z", KeyMods(cmd: true))
    #expect(tool.isEditing() && !model.isModified && model.journalHeadValue == steps)
    _ = tool.onKeyEvent(ctx, "X", KeyMods())
    #expect(model.isModified && texts(model) == ["Xhello"], "CONTROL: a letter is one")
}

@Test func aGestureBetweenTwoLettersLeavesNothingOpen() {
    let (tool, model, ctx) = typingOnEmptyCanvas("X")
    #expect(!model.isInTxn, "between two letters no transaction is open")
    model.beginGesture()
    model.endGesture()
    for k in ["Y", "Z"] { _ = tool.onKeyEvent(ctx, k, KeyMods()) }
    #expect(!model.isInTxn && tool.isEditing())
    let steps = model.journalHeadValue
    tool.deactivate(ctx)
    #expect(model.journalHeadValue == steps + 1, "a step at the end of the session, not at the next command")
    model.undo()
    #expect(texts(model) == ["X"], "the two letters after it are one step")
}

@Test func typingThatEndedReadsAsNoSession() {
    let (tool, model, ctx) = typingOnEmptyCanvas("X")
    let session = model.currentEditSession
    model.editDocument(hiding(model.document))
    #expect(!tool.isEditing() && !tool.capturesKeyboard() && tool.currentSession == nil && tool.cursorOverride() == nil)
    #expect(model.currentEditSession == nil && session?.sendKey == nil)
    #expect(!tool.onKeyEvent(ctx, "Y", KeyMods()) && !tool.pasteText(ctx, "Y") && !MenuActions.runInTextSession("undo", model: model))
    #expect(texts(model) == ["X"] && model.editHistory == (true, false))
    // A press starts anew, and takes nothing of the old one with it.
    tool.onPress(ctx, x: 500, y: 500, shift: false, alt: false)
    tool.onRelease(ctx, x: 500, y: 500, shift: false, alt: false)
    #expect(tool.currentSession?.content == "")
}

/// The Edit menu shows the session's Undo and Redo while one is open, so its
/// start and its end are changes the menu hears of.
@Test func typingThatStartsOrEndsIsPublished() {
    let (tool, model, ctx) = typingOnEmptyCanvas("X")
    _ = tool.onKeyEvent(ctx, "z", KeyMods(cmd: true))
    #expect(model.editHistory == (false, true), "CONTROL: the session's history")
    var heard = 0
    let sink = model.objectWillChange.sink { heard += 1 }
    _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
    #expect(heard > 0 && model.editHistory == (true, false), "the end of the session")
    heard = 0
    model.beginTyping(TextEditSession(path: [0, 0], target: .text, content: "", insertion: 0))
    #expect(heard > 0, "the start of one")
    sink.cancel()
}

@Test func lettersChangedByAnotherWriterEndTyping() {
    let (tool, model, ctx) = typingOnEmptyCanvas("X")
    model.editDocument(model.document.replaceElement([0, 0], with: typedOver(model.document, "other")))
    _ = tool.onKeyEvent(ctx, "Y", KeyMods())
    #expect(texts(model) == ["other"] && !tool.isEditing())
    model.undo()
    #expect(texts(model) == ["X"])
}

@Test func theDocumentsUndoEndsTyping() {
    let (tool, model, ctx) = typingOnEmptyCanvas("X")
    model.undo()
    _ = tool.onKeyEvent(ctx, "Y", KeyMods())
    #expect(texts(model) == [] && !tool.isEditing())
    #expect(model.editHistory == (false, true))
}

/// "hello" as a document of its own, and the tool pressed on its first letter.
private func pressedOnHello(_ before: (Model) -> Void = { _ in }) -> (TypeTool, Model, ToolContext) {
    let (first, model, ctx) = typingOnEmptyCanvas("hello")
    _ = first.onKeyEvent(ctx, "Escape", KeyMods())
    before(model)
    let tool = TypeTool()
    tool.onPress(ctx, x: 300, y: 305, shift: false, alt: false)
    tool.onRelease(ctx, x: 300, y: 305, shift: false, alt: false)
    _ = tool.onKeyEvent(ctx, "Home", KeyMods())
    return (tool, model, ctx)
}

@Test func theDocumentsRedoEndsTyping() {
    let (tool, model, ctx) = pressedOnHello { model in
        model.editDocument(model.document.replaceElement([0, 0], with: typedOver(model.document, "other")))
        model.undo()
    }
    #expect(tool.isEditing() && texts(model) == ["hello"], "CONTROL")
    model.redo()
    _ = tool.onKeyEvent(ctx, "Y", KeyMods())
    #expect(texts(model) == ["other"] && !tool.isEditing())
}

@Test func aLostReleaseDoesNotJoinTheTyping() {
    let (tool, model, ctx) = pressedOnHello { model in
        model.beginGesture()
        model.gestureEvent {
            model.snapshotTxn()
            model.setDocument(model.document.replacing(selection: []).replaceElement([0, 0], with: typedOver(model.document, "dragged")))
        }
    }
    _ = tool.onKeyEvent(ctx, "X", KeyMods())
    #expect(texts(model) == ["Xdragged"], "CONTROL")
    tool.deactivate(ctx)
    model.undo()
    #expect(texts(model) == ["dragged"])
}

@Test func typingInsideAGroupGoesOn() {
    let (first, model, ctx) = typingOnEmptyCanvas("hello")
    _ = first.onKeyEvent(ctx, "Escape", KeyMods())
    model.editDocument(model.document.replaceElement([0, 0], with: .group(Group(children: [model.document.getElement([0, 0])]))))
    let tool = TypeTool()
    tool.onPress(ctx, x: 300, y: 305, shift: false, alt: false)
    tool.onRelease(ctx, x: 300, y: 305, shift: false, alt: false)
    _ = tool.onKeyEvent(ctx, "Home", KeyMods())
    _ = tool.onKeyEvent(ctx, "X", KeyMods())
    LayersPanel.dispatchYamlAction("new_artboard", model: model, params: [:])
    _ = tool.onKeyEvent(ctx, "Y", KeyMods())
    guard case .text(let t) = model.document.getElement([0, 0, 0]) else { Issue.record("the text in the group"); return }
    #expect(t.content == "XYhello" && tool.isEditing())
}

/// A panel's write to the letters being edited keeps typing open and is a step
/// of its own.
@Test func aCharacterWriteWhileTypingKeepsItOpenAndIsItsOwnStep() {
    let (tool, model, ctx) = typingOnEmptyCanvas("helloX")
    _ = tool.onKeyEvent(ctx, "ArrowLeft", KeyMods(shift: true))
    model.stateStore.initPanel("character_panel_content", defaults: ["tracking": 50.0])
    applyCharacterPanelToSelection(store: model.stateStore, controller: Controller(model: model), edited: "tracking")
    #expect(tool.isEditing(), "the panel wrote into the session")
    _ = tool.onKeyEvent(ctx, "ArrowRight", KeyMods())
    _ = tool.onKeyEvent(ctx, "Y", KeyMods())
    _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
    func read() -> String {
        guard case .text(let t)? = model.document.layers[0].children.first else { return "none" }
        return t.content + (t.tspans.contains { $0.letterSpacing == 0.05 } ? " tracked" : "")
    }
    var steps = [read()]
    while model.canUndo { model.undo(); steps.append(read()) }
    #expect(steps == ["helloXY tracked", "helloX tracked", "helloX", "none"])
}

// MARK: - Row 535 (TYPE_TOOL.md, What a click opens)

/// `text_session/opening.json`, for both type tools. Rust's reader is in
/// `type_tool.rs`.
@Test func aClickOpensTheTextItCanTypeIn() throws {
    let cases = try #require(try readFixture("text_session/opening.json")["cases"] as? [[String: Any]])
    #expect(cases.count >= 24, "the corpus shrank")
    func letters(_ e: Element) -> [String] {
        switch e {
        case .text(let t): return [t.content]
        case .textPath(let t): return [t.content]
        case .group(let g): return g.children.flatMap(letters)
        default: return []
        }
    }
    for c in cases {
        var doc = svgToDocument(try #require(c["svg"] as? String))
        for p in try #require(c["hide"] as? [[Int]]) { doc = setting(doc, p) { $0.withVisibility(.invisible) } }
        for p in try #require(c["lock"] as? [[Int]]) { doc = setting(doc, p) { $0.withLocked(true) } }
        let model = Model(document: doc), ctx = context(model)
        let tool: any CanvasTool = c["tool"] as? String == "type" ? TypeTool() : TypeOnPathTool()
        let at = try #require(c["click"] as? [Double])
        tool.onPress(ctx, x: at[0], y: at[1], shift: false, alt: false)
        tool.onRelease(ctx, x: at[0], y: at[1], shift: false, alt: false)
        for k in ["Home", "Z"] { _ = tool.onKeyEvent(ctx, k, KeyMods()) }
        #expect(model.document.layers.flatMap { $0.children.flatMap(letters) } == (c["after"] as? [String]),
                "\(c["tool"] ?? "") \(c["name"] ?? "")")
    }
}

/// The element at `path`, a layer's included, changed by `f`.
private func setting(_ doc: Document, _ path: [Int], _ f: (Element) -> Element) -> Document {
    if path.count > 1 { return doc.replaceElement(path, with: f(doc.getElement(path))) }
    guard case .layer(let l) = f(.layer(doc.layers[path[0]])) else { return doc }
    var layers = doc.layers
    layers[path[0]] = l
    return doc.replacing(layers: layers)
}
