import Testing
import Foundation
@testable import JasLib

// MARK: - buildActiveDocumentView

@Test func activeDocumentNilModelYieldsNoSelectionAndEmptyLayers() {
    let view = buildActiveDocumentView(model: nil)
    #expect(view["has_selection"] as? Bool == false)
    #expect(view["selection_count"] as? Int == 0)
    let selection = view["element_selection"] as? [Any]
    #expect(selection?.isEmpty == true)
    let topLevel = view["top_level_layers"] as? [Any]
    #expect(topLevel?.isEmpty == true)
    #expect(view["next_layer_name"] as? String == "Layer 1")
    #expect(view["new_layer_insert_index"] as? Int == 0)
    #expect(view["layers_panel_selection_count"] as? Int == 0)
}

@Test func activeDocumentEmptySelectionYieldsNoSelection() {
    let model = Model(document: Document(layers: [Layer(children: [])]))
    let view = buildActiveDocumentView(model: model)
    #expect(view["has_selection"] as? Bool == false)
    #expect(view["selection_count"] as? Int == 0)
    let selection = view["element_selection"] as? [Any]
    #expect(selection?.isEmpty == true)
}

@Test func activeDocumentSelectionCountMatchesSelectionLength() {
    let model = Model(document: Document(
        layers: [Layer(children: [])],
        selection: [
            ElementSelection.all([0]),
            ElementSelection.all([0, 1]),
            ElementSelection.all([0, 2]),
        ]
    ))
    let view = buildActiveDocumentView(model: model)
    #expect(view["has_selection"] as? Bool == true)
    #expect(view["selection_count"] as? Int == 3)
}

@Test func activeDocumentElementSelectionContainsPathMarkersInSortedOrder() {
    let model = Model(document: Document(
        layers: [Layer(children: [])],
        selection: [
            ElementSelection.all([0, 2]),
            ElementSelection.all([0]),
        ]
    ))
    let view = buildActiveDocumentView(model: model)
    let selection = view["element_selection"] as? [[String: Any]]
    #expect(selection?.count == 2)
    // Sorted lexicographically: [0] before [0, 2].
    let first = selection?[0]["__path__"] as? [Int]
    let second = selection?[1]["__path__"] as? [Int]
    #expect(first == [0])
    #expect(second == [0, 2])
}

@Test func activeDocumentSelectedConceptNullWithoutGenerated() {
    // No selection -> selected_concept is null. Concepts panel Slice 2 (A).
    let model = Model(document: Document(layers: [Layer(children: [])]))
    let view = buildActiveDocumentView(model: model)
    #expect(view["selected_concept"] is NSNull)
}

@Test func activeDocumentSelectedConceptPresentForSingleGenerated() {
    // With exactly one Generated instance selected, selected_concept is the
    // concept's param schema merged with the instance's current values.
    // Mirrors Rust active_document_view_selected_concept_present_for_single_generated.
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.placeConceptInstance(
        conceptId: "regular_polygon", params: ["sides": 6, "radius": 50], elemId: "g1")
    let view = buildActiveDocumentView(model: ctrl.model)
    let sc = view["selected_concept"] as? [String: Any]
    #expect(sc?["concept_id"] as? String == "regular_polygon")
    let plist = sc?["params"] as? [[String: Any]]
    let sides = plist?.first { $0["name"] as? String == "sides" }
    // The instance's current value (6) is carried on the schema entry.
    #expect((sides?["value"] as? Int) == 6)
    // operations (CONCEPTS.md §9): the concept's named edit verbs, so the panel
    // can render a button per operation.
    let ops = sc?["operations"] as? [[String: Any]]
    let ids = ops?.compactMap { $0["id"] as? String } ?? []
    #expect(ids.contains("add_side") && ids.contains("remove_side"),
            "selected_concept.operations lists the concept's verbs: \(ids)")
    // violations (CONCEPTS.md §11): valid params (sides 6, radius 50) => none.
    let vios = sc?["violations"] as? [[String: Any]]
    #expect(vios?.isEmpty == true, "a valid instance has no constraint violations")
}

