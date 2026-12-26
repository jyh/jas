import Foundation
import Testing
@testable import JasLib

// Row 399: the Color panel menu's Invert and Complement act on the colour the
// panel SHOWS, which is the selection's. The action corpus
// (`test_fixtures/actions/color_actions.json`, 2026-10-11) pins that: each case
// selects the muted rectangle and expects ITS fill (or stroke) inverted or
// complemented. The corpus runs every action by its YAML, so it cannot see the
// menu's own route. The menu ran a native copy that read only the default paint
// tiers (`activeDefaultPaintColor`), so with a shape selected it changed the
// shape to a colour computed from something the panel was not showing.
//
// Each case below is the corpus's own case, read from the corpus file: the same
// setup and the same document golden. The last action goes through the panel
// menu's dispatcher instead of the YAML. Nothing expected is typed here.

private let fixturesDir: String = {
    let testsDir = (#filePath as NSString).deletingLastPathComponent
    let jasSwift = ((testsDir as NSString).deletingLastPathComponent as NSString).deletingLastPathComponent
    return ((jasSwift as NSString).appendingPathComponent("../test_fixtures") as NSString).standardizingPath
}()

private func fixture(_ rel: String) throws -> String {
    let path = (fixturesDir as NSString).appendingPathComponent(rel)
    let data = try #require(FileManager.default.contents(atPath: path), "read \(path)")
    return try #require(String(data: data, encoding: .utf8))
        .trimmingCharacters(in: .whitespacesAndNewlines)
}

/// The corpus cases whose LAST action is one of the two menu items.
private func menuCases() throws -> [[String: Any]] {
    let raw = try fixture("actions/color_actions.json")
    let all = try #require(try JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [[String: Any]])
    return all.filter {
        let last = ($0["actions"] as? [[String: Any]])?.last?["action"] as? String
        return last == "invert_active_color" || last == "complement_active_color"
    }
}

/// A default paint no corpus case's selection carries. Without it the stroke
/// case passed by coincidence: the rectangle's stroke and the default stroke
/// are both black, so inverting the wrong one gave the right answer.
private let decoy = Color.fromHex("123456")!

/// The corpus runner's setup (`runActionCase`): the parsed SVG, every panel's
/// scope from its YAML defaults, then every action but the last by its YAML.
/// Then the DOCUMENT default tier (per model, never the shared app tier) is set
/// to `decoy`, so an arm reading the default paint cannot meet the golden.
private func setUp(_ tc: [String: Any]) throws -> (Model, String) {
    let model = Model(document: svgToDocument(try fixture("svg/\(tc["setup_svg"] as! String)")))
    if let ws = WorkspaceData.load(), let panels = ws.panels() {
        for pid in panels.keys.sorted() {
            model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid))
        }
    }
    let steps = tc["actions"] as! [[String: Any]]
    for step in steps.dropLast() {
        LayersPanel.dispatchYamlAction(step["action"] as! String, model: model,
                                       params: (step["params"] as? [String: Any]) ?? [:])
    }
    model.defaultFill = Fill(color: decoy)
    model.defaultStroke = Stroke(color: decoy, width: 1.0)
    return (model, steps.last!["action"] as! String)
}

private func bare(_ hex: String?) -> String? {
    hex.map { ($0.hasPrefix("#") ? String($0.dropFirst()) : $0).lowercased() }
}

