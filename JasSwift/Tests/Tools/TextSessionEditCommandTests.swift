import AppKit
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
                hitTestPathCurve: { _, _ in nil }, requestUpdate: {}, drawElementOverlay: { _, _, _ in })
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

private func readFixture(_ rel: String) throws -> [String: Any] {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwiftDir = ((testsDir as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    let root = ((jasSwiftDir as NSString).appendingPathComponent("..") as NSString).standardizingPath
    let path = "\(root)/test_fixtures/\(rel)"
    let data = try #require(FileManager.default.contents(atPath: path), "read \(path)")
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

private func corpusCases() throws -> [[String: Any]] {
    try #require(try readFixture("text_session/edit_commands.json")["cases"] as? [[String: Any]])
}

/// Every case, by both doors, on `tool` with its session opened by `open`.
private func run(_ what: String, tool: @autoclosure () -> any CanvasTool, pasteboard: (any CanvasTool, NSPasteboard) -> Void,
                 open: (any CanvasTool, ToolContext) -> Void) throws {
    let cases = try corpusCases()
    #expect(cases.count >= 9, "the corpus shrank")
    for c in cases {
        let name = try #require(c["name"] as? String)
        for door in ["key", "menu"] {
            let tool = tool(), model = Model(), ctx = context(model)
            let pb = NSPasteboard(name: NSPasteboard.Name(rawValue: "jas.tests.typing.\(UUID().uuidString)"))
            defer { pb.releaseGlobally() }
            pasteboard(tool, pb)
            open(tool, ctx)
            #expect(tool.isEditing(), "\(what): the gesture opened a session")
            func type(_ s: String) { for ch in s { _ = tool.onKeyEvent(ctx, String(ch), KeyMods()) } }
            type(try #require(c["typed"] as? String))
            for (i, st) in try #require(c["steps"] as? [[String: Any]]).enumerated() {
                let at = "\(what) \(name) by \(door), step \(i)"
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
    try run("type", tool: TypeTool(), pasteboard: { ($0 as? TypeTool)?.pasteboard = $1 }) { tool, ctx in
        tool.onPress(ctx, x: 300, y: 300, shift: false, alt: false)
        tool.onRelease(ctx, x: 300, y: 300, shift: false, alt: false)
    }
}

@Test func anEditCommandWhileTypingOnAPathIsTheSessionsByKeyAndByMenu() throws {
    try run("type_on_path", tool: TypeOnPathTool(), pasteboard: { ($0 as? TypeOnPathTool)?.pasteboard = $1 }) { tool, ctx in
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
        defer { pb.releaseGlobally() }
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
