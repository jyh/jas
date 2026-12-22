import Testing
import Foundation
@testable import JasLib

/// OP_LOG.md §9 — production-route proofs that the PANEL / MENU production
/// handlers for the verb33 verbs journal a real op through the shared `opApply`
/// dispatcher (the same path the tool gestures already use). Mirrors Rust's
/// `production_route_*` tests in `jas_dioxus/src/interpreter/renderer.rs`.
///
/// Each test drives the REAL Swift production handler (the LayersPanel platform-
/// effect registry via `LayersPanel.dispatchYamlAction`, or the tool-effect
/// registry via `buildYamlToolEffects`) against a real `Model`, then asserts:
///   (1) the committed Transaction journals the expected verb op(s) with the
///       RESOLVED params (the production eval → literal path, NOT the YAML expr
///       string) and the right targets;
///   (2) the transaction carries the action name (`nameTxn`);
///   (3) ZERO behavior change: the live document is exactly what the direct
///       mutator produced before routing, AND replaying the journal from the
///       pre-edit document is byte-identical to the live document
///       (checkpoint_equivalence);
///   (4) the snapshot/undo bracket still works (one undo step round-trips).
///
/// These complement the operations-fixture proofs (CrossLanguageTests), which
/// drive `opApply` directly via the harness — here we prove the PRODUCTION
/// gesture reaches the same dispatcher.

// MARK: - Shared helpers

/// Replay the whole journal onto a fresh model seeded from `preDoc` and
/// byte-compare to the live document — the checkpoint_equivalence gate.
private func assertCheckpointEquivalence(_ model: Model, preDoc: Document) {
    let snapshotDoc = documentToTestJson(model.document)
    let replay = Model(document: preDoc)
    let controller = Controller(model: replay)
    for t in model.journal {
        for o in t.ops {
            var op = o.params
            op["op"] = o.op
            // S3: journals only contain succeeded ops, so replay must succeed.
            let result = opApply(replay, controller, op)
            #expect(result == nil,
                "journal replay: op '\(o.op)' errored (\(String(describing: result)))")
        }
    }
    let replayDoc = documentToTestJson(replay.document)
    #expect(replayDoc == snapshotDoc,
            "checkpoint_equivalence: journal replay == snapshot path")
}

/// Build a Model carrying two artboards with known ids ("ab1", "ab2") so the
/// production artboard verbs have something to write.
private func makeModelWithTwoArtboards() -> Model {
    let doc = Document(
        layers: [Layer(name: "A", children: [], visibility: .preview)],
        selectedLayer: 0,
        selection: [],
        artboards: [Artboard.defaultWithId("ab1"), Artboard.defaultWithId("ab2")]
    )
    return Model(document: doc)
}

// MARK: - Print-config setters (8 verbs)

@Test func productionRouteJournalsPrintConfigSetter() {
    let model = Model(document: Document(layers: [
        Layer(name: "A", children: [], visibility: .preview),
    ]))
    let preDoc = model.document
    let before = model.journal.count

    // Mirror document_setup_confirm: a `snapshot` opens the txn, then the
    // field setter runs through the production handler. dispatchYamlAction owns
    // + names + commits the transaction.
    LayersPanel.dispatchYamlAction(
        "document_setup_confirm",
        model: model,
        params: [
            "bleed_top": 0, "bleed_right": 0, "bleed_bottom": 0, "bleed_left": 0,
            "bleed_uniform": true,
            "show_images_outline": false,
            "highlight_substituted_glyphs": false,
            "grid_size": 42,
        ]
    )

    // (1a) exactly one new, named transaction.
    #expect(model.journal.count == before + 1,
            "the print-config action commits one transaction")
    guard let txn = model.journal.last else {
        Issue.record("a committed transaction"); return
    }
    #expect(txn.name == "document_setup_confirm",
            "the transaction is named with its action verb")
    // (1b) it journals at least the grid_size op with the RESOLVED literal.
    // (document_setup_confirm chains many field sets; the no-net-change ones are
    // dropped by the commit-time no-op rule, so the surviving op is grid_size.)
    let gridOp = txn.ops.first { ($0.params["field"] as? String) == "grid_size" }
    guard let op = gridOp else {
        Issue.record("a grid_size set_document_setup_field op was journaled"); return
    }
    #expect(op.op == "set_document_setup_field", "the journaled verb")
    // The param value is the RESOLVED literal 42, not an expr string.
    #expect((op.params["value"] as? NSNumber)?.doubleValue == 42.0,
            "the journaled value is the RESOLVED literal")
    // (1c) document-global config ⇒ empty targets.
    #expect(op.targets.isEmpty, "print-config ops carry empty targets")
    // The mutation actually landed.
    #expect(model.document.documentSetup.gridSize == 42.0,
            "grid_size was set on the live document")

    assertCheckpointEquivalence(model, preDoc: preDoc)

    // (4) undo round-trips in ONE step.
    model.undo()
    #expect(model.document.documentSetup.gridSize == preDoc.documentSetup.gridSize,
            "undo restores the pre-edit grid_size")
}

