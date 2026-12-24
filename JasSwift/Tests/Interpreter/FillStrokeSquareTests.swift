import AppKit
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

// Row 364 (b): the same store, the other two facts. `set_fill_type_solid`'s
// guard is `state.fill_color == null` ("with a shape selected this asks about
// THAT SHAPE's fill"; actions.yaml), but the store's `fill_color` was never
// told the selection: `YamlTool.syncAppState` writes the TOOL's own store. So
// the Color panel's own Color button painted nothing on a stroke-only shape.

private func clickColorPanel(_ id: String, _ model: Model) throws {
    let ws = try #require(WorkspaceData.load(), "the workspace bundle loads")
    let panelId = "color_panel_content"
    let panel = try #require(ws.panel(panelId), "the Color panel")
    let widget = try #require(WidgetEvent.findWidget(in: panel["content"], id: id), "\(id)")
    let route = PanelWidgetEvents(model: model, panelId: panelId, scope: buildPanelBodyContext(
        ws: ws, model: model, contentId: panelId, opacityPanel: OpacityPanelState()))
    _ = route.click(widget)
}

@Test func thePanelsColorOnAStrokeOnlySelectionPaintsItsFillBlack() throws {
    let model = selectedRect(fill: nil, stroke: blackStroke)
    try clickColorPanel("cp_solid_btn", model)
    let el = try #require(model.document.layers.first?.children.first, "the rect")
    #expect(el.fill?.color == Color(r: 0, g: 0, b: 0), "the guard read THIS shape's null fill (got \(String(describing: el.fill)))")
    #expect(el.stroke == blackStroke, "the stroke is untouched")
}

/// Control: a shape that HAS a fill is left as it is (the guard is false, so
/// the click is a no-op), so the arm above is the guard reading the shape, not
/// the click painting black unconditionally.
@Test func thePanelsColorOnAFilledSelectionLeavesItsFill() throws {
    let model = selectedRect(fill: white, stroke: blackStroke)
    try clickColorPanel("cp_solid_btn", model)
    let el = try #require(model.document.layers.first?.children.first, "the rect")
    #expect(el.fill == white, "a solid fill is already solid (got \(String(describing: el.fill)))")
}

/// The canvas's `x` key is the click on the other square: the store too. It
/// moved only the model, so after it a tool (the Gradient tool, whose own store
/// is told the app's) went on with the paint that was on top before.
@MainActor @Test func theXKeyMovesTheStoresFillOnTopAndTheModels() throws {
    let model = selectedRect(fill: white, stroke: blackStroke)
    let view = CanvasNSView()
    view.controller = Controller(model: model)
    let x = try #require(NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
        characters: "x", charactersIgnoringModifiers: "x", isARepeat: false, keyCode: 7))
    for onTop in [false, true] {
        view.keyDown(with: x)
        #expect(model.fillOnTop == onTop)
        #expect(model.stateStore.get("fill_on_top") as? Bool == onTop)
    }
}

// Row 783: the D key and the widget's Default button are the action
// `reset_fill_stroke` (`workspace/shortcuts.yaml`; the template's `reset_btn`).
// Each had a copy of its own that took the fill AWAY, where the action gives a
// white one, and left the Stroke panel, the app's defaults and `fill_on_top`.

/// What a reset leaves, whichever way it was asked for.
@MainActor private func checkReset(_ how: String, _ reset: (Model) throws -> Void) throws {
    let old = Fill(color: Color(r: 1, g: 0, b: 0), opacity: 0.5)
    let wide = Stroke(color: Color(r: 0, g: 0, b: 1), width: 7, linecap: .round, opacity: 0.25)
    let model = selectedRect(fill: old, stroke: wide)
    model.stateStore.initPanel("stroke_panel_content",
                               defaults: try #require(WorkspaceData.load()).panelStateDefaults("stroke_panel_content"))
    model.stateStore.setPanel("stroke_panel_content", "cap", "round")
    fillStrokeSquareClick(isFill: false, model: model)
    try reset(model)
    let painted = try #require(model.document.layers.first?.children.first, "the rect")
    #expect(painted.fill == Fill(color: .white, opacity: 0.5), "\(how): the fill (got \(String(describing: painted.fill)))")
    #expect(painted.stroke == Stroke(color: .black, width: 1, opacity: 0.25), "\(how): the stroke (got \(String(describing: painted.stroke)))")
    #expect(model.defaultFill == Fill(color: .white), "\(how): the next element's fill")
    #expect(model.defaultStroke == Stroke(color: .black), "\(how): the next element's stroke")
    #expect(model.appDefaultFill == Fill(color: .white), "\(how): the next document's fill")
    #expect(model.appDefaultStroke == Stroke(color: .black), "\(how): the next document's stroke")
    #expect(model.stateStore.getPanel("stroke_panel_content", "cap") as? String == "butt", "\(how): the panel's own cap")
    #expect(model.fillOnTop, "\(how): the fill is in front")
    model.undo()
    let back = try #require(model.document.layers.first?.children.first, "the rect")
    #expect(back.fill == old && back.stroke == wide, "\(how): one undo step")
    #expect(!model.canUndo, "\(how): and no second")
}

@MainActor @Test func theDKeyIsTheYamlReset() throws {
    for chars in ["d", "D"] {
        try checkReset("the \(chars) key") { model in
            let view = CanvasNSView()
            view.controller = Controller(model: model)
            view.keyDown(with: try #require(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: chars == "D" ? .shift : [], timestamp: 0, windowNumber: 0,
                context: nil, characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: 2)))
        }
    }
}