@Test func theColorMenusInvertAndComplementActOnTheSelectedColour() throws {
    let cases = try menuCases()
    // Anti-vacuity: the corpus holds two Invert cases and one Complement case.
    try #require(cases.count >= 3, "the corpus's menu cases: \(cases.count)")
    let addr = PanelAddr(group: GroupAddr(dockId: DockId(0), groupIdx: 0), panelIdx: 0)
    for tc in cases {
        let name = tc["name"] as! String
        let golden = try fixture("actions/\(tc["expected_json"] as! String)")
        let steps = (tc["actions"] as! [[String: Any]]).map { $0["action"] as! String }
        let key = steps.contains("toggle_fill_on_top") ? "stroke_color" : "fill_color"
        let want = try #require((tc["expected_panel_state"] as? [String: Any])?[key] as? String,
                                "\(name): expected_panel_state.\(key)")

        // CONTROL: this setup, finished by the YAML as the corpus runs it,
        // reaches the golden, so a red below is the menu's and not the harness's.
        let (yamlModel, last) = try setUp(tc)
        let before = documentToTestJson(yamlModel.document)
        try #require(before != golden, "CONTROL \(name): the setup alone is already the golden")
        LayersPanel.dispatchYamlAction(last, model: yamlModel)
        try #require(documentToTestJson(yamlModel.document) == golden,
                     "CONTROL \(name): the YAML route does not reach the golden in this harness")

        // THE MENU: the same setup, finished by the Color panel menu.
        let (model, _) = try setUp(tc)
        try #require(!model.recentColors.map({ bare($0) }).contains(bare(want)),
                     "CONTROL \(name): \(want) is already a recent colour")
        var layout = WorkspaceLayout.defaultLayout()
        panelDispatch(.color, cmd: last, addr: addr, layout: &layout, model: model)
        #expect(documentToTestJson(model.document) == golden,
                "\(name): the menu's \(last) left a document that is not \(tc["expected_json"] as! String)")
        // The menu commits the result as set_active_color does: it leads the
        // recent strip (actions.yaml: "committed via set_active_color, which
        // adds it to recent colors").
        #expect(bare(model.recentColors.first) == bare(want),
                "\(name): the recent strip leads with \(String(describing: model.recentColors.first)), not \(want)")
    }
}

// Complement of an achromatic colour is "a silent no-op" (actions.yaml): no
// change, nothing added to recent colors, no undo step. The YAML guards its
// write and its push on the colour changing; without that guard it would push
// the gray to the recent strip. The setup is the corpus's muted rectangle with
// only its fill made gray, and the decoy default tier is chromatic, so an arm
// that complemented the default paint would change the shape.
@Test func theColorMenusComplementOfAGraySelectionIsASilentNoOp() throws {
    let muted = try fixture("svg/rect_muted_fill.svg")
    try #require(muted.components(separatedBy: "fill=\"rgb(200,100,50)\"").count == 2,
                 "the corpus SVG carries its muted fill exactly once")
    let gray = muted.replacingOccurrences(of: "fill=\"rgb(200,100,50)\"", with: "fill=\"rgb(128,128,128)\"")
    let model = Model(document: svgToDocument(gray))
    if let ws = WorkspaceData.load(), let panels = ws.panels() {
        for pid in panels.keys.sorted() {
            model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid))
        }
    }
    LayersPanel.dispatchYamlAction("select_all", model: model)
    model.defaultFill = Fill(color: decoy)
    model.defaultStroke = Stroke(color: decoy, width: 1.0)
    let before = documentToTestJson(model.document)
    try #require(before.contains("\"r\":0.501961"), "CONTROL: the rectangle's fill is the gray")
    let recentBefore = model.recentColors
    let undoBefore = model.canUndo
    var layout = WorkspaceLayout.defaultLayout()
    let addr = PanelAddr(group: GroupAddr(dockId: DockId(0), groupIdx: 0), panelIdx: 0)
    panelDispatch(.color, cmd: "complement_active_color", addr: addr, layout: &layout, model: model)
    #expect(documentToTestJson(model.document) == before, "complementing a gray changed the document")
    #expect(model.recentColors == recentBefore,
            "complementing a gray changed the recent strip to \(model.recentColors)")
    #expect(model.canUndo == undoBefore, "complementing a gray left an undo step")
}

// MARK: - Row 623: per-range fill, Mixed summary, and Color panel over typed selection

private func makeColoredTextModel() -> Model {
    let red = Fill(color: Color.rgb(r: 1, g: 0, b: 0, a: 1))
    let t0 = Tspan(id: 0, content: "Hello ")
    let t1 = Tspan(id: 1, content: "world", fill: .paint(red))
    let text = Text(
        x: 100, y: 100, tspans: [t0, t1],
        fontFamily: "sans-serif", fontSize: 16,
        fill: Fill(color: .black), stroke: nil
    )
    let layer = Layer(name: "Layer 1", children: [.text(text)])
    let doc = Document(layers: [layer], selection: [ElementSelection.all([0, 0])])
    let model = Model(document: doc)
    if let ws = WorkspaceData.load(), let panels = ws.panels() {
        for pid in panels.keys.sorted() {
            model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid))
        }
    }
    model.fillOnTop = true
    return model
}