/// Row 675 (Item 36a): JSONSerialization literal `0` and `1` in LayersPanel's
/// `doc.set_artboard_field`, `doc.set_document_setup_field`, `doc.create_artboard`,
/// and `doc.set_artboard_options_field` must stay numbers (never misclassified as
/// `.bool`), and JSON `true`/`false` must stay bools (never `.number`).
@Test func layersPanelJsonLiteralZeroAndOneAreNumbersNotBools() throws {
    func parseJsonObj(_ s: String) throws -> [String: Any] {
        try #require(try JSONSerialization.jsonObject(with: Data(s.utf8)) as? [String: Any])
    }
    let model = makeModelWithTwoArtboards()
    let effects = LayersPanel.layersPanelPlatformEffects(model: model, onCloseDialog: nil)
    let setAb = try #require(effects["doc.set_artboard_field"])
    let setSetup = try #require(effects["doc.set_document_setup_field"])
    let createAb = try #require(effects["doc.create_artboard"])
    let setAbOpt = try #require(effects["doc.set_artboard_options_field"])

    // Move ab1.x to 50 first so setting x = 0 and x = 1 are observable changes.
    _ = setAb(try parseJsonObj(#"{"id":"'ab1'","field":"x","value":50}"#), [:], model.stateStore)
    #expect(model.document.artboards[0].x == 50.0)
    _ = setAb(try parseJsonObj(#"{"id":"'ab1'","field":"x","value":0}"#), [:], model.stateStore)
    #expect(model.document.artboards[0].x == 0.0, "JSON literal 0 must set ab1.x = 0")
    _ = setAb(try parseJsonObj(#"{"id":"'ab1'","field":"x","value":1}"#), [:], model.stateStore)
    #expect(model.document.artboards[0].x == 1.0, "JSON literal 1 must set ab1.x = 1")
    // JSON true must NOT set numeric x.
    _ = setAb(try parseJsonObj(#"{"id":"'ab1'","field":"x","value":true}"#), [:], model.stateStore)
    #expect(model.document.artboards[0].x == 1.0, "JSON literal true must not alter ab1.x")

    // Print-config handler: bleed_top 5 -> 0 -> 1.
    _ = setSetup(try parseJsonObj(#"{"field":"bleed_top","value":5}"#), [:], model.stateStore)
    #expect(model.document.documentSetup.bleedTop == 5.0)
    _ = setSetup(try parseJsonObj(#"{"field":"bleed_top","value":0}"#), [:], model.stateStore)
    #expect(model.document.documentSetup.bleedTop == 0.0, "JSON literal 0 must set bleed_top = 0")
    _ = setSetup(try parseJsonObj(#"{"field":"bleed_top","value":1}"#), [:], model.stateStore)
    #expect(model.document.documentSetup.bleedTop == 1.0, "JSON literal 1 must set bleed_top = 1")

    // create_artboard: JSON true for bool field must stay bool (not 1.0), and JSON 1 for x stays 1.0.
    _ = createAb(try parseJsonObj(#"{"x":1,"y":0,"show_center_mark":true}"#), [:], model.stateStore)
    let created = try #require(model.document.artboards.last)
    #expect(created.x == 1.0 && created.y == 0.0)
    #expect(created.showCenterMark == true, "JSON true in create_artboard must set showCenterMark = true")

    // set_artboard_options_field: JSON 1 must NOT set a boolean option to true.
    let beforeFade = model.document.artboardOptions.fadeRegionOutsideArtboard
    _ = setAbOpt(try parseJsonObj(#"{"field":"fade_region_outside_artboard","value":1}"#), [:], model.stateStore)
    #expect(model.document.artboardOptions.fadeRegionOutsideArtboard == beforeFade,
            "JSON literal 1 must not toggle fade_region_outside_artboard")
}

/// Regression for Item 36(a): `set_selection_fill` ignores JSON `opacity: true`
/// (preserving existing opacity instead of treating `true` as `1.0`) while
/// accepting JSON `opacity: 0` and `opacity: 1`.
@Test func opApplySetSelectionFillRejectsJsonBoolOpacity() throws {
    func parseJsonObj(_ s: String) throws -> [String: Any] {
        try #require(try JSONSerialization.jsonObject(with: Data(s.utf8)) as? [String: Any])
    }
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10,
                                 fill: Fill(color: Color(r: 0, g: 0, b: 0), opacity: 0.5)))
    let model = Model(document: Document(layers: [Layer(name: "L", children: [rect], visibility: .preview)],
                                         selection: [.all([0, 0])]))
    let ctrl = Controller(model: model)

    _ = opApply(model, ctrl, try parseJsonObj(##"{"op":"set_selection_fill","color":"#00aa00","opacity":true}"##))
    if case .rect(let r) = model.document.layers[0].children[0] {
        #expect(r.fill?.opacity == 0.5, "JSON opacity: true must not overwrite opacity to 1.0")
    } else {
        Issue.record("expected rect")
    }

    _ = opApply(model, ctrl, try parseJsonObj(##"{"op":"set_selection_fill","color":"#00aa00","opacity":0}"##))
    if case .rect(let r) = model.document.layers[0].children[0] {
        #expect(r.fill?.opacity == 0.0, "JSON opacity: 0 must set opacity to 0.0")
    } else {
        Issue.record("expected rect")
    }

    _ = opApply(model, ctrl, try parseJsonObj(##"{"op":"set_selection_fill","color":"#00aa00","opacity":1}"##))
    if case .rect(let r) = model.document.layers[0].children[0] {
        #expect(r.fill?.opacity == 1.0, "JSON opacity: 1 must set opacity to 1.0")
    } else {
        Issue.record("expected rect")
    }
}

@Test func productionRouteJournalsPrintPreferencesSetter() {
    let model = Model(document: Document(layers: [
        Layer(name: "A", children: [], visibility: .preview),
    ]))
    let preDoc = model.document
    let before = model.journal.count

    // Drive a single print-preferences field setter through the production
    // registry. Use a synthetic action carrying exactly one field set so the
    // journaled op is unambiguous.
    LayersPanel.runEffectsForTest(
        actionName: "print_dialog_done",
        effects: [
            "snapshot",
            ["doc.set_print_preferences_field": ["field": "copies", "value": "7"]],
        ],
        model: model
    )

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else {
        Issue.record("a committed transaction"); return
    }
    #expect(txn.name == "print_dialog_done")
    #expect(txn.ops.count == 1, "exactly one print-prefs op journaled")
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "set_print_preferences_field")
    #expect(op.params["field"] as? String == "copies")
    #expect((op.params["value"] as? NSNumber)?.doubleValue == 7.0,
            "the RESOLVED literal, not the YAML expr")
    #expect(op.targets.isEmpty)

    assertCheckpointEquivalence(model, preDoc: preDoc)
    // (4) undo round-trips in ONE step (the snapshot/undo bracket still works).
    model.undo()
    #expect(model.document.printPreferences.copies == preDoc.printPreferences.copies,
            "undo restores the pre-edit copies")
}

// MARK: - Artboard setters / minting / reorder (7 verbs)

@Test func productionRouteJournalsSetArtboardField() {
    let model = makeModelWithTwoArtboards()
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.runEffectsForTest(
        actionName: "artboard_options_confirm",
        effects: [
            "snapshot",
            ["doc.set_artboard_field": ["id": "'ab2'", "field": "x", "value": "100"]],
        ],
        model: model
    )

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "artboard_options_confirm")
    #expect(txn.ops.count == 1, "exactly one artboard op journaled")
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "set_artboard_field")
    #expect(op.params["id"] as? String == "ab2", "the resolved artboard id")
    #expect(op.params["field"] as? String == "x")
    #expect((op.params["value"] as? NSNumber)?.doubleValue == 100.0,
            "the RESOLVED literal")
    #expect(op.targets == ["ab2"], "targets carry the written artboard id")
    // Mutation landed.
    let ab2 = model.document.artboards.first { $0.id == "ab2" }!
    #expect(ab2.x == 100.0)

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.artboards.first { $0.id == "ab2" }!.x == preDoc.artboards[1].x)
}

@Test func productionRouteJournalsSetArtboardOptionsFieldEmptyTargets() {
    let model = makeModelWithTwoArtboards()
    let preDoc = model.document

    // Default is true; set false so it is a real change (a no-net-change txn
    // would be dropped by the commit-time no-op rule).
    LayersPanel.runEffectsForTest(
        actionName: "artboard_options_confirm",
        effects: [
            "snapshot",
            ["doc.set_artboard_options_field":
                ["field": "fade_region_outside_artboard", "value": "false"]],
        ],
        model: model
    )

    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.ops.count == 1)
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "set_artboard_options_field")
    #expect(op.params["field"] as? String == "fade_region_outside_artboard")
    #expect((op.params["value"] as? NSNumber)?.isBool == true)
    #expect((op.params["value"] as? NSNumber)?.boolValue == false)
    #expect(op.targets.isEmpty, "options field is document-global ⇒ empty targets")
    #expect(model.document.artboardOptions.fadeRegionOutsideArtboard == false)

    assertCheckpointEquivalence(model, preDoc: preDoc)
}

@Test func productionRouteJournalsDeleteArtboardById() {
    let model = makeModelWithTwoArtboards()
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.runEffectsForTest(
        actionName: "delete_artboard_from_dialog",
        effects: [
            "snapshot",
            ["doc.delete_artboard_by_id": "'ab1'"],
        ],
        model: model
    )

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.ops.count == 1)
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "delete_artboard_by_id")
    #expect(op.params["id"] as? String == "ab1")
    #expect(op.targets == ["ab1"], "delete targets carry the deleted id")
    #expect(model.document.artboards.count == 1)
    #expect(model.document.artboards[0].id == "ab2")

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.artboards.count == 2)
}

@Test func productionRouteJournalsCreateArtboard() {
    let model = makeModelWithTwoArtboards()
    let preDoc = model.document

    LayersPanel.runEffectsForTest(
        actionName: "new_artboard",
        effects: [
            "snapshot",
            ["doc.create_artboard": ["x": "0", "y": "0", "width": "100", "height": "100"]],
        ],
        model: model
    )

    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.ops.count == 1)
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "create_artboard")
    // VALUE-IN-OP: the id is minted ONCE in production and journaled as a literal.
    let mintedId = op.params["id"] as? String
    #expect(mintedId != nil && !(mintedId!.isEmpty), "the minted id is journaled as a literal")
    #expect(op.targets == [mintedId!], "targets carry the new artboard id")
    #expect(model.document.artboards.count == 3)
    #expect(model.document.artboards[2].id == mintedId)

    // checkpoint_equivalence: replay reads the recorded id VERBATIM (never re-mints).
    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.artboards.count == 2)
}

@Test func productionRouteJournalsDuplicateArtboard() {
    let model = makeModelWithTwoArtboards()
    let preDoc = model.document

    LayersPanel.runEffectsForTest(
        actionName: "duplicate_artboards",
        effects: [
            "snapshot",
            ["doc.duplicate_artboard": "'ab1'"],
        ],
        model: model
    )

    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.ops.count == 1)
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "duplicate_artboard")
    #expect(op.params["id"] as? String == "ab1", "the resolved source id")
    let newId = op.params["new_id"] as? String
    #expect(newId != nil && !(newId!.isEmpty), "the minted new_id is a journaled literal")
    // The derived name is journaled as a literal (replay never re-derives).
    #expect(op.params["name"] as? String != nil, "the derived name is a journaled literal")
    #expect(op.targets == [newId!], "targets carry the new id")
    #expect(model.document.artboards.count == 3)

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.artboards.count == 2)
}

@Test func productionRouteJournalsMoveArtboardsUp() {
    let model = makeModelWithTwoArtboards()
    let preDoc = model.document

    // Move ab2 (index 1) up.
    LayersPanel.runEffectsForTest(
        actionName: "move_artboard_up",
        effects: [
            "snapshot",
            ["doc.move_artboards_up": "['ab2']"],
        ],
        model: model
    )

    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.ops.count == 1)
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "move_artboards_up")
    #expect((op.params["ids"] as? [Any])?.compactMap { $0 as? String } == ["ab2"])
    #expect(op.targets == ["ab2"], "targets carry the moved ids")
    #expect(model.document.artboards.map(\.id) == ["ab2", "ab1"])

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.artboards.map(\.id) == ["ab1", "ab2"])
}

