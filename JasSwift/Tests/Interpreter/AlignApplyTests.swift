/// End-to-end tests for the Align panel's platform-effect pipeline
/// in Swift — parallels `apply_align_operation` tests in
/// `jas_dioxus/src/workspace/app_state.rs`.
///
/// Builds a minimal Model with selected rects, calls
/// `applyAlignOperation`, and verifies each element's transform
/// carries the expected translation. Also exercises
/// `resetAlignPanel` and `alignPlatformEffects`.

import Foundation
import Testing
@testable import JasLib

private func makeRect(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> Element {
    .rect(Rect(x: x, y: y, width: w, height: h))
}

private func modelWithRects(_ rects: [Element], selected: [ElementPath]) -> Model {
    let layer = Layer(children: rects)
    let selection: Selection = selected.map { ElementSelection.all($0) }
    let doc = Document(layers: [layer], selectedLayer: 0, selection: selection)
    return Model(document: doc)
}

private func transformAt(_ model: Model, path: ElementPath) -> Transform {
    model.document.getElement(path).transform ?? .identity
}

/// Read a rect's baked x coordinate. applyAlignOperation bakes the
/// align offset into the element's own coordinates (so bounds /
/// hit-test / overlay stay consistent) and leaves the transform
/// identity — mirroring the Rust apply_align_operation. Tests that
/// verify the move therefore inspect the coordinate, not the transform.
private func rectXAt(_ model: Model, path: ElementPath) -> Double {
    guard case .rect(let r) = model.document.getElement(path) else {
        Issue.record("expected rect at \(path)"); return .nan
    }
    return r.x
}

@Test func applyAlignLeftTranslatesNonExtremalRects() {
    let rects = [
        makeRect(10, 0, 10, 10),
        makeRect(30, 0, 10, 10),
        makeRect(60, 0, 10, 10),
    ]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1], [0, 2]])
    applyAlignOperation(model: model, store: model.stateStore, op: "align_left")
    // Defaults: align_to = selection (store is nil here, falls back to
    // "selection"). Selection bbox min-x = 10, so every rect's left
    // edge ends at x = 10. The offset is baked into coords; transforms
    // stay identity (keeps bounds / hit-test / overlay consistent).
    #expect(rectXAt(model, path: [0, 0]) == 10)
    #expect(rectXAt(model, path: [0, 1]) == 10)
    #expect(rectXAt(model, path: [0, 2]) == 10)
    #expect(transformAt(model, path: [0, 0]) == .identity)
    #expect(transformAt(model, path: [0, 1]) == .identity)
    #expect(transformAt(model, path: [0, 2]) == .identity)
}

@Test func applyAlignOperationNoOpWhenFewerThanTwoSelected() {
    let rects = [makeRect(0, 0, 10, 10), makeRect(100, 0, 10, 10)]
    let model = modelWithRects(rects, selected: [[0, 0]])
    applyAlignOperation(model: model, store: model.stateStore, op: "align_left")
    // A move is baked into the coordinates (see `rectXAt`), so read them: the
    // transform is identity whether or not anything moved.
    #expect(rectXAt(model, path: [0, 0]) == 0)
    #expect(rectXAt(model, path: [0, 1]) == 100)
}

/// One shape is put at the artboard's edge or in its middle; there is nothing
/// to distribute it among. `modelWithRects` builds a document without an
/// artboard, so this one makes its own.
@Test func oneSelectedElementAlignsToTheArtboardAndIsNotDistributed() {
    let layer = Layer(children: [makeRect(10, 0, 10, 10), makeRect(30, 0, 10, 10)])
    let board = Artboard.defaultWithId("aaa")
    let doc = Document(layers: [layer], selectedLayer: 0, selection: [ElementSelection.all([0, 1])],
                       artboards: [board])
    let model = Model(document: doc)
    // `setPanel` drops a write to a scope that was never initialised.
    model.stateStore.initPanel(AlignInput.panelId,
                               defaults: WorkspaceData.load()?.panelStateDefaults(AlignInput.panelId) ?? [:])
    model.stateStore.setPanel(AlignInput.panelId, "align_to", "artboard")
    applyAlignOperation(model: model, store: model.stateStore, op: "distribute_left")
    #expect(rectXAt(model, path: [0, 1]) == 30)
    applyAlignOperation(model: model, store: model.stateStore, op: "align_horizontal_center")
    #expect(rectXAt(model, path: [0, 0]) == 10)
    #expect(rectXAt(model, path: [0, 1]) == board.x + board.width / 2 - 5)
}