@Test func activeDocumentSelectedConceptReportsConstraintViolations() {
    // CONCEPTS.md §11: a Generated whose params break an invariant surfaces the
    // violated constraint (id + message) in selected_concept.violations.
    // Mirrors Rust active_document_view_selected_concept_reports_constraint_violations.
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    // sides = 2 violates min_sides (needs >= 3); radius is fine.
    ctrl.placeConceptInstance(
        conceptId: "regular_polygon", params: ["sides": 2, "radius": 50], elemId: "g1")
    let view = buildActiveDocumentView(model: ctrl.model)
    let sc = view["selected_concept"] as? [String: Any]
    let vios = sc?["violations"] as? [[String: Any]]
    let ids = vios?.compactMap { $0["id"] as? String } ?? []
    #expect(ids == ["min_sides"], "min_sides is flagged: \(ids)")
    let message = vios?.first?["message"] as? String ?? ""
    #expect(message.contains("at least 3 sides"),
            "the violation carries its human-readable message")
}

@Test func activeDocumentLayersRollupsPopulatedFromModel() {
    let layerA = Layer(name: "A", children: [])
    let layerB = Layer(name: "B", children: [])
    let model = Model(document: Document(layers: [layerA, layerB]))
    let view = buildActiveDocumentView(model: model)
    let topLevel = view["top_level_layers"] as? [[String: Any]]
    #expect(topLevel?.count == 2)
    #expect(topLevel?[0]["name"] as? String == "A")
    #expect(topLevel?[1]["name"] as? String == "B")
    // Layer names "A" and "B" don't collide with "Layer N", so next is "Layer 1".
    #expect(view["next_layer_name"] as? String == "Layer 1")
}

@Test func activeDocumentNextLayerNameSkipsExistingNames() {
    let model = Model(document: Document(layers: [
        Layer(name: "Layer 1", children: []),
        Layer(name: "Layer 2", children: []),
    ]))
    let view = buildActiveDocumentView(model: model)
    #expect(view["next_layer_name"] as? String == "Layer 3")
}

@Test func activeDocumentLayersPanelSelectionCountReflectsArgument() {
    let model = Model(document: Document(layers: [Layer(children: [])]))
    let view = buildActiveDocumentView(
        model: model,
        layersPanelSelection: [[0], [0, 2]]
    )
    #expect(view["layers_panel_selection_count"] as? Int == 2)
}

@Test func activeDocumentNewLayerInsertIndexAboveSelectedTopLevel() {
    let model = Model(document: Document(layers: [
        Layer(name: "A", children: []),
        Layer(name: "B", children: []),
        Layer(name: "C", children: []),
    ]))
    // Selected top-level index 1 → insert at 2 (one above)
    let view = buildActiveDocumentView(
        model: model,
        layersPanelSelection: [[1]]
    )
    #expect(view["new_layer_insert_index"] as? Int == 2)
    // Several: above the topmost of them, whatever the order of the selection.
    let several = buildActiveDocumentView(model: model, layersPanelSelection: [[1], [0]])
    #expect(several["new_layer_insert_index"] as? Int == 2)
}

// W2b-13b, fork F-I. Expand's predicate holds for a COMPOUND SHAPE and for no
// other Live kind. A symbol reference, a recorded element and a generated
// element are `.live` too, and the old predicate enabled Expand for all of
// them. Mirrors Rust's `boolean_host::selection_has_compound_shape`.
@Test func activeDocumentCompoundPredicateHoldsForACompoundShapeOnly() {
    func predicate(_ child: Element, selecting path: [Int] = [0, 0]) -> Bool? {
        let model = Model(document: Document(
            layers: [Layer(children: [child])],
            selection: [ElementSelection.all(path)]
        ))
        return buildActiveDocumentView(model: model)["selection_has_compound_shape"] as? Bool
    }
    let compound = Element.live(.compoundShape(CompoundShape(
        operation: .union,
        operands: [.rect(Rect(x: 0, y: 0, width: 10, height: 10)),
                   .rect(Rect(x: 5, y: 0, width: 10, height: 10))],
        name: "cs", id: "cs-1")))
    #expect(predicate(compound) == true)
    let others: [(String, Element)] = [
        ("reference", .live(.reference(ReferenceElem(target: ElementRef("r1"), name: "ref", id: "ref-1")))),
        ("recorded", .live(.recorded(RecordedElem(ops: [], inputs: [], name: "rec", id: "rec-1")))),
        ("generated", .live(.generated(GeneratedElem(conceptId: "c1", params: [:], name: "gen", id: "gen-1")))),
    ]
    for (name, element) in others {
        #expect(predicate(element) == false, "\(name) is not a compound shape")
    }
    #expect(predicate(.rect(Rect(x: 0, y: 0, width: 1, height: 1))) == false)
    // A stale selection path is false, never a crash.
    #expect(predicate(compound, selecting: [0, 7]) == false)
}

