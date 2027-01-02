import Foundation
import Testing
@testable import JasLib

// The Edit / Object model verbs: since 2026-10-25 none has a native table; the
// menu runs each one's declared action (`MenuActions.yamlVerbs`), as the
// engine's door and the web menu do (Rust `menu_native` keeps only the
// clipboard and Delete laws).

@Test func everyMenuModelVerbRunsItsYaml() {
    #expect(MenuActions.yamlVerbs == ["unlock_all", "hide_selection", "show_all", "lock", "select_all",
                                      "group", "ungroup", "ungroup_all", "simplify", "outline_stroke", "make_instance", "promote_to_concept",
                                      "undo", "redo"])
}

// Make Instance runs its YAML (`snapshot` + `doc.make_instance`): an offset
// reference to the ONE selected element, selected, as ONE undo step; with two
// selected it changes nothing.
@Test func makeInstanceRunsItsYamlAsOneUndoStep() {
    let model = Model()
    let r = { (x: Double) in Element.rect(Rect(x: x, y: 0, width: 10, height: 10)) }
    model.setDocumentForTest(Document(layers: [Layer(children: [r(0), r(20)])], selectedLayer: 0,
                                      selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 1])]))
    LayersPanel.dispatchYamlAction("make_instance", model: model)
    #expect(model.document.layers[0].children.count == 2, "two selected: nothing")
    #expect(!model.canUndo, "and no undo step")
    model.setDocumentForTest(Document(layers: [Layer(children: [r(0), r(20)])], selectedLayer: 0,
                                      selection: [ElementSelection.all([0, 0])]))
    LayersPanel.dispatchYamlAction("make_instance", model: model)
    #expect(model.document.layers[0].children.count == 3, "the reference is added")
    #expect(Set(model.document.selection.map(\.path)) == Set([[0, 2]]), "and selected")
    model.undo()
    #expect(model.document.layers[0].children.count == 2, "ONE undo removes it")
    #expect(!model.canUndo, "it was one step")
}

// Group, Ungroup and Ungroup All run their YAML (`snapshot` + `doc.op`) from
// the menu: each ONE undo step, as the native table made them with `withTxn`.
@Test func theGroupVerbsRunTheirYamlAndAreEachOneUndoStep() {
    let model = Model()
    let r = { (x: Double) in Element.rect(Rect(x: x, y: 0, width: 10, height: 10)) }
    model.setDocumentForTest(Document(layers: [Layer(children: [r(0), r(20)])], selectedLayer: 0,
                                      selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 1])]))
    let isGroup = { (m: Model) in m.document.layers[0].children.map { if case .group = $0 { true } else { false } } }
    LayersPanel.dispatchYamlAction("group", model: model)
    #expect(isGroup(model) == [true], "group")
    #expect(Set(model.document.selection.map(\.path)) == Set([[0, 0]]), "the group is selected")
    LayersPanel.dispatchYamlAction("ungroup", model: model)
    #expect(isGroup(model) == [false, false], "ungroup")
    #expect(Set(model.document.selection.map(\.path)) == Set([[0, 0], [0, 1]]), "its members are selected")
    model.undo()
    #expect(isGroup(model) == [true], "one undo restores ungroup")
    model.undo()
    #expect(isGroup(model) == [false, false], "one more restores group")
    model.setDocumentForTest(Document(layers: [Layer(children: [.group(Group(children: [r(0), r(20)]))])],
                                      selectedLayer: 0, selection: []))
    LayersPanel.dispatchYamlAction("ungroup_all", model: model)
    #expect(isGroup(model) == [false, false], "ungroup_all")
    model.undo()
    #expect(isGroup(model) == [true], "one undo restores ungroup_all")
    #expect(!model.canUndo, "ungroup_all was ONE step")
}

// The three verbs whose YAML is `doc.op` keep the native table's ONE undo step
// (it ran each under `withTxn`) on the route the menu now takes
// (`LayersPanel.dispatchYamlAction`). That dispatcher owns one transaction per
// action: a mutant deleting the YAML's `snapshot` SURVIVES here (driven
// 2026-10-25), while one deleting the `doc.op` reds the unlock below.
@Test func theDocOpVerbsAreEachOneUndoStep() {
    let model = Model()
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    model.setDocumentForTest(Document(layers: [Layer(name: "L", children: [r], locked: true)],
                                      selectedLayer: 0, selection: []))
    LayersPanel.dispatchYamlAction("unlock_all", model: model)
    #expect(Element.layer(model.document.layers[0]).isLocked == false, "unlocked")
    model.undo()
    #expect(Element.layer(model.document.layers[0]).isLocked == true, "one undo restores the lock")
}