@MainActor @Test func theWidgetsDefaultButtonIsTheYamlReset() throws {
    try checkReset("the button") { FillStrokeWidget(model: $0, onDoubleClick: { _ in }).resetDefaults() }
}

// Row 786: Shift+X and the widget's arrow are the action `swap_fill_stroke`.
// They stamped the two DEFAULTS over the selection until then.

/// What a swap leaves, whichever way it was asked for: with a rect selected,
/// its own two colours exchanged and the defaults as they were; with nothing
/// selected, the two defaults exchanged and no edit.
@MainActor private func checkSwap(_ how: String, _ swap: (Model) throws -> Void) throws {
    let red = Color(r: 1, g: 0, b: 0), blue = Color(r: 0, g: 0, b: 1), green = Color(r: 0, g: 1, b: 0)
    let model = selectedRect(fill: Fill(color: red, opacity: 0.5),
                             stroke: Stroke(color: blue, width: 7, linecap: .round, opacity: 0.25))
    model.defaultFill = Fill(color: green, opacity: 0.75)
    model.defaultStroke = Stroke(color: .white, width: 3)
    let before = model.document.layers
    try swap(model)
    let painted = try #require(model.document.layers.first?.children.first, "the rect")
    #expect(painted.fill == Fill(color: blue, opacity: 0.5), "\(how): the fill (got \(String(describing: painted.fill)))")
    #expect(painted.stroke == Stroke(color: red, width: 7, linecap: .round, opacity: 0.25),
            "\(how): the stroke (got \(String(describing: painted.stroke)))")
    #expect(model.defaultFill == Fill(color: green, opacity: 0.75), "\(how): the next element's fill")
    #expect(model.defaultStroke == Stroke(color: .white, width: 3), "\(how): the next element's stroke")
    try swap(model)
    #expect(model.document.layers == before, "\(how): a second press gives it back")
    model.undo()
    model.undo()
    #expect(model.document.layers == before && !model.canUndo, "\(how): one undo step a press")

    var none = model.document
    none = Document(layers: none.layers, selectedLayer: none.selectedLayer, selection: [])
    model.setDocumentForTest(none)
    try swap(model)
    #expect(model.defaultFill == Fill(color: .white, opacity: 0.75), "\(how): nothing selected, the fill")
    #expect(model.defaultStroke == Stroke(color: green, width: 3), "\(how): nothing selected, the stroke")
    #expect(model.document.layers == before && !model.canUndo, "\(how): nothing selected, no edit")
}

@MainActor @Test func theShiftXKeyIsTheYamlSwap() throws {
    try checkSwap("Shift+X") { model in
        let view = CanvasNSView()
        view.controller = Controller(model: model)
        view.keyDown(with: try #require(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: .shift, timestamp: 0, windowNumber: 0,
            context: nil, characters: "X", charactersIgnoringModifiers: "X", isARepeat: false, keyCode: 7)))
    }
}

@MainActor @Test func theWidgetsArrowIsTheYamlSwap() throws {
    try checkSwap("the arrow") { FillStrokeWidget(model: $0, onDoubleClick: { _ in }).swapColors() }
}

/// A range has no arrowheads, so it wears its element's stroke without them;
/// two presses of the swap leave nothing written on it.
@Test func aTextWithAnArrowheadComesBackFromTwoSwaps() throws {
    let svg = #"<svg xmlns="http://www.w3.org/2000/svg"><text x="0" y="20" font-size="12" fill="rgb(0,0,0)" stroke="rgb(0,64,128)" stroke-width="2" xml:space="preserve"><tspan>a</tspan><tspan fill="rgb(255,0,0)">b</tspan></text></svg>"#
    guard case .text(var t) = svgToDocument(svg).getElement([0, 0]) else { Issue.record("a text"); return }
    let s = try #require(t.stroke)
    t.stroke = Stroke(color: s.color, width: s.width, startArrow: .circle, startArrowScale: 50)
    let once = swapPaint(.text(t))
    guard case .text(let o) = once, case .paint(let b)? = o.tspans.last?.stroke else { Issue.record("b has a stroke of its own"); return }
    #expect(o.stroke?.startArrow == .circle && o.stroke?.startArrowScale == 50)
    #expect(b.color.toHex() == "ff0000" && b.startArrow == Arrowhead.none && b.startArrowScale == 100)
    #expect(swapPaint(once) == .text(t))
}
