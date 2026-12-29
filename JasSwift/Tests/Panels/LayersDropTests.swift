import Foundation
import Testing
@testable import JasLib

// The Layers panel's drag-and-drop (row 310): where dragged rows would land
// (`LayersPanel.landing`), the line that says so, and the drop. What a move does
// to the drawing and to the selection is `operations/move_elements.json`.

private func r(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 1, height: 1)) }
private func g(_ children: [Element]) -> Element { .group(Group(children: children)) }

/// Block B of the sitting's fixture (m9-street.svg), each leaf told apart by
/// its x: [0,0] Block B = [Wall B (x 100), Windows B [B1 (1), B2 (2), B3 (3)],
/// Door B (200)].
private func blockB(selecting paths: [ElementPath]) -> Document {
    Document(layers: [Layer(children: [g([r(100), g([r(1), r(2), r(3)]), r(200)])])],
             selection: paths.map { ElementSelection.all($0) })
}

@Test func aDropIsOneJournalledMoveAndTellsWhereTheRowsAre() throws {
    let model = Model(document: blockB(selecting: [[0, 0, 1, 0]]))
    let steps = model.journal.count
    let rows: Set<ElementPath> = [[0, 0, 1, 1], [0, 0, 2]]
    let to = try #require(LayersPanel.landing(model.document, rows, over: [0, 0, 0], at: 0.9, filtering: false))
    #expect(LayersPanel.drop(rows, to: to, model: model) == [[0, 0, 0], [0, 0, 1]])
    #expect(model.journal.count == steps + 1)
    #expect(model.journal.last?.ops.map(\.op) == ["move_elements"])
    #expect(model.document.selectedPaths == [[0, 0, 3, 0]], "Window B1 stays the selected one")
}

@Test func aDropThatIsRefusedChangesNothing() throws {
    let model = Model(document: blockB(selecting: []))
    let (before, steps) = (model.document, model.journal.count)
    for (row, at, filtering): (ElementPath, Double, Bool) in [([0], 0.1, false), ([0, 0, 1, 0], 0.1, false), ([0, 0, 0], 0.1, true)] {
        let to = try #require(LayersPanel.landing(before, [[0, 0, 1]], over: row, at: at, filtering: filtering))
        #expect(to.refused != nil, "\(row)")
        #expect(LayersPanel.drop([[0, 0, 1]], to: to, model: model) == nil, "\(row)")
    }
    #expect(model.document.layers == before.layers)
    #expect(model.journal.count == steps)
}

@Test func theDropLineIsDrawnWhereTheRowsWouldLand() throws {
    let doc = blockB(selecting: [])
    // Block B, Door B, Windows B, B3, B2, B1, Wall B, as drawn.
    let rows: [ElementPath] = [[0], [0, 0], [0, 0, 2], [0, 0, 1], [0, 0, 1, 2], [0, 0, 1, 1], [0, 0, 1, 0], [0, 0, 0]]
    func line(_ row: ElementPath, _ at: Double) throws -> ElementPath? {
        let to = try #require(LayersPanel.landing(doc, [[0, 0, 2]], over: row, at: at, filtering: false))
        return LayersPanel.DropMark(over: row, landing: to).lineAt(rows)
    }
    #expect(try line([0, 0, 1], 0.1) == [0, 0, 1])
    #expect(try line([0, 0, 1], 0.5) == nil, "into: an outline, no line")
    #expect(try line([0, 0, 1], 0.9) == [0, 0, 1, 0], "under everything that Windows B holds")
    #expect(try line([0, 0, 0], 0.9) == [0, 0, 0])
    #expect(try line([0], 0.1) == nil, "a shape may not stand at the top level")
}

/// No operation of the shared corpus selects single points, so `moved` is
/// asked for them here. Twin: Rust
/// `an_element_with_some_points_selected_keeps_them_through_a_move`.
@Test func anElementWithSomePointsSelectedKeepsThemThroughAMove() throws {
    let before = blockB(selecting: []).replacing(selection: [.partial([0, 0, 1, 1], [1, 2])])
    guard case .moved(let out, let landed) = LayersPanel.moved(before, [[0, 0, 1, 1]], under: [0, 0], at: 0) else {
        Issue.record("it may move")
        return
    }
    #expect(landed == [[0, 0, 0]])
    #expect(out.selection.map(\.path) == [[0, 0, 0]])
    #expect(out.selection.map(\.kind) == [.partial(SortedCps([1, 2]))])
}

