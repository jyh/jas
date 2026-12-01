import Foundation
import Testing
@testable import JasLib

// Row 363: the toolbar's three fill mode buttons (Color, Gradient, None) are
// the `fill_stroke_widget` template's `solid_btn`, `gradient_btn` and
// `none_btn`. The template gives them their actions: `set_fill_type_solid`,
// `set_fill_type_gradient`, and `set_fill_none` / `set_stroke_none` by
// `state.fill_on_top`, each on the SELECTION (actions.yaml). The web toolbar
// renders the template, and the Mac's Color panel renders it generically; the
// Mac TOOLBAR drew native buttons that only wrote the app defaults. These arms
// press the toolbar's button (``toolbarModeClick``) and read the document.

private let white = Fill(color: Color(r: 1, g: 1, b: 1))
private let black = Color(r: 0, g: 0, b: 0)
private let blackStroke = Stroke(color: black)

/// A model with one selected rect carrying the given paint.
private func selectedRect(fill: Fill?, stroke: Stroke?) -> Model {
    Model(document: Document(
        layers: [Layer(children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: fill, stroke: stroke))])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0])]))
}

private func theRect(_ model: Model) -> Element? {
    guard let layer = model.document.layers.first, let el = layer.children.first else { return nil }
    return el
}

@Test func toolbarColorOnAStrokeOnlySelectionPaintsItsFillBlack() throws {
    let model = selectedRect(fill: nil, stroke: blackStroke)
    toolbarModeClick("solid_btn", model: model)
    let el = try #require(theRect(model), "the rect is still there")
    #expect(el.fill?.color == black, "set_fill_type_solid restores a null fill to black (got \(String(describing: el.fill)))")
    #expect(el.stroke == blackStroke, "the stroke is untouched")
}

@Test func toolbarNoneClearsTheSelectionsFill() throws {
    let model = selectedRect(fill: white, stroke: blackStroke)
    toolbarModeClick("none_btn", model: model)
    let el = try #require(theRect(model), "the rect is still there")
    #expect(el.fill == nil, "set_fill_none clears the selected rect's fill (got \(String(describing: el.fill)))")
    #expect(el.stroke == blackStroke, "the stroke is untouched")
}

@Test func toolbarNoneWithTheStrokeOnTopClearsTheSelectionsStroke() throws {
    let model = selectedRect(fill: white, stroke: blackStroke)
    model.fillOnTop = false
    toolbarModeClick("none_btn", model: model)
    let el = try #require(theRect(model), "the rect is still there")
    #expect(el.stroke == nil, "set_stroke_none clears the selected rect's stroke (got \(String(describing: el.stroke)))")
    #expect(el.fill == white, "the fill is untouched")
}

@Test func toolbarGradientPromotesTheSelectionsFill() throws {
    let model = selectedRect(fill: white, stroke: blackStroke)
    toolbarModeClick("gradient_btn", model: model)
    let el = try #require(theRect(model), "the rect is still there")
    #expect(el.fillGradient != nil, "set_fill_type_gradient promotes the selected rect's fill to a gradient")
}

/// Each of the template's three mode nodes resolves, once, with a click
/// behaviour, so no toolbar button silently does nothing for want of its node.
@Test func eachToolbarModeButtonHasItsTemplateNode() throws {
    let ws = try #require(WorkspaceData.load(), "the workspace bundle loads")
    for suffix in ["solid_btn", "gradient_btn", "none_btn"] {
        let node = try #require(fillStrokeTemplateNode(suffix, data: ws.data), "\(suffix) resolves")
        let clicks = (node["behavior"] as? [[String: Any]] ?? []).filter { ($0["event"] as? String) == "click" }
        #expect(!clicks.isEmpty, "\(suffix) declares a click")
    }
    #expect(fillStrokeTemplateNode("_btn", data: ws.data) == nil, "an ambiguous suffix resolves to nothing")
}