@Test func applyAlignOperationUnknownOpDoesNothing() {
    let rects = [makeRect(0, 0, 10, 10), makeRect(50, 0, 10, 10)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    applyAlignOperation(model: model, store: model.stateStore, op: "not_a_real_op")
    #expect(transformAt(model, path: [0, 0]) == .identity)
    #expect(transformAt(model, path: [0, 1]) == .identity)
}

@Test func resetAlignPanelResetsBothStateAndPanelMirrors() {
    let model = modelWithRects([makeRect(0, 0, 10, 10)], selected: [])
    let s = model.stateStore
    s.set("align_to", "key_object")
    s.set("align_key_object_path", ["__path__": [0, 1]])
    s.set("align_distribute_spacing", 12.0)
    s.set("align_use_preview_bounds", true)
    s.initPanel("align_panel_content", defaults: [:])
    s.setPanel("align_panel_content", "align_to", "key_object")
    s.setPanel("align_panel_content", "key_object_path", ["__path__": [0, 1]])
    s.setPanel("align_panel_content", "distribute_spacing_value", 12.0)
    s.setPanel("align_panel_content", "use_preview_bounds", true)
    resetAlignPanel(store: s)
    #expect(s.get("align_to") as? String == "selection")
    #expect(s.get("align_key_object_path") is NSNull)
    #expect((s.get("align_distribute_spacing") as? Double) == 0.0)
    #expect((s.get("align_use_preview_bounds") as? Bool) == false)
    #expect(s.getPanel("align_panel_content", "align_to") as? String == "selection")
    #expect(s.getPanel("align_panel_content", "key_object_path") is NSNull)
}

@Test func alignPlatformEffectsDictHasAllFourteenOpsPlusSnapshotAndReset() {
    let model = modelWithRects([makeRect(0, 0, 10, 10)], selected: [])
    let effects = alignPlatformEffects(model: model)
    let expected: Set<String> = [
        "snapshot", "reset_align_panel",
        // Cross-cutting active-color propagation hook: fires when a YAML
        // set: writes fill_color / stroke_color (e.g. Swatches Panel's
        // set_active_color) so the change reaches the canvas selection,
        // matching the direct ColorPanel.setActiveColor path.
        "apply_active_color",
        // Active-tool mirror hook: fires when a YAML set: writes
        // active_tool (the toolbar's tool-alternates flyout) so the
        // live canvas tool switches. See ContentView's BundleToolbarPane.
        "apply_active_tool",
        // Fill-on-top mirror hook: fires when a YAML set: (or the toggle that
        // runs as one) writes fill_on_top, so model.fillOnTop moves.
        "apply_fill_on_top",
        "align_left", "align_horizontal_center", "align_right",
        "align_top", "align_vertical_center", "align_bottom",
        "distribute_left", "distribute_horizontal_center", "distribute_right",
        "distribute_top", "distribute_vertical_center", "distribute_bottom",
        "distribute_vertical_spacing", "distribute_horizontal_spacing",
        // Boolean panel effects per BOOLEAN.md -- all nine destructive
        // ops registered in phases 9d + 9e.
        "boolean_union", "boolean_intersection", "boolean_exclude",
        "boolean_subtract_front", "boolean_subtract_back", "boolean_crop",
        "boolean_divide", "boolean_trim", "boolean_merge",
        "make_compound_shape", "release_compound_shape",
        "expand_compound_shape",
        // Route 4 slice 3a: end a live transform operation.
        "release_transform",
        // Alt+click compound-creating variants (phase 9f).
        "boolean_union_compound", "boolean_subtract_front_compound",
        "boolean_intersection_compound", "boolean_exclude_compound",
        // Repeat / Reset (phases 9i + 9j).
        "repeat_boolean_operation", "reset_boolean_panel",
        // The Gradient panel's write path, registered 2026-07-29. `applySetEffects`
        // had ALWAYS looked this key up after a gradient_* write, and nothing had
        // ever registered it — so the `if let` failed silently and every
        // Gradient-panel edit was a no-op against the document, while jas_dioxus
        // applied the same path correctly. Note what this list ALREADY contained:
        // `apply_active_color` and `apply_active_tool` were both here, so the
        // gradient hook was the ONLY missing one of the three.
        "apply_gradient_panel",
        // CAPREACH (2026-08-05): `set_panel_state` fires
        // `notify_panel_state_changed` so the host can push the written
        // attribute onto the selection, and it silently no-ops when the host
        // has not registered it. It lived ONLY on the text-input commit route,
        // so typing a stroke weight applied and CLICKING A CAP BUTTON DID
        // NOTHING — every YAML action run through `runYamlActionByName` built
        // its map here and got no hook. Found at the canvas by JYH.
        "notify_panel_state_changed",
        // W2b-18: the Brushes panel's library edits. They lived only in the
        // tool table, so Delete Brush and Duplicate Brush from the panel menu
        // were skipped by `runEffects` without a word.
        "brush.options_confirm", "brush.delete_selected", "brush.duplicate_selected",
        "brush.append", "brush.update",
        // The Brushes menu's Sort by Name and Select All Unused (log-only stubs
        // until they took `library:` as an expression, as delete does).
        "brush.sort_by_name", "brush.select_unused",
        // Save Brush Library's confirm (2026-10-28 brush-library design B.2).
        "brush.save_library",
        // The Swatches menu's five library verbs (2026-10-25), `swatch.*`
        // effects over the app-global libraries; until then a native copy.
        "swatch.duplicate_selected", "swatch.delete_selected", "swatch.sort_by_name",
        "swatch.select_unused", "swatch.add_used_colors",
        // Swatch Options' OK (2026-10-25), until then a web-only native arm.
        "swatch.store",
        // Save Swatch Library's confirm (2026-11-17, row 8 §3.4).
        "swatch.save_library",
        // Save Gradient Library's confirm (2026-11-17, design §2).
        "gradient.save_library",
        // A panel body's `doc.op` (2026-11-19, row 169 slice 1b): the Opacity
        // mask column's declared acts, until then four native intercepts.
        "doc.op",
        // The Opacity previews' view-state acts (2026-11-19, row 169 slice 3).
        "doc.set_editing_target", "doc.toggle_mask_isolation",
    ]
    // THIS ASSERTION IS THE REGISTRY GATE IN EMBRYO, and it is worth saying so.
    // It compares the built map against a HAND-MAINTAINED literal, which catches
    // an unexpected ADDITION (it caught the line above) but cannot catch the
    // failure that actually shipped: a key LOOKED UP in `applySetEffects` with no
    // registration anywhere. That needs the two sides derived — every
    // `platformEffects["…"]` lookup must have a registration or a declared
    // exemption naming its native fallback. Offered to the jas/windows seat,
    // where a third port's registry starts empty and every missing hook is a
    // silent no-op (letter 11, 2026-07-29).
    #expect(Set(effects.keys) == expected)
}

@Test func alignKeyObjectHoldsWhileOthersMove() {
    let rects = [
        makeRect(10, 0, 10, 10),
        makeRect(30, 0, 10, 10),
        makeRect(60, 0, 10, 10),
    ]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1], [0, 2]])
    let s = model.stateStore
    // The op reads the Align panel's own keys (AlignInput.fromPanelState).
    // The app initialises the panel's scope when it renders the panel
    // (DockPanelView); StateStore.setPanel drops a write to a scope that was
    // never initialised, so the test initialises it first.
    s.initPanel(AlignInput.panelId,
                defaults: WorkspaceData.load()?.panelStateDefaults(AlignInput.panelId) ?? [:])
    s.setPanel(AlignInput.panelId, "align_to", "key_object")
    s.setPanel(AlignInput.panelId, "key_object_path", ["__path__": [0, 1]])
    applyAlignOperation(model: model, store: s, op: "align_left")
    // Everything aligns to the key's left edge (x=30). The offset is
    // baked into coords; transforms stay identity for all three.
    #expect(rectXAt(model, path: [0, 0]) == 30)   // moved +20
    #expect(rectXAt(model, path: [0, 1]) == 30)   // key, unmoved
    #expect(rectXAt(model, path: [0, 2]) == 30)   // moved -30
    #expect(transformAt(model, path: [0, 0]) == .identity)
    #expect(transformAt(model, path: [0, 1]) == .identity)
    #expect(transformAt(model, path: [0, 2]) == .identity)
}