/// The drawing in one line, bottom first: a layer by its name, any other
/// element by its id, and what a layer or a group holds in brackets. A scaled
/// group is told as one element.
private func outline(_ elements: [Element]) -> String {
    elements.map { e in
        switch e {
        case .layer(let l): return "\(l.name ?? "")(\(outline(l.children)))"
        case .group(let g): return "\(g.id ?? "")(\(outline(g.children)))"
        case .live(.transformed(let t)): return e.id ?? t.child.id ?? ""
        default: return e.id ?? ""
        }
    }.joined(separator: " ")
}

@Test func everyLandingOfTheSharedCorpus() throws {
    let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
    let data = try Data(contentsOf: fixtures.appendingPathComponent("algorithms/layers_drop_landing.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let setup = try #require(corpus["setup_svg"] as? String)
    let svg = try String(contentsOf: fixtures.appendingPathComponent("svg/\(setup)"), encoding: .utf8)
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 48)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let model = Model(document: svgToDocument(svg))
        func run(_ op: [String: Any]) {
            model.withTxn { _ = opApply(model, Controller(model: model), op) }
        }
        for op in c["ops"] as? [[String: Any]] ?? [] { run(op) }
        let before = outline(model.document.layers.map { .layer($0) })
        let dragged = try #require(c["dragged"] as? [[Int]])
        let got = LayersPanel.landing(model.document, Set(dragged), over: try #require(c["row"] as? [Int]),
                                      at: try #require(c["at"] as? Double),
                                      filtering: c["filtering"] as? Bool ?? false)
        guard let want = c["want"] as? [String: Any] else {
            #expect(got == nil, "\(name)")
            continue
        }
        let landing = try #require(got, "\(name)")
        let zone = switch landing.zone { case .before: "before"; case .into: "into"; case .after: "after" }
        let refused: String? = switch landing.refused {
        case nil: nil
        case .intoItselfOrDescendant?: "into_itself_or_descendant"
        case .lockedParent?: "locked_parent"
        case .wrongParentKind?: "wrong_parent_kind"
        case .filterActive?: "filter_active"
        }
        #expect(zone == want["zone"] as? String, "\(name)")
        #expect(landing.parent == want["parent"] as? [Int], "\(name)")
        #expect(landing.index == want["index"] as? Int, "\(name)")
        #expect(refused == want["refused"] as? String, "\(name)")
        // A search is the panel's own rule: the operation knows none.
        if refused == "filter_active" { continue }
        run(["op": "move_elements", "paths": dragged, "parent": landing.parent, "index": landing.index])
        #expect(outline(model.document.layers.map { .layer($0) }) == c["after"] as? String ?? before, "\(name)")
    }
}

private func seedLayersPanelState(_ model: Model, _ state: [String: Any]) {
    let collapsed = Set((state["collapsed"] as? [[Int]]) ?? [])
    let iso = (state["isolation_stack"] as? [[Int]]) ?? []
    let renaming = state["renaming"] as? [Int]
    let sel = (state["panel_selection"] as? [[Int]]) ?? []
    setLayersCollapsedPaths(model: model, collapsed)
    model.layersIsolationStack = iso
    setLayersRenamingPath(model: model, renaming)
    setLayersPanelSelection(model: model, Set(sel))
}

private func checkLayersPanelState(_ model: Model, _ want: [String: Any], _ label: String) {
    let wantCollapsed = Set((want["collapsed"] as? [[Int]]) ?? [])
    let wantIso = (want["isolation_stack"] as? [[Int]]) ?? []
    let wantRenaming = want["renaming"] as? [Int]
    let wantSel = (want["panel_selection"] as? [[Int]]) ?? []
    #expect(layersCollapsedPaths(model: model) == wantCollapsed, "\(label): collapsed")
    #expect(model.layersIsolationStack == wantIso, "\(label): isolation_stack")
    #expect(layersRenamingPath(model: model) == wantRenaming, "\(label): renaming")
    #expect(Set(layersPanelSelection(model: model)) == Set(wantSel), "\(label): panel_selection")
}

