import AppKit
import Foundation
import SwiftUI
import Testing
@testable import JasLib

// Row 692: a word that is no value, typed in a text box and committed. The spec refuses it
// (color.yaml, `cp_hex`: "Non-hex characters are rejected"; WIDGET_EVENTS.md: "A refused
// commit writes nothing"), so the value stays, and the box shows the value again.

private let hexPanel = "color_panel_content"

@MainActor
private func blueRect() -> Model {
    let model = Model(document: Document(layers: [Layer(name: "L", children: [
        .rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: Color(r: 0, g: 0, b: 1))))])],
        selectedLayer: 0, selection: [ElementSelection.all([0, 0])]))
    model.fillOnTop = true
    model.stateStore.initPanel(hexPanel, defaults: WorkspaceData.load()!.panelStateDefaults(hexPanel))
    return model
}

@MainActor
private func fillHex(_ model: Model) -> String? { model.document.getElement([0, 0]).fill?.color.toHex() }

@MainActor
@Test func aWordThatNamesNoColourChangesNothingInTheHexBox() {
    let model = blueRect()
    for word in ["\u{65E5}\u{672C}", "#\u{65E5}\u{672C}", "+1+1+1", "+12ab3", "f00", "12zz34", "", "#"] {
        commitPanelWidgetValue(model: model, panelId: hexPanel, key: "hex", value: word)
        #expect(fillHex(model) == "0000ff", "\(word)")
        #expect(model.recentColors.isEmpty, "\(word) is a recent colour")
        #expect(model.stateStore.getPanel(hexPanel, "hex") as? String != word, "\(word) is in the panel's state")
    }
    commitPanelWidgetValue(model: model, panelId: hexPanel, key: "hex", value: " #12AB34 ")
    #expect(fillHex(model) == "12ab34", "the control: a colour is taken")
    model.stateStore.setPanel(hexPanel, "mode", "web_safe_rgb")
    commitPanelWidgetValue(model: model, panelId: hexPanel, key: "hex", value: "12ab34")
    #expect(fillHex(model) == "009933", "Web Safe RGB snaps it")
}

