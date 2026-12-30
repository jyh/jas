import AppKit
import Combine
import CoreText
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
                hitTestPathCurve: { x, y in hitTestPathCurve(in: model.document, x: x, y: y, zoom: model.zoomLevel) }, requestUpdate: {}, drawElementOverlay: { _, _, _ in })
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
    #expect(cases.count >= 14, "the corpus shrank")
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
                if let keys = st["keys"] as? [String] {
                    for k in keys { _ = tool.onKeyEvent(ctx, k, KeyMods()) }
                }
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
    #expect(cases.count >= 15, "the corpus shrank")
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
                if let clip = act["clipboard"], let action = act["action"] as? String {
                    pb.clearContents()
                    if let clip = clip as? String { pb.setString(clip, forType: .string) }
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

/// A press and a release 4 pixels of the screen apart are a click, more a drag,
/// at every zoom (TYPE_TOOL.md): 3 points at 400 % are 12 pixels, 12 points at
/// 25 % are 3. Mirrors Rust `a_drag_is_told_from_a_click_by_pixels`.
@Test @MainActor func aDragIsToldFromAClickByPixels() {
    for (zoom, by, isDrag) in [(1.0, 3.0, false), (1.0, 12.0, true), (4.0, 3.0, true), (0.25, 12.0, false)] {
        func after(_ tool: any CanvasTool, _ key: String?) -> [Element] {
            let model = Model(), ctx = context(model)
            model.zoomLevel = zoom; model.viewOffsetX = 0; model.viewOffsetY = 0
            drag(tool, ctx, (50 * zoom, 50 * zoom), ((50 + by) * zoom, (50 + by) * zoom))
            if let key { _ = tool.onKeyEvent(ctx, key, KeyMods()) }
            return model.document.layers[0].children
        }
        if case .text(let t)? = after(TypeTool(), "Z").last {
            #expect((t.width > 0) == isDrag, "Type, \(by) points at \(zoom): an area")
        } else { Issue.record("no text at \(zoom)") }
        #expect((after(TypeOnPathTool(), nil).count == 1) == isDrag, "Type on a Path, \(by) points at \(zoom): a path is drawn")
    }
}

/// `text_session/opening.json`, for both type tools. Rust's reader is in
/// `type_tool.rs`.
@Test @MainActor func aClickOpensTheTextItCanTypeIn() throws {
    let cases = try #require(try readFixture("text_session/opening.json")["cases"] as? [[String: Any]])
    #expect(cases.count >= 45, "the corpus shrank")
    func letters(_ e: Element) -> [String] {
        switch e {
        case .text(let t): return [t.content]
        case .textPath(let t): return [t.content]
        default: return e.members?.flatMap(letters) ?? []
        }
    }
    for (c, view) in cases.flatMap({ c in views.map { (c, $0) } }) {
        var doc = svgToDocument(try #require(c["svg"] as? String))
        for p in try #require(c["hide"] as? [[Int]]) { doc = setting(doc, p) { $0.withVisibility(.invisible) } }
        for p in try #require(c["lock"] as? [[Int]]) { doc = setting(doc, p) { $0.withLocked(true) } }
        let model = Model(document: doc), ctx = context(model)
        let tool: any CanvasTool = c["tool"] as? String == "type" ? TypeTool() : TypeOnPathTool()
        let at = try #require(c["click"] as? [Double])
        view.set(model)
        click(tool, ctx, view.at((at[0], at[1])))
        for k in ["Home", "Z"] { _ = tool.onKeyEvent(ctx, k, KeyMods()) }
        // What each element that was there wears, whatever it became.
        func wears(_ e: Element) -> [String] {
            let own = "\(e.id ?? "-") \(e.name ?? "-") \(e.opacity) \(String(describing: e.transform)) \(e.blendMode)"
            return [own] + (e.members?.flatMap(wears) ?? [])
        }
        let was = doc.layers.flatMap { $0.children.flatMap(wears) }, now = model.document.layers.flatMap { $0.children.flatMap(wears) }
        var j = now.startIndex
        let kept = was.allSatisfy { w in
            while j < now.endIndex {
                let hit = now[j] == w
                j = now.index(after: j)
                if hit { return true }
            }
            return false
        }
        #expect(kept, "\(c["name"] ?? ""): wore \(was), wears \(now)")
        // The reach is in pixels of the screen, so half as far at 200 %.
        let after = (view.zoom == 2 ? c["after_at_200_percent"] : nil) ?? c["after"]
        #expect(model.document.layers.flatMap { $0.children.flatMap(letters) } == (after as? [String]),
                "\(c["tool"] ?? "") \(c["name"] ?? "") at \(view.zoom)")
    }
}

/// `text_session/lines.json` (TYPE_TOOL.md, Where the lines and the caret are):
/// the caret before each letter, a press on it, and the text's box. Mirrors
/// Rust `the_caret_stands_by_its_letter`.
@Test func theCaretStandsByItsLetter() throws {
    let cases = try #require(try readFixture("text_session/lines.json")["cases"] as? [[String: Any]])
    #expect(cases.count >= 23, "the corpus shrank")
    for c in cases {
        let name = try #require(c["name"] as? String)
        let svg = #"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 400" width="400" height="400"><g>"#
            + (try #require(c["text"] as? String)) + "</g></svg>"
        let model = Model(document: svgToDocument(svg)), ctx = context(model)
        guard case .text(let t) = model.document.getElement([0, 0]) else { Issue.record("\(name): no text"); continue }
        let size = (c["size"] as? Double) ?? 30
        // Each letter's width, in its own tspan's face.
        let spacing = ((Double(t.letterSpacing.dropLast(2)) ?? 0) + (Double(t.kerning.dropLast(2)) ?? 0)) * size
        let widths = t.tspans.flatMap { r -> [Double] in
            let m = makeMeasurer(family: r.fontFamily ?? t.fontFamily, weight: r.fontWeight ?? t.fontWeight,
                                 style: r.fontStyle ?? t.fontStyle, size: r.fontSize ?? size)
            return r.content.map { m(String($0)) + spacing }
        }
        let scale = (c["scale"] as? [Double]) ?? [100, 100], (h, v) = (scale[0] / 100, scale[1] / 100)
        let lines = try #require(c["lines"] as? [[Int]]), baselines = try #require(c["baselines"] as? [Double])
        let indents = (c["indents"] as? [Double]) ?? lines.map { _ in 0 }, anchor = (c["anchor"] as? Double) ?? 0
        if let want = c["height"] as? Double {
            let ends = lines.enumerated().map { (k, l) -> (Double, Double) in
                let w = widths[l[0]..<l[1]].reduce(0, +), from = indents[k] + anchor * w
                return (from, from + w)
            }
            let left = ends.map(\.0).min()!, right = ends.map(\.1).max()!, b = t.bounds
            #expect(abs(b.height - want) < 1e-6 && abs(b.x - 75 - left * h) < 1e-6 && abs(b.width - (right - left) * h) < 1e-6,
                    "\(name): the box is \(b), not \((right - left) * h) by \(want) from \(75 + left * h)")
        }
        let tool = TypeTool()
        click(tool, ctx, (t.bounds.x + t.bounds.width / 2, baselines[0] - 1))
        let session = try #require(tool.currentSession, "\(name): the press opened nothing")
        #expect(session.path == [0, 0], "\(name)")
        for (k, line) in lines.enumerated() {
            let start = indents[k] + anchor * widths[line[0]..<line[1]].reduce(0, +)
            let wraps = k + 1 < lines.count && lines[k + 1][0] == line[1]
            // Where the highlight of a whole line ends.
            let right = anchored(t, textAsDrawn(t).layout).lines[k].width, end = start + widths[line[0]..<line[1]].reduce(0, +)
            #expect(wraps || abs(right - end) < 1e-6, "\(name): line \(k) ends at \(right), not \(end)")
            for i in line[0]...(line[1] - (wraps ? 1 : 0)) {
                let x = 75 + (start + widths[line[0]..<i].reduce(0, +)) * h
                session.setInsertion(i, extend: false)
                let got = try #require(tool.caret(ctx))
                #expect(abs(got.top.0 - x) < 1e-6 && abs(got.bottom.0 - x) < 1e-6
                        && abs(got.top.1 - (baselines[k] - 0.8 * size * v)) < 1e-6
                        && abs(got.bottom.1 - (baselines[k] + 0.2 * size * v)) < 1e-6,
                        "\(name): the caret before \(i) is \(got), not at \(x) on \(baselines[k])")
                #expect(tool.cursorAt(ctx, x, baselines[k] - 0.3 * size * v) == i, "\(name): a press on the caret before \(i)")
            }
        }
    }
}

/// Dragging the start handle of a text on a path moves where its letters start
/// and nothing else it is: its name, id and styled runs were dropped. The handle
/// is pressed where it is drawn, at one size on the page whatever the scale.
@Test func theStartHandleMovesOnlyTheStart() throws {
    let tspans = [Tspan(id: 0, content: "ab", fontWeight: "bold"), Tspan(id: 1, content: "cd")]
    let t = TextPath(d: [.moveTo(100, 200), .lineTo(300, 200)], tspans: tspans, startOffset: 0, fontSize: 16,
                     fill: Fill(color: Color(r: 0, g: 0, b: 0)), transform: Transform(a: 0.25, b: 0, c: 0, d: 0.25, e: 0, f: 0),
                     name: "curve", id: "c")
    let model = Model(document: Document(layers: [Layer(children: [.textPath(t)])])), ctx = context(model)
    ctx.controller.selectElement([0, 0])
    // The handle is at (25, 50) on the page, 5 around; the curve goes to 75.
    let tool = TypeOnPathTool()
    tool.onPress(ctx, x: 29, y: 54, shift: false, alt: false)
    tool.onMove(ctx, x: 50, y: 50, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: 50, y: 50, shift: false, alt: false)
    guard case .textPath(let after) = model.document.getElement([0, 0]) else { Issue.record("no text on a path"); return }
    var want = t
    want.startOffset = 0.5
    #expect(after == want)
}

/// A pan and zoom of the canvas.
private struct View {
    let zoom, x, y: Double
    func set(_ m: Model) { m.zoomLevel = zoom; m.viewOffsetX = x; m.viewOffsetY = y }
    func at(_ p: (Double, Double)) -> (Double, Double) { (p.0 * zoom + x, p.1 * zoom + y) }
}
private let views = [View(zoom: 1, x: 0, y: 0), View(zoom: 2, x: 100, y: 50)]

private func click(_ tool: any CanvasTool, _ ctx: ToolContext, _ p: (Double, Double)) {
    tool.onPress(ctx, x: p.0, y: p.1, shift: false, alt: false)
    tool.onRelease(ctx, x: p.0, y: p.1, shift: false, alt: false)
}