/// The menu's Release and Expand reach through groups and pass over what is
/// locked: they can be chosen exactly when they would do something. Mirrors
/// `the_menus_compound_rows_go_by_what_they_would_take_apart`.
@Test func theMenusCompoundRowsGoByWhatTheyWouldTakeApart() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let compound = Element.live(.compoundShape(CompoundShape(
        operation: .union, operands: [rect, .rect(Rect(x: 5, y: 0, width: 10, height: 10))], name: nil)))
    func group(_ e: Element) -> Element { .group(Group(children: [e])) }
    for (name, element, holds) in [
        ("a rect", rect, false), ("a compound shape", compound, true),
        ("one in a group", group(compound), true), ("one in a group in a group", group(group(compound)), true),
        ("a locked one", compound.withLocked(true), false), ("a locked one in a group", group(compound.withLocked(true)), false),
        ("one in a locked group", group(compound).withLocked(true), false),
    ] {
        let model = Model(document: Document(layers: [Layer(children: [element])], selection: [ElementSelection.all([0, 0])]))
        #expect(buildActiveDocumentView(model: model)["selection_holds_compound_shape"] as? Bool == holds, "\(name)")
        let before = model.document.layers
        Controller(model: model).expandCompoundShape()
        #expect((model.document.layers != before) == holds, "\(name): Expand does something exactly then")
    }
}

// The per-document recent colours are `active_document.recent_colors`
// (runtime_contexts.yaml), read by the Color and Swatches panels. Until
// 2026-10-12 they were a panel key, mirrored into each panel by a bridge.
@Test func activeDocumentPublishesTheModelsRecentColours() {
    #expect((buildActiveDocumentView(model: nil)["recent_colors"] as? [String]) == [],
            "no document: an empty list, never absent")
    let model = Model()
    model.recentColors = ["#112233", "#445566"]
    #expect((buildActiveDocumentView(model: model)["recent_colors"] as? [String])
            == ["#112233", "#445566"])
}

// `set_active_color` pushes onto `active_document.recent_colors`, which the
// app holds on the model. Dispatched with nothing selected, as a menu does.
@Test func setActiveColorPushesTheRecentColourOntoTheModel() {
    let model = Model()
    model.recentColors = []
    LayersPanel.dispatchYamlAction(
        "set_active_color", model: model, params: ["color": "#ff0000"])
    #expect(model.recentColors.first == "#ff0000",
            "the recent colour must land on the model: \(model.recentColors)")
}

// One form, `#rrggbb` lowercase (runtime_contexts.yaml): a native commit
// pushed bare `rrggbb` and the YAML route `#rrggbb`, so `unique` kept both.
@Test func recentColoursHoldOneFormWhateverTheSpelling() {
    let model = Model()
    model.recentColors = []
    ColorPanel.pushRecentColor("AbCdEf", model: model)
    #expect(model.recentColors == ["#abcdef"])
    ColorPanel.pushRecentColor("#ABCDEF", model: model)
    #expect(model.recentColors == ["#abcdef"], "one colour, one entry: \(model.recentColors)")
}

/// `close_tab` asks `active_document.is_modified` and passes
/// `active_document.filename` to Save Changes, so the view publishes the
/// document's save state as the menu context does: the name the tab shows, and
/// whether it has been saved. Mirrors Rust
/// `the_active_document_view_publishes_the_save_state`.
@Test func activeDocumentViewPublishesTheSaveState() {
    let model = Model(document: Document(layers: [Layer(children: [])]))
    let untitled = buildActiveDocumentView(model: model)
    #expect((untitled["filename"] as? String)?.hasPrefix("Untitled-") == true)
    #expect(untitled["has_filename"] as? Bool == false)
    #expect(untitled["is_modified"] as? Bool == false)
    model.filename = "drawing.svg"
    let named = buildActiveDocumentView(model: model)
    #expect(named["filename"] as? String == "drawing.svg")
    #expect(named["has_filename"] as? Bool == true)
    let none = buildActiveDocumentView(model: nil)
    #expect(none["filename"] as? String == "")
    #expect(none["has_filename"] as? Bool == false)
    #expect(none["is_modified"] as? Bool == false)
}