@Test func row623ColoredTextReportsMixedAndWholeFillClearsRanges() throws {
    let model = makeColoredTextModel()
    #expect(activeFillSummary(model) == .mixed)
    #expect(liveFillStrokeValues(model: model).fill == nil,
            "Mixed must publish nil so the panel knows the selection is Mixed")

    let blue = Color.rgb(r: 0, g: 0, b: 1, a: 1)
    ColorPanel.setActiveColor(blue, model: model)
    #expect(activeFillSummary(model) == .uniform(Fill(color: blue)))
    guard case .text(let te) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(te.fill == Fill(color: blue))
    #expect(te.tspans.count == 1)
    #expect(te.tspans[0].content == "Hello world")
    #expect(te.tspans[0].fill == nil)
}

@Test func row623ColorMenuInvertAndComplementActPerRange() throws {
    let addr = PanelAddr(group: GroupAddr(dockId: DockId(0), groupIdx: 0), panelIdx: 0)
    var layout = WorkspaceLayout.defaultLayout()

    let model = makeColoredTextModel()
    panelDispatch(.color, cmd: "invert_active_color", addr: addr, layout: &layout, model: model)
    guard case .text(let te) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(te.fill == Fill(color: .white), "black parent inverts to white")
    #expect(te.tspans.count == 2)
    #expect(te.tspans[0].fill == nil)
    #expect(te.tspans[1].fill == .paint(Fill(color: Color.rgb(r: 0, g: 1, b: 1, a: 1))),
            "red word inverts to cyan")

    let model2 = makeColoredTextModel()
    panelDispatch(.color, cmd: "complement_active_color", addr: addr, layout: &layout, model: model2)
    guard case .text(let te2) = model2.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(te2.fill == Fill(color: .black), "black parent stays black")
    #expect(te2.tspans[1].fill == .paint(Fill(color: Color.rgb(r: 0, g: 1, b: 1, a: 1))),
            "red word complements to cyan even when parent is gray")
}