// MARK: - Structural tree-mutation verbs

@Test func productionRouteNewGroupJournalsOneWrapInGroup() {
    let children: [Element] = [
        .rect(Rect(x: 0, y: 0, width: 10, height: 10)),
        .rect(Rect(x: 20, y: 0, width: 10, height: 10)),
        .rect(Rect(x: 40, y: 0, width: 10, height: 10)),
    ]
    let model = Model(document: Document(layers: [Layer(name: "L", children: children)]))
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.dispatchYamlAction("new_group", model: model,
                                   panelSelection: [[0, 0], [0, 1]])

    #expect(model.journal.count == before + 1, "one transaction")
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "new_group")
    #expect(txn.ops.count == 1, "one wrap_in_group op")
    #expect(txn.ops.first?.op == "wrap_in_group")
    // Mutation landed: layer has 2 children (group + trailing rect).
    #expect(model.document.layers[0].children.count == 2)
    guard case .group = model.document.layers[0].children[0] else {
        Issue.record("expected a group at children[0]"); return
    }

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers[0].children.count == 3)
}

@Test func productionRouteCollectInNewLayerJournalsWrapInLayer() {
    let model = Model(document: Document(layers: [
        Layer(name: "Layer 1", children: []),
        Layer(name: "Layer 2", children: []),
        Layer(name: "Layer 3", children: []),
    ]))
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.dispatchYamlAction("collect_in_new_layer", model: model,
                                   panelSelection: [[0], [2]])

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "collect_in_new_layer")
    #expect(txn.ops.count == 1, "one wrap_in_layer op")
    guard let op = txn.ops.first else { Issue.record("at least one op"); return }
    #expect(op.op == "wrap_in_layer")
    // CRITICAL: the name is the RESOLVED literal (the live next_layer_name),
    // NOT the YAML expr string — replay must not re-derive a colliding name.
    #expect(op.params["name"] as? String == "Layer 4",
            "the journaled name is the RESOLVED literal")
    #expect(model.document.layers.count == 2)
    #expect(model.document.layers[1].name == "Layer 4")

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers.count == 3)
}