private func drag(_ tool: any CanvasTool, _ ctx: ToolContext, _ a: (Double, Double), _ b: (Double, Double)) {
    tool.onPress(ctx, x: a.0, y: a.1, shift: false, alt: false)
    tool.onMove(ctx, x: b.0, y: b.1, shift: false, alt: false, dragging: true)
    tool.onRelease(ctx, x: b.0, y: b.1, shift: false, alt: false)
}

/// The element at `path`, a layer's included, changed by `f`.
private func setting(_ doc: Document, _ path: [Int], _ f: (Element) -> Element) -> Document {
    if path.count > 1 { return doc.replaceElement(path, with: f(doc.getElement(path))) }
    guard case .layer(let l) = f(.layer(doc.layers[path[0]])) else { return doc }
    var layers = doc.layers
    layers[path[0]] = l
    return doc.replacing(layers: layers)
}

// Rows 537 and 538: what the type tools draw over a text, and which letter a
// press reaches, whatever view and transforms the text is under. The Rust twins
// are the last three tests of `overlay_seam_test.rs`.

/// The overlay, drawn as the canvas draws it (y down), read back by colour: the
/// box around every pixel `of` takes, or nil.
private func drawnBox(_ tool: any CanvasTool, _ ctx: ToolContext, _ of: (Int, Int, Int, Int) -> Bool) throws -> CGRect? {
    try pictureBox({ tool.drawOverlay(ctx, $0) }, of)
}
private func pictureBox(_ draw: (CGContext) -> Void, _ of: (Int, Int, Int, Int) -> Bool) throws -> CGRect? {
    let n = 900
    let cg = try #require(CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4,
                                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
    cg.translateBy(x: 0, y: CGFloat(n)); cg.scaleBy(x: 1, y: -1)
    draw(cg)
    let px = try #require(cg.data).bindMemory(to: UInt8.self, capacity: n * n * 4)
    var (x0, y0, x1, y1) = (n, n, -1, -1)
    for y in 0..<n { for x in 0..<n {
        let i = (y * n + x) * 4
        if of(Int(px[i]), Int(px[i + 1]), Int(px[i + 2]), Int(px[i + 3])) { x0 = min(x0, x); x1 = max(x1, x); y0 = min(y0, y); y1 = max(y1, y) }
    } }
    return x1 < 0 ? nil : CGRect(x: x0, y: y0, width: x1 + 1 - x0, height: y1 + 1 - y0)
}
/// The highlight (sky blue, part clear), the caret (black) and the start handle (orange).
private func isHighlight(_ r: Int, _ g: Int, _ b: Int, _ a: Int) -> Bool { a > 60 && a < 180 && b > r + 20 }
private func isCaret(_ r: Int, _ g: Int, _ b: Int, _ a: Int) -> Bool { a > 120 && r < 60 && g < 60 && b < 80 }
private func isHandle(_ r: Int, _ g: Int, _ b: Int, _ a: Int) -> Bool { a > 120 && r > 200 && b < 120 }

/// The box around `r` after a quarter turn about (75, 150), where the SVG's is.
private func quarter(_ p: (Double, Double)) -> (Double, Double) { (75 - (p.1 - 150), 150 + (p.0 - 75)) }
private func boxed(_ r: CGRect, _ f: ((Double, Double)) -> (Double, Double)) -> CGRect {
    let ps = [f((r.minX, r.minY)), f((r.maxX, r.maxY))]
    return CGRect(x: min(ps[0].0, ps[1].0), y: min(ps[0].1, ps[1].1), width: abs(ps[0].0 - ps[1].0), height: abs(ps[0].1 - ps[1].1))
}
private func near(_ a: CGRect, _ b: CGRect, _ by: Double) -> Bool {
    abs(a.minX - b.minX) <= by && abs(a.minY - b.minY) <= by && abs(a.maxX - b.maxX) <= by && abs(a.maxY - b.maxY) <= by
}

private func oneText(_ body: String, layer: String = "") -> Document {
    svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 400\"><g\(layer)>\(body)</g></svg>")
}
private func pointText(_ own: String = "") -> String { "<text font-size=\"40\" x=\"100\" y=\"200\"\(own)>letters</text>" }
private func pathText(_ own: String = "") -> String { "<text font-size=\"40\"\(own)><textPath path=\"M100,200 L300,200\">letters</textPath></text>" }
private let turned = " transform=\"rotate(90 100 200)\""
private typealias Place = ((Double, Double)) -> (Double, Double)

