import Foundation
import Testing
@testable import JasLib

// What the Stroke panel SHOWS of the selected element, and what an edit made
// beside it leaves (transcripts/STROKE.md, "The display side has its own
// rule"): test_fixtures/stroke_apply/panel_display.json, which the reference,
// the Rust app and the engine read too.
//
// The doors are the app's: what is shown is the scope the dock draws the body
// from (`buildPanelBodyContext`), and every edit is a shipped widget's event
// (`PanelWidgetEvents`).

private let strokePanel = "stroke_panel_content"
private let lengthFields = ["dash_1", "gap_1", "dash_2", "gap_2", "dash_3", "gap_3"]

private struct DisplayCorpusError: Error, CustomStringConvertible { let description: String }

private func displayCorpus() throws -> [String: Any] {
    var dir = URL(fileURLWithPath: #filePath)
    for _ in 0..<4 { dir.deleteLastPathComponent() }
    let url = dir.appendingPathComponent("test_fixtures")
        .appendingPathComponent("stroke_apply/panel_display.json")
    guard let dict = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
    else { throw DisplayCorpusError(description: "\(url.path) is no object") }
    return dict
}

private func rows(_ corpus: [String: Any], _ part: String, floor: Int) throws -> [[String: Any]] {
    let rows = try #require(corpus[part] as? [[String: Any]], "\(part)")
    #expect(rows.count >= floor, "\(part): \(rows.count) rows")
    // Each row, and each with a text once more with the text along a path.
    return try rows.flatMap { row -> [[String: Any]] in
        let said = String(decoding: try JSONSerialization.data(withJSONObject: row), as: UTF8.self)
        guard said.contains("\"text\":") else { return [row] }
        var twin = try map(JSONSerialization.jsonObject(with: Data(said.replacingOccurrences(of: "\"text\":", with: "\"on_path\":").utf8)))
        twin["name"] = "\(twin["name"] ?? ""), on a path"
        return [row, twin]
    }
}

private func map(_ v: Any?) throws -> [String: Any] {
    try #require(v as? [String: Any], "an object, not \(String(describing: v))")
}

private func strokeOf(_ spec: [String: Any]) throws -> Stroke? {
    var miter = 10.0, align = StrokeAlign.center, dash: [Double] = [], anchors = false
    var cap = LineCap.butt, join = LineJoin.miter, width = 2.0, arrowAlign = ArrowAlign.tipAtEnd
    var start = Arrowhead.none, end = Arrowhead.none, startScale = 100.0, endScale = 100.0
    for (k, v) in spec {
        switch k {
        case "miter_limit": miter = try #require(v as? Double)
        case "align":
            switch v as? String {
            case "inside": align = .inside
            case "outside": align = .outside
            default: throw DisplayCorpusError(description: "align \(v)")
            }
        case "dash": dash = try #require(v as? [Double])
        case "dash_align_anchors": anchors = try #require(v as? Bool)
        case "width": width = try #require(v as? Double)
        case "cap" where v as? String == "round": cap = .round
        case "join" where v as? String == "bevel": join = .bevel
        case "arrows":
            start = try arrowOf(v)
            (end, startScale, endScale) = (start, 50, 50)
        case "start_arrow": start = try arrowOf(v)
        case "end_arrow": end = try arrowOf(v)
        case "start_scale": startScale = try #require(v as? Double)
        case "end_scale": endScale = try #require(v as? Double)
        case "arrow_align" where v as? String == "center_at_end": arrowAlign = .centerAtEnd
        case "none": return nil
        case "empty": break
        default: throw DisplayCorpusError(description: "an unknown stroke key: \(k)")
        }
    }
    return Stroke(color: Color(r: 1, g: 0, b: 0), width: width, linecap: cap, linejoin: join,
                  miterLimit: miter, align: align, dashPattern: dash, dashAlignAnchors: anchors,
                  startArrow: start, endArrow: end, startArrowScale: startScale, endArrowScale: endScale,
                  arrowAlign: arrowAlign)
}

private func arrowOf(_ v: Any) throws -> Arrowhead {
    try #require(Arrowhead(rawValue: "\(v)"), "an arrowhead, not \(v)")
}

/// A value as the corpus writes it: `3` and `3.0` are one length, a tick is a
/// tick and never a 1, and an absent value is a blank.
/// Selected before each mixed selection, and what a text wears that none of its
/// letters does: nothing of it may be shown.
private let before: [String: Any] = ["miter_limit": 3.0, "align": "inside", "dash": [9.0, 8.0, 7.0, 6.0],
                                     "dash_align_anchors": true, "cap": "round", "join": "bevel", "width": 9.0]
/// Selected before each mixed selection too: they fill or blank every field.
private let first: [[String: Any]] = [before.merging(["arrows": "simple_arrow"]) { $1 },
                                      ["text": [[:], ["none": true]] as [[String: Any]]]]

/// An entry of `strokes`: a rect, a text of a letter a stroke, or a group.
private func elementOf(_ spec: [String: Any]) throws -> Element {
    if let members = spec["group"] as? [[String: Any]] {
        return .group(Group(children: try members.map(elementOf)))
    }
    if let letters = (spec["text"] ?? spec["on_path"]) as? [[String: Any]] {
        let spans = try letters.enumerated().map { i, s in
            Tspan(id: UInt32(i), content: s["empty"] == nil ? "A" : "",
                  stroke: try strokeOf(s).map { .paint($0) } ?? .noStroke)
        }
        let own = try strokeOf(spec["wears"] as? [String: Any] ?? before)
        return spec["text"] != nil ? .text(Text(x: 0, y: 0, tspans: spans, stroke: own))
            : .textPath(TextPath(d: [.moveTo(0, 0), .lineTo(90, 0)], tspans: spans, stroke: own))
    }
    return .rect(Rect(x: 0, y: 0, width: 9, height: 9, stroke: try strokeOf(spec)))
}

private func said(_ v: Any?) -> String {
    guard let v, !(v is NSNull) else { return "blank" }
    if let s = v as? String { return s }
    guard let n = v as? NSNumber else { return "\(v)" }
    return CFGetTypeID(n) == CFBooleanGetTypeID() ? "\(n.boolValue)" : "\(n.doubleValue)"
}

/// One Stroke panel beside one document of rects.
private struct DisplayRig {
    let ws: WorkspaceData
    /// The fields the panel was given a value of its own for.
    let own: [String]
    let model = Model()

    /// `own` is what the panel holds, and nothing is selected. The app's store
    /// has no `stroke_*` global until something writes one; `globals` gives it
    /// the panel's values there too, as it is once every field was edited.
    init(own: [String: Any], strokes: [[String: Any]], globals: Bool) throws {
        ws = try #require(WorkspaceData.load(), "the workspace bundle loads")
        self.own = Array(own.keys)
        let elements = try strokes.map(elementOf)
        model.setDocumentForTest(Document(layers: [Layer(children: elements)], selectedLayer: 0, selection: []))
        let store = model.stateStore
        store.initPanel(strokePanel, defaults: ws.panelStateDefaults(strokePanel))
        for (field, value) in own {
            store.setPanel(strokePanel, field, value)
            if globals { store.set(global(field), value) }
        }
        // As wide as the panel's own weight, as after an edit of it.
        model.defaultStroke = Stroke(color: .black, width: try #require(own["weight"] as? Double))
    }

    func global(_ field: String) -> String {
        ["align_stroke": "stroke_align", "weight": "stroke_width"][field] ?? "stroke_\(field)"
    }

    func select(_ at: Int...) { select(at) }

    /// Selected in the order of `at`.
    func select(_ at: [Int]) {
        let doc = model.document
        model.setDocumentForTest(Document(layers: doc.layers, selectedLayer: 0,
                                          selection: at.map { ElementSelection.all([0, $0]) }))
    }

    private var scope: [String: Any] {
        buildPanelBodyContext(ws: ws, model: model, contentId: strokePanel, opacityPanel: OpacityPanelState())
    }

    /// Where the panel shows not `want`, or its menu checks not the cap and the join shown.
    func differs(_ want: [String: Any], _ when: String) throws -> [String] {
        let shown = try map(scope["panel"])
        let menu = try map(try displayCorpus()["menu"])
        let rows = try ["cap", "join"].compactMap { try map(menu[$0])[said(shown[$0])] as? String }
        let checked = StrokePanel.menuItems().compactMap { item -> String? in
            guard case .radio(let label, let command, _) = item else { return nil }
            return panelIsChecked(.stroke, cmd: command, layout: .defaultLayout(), model: model) ? label : nil
        }
        return (checked == rows ? [] : ["\(when): the menu checks \(checked), not \(rows)"]) + want.keys.sorted().filter { said(shown[$0]) != said(want[$0]) }
            .map { "\(when): \($0) shows \(said(shown[$0])), not \(said(want[$0]))" }
    }

    /// The person's choice of the menu's row `label`.
    func choose(_ label: String) throws {
        let commands = StrokePanel.menuItems().compactMap { item -> String? in
            if case .radio(label, let command, _) = item { return command }
            return nil
        }
        var layout = WorkspaceLayout.defaultLayout()
        panelDispatch(.stroke, cmd: try #require(commands.first, "\(label)"),
                      addr: PanelAddr(group: GroupAddr(dockId: DockId(0), groupIdx: 0), panelIdx: 0),
                      layout: &layout, model: model)
    }

    func globalsSaid() -> [String: String] {
        Dictionary(uniqueKeysWithValues: own.map { ($0, said(model.stateStore.get(global($0)))) })
    }

    /// The globals that differ from the panel's own, but for those that nothing
    /// wrote: they are as in `unwritten`.
    func globalsApart(_ when: String, unwritten: [String: String]) -> [String] {
        globalsSaid().sorted { $0.key < $1.key }.compactMap { field, shared in
            let own = said(model.stateStore.getPanel(strokePanel, field))
            return shared == own || shared == unwritten[field] ? nil
                : "\(when): the global of \(field) is \(shared), the panel's own \(own)"
        }
    }

    private func widget(_ id: String) throws -> [String: Any] {
        try #require(WidgetEvent.findWidget(in: ws.panel(strokePanel)?["content"], id: id), "\(id)")
    }

    private var route: PanelWidgetEvents { PanelWidgetEvents(model: model, panelId: strokePanel, scope: scope) }

    /// The person's click on the button `id`.
    func press(_ id: String, _ when: String) throws -> [String] {
        let result = route.click(try widget(id))
        return result.outcome == "committed" ? [] : ["\(when): \(id) was \(result.outcome) \(result.reason ?? "")"]
    }

    /// The person's edit of `field`, by the control that makes it.
    func commit(_ step: Any?, _ when: String) throws -> [String] {
        let pair = try #require(step as? [Any], "\(when): a commit is [field, value]")
        let field = try #require(pair[0] as? String), value = pair[1]
        let id = field == "dash_align_anchors" && value as? Bool == false ? "stk_dash_preserve" : "stk_\(field)"
        let widget = try widget(id), route = route
        let result: WidgetEvent.Result
        switch field {
        case "dashed": result = route.press(widget)
        case "dash_align_anchors": result = route.click(widget)
        default: result = route.commit(widget, text: value is NSNull ? "" : said(value))
        }
        let own = said(model.stateStore.getPanel(strokePanel, field))
        let shared = said(model.stateStore.get(global(field)))
        var bad: [String] = []
        if result.outcome != "committed" { bad.append("\(when): \(id) was \(result.outcome) \(result.reason ?? "")") }
        if own != said(value) { bad.append("\(when): the panel's own \(field) is \(own), not \(said(value))") }
        if shared != own { bad.append("\(when): the global of \(field) is \(shared), the panel's own \(own)") }
        return bad
    }

    func stroke(_ at: Int) throws -> Stroke {
        try #require(model.document.layers[0].children[at].stroke, "element \(at) has a stroke")
    }

    /// The strokes of the element at `at`: a text has one for each letter.
    func strokes(_ at: Int) -> [Stroke?] {
        func of(_ elem: Element) -> [Stroke?] {
            func letters(_ tspans: [Tspan], _ own: Stroke?) -> [Stroke?] {
                tspans.flatMap { Array(repeating: $0.effectiveStroke(own), count: $0.content.count) }
            }
            switch elem {
            case .group(let g): return g.children.flatMap(of)
            case .text(let t): return letters(t.tspans, t.stroke)
            case .textPath(let t): return letters(t.tspans, t.stroke)
            default: return [elem.stroke]
            }
        }
        return of(model.document.layers[0].children[at])
    }
}

// Two declarations, not one with arguments: `check_swift_suite_ran.py` reads
// each case back by its name, and one that expands has no single name.
@Test func theStrokePanelShowsAndEditsTheSelectionsDashes() throws {
    try everyCaseOfTheDisplayCorpus(globals: false)
}

@Test func theStrokePanelShowsAndEditsTheSelectionsDashesOverTheGlobals() throws {
    try everyCaseOfTheDisplayCorpus(globals: true)
}

private func everyCaseOfTheDisplayCorpus(globals: Bool) throws {
    let corpus = try displayCorpus()
    let own = try map(corpus["own"])
    var bad: [String] = []

    for c in try rows(corpus, "cases", floor: 12) {
        let name = try #require(c["name"] as? String)
        let rig = try DisplayRig(own: own, strokes: [try map(c["stroke"]), [:]], globals: globals)
        bad += try rig.differs(own, "\(name), nothing selected")
        rig.select(0)
        bad += try rig.differs(own.merging(try map(c["shows"])) { $1 }, name)
        rig.select(1)
        bad += try rig.differs(own, "\(name), then a plain element")
        rig.select()
        bad += try rig.differs(own, "\(name), then nothing")
    }

    for at in [[0], []] {
        let rig = try DisplayRig(own: own, strokes: [[:]], globals: globals)
        rig.select(at)
        for field in ["cap", "join"] {
            for (value, label) in try map(try map(corpus["menu"])[field]).sorted(by: { $0.key > $1.key }) {
                try rig.choose("\(label)")
                bad += try rig.differs([field: value], "\(label) chosen with \(at) selected")
            }
        }
    }

    for c in try rows(corpus, "edits", floor: 7) {
        let name = try #require(c["name"] as? String)
        let rig = try DisplayRig(own: own, strokes: [try map(c["stroke"])], globals: globals)
        rig.select(0)
        bad += try rig.commit(c["commit"], name)
        let s = try rig.stroke(0)
        let want = try #require(c["dash"] as? [Double]), anchors = try #require(c["dash_align_anchors"] as? Bool)
        if s.dashPattern != want || s.dashAlignAnchors != anchors {
            bad.append("\(name): the element is dashed \(s.dashPattern) \(s.dashAlignAnchors), not \(want) \(anchors)")
        }
    }

    for c in try rows(corpus, "typed", floor: 10) {
        let name = try #require(c["name"] as? String)
        let strokes = try #require(c["strokes"] as? [[String: Any]])
        let rig = try DisplayRig(own: own.merging(try map(c["own"])) { $1 }, strokes: strokes, globals: globals)
        var at = 0
        rig.select(at)
        for (i, step) in try #require(c["steps"] as? [[String: Any]]).enumerated() {
            if let next = step["select"] as? Int {
                at = next
                rig.select(at)
                continue
            }
            bad += try rig.commit(step["commit"], "\(name), step \(i)")
            let want = try #require(step["dash"] as? [Double]), got = rig.strokes(at).map(\.?.dashPattern)
            if got.contains(where: { $0 != want }) { bad.append("\(name), step \(i): the element is dashed \(got), not \(want)") }
            let lengths = try #require(step["lengths"] as? [Any])
            #expect(lengths.count == lengthFields.count, "\(name), step \(i)")
            bad += try rig.differs(Dictionary(uniqueKeysWithValues: zip(lengthFields, lengths)), "\(name), step \(i)")
        }
    }
    for c in try rows(corpus, "mixed", floor: 35) {
        let name = try #require(c["name"] as? String), own = own.merging(try map(c["own"])) { $1 }
        let strokes = try #require(c["strokes"] as? [[String: Any]])
        let rig = try DisplayRig(own: own, strokes: strokes + first, globals: globals)
        let all = Array(strokes.indices)
        if c["no_default"] != nil {
            rig.model.defaultStroke = nil
        } else if let standard = c["default"] {
            rig.model.defaultStroke = try strokeOf(try map(standard))
        }
        rig.select(all.count)
        rig.select(all.count + 1)
        rig.select(c["order"] as? [Int] ?? all)
        bad += try rig.differs(own.merging(try map(c["shows"])) { $1 }, name)
        let unwritten = globals ? [:] : rig.globalsSaid()
        let was = all.flatMap { rig.strokes($0) }
        bad += try rig.commit(c["commit"], name)
        let after = all.flatMap { rig.strokes($0) }
        let dashes = try #require(c["dashes"] as? [Any]).map { $0 as? [Double] }
        let anchors = try #require(c["anchors"] as? [Any]).map { $0 as? Bool }
        if after.map(\.?.dashPattern) != dashes || after.map(\.?.dashAlignAnchors) != anchors {
            bad.append("\(name): the strokes are dashed \(after.map(\.?.dashPattern)) "
                + "\(after.map(\.?.dashAlignAnchors)), not \(dashes) \(anchors)")
        }
        if let widths = (c["widths"] as? [Any])?.map({ $0 as? Double }), after.map(\.?.width) != widths {
            bad.append("\(name): the strokes are \(after.map(\.?.width)) wide, not \(widths)")
        }
        rig.model.undo()
        if all.flatMap({ rig.strokes($0) }) != was { bad.append("\(name): one undo does not give every stroke back") }
        rig.model.redo()
        if all.flatMap({ rig.strokes($0) }) != after { bad.append("\(name): a redo does not give the edit back") }
        rig.select([])
        bad += try rig.differs(own.merging(try map(c["then"])) { $1 }, "\(name), then nothing")
        if c["no_default"] == nil {  // there the edit made the default of the stroke it built on
            bad += rig.globalsApart(name, unwritten: unwritten)
        }
    }
    for c in try rows(corpus, "defaults", floor: 26) {
        let name = try #require(c["name"] as? String), own = try map(corpus["own"]).merging(try map(c["own"])) { $1 }
        let strokes = try #require(c["strokes"] as? [[String: Any]])
        let rig = try DisplayRig(own: own, strokes: strokes + first, globals: globals)
        rig.model.defaultStroke = c["default"] is NSNull ? nil : try strokeOf(try map(c["default"]))
        if c["elsewhere"] != nil {
            rig.model.appDefaultStroke = try strokeOf(try map(c["elsewhere"]))
        }
        let elsewhere = rig.model.appDefaultStroke
        rig.select(strokes.count)
        rig.select(strokes.count + 1)
        rig.select(try #require(c["select"] as? [Int]))
        bad += try rig.differs(own.merging(try map(c["shows"])) { $1 }, name)
        guard let after = c["after"] as? [[String: Any]] else { continue }
        let every = { strokes.indices.flatMap { rig.strokes($0) } }
        let was = every(), edited: [String]
        if let button = c["press"] as? String {
            bad += try rig.press(button, name)
            edited = ["start_arrowhead", "end_arrowhead", "start_arrowhead_scale", "end_arrowhead_scale"]
        } else {
            bad += try rig.commit(c["commit"], name)
            edited = [try #require((c["commit"] as? [Any])?.first as? String)]
        }
        let got = every(), want = try after.map(strokeOf), standard = try strokeOf(try map(c["default_after"]))
        if got != want { bad.append("\(name): the strokes are \(got), not \(want)") }
        if rig.model.defaultStroke != standard {
            bad.append("\(name): the default is \(String(describing: rig.model.defaultStroke)), not \(c["default_after"]!)")
        }
        if c["elsewhere"] != nil, rig.model.appDefaultStroke != elsewhere {
            bad.append("\(name): the other documents' default is \(String(describing: rig.model.appDefaultStroke))")
        }
        let then = try map(corpus["own"]).merging(try map(c["then"])) { $1 }
        bad += try rig.differs(then, "\(name), after it")
        if got != was {
            rig.model.undo()
            if every() != was { bad.append("\(name): one undo does not give every stroke back") }
            rig.model.redo()
        }
        rig.select([])
        if c["cleared"] != nil {
            // The edit wrote nothing for the next line, so with nothing
            // selected the panel shows the default as it was.
            let cleared = try map(corpus["own"]).merging(try map(c["cleared"])) { $1 }
            bad += try rig.differs(cleared, "\(name), then nothing")
            continue
        }
        bad += try rig.differs(then, "\(name), then nothing")
        for f in edited where said(rig.model.stateStore.get(rig.global(f))) != said(then[f]) {
            bad.append("\(name): the global of \(f) is \(said(rig.model.stateStore.get(rig.global(f)))), not \(said(then[f]))")
        }
    }
    #expect(bad.isEmpty, "\(bad.count) differences:\n\(bad.joined(separator: "\n"))")
}

/// A write to a global that leaves the panel's field alone: an apply after it
/// must not put the panel's lengths back over it.
@Test func theStrokePanelShowsAndEditsNothingOverAWriteToTheGlobalAlone() throws {
    let rig = try DisplayRig(own: try map(displayCorpus()["own"]), strokes: [["dash": [3.0, 1.0]]], globals: true)
    rig.select(0)
    let store = rig.model.stateStore
    for (key, value) in [("stroke_dash_1", 9.0), ("stroke_gap_1", 8.0)] {
        store.set(key, value)
        notifyPanelStateChanged(strokePanel, store: store, model: rig.model, edited: key)
    }
    #expect([said(store.get("stroke_dash_1")), said(store.get("stroke_gap_1"))] == ["9.0", "8.0"])
}

private func findWidget(_ node: Any, _ id: String) -> [String: Any]? {
    if let d = node as? [String: Any] {
        if d["id"] as? String == id { return d }
        for v in d.values { if let hit = findWidget(v, id) { return hit } }
    } else if let a = node as? [Any] {
        for v in a { if let hit = findWidget(v, id) { return hit } }
    }
    return nil
}

@Test func theRealSwapArrowheadsWidgetSwapsPanelAndGlobals() throws {
    let ws = try #require(WorkspaceData.load())
    let widget = try #require(findWidget(ws.data["panels"] as Any, "stk_swap_arrowheads"))
    let behavior = try #require((widget["behavior"] as? [[String: Any]])?.first)
    let effects = try #require(
        (behavior["action"] as? String).flatMap { (ws.actions()[$0] as? [String: Any])?["effects"] as? [Any] }
            ?? behavior["effects"] as? [Any])
    let s = StateStore(defaults: [
        "stroke_start_arrowhead": "simple_arrow", "stroke_end_arrowhead": "none",
        "stroke_start_arrowhead_scale": 100.0, "stroke_end_arrowhead_scale": 150.0])
    s.initPanel("stroke", defaults: [
        "start_arrowhead": "simple_arrow", "end_arrowhead": "none",
        "start_arrowhead_scale": 100.0, "end_arrowhead_scale": 150.0])
    s.setActivePanel("stroke")
    runEffects(effects, ctx: [:], store: s)
    let ends = ["start_arrowhead", "end_arrowhead"].map { "\(s.getPanel("stroke", $0) ?? "nil")" }
    #expect(ends == ["none", "simple_arrow"])
    #expect(["start_arrowhead_scale", "end_arrowhead_scale"].map { jsonNumber(s.getPanel("stroke", $0)) } == [150, 100])
    #expect(s.get("stroke_start_arrowhead") as? String == "none")
}

/// Even Dash and Dash-Dot (PANELS.md, The Stroke panel): one step on a selected
/// line, whatever lengths it had, and the next line's with nothing selected.
@Test func theDashPresetsWriteTheWholePatternInOneStep() throws {
    let own = try map(try displayCorpus()["own"]), had = [1.0, 2, 3, 4, 5, 6]
    for (id, want) in [("stk_even_dash", [12.0, 12]), ("stk_dash_dot", [12.0, 6, 0, 6])] {
        for selected in [true, false] {
            let rig = try DisplayRig(own: own, strokes: [["dash": had]], globals: false)
            if selected { rig.select(0) }
            #expect(try rig.press(id, id) == [])
            #expect(rig.model.defaultStroke?.dashPattern == want, "\(id): the next line")
            #expect(try rig.stroke(0).dashPattern == (selected ? want : had), "\(id)")
            if selected {
                rig.model.undo()
                #expect(try rig.stroke(0).dashPattern == had && !rig.model.canUndo, "\(id): one step")
            }
        }
    }
}