@Test func productionRouteFlattenArtworkJournalsUnpackGroupAt() {
    let inner: [Element] = [
        .rect(Rect(x: 0, y: 0, width: 10, height: 10)),
        .rect(Rect(x: 20, y: 0, width: 10, height: 10)),
    ]
    let group = Element.group(Group(children: inner))
    let model = Model(document: Document(layers: [Layer(name: "L", children: [group])]))
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.dispatchYamlAction("flatten_artwork", model: model,
                                   panelSelection: [[0, 0]])

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "flatten_artwork")
    #expect(txn.ops.count == 1, "one unpack_group_at op")
    #expect(txn.ops.first?.op == "unpack_group_at")
    #expect(model.document.layers[0].children.count == 2)

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers[0].children.count == 1)
}

@Test func productionRouteDeleteLayerSelectionJournalsDeleteAt() {
    let model = Model(document: Document(layers: [
        Layer(name: "A", children: []),
        Layer(name: "B", children: []),
        Layer(name: "C", children: []),
    ]))
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.dispatchYamlAction("delete_layer_selection", model: model,
                                   panelSelection: [[0], [2]])

    #expect(model.journal.count == before + 1, "one transaction for the whole foreach")
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "delete_layer_selection")
    // foreach over reverse([[0],[2]]) → two delete_at ops in one txn.
    #expect(txn.ops.count == 2, "two delete_at ops journaled in one txn")
    for op in txn.ops {
        #expect(op.op == "delete_at")
    }
    #expect(model.document.layers.count == 1)
    #expect(model.document.layers[0].name == "B")

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers.count == 3)
}

@Test func productionRouteDuplicateLayerSelectionJournalsInsertAfter() {
    let model = Model(document: Document(layers: [
        Layer(name: "A", children: []),
        Layer(name: "B", children: []),
    ]))
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.dispatchYamlAction("duplicate_layer_selection", model: model,
                                   panelSelection: [[1]])

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "duplicate_layer_selection")
    #expect(txn.ops.count == 1, "one insert_after op")
    #expect(txn.ops.first?.op == "insert_after")
    #expect(model.document.layers.count == 3)

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers.count == 2)
}

@Test func productionRouteNewLayerJournalsInsertAt() {
    let model = Model(document: Document(layers: [
        Layer(name: "Layer 1", children: []),
    ]))
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.dispatchYamlAction("new_layer", model: model)

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "new_layer")
    #expect(txn.ops.count == 1, "one insert_at op")
    #expect(txn.ops.first?.op == "insert_at")
    #expect(model.document.layers.count == 2)
    #expect(model.document.layers[1].name == "Layer 2")

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers.count == 1)
}

// MARK: - delete_selection (orphan-confirm OK path)

@Test func productionRouteDeleteSelectionJournalsThroughOpApply() {
    // A document with a selected rect; the orphan-confirm OK action deletes it.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [rect])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))
    let preDoc = model.document
    let before = model.journal.count

    LayersPanel.runEffectsForTest(
        actionName: "delete_orphan_confirm_ok",
        effects: ["snapshot", "doc.delete_selection"],
        model: model
    )

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "delete_orphan_confirm_ok")
    #expect(txn.ops.count == 1)
    #expect(txn.ops.first?.op == "delete_selection")
    #expect(model.document.layers[0].children.isEmpty, "the selection was deleted")

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers[0].children.count == 1)
}

// MARK: - set_attr_on_selection (brush apply)