@Test func theTypeToolsDrawOnTheLettersAndPressTheLetterUnderThePointer() throws {
    for (name, body) in [("type", pointText), ("type_on_path", pathText)] {
        let y = name == "type" ? 140.0 : 150.0
        func open(_ doc: Document, _ place: Place, _ view: View) throws -> (first: Int?, ends: [Int?], boxes: CGRect, caret: CGRect) {
            let model = Model(document: doc), ctx = context(model)
            view.set(model)
            let tool: any CanvasTool = name == "type" ? TypeTool() : TypeOnPathTool()
            func press(_ p: (Double, Double)) -> Int? {
                click(tool, ctx, view.at(place(p)))
                return (tool as? TypeTool)?.currentSession?.insertion ?? (tool as? TypeOnPathTool)?.currentSession?.insertion
            }
            // The text's own right end, then both ends of the text already open.
            let width = (try #require(doc.layers[0].children.first)).bounds.width
            let right = name == "type" ? 75 + width - 1 : 75 + pathLetters()
            let first = press((right, y)), ends = [press((75.5, y)), press((right, y))]
            let s = try #require((tool as? TypeTool)?.currentSession ?? (tool as? TypeOnPathTool)?.currentSession, "still open")
            let caret = try #require(try { s.blinkEpochMs = textEditNowMs(); return try drawnBox(tool, ctx, isCaret) }(), "a caret")
            s.selectAll()
            return (first, ends, try #require(try drawnBox(tool, ctx, isHighlight), "highlights"), caret)
        }
        let plain = try open(oneText(body("")), { $0 }, views[0])
        #expect(plain.first == 7 && plain.ends == [0, 7], "\(name): the last letter's end, then both ends: \(plain)")
        // Letters of 30 points, 0.8 of it above y 150, which they stand on; a
        // highlight in a text is as high as its line, which is the leading.
        let top = 126.0, band = name == "type" ? 36.0 : 30
        #expect(abs(plain.caret.minY - top) <= 1.5 && abs(plain.caret.maxY - top - 30) <= 1.5, "\(name): \(plain.caret)")
        #expect(abs(plain.boxes.minX - 75) <= 1.5 && abs(plain.boxes.minY - top) <= 1.5 && abs(plain.boxes.maxY - top - band) <= 1.5, "\(name): \(plain.boxes)")
        #expect(abs(plain.boxes.maxX - plain.caret.midX) <= 1.5, "\(name): the caret after the last letter: \(plain)")
        var cases: [(String, Document, Double, Place)] = [
            ("plain", oneText(body("")), 1, { $0 }), ("turned", oneText(body(turned)), 1, quarter),
            ("in a turned layer", oneText(body(""), layer: turned), 1, quarter),
            ("twice as big", oneText(body(" transform=\"scale(2)\"")), 2, { (2 * $0.0, 2 * $0.1) })]
        if name == "type_on_path" {
            let down = body("").replacingOccurrences(of: "L300,200", with: "L100,400")
            cases.append(("on a path that runs down", oneText(down), 1, quarter))
        }
        for (what, doc, size, place) in cases {
            for view in views {
                let got = try open(doc, place, view)
                func on(_ r: CGRect) -> CGRect { boxed(r) { view.at(place($0)) } }
                // Two pictures, each true to a pixel, one of them magnified.
                let by = 1 + 1.5 * size * view.zoom
                let at = "\(name) \(what) at \(view.zoom)"
                #expect(got.first == plain.first && got.ends == plain.ends, "\(at): the letters pressed: \(got)")
                #expect(near(got.boxes, on(plain.boxes), by), "\(at): boxes \(got.boxes) want \(on(plain.boxes))")
                #expect(near(got.caret, on(plain.caret), by), "\(at): caret \(got.caret) want \(on(plain.caret))")
                #expect(min(got.caret.width, got.caret.height) <= 3, "\(at): the caret is as wide on screen: \(got.caret)")
            }
        }
    }
}
/// How wide "letters" is at 30 points, as the path tool lays it out.
private func pathLetters() -> Double {
    "letters".reduce(0) { $0 + makeMeasurer(family: "sans-serif", weight: "normal", style: "normal", size: 30)(String($1)) }
}

/// A path dragged with Type on a Path lands under the pointer, and its start
/// handle is pressed and dragged where it is drawn, at any view.
@Test func typeOnAPathWorksUnderThePointerAtAnyView() throws {
    for view in views {
        let model = Model(), ctx = context(model), tool = TypeOnPathTool()
        view.set(model)
        func path() throws -> TextPath {
            guard case .textPath(let t)? = model.document.layers[0].children.first else { throw CancellationError() }
            return t
        }
        drag(tool, ctx, view.at((50, 60)), view.at((150, 60)))
        guard case .moveTo(50, 60)? = try path().d.first, case .curveTo(_, _, _, _, 150, 60)? = try path().d.last else {
            Issue.record("at \(view.zoom): \(try path().d)"); continue
        }
        _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
        drag(tool, ctx, view.at((50, 60)), view.at((150, 60)))
        #expect(abs(try path().startOffset - 1) < 1e-6, "at \(view.zoom): the handle went to the end")
    }
}

/// What a moved or turned text keeps of its own: a press inside it while typing
/// stays in the session, its start handle is where it is drawn, and a turned
/// path becomes text at the point pressed.
@Test func aTurnedTextIsOneSessionWithItsHandleInPlace() throws {
    for (body, x, tool) in [(pointText(turned), 85.0, TypeTool() as any CanvasTool), (pathText(turned), 75.0, TypeOnPathTool())] {
        let model = Model(document: oneText(body)), ctx = context(model)
        let before = model.document
        click(tool, ctx, (x, 150.5))
        _ = tool.onKeyEvent(ctx, "X", KeyMods())
        click(tool, ctx, (x, 220))
        _ = tool.onKeyEvent(ctx, "Y", KeyMods())
        _ = tool.onKeyEvent(ctx, "Escape", KeyMods())
        #expect(model.document != before)
        model.undo()
        #expect(model.document.layers == before.layers && !model.canUndo, "one session, one step")
    }
    func selected(_ body: String) -> (Model, ToolContext, TypeOnPathTool) {
        let model = Model(document: oneText(body))
        Controller(model: model).selectElement([0, 0])
        return (model, context(model), TypeOnPathTool())
    }
    func offset(_ m: Model) -> Double? {
        guard case .textPath(let t)? = m.document.layers[0].children.first else { return nil }
        return t.startOffset
    }
    // The handle: drawn, pressed and dragged where the path is.
    let (_, c0, t0) = selected(pathText()), (m1, c1, t1) = selected(pathText(" transform=\"translate(0,100)\""))
    let a = try #require(try drawnBox(t0, c0, isHandle)), b = try #require(try drawnBox(t1, c1, isHandle))
    #expect(near(b, a.offsetBy(dx: 0, dy: 75), 1), "the handle moved with its path: \(a) \(b)")
    let curve = try #require(try drawnBox(t1, c1) { r, g, b, a in a > 20 && abs(r - b) < 12 && abs(r - g) < 12 }, "the curve")
    #expect(curve.maxX > 222 && abs(curve.midY - 225) <= 1.5, "the curve is shown where its letters are: \(curve)")
    let (m2, c2, t2) = selected(pathText(turned))
    for (m, c, t, from, to) in [(m1, c1, t1, (75.0, 225.0), (225.0, 225.0)), (m2, c2, t2, (75.0, 150.0), (75.0, 300.0))] {
        drag(t, c, from, to)
        #expect(abs((offset(m) ?? -1) - 1) < 1e-6, "dragged to the end: \(String(describing: offset(m)))")
    }
    // A turned path, pressed at its middle.
    let model = Model(document: oneText("<path d=\"M100,200 L300,200\" fill=\"none\" stroke=\"rgb(0,0,0)\"\(turned)/>"))
    click(TypeOnPathTool(), context(model), (75, 225))
    #expect(abs((offset(model) ?? -1) - 0.5) < 1e-6, "the text starts where it was pressed: \(String(describing: offset(model)))")
}

/// While typing on a path a press this close to it moves the caret, as the web
/// and Windows have it: the letters stand up to a line away from the curve.
@Test func aPressOnTheLettersOfAPathTextStaysInIt() throws {
    for (from, stays) in [(19.0, true), (21.0, false)] {
        let model = Model(document: oneText(pathText())), ctx = context(model), tool = TypeOnPathTool()
        click(tool, ctx, (75.5, 150))
        let s = try #require(tool.currentSession)
        click(tool, ctx, (75 + pathLetters(), 150 - from))
        #expect((tool.currentSession === s) == stays, "\(from) from the curve")
        if stays { #expect(s.insertion == 7) }
    }
}

/// Row 540: letters on a path stand on it, baseline on the curve (TYPE_TOOL.md),
/// so the caret and the highlights above are on the letters.
@Test func lettersOnAPathStandOnIt() throws {
    let doc = oneText("<text font-size=\"60\" fill=\"rgb(0,0,0)\"><textPath path=\"M100,200 L300,200\">HxH</textPath></text>")
    let letters = try #require(try pictureBox({ drawElement($0, doc.layers[0].children[0]) }, isCaret))
    #expect(abs(letters.maxY - 150) <= 1, "nothing hangs below the curve: \(letters)")
    #expect(letters.minY > 112 && letters.minY < 122, "a capital of size 45 above it: \(letters)")
}

/// Nothing pasted over selected letters leaves them, with either tool, and is
/// still the session's paste.
@Test func nothingPastedOverSelectedLettersLeavesThem() throws {
    for tool in [TypeTool() as any CanvasTool, TypeOnPathTool()] {
        let model = Model(), ctx = context(model)
        drag(tool, ctx, (50, 50), (250, 50))
        for k in ["a", "b", "c"] { _ = tool.onKeyEvent(ctx, k, KeyMods()) }
        let s = try #require(model.currentEditSession)
        s.selectAll()
        let before = model.editHistory
        #expect(tool.pasteText(ctx, ""), "the session's paste")
        #expect(s.content == "abc" && s.hasSelection && model.editHistory == before)
    }
}

/// A session that opens over another ends it; and a paste that leaves the same
/// letters still tells the Edit menu, whose Undo it lit.
@Test func theModelKeepsOneSessionAndTellsTheMenu() throws {
    let (tool, model, ctx) = pressedOnHello()
    let first = try #require(tool.currentSession)
    tool.pasteboard = NSPasteboard.withUniqueName()
    first.selectAll()
    #expect(model.editHistory == (false, false), "CONTROL: nothing to undo yet")
    var heard = 0
    let sink = model.objectWillChange.sink { heard += 1 }
    _ = tool.pasteText(ctx, "hello")
    #expect(heard > 0 && model.editHistory == (true, false), "the menu is told Undo lit")
    sink.cancel()
    model.beginTyping(TextEditSession(path: first.path, target: .text, content: "hello", insertion: 0))
    #expect(!first.isOpen && first.sendKey == nil, "the first session is over")
}

/// Row 603: `paint/text.json`'s moved cases (`dx` and a range's own transform)
/// put the box, the caret and a press where the letters are drawn, derived
/// from each case's `same_as` plain texts.
@Test func movedRangesBoxCaretAndPressMatchSameAs() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("paint/text.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try #require(json["cases"] as? [[String: Any]])
    func open(_ body: String) -> Document {
        svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 200" width="400" height="200">"# + body + "</svg>")
    }
    for name in ["moved_along", "a_range_with_its_own_transform", "moved_along_from_the_end", "moved_along_and_raised"] {
        let c = try #require(cases.first { ($0["name"] as? String) == name })
        let drawnDoc = open(try #require(c["drawn"] as? String))
        let sameDoc = open(try #require(c["same_as"] as? String))
        let sameChildren = sameDoc.layers[0].children
        var minX = Double.infinity, minY = Double.infinity, maxX = -Double.infinity, maxY = -Double.infinity
        for k in sameChildren.indices {
            let b = try #require(elementEvaluatedBBox(sameDoc, [0, k]))
            minX = min(minX, b.x); minY = min(minY, b.y)
            maxX = max(maxX, b.x + b.width); maxY = max(maxY, b.y + b.height)
        }
        let wantBox = (x: minX, y: minY, width: maxX - minX, height: maxY - minY)
        let gotBox = try #require(elementEvaluatedBBox(drawnDoc, [0, 0]))
        #expect(abs(gotBox.x - wantBox.x) < 0.05 && abs(gotBox.y - wantBox.y) < 0.05
                && abs(gotBox.width - wantBox.width) < 0.05 && abs(gotBox.height - wantBox.height) < 0.05,
                "\(name): box \(gotBox) != same_as \(wantBox)")

        guard case .text(let t) = drawnDoc.getElement([0, 0]) else { Issue.record("\(name): no text"); continue }
        let model = Model(document: drawnDoc), ctx = context(model)
        let tool = TypeTool()
        click(tool, ctx, (gotBox.x + 2, gotBox.y + 2))
        let session = try #require(tool.currentSession, "\(name): press opened nothing")
        var sameCarets: [((Double, Double), (Double, Double))] = []
        for k in sameChildren.indices {
            guard case .text(let st) = sameDoc.getElement([0, k]) else { continue }
            let sm = Model(document: sameDoc), sctx = context(sm)
            let stool = TypeTool()
            let sb = try #require(elementEvaluatedBBox(sameDoc, [0, k]))
            click(stool, sctx, (sb.x + sb.width / 2, sb.y + sb.height / 2))
            let ss = try #require(stool.currentSession, "\(name): same_as[\(k)] opened nothing")
            let sn = st.content.count
            let limit = k + 1 == sameChildren.count ? sn + 1 : sn
            for j in 0..<limit {
                ss.setInsertion(j, extend: false)
                let (c0, c1) = try #require(stool.caret(sctx))
                let p0 = st.transform?.applyPoint(c0.0, c0.1) ?? c0
                let p1 = st.transform?.applyPoint(c1.0, c1.1) ?? c1
                sameCarets.append((p0, p1))
            }
        }
        #expect(sameCarets.count == t.content.count + 1)
        let parentTf = accumulatedTransform(drawnDoc, [0, 0], includeOwn: true)
        for (i, (wantTop, wantBot)) in sameCarets.enumerated() {
            session.setInsertion(i, extend: false)
            let (gotTop, gotBot) = try #require(tool.caret(ctx))
            #expect(abs(gotTop.0 - wantTop.0) < 0.05 && abs(gotTop.1 - wantTop.1) < 0.05
                    && abs(gotBot.0 - wantBot.0) < 0.05 && abs(gotBot.1 - wantBot.1) < 0.05,
                    "\(name)[\(i)]: caret (\(gotTop), \(gotBot)) != (\(wantTop), \(wantBot))")
            let mid = ((wantTop.0 + wantBot.0) / 2, (wantTop.1 + wantBot.1) / 2)
            let page = parentTf?.applyPoint(mid.0, mid.1) ?? mid
            #expect(tool.cursorAt(ctx, page.0, page.1) == i, "\(name)[\(i)]: cursorAt(\(page))")
        }
        // Opening press on the last letter's caret midpoint must hit the text's box and open it.
        let n = t.content.count
        let (lastTop, lastBot) = sameCarets[n - 1]
        let lastMid = ((lastTop.0 + lastBot.0) / 2, (lastTop.1 + lastBot.1) / 2)
        let lastPage = parentTf?.applyPoint(lastMid.0, lastMid.1) ?? lastMid
        let openModel = Model(document: drawnDoc), openCtx = context(openModel)
        let openTool = TypeTool()
        click(openTool, openCtx, lastPage)
        let opened = try #require(openTool.currentSession, "\(name): opening press at \(lastPage) opened nothing")
        #expect(opened.path == [0, 0] && opened.insertion == n - 1, "\(name): opening press insertion")
    }
    // Control: `a_range_moved_along_in_a_frame` is area text, so `dx` does NOT move the caret.
    let frameCase = try #require(cases.first { ($0["name"] as? String) == "a_range_moved_along_in_a_frame" })
    let frameDoc = open(try #require(frameCase["drawn"] as? String))
    guard case .text(let ft) = frameDoc.getElement([0, 0]) else { Issue.record("no frame text"); return }
    #expect(!isNudged(ft), "area text is not nudged")
    let fm = Model(document: frameDoc), fctx = context(fm)
    let ftool = TypeTool()
    let fb = try #require(elementEvaluatedBBox(frameDoc, [0, 0]))
    click(ftool, fctx, (fb.x + 2, fb.y + 2))
    let fs = try #require(ftool.currentSession)
    fs.setInsertion(3, extend: false)
    let (ftop, _) = try #require(ftool.caret(fctx))
    #expect(abs(ftop.0 - ft.x) < 1e-4, "area text dx must not shift wrapped line 2: got \(ftop.0) want \(ft.x)")
}

/// Row 575: probes for items (4)-(11) on text boxes, carets, presses, scales, and box-height.
@Test func row575TextCaretBoxAndPressProbes() throws {
    func open(_ inner: String) -> Document {
        svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 400 400" width="400" height="400"><g>"# + inner + "</g></svg>")
    }
    func clickAndType(_ inner: String, _ x: Double, _ y: Double) -> [String] {
        let model = Model(document: open(inner)), ctx = context(model)
        let tool = TypeTool()
        click(tool, ctx, (x, y))
        _ = tool.onKeyEvent(ctx, "Z", KeyMods())
        return model.document.layers[0].children.compactMap { if case .text(let t) = $0 { return t.content } else { return nil } }
    }

    // (4) Bullet inside point text's box, and click on bullet opens the text.
    let bulletSvg = #"<text x="100" y="200" font-family="Arial" font-size="40" fill="rgb(0,0,0)" stroke="none"><tspan jas:role="paragraph" jas:list-style="bullet-disc"></tspan><tspan>ab</tspan></text>"#
    let bulletBox = open(bulletSvg).getElement([0, 0]).bounds
    #expect(abs(bulletBox.x - 75.0) < 1e-4, "(4) bullet box x=\(bulletBox.x), want 75")
    #expect(clickAndType(bulletSvg, 76, 140) == ["Zab"], "(4) click on bullet")

    // (5) Second click 3pt right of empty point text stays in the one text.
    let m5 = Model(), c5 = context(m5), t5 = TypeTool()
    click(t5, c5, (100, 100))
    click(t5, c5, (103, 100))
    #expect(m5.document.layers[0].children.count == 1, "(5) second click 3pt right created a second empty text")

    // (6) Flat text with text-transform="uppercase" / font-variant="small-caps" boxes the cased letters.
    let upperW = open(#"<text x="100" y="200" font-family="Helvetica" font-size="40" text-transform="uppercase" fill="rgb(0,0,0)">iii</text>"#).getElement([0, 0]).bounds.width
    let capsW = open(#"<text x="100" y="200" font-family="Helvetica" font-size="40" fill="rgb(0,0,0)">III</text>"#).getElement([0, 0]).bounds.width
    let scW = open(#"<text x="100" y="200" font-family="Helvetica" font-size="40" font-variant="small-caps" fill="rgb(0,0,0)">iii</text>"#).getElement([0, 0]).bounds.width
    #expect(abs(upperW - capsW) < 1e-4, "(6) uppercase width \(upperW) != III \(capsW)")
    #expect(abs(scW - capsW) < 1e-4, "(6) small-caps width \(scW) != III \(capsW)")

    // (7) Baseline shift moves the point text's box with the letters.
    let raisedSvg = #"<text x="100" y="200" font-family="Arial" font-size="40" baseline-shift="40pt" fill="rgb(0,0,0)">ab</text>"#
    let raisedBox = open(raisedSvg).getElement([0, 0]).bounds
    #expect(abs(raisedBox.y - 86.0) < 1e-4 && abs(raisedBox.height - 30.0) < 1e-4, "(7) raised box \(raisedBox)")
    #expect(clickAndType(raisedSvg, 80, 100) == ["Zab"], "(7) click on raised letters")

    // (8) Caret in empty centred, right, indented, or bulleted text.
    let emptyCases: [(String, String, Double)] = [
        ("centred", #"<text x="100" y="200" font-size="40" style="inline-size: 400px; white-space: pre-wrap;" jas:box-height="200" fill="rgb(0,0,0)"><tspan jas:role="paragraph" text-align="center"></tspan><tspan></tspan></text>"#, 225.0),
        ("right", #"<text x="100" y="200" font-size="40" style="inline-size: 400px; white-space: pre-wrap;" jas:box-height="200" fill="rgb(0,0,0)"><tspan jas:role="paragraph" text-align="right"></tspan><tspan></tspan></text>"#, 375.0),
        ("indented", #"<text x="100" y="200" font-size="40" fill="rgb(0,0,0)"><tspan jas:role="paragraph" jas:left-indent="10" text-indent="8"></tspan><tspan></tspan></text>"#, 93.0),
        ("bulleted", #"<text x="100" y="200" font-size="40" fill="rgb(0,0,0)"><tspan jas:role="paragraph" jas:left-indent="10" jas:list-style="bullet-disc"></tspan><tspan></tspan></text>"#, 97.0),
    ]
    for (label, inner, wantX) in emptyCases {
        let doc = open(inner)
        guard case .text(let t) = doc.getElement([0, 0]) else { Issue.record(Comment(rawValue: label)); continue }
        let got = caretLine(t, anchored(t, textAsDrawn(t).layout), 0)
        #expect(abs(got.top.0 - wantX) < 1e-4, "(8) empty \(label) caret x=\(got.top.0), want \(wantX)")
    }

    // (9) Multi-line baseline shift press + highlight top.
    let s1 = "<text x=\"100\" y=\"200\" font-family=\"Arial\" font-size=\"40\" fill=\"rgb(0,0,0)\" stroke=\"none\" baseline-shift=\"20pt\">ab\ncd</text>"
    let s2 = "<text x=\"100\" y=\"200\" font-family=\"Arial\" font-size=\"40\" fill=\"rgb(0,0,0)\" stroke=\"none\" baseline-shift=\"sub\" line-height=\"20pt\">ab\ncd</text>"
    let s3 = "<text x=\"100\" y=\"200\" font-family=\"Arial\" font-size=\"40\" fill=\"rgb(0,0,0)\" stroke=\"none\" baseline-shift=\"sub\">ab\ncd</text>"
    #expect(clickAndType(s1, 75, 157) == ["ab\nZcd"], "(9) s1")
    #expect(clickAndType(s2, 75, 149.7) == ["Zab\ncd"], "(9) s2")
    #expect(clickAndType(s3, 75, 153) == ["Zab\ncd"], "(9) s3")
    let supDoc = open("<text x=\"100\" y=\"200\" font-family=\"Arial\" font-size=\"40\" fill=\"rgb(0,0,0)\" stroke=\"none\" baseline-shift=\"super\">ab\ncd</text>")
    if case .text(let supT) = supDoc.getElement([0, 0]) {
        let supLay = textAsDrawn(supT).layout
        #expect(abs(supT.y + supLay.lines[0].top - 122.7) < 1e-4, "(9) super highlight top \(supT.y + supLay.lines[0].top)")
    }

    // (10) Scale 0, negative, NaN, inf fall back to 1.0.
    let s0 = "<text x=\"100\" y=\"200\" font-family=\"Arial\" font-size=\"40\" fill=\"rgb(0,0,0)\" stroke=\"none\" horizontal-scale=\"0\">ab\ncd</text>"
    #expect(clickAndType(s0, 75, 140) == ["Zab\ncd"], "(10) scale=0 click")
    for bad in ["0", "-100", "nan", "inf"] {
        let b = open(#"<text x="100" y="200" font-size="40" horizontal-scale="\#(bad)" vertical-scale="\#(bad)" fill="rgb(0,0,0)">ab</text>"#).getElement([0, 0]).bounds
        #expect(b.width.isFinite && b.width > 0 && b.height.isFinite && b.height > 0, "(10) bad scale=\(bad): \(b)")
    }

    // (11) jas:box-height="inf" / "nan" falls back to finite positive height.
    for bad in ["inf", "nan"] {
        let d = open(#"<text x="10" y="30" font-size="16" style="inline-size: 110px; white-space: pre-wrap;" jas:box-height="\#(bad)">ete a Noel</text>"#)
        if case .text(let t) = d.getElement([0, 0]) {
            #expect(t.height.isFinite && t.height > 0 && t.height < 1e6, "(11) box-height=\(bad): \(t.height)")
        }
    }
}

/// Row 625: in both type tools (`TypeTool` and `TypeOnPathTool`), after a letter
/// that expands to two in capitals (`ß` -> `SS`), the caret after `straße` stands
/// at the end of its line, a press there types after the last letter, and a press
/// on the left half of the final `E` types before `e`.
@Test func row625CaretAndPressAfterSharpSInCapitals() throws {
    // 1. TypeTool
    let textSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text x="20" y="60" font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none">straße</text></g></svg>"#
    let doc = svgToDocument(textSvg)
    let model = Model(document: doc), ctx = context(model)
    guard case .text(let t) = doc.getElement([0, 0]) else { Issue.record("no text"); return }
    let lay = anchored(t, textAsDrawn(t).layout)
    let lineEndX = t.x + lay.lines[0].width
    let midY = t.y + lay.lines[0].top + lay.lines[0].height * 0.5
    let tool = TypeTool()
    click(tool, ctx, (lineEndX - 1.0, midY))
    let s = try #require(tool.currentSession)
    s.setInsertion(6, extend: false)
    let (top, _) = try #require(tool.caret(ctx))
    #expect(abs(top.0 - lineEndX) < 1e-4, "TypeTool caret after 'straße' in capitals must stand at end of line (\(lineEndX)), got \(top.0)")

    click(tool, ctx, (lineEndX - 1.0, midY))
    _ = tool.onKeyEvent(ctx, "!", KeyMods())
    if case .text(let afterEnd) = model.document.getElement([0, 0]) {
        #expect(afterEnd.content == "straße!", "TypeTool press at end of line must type after last letter")
    }

    let model2 = Model(document: svgToDocument(textSvg)), ctx2 = context(model2)
    let tool2 = TypeTool()
    let eLeftX = t.x + lay.glyphs[6].x + 1.0
    click(tool2, ctx2, (eLeftX, midY))
    _ = tool2.onKeyEvent(ctx2, "!", KeyMods())
    if case .text(let afterMid) = model2.document.getElement([0, 0]) {
        #expect(afterMid.content == "straß!e", "TypeTool press on left half of final 'E' must type before 'e'")
    }

    // Multi-line Home/End and ArrowUp/ArrowDown keep source indices exact across `ß` -> `SS`.
    let multiSvg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\" width=\"400\" height=\"200\"><g><text x=\"20\" y=\"60\" font-family=\"Courier New\" font-size=\"40\" style=\"text-transform: uppercase;\" fill=\"rgb(0,0,0)\" stroke=\"none\">straße\nstraße</text></g></svg>"
    let model3 = Model(document: svgToDocument(multiSvg)), ctx3 = context(model3)
    let tool3 = TypeTool()
    click(tool3, ctx3, (t.x + 1.0, midY))
    let s3 = try #require(tool3.currentSession)
    s3.setInsertion(0, extend: false)
    _ = tool3.onKeyEvent(ctx3, "End", KeyMods())
    #expect(s3.insertion == 6, "End on line 1 lands at source index 6 (after 'e')")
    _ = tool3.onKeyEvent(ctx3, "ArrowDown", KeyMods())
    #expect(s3.insertion == 13, "ArrowDown from end of line 1 lands at end of line 2 (source index 13)")
    _ = tool3.onKeyEvent(ctx3, "Home", KeyMods())
    #expect(s3.insertion == 7, "Home on line 2 lands at source index 7 (start of line 2)")
    _ = tool3.onKeyEvent(ctx3, "ArrowUp", KeyMods())
    #expect(s3.insertion == 0, "ArrowUp from start of line 2 lands at source index 0")

    // 2. TypeOnPathTool
    let pathSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60">straße</textPath></text></g></svg>"#
    let pDoc = svgToDocument(pathSvg)
    guard case .textPath(let tp) = pDoc.getElement([0, 0]) else { Issue.record("no textPath"); return }
    let pLay = layoutPathElement(tp, letters: pathLetterWidths(tp))
    let endPos = try #require(pLay.cursorPos(7))

    let pModel = Model(document: pDoc), pCtx = context(pModel)
    let pTool = TypeOnPathTool()
    click(pTool, pCtx, (endPos.0 - 1.0, endPos.1))
    let ps = try #require(pTool.currentSession)
    ps.setInsertion(6, extend: false)
    let pCaret = try #require(pTool.caretPos(pCtx))
    #expect(abs(pCaret.0 - endPos.0) < 1e-4 && abs(pCaret.1 - endPos.1) < 1e-4,
            "TypeOnPathTool caret after 'straße' in capitals must stand at drawn end (\(endPos.0), \(endPos.1)), got (\(pCaret.0), \(pCaret.1))")
    _ = pTool.onKeyEvent(pCtx, "!", KeyMods())
    if case .textPath(let afterEnd) = pModel.document.getElement([0, 0]) {
        #expect(afterEnd.content == "straße!", "TypeOnPathTool press at end of path text must type after last letter")
    }

    let pModel2 = Model(document: svgToDocument(pathSvg)), pCtx2 = context(pModel2)
    let pTool2 = TypeOnPathTool()
    let g6 = pLay.glyphs[6]
    click(pTool2, pCtx2, (g6.cx - g6.width * 0.4, g6.cy))
    _ = pTool2.onKeyEvent(pCtx2, "!", KeyMods())
    if case .textPath(let afterMid) = pModel2.document.getElement([0, 0]) {
        #expect(afterMid.content == "straß!e", "TypeOnPathTool press on left half of final 'E' must type before 'e'")
    }
}

/// Row 625 review arms: CaseMap table (lowercase, small-caps, per-tspan overrides,
/// `toSource` inside multi-char expansions), mid-line ArrowUp/ArrowDown (`ßab\nßab`),
/// moved text (`dx`) ranges/caret/press/selection, and drawn selection + caret overlays
/// on both `TypeTool` and `TypeOnPathTool`.
@Test func row625CaseMapUpDownMovedAndDrawnOverlays() throws {
    // 1. CaseMap table.
    let lower = CaseMap(tspans: [Tspan(id: 0, content: "İa")], textTransform: "lowercase", fontVariant: "normal")
    let lowerI = applyTextTransform("lowercase", "normal", "İ").count
    #expect(lower.toDrawn(0) == 0 && lower.toDrawn(1) == lowerI && lower.toDrawn(2) == lowerI + 1)
    #expect(lower.toSource(lowerI) == 1 && lower.toSource(lowerI + 1) == 2)

    let sc = CaseMap(tspans: [Tspan(id: 0, content: "ßa")], textTransform: "none", fontVariant: "small-caps")
    #expect(sc.toDrawn(0) == 0 && sc.toDrawn(1) == 2 && sc.toDrawn(2) == 3)
    #expect(sc.toSource(0) == 0 && sc.toSource(2) == 1 && sc.toSource(3) == 2)

    let wordUp = CaseMap(
        tspans: [Tspan(id: 0, content: "a"), Tspan(id: 1, content: "ßb", textTransform: "uppercase")],
        textTransform: "none", fontVariant: "normal"
    )
    #expect(wordUp.toDrawn(1) == 1 && wordUp.toDrawn(2) == 3 && wordUp.toDrawn(3) == 4)
    #expect(wordUp.toSource(3) == 2 && wordUp.toSource(4) == 3)

    let wordSc = CaseMap(
        tspans: [Tspan(id: 0, content: "a"), Tspan(id: 1, content: "ßb", fontVariant: "small-caps")],
        textTransform: "none", fontVariant: "normal"
    )
    #expect(wordSc.toDrawn(1) == 1 && wordSc.toDrawn(2) == 3 && wordSc.toDrawn(3) == 4)

    let wordPlain = CaseMap(
        tspans: [Tspan(id: 0, content: "ß"), Tspan(id: 1, content: "ßb", textTransform: "none")],
        textTransform: "uppercase", fontVariant: "normal"
    )
    #expect(wordPlain.toDrawn(1) == 2 && wordPlain.toDrawn(2) == 3 && wordPlain.toDrawn(3) == 4)

    let two = CaseMap(tspans: [Tspan(id: 0, content: "aßb")], textTransform: "uppercase", fontVariant: "normal")
    #expect(two.toSource(0) == 0 && two.toSource(1) == 1 && two.toSource(2) == 2 && two.toSource(3) == 2 && two.toSource(4) == 3)

    let three = CaseMap(tspans: [Tspan(id: 0, content: "ﬃ")], textTransform: "uppercase", fontVariant: "normal")
    #expect(three.toDrawn(1) == 3 && three.toSource(0) == 0 && three.toSource(1) == 0 && three.toSource(2) == 1 && three.toSource(3) == 1)

    // A letter that becomes two, then an accent typed apart (two scalars, one letter): the
    // text is counted in scalars, as the session counts it, and the drawing in letters.
    let both = CaseMap(tspans: [Tspan(id: 0, content: "ße\u{301}a")], textTransform: "uppercase", fontVariant: "normal")
    #expect((0...4).map(both.toDrawn) == [0, 2, 2, 3, 4], "\((0...4).map(both.toDrawn))")
    #expect((0...4).map(both.toSource) == [0, 1, 1, 3, 4], "\((0...4).map(both.toSource))")
    #expect(both.toDrawn(-1) == 0 && both.toDrawn(9) == 4 && both.toSource(-1) == 0 && both.toSource(9) == 4)

    // 2. Mid-line ArrowUp / ArrowDown on "ßab\nßab" in capitals.
    let udSvg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 200\" width=\"400\" height=\"200\"><g><text x=\"20\" y=\"60\" font-family=\"Courier New\" font-size=\"40\" style=\"text-transform: uppercase;\" fill=\"rgb(0,0,0)\" stroke=\"none\">ßab\nßab</text></g></svg>"
    let udDoc = svgToDocument(udSvg)
    guard case .text(let udT) = udDoc.getElement([0, 0]) else { Issue.record("no ud text"); return }
    let udLay = anchored(udT, textAsDrawn(udT).layout)
    let udModel = Model(document: udDoc), udCtx = context(udModel)
    let udTool = TypeTool()
    click(udTool, udCtx, (udT.x + 1.0, udT.y + udLay.lines[0].top + udLay.lines[0].height * 0.5))
    let udS = try #require(udTool.currentSession)
    udS.setInsertion(6, extend: false)
    _ = udTool.onKeyEvent(udCtx, "ArrowUp", KeyMods())
    #expect(udS.insertion == 2, "ArrowUp after 'a' on line 2 must land after 'a' on line 1 (source 2)")
    _ = udTool.onKeyEvent(udCtx, "ArrowDown", KeyMods())
    #expect(udS.insertion == 6, "ArrowDown after 'a' on line 1 must land after 'a' on line 2 (source 6)")

    // 3. Plain TypeTool drawn selection for last letter 'e' (source 5..6): blue under 'E' alone.
    let plainSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text x="20" y="60" font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none">straße</text></g></svg>"#
    let pDoc = svgToDocument(plainSvg)
    guard case .text(let pt) = pDoc.getElement([0, 0]) else { Issue.record("no plain text"); return }
    let pLay = anchored(pt, textAsDrawn(pt).layout)
    let pModel = Model(document: pDoc), pCtx = context(pModel)
    let pTool = TypeTool()
    click(pTool, pCtx, (pt.x + 1.0, pt.y + pLay.lines[0].top + pLay.lines[0].height * 0.5))
    let ps = try #require(pTool.currentSession)
    ps.setInsertion(5, extend: false)
    ps.setInsertion(6, extend: true)
    let pBox = try #require(try drawnBox(pTool, pCtx, isHighlight))
    let wantX = pt.x + pLay.glyphs[6].x
    let wantEndX = pt.x + pLay.lines[0].width
    #expect(abs(pBox.minX - wantX) <= 2.0 && abs(pBox.maxX - wantEndX) <= 2.0,
            "TypeTool selection for 'e' must sit under glyph 6 ('E': \(wantX)...\(wantEndX)), got \(pBox)")

    // 4. Moved text (`dx` on second tspan): measured in cased letters ("STR" + "ASSE"),
    //    caret at source 6 at right of 'E', drawn selection (5, 6) under moved 'E',
    //    and press on left half of moved 'E' types before 'e'.
    let movedSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text x="20" y="60" font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none">str<tspan dx="0.5em">aße</tspan></text></g></svg>"#
    let mDoc = svgToDocument(movedSvg)
    guard case .text(let mt) = mDoc.getElement([0, 0]) else { Issue.record("no moved text"); return }
    #expect(isNudged(mt), "tspan with dx must be nudged")
    let ranges = movedRanges(mt)
    #expect(ranges.count == 2 && ranges[0].start == 0 && ranges[0].end == 3 && ranges[1].start == 3 && ranges[1].end == 7,
            "movedRanges must measure cased letters ('STR' + 'ASSE' = 7 drawn chars)")
    let r1 = ranges[1]
    let eLeft = mt.x + r1.transform.applyPoint(r1.edges[3], 0.0).0
    let eRight = mt.x + r1.transform.applyPoint(r1.edges[4], 0.0).0
    let mMidY = mt.y + r1.transform.applyPoint(0.0, -0.3 * r1.size).1

    let mModel = Model(document: mDoc), mCtx = context(mModel)
    let mTool = TypeTool()
    click(mTool, mCtx, (eRight - 1.0, mMidY))
    let ms = try #require(mTool.currentSession)
    ms.setInsertion(6, extend: false)
    let (mTop, _) = try #require(mTool.caret(mCtx))
    #expect(abs(mTop.0 - eRight) < 1e-3, "moved text caret at source 6 must stand at right edge of 'E' (\(eRight)), got \(mTop.0)")

    ms.setInsertion(5, extend: false)
    ms.setInsertion(6, extend: true)
    let mBox = try #require(try drawnBox(mTool, mCtx, isHighlight))
    #expect(abs(mBox.minX - eLeft) <= 2.0 && abs(mBox.maxX - eRight) <= 2.0,
            "moved text selection for 'e' must span \(eLeft)...\(eRight), got \(mBox)")

    let mModel2 = Model(document: svgToDocument(movedSvg)), mCtx2 = context(mModel2)
    let mTool2 = TypeTool()
    click(mTool2, mCtx2, (eLeft + 1.0, mMidY))
    _ = mTool2.onKeyEvent(mCtx2, "!", KeyMods())
    if case .text(let mAfter) = mModel2.document.getElement([0, 0]) {
        #expect(mAfter.content == "straß!e", "press on left half of moved 'E' must type before 'e'")
    }

    // 5. TypeOnPathTool drawn selection (5, 6) and drawn caret at 6.
    let pathSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" style="text-transform: uppercase;" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60">straße</textPath></text></g></svg>"#
    let tpDoc = svgToDocument(pathSvg)
    guard case .textPath(let tp) = tpDoc.getElement([0, 0]) else { Issue.record("no textPath"); return }
    let tpLay = layoutPathElement(tp, letters: pathLetterWidths(tp))
    let tpG6 = tpLay.glyphs[6]
    let tpEnd = try #require(tpLay.cursorPos(7))
    let tpModel = Model(document: tpDoc), tpCtx = context(tpModel)
    let tpTool = TypeOnPathTool()
    click(tpTool, tpCtx, (tpEnd.0 - 1.0, tpEnd.1))
    let tps = try #require(tpTool.currentSession)
    tps.setInsertion(5, extend: false)
    tps.setInsertion(6, extend: true)
    let tpSel = try #require(try drawnBox(tpTool, tpCtx, isHighlight))
    #expect(abs(tpSel.midX - tpG6.cx) <= 2.5 && abs(tpSel.width - tpG6.width) <= 3.0,
            "TypeOnPathTool selection for 'e' must sit under glyph 6 ('E' at \(tpG6.cx), w=\(tpG6.width)), got \(tpSel)")
    tps.blinkEpochMs = textEditNowMs() // on a busy machine the caret had blinked off by now
    let tpCaret = try #require(try drawnBox(tpTool, tpCtx, isCaret))
    #expect(abs(tpCaret.midX - tpEnd.0) <= 2.5,
            "TypeOnPathTool drawn caret at source 6 must sit at end of 'STRASSE' (\(tpEnd.0)), got \(tpCaret)")
}

// MARK: - Row 719: whole-text letter edges across split tspans

/// Row 719: the eight presses of Rust's `moved_hit_test_never_lands_inside_grapheme_cluster`
/// on nudged `xe` + `\u{0301}a`, returning whole-text letter places `0 1 1 2 2 2 2 3`
/// (source scalar indices `0 1 1 3 3 3 3 4` via `CaseMap`), never landing between `e` and `\u{0301}`.
@Test func row719MovedHitTestEightPressesNeverLandInsideCluster() {
    let t = Text(
        x: 0, y: 0,
        tspans: [Tspan(id: 0, content: "xe", dx: 0.5), Tspan(id: 1, content: "\u{0301}a")],
        fontFamily: "Arial", fontSize: 20
    )
    let fixed12: (String, String, String, Double) -> (String) -> Double = { _, _, _, _ in
        { s in Double(s.count) * 12.0 }
    }
    let ranges = movedRanges(t, measurer: fixed12)
    #expect(ranges.count == 2 && ranges[0].start == 0 && ranges[0].end == 2 && ranges[1].start == 2 && ranges[1].end == 3,
            "whole-text letter edges for ['xe', '\\u{0301}a'] must be 0..<2 and 2..<3, got \(ranges.map { ($0.start, $0.end) })")
    let cm = CaseMap(text: t)
    // dx = 0.5 * 20 = 10px; x [10, 22], e [22, 34], accent [34, 46], a [46, 58].
    let expected: [(Double, Int, Int)] = [
        (13.0, 0, 0), (19.0, 1, 1), (25.0, 1, 1), (31.0, 2, 3),
        (37.0, 2, 3), (43.0, 2, 3), (49.0, 2, 3), (55.0, 3, 4),
    ]
    for (x, wantLetter, wantSource) in expected {
        let gotLetter = movedHitTest(t, ranges, x, 10.0)
        #expect(gotLetter == wantLetter, "movedHitTest x=\(x): got \(gotLetter), want \(wantLetter)")
        #expect(cm.toSource(gotLetter) == wantSource, "CaseMap.toSource(\(gotLetter)) at x=\(x): want \(wantSource)")
    }
    // Carets at whole-text letters 0, 1, 2, 3 stand at x = 10, 22, 46, 58.
    let carets = (0...3).map { movedCaret(t, ranges, $0).top.0 }
    #expect(carets == [10.0, 22.0, 46.0, 58.0], "movedCaret x positions: \(carets)")
}

/// Row 719: on unmoved `xe<tspan font-weight="bold" fill="#ff0000">\u{0301}a</tspan>`,
/// `styledLineAttributedString` must hold every scalar (`"xe\u{0301}a"`, not dropping `'a'`)
/// while keeping the combining accent in bold red; `textAsDrawn` has 3 widths/letters
/// and `CaseMap` / `caretLine` reach the end of `'a'` (source 4) without landing at source 2.
@Test func row719DrawnLineHoldsEveryScalarAndPreservesAccentStyle() throws {
    let red = Fill(color: Color.rgb(r: 1, g: 0, b: 0, a: 1), opacity: 1)
    let black = Fill(color: Color.black, opacity: 1)
    let v = Text(
        x: 20, y: 50,
        tspans: [
            Tspan(id: 0, content: "xe"),
            Tspan(id: 1, content: "\u{0301}a", fill: .paint(red), fontWeight: "bold"),
        ],
        fontFamily: "Arial", fontSize: 30, fill: black
    )
    let drawn = textAsDrawn(v)
    #expect(drawn.content == "xe\u{0301}a")
    #expect(drawn.widths.count == 3, "one width per whole-text letter, not 4 per-tspan pieces")
    #expect(drawn.layout.charCount == 3)

    let starts = wholeLetterScalarStarts(drawn.content)
    let line = try #require(drawn.layout.lines.first)
    let lineStr = styledLineAttributedString(
        v, shown: drawn.shown,
        lineScalarRange: starts[line.start]..<starts[line.end],
        effectiveFs: v.fontSize, parentItalicFlag: false, kernPx: 0
    )
    // Red before row 719: `lineStr.string` was `"xe\u{0301}"` (3 scalars, `'a'` dropped).
    let gotStr = lineStr.string
    #expect(gotStr == "xe\u{0301}a", "drawn line must hold every scalar including trailing 'a', got \(gotStr)")
    #expect(gotStr.unicodeScalars.count == 4)

    // 'e' (UTF-16 index 1) keeps parent black; '\u{0301}' (UTF-16 index 2) keeps tspan red.
    let eColor = try #require(lineStr.attribute(.foregroundColor, at: 1, effectiveRange: nil) as? NSColor)
    let markColor = try #require(lineStr.attribute(.foregroundColor, at: 2, effectiveRange: nil) as? NSColor)
    let eRgb = try #require(eColor.usingColorSpace(.sRGB))
    let markRgb = try #require(markColor.usingColorSpace(.sRGB))
    #expect(eRgb.redComponent < 0.1 && markRgb.redComponent > 0.9,
            "accent must keep its own tspan's red color while 'e' stays black")

    // CaseMap maps 0..=4 source scalars to 0..=3 whole-text letters; source 4 reaches end of 'a'.
    let cm = CaseMap(text: v)
    let toDrawnVals = (0...4).map { cm.toDrawn($0) }
    let toSourceVals = (0...3).map { cm.toSource($0) }
    #expect(toDrawnVals == [0, 1, 1, 2, 3])
    #expect(toSourceVals == [0, 1, 3, 4])
    let cAfterE = caretLine(v, drawn.layout, 3).top.0
    let cAfterA = caretLine(v, drawn.layout, 4).top.0
    #expect(cAfterA > cAfterE + 10.0,
            "caret at source 4 must advance past 'a' (afterE=\(cAfterE), afterA=\(cAfterA))")
}

/// Row 719: regional-indicator flags cut between ranges change character counts by
/// more than one when split; `wholeRangeEdges`, `styledLineAttributedString`,
/// `CaseMap`, and `movedHitTest` must all count scalars over the whole text.
@Test func row719FlagCutBetweenRanges() throws {
    #expect(wholeRangeEdges(["\u{1F1FA}", "\u{1F1F8}a"]) == [0, 1, 2])
    #expect(wholeRangeEdges(["\u{1F1FA}\u{1F1F8}\u{1F1E8}", "\u{1F1E6}a"]) == [0, 2, 3])
    #expect(wholeRangeEdges(["\u{1F1FA}", "\u{1F1F8}\u{1F1E8}", "\u{1F1E6}a"]) == [0, 1, 2, 3])

    let v = Text(
        x: 0, y: 0,
        tspans: [
            Tspan(id: 0, content: "\u{1F1FA}", dx: 0.5),
            Tspan(id: 1, content: "\u{1F1F8}\u{1F1E8}", fontWeight: "bold"),
            Tspan(id: 2, content: "\u{1F1E6}a"),
        ],
        fontFamily: "Arial", fontSize: 20, fill: Fill(color: Color.black, opacity: 1)
    )
    let drawn = textAsDrawn(v)
    #expect(drawn.content == "\u{1F1FA}\u{1F1F8}\u{1F1E8}\u{1F1E6}a")
    #expect(drawn.layout.charCount == 3)
    #expect(drawn.widths.count == 3)

    let starts = wholeLetterScalarStarts(drawn.content)
    let line = try #require(drawn.layout.lines.first)
    let lineStr = styledLineAttributedString(
        v, shown: drawn.shown,
        lineScalarRange: starts[line.start]..<starts[line.end],
        effectiveFs: v.fontSize, parentItalicFlag: false, kernPx: 0
    )
    #expect(lineStr.string == "\u{1F1FA}\u{1F1F8}\u{1F1E8}\u{1F1E6}a")

    let cm = CaseMap(text: v)
    let flagDrawn = (0...5).map { cm.toDrawn($0) }
    let flagSource = (0...3).map { cm.toSource($0) }
    #expect(flagDrawn == [0, 0, 1, 1, 2, 3])
    #expect(flagSource == [0, 2, 4, 5])

    let fixed12: (String, String, String, Double) -> (String) -> Double = { _, _, _, _ in
        { s in Double(s.count) * 12.0 }
    }
    let ranges = movedRanges(v, measurer: fixed12)
    #expect(ranges.map(\.start) == [0, 1, 2] && ranges.map(\.end) == [1, 2, 3])
    let validSources = Set([0, 2, 4, 5])
    for step in 0...80 {
        let hit = movedHitTest(v, ranges, Double(step), 10.0)
        #expect(validSources.contains(cm.toSource(hit)), "flag cut hit at x=\(step) landed inside a flag: \(cm.toSource(hit))")
    }
}

/// Row 719: letter-spacing on `xe<tspan font-weight="bold">\u{0301}a</tspan>` adds
/// spacing ONCE per whole-text letter (3 spacings, matching Rust `text_runs::plan` and
/// the Python reference; documented difference from Chrome 159, which breaks shaping at
/// the font-weight change and adds 4 spacings on `xe<tspan font-weight="bold">́a</tspan>`).
@Test func row719CrossTspanSpacingOncePerWholeLetter() throws {
    let black = Fill(color: Color.black, opacity: 1)
    let tspans = [Tspan(id: 0, content: "xe"), Tspan(id: 1, content: "\u{0301}a", fontWeight: "bold")]
    let plain = Text(x: 20, y: 50, tspans: tspans, fontFamily: "Arial", fontSize: 30, fill: black)
    let spaced = Text(x: 20, y: 50, tspans: tspans, fontFamily: "Arial", fontSize: 30, letterSpacing: "0.5em", fill: black)
    let spacingPx = 15.0
    let wantDelta = 3.0 * spacingPx

    let wPlain = textPerCharWidths(plain.tspans, element: plain, spacing: 0.0)
    let wSpaced = textPerCharWidths(spaced.tspans, element: spaced, spacing: spacingPx)
    #expect(wPlain.count == 3 && wSpaced.count == 3)
    let delta = wSpaced.reduce(0, +) - wPlain.reduce(0, +)
    #expect(abs(delta - wantDelta) < 1e-4, "expected 3 whole-letter spacings (\(wantDelta)), got \(delta)")

    // Drawn CoreText line carries the same 3 whole-letter spacings (not 4).
    let dPlain = textAsDrawn(plain), dSpaced = textAsDrawn(spaced)
    let sPlain = wholeLetterScalarStarts(dPlain.content), sSpaced = wholeLetterScalarStarts(dSpaced.content)
    let attrPlain = styledLineAttributedString(
        plain, shown: dPlain.shown,
        lineScalarRange: sPlain[0]..<sPlain[dPlain.layout.lines[0].end],
        effectiveFs: 30, parentItalicFlag: false, kernPx: 0
    )
    let attrSpaced = styledLineAttributedString(
        spaced, shown: dSpaced.shown,
        lineScalarRange: sSpaced[0]..<sSpaced[dSpaced.layout.lines[0].end],
        effectiveFs: 30, parentItalicFlag: false, kernPx: spacingPx
    )
    let ctPlain = Double(CTLineGetTypographicBounds(CTLineCreateWithAttributedString(attrPlain), nil, nil, nil))
    let ctSpaced = Double(CTLineGetTypographicBounds(CTLineCreateWithAttributedString(attrSpaced), nil, nil, nil))
    let ctDelta = ctSpaced - ctPlain
    #expect(abs(ctDelta - wantDelta) < 0.05,
            "CoreText styled line must add 3 spacings (\(wantDelta)), got \(ctDelta)")

    // Same 3-letter count and 3 spacings on TextPath.
    let lineD: [PathCommand] = [.moveTo(0, 0), .lineTo(2000, 0)]
    let tpPlain = TextPath(d: lineD, tspans: tspans, startOffset: 0, fontFamily: "Arial", fontSize: 30, letterSpacing: "")
    let tpSpaced = TextPath(d: lineD, tspans: tspans, startOffset: 0, fontFamily: "Arial", fontSize: 30, letterSpacing: "0.5em")
    let tpW0 = pathLetterWidths(tpPlain).map { $0.width + $0.after }
    let tpW1 = pathLetterWidths(tpSpaced).map { $0.width + $0.after }
    #expect(tpW0.count == 3 && tpW1.count == 3)
    #expect(abs((tpW1.reduce(0, +) - tpW0.reduce(0, +)) - wantDelta) < 1e-4)
}

/// Row 719: a paragraph wrapper and a decorated tspan AFTER a cross-tspan cluster
/// (`xe` + bold `\u{0301}a`) must land on exact whole-text `Character` boundaries
/// (no +1 shift).
@Test func row719ParagraphAndDecorationsAfterCrossTspanCluster() throws {
    let black = Fill(color: Color.black, opacity: 1)
    let blue = Fill(color: Color.rgb(r: 0, g: 0, b: 1, a: 1), opacity: 1)
    let para1 = Tspan(id: 0, content: "", jasRole: "paragraph", textAlign: "left")
    let para2 = Tspan(id: 3, content: "", jasRole: "paragraph", jasLeftIndent: 40, textAlign: "right")
    let tspans = [
        para1,
        Tspan(id: 1, content: "xe"),
        Tspan(id: 2, content: "\u{0301}a\n", fontWeight: "bold"),
        para2,
        Tspan(id: 4, content: "hi", fill: .paint(blue), textDecoration: ["underline"]),
    ]
    let v = Text(x: 0, y: 0, tspans: tspans, fontFamily: "Arial", fontSize: 20, width: 300, height: 100, fill: black)
    let drawn = textAsDrawn(v)
    #expect(drawn.content == "xe\u{0301}a\nhi")
    #expect(drawn.content.count == 6)
    #expect(drawn.paragraphs.count == 2)
    let p0Start = drawn.paragraphs[0].charStart, p0End = drawn.paragraphs[0].charEnd
    let p1Start = drawn.paragraphs[1].charStart, p1End = drawn.paragraphs[1].charEnd
    #expect(p0Start == 0 && p0End == 4,
            "paragraph 1 must end at whole-text index 4 (after '\\n'), got \(p0Start)..<\(p0End)")
    #expect(p1Start == 4 && p1End == 6,
            "paragraph 2 must start at whole-text index 4 (not shifted to 5), got \(p1Start)..<\(p1End)")
    #expect(drawn.paragraphs[1].textAlign == .right && drawn.paragraphs[1].leftIndent == 40)

    // Decorations (`textLines`) on line 2 (`"hi"`) must read tspan 4's blue underline for BOTH 'h' and 'i'.
    // The newline that ends paragraph 1 opens an empty line, as in the reference.
    #expect(drawn.layout.lines.count == 3)
    let line2Decos = textLines(of: v, drawn.layout, drawn.layout.lines[2], size: 20, turn: 0, shown: drawn.shown)
    #expect(line2Decos.count == 1 && line2Decos[0].fill == blue,
            "line 2 ('hi') underline must carry tspan 4's blue fill with no +1 owner shift, got \(line2Decos)")
    let line2Glyphs = drawn.layout.glyphs[drawn.layout.lines[2].glyphStart..<drawn.layout.lines[2].glyphEnd]
    let hiStart = try #require(line2Glyphs.first?.x)
    let hiEnd = try #require(line2Glyphs.last?.right)
    #expect(abs(line2Decos[0].x0 - hiStart) < 1e-4 && abs(line2Decos[0].x1 - hiEnd) < 1e-4,
            "underline must span both 'h' and 'i' (\(hiStart)...\(hiEnd)), got \(line2Decos[0].x0)...\(line2Decos[0].x1)")
}