/// Row 891 (v2): collapsed rows, isolation stack, row being renamed, and panel
/// selection follow their rows through drop, delete, group, ungroup, undo, and
/// redo via `Model.applyFocusRemaps` (`algorithms/layers_drop_panel_state.json`).
@Test func everyLayersDropPanelStateCaseOfTheSharedCorpus() throws {
    let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
    let data = try Data(contentsOf: fixtures.appendingPathComponent("algorithms/layers_drop_panel_state.json"))
    let corpus = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let setup = try #require(corpus["setup_svg"] as? String)
    let svg = try String(contentsOf: fixtures.appendingPathComponent("svg/\(setup)"), encoding: .utf8)
    let cases = try #require(corpus["cases"] as? [[String: Any]])
    #expect(cases.count >= 5)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let model = Model(document: svgToDocument(svg))
        let dragged = try #require(c["dragged"] as? [[Int]])
        let row = try #require(c["row"] as? [Int])
        let at = try #require(c["at"] as? Double)
        let before = try #require(c["before"] as? [String: Any])
        let after = try #require(c["after"] as? [String: Any])
        seedLayersPanelState(model, before)
        let to = try #require(LayersPanel.landing(model.document, Set(dragged), over: row, at: at, filtering: false))
        let landed = try #require(LayersPanel.drop(Set(dragged), to: to, model: model), "\(name)")
        checkLayersPanelState(model, after, name)
        let wantSel = (after["panel_selection"] as? [[Int]]) ?? []
        #expect(Set(landed) == Set(wantSel), "\(name): panel_selection return")
    }
    let opCases = try #require(corpus["op_cases"] as? [[String: Any]])
    #expect(opCases.count >= 7)
    for c in opCases {
        let name = try #require(c["name"] as? String)
        let model = Model(document: svgToDocument(svg))
        let setupOps = (c["setup_ops"] as? [[String: Any]]) ?? []
        for sop in setupOps {
            model.withTxn { _ = opApply(model, Controller(model: model), sop) }
        }
        let before = try #require(c["before"] as? [String: Any])
        let after = try #require(c["after"] as? [String: Any])
        seedLayersPanelState(model, before)
        if let op = c["op"] as? [String: Any] {
            model.withTxn { _ = opApply(model, Controller(model: model), op) }
        } else {
            let dragged = try #require(c["dragged"] as? [[Int]])
            let row = try #require(c["row"] as? [Int])
            let at = try #require(c["at"] as? Double)
            let to = try #require(LayersPanel.landing(model.document, Set(dragged), over: row, at: at, filtering: false))
            let landed = try #require(LayersPanel.drop(Set(dragged), to: to, model: model), "\(name)")
            let wantSel = (after["panel_selection"] as? [[Int]]) ?? []
            #expect(Set(landed) == Set(wantSel), "\(name): panel_selection return")
        }
        checkLayersPanelState(model, after, "\(name) after")
        if let afterUndo = c["after_undo"] as? [String: Any] {
            model.undo()
            checkLayersPanelState(model, afterUndo, "\(name) after_undo")
        }
        if let afterRedo = c["after_redo"] as? [String: Any] {
            model.redo()
            checkLayersPanelState(model, afterRedo, "\(name) after_redo")
        }
    }
}