@Test func productionRouteSetAttrOnSelectionJournalsThroughOpApply() {
    // A selected Path (brushes apply to Paths only); apply_brush_to_selection
    // sets stroke_brush + clears overrides. The brush attrs are canonically-
    // invisible, so the no-op rule falls back to the structural element compare
    // to keep the txn.
    let path = Element.path(Path(d: [.moveTo(0, 0), .lineTo(10, 10)],
                                 stroke: Stroke(color: .black), fillRule: .nonzero))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [path])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))
    let preDoc = model.document
    let before = model.journal.count

    // Drive the REAL brush-apply effect list through the tool-effect registry
    // (the production registry that owns doc.set_attr_on_selection).
    let effects: [Any] = [
        ["doc.snapshot": [:]],
        ["doc.set_attr_on_selection": ["attr": "stroke_brush", "value": "'lib/calligraphic'"]],
        ["doc.set_attr_on_selection": ["attr": "stroke_brush_overrides", "value": "null"]],
    ]
    runEffects(effects, ctx: [:], store: model.stateStore,
               platformEffects: buildYamlToolEffects(model: model),
               model: model, actionName: "apply_brush_to_selection")

    #expect(model.journal.count == before + 1, "one transaction")
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "apply_brush_to_selection")
    // The first set is an effective change (sets the brush); the second
    // (clear overrides on an already-null override) is a no-op that journals
    // nothing — so exactly one op survives.
    let setOps = txn.ops.filter { $0.op == "set_attr_on_selection" }
    #expect(setOps.count >= 1, "the brush set journaled a set_attr_on_selection op")
    let op = setOps[0]
    #expect(op.params["attr"] as? String == "stroke_brush")
    #expect(op.params["value"] as? String == "lib/calligraphic",
            "the RESOLVED literal value")
    // The mutation landed.
    guard case .path(let p) = model.document.layers[0].children[0] else {
        Issue.record("expected path"); return
    }
    #expect(p.strokeBrush == "lib/calligraphic")

    assertCheckpointEquivalence(model, preDoc: preDoc)
    // Undo round-trips the brush attr.
    model.undo()
    guard case .path(let p2) = model.document.layers[0].children[0] else {
        Issue.record("expected path"); return
    }
    #expect(p2.strokeBrush == nil, "undo clears the brush")
}

@Test func productionRouteSetAttrOnSelectionComposesBrushIdByConcatenation() {
    // BRUSHAPPLY value-form law: a doc.set_attr_on_selection `value:` is a
    // PURE EXPRESSION composed by string concatenation
    // (`param.library + "/" + param.brush_slug`), NOT a {{}} template. A
    // literal-{{}} template (the pre-fix actions.yaml bug) would leave the
    // un-expanded string on the element.
    let path = Element.path(Path(d: [.moveTo(10, 10), .lineTo(100, 60)],
                                 stroke: Stroke(color: .black), fillRule: .nonzero))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [path])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))

    // The real apply_brush_to_selection effect list, driven through the
    // production tool-effect registry, with the tile's params in ctx.
    let effects: [Any] = [
        ["doc.snapshot": [:]],
        ["doc.set_attr_on_selection":
            ["attr": "stroke_brush",
             "value": "param.library + \"/\" + param.brush_slug"]],
        ["doc.set_attr_on_selection":
            ["attr": "stroke_brush_overrides", "value": "null"]],
    ]
    runEffects(effects,
               ctx: ["param": ["library": "default_brushes",
                               "brush_slug": "flat_10"]],
               store: model.stateStore,
               platformEffects: buildYamlToolEffects(model: model),
               model: model, actionName: "apply_brush_to_selection")

    guard case .path(let p) = model.document.layers[0].children[0] else {
        Issue.record("expected path"); return
    }
    #expect(p.strokeBrush == "default_brushes/flat_10",
            "the brush id is composed from the params, not the literal template")
}

@Test func productionRouteSetAttrOnSelectionClearJournalsThroughOpApply() {
    // remove_brush_from_selection sets stroke_brush -> null (CLEAR). The
    // production handler encodes a resolved-null value as the empty string;
    // the opApply arm reads a present-but-empty `value` as a CLEAR (nil).
    let path = Element.path(Path(d: [.moveTo(0, 0), .lineTo(10, 10)],
                                 stroke: Stroke(color: .black),
                                 strokeBrush: "lib/calligraphic", fillRule: .nonzero))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [path])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))
    let preDoc = model.document

    let effects: [Any] = [
        ["doc.snapshot": [:]],
        ["doc.set_attr_on_selection": ["attr": "stroke_brush", "value": "null"]],
    ]
    runEffects(effects, ctx: [:], store: model.stateStore,
               platformEffects: buildYamlToolEffects(model: model),
               model: model, actionName: "remove_brush_from_selection")

    guard let txn = model.journal.last else { Issue.record("txn"); return }
    let setOps = txn.ops.filter { $0.op == "set_attr_on_selection" }
    #expect(setOps.count == 1, "the clear journaled one set_attr_on_selection op")
    #expect(setOps.first?.params["attr"] as? String == "stroke_brush")
    // The resolved-null clear is encoded as the empty string in the op.
    #expect(setOps.first?.params["value"] as? String == "")
    guard case .path(let p) = model.document.layers[0].children[0] else {
        Issue.record("expected path"); return
    }
    #expect(p.strokeBrush == nil, "the brush was cleared")

    assertCheckpointEquivalence(model, preDoc: preDoc)
}

@Test func productionRouteBrushPromotesSelectedLineToPath() {
    // LINEPROMOTE (JYH 2026-07-25): applying a brush to a selected Line
    // PROMOTES it to a geometry-identical Path that carries the brush — the
    // "upgrade naturally" convention, mirroring the Rect→Polygon corner-drag
    // promotion. documentToTestJson omits strokeBrush, so the brush value +
    // the one-step undo are pinned HERE (the corpus gates the type flip +
    // geometry via the canonical JSON).
    let line = Element.line(Line(x1: 10, y1: 10, x2: 100, y2: 60,
                                 stroke: Stroke(color: .black),
                                 name: "my line", id: "line-7"))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [line])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))
    let preDoc = model.document

    let effects: [Any] = [
        ["doc.snapshot": [:]],
        ["doc.set_attr_on_selection":
            ["attr": "stroke_brush", "value": "'default_brushes/flat_10'"]],
        ["doc.set_attr_on_selection":
            ["attr": "stroke_brush_overrides", "value": "null"]],
    ]
    runEffects(effects, ctx: [:], store: model.stateStore,
               platformEffects: buildYamlToolEffects(model: model),
               model: model, actionName: "apply_brush_to_selection")

    guard case .path(let p) = model.document.layers[0].children[0] else {
        Issue.record("a brushed Line must become a Path"); return
    }
    #expect(p.strokeBrush == "default_brushes/flat_10")
    #expect(p.d == [.moveTo(10, 10), .lineTo(100, 60)],
            "geometry identical: MoveTo(x1,y1)+LineTo(x2,y2)")
    #expect(p.fill == nil, "a Line has no fill")
    #expect(p.id == "line-7", "identity (id) survives the promotion")
    #expect(p.name == "my line")

    assertCheckpointEquivalence(model, preDoc: preDoc)
    // A single undo restores the Line.
    model.undo()
    guard case .line = model.document.layers[0].children[0] else {
        Issue.record("a single undo restores the Line"); return
    }
}