/// Row 854: a Transformed wrapper is not a container for Enter Isolation Mode
/// until isolating one has a design of its own. Twin of Rust's
/// `a_transformed_wrapper_is_not_a_container_or_a_group`.
@Test func aTransformedWrapperIsNotAContainerOrAGroup() {
    let w = TransformedElem(child: .rect(Rect(x: 0, y: 0, width: 10, height: 10)),
                            matrix: .scale(2, 2), scaleStrokes: false)
    let grp = Element.group(Group(children: [.rect(Rect(x: 0, y: 0, width: 5, height: 5))]))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [.live(.transformed(w)), grp])],
        selectedLayer: 0, selection: []))
    let v = buildActiveDocumentView(model: model, layersPanelSelection: [[0, 0]])
    #expect(v["layers_panel_selection_is_container"] as? Bool == false)
    #expect(v["layers_panel_selection_has_group"] as? Bool == false)
    let g = buildActiveDocumentView(model: model, layersPanelSelection: [[0, 1]])
    #expect(g["layers_panel_selection_is_container"] as? Bool == true, "control: a group")
}

/// `layers_panel_selection_groupable` (row 402, `new_group`'s `enabled_when`):
/// true when the Layers-panel selection is non-empty, no path in it has
/// length 1 (top level holds layers only), and every path has the same parent
/// (the path without its last index). Each false row below is false for ONE
/// of those three reasons, so dropping any one clause turns its own rows
/// true; `[[0, 0], [1, 0]]` has equal depths and different parents, so a
/// depth comparison standing in for the parent one is caught too. Twin of the
/// reference's and Rust's builders.
@Test func layersPanelSelectionGroupableIsOneParentBelowTopLevel() {
    let inner = Element.rect(Rect(x: 20, y: 0, width: 10, height: 10))
    let model = Model(document: Document(
        layers: [
            Layer(name: "L0", children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10)),
                                         .group(Group(children: [inner]))]),
            Layer(name: "L1", children: [.rect(Rect(x: 40, y: 0, width: 10, height: 10))]),
        ],
        selectedLayer: 0, selection: []))
    let rows: [([[Int]], Bool, String)] = [
        ([[0, 0], [0, 1]], true, "two siblings in one layer"),
        ([[0, 1, 0]], true, "one element inside a group"),
        ([[0, 0]], true, "one element in a layer"),
        ([], false, "nothing selected"),
        ([[0]], false, "a top-level layer"),
        ([[0], [1]], false, "two top-level layers: one parent, but top level"),
        ([[0, 0], [0, 1, 0]], false, "different parents, different depths"),
        ([[0, 0], [1, 0]], false, "different parents, the same depth"),
        ([[]], false, "the root path (length 0): not below top level"),
    ]
    for (selection, want, why) in rows {
        let v = buildActiveDocumentView(model: model, layersPanelSelection: selection)
        #expect(v["layers_panel_selection_groupable"] as? Bool == want, "\(why): \(selection)")
    }
    // No document: present and false, never absent (a declared field no
    // port builds reads as null).
    let none = buildActiveDocumentView(model: nil, layersPanelSelection: [[0, 0], [0, 1]])
    #expect(none["layers_panel_selection_groupable"] as? Bool == false, "no document")
}

// Row 424. With no document the view still carries `paragraph_wrappers`, as
// the spec says ("With no paragraph selected every field is its default",
// runtime_contexts.yaml) and as the reference builds it: the Paragraph panel
// menu's Justification… and Hyphenation… have no document guard, and their
// `init:` reads these nineteen fields. The expectation is DERIVED: a document
// with nothing selected reads the defaults by another path, which the shared
// corpus's `*_with_nothing_selected_shows_the_defaults` cases pin.
@Test func activeDocumentNilModelCarriesTheParagraphWrapperDefaults() {
    let none = buildActiveDocumentView(model: nil)["paragraph_wrappers"] as? [String: Any]
    let empty = buildActiveDocumentView(model: Model(document: Document(layers: [Layer(children: [])])))["paragraph_wrappers"] as? [String: Any]
    #expect(empty?.count == 19, "the control: a document with nothing selected reads all nineteen")
    #expect(none != nil, "no document: present, never absent")
    #expect(none.map { NSDictionary(dictionary: $0) } == empty.map { NSDictionary(dictionary: $0) },
            "no document: the same nineteen defaults as a document with nothing selected")
}
