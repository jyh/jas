import AppKit
import Testing
@testable import JasLib

// The Artboard tool's double click on an artboard's name opens a field over it
// (TOOLS.md, "The Artboard tool"); Convert to Artboards and the panel menu's tick
// for the tool are here too.

private let panel = "artboards_panel_content"

private func oneArtboard() throws -> (Model, String) {
    let m = Model(document: Document(layers: Model().document.layers,
                                     artboards: [Artboard.defaultWithId("a").with(name: "Artboard 1")]))
    m.stateStore.initPanel(panel, defaults: try #require(WorkspaceData.load()).panelStateDefaults(panel))
    return (m, try #require(m.document.artboards.first).id)
}

private func canvas(_ m: Model) -> CanvasNSView {
    let v = CanvasNSView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
    v.controller = Controller(model: m)
    v.document = m.document
    return v
}

private func field(_ v: CanvasNSView) -> ArtboardNameField? { v.subviews.compactMap { $0 as? ArtboardNameField }.first }

@MainActor @Test func theFieldLiesOverTheNameAndTakesTheNewOne() throws {
    let (m, id) = try oneArtboard()
    let v = canvas(m)
    v.syncArtboardNameField()
    #expect(field(v) == nil, "the control: no name is being changed")
    m.stateStore.setPanel(panel, "renaming_on_canvas", id)
    v.syncArtboardNameField()
    let f = try #require(field(v))
    #expect(f.stringValue == "Artboard 1")
    let place = artboardNameFieldPlace(0, m.document.artboards[0], zoom: m.zoomLevel, offsetX: m.viewOffsetX, offsetY: m.viewOffsetY)
    #expect(f.frame.maxY == place.bottom && f.frame.minX == place.left - 4)
    f.leave(" Cover ")
    #expect(m.document.artboards[0].name == "Cover")
    #expect(field(v) == nil, "and the field is gone")
    f.leave("Other")
    #expect(m.document.artboards[0].name == "Cover", "it is left only once")
    m.undo()
    #expect(m.document.artboards[0].name == "Artboard 1")
    #expect(!m.canUndo)
}

@MainActor @Test func escapeAndAnEmptyFieldLeaveTheName() throws {
    for text in [nil, "  "] as [String?] {
        let (m, id) = try oneArtboard()
        let v = canvas(m)
        m.stateStore.setPanel(panel, "renaming_on_canvas", id)
        v.syncArtboardNameField()
        try #require(field(v)).leave(text)
        #expect(m.document.artboards[0].name == "Artboard 1")
        #expect(field(v) == nil)
        #expect(!m.canUndo)
    }
}

@Test func theNameFieldLiesBehindTheNumber() {
    var ab = Artboard.defaultWithId("a").with(name: "A long enough name of it", x: 100, y: 50)
    let p = artboardNameFieldPlace(0, ab, zoom: 2, offsetX: 7, offsetY: 9)
    #expect(p.left == (100 + artboardNameWidth("1  ")) * 2 + 7 && p.bottom == 109 && p.size == 22)
    #expect(abs(p.width - (artboardNameWidth(ab.name) * 2 + 24)) < 1e-9)
    ab = ab.with(name: "B")
    let small = artboardNameFieldPlace(0, ab, zoom: 0.1, offsetX: 0, offsetY: 0)
    #expect(small.width == 120 && small.size == 11)
    let box = artboardNameBox(0, ab)
    #expect(box.0 == 100 && box.1 + box.3 == 50 && box.2 == artboardNameWidth("1  B"))
}

@Test func aDoubleClickOnTheNameOpensTheFieldAndOneInsideTheDialog() throws {
    let (m, id) = try oneArtboard()
    m.zoomLevel = 1
    (m.viewOffsetX, m.viewOffsetY) = (0, 0)
    let tools = try #require(WorkspaceData.load()?.data["tools"] as? [String: Any])
    let spec = try #require(tools["artboard"] as? [String: Any])
    let tool = try #require(YamlTool.fromWorkspaceTool(spec))
    let ctx = ToolContext(model: m, controller: Controller(model: m), hitTestSelection: { _ in false }, hitTestHandle: { _ in nil },
                          hitTestText: { _ in nil }, hitTestPathCurve: { _, _ in nil }, requestUpdate: {}, drawElementOverlay: { _, _, _ in })
    func open() -> String? { m.stateStore.getPanel(panel, "renaming_on_canvas") as? String }
    tool.onDoubleClick(ctx, x: 20, y: 5)
    #expect(open() == nil, "inside it opens the options")
    tool.onDoubleClick(ctx, x: 20, y: -5)
    #expect(open() == id)
    m.stateStore.setPanel(panel, "renaming_on_canvas", nil)
    tool.onDoubleClick(ctx, x: 20, y: -20)
    #expect(open() == nil, "above the name there is only canvas")
    tool.onDoubleClick(ctx, x: 20, y: 5)
    tool.onMove(ctx, x: 90, y: 90, shift: false, alt: false, dragging: false)
    #expect(m.document.artboards[0].x == 0, "no button is down: the artboard does not follow the pointer")
}

@Test func convertedElementsAreTheArtboardsSelectedInThePanel() throws {
    let path = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .appendingPathComponent("../../../test_fixtures/svg/shapes_to_convert.svg").standardizedFileURL
    let m = Model(document: svgToDocument(try String(contentsOf: path, encoding: .utf8)))
    m.stateStore.initPanel(panel, defaults: try #require(WorkspaceData.load()).panelStateDefaults(panel))
    m.stateStore.setPanel(panel, "artboards_panel_selection", ["ab1"])
    func selected() -> [String] { (m.stateStore.getPanel(panel, "artboards_panel_selection") as? [Any])?.compactMap { $0 as? String } ?? [] }
    LayersPanel.dispatchYamlAction("convert_to_artboards", model: m, artboardsPanelSelection: selected())
    #expect(selected() == ["ab1"], "nothing was selected on the canvas")
    LayersPanel.dispatchYamlAction("select_all", model: m)
    LayersPanel.dispatchYamlAction("convert_to_artboards", model: m, artboardsPanelSelection: selected())
    let ids = m.document.artboards.map(\.id)
    #expect(ids.count == 4)
    #expect(selected() == Array(ids[1...]))
    #expect(m.stateStore.getPanel(panel, "panel_selection_anchor") as? String == ids[1])
    #expect(m.stateStore.getPanel(panel, "rearrange_dirty") as? Bool == true, "the list has changed")
    m.undo()
    #expect(m.document.artboards.count == 1)
    #expect(!m.canUndo, "one step")
}

/// A layer inside a layer is passed over like any other, and hides nothing that
/// is selected inside it. Rust's `a_layer_in_a_layer_is_no_artboard`.
@Test func aLayerInALayerIsNoArtboard() {
    let rect = Element.rect(Rect(x: 10, y: 20, width: 30, height: 40))
    let inner = Element.layer(Layer(name: "In", children: [rect]))
    let doc = Document(layers: [Layer(name: "Out", children: [rect, inner])],
                       selection: [.all([0, 1]), .all([0, 1, 0])])
    #expect(convertibleToArtboards(doc).map(\.path) == [[0, 1, 0]])
}

@MainActor @Test func aFieldOfAnotherDrawingIsLeftAndItsOwnComes() throws {
    let (m, id) = try oneArtboard()
    let (n, _) = try oneArtboard()
    let v = canvas(m)
    m.stateStore.setPanel(panel, "renaming_on_canvas", id)
    n.stateStore.setPanel(panel, "renaming_on_canvas", id)
    v.syncArtboardNameField()
    try #require(field(v)).stringValue = "Mine"
    v.controller = Controller(model: n)
    v.syncArtboardNameField()
    #expect(m.document.artboards[0].name == "Mine")
    #expect(field(v)?.stringValue == "Artboard 1")
    #expect(v.subviews.filter { $0 is ArtboardNameField }.count == 1, "one field, not one more from the leaving")
    try #require(field(v)).leave("Yours")
    #expect(n.document.artboards[0].name == "Yours" && m.document.artboards[0].name == "Mine")
    #expect(field(v) == nil)
}

@Test func theArtboardsMenuSwitchesTheArtworkOfTheTool() throws {
    let (m, _) = try oneArtboard()
    func ticked() -> Bool { panelIsChecked(.artboards, cmd: "toggle_artboard_move_artwork", layout: WorkspaceLayout.defaultLayout(), model: m) }
    #expect(ticked())
    LayersPanel.dispatchYamlAction("toggle_artboard_move_artwork", model: m)
    #expect(!ticked())
    LayersPanel.dispatchYamlAction("toggle_artboard_move_artwork", model: m)
    #expect(ticked())
}
