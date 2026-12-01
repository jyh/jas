import Foundation
import Testing
@testable import JasLib

// Row 364 (a): a click on a `FillStrokeWidget` square (the toolbar's, and the
// Color, Swatches and Gradient panels', all drawn natively on the Mac) is the
// template's `fill_swatch` / `stroke_swatch` click, `set: { fill_on_top: ... }`:
// a STORE write, which the `apply_fill_on_top` hook mirrors into the model.
// A widget click reads `state.*` from the store (`WidgetEvent.runBehaviors`,
// as the reference's `widget_event._run_behaviors` does), so a square that
// moved only `model.fillOnTop` left every later click reading the old side:
// the Color panel's None cleared the FILL with the stroke on top.

private let white = Fill(color: Color(r: 1, g: 1, b: 1))
private let blackStroke = Stroke(color: Color(r: 0, g: 0, b: 0))

private func selectedRect(fill: Fill?, stroke: Stroke?) -> Model {
    Model(document: Document(
        layers: [Layer(children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: fill, stroke: stroke))])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0])]))
}

@Test func aSquareClickMovesTheStoresFillOnTopAndTheModels() {
    let model = selectedRect(fill: white, stroke: blackStroke)
    fillStrokeSquareClick(isFill: false, model: model)
    #expect(model.stateStore.get("fill_on_top") as? Bool == false, "the stroke square writes the store, as the template's set: does")
    #expect(model.fillOnTop == false, "and the model")
    fillStrokeSquareClick(isFill: true, model: model)
    #expect(model.stateStore.get("fill_on_top") as? Bool == true, "the fill square writes it back")
    #expect(model.fillOnTop == true)
}

/// After the stroke square, the Color panel's None (`cp_none_btn`, through
/// the panel's own click route) clears the STROKE, not the fill.
@Test func afterTheStrokeSquareThePanelsNoneClearsTheStroke() throws {
    let ws = try #require(WorkspaceData.load(), "the workspace bundle loads")
    let panelId = "color_panel_content"
    let panel = try #require(ws.panel(panelId), "the Color panel")
    let widget = try #require(WidgetEvent.findWidget(in: panel["content"], id: "cp_none_btn"), "cp_none_btn")
    let model = selectedRect(fill: white, stroke: blackStroke)
    fillStrokeSquareClick(isFill: false, model: model)
    let route = PanelWidgetEvents(model: model, panelId: panelId, scope: buildPanelBodyContext(
        ws: ws, model: model, contentId: panelId, opacityPanel: OpacityPanelState()))
    _ = route.click(widget)
    let el = try #require(model.document.layers.first?.children.first, "the rect")
    #expect(el.stroke == nil, "None with the stroke on top clears the stroke (got \(String(describing: el.stroke)))")
    #expect(el.fill == white, "and leaves the fill (got \(String(describing: el.fill)))")
}