/// Row 891 trap 1: when a structural edit (delete / undo) merely shifts a
/// selected shape's path without changing which element is selected,
/// `revealLayersSelection` must not reopen its collapsed ancestor.
@Test func collapsedAncestorStaysShutWhenSelectionOnlyShiftsByRemap() throws {
    let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("test_fixtures")
    let svg = try String(contentsOf: fixtures.appendingPathComponent("svg/layers_drop.svg"), encoding: .utf8)
    let model = Model(document: svgToDocument(svg))
    if let ws = WorkspaceData.load(), let panels = ws.panels() {
        for pid in panels.keys.sorted() {
            model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid))
        }
    }
    model.setDocumentUnbracketed(
        model.document.replacing(selection: [.all([0, 1, 0])]),
        intent: .selection
    )
    setLayersCollapsedPaths(model: model, [[0, 1]])
    #expect(layersCollapsedPaths(model: model) == [[0, 1]])
    model.withTxn {
        _ = opApply(model, Controller(model: model), ["op": "delete_at", "path": [0, 0]])
    }
    #expect(model.document.selectedPaths == [[0, 0, 0]])
    #expect(layersCollapsedPaths(model: model) == [[0, 0]], "shifted selection must keep collapsed group shut")
    model.undo()
    #expect(model.document.selectedPaths == [[0, 1, 0]])
    #expect(layersCollapsedPaths(model: model) == [[0, 1]], "undo of shifted selection must keep collapsed group shut")
    // Positive control: selecting a different shape still opens its collapsed ancestor.
    model.setDocumentUnbracketed(
        model.document.replacing(selection: [.all([0, 1, 1])]),
        intent: .selection
    )
    #expect(layersCollapsedPaths(model: model) == [], "real selection change opens collapsed ancestor")
}