// MARK: - Concept-pack ops (place_concept_instance / set_concept_param)

@Test func productionRouteConceptOpsReplayIsDeterministic() {
    // CONCEPTS.md §7 — the concept-pack ops journal + replay byte-identically.
    // `place_concept_instance` appends a value-in-op `Generated` element (concept
    // id + resolved default params + minted id); `set_concept_param` tunes one
    // param of the `Generated` at `path`. Every operand is value-in-op, so the
    // journal replays to the SAME document the live edit produced (the
    // checkpoint_equivalence gate) — even though the registry the defaults came
    // from is never consulted on replay. Mirrors Rust's
    // `operation_concept_ops_replay_is_deterministic`.
    //
    // Base doc = one layer + one rect (the Swift analogue of rect_basic.svg), so
    // the placed Generated lands at [0,1] (after the seeded rect) and is selected.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [rect])],
        selectedLayer: 0,
        selection: []
    ))
    let preDoc = model.document
    let before = model.journal.count

    // Pin the panel-selected concept so the place handler resolves its default
    // params (sides=6, radius=50) from the registry — baked value-in-op at place
    // time, so replay never re-consults the registry.
    model.stateStore.initPanel("concepts_panel_content", defaults: [:])
    model.stateStore.setPanel("concepts_panel_content", "selected_concept", "regular_polygon")

    // (1) Place a hexagon via the REAL production route, its YAML (mints the
    // id + resolves defaults + brackets one undo).
    LayersPanel.dispatchYamlAction("place_concept_instance", model: model)

    #expect(model.journal.count == before + 1,
            "place_concept_instance commits one transaction")
    guard let placeTxn = model.journal.last else { Issue.record("place txn"); return }
    #expect(placeTxn.name == "place_concept_instance")
    #expect(placeTxn.ops.count == 1, "one place_concept_instance op")
    guard let placeOp = placeTxn.ops.first else { Issue.record("place op"); return }
    #expect(placeOp.op == "place_concept_instance")
    #expect(placeOp.params["concept_id"] as? String == "regular_polygon")
    // The minted id is journaled VALUE-IN-OP as a literal (replay never re-mints).
    let mintedId = placeOp.params["elem_id"] as? String
    #expect(mintedId != nil && !(mintedId!.isEmpty),
            "the minted elem id is a journaled literal")
    // The mutation landed: a Generated of regular_polygon sits at [0,1].
    guard case .live(.generated(let gen)) = model.document.tryGetElement([0, 1]) else {
        Issue.record("expected a Generated at [0,1]"); return
    }
    #expect(gen.conceptId == "regular_polygon")
    #expect(gen.id == mintedId)

    // (2) Tune one param (sides 6 -> 8) via the REAL production route, its
    // YAML. The place auto-selected [0,1], so the commit targets it.
    LayersPanel.dispatchYamlAction("set_concept_param", model: model,
                                   params: ["name": "sides", "value": 8])

    #expect(model.journal.count == before + 2,
            "set_concept_param commits a second transaction")
    guard let setTxn = model.journal.last else { Issue.record("set txn"); return }
    #expect(setTxn.name == "set_concept_param")
    #expect(setTxn.ops.count == 1, "one set_concept_param op")
    guard let setOp = setTxn.ops.first else { Issue.record("set op"); return }
    #expect(setOp.op == "set_concept_param")
    #expect((setOp.params["path"] as? [Any])?.compactMap { ($0 as? NSNumber)?.intValue } == [0, 1],
            "the resolved literal path is journaled value-in-op")
    #expect(setOp.params["name"] as? String == "sides")
    #expect((setOp.params["value"] as? NSNumber)?.doubleValue == 8.0,
            "the committed value is journaled value-in-op")

    // The live document carries the placed + tuned instance. (Swift's recordedFmt
    // serializes integer-valued numbers as N.0, unlike Rust's bare N.)
    let live = documentToTestJson(model.document)
    #expect(live.contains("\"concept\":\"regular_polygon\""),
            "the placed Generated instance is in the document: \(live)")
    #expect(live.contains("\"\(mintedId!)\""),
            "the value-in-op id survives into the document")
    #expect(live.contains("\"sides\":8.0"),
            "set_concept_param tuned sides to 8: \(live)")

    // checkpoint_equivalence: the journal replays to the SAME document the live
    // edit produced (and deterministically — replaying twice agrees). Every
    // operand is value-in-op, so the registry/selection/mint are NEVER consulted
    // on replay.
    assertCheckpointEquivalence(model, preDoc: preDoc)
    assertCheckpointEquivalence(model, preDoc: preDoc)

    // The two undo steps round-trip (place + set are separate transactions).
    model.undo()
    guard case .live(.generated(let g2)) = model.document.tryGetElement([0, 1]) else {
        Issue.record("undo of set keeps the Generated"); return
    }
    #expect((g2.params["sides"] as? NSNumber)?.doubleValue == 6.0,
            "undo restores sides to the placed default")
    model.undo()
    #expect(model.document.layers[0].children.count == 1,
            "undo of place removes the Generated, leaving the seeded rect")
}

