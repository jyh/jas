import AppKit
import Testing
@testable import JasLib

// Bug 5: after a click on a row of the Artboards panel the keys are the
// panel's. Mirrors the Rust `a_panels_key_is_not_the_drawings_too` and
// `delete_in_the_artboards_panel_deletes_the_marked_artboards`.

private let panel = "artboards_panel_content"

private func twoArtboards() -> Model {
    let model = Model(document: Document.newEmptyDocument())
    if let ws = WorkspaceData.load() {
        for pid in (ws.panels() ?? [:]).keys.sorted() {
            model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid))
        }
    }
    LayersPanel.dispatchYamlAction("new_artboard", model: model)
    return model
}

private func ids(_ m: Model) -> [String] { m.document.artboards.map(\.id) }

@Test func deleteOnAMarkedArtboardDeletesItAndTheLastOneStays() {
    let model = twoArtboards()
    let two = ids(model)
    #expect(two.count == 2)
    #expect(PanelKeys.take(KeyChord(key: "A", ctrl: true), contentId: panel, model: model))
    #expect(artboardsPanelSelection(model: model) == two)
    #expect(PanelKeys.take(KeyChord(key: "Delete"), contentId: panel, model: model), "the panel's, though not enabled")
    #expect(ids(model) == two, "one artboard has to stay")
    model.stateStore.setPanel(panel, "artboards_panel_selection", [two[1]])
    #expect(PanelKeys.take(KeyChord(key: "Backspace"), contentId: panel, model: model))
    #expect(ids(model) == [two[0]])
}

@Test func whatComesBeforeThePanelKeepsItsKeys() {
    let model = twoArtboards()
    let two = ids(model)
    model.stateStore.setPanel(panel, "artboards_panel_selection", [two[1]])
    for other in ["V", "Escape", "ArrowLeft"] {
        #expect(!PanelKeys.take(KeyChord(key: other), contentId: panel, model: model), "\(other)")
    }
    model.stateStore.setPanel(panel, "renaming_artboard", two[1])
    #expect(!PanelKeys.take(KeyChord(key: "Delete"), contentId: panel, model: model), "the name's")
    model.stateStore.setPanel(panel, "renaming_artboard", NSNull())
    model.stateStore.initDialog("artboard_options", defaults: [:])
    #expect(!PanelKeys.take(KeyChord(key: "Delete"), contentId: panel, model: model), "the dialog's")
    #expect(ids(model) == two)
}

@Test func theArtboardsPanelHasItsKeysFromItsRows() {
    #expect(PanelKeys.bindsAsAWhole(panel))
    #expect(!PanelKeys.bindsAsAWhole("layers_panel_content"), "its tree has them")
    #expect(!PanelKeys.bindsAsAWhole("color_panel_content"))
    let rows = [(y: 0, h: 24), (y: 24, h: 24)]
    #expect(PanelKeys.onRow(CGPoint(x: 5, y: 30), rows: rows))
    #expect(!PanelKeys.onRow(CGPoint(x: 5, y: 48), rows: rows), "the buttons below")
    #expect(!PanelKeys.onRow(nil, rows: rows), "the pointer is not in the panel")
    #expect(PanelKeys.chord(characters: "\u{7F}", flags: []) == KeyChord(key: "Backspace"))
    #expect(PanelKeys.chord(characters: "\u{F728}", flags: []) == KeyChord(key: "Delete"))
    #expect(PanelKeys.chord(characters: "\u{7F}", flags: [.control]) == nil)
    let up = String(Character(UnicodeScalar(NSUpArrowFunctionKey)!))
    #expect(PanelKeys.chord(characters: up, flags: [.option]) == KeyChord(key: "ArrowUp", alt: true))
}