@Test func row623bColorPanelOverSelectedLettersAndCaretWhileTyping() throws {
    let model = makeColoredTextModel()
    let session = TextEditSession(path: [0, 0], target: .text, content: "Hello world", insertion: 0)
    model.beginTyping(session)

    // Selection across the boundary ("lo wo" = 3..<8) -> Mixed!
    session.setInsertion(3, extend: false)
    session.setInsertion(8, extend: true)
    #expect(activeFillSummary(model) == .mixed)

    // Selection over "world" (6..<11) -> Uniform(red)!
    let red = Color.rgb(r: 1, g: 0, b: 0, a: 1)
    session.setInsertion(6, extend: false)
    session.setInsertion(11, extend: true)
    #expect(activeFillSummary(model) == .uniform(Fill(color: red)))

    // Select "llo" (2..<5) inside the black word and colour it blue.
    let blue = Color.rgb(r: 0, g: 0, b: 1, a: 1)
    session.setInsertion(2, extend: false)
    session.setInsertion(5, extend: true)
    ColorPanel.setActiveColor(blue, model: model)
    #expect(activeFillSummary(model) == .uniform(Fill(color: blue)))
    if case .text(let te) = model.document.getElement([0, 0]) {
        #expect(te.fill == Fill(color: .black), "parent fill unchanged")
        #expect(te.tspans.map(\.content) == ["He", "llo", " ", "world"])
        #expect(te.tspans[0].fill == nil)
        #expect(te.tspans[1].fill == .paint(Fill(color: blue)))
        #expect(te.tspans[2].fill == nil)
        #expect(te.tspans[3].fill == .paint(Fill(color: red)))
    } else {
        Issue.record("expected Text")
    }

    // Setting selected range to None via YAML (`set_active_color_none`) suppresses ONLY that range.
    LayersPanel.dispatchYamlAction("set_active_color_none", model: model)
    #expect(activeFillSummary(model) == .uniform(nil))
    if case .text(let te) = model.document.getElement([0, 0]) {
        #expect(te.tspans[1].fill == .noFill)
        #expect(te.tspans[3].fill == .paint(Fill(color: red)))
    }

    // Bare caret: colour pick primes pendingOverride.fill without editing existing text,
    // and typing consumes it into the new letters.
    session.setInsertion(0, extend: false)
    let green = Color.rgb(r: 0, g: 1, b: 0, a: 1)
    let beforeLayers = model.document.layers
    ColorPanel.setActiveColor(green, model: model)
    #expect(model.document.layers == beforeLayers, "bare caret must not rewrite existing text")
    #expect(activeFillSummary(model) == .uniform(Fill(color: green)))
    session.insert("X")
    if let newDoc = session.applyToDocument(model.document) {
        model.writeTyping(newDoc)
    }
    if case .text(let te) = model.document.getElement([0, 0]) {
        #expect(te.tspans[0].content == "X")
        #expect(te.tspans[0].fill == .paint(Fill(color: green)))
    }

    // Live drag (`setActiveColorLive`) updates the selected range without pushing undo;
    // releasing commits ONE undo step, and ONE Undo restores the pre-drag colour (LOW 3).
    do {
        let dragModel = makeColoredTextModel()
        let dragSession = TextEditSession(path: [0, 0], target: .text, content: "Hello world", insertion: 0)
        dragModel.beginTyping(dragSession)
        dragSession.setInsertion(0, extend: false)
        dragSession.setInsertion(5, extend: true)
        #expect(!dragModel.canUndo, "clean start has no undo")
        let yellow = Color.rgb(r: 1, g: 1, b: 0, a: 1)
        let cyanLive = Color.rgb(r: 0, g: 1, b: 1, a: 1)
        ColorPanel.setActiveColorLive(yellow, model: dragModel)
        #expect(activeFillSummary(dragModel) == .uniform(Fill(color: yellow)))
        #expect(!dragModel.canUndo, "live drag tick 1 must push no undo")
        ColorPanel.setActiveColorLive(cyanLive, model: dragModel)
        #expect(activeFillSummary(dragModel) == .uniform(Fill(color: cyanLive)))
        #expect(!dragModel.canUndo, "live drag tick 2 must push no undo")
        ColorPanel.setActiveColor(cyanLive, model: dragModel)
        #expect(dragModel.canUndo, "release commits one undo step")
        dragModel.undo()
        #expect(activeFillSummary(dragModel) == .uniform(Fill(color: .black)),
                "one Undo restores pre-drag colour")
        #expect(!dragModel.canUndo, "entire drag+release was one undo step")
    }

    // Live drag (`setActiveColorLive`) updates the selected range live.
    session.setInsertion(0, extend: false)
    session.setInsertion(1, extend: true)
    let cyan = Color.rgb(r: 0, g: 1, b: 1, a: 1)
    ColorPanel.setActiveColorLive(cyan, model: model)
    #expect(activeFillSummary(model) == .uniform(Fill(color: cyan)))

    // Color panel menu Invert over selected range acts ONLY on that range AND pushes recent colour (LOW 1).
    let addr = PanelAddr(group: GroupAddr(dockId: DockId(0), groupIdx: 0), panelIdx: 0)
    var layout = WorkspaceLayout.defaultLayout()
    panelDispatch(.color, cmd: "invert_active_color", addr: addr, layout: &layout, model: model)
    #expect(activeFillSummary(model) == .uniform(Fill(color: red)))
    #expect(model.recentColors.first == "#ff0000",
            "inverting selected letters must push the inverted colour to recentColors")

    // With fillOnTop == false, stroke writes still act on the element's stroke (not tspan fill).
    model.fillOnTop = false
    ColorPanel.setActiveColor(blue, model: model)
    if case .text(let te) = model.document.getElement([0, 0]) {
        #expect(te.stroke?.color == blue)
        #expect(te.tspans[0].fill == .paint(Fill(color: red)),
                "stroke write must leave tspan fill untouched")
    }
}