// Select All runs its YAML (`doc.op: {op: select_all}`, no `snapshot`) from the
// menu, the canvas context menu and the FIFO channel: every visible, unlocked
// direct child of a layer, a group as one object, and NOT an undo step, as the
// native table it left made it.
@Test func selectAllRunsItsYamlAndIsNotAnUndoStep() {
    let model = Model()
    let r = { (x: Double, locked: Bool) in
        Element.rect(Rect(x: x, y: 0, width: 10, height: 10, locked: locked)) }
    let group = Element.group(Group(children: [r(40, true), r(60, false)]))
    model.setDocumentForTest(Document(layers: [
        Layer(name: "Locked", children: [r(0, false)], locked: true),
        Layer(name: "Open", children: [r(20, true), r(30, false), group]),
    ], selectedLayer: 1, selection: []))
    LayersPanel.dispatchYamlAction("select_all", model: model)
    #expect(Set(model.document.selection.map(\.path)) == Set([[1, 1], [1, 2]]),
            "the unlocked rect and the group as one; nothing locked")
    #expect(!model.canUndo, "selecting is not an edit")
}

// `doc.op` evaluates every field but `op` in the action's scope (STATUS-jas
// item 38 step 3b): a PATH value (the `__path__` marker) reaches the op layer as
// its index list, list and string params as themselves; each row verb is ONE
// undo step. Rust and the reference `doc_op_evaluates_its_fields_in_the_action_scope`.
@Test func docOpEvaluatesItsFieldsInTheActionScope() {
    let model = Model()
    let r = { (x: Double) in Element.rect(Rect(x: x, y: 0, width: 10, height: 10)) }
    model.setDocumentForTest(Document(layers: [Layer(name: "L", children: [r(0), r(20)])],
                                      selectedLayer: 0, selection: []))
    LayersPanel.dispatchYamlAction("toggle_element_lock", model: model,
                                   params: ["path": ["__path__": [0, 1]]])
    let kids = { model.document.layers[0].children }
    #expect(kids().map(\.isLocked) == [false, true], "a path value names the row")

    LayersPanel.dispatchYamlAction("confirm_rename", model: model,
                                   params: ["path": [0, 0], "name": "Sun"])
    #expect(kids()[0].name == "Sun", "a list param and a string param are evaluated")
    model.undo()
    #expect(kids()[0].name == nil, "the rename is one undo step")
    #expect(kids()[1].isLocked, "and only the rename")
}

/// Outline Stroke of the Object menu outlines what is drawn: a brushed stroke too,
/// by the brushes of the app's libraries. One step. Rust
/// `outline_stroke_in_the_object_menu_knows_the_brushes`.
@Test func outlineStrokeInTheObjectMenuKnowsTheBrushes() throws {
    let model = Model(document: svgToDocument("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:jas=\"urn:jas:1\"><path d=\"M0,0 L80,0\" fill=\"none\" stroke=\"#ff0000\" stroke-width=\"1\" jas:stroke-brush=\"default_brushes/round_10pt\"/></svg>"))
    LayersPanel.dispatchYamlAction("select_all", model: model)
    LayersPanel.dispatchYamlAction("outline_stroke", model: model)
    let b = try #require(model.document.layers[0].children.first).geometricBounds
    #expect(b.y < -3 && b.height > 6, "as thick as the brush, not as the plain stroke: \(b)")
    model.undo()
    #expect(!model.canUndo)
}

/// Simplify in the Object menu: a polygon of many short sides comes back with
/// curves, as one undo step; none when there is nothing to redraw (EDITING.md).
/// Rust `simplify_in_the_object_menu_is_one_step`.
@Test func simplifyInTheObjectMenuIsOneStep() {
    let round = (0..<40).map { i -> (Double, Double) in
        let a = Double(i) * Double.pi / 20.0
        return (100.0 + 50.0 * cos(a), 100.0 + 50.0 * sin(a))
    }
    let red = Fill(color: Color(r: 1, g: 0, b: 0))
    let square = Element.rect(Rect(x: 0, y: 0, width: 9, height: 9))
    let model = Model()
    model.setDocumentForTest(Document(layers: [Layer(children: [
        .polygon(Polygon(points: round, fill: red)), square])]))
    LayersPanel.dispatchYamlAction("select_all", model: model)
    LayersPanel.dispatchYamlAction("simplify", model: model)
    guard case .path(let p) = model.document.layers[0].children[0] else {
        Issue.record("\(model.document.layers[0].children[0])")
        return
    }
    #expect(p.d.count < 12, "\(p.d)")
    #expect(model.document.layers[0].children[1] == square, "all else stays")
    model.undo()
    guard case .polygon = model.document.layers[0].children[0] else {
        Issue.record("one undo brings the polygon back")
        return
    }
    #expect(!model.canUndo)
    // Nothing to redraw: no step.
    model.setDocumentForTest(Document(layers: [Layer(children: [square])]))
    LayersPanel.dispatchYamlAction("select_all", model: model)
    LayersPanel.dispatchYamlAction("simplify", model: model)
    #expect(!model.canUndo)
}
