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