/// A dangling key path changes nothing and leaves no undo step. The key's path
/// is SELECTED, so the not-in-selection guard passes and the "no such element"
/// guard is the one that answers. Twin of Rust's
/// `align_host::tests::a_dangling_key_path_is_unchanged` and the reference's
/// `test_a_dangling_key_path_is_unchanged`.
@Test func alignADanglingSelectedKeyPathIsUnchanged() {
    let model = modelWithRects([makeRect(10, 0, 10, 10), makeRect(50, 0, 10, 10)],
                               selected: [[0, 0], [0, 1], [0, 9]])
    let s = model.stateStore
    s.initPanel(AlignInput.panelId,
                defaults: WorkspaceData.load()?.panelStateDefaults(AlignInput.panelId) ?? [:])
    s.setPanel(AlignInput.panelId, "align_to", "key_object")
    s.setPanel(AlignInput.panelId, "key_object_path", ["__path__": [0, 9]])
    applyAlignOperation(model: model, store: s, op: "align_left")
    #expect(rectXAt(model, path: [0, 0]) == 10)
    #expect(rectXAt(model, path: [0, 1]) == 50)
    #expect(!model.canUndo)
}

/// The op reads the panel, never the mirrored globals: globals naming a key
/// object, over a panel left at its defaults, align to the selection.
@Test func alignReadsThePanelNotTheGlobals() {
    let rects = [
        makeRect(10, 0, 10, 10),
        makeRect(30, 0, 10, 10),
        makeRect(60, 0, 10, 10),
    ]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1], [0, 2]])
    let s = model.stateStore
    s.set("align_to", "key_object")
    s.set("align_key_object_path", ["__path__": [0, 1]])
    applyAlignOperation(model: model, store: s, op: "align_left")
    // The selection's left edge is x=10; the globals' key would give 30.
    #expect(rectXAt(model, path: [0, 0]) == 10)
    #expect(rectXAt(model, path: [0, 1]) == 10)
    #expect(rectXAt(model, path: [0, 2]) == 10)
}

