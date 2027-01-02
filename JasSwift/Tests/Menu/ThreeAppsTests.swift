import AppKit
import SwiftUI
import Testing
@testable import JasLib

// The Mac's part of the check that keeps the three apps together
// (`docs/THREE_APPS.md`): every menu command, shortcut, panel and
// dialog of the shared file is used on the start drawing with its round shape
// selected, and something that a person sees, or is asked, must change. What
// does not change must have a row in `known_gaps.json`.

private let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
    .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
private let start = fixtures.appendingPathComponent("three_apps/start.svg")
private let before = fixtures.appendingPathComponent("three_apps/before.json")
private let knownGaps = fixtures.appendingPathComponent("three_apps/known_gaps.json")

/// The start drawing, as File > Open makes it.
private func opened() throws -> Model {
    guard case .document(let document) = openSvgOrRefuse(try String(contentsOf: start, encoding: .utf8), filename: "start.svg") else {
        throw CocoaError(.fileReadCorruptFile)
    }
    return Model(document: document, filename: "/art/start.svg")
}

/// A command of the shared file's menus.
private struct Command { let id: String, action: String, params: [String: Any], enabledWhen: String? }

private func commands(_ items: [Any]) -> [Command] {
    items.compactMap { $0 as? [String: Any] }.flatMap { item -> [Command] in
        let own = (item["id"] as? String).flatMap { id in
            (item["action"] as? String).map { [Command(id: id, action: $0, params: item["params"] as? [String: Any] ?? [:], enabledWhen: item["enabled_when"] as? String)] }
        } ?? []
        return own + commands(item["items"] as? [Any] ?? [])
    }
}

@MainActor private final class App {
    let model: Model
    let workspace = WorkspaceState()
    let commands: [Command]
    private let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
    private let view = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
    private let pasteboard = NSPasteboard.withUniqueName()
    private var asked: [String] = []
    private let config = AppConfig.load()

    init(_ commands: [Command]) throws {
        self.commands = commands
        model = try opened()
        workspace.resetToDefault()
        workspace.addCanvas(model)
        window.isReleasedWhenClosed = false
        window.contentView?.addSubview(view)
        view.controller = Controller(model: model)
        view.currentTool = .selection
        window.makeFirstResponder(view)
        // Its middle is at 150 pt, which the file states as 200 px.
        Controller(model: model).selectRect(x: 145, y: 145, width: 10, height: 10)
        #expect(model.document.selection.count == 1, "the round shape is selected")
    }

    /// What was saved in the test's own settings goes too.
    func close() {
        window.contentView = nil
        workspace.resetToDefault()
        UserDefaults.standard.removeObject(forKey: WorkspaceLayout.storageKeyFor("Mine"))
        config.save()
    }

    private var line: MenuLine {
        MenuLine(model: model, workspace: workspace, addCanvas: { self.workspace.addCanvas($0) },
                 openDialog: { id, params in
                     if let open = DialogWidgetActions.openFromHost(id, params: params, model: self.model) { self.asked.append(open.id) }
                 },
                 own: { self.asked.append("\($0)") }, pasteboard: pasteboard)
    }

    /// A press on a line of the menu, which takes one that is there and not grey.
    func press(_ id: String) {
        guard let c = commands.first(where: { $0.id == id }) else { return }
        // The submenus' own lines are the Mac's; the others come from the shared file.
        let lines = menuBarModel().flatMap(\.entries)
        let shown = ["save_workspace_as", "reset_workspace", "revert_workspace"].contains(c.action) || lines.contains {
            if case .action(_, let action, let params, _, _, _) = $0 {
                return action == c.action && NSDictionary(dictionary: params) == NSDictionary(dictionary: c.params)
            }
            return false
        }
        let now = buildMenuContext(model: model, tabCount: workspace.canvases.count, hasSelection: nil, canUndo: nil, canRedo: nil, workspace: workspace)
        guard shown, c.enabledWhen.map({ evaluate($0, context: now).toBool() }) ?? true else { return }
        line.run(c.action, params: c.params)
    }

    /// A chord: a menu line's own, else the canvas's.
    func type(_ chord: String) throws {
        let want = try #require(parseShortcutChord(chord))
        for case .action(_, let action, let params, let shortcut, _, _) in menuBarModel().flatMap(\.entries)
        where parseShortcut(shortcut) != nil && parseShortcutChord(shortcut) == want {
            if let c = commands.first(where: { $0.action == action && NSDictionary(dictionary: $0.params) == NSDictionary(dictionary: params) }) { press(c.id) }
            return
        }
        let named: [String: (String, UInt16)] = [
            "Delete": ("\u{F728}", 117), "Backspace": ("\u{7F}", 51), "ArrowLeft": ("\u{F702}", 123), "ArrowRight": ("\u{F703}", 124),
            "ArrowDown": ("\u{F701}", 125), "ArrowUp": ("\u{F700}", 126)]
        let (chars, code) = named[want.key] ?? (want.shift ? want.key : want.key.lowercased(), 0)
        var mods: NSEvent.ModifierFlags = []
        if want.ctrl { mods.insert(.command) }
        if want.shift { mods.insert(.shift) }
        if want.alt { mods.insert(.option) }
        let event = try #require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: mods, timestamp: 0, windowNumber: 0,
                                                  context: nil, characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code))
        view.keyDown(with: event)
        // The app hands a tool that a key asks for back to the canvas.
        if let id = model.toolRequest?.id, let tool = Tool.allCases.first(where: { yamlToolString($0) == id }) {
            view.currentTool = tool
            model.toolRequest = nil
        }
    }

    func use(_ entry: String) throws {
        if entry == "save workspace" {
            press("menu_ws_save_as")
            workspace.saveLayoutAs("Mine")
        } else if entry.hasPrefix("menu_") { press(entry) } else { try type(entry) }
    }

    func sight() -> [String] {
        [documentToTestJson(model.document), documentToSvg(model.document), workspaceToTestJson(workspace.workspaceLayout),
         "\(model.zoomLevel) \(model.viewOffsetX) \(model.viewOffsetY)", "\(view.currentTool)", "\(workspace.canvases.count)",
         "\(model.fillOnTop) \(String(describing: model.defaultFill)) \(String(describing: model.defaultStroke))",
         "\(workspace.appConfig.activeLayout)", pasteboard.string(forType: .string) ?? "", asked.joined(separator: "\n")]
    }
}