/// Row 719, every way at once: cut between any of its scalars into ranges that
/// alternate regular and bold, a text keeps the letters, the places and the drawn
/// words of the uncut one, and each scalar the face of its own range.
@Test func row719EveryCutOfATextKeepsItsLetters() throws {
    let words = ["xe\u{0301}a b", "\u{1F1FA}\u{1F1F8}\u{1F1E8}\u{1F1E6}a", "\u{1F469}\u{200D}\u{1F467} x",
                 "\u{05E9}\u{05B8}\u{05DC} \u{00DF}", "a\u{0301}\u{0302}\u{0303}b", "\u{0633}\u{0644}\u{064E}a"]
    var cuts = 0, wrong: [String] = []
    for word in words {
        let scalars = Array(word.unicodeScalars), n = scalars.count
        func text(_ parts: [String]) -> Text {
            Text(x: 0, y: 0, tspans: parts.enumerated().map { Tspan(id: UInt32($0), content: $1, fontWeight: $0 % 2 == 1 ? "bold" : nil) },
                 fontFamily: "Arial", fontSize: 20, textTransform: "uppercase", letterSpacing: "0.5em", fill: Fill(color: Color.black, opacity: 1))
        }
        let whole = text([word]), wholeMap = CaseMap(text: whole), wholeDrawn = textAsDrawn(whole).content
        let letterStarts = wholeLetterScalarStarts(word).dropLast()
        for mask in 0..<(1 << (n - 1)) {
            var parts = [String()]
            for (i, sc) in scalars.enumerated() {
                parts[parts.count - 1].unicodeScalars.append(sc)
                if i < n - 1, mask >> i & 1 == 1 { parts.append("") }
            }
            cuts += 1
            func want(_ ok: Bool, _ what: String) { if !ok { wrong.append("\(parts): \(what)") } }
            var at = 0, edges: [Int] = []
            for p in parts { edges.append(letterStarts.filter { $0 < at }.count); at += p.unicodeScalars.count }
            want(wholeRangeEdges(parts) == edges + [word.count], "edges")
            let v = text(parts), map = CaseMap(text: v), drawn = textAsDrawn(v)
            want((0...n).allSatisfy { map.toDrawn($0) == wholeMap.toDrawn($0) }, "toDrawn")
            want((0...wholeDrawn.count).allSatisfy { map.toSource($0) == wholeMap.toSource($0) }, "toSource")
            want(drawn.content == wholeDrawn && drawn.layout.charCount == wholeDrawn.count && drawn.widths.count == wholeDrawn.count, "drawn")
            guard parts.count > 1 else { continue }
            let line = styledLineAttributedString(v, shown: drawn.shown, lineScalarRange: 0..<wholeDrawn.unicodeScalars.count,
                                                  effectiveFs: 20, parentItalicFlag: false, kernPx: 10)
            want(line.string == wholeDrawn, "the drawn line's words")
            var faces: [Set<String>] = [[], []], spaced = 0.0, u = 0
            for (i, p) in drawn.shown.enumerated() {
                for _ in 0..<p.utf16.count {
                    let a = line.attributes(at: u, effectiveRange: nil)
                    faces[i % 2].insert((a[.font] as? NSFont)?.fontName ?? "none")
                    u += 1
                }
            }
            want(faces[0].isDisjoint(with: faces[1]) && faces.allSatisfy { $0.count == 1 }, "faces \(faces)")
            for ch in wholeDrawn where characterGetsLetterSpacing(ch) { spaced += 10 }
            let sums = [0.0, 10.0].map { textPerCharWidths(v.tspans, element: v, spacing: $0).reduce(0, +) }
            want(abs(sums[1] - sums[0] - spaced) < 1, "spacings \(sums[1] - sums[0]) want \(spaced)")
        }
    }
    #expect(cuts == words.map { 1 << ($0.unicodeScalars.count - 1) }.reduce(0, +) && cuts > 100, "every cut was driven: \(cuts)")
    #expect(wrong.isEmpty, "\(wrong.count) wrong: \(wrong.prefix(8))")
}