// MARK: - Canvas click intercept for key-object designation

@Test func tryDesignateReturnsFalseWhenNotInKeyObjectMode() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    // Defaults: align_to is nil / falls back to "selection" — intercept must not fire.
    #expect(!tryDesignateAlignKeyObject(model: model, store: model.stateStore,
                                        x: 25, y: 25))
    #expect(model.stateStore.get("align_key_object_path") is Optional<Any>)
}

@Test func tryDesignateSetsKeyOnHitInKeyMode() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    let s = model.stateStore
    s.set("align_to", "key_object")
    let consumed = tryDesignateAlignKeyObject(model: model, store: s, x: 25, y: 25)
    #expect(consumed)
    let dict = s.get("align_key_object_path") as? [String: Any]
    #expect(dict?["__path__"] as? [Int] == [0, 0])
}

@Test func tryDesignateSecondClickOnSameElementClearsKey() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    let s = model.stateStore
    s.set("align_to", "key_object")
    _ = tryDesignateAlignKeyObject(model: model, store: s, x: 25, y: 25)
    _ = tryDesignateAlignKeyObject(model: model, store: s, x: 25, y: 25)
    #expect(s.get("align_key_object_path") is NSNull)
}

@Test func tryDesignateClickOutsideSelectionClearsKey() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    let s = model.stateStore
    s.set("align_to", "key_object")
    s.set("align_key_object_path", ["__path__": [0, 0]])
    _ = tryDesignateAlignKeyObject(model: model, store: s, x: 500, y: 500)
    #expect(s.get("align_key_object_path") is NSNull)
}

@Test func tryDesignateClickOnDifferentSelectedElementSwapsKey() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    let s = model.stateStore
    s.set("align_to", "key_object")
    s.set("align_key_object_path", ["__path__": [0, 0]])
    _ = tryDesignateAlignKeyObject(model: model, store: s, x: 125, y: 25)
    let dict = s.get("align_key_object_path") as? [String: Any]
    #expect(dict?["__path__"] as? [Int] == [0, 1])
}

@Test func syncAlignKeyObjectNoopWhenNoKey() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    syncAlignKeyObjectFromSelection(model: model, store: model.stateStore)
    // No mutation, no crash.
    #expect(true)
}

@Test func syncAlignKeyObjectPreservesStillSelectedKey() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0], [0, 1]])
    let s = model.stateStore
    s.set("align_key_object_path", ["__path__": [0, 1]])
    syncAlignKeyObjectFromSelection(model: model, store: s)
    let dict = s.get("align_key_object_path") as? [String: Any]
    #expect(dict?["__path__"] as? [Int] == [0, 1])
}

@Test func syncAlignKeyObjectClearsWhenKeyNoLongerSelected() {
    let rects = [makeRect(0, 0, 50, 50), makeRect(100, 0, 50, 50)]
    let model = modelWithRects(rects, selected: [[0, 0]])
    let s = model.stateStore
    s.set("align_key_object_path", ["__path__": [0, 1]])
    syncAlignKeyObjectFromSelection(model: model, store: s)
    #expect(s.get("align_key_object_path") is NSNull)
}