/// How many colours a piece of SwiftUI shows in a window of its own.
@MainActor private func drawn(_ view: some View) -> Int {
    let host = NSHostingView(rootView: view)
    host.frame = NSRect(x: 0, y: 0, width: 900, height: 900)
    let window = NSWindow(contentRect: host.frame, styleMask: [.borderless], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    host.layoutSubtreeIfNeeded()
    RunLoop.main.run(until: Date().addingTimeInterval(0.02))
    defer { window.contentView = nil }
    guard let picture = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { return 0 }
    host.cacheDisplay(in: host.bounds, to: picture)
    var colors = Set<NSColor>()
    for y in stride(from: 0, to: picture.pixelsHigh, by: 4) {
        for x in stride(from: 0, to: picture.pixelsWide, by: 4) { if let c = picture.colorAt(x: x, y: y) { colors.insert(c) } }
    }
    return colors.count
}

/// What the Mac app lacks of a shared file's entries: `kind id`.
@MainActor private func lacks(_ shared: [String: Any]) throws -> [String] {
    let first = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: before)) as? [String: [String]])
    let all = commands((shared["menubar"] as? [[String: Any]] ?? []).flatMap { $0["items"] as? [Any] ?? [] })
    var lacks: [String] = []
    func check(_ kind: String, _ entry: String, like same: String) throws {
        let app = try App(all)
        defer { app.close() }
        for entry in first[same] ?? [] { try app.use(entry) }
        let a = app.sight()
        try app.use(entry)
        if a == app.sight() { lacks.append("\(kind) \(entry)") }
    }
    for c in all { try check("menu", c.id, like: c.id) }
    for s in shared["shortcuts"] as? [[String: Any]] ?? [] {
        let key = try #require(s["key"] as? String)
        try check("key", key, like: all.first { $0.action == s["action"] as? String }?.id ?? key)
    }
    let ws = try #require(WorkspaceData.load())
    let theme = resolveAppearance("dark_gray")
    for id in (shared["panels"] as? [String: Any] ?? [:]).keys.sorted() {
        let app = try App(all)
        defer { app.close() }
        let content = ws.panel(id)?["content"] as? [String: Any]
        let colors = content.map {
            drawn(YamlPanelBodyView(contentSpec: $0, context: buildPanelBodyContext(ws: ws, model: app.model, contentId: id, opacityPanel: OpacityPanelState()),
                                    model: app.model, panelId: id, theme: theme).frame(width: 240))
        } ?? 0
        if colors < 3 { lacks.append("panel \(id)") }
    }
    for id in (shared["dialogs"] as? [String: Any] ?? [:]).keys.sorted() {
        let app = try App(all)
        defer { app.close() }
        let open = DialogWidgetActions.openFromHost(id, params: [:], model: app.model)
        let colors = drawn(YamlDialogOverlay(dialogState: .constant(open), theme: theme, model: app.model))
        if open?.id != id || colors < 3 { lacks.append("dialog \(id)") }
    }
    return lacks
}

@MainActor @Suite(.serialized) struct ThreeAppsTests {
    @Test func theMacHasEveryEntryOfTheSharedFile() throws {
        let found = Set(try lacks(try #require(WorkspaceData.load()).data))
        let gaps = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: knownGaps)) as? [[String: String]])
        let known = Set(gaps.filter { $0["app"] == "mac" }.map { "\($0["kind"]!) \($0["id"]!)" })
        #expect(found.subtracting(known).sorted() == [], "the Mac lacks these, and known_gaps.json has no row for them")
        #expect(known.subtracting(found).sorted() == [], "these rows' gaps are closed")
    }

    /// An entry of each kind that the app knows nothing of is told.
    @Test func aPlantedGapIsTold() throws {
        let told = try lacks([
            "menubar": [["items": [["id": "menu_planted", "action": "planted"]]]],
            "shortcuts": [["key": "Ctrl+Alt+J", "action": "planted"]],
            "panels": ["planted_panel_content": [:] as [String: Any]], "dialogs": ["planted": [:] as [String: Any]]])
        #expect(told == ["menu menu_planted", "key Ctrl+Alt+J", "panel planted_panel_content", "dialog planted"])
    }
}