@Test func productionRouteApplyConceptOperationReplayIsDeterministic() {
    // CONCEPTS.md §9 — `apply_concept_operation` journals + replays byte-
    // identically. The op carries the production-RESOLVED `changes` map
    // value-in-op (here `{sides: 7}`, the add_side result over a hexagon), so
    // replay merges it WITHOUT re-evaluating the operation's expression nor
    // consulting the registry — the checkpoint_equivalence gate for the
    // operations verb. Mirrors Rust's
    // `operation_apply_concept_operation_replay_is_deterministic`.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [rect])],
        selectedLayer: 0,
        selection: []
    ))
    let preDoc = model.document
    let before = model.journal.count

    model.stateStore.initPanel("concepts_panel_content", defaults: [:])
    model.stateStore.setPanel("concepts_panel_content", "selected_concept", "regular_polygon")

    // (1) Place a hexagon (sides=6) via the REAL production handler; it lands at
    // [0,1] (after the seeded rect) and is auto-selected.
    LayersPanel.dispatchYamlAction("place_concept_instance", model: model)
    guard case .live(.generated) = model.document.tryGetElement([0, 1]) else {
        Issue.record("expected a Generated at [0,1]"); return
    }

    // (2) Apply `add_side` via the REAL production handler. Its `set:` expr
    // (`param.sides + 1`) is RESOLVED here over the current params (sides=6) to
    // `{sides: 7}` and baked into the op (value-in-op).
    LayersPanel.dispatchYamlAction("apply_concept_operation", model: model, params: ["op_id": "add_side"])

    #expect(model.journal.count == before + 2,
            "apply_concept_operation commits a second transaction")
    guard let opTxn = model.journal.last else { Issue.record("op txn"); return }
    #expect(opTxn.name == "apply_concept_operation")
    #expect(opTxn.ops.count == 1, "one apply_concept_operation op")
    guard let appliedOp = opTxn.ops.first else { Issue.record("applied op"); return }
    #expect(appliedOp.op == "apply_concept_operation")
    #expect((appliedOp.params["path"] as? [Any])?.compactMap { ($0 as? NSNumber)?.intValue } == [0, 1],
            "the resolved literal path is journaled value-in-op")
    // `op_id` rides as journal metadata (the semantic verb).
    #expect(appliedOp.params["op_id"] as? String == "add_side")
    // `changes` is the production-RESOLVED operand replay merges.
    guard let recordedChanges = appliedOp.params["changes"] as? [String: Any] else {
        Issue.record("changes is a journaled map"); return
    }
    #expect((recordedChanges["sides"] as? NSNumber)?.doubleValue == 7.0,
            "add_side resolved to sides=7 value-in-op")

    // The live document carries the regenerated instance. (Swift's recordedFmt
    // serializes integer-valued numbers as N.0.)
    let live = documentToTestJson(model.document)
    #expect(live.contains("\"sides\":7.0"),
            "the operation merged sides=7: \(live)")

    // checkpoint_equivalence: the journal replays to the SAME document the live
    // edit produced (and deterministically — twice). Replay merges `changes` and
    // never re-evaluates the operation expression nor consults the registry.
    assertCheckpointEquivalence(model, preDoc: preDoc)
    assertCheckpointEquivalence(model, preDoc: preDoc)
}

// MARK: - Concepts §10: the fitter / promote

/// Build a model holding a single regular hexagon Polygon (radius 50, centred at
/// origin, first vertex on +x) — exactly what `regular_polygon{sides:6,
/// radius:50}` generates — already selected.
private func makeModelWithSelectedHexagon() -> Model {
    let pts: [(Double, Double)] = (0..<6).map { i in
        let a = Double(i) * 60.0 * (Double.pi / 180)
        return (50.0 * cos(a), 50.0 * sin(a))
    }
    let hex = Element.polygon(Polygon(points: pts))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [hex])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))
    return model
}

@Test func productionRoutePromoteToConceptDetectsAndReplaysIsDeterministic() {
    // CONCEPTS.md §10 — the full promote flow through the REAL production handler
    // (the inverse of expand). A selected regular hexagon is detected by the
    // regular_polygon fitter and replaced with a Generated{sides:6, radius:50} at
    // ~identity placement. Every operand is value-in-op (the fitter ran at
    // production time): the concept id, the recovered params, and the placement
    // transform are baked into the op, so replay rebuilds the SAME Generated
    // WITHOUT re-running the fitter nor consulting the registry — the
    // checkpoint_equivalence gate for the promote verb. Mirrors Rust's
    // `promote_action_detects_and_replaces_with_generated` +
    // `operation_promote_to_concept_replay_is_deterministic`.
    let model = makeModelWithSelectedHexagon()
    let preDoc = model.document
    let before = model.journal.count

    // Drive the REAL native production handler (what dispatchYamlAction routes
    // `promote_to_concept` to — the path the Object-menu item + panel take).
    LayersPanel.dispatchYamlAction("promote_to_concept", model: model)

    #expect(model.journal.count == before + 1,
            "promote_to_concept commits one transaction")
    guard let promoteTxn = model.journal.last else { Issue.record("promote txn"); return }
    #expect(promoteTxn.name == "promote_to_concept")
    #expect(promoteTxn.ops.count == 1, "one promote_to_concept op")
    guard let op = promoteTxn.ops.first else { Issue.record("promote op"); return }
    #expect(op.op == "promote_to_concept")
    #expect((op.params["path"] as? [Any])?.compactMap { ($0 as? NSNumber)?.intValue } == [0, 0],
            "the resolved literal path is journaled value-in-op")
    #expect(op.params["concept_id"] as? String == "regular_polygon")
    // The recovered params are baked value-in-op.
    guard let recoveredParams = op.params["params"] as? [String: Any] else {
        Issue.record("params is a journaled map"); return
    }
    #expect((recoveredParams["sides"] as? NSNumber)?.doubleValue == 6.0,
            "recovered sides = 6 value-in-op")
    #expect(abs(((recoveredParams["radius"] as? NSNumber)?.doubleValue ?? 0) - 50.0) < 1e-9,
            "recovered radius = 50 value-in-op")
    // The placement transform is a journaled 6-element matrix; the canonical
    // hexagon places at the origin (cx=cy=rotation≈0).
    guard let t = op.params["transform"] as? [Any], t.count == 6 else {
        Issue.record("transform is a journaled 6-element matrix"); return
    }
    let m = t.map { ($0 as? NSNumber)?.doubleValue ?? Double.nan }
    #expect(abs(m[4]) < 1e-6 && abs(m[5]) < 1e-6,
            "canonical hexagon places at the origin: \(m)")

    // The mutation landed: the raw polygon at [0,0] is now a Generated.
    guard case .live(.generated(let g)) = model.document.tryGetElement([0, 0]) else {
        Issue.record("expected a Generated at [0,0] after promote"); return
    }
    #expect(g.conceptId == "regular_polygon")

    let live = documentToTestJson(model.document)
    #expect(live.contains("\"concept\":\"regular_polygon\""),
            "the promoted Generated instance is in the document: \(live)")

    // checkpoint_equivalence: the journal replays to the SAME document the live
    // edit produced (and deterministically — twice). The fitter NEVER re-runs.
    assertCheckpointEquivalence(model, preDoc: preDoc)
    assertCheckpointEquivalence(model, preDoc: preDoc)

    // The single undo step round-trips: the Generated reverts to the raw polygon.
    model.undo()
    if case .polygon = model.document.getElement([0, 0]) {} else {
        Issue.record("undo of promote restores the raw polygon")
    }
}