/// Row 891 (addendum): Make Compound Shape, Release Compound Shape, Expand
/// Compound Shape, and destructive booleans record a `PathRemap` so the one
/// seam (`Model.applyFocusRemaps`) carries Layers panel state across all four
/// commands plus undo and redo.
@Test func booleanAndCompoundCommandsCarryLayersPanelState() {
    func makeModel(x2: Double) -> Model {
        let red = Fill(color: .rgb(r: 1.0, g: 0.0, b: 0.0, a: 1.0))
        let r1 = Element.rect(Rect(x: 0, y: 0, width: 20, height: 20, fill: red))
        let r2 = Element.rect(Rect(x: x2, y: 0, width: 20, height: 20, fill: red))
        let inner = Element.rect(Rect(x: 80, y: 0, width: 10, height: 10, fill: red))
        let grp = Element.group(Group(children: [inner]))
        let layer = Layer(name: "L1", children: [r1, r2, grp])
        let doc = Document(
            layers: [layer],
            selection: [.all([0, 0]), .all([0, 1])]
        )
        return Model(document: doc)
    }

    // 1. Destructive union + undo + redo
    let mBool = makeModel(x2: 10)
    setLayersCollapsedPaths(model: mBool, [[0, 2]])
    mBool.layersIsolationStack = [[0], [0, 2]]
    setLayersRenamingPath(model: mBool, [0, 2, 0])
    setLayersPanelSelection(model: mBool, [[0, 0], [0, 2]])
    Controller(model: mBool).applyDestructiveBoolean("union")
    #expect(layersCollapsedPaths(model: mBool) == [[0, 1]])
    #expect(mBool.layersIsolationStack == [[0], [0, 1]])
    #expect(layersRenamingPath(model: mBool) == [0, 1, 0])
    #expect(Set(layersPanelSelection(model: mBool)) == [[0, 1]])
    mBool.undo()
    #expect(layersCollapsedPaths(model: mBool) == [[0, 2]])
    #expect(mBool.layersIsolationStack == [[0], [0, 2]])
    #expect(layersRenamingPath(model: mBool) == [0, 2, 0])
    #expect(Set(layersPanelSelection(model: mBool)) == [[0, 2]])
    mBool.redo()
    #expect(layersCollapsedPaths(model: mBool) == [[0, 1]])
    #expect(mBool.layersIsolationStack == [[0], [0, 1]])
    #expect(layersRenamingPath(model: mBool) == [0, 1, 0])
    #expect(Set(layersPanelSelection(model: mBool)) == [[0, 1]])

    // 2. Make Compound Shape + Release Compound Shape + undo + redo
    let mCmp = makeModel(x2: 10)
    setLayersCollapsedPaths(model: mCmp, [[0, 2]])
    mCmp.layersIsolationStack = [[0], [0, 2]]
    setLayersRenamingPath(model: mCmp, [0, 2, 0])
    setLayersPanelSelection(model: mCmp, [[0, 0], [0, 2]])
    Controller(model: mCmp).makeCompoundShape()
    #expect(layersCollapsedPaths(model: mCmp) == [[0, 1]])
    #expect(mCmp.layersIsolationStack == [[0], [0, 1]])
    #expect(layersRenamingPath(model: mCmp) == [0, 1, 0])
    #expect(Set(layersPanelSelection(model: mCmp)) == [[0, 1]])

    setLayersPanelSelection(model: mCmp, [[0, 0], [0, 1]])
    Controller(model: mCmp).releaseCompoundShape()
    #expect(layersCollapsedPaths(model: mCmp) == [[0, 2]])
    #expect(mCmp.layersIsolationStack == [[0], [0, 2]])
    #expect(layersRenamingPath(model: mCmp) == [0, 2, 0])
    #expect(Set(layersPanelSelection(model: mCmp)) == [[0, 2]])
    setLayersPanelSelection(model: mCmp, [[0, 0], [0, 2]])
    mCmp.undo()
    #expect(layersCollapsedPaths(model: mCmp) == [[0, 1]])
    #expect(mCmp.layersIsolationStack == [[0], [0, 1]])
    #expect(layersRenamingPath(model: mCmp) == [0, 1, 0])
    #expect(Set(layersPanelSelection(model: mCmp)) == [[0, 1]])
    mCmp.redo()
    #expect(layersCollapsedPaths(model: mCmp) == [[0, 2]])
    #expect(mCmp.layersIsolationStack == [[0], [0, 2]])
    #expect(layersRenamingPath(model: mCmp) == [0, 2, 0])
    #expect(Set(layersPanelSelection(model: mCmp)) == [[0, 2]])

    // 3. Expand Compound Shape (disjoint operands -> one path, so nothing after it moves) + undo + redo
    let mExp = makeModel(x2: 40)
    Controller(model: mExp).makeCompoundShape()
    setLayersCollapsedPaths(model: mExp, [[0, 1]])
    mExp.layersIsolationStack = [[0], [0, 1]]
    setLayersRenamingPath(model: mExp, [0, 1, 0])
    setLayersPanelSelection(model: mExp, [[0, 0], [0, 1]])
    Controller(model: mExp).expandCompoundShape()
    #expect(layersCollapsedPaths(model: mExp) == [[0, 1]])
    #expect(mExp.layersIsolationStack == [[0], [0, 1]])
    #expect(layersRenamingPath(model: mExp) == [0, 1, 0])
    #expect(Set(layersPanelSelection(model: mExp)) == [[0, 1]])
    mExp.undo()
    #expect(layersCollapsedPaths(model: mExp) == [[0, 1]])
    #expect(mExp.layersIsolationStack == [[0], [0, 1]])
    #expect(layersRenamingPath(model: mExp) == [0, 1, 0])
    #expect(Set(layersPanelSelection(model: mExp)) == [[0, 1]])
    mExp.redo()
    #expect(layersCollapsedPaths(model: mExp) == [[0, 1]])
    #expect(mExp.layersIsolationStack == [[0], [0, 1]])
    #expect(layersRenamingPath(model: mExp) == [0, 1, 0])
    #expect(Set(layersPanelSelection(model: mExp)) == [[0, 1]])
}

/// A compound before a group that holds another: the first one's two parts push
/// the group on, and the second one's parts are selected where they lie.
@Test func aCompoundBeforeAGroupThatHoldsAnotherSelectsEveryPart() {
    let red = Fill(color: .rgb(r: 1.0, g: 0.0, b: 0.0, a: 1.0))
    func rect(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 20, height: 20, fill: red)) }
    for expand in [false, true] {
        let layer = Layer(name: "L1", children: [rect(0), rect(40), .group(Group(children: [rect(80), rect(120)]))])
        let model = Model(document: Document(layers: [layer], selection: [.all([0, 0]), .all([0, 1])]))
        let controller = Controller(model: model)
        controller.makeCompoundShape()
        controller.setSelection([.all([0, 1, 0]), .all([0, 1, 1])])
        controller.makeCompoundShape()
        controller.setSelection([.all([0, 0]), .all([0, 1, 0])])
        if expand { controller.expandCompoundShape() } else { controller.releaseCompoundShape() }
        // Release gives two parts for each, Expand one.
        #expect(model.document.selectedPaths
                == (expand ? [[0, 0], [0, 1, 0]] : [[0, 0], [0, 1], [0, 2, 0], [0, 2, 1]]))
    }
}