/// Row 788: a letter is on the path where its own middle is, the spacing after it
/// aside, for the painter and for the tool: near either end of its path the letters
/// lit and clicked are the ones that are drawn. Mirrors Rust's
/// `a_spaced_letter_is_lit_and_clicked_where_it_is_drawn`.
@Test func aSpacedLetterIsLitAndClickedWhereItIsDrawn() throws {
    let isBlackInk: (Int, Int, Int, Int) -> Bool = { r, g, b, a in a > 128 && r < 40 && g < 40 && b < 40 }
    func line(_ start: Double, _ spacing: Double) -> Document {
        svgToDocument(#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400pt" height="200pt"><g><text font-family="Courier New" font-size="40" letter-spacing="\#(spacing)"><textPath path="M20,60 L380,60" startOffset="\#(start)">HHHH</textPath></text></g></svg>"#)
    }
    // The page is in points, so its numbers are the document's: a letter is 24.0
    // wide. (start, spacing) and the letters whose own middle is on the path: just
    // on or just off it, where the spacing's half would say otherwise.
    for (start, spacing, on) in [(185.0, 30.0, 0..<4), (188, 30, 0..<3), (-11, 30, 0..<4), (-14, 30, 1..<4),
                                 (292, -6, 0..<4), (295, -6, 0..<3), (-11, -6, 0..<4), (-13, -6, 1..<4)] {
        let doc = line(start, spacing), elem = doc.getElement([0, 0]), said = "start \(start), spacing \(spacing)"
        guard case .textPath(let tp) = elem else { Issue.record("no text on a path"); return }
        let letters = pathLetterWidths(tp), step = letters[0].width + letters[0].after
        #expect(letters.allSatisfy { abs($0.width - 24.0) < 0.01 && abs($0.after - spacing) < 0.01 }, "\(letters)")
        let (left, right) = (20 + start + Double(on.lowerBound) * step, 20 + start + Double(on.upperBound - 1) * step + 24)
        // An H stands within its 24, so ink within 12 of an edge says which letter is the first and the last.
        let ink = try #require(try pictureBox({ drawElement($0, elem) }, isBlackInk))
        #expect(Double(ink.minX) >= left - 1 && Double(ink.minX) < left + 12 && Double(ink.maxX) <= right + 1 && Double(ink.maxX) > right - 12, "\(said): ink \(ink), not \(left) to \(right)")
        let model = Model(document: doc), ctx = context(model), tool = TypeOnPathTool()
        click(tool, ctx, (left + 13, 60))
        let s = try #require(tool.currentSession, "\(said)")
        s.setInsertion(0, extend: false); s.setInsertion(4, extend: true)
        let lit = try #require(try drawnBox(tool, ctx, isHighlight), "\(said)")
        #expect(abs(Double(lit.minX) - left) <= 1.5 && abs(Double(lit.maxX) - (right + spacing)) <= 1.5, "\(said): lit \(lit), not \(left) to \(right + spacing)")
        for i in on {
            s.setInsertion(i, extend: false)
            let caret = try #require(tool.caretPos(ctx))
            #expect(abs(caret.0 - (20 + start + Double(i) * step)) < 0.01, "\(said): caret \(i) at \(caret)")
        }
        let end = try #require({ s.setInsertion(4, extend: false); return tool.caretPos(ctx) }())
        if on.upperBound == 4 { #expect(abs(end.0 - (20 + start + 4 * step)) < 0.01, "\(said): the last caret at \(end)") }
    }
}

/// Row 770 v2: on a `text-anchor="middle"` or `"end"` path text (including
/// a centred line beginning before the path at `startOffset="0%"`), the caret,
/// selection highlight, and click hit-testing match the painter's own shifted
/// letters (`drawElement`).
@Test func row770PathCaretSelectionAndClickMatchAnchoredLetters() throws {
    let isBlackInk: (Int, Int, Int, Int) -> Bool = { r, g, b, a in a > 128 && r < 40 && g < 40 && b < 40 }

    // 1. Centred at 50%: caret span, selection overlay, and clicks match painted ink.
    let midSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" text-anchor="middle" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60" startOffset="50%">ABCD</textPath></text></g></svg>"#
    let midDoc = svgToDocument(midSvg)
    let midElem = midDoc.getElement([0, 0])
    guard case .textPath(let midTp) = midElem else { Issue.record("no textPath"); return }
    let totalAdv = pathLetterWidths(midTp).reduce(0) { $0 + $1.width + $1.after }
    let (midPtX, pathY) = pathPointAtOffset(midTp.d, t: 0.5)
    let wantStart = midPtX - totalAdv / 2.0
    let wantEnd = wantStart + totalAdv
    let inkBox = try #require(try pictureBox({ drawElement($0, midElem) }, isBlackInk))
    // Painted ink sits inside [wantStart, wantEnd], centred around midPtX (not starting at midPtX).
    #expect(abs(Double(inkBox.midX) - midPtX) <= 3.0, "painted ink must be centred around x=\(midPtX), got \(inkBox)")
    #expect(Double(inkBox.minX) >= wantStart - 2.0 && Double(inkBox.maxX) <= wantEnd + 2.0,
            "painted ink \(inkBox) must lie within anchored span [\(wantStart), \(wantEnd)]")

    let midModel = Model(document: midDoc), midCtx = context(midModel)
    let midTool = TypeOnPathTool()
    click(midTool, midCtx, (Double(inkBox.minX) + 1.0, pathY))
    let midS = try #require(midTool.currentSession)
    #expect(midS.insertion == 0, "click on left edge of painted 'A' must land at cursor 0, got \(midS.insertion)")
    let c0 = try #require(midTool.caretPos(midCtx))
    #expect(abs(c0.0 - wantStart) < 1e-3 && abs(c0.1 - pathY) < 1e-3,
            "middle caret(0) must stand at painted 'A' left edge (\(wantStart), \(pathY)), got \(c0)")
    midS.setInsertion(4, extend: false)
    let c4 = try #require(midTool.caretPos(midCtx))
    #expect(abs(c4.0 - wantEnd) < 1e-3, "middle caret(4) must stand at painted 'D' right edge (\(wantEnd)), got \(c4)")

    // Selection highlight for all 4 chars covers [wantStart, wantEnd] around painted ink.
    midS.setInsertion(0, extend: false)
    midS.setInsertion(4, extend: true)
    let selBox = try #require(try drawnBox(midTool, midCtx, isHighlight))
    #expect(abs(Double(selBox.minX) - wantStart) <= 2.5 && abs(Double(selBox.maxX) - wantEnd) <= 2.5,
            "middle selection must span [\(wantStart), \(wantEnd)], got \(selBox)")

    // Typing after clicking left edge inserts before 'A'.
    midS.setInsertion(0, extend: false)
    _ = midTool.onKeyEvent(midCtx, "!", KeyMods())
    if case .textPath(let afterMid) = midModel.document.getElement([0, 0]) {
        #expect(afterMid.content == "!ABCD")
    }

    // 2. End-anchored at 50%: caret(0) at midPtX - totalAdv, caret(4) at midPtX.
    let endSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" text-anchor="end" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60" startOffset="50%">ABCD</textPath></text></g></svg>"#
    let endDoc = svgToDocument(endSvg)
    let endModel = Model(document: endDoc), endCtx = context(endModel)
    let endTool = TypeOnPathTool()
    click(endTool, endCtx, (midPtX - 1.0, pathY))
    let endS = try #require(endTool.currentSession)
    endS.setInsertion(0, extend: false)
    let ec0 = try #require(endTool.caretPos(endCtx))
    #expect(abs(ec0.0 - (midPtX - totalAdv)) < 1e-3, "end caret(0)=\(ec0.0), want \(midPtX - totalAdv)")
    endS.setInsertion(4, extend: false)
    let ec4 = try #require(endTool.caretPos(endCtx))
    #expect(abs(ec4.0 - midPtX) < 1e-3, "end caret(4)=\(ec4.0), want \(midPtX)")

    // 3. Centred at 0%: starts before the path (startArc < 0), so 'A' & 'B' are clipped
    //    and painted 'C' starts at pathStartX; caret(2) and click on 'C' must sit there.
    let negSvg = #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 200" width="400" height="200"><g><text font-family="Courier New" font-size="40" text-anchor="middle" fill="rgb(0,0,0)" stroke="none"><textPath path="M20,60 L380,60" startOffset="0%">ABCD</textPath></text></g></svg>"#
    let negDoc = svgToDocument(negSvg)
    let negElem = negDoc.getElement([0, 0])
    guard case .textPath(let negTp) = negElem else { Issue.record("no neg textPath"); return }
    let pathStartX = pathPointAtOffset(negTp.d, t: 0.0).0
    let negInk = try #require(try pictureBox({ drawElement($0, negElem) }, isBlackInk))
    #expect(Double(negInk.minX) >= pathStartX - 2.0 && Double(negInk.maxX) <= pathStartX + totalAdv / 2.0 + 3.0,
            "painted 'CD' must start at x=\(pathStartX) and span half advance, got \(negInk)")
    let negModel = Model(document: negDoc), negCtx = context(negModel)
    let negTool = TypeOnPathTool()
    click(negTool, negCtx, (pathStartX + 1.0, pathY))
    let negS = try #require(negTool.currentSession)
    #expect(negS.insertion == 2, "click on painted 'C' at x=\(pathStartX + 1.0) must land at cursor 2, got \(negS.insertion)")
    let nc2 = try #require(negTool.caretPos(negCtx))
    #expect(abs(nc2.0 - pathStartX) < 1e-3, "middle startOffset=0% caret(2) must stand at x=\(pathStartX), got \(nc2.0)")
    // All four are selected, and only the two that are drawn are lit.
    negS.setInsertion(0, extend: false)
    negS.setInsertion(4, extend: true)
    let lit = try #require(try drawnBox(negTool, negCtx, isHighlight))
    #expect(abs(Double(lit.minX) - pathStartX) <= 2.5, "the light begins with the path, got \(lit)")
    negS.setInsertion(2, extend: false)
    _ = negTool.onKeyEvent(negCtx, "!", KeyMods())
    if case .textPath(let afterNeg) = negModel.document.getElement([0, 0]) {
        #expect(afterNeg.content == "AB!CD")
    }
}