@Test func promoteToConceptNoMatchIsNoop() {
    // A non-regular polygon (a 2:1 rectangle outline — equal-ish radii fail) is
    // NOT a regular polygon, so no fitter matches and promote is a silent no-op:
    // nothing journals and the raw polygon is untouched.
    let rectOutline = Element.polygon(Polygon(
        points: [(0, 0), (20, 0), (20, 10), (0, 10)]))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [rectOutline])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))
    let before = model.journal.count
    LayersPanel.dispatchYamlAction("promote_to_concept", model: model)
    #expect(model.journal.count == before, "a no-match promote journals nothing")
    if case .polygon = model.document.getElement([0, 0]) {} else {
        Issue.record("the raw polygon should be untouched on a no-match")
    }
}

// MARK: - Concepts dispatch-gate regression guards (the REAL action dispatch)

/// CONCEPTS.md §6 / §10 — `place_concept_instance` runs its YAML
/// (`doc.place_concept_instance`) and `promote_to_concept` is a `log`-stub YAML
/// action whose real work lives in a native intercept. `dispatchYamlAction` (the
/// entry the path panel buttons + the Object menu item take) must reach both, or
/// they never fire — the Swift analogue of the Rust dispatch-gate bug. These
/// drive `dispatchYamlAction` and assert the mutation lands.
@Test func placeConceptInstanceViaDispatchCreatesGenerated() {
    // (a) Select a concept, then place an instance through `dispatchYamlAction`
    // — a Generated is appended.
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [])], selectedLayer: 0, selection: []))
    model.stateStore.initPanel("concepts_panel_content", defaults: [:])
    model.stateStore.setPanel("concepts_panel_content", "selected_concept", "regular_polygon")
    LayersPanel.dispatchYamlAction("place_concept_instance", model: model)
    if case .live(.generated) = model.document.tryGetElement([0, 0]) {} else {
        Issue.record("place_concept_instance via dispatch should append a Generated")
    }
}

@Test func promoteToConceptViaDispatchRecoversRegularPolygon() {
    // (b) Add a regular hexagon Polygon, select it, promote via the native
    // dispatch arm — it becomes a Generated{regular_polygon, sides:6, radius:50}
    // at ~identity placement.
    let model = makeModelWithSelectedHexagon()
    LayersPanel.dispatchYamlAction("promote_to_concept", model: model)
    guard case .live(.generated(let g)) = model.document.tryGetElement([0, 0]) else {
        Issue.record("promote_to_concept via dispatch should produce a Generated"); return
    }
    #expect(g.conceptId == "regular_polygon")
    #expect(abs(((g.params["sides"] as? NSNumber)?.doubleValue ?? 0) - 6.0) < 1e-9,
            "recovered sides = 6")
    #expect(abs(((g.params["radius"] as? NSNumber)?.doubleValue ?? 0) - 50.0) < 1e-9,
            "recovered radius = 50")
    // Canonical placement: ~identity (origin-centred hexagon, first vertex on +x).
    let t = g.transform ?? .identity
    #expect(abs(t.e) < 1e-6 && abs(t.f) < 1e-6,
            "canonical hexagon places at the origin: \(t)")
}

// MARK: - Native menu Delete / Cut (JasCommands routes the SAME delete_selection op)

@Test func productionRouteNativeMenuDeleteJournalsDeleteSelection() {
    // JasCommands' menu Delete uses a native NSAlert confirm but routes the
    // mutation through `model.withTxn { nameTxn; opApply(delete_selection) }`.
    // Drive that exact routing (the no-orphan path, so no alert) and assert it
    // journals one named delete_selection op + zero behavior change + undo.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [rect])],
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0])]
    ))
    let preDoc = model.document
    let before = model.journal.count

    // The native handler's routed core (the only behavior when no orphans).
    model.withTxn {
        model.nameTxn("delete_orphan_confirm_ok")
        opApply(model, Controller(model: model), ["op": "delete_selection"])
    }

    #expect(model.journal.count == before + 1)
    guard let txn = model.journal.last else { Issue.record("txn"); return }
    #expect(txn.name == "delete_orphan_confirm_ok")
    #expect(txn.ops.count == 1)
    #expect(txn.ops.first?.op == "delete_selection")
    #expect(model.document.layers[0].children.isEmpty)

    assertCheckpointEquivalence(model, preDoc: preDoc)
    model.undo()
    #expect(model.document.layers[0].children.count == 1)
}