/// The real box, typed in: `YamlPanelBodyView`'s own text field, its field editor, Enter.
@MainActor
@Test func aRefusedWordLeavesTheHexBox() throws {
    let model = blueRect()
    let ws = try #require(WorkspaceData.load())
    let content = try #require(ws.panel(hexPanel)?["content"] as? [String: Any])
    struct Live: View {
        @ObservedObject var model: Model
        let ws: WorkspaceData, content: [String: Any]
        var body: some View {
            YamlPanelBodyView(contentSpec: content,
                              context: buildPanelBodyContext(ws: ws, model: model, contentId: hexPanel,
                                                             opacityPanel: OpacityPanelState()),
                              model: model, panelId: hexPanel, theme: resolveAppearance("dark_gray"))
                .frame(width: 240)
        }
    }
    let host = NSHostingView(rootView: Live(model: model, ws: ws, content: content))
    host.frame = NSRect(x: 0, y: 0, width: 240, height: 700)
    let window = NSWindow(contentRect: host.frame, styleMask: [.titled], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.contentView = host
    defer { window.contentView = nil }
    func settle() { host.layoutSubtreeIfNeeded(); RunLoop.main.run(until: Date().addingTimeInterval(0.05)); host.layoutSubtreeIfNeeded() }
    settle()
    func box(_ v: NSView) -> NSTextField? {
        if let f = v as? NSTextField, f.isEditable, f.placeholderString == "000000" { return f }
        return v.subviews.lazy.compactMap(box).first
    }
    #expect(try #require(box(host)).stringValue == "0000ff", "fixture: the box shows the colour")

    func type(_ word: String) throws -> String {
        let field = try #require(box(host))
        #expect(window.makeFirstResponder(field), "the box takes the caret")
        let editor = try #require(field.currentEditor() as? NSTextView)
        editor.insertText(word, replacementRange: NSRange(location: 0, length: (editor.string as NSString).length))
        settle()
        #expect(try #require(box(host)).stringValue == word, "\(word): what is typed stays while it is typed")
        editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        settle()
        return try #require(box(host)).stringValue
    }
    #expect(try type("\u{65E5}\u{672C}") == "0000ff", "a refused word leaves the box")
    #expect(fillHex(model) == "0000ff")
    #expect(try type("12AB34") == "12ab34", "the control: a colour is taken, and shown as the panel spells it")
    #expect(fillHex(model) == "12ab34")
    #expect(try type("+1+1+1") == "12ab34", "and refused again after it")
}

/// Row 692: Color Picker, Swatch Options, and Document Setup hex boxes use the shared `typed_hex` rule.
@MainActor
@Test func dialogHexBoxesUseTypedHex() throws {
    let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures").appendingPathComponent("algorithms/typed_hex.json"))
    let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let vectors = try #require(json["vectors"] as? [[String: Any]])
    #expect(vectors.count >= 22)

    let ws = try #require(WorkspaceData.load())
    let dialogs = ws.dialogs

    // Expression builtin `typed_hex(text, web_safe)` matches every vector.
    for v in vectors {
        let text = try #require(v["text"] as? String)
        let plain = evaluate("typed_hex(t, false)", context: ["t": text]).toAny() as? String
        let wsVal = evaluate("typed_hex(t, true)", context: ["t": text]).toAny() as? String
        #expect(plain == (v["typed"] as? String), "expr typed_hex(\(text), false)")
        #expect(wsVal == (v["web_safe"] as? String), "expr typed_hex(\(text), true)")
    }

    func openDlg(_ id: String, params: [String: Any] = [:], ctx: [String: Any] = [:]) -> StateStore {
        let store = StateStore()
        runEffects([["open_dialog": ["id": id, "params": params]]], ctx: ctx, store: store, dialogs: dialogs)
        return store
    }

    // 1. Color Picker: web_only false and true
    for (webOnly, key) in [(false, "typed"), (true, "web_safe")] {
        let store = openDlg("color_picker", params: ["target": "'fill'", "color": "'#0000ff'"])
        DialogWidgetActions.write("web_only", webOnly, store: store)
        var cur = "#0000ff"
        for v in vectors {
            let text = try #require(v["text"] as? String)
            DialogWidgetActions.write("hex", text, store: store)
            if let want = v[key] as? String { cur = want }
            #expect(store.getDialog("color") as? String == cur, "color_picker web_only=\(webOnly) text=\(text)")
            #expect(store.getDialog("hex") as? String == String(cur.dropFirst()), "color_picker hex web_only=\(webOnly) text=\(text)")
        }
    }

    // 2. Swatch Options: rgb and web_safe_rgb (so_hex uses typed_hex(v, false),
    // matching dialog_actions/panel_menu_actions.json::swatch_options_ok_edits_the_selected_swatch)
    for mode in ["rgb", "web_safe_rgb"] {
        let store = openDlg("swatch_options", params: [
            "mode": "'edit'", "color": "'#0000ff'", "color_mode": "'\(mode)'", "swatch_name": "'Blue'",
        ])
        var cur = "#0000ff"
        for v in vectors {
            let text = try #require(v["text"] as? String)
            DialogWidgetActions.write("hex", text, store: store)
            if let want = v["typed"] as? String { cur = want }
            #expect(store.getDialog("color") as? String == cur, "swatch_options mode=\(mode) text=\(text)")
            #expect(store.getDialog("hex") as? String == String(cur.dropFirst()), "swatch_options hex mode=\(mode) text=\(text)")
        }
    }

    // 3. Document Setup: grid_color and paper_color
    let dsCtx: [String: Any] = [
        "active_document": [
            "document_setup": [
                "bleed_top": 0.0, "bleed_right": 0.0, "bleed_bottom": 0.0, "bleed_left": 0.0,
                "bleed_uniform": true, "show_images_outline": false, "highlight_substituted_glyphs": false,
                "grid_size": 72.0, "grid_color": "#cccccc", "paper_color": "#ffffff",
                "simulate_colored_paper": false, "transparency_flattener_preset": "medium_resolution",
                "discard_white_overprint": false,
            ]
        ]
    ]
    let dsStore = openDlg("document_setup", ctx: dsCtx)
    for (field, start) in [("grid_color", "#cccccc"), ("paper_color", "#ffffff")] {
        #expect(dsStore.getDialog(field) as? String == start)
        var cur = start
        for v in vectors {
            let text = try #require(v["text"] as? String)
            DialogWidgetActions.write(field, text, store: dsStore)
            if let want = v["typed"] as? String { cur = want }
            #expect(dsStore.getDialog(field) as? String == cur, "document_setup \(field) text=\(text)")
        }
    }
}

/// Row 692: Undo after committing a typed hex color in the Mac Color panel restores
/// the exact prior color (even in HSB / Grayscale modes where channel round-tripping
/// would otherwise alter `#123456` before the undo snapshot).
@MainActor
@Test func undoAfterTypedHexRestoresExactOldColor() throws {
    let orig = try #require(Color.fromHex("#123456"))
    for mode in ["hsb", "grayscale", "rgb", "cmyk", "web_safe_rgb"] {
        let model = Model(document: Document(layers: [Layer(name: "L", children: [
            .rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: Fill(color: orig)))])],
            selectedLayer: 0, selection: [ElementSelection.all([0, 0])]))
        model.fillOnTop = true
        model.stateStore.initPanel(hexPanel, defaults: WorkspaceData.load()!.panelStateDefaults(hexPanel))
        model.stateStore.setPanel(hexPanel, "mode", mode)
        commitPanelWidgetValue(model: model, panelId: hexPanel, key: "hex", value: "ff0000")
        #expect(fillHex(model) == "ff0000", "mode=\(mode): typed hex applied")
        model.undo()
        #expect(fillHex(model) == "123456", "mode=\(mode): undo restores exact old color #123456")
    }
}
