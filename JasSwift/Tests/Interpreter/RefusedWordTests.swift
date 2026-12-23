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
    let box = try HexBox()
    defer { box.close() }
    func enter(_ word: String) throws -> String {
        try box.click()
        try box.type(word)
        #expect(box.field.stringValue == word, "\(word): what is typed stays while it is typed")
        try box.enter()
        return box.field.stringValue
    }
    #expect(try enter("\u{65E5}\u{672C}") == "0000ff", "a refused word leaves the box")
    #expect(box.fill == "0000ff")
    #expect(try enter("12AB34") == "12ab34", "the control: a colour is taken, and shown as the panel spells it")
    #expect(box.fill == "12ab34")
    #expect(try enter("+1+1+1") == "12ab34", "and refused again after it")
}

/// Row 696: the colour changes from elsewhere while a word is half typed. The word
/// is the person's and stays; Enter refuses it, and the box shows the new colour.
@MainActor
@Test func aHalfTypedWordStaysWhenTheColourChangesFromElsewhere() throws {
    let box = try HexBox()
    defer { box.close() }
    try box.click()
    try box.type("12a")
    box.paint(0, 1, 0)
    #expect(box.fill == "00ff00" && box.field.stringValue == "12a", "\(box.field.stringValue)")
    #expect(try box.shows() == "12a")
    try box.enter()
    #expect(box.fill == "00ff00" && box.field.stringValue == "00ff00", "\(box.field.stringValue)")
}

/// Row 720: and a colour typed meanwhile is entered, shown, and stays when the box is left.
@MainActor
@Test func aColourTypedWhileTheColourChangedIsTheOneThatStays() throws {
    let box = try HexBox()
    defer { box.close() }
    try box.click()
    try box.type("12ab34")
    box.paint(0, 1, 0)
    #expect(box.fill == "00ff00" && box.field.stringValue == "12ab34", "fixture: \(box.field.stringValue)")
    try box.enter()
    #expect(box.fill == "12ab34" && box.field.stringValue == "12ab34", "\(box.field.stringValue)")
    try box.leave()
    #expect(box.fill == "12ab34" && box.field.stringValue == "12ab34", "left: \(box.fill ?? "none") \(box.field.stringValue)")
    #expect(box.model.recentColors.first?.lowercased().hasSuffix("12ab34") == true, "\(box.model.recentColors)")
}