@Test func row623CaretFillAndBoldSurviveBothOrders() throws {
    let blue = Color.rgb(r: 0, g: 0, b: 1, a: 1)
    for colorFirst in [true, false] {
        let model = makeColoredTextModel()
        model.stateStore.initPanel("character_panel_content", defaults: [
            "font_family": "sans-serif",
            "font_size": 16.0,
            "style_name": "Regular",
            "all_caps": false, "small_caps": false,
            "superscript": false, "subscript": false,
            "underline": false, "strikethrough": false,
            "language": "",
            "anti_aliasing": "Sharp",
            "leading": 19.2,
            "tracking": 0.0,
            "kerning": "Auto",
            "vertical_scale": 100.0, "horizontal_scale": 100.0,
            "baseline_shift": 0.0, "character_rotation": 0.0,
        ])
        let session = TextEditSession(path: [0, 0], target: .text, content: "Hello world", insertion: 0)
        model.beginTyping(session)
        session.setInsertion(0, extend: false)

        if colorFirst {
            ColorPanel.setActiveColor(blue, model: model)
            model.stateStore.setPanel("character_panel_content", "style_name", "Bold")
            applyCharacterPanelToSelection(store: model.stateStore,
                                           controller: Controller(model: model),
                                           edited: "style_name")
        } else {
            model.stateStore.setPanel("character_panel_content", "style_name", "Bold")
            applyCharacterPanelToSelection(store: model.stateStore,
                                           controller: Controller(model: model),
                                           edited: "style_name")
            ColorPanel.setActiveColor(blue, model: model)
        }
        session.insert("Z")
        if let newDoc = session.applyToDocument(model.document) {
            model.writeTyping(newDoc)
        }
        guard case .text(let te) = model.document.getElement([0, 0]) else {
            Issue.record("expected Text"); return
        }
        #expect(te.tspans[0].content == "Z", "colorFirst=\(colorFirst)")
        #expect(te.tspans[0].fill == .paint(Fill(color: blue)),
                "typed letter must keep pending blue fill (colorFirst=\(colorFirst))")
        #expect(te.tspans[0].fontWeight == "bold",
                "typed letter must keep pending bold weight (colorFirst=\(colorFirst))")
    }
}

@Test func aSecondColourWhileTypingLeavesTheLettersAlreadyTyped() throws {
    let blue = Color.rgb(r: 0, g: 0, b: 1, a: 1)
    let green = Color.rgb(r: 0, g: 0.5, b: 0, a: 1)
    let model = makeColoredTextModel()
    let session = TextEditSession(path: [0, 0], target: .text, content: "Hello world", insertion: 0)
    model.beginTyping(session)
    session.setInsertion(0, extend: false)
    for (color, letter) in [(blue, "X"), (green, "Y")] {
        ColorPanel.setActiveColor(color, model: model)
        session.insert(letter)
        model.writeTyping(try #require(session.applyToDocument(model.document)))
    }
    guard case .text(let te) = model.document.getElement([0, 0]) else {
        Issue.record("expected Text"); return
    }
    #expect(te.tspans.prefix(2).map(\.content) == ["X", "Y"])
    #expect(te.tspans.prefix(2).map(\.fill) == [.paint(Fill(color: blue)), .paint(Fill(color: green))],
            "each letter has the colour picked before it")
}

@Test func row623RangeFillSummarySkipsEmptyTspans() throws {
    let blue = Color.rgb(r: 0, g: 0, b: 1, a: 1)
    let svg = """
    <svg xmlns="http://www.w3.org/2000/svg" xmlns:jas="urn:jas:1" viewBox="0 0 256 128">
      <g><text fill="rgb(0,0,0)" stroke="none" font-family="sans-serif" font-size="16" x="0" y="20" xml:space="preserve"><tspan jas:role="paragraph"></tspan><tspan fill="rgb(0,0,255)">First</tspan><tspan jas:role="paragraph"></tspan><tspan fill="rgb(0,0,255)">Second</tspan></text></g>
    </svg>
    """
    let doc = svgToDocument(svg)
    let te = doc.getElement([0, 0])
    #expect(elementRangeFillSummary(te, charStart: 0, charEnd: 11) == .uniform(Fill(color: blue)),
            "empty paragraph tspan between two blue runs must not make range summary Mixed")
}
