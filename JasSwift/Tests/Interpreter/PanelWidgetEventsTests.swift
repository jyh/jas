import Foundation
import SwiftUI
import Testing
@testable import JasLib

// PanelWidgetEvents: the Swift app's route for a value widget's commit and a
// boolean widget's press (WIDGET_EVENTS.md).
//
// `YamlPanelBodyView` builds one per event from its model, its panel id and
// its render scope, and calls `commit` or `press`. These tests build it the
// same way, over the SHIPPED widgets, so the route the view takes is the
// route driven here. The headless contract is held to the corpus by
// `WidgetEventCorpusTests`; these arms hold what the app adds to it: the
// render scope, the panel-write host, the native dispatch, and the store the
// app actually has (no bundle `state` defaults, no panel `init:` hydration).

private func shipped(_ panelId: String, _ widgetId: String) -> [String: Any] {
    guard let panel = WorkspaceData.load()?.panel(panelId),
          let widget = WidgetEvent.findWidget(in: panel["content"], id: widgetId) else {
        Issue.record("no shipped widget \(widgetId) in \(panelId)")
        return [:]
    }
    return widget
}

/// Open `panelId` the way the dock does (its `state:` defaults, active), and
/// return the route with a render scope taken NOW, as a render would take it.
private func events(_ model: Model, _ panelId: String,
                    panelOverlay: [String: Any] = [:]) -> PanelWidgetEvents {
    let store = model.stateStore
    if !store.hasPanel(panelId) {
        store.initPanel(panelId,
                        defaults: WorkspaceData.load()?.panelStateDefaults(panelId) ?? [:])
    }
    store.setActivePanel(panelId)
    var panelScope = store.getPanelState(panelId)
    for (k, v) in panelOverlay { panelScope[k] = v }
    return PanelWidgetEvents(model: model, panelId: panelId,
                             scope: ["panel": panelScope, "state": store.getAll()])
}

private func number(_ v: Any?) -> Double? { (v as? NSNumber)?.doubleValue }

private func modelWithSelectedRect(
    stroke: Stroke? = Stroke(color: Color(r: 0, g: 0, b: 0), width: 1.0)
) -> Model {
    let model = Model()
    let rect = Element.rect(Rect(x: 0, y: 0, width: 100, height: 50, stroke: stroke))
    model.setDocumentForTest(Document(
        layers: [Layer(children: [rect])],
        selectedLayer: 0,
        selection: [ElementSelection(path: [0, 0])]))
    return model
}

private let magicWand = "magic_wand_panel_content"
private let stroke = "stroke_panel_content"
private let gradient = "gradient_panel_content"

// MARK: - Magic Wand: the behaviors run, and the two halves stay one value

@Test func aMagicWandToleranceCommitRunsItsBehaviorAndWritesBothHalves() {
    let model = Model()
    let version = model.panelStateVersion
    let r = events(model, magicWand).commit(shipped(magicWand, "mwp_fill_tolerance"),
                                            text: "40")
    #expect(r.outcome == "committed" && r.bindWritten && r.behaviorsRun == 1,
            "outcome \(r.outcome), bind \(r.bindWritten), behaviors \(r.behaviorsRun)")
    #expect(number(model.stateStore.getPanel(magicWand, "fill_tolerance")) == 40)
    #expect(number(model.stateStore.get("magic_wand_fill_tolerance")) == 40)
    #expect(model.panelStateVersion != version, "a bound widget re-reads on the bump")
}

@Test func aMagicWandTogglePressFlipsItsFieldAndItsGlobalTogether() {
    // The flip `not state.magic_wand_X` reads null when the bound global is
    // absent, so the route seeds each absent bound global from its field
    // before the event. The app store now starts from the bundle's defaults,
    // so the arm removes the global itself to keep the seed exercised.
    let ids = ["mwp_fill_color", "mwp_stroke_color", "mwp_stroke_weight",
               "mwp_opacity", "mwp_blending_mode"]
    for id in ids {
        let model = Model()
        let widget = shipped(magicWand, id)
        let key = String(((widget["bind"] as? [String: Any])?["checked"] as? String ?? "")
            .dropFirst("panel.".count))
        model.stateStore.set("magic_wand_" + key, nil)
        #expect(model.stateStore.get("magic_wand_" + key) == nil,
                "\(id): the arm needs an absent global")
        let start = model.stateStore.getPanel(magicWand, key) as? Bool
            ?? (WorkspaceData.load()?.panelStateDefaults(magicWand)[key] as? Bool)
        for expected in [!(start ?? false), start ?? false] {
            let version = model.panelStateVersion
            let r = events(model, magicWand).press(widget)
            // No bind write, so only the route's own bump re-reads the box.
            #expect(model.panelStateVersion != version, "\(id): the version moved")
            #expect(r.outcome == "committed" && !r.bindWritten && r.behaviorsRun == 1,
                    "\(id): \(r.outcome), bind \(r.bindWritten), behaviors \(r.behaviorsRun)")
            #expect(model.stateStore.getPanel(magicWand, key) as? Bool == expected,
                    "\(id): the field is \(String(describing: model.stateStore.getPanel(magicWand, key)))")
            #expect(model.stateStore.get("magic_wand_" + key) as? Bool == expected,
                    "\(id): the global is \(String(describing: model.stateStore.get("magic_wand_" + key)))")
        }
    }
}

@Test func theSeedNeverOverwritesAGlobalThatIsPresent() {
    // Only an ABSENT bound global is seeded. A present one is the truth the
    // field was hydrated from, however the two came to differ.
    let model = modelWithSelectedRect()
    model.stateStore.set("stroke_width", 5.0)
    let route = events(model, stroke)
    #expect(number(model.stateStore.getPanel(stroke, "weight")) != 5,
            "the arm needs a field that differs from the global")
    route.press(shipped(stroke, "stk_dashed"))
    #expect(number(model.stateStore.get("stroke_width")) == 5)
}

@Test func anEventWritesItsOwnPanelWhenAnotherRenderedLast() {
    // The dock pins the active panel at render, so the panel that rendered
    // LAST is active. The route pins its own before the event.
    let model = Model()
    let route = events(model, magicWand)
    _ = events(model, stroke)
    #expect(model.stateStore.getActivePanelId() == stroke)
    route.commit(shipped(magicWand, "mwp_fill_tolerance"), text: "40")
    #expect(number(model.stateStore.getPanel(magicWand, "fill_tolerance")) == 40)
    #expect(model.stateStore.getPanel(stroke, "fill_tolerance") == nil)
}

@Test func aDisabledToleranceIsRefusedAndMovesNothing() {
    let model = Model()
    _ = events(model, magicWand).press(shipped(magicWand, "mwp_fill_color"))
    let version = model.panelStateVersion
    let before = model.stateStore.getPanel(magicWand, "fill_tolerance")
    let r = events(model, magicWand).commit(shipped(magicWand, "mwp_fill_tolerance"),
                                            text: "40")
    #expect(r.outcome == "refused" && r.reason == WidgetEvent.disabled)
    #expect(number(model.stateStore.getPanel(magicWand, "fill_tolerance")) == number(before))
    #expect(model.panelStateVersion == version, "a refusal moves nothing, the version too")
}

// MARK: - The render scope decides what the person saw, and only that

@Test func theDisabledCheckReadsTheRenderScope() {
    // The store says Fill Color is on; the view showed it off. The person saw
    // a disabled box, so the commit is refused.
    let model = Model()
    let r = events(model, magicWand, panelOverlay: ["fill_color": false])
        .commit(shipped(magicWand, "mwp_fill_tolerance"), text: "40")
    #expect(model.stateStore.getPanel(magicWand, "fill_color") as? Bool == true)
    #expect(r.reason == WidgetEvent.disabled)
}

@Test func aPressNegatesTheValueTheViewShowed() {
    // A Swift panel scope can overlay live selection values the store does
    // not hold (Character, Paragraph). An undeclared toggle writes the
    // negation of what the person saw, not of the stored default.
    let model = Model()
    let widget: [String: Any] = ["type": "toggle", "bind": ["checked": "panel.x"]]
    let seen = events(model, stroke, panelOverlay: ["x": true])
    model.stateStore.setPanel(stroke, "x", false)
    let r = seen.press(widget)
    #expect(r.outcome == "committed" && r.bindWritten)
    #expect(model.stateStore.getPanel(stroke, "x") as? Bool == false)
}

@Test func aStaleRenderScopeDoesNotShadowTheStoreInABehavior() {
    // The scope is taken before the commit and still says start=100. The
    // linked mirror copies panel.start_arrowhead_scale, which must be the
    // NEW value: behaviors read the store, never the scope's namespaces.
    let model = Model()
    model.stateStore.initPanel(stroke,
                               defaults: WorkspaceData.load()?.panelStateDefaults(stroke) ?? [:])
    model.stateStore.setPanel(stroke, "link_arrowhead_scale", true)
    let stale = events(model, stroke)
    #expect(number((stale.scope["panel"] as? [String: Any])?["start_arrowhead_scale"]) != 200)
    stale.commit(shipped(stroke, "stk_start_arrowhead_scale"), text: "200")
    #expect(number(model.stateStore.getPanel(stroke, "end_arrowhead_scale")) == 200)
    #expect(number(model.stateStore.get("stroke_end_arrowhead_scale")) == 200)
}

// MARK: - Stroke: the panel-write host fires on the bind write

@Test func aStrokeWeightCommitReachesTheSelection() {
    let model = modelWithSelectedRect()
    let r = events(model, stroke).commit(shipped(stroke, "stk_weight"), text: "3 in")
    #expect(r.outcome == "committed" && r.bindWritten)
    #expect(model.document.getElement([0, 0]).stroke?.width == 216)
    #expect(number(model.stateStore.get("stroke_width")) == 216,
            "the two-way bound global is written with the field")
}

@Test func aLinkedScaleCommitMirrorsTheSiblingOntoTheSelection() {
    // Ported from StrokeBehaviorTests' runInputCommitBehavior arm (e), which
    // the view no longer calls: the mirror's set / set_panel_state name the
    // sibling's key, and that key's own group reaches the element.
    let model = modelWithSelectedRect()
    let open = events(model, stroke)
    model.stateStore.setPanel(stroke, "link_arrowhead_scale", true)
    open.commit(shipped(stroke, "stk_start_arrowhead_scale"), text: "200")
    let s = model.document.getElement([0, 0]).stroke
    #expect(s?.startArrowScale == 200)
    #expect(s?.endArrowScale == 200)
    #expect(model.stateStore.getPanel(stroke, "link_arrowhead_scale") as? Bool == true,
            "the mirror never clobbers the chain flag")
}

@Test func aLinkedEndScaleCommitMirrorsOntoTheStartScale() {
    // The symmetric partner: the end combo's own mirror, in both scopes.
    let model = modelWithSelectedRect()
    let open = events(model, stroke)
    model.stateStore.setPanel(stroke, "link_arrowhead_scale", true)
    open.commit(shipped(stroke, "stk_end_arrowhead_scale"), text: "75")
    #expect(number(model.stateStore.getPanel(stroke, "start_arrowhead_scale")) == 75)
    #expect(number(model.stateStore.get("stroke_start_arrowhead_scale")) == 75)
    #expect(model.document.getElement([0, 0]).stroke?.startArrowScale == 75)
}

@Test func anUnlinkedScaleCommitLeavesTheSiblingAlone() {
    let model = modelWithSelectedRect()
    let open = events(model, stroke)
    model.stateStore.setPanel(stroke, "link_arrowhead_scale", false)
    let r = open.commit(shipped(stroke, "stk_end_arrowhead_scale"), text: "75")
    #expect(r.outcome == "committed" && r.behaviorsRun == 1,
            "the behavior ran; its `if` found the chain off")
    let s = model.document.getElement([0, 0]).stroke
    #expect(s?.endArrowScale == 75)
    #expect(s?.startArrowScale == 100)
    #expect(number(model.stateStore.get("stroke_start_arrowhead_scale")) != 75)
}

@Test func theDashedCheckboxFlipsOnceBothWays() {
    let model = modelWithSelectedRect()
    for expected in [true, false] {
        let r = events(model, stroke).press(shipped(stroke, "stk_dashed"))
        #expect(r.outcome == "committed" && !r.bindWritten && r.behaviorsRun == 1)
        #expect(model.stateStore.getPanel(stroke, "dashed") as? Bool == expected)
        #expect(model.stateStore.get("stroke_dashed") as? Bool == expected)
    }
}

// MARK: - Gradient: the change behaviors reach the selection

@Test func aGradientAngleCommitAppliesToTheSelection() {
    let model = modelWithSelectedRect(stroke: nil)
    let r = events(model, gradient).commit(shipped(gradient, "grad_angle_combo"), text: "45")
    #expect(r.outcome == "committed" && r.bindWritten && r.behaviorsRun == 1)
    #expect(number(model.stateStore.getPanel(gradient, "angle")) == 45)
    #expect(model.document.getElement([0, 0]).fillGradient?.angle == 45,
            "fill gradient: \(String(describing: model.document.getElement([0, 0]).fillGradient))")
}

/// Row 198: the trash button deletes the selected stop (GRADIENT.md
/// TRASH_BUTTON, `deleteStop`), and it is refused at the two-stop floor.
/// Mirrors Rust `the_gradient_trash_button_deletes_the_selected_stop`.
@Test func theGradientTrashButtonDeletesTheSelectedStop() {
    let stops: [GradientStop] = [GradientStop(color: "#ff0000", location: 0),
                                 GradientStop(color: "#000000", location: 40),
                                 GradientStop(color: "#ffffff", location: 100)]
    let json: ([GradientStop]) -> [[String: Any]] = { list in list.map {
        ["color": $0.color, "opacity": $0.opacity, "location": $0.location,
         "midpoint_to_next": $0.midpointToNext] } }
    let model = modelWithSelectedRect(stroke: nil)
    Controller(model: model).setSelectionFillGradient(Gradient(stops: stops))
    let trash = shipped(gradient, "grad_trash_button")
    let r = events(model, gradient, panelOverlay: ["stops": json(stops)]).click(trash)
    #expect(r.outcome != "refused" && r.behaviorsRun == 1, "\(r)")
    #expect(model.document.getElement([0, 0]).fillGradient?.stops.map { "\($0.color)@\($0.location)" }
            == ["#000000@40.0", "#ffffff@100.0"], "the selected stop 0 is the one deleted")
    #expect(number(model.stateStore.getPanel(gradient, "selected_stop_index")) == 0)
    let two = Array(stops.dropFirst())
    let floor = events(model, gradient, panelOverlay: ["stops": json(two)]).click(trash)
    #expect(floor.outcome == "refused", "two stops are the floor: \(floor)")
    #expect(model.document.getElement([0, 0]).fillGradient?.stops.count == 2, "a refused click writes nothing")
}

/// Row 198: with a midpoint selected, the Location combo moves that midpoint
/// by `dragMidpoint` (GRADIENT.md STOP_LOCATION_COMBO): on stops at 0 and 100
/// an absolute 30 is a midpoint of 30, and the stops stay. Mirrors Rust
/// `the_location_combo_on_a_midpoint_moves_the_midpoint`.
@Test func theLocationComboOnAMidpointMovesTheMidpoint() {
    let model = modelWithSelectedRect(stroke: nil)
    Controller(model: model).setSelectionFillGradient(Gradient(stops: [
        GradientStop(color: "#0000ff", location: 0), GradientStop(color: "#ffffff", location: 100)]))
    _ = events(model, gradient)  // open the panel, so the selection below lands in its state
    model.stateStore.setPanel(gradient, "selected_stop_index", -1)
    model.stateStore.setPanel(gradient, "selected_midpoint_index", 0)
    let r = events(model, gradient).commit(shipped(gradient, "grad_stop_location_combo"), text: "30")
    #expect(r.outcome == "committed", "\(r)")
    let stops = model.document.getElement([0, 0]).fillGradient?.stops ?? []
    #expect(stops.map { "\($0.location)/\($0.midpointToNext)" } == ["0.0/30.0", "100.0/50.0"])
}

/// Row 198, step 4: the eyedropper. The shipped button arms the pick; the
/// canvas's press intercept then writes the colour under the point (the blue
/// rect) to stop 0 of the selected red rect and disarms. Unarmed, the press is
/// the tool's. Mirrors Rust `the_gradient_eyedropper_press_picks_…` and the
/// web's `a_web_eyedropper_press_…`.
@Test func theGradientEyedropperPicksTheStopColourFromTheCanvas() {
    let model = Model()
    let red = Element.rect(Rect(x: 0, y: 0, width: 100, height: 50, fill: Fill(color: Color(r: 1, g: 0, b: 0))))
    let blue = Element.rect(Rect(x: 200, y: 0, width: 40, height: 40, fill: Fill(color: Color(r: 0, g: 0, b: 1))))
    model.setDocumentForTest(Document(layers: [Layer(children: [red, blue])], selectedLayer: 0,
                                      selection: [ElementSelection(path: [0, 0])]))
    let store = model.stateStore
    #expect(!gradientStopPickPressIntercept(model: model, store: store, docX: 220, docY: 20),
            "unarmed, the press is the tool's")
    let r = events(model, gradient).click(shipped(gradient, "grad_eyedropper_button"))
    #expect(r.outcome != "refused", "\(r)")
    #expect((store.get(gradientPickingKey) as? Bool) == true, "the button arms the pick")
    #expect(gradientStopPickPressIntercept(model: model, store: store, docX: 220, docY: 20))
    #expect((store.get(gradientPickingKey) as? Bool) == false, "one shot")
    #expect(model.document.getElement([0, 0]).fillGradient?.stops.map(\.color) == ["#0000ff", "#ffffff"])
    #expect(model.document.selection.map(\.path) == [[0, 0]], "the selection is untouched")
}

/// Row 198: an Escape while the pick is armed cancels it, and the canvas's
/// `keyDown` asks this intercept before every other Escape path, so nothing
/// else sees that Escape. The next Escape is ordinary. Mirrors Rust
/// `escape_through_the_key_door_cancels_an_armed_eyedropper_pick_first` and the
/// web's `an_armed_eyedropper_pick_takes_the_escape_and_isolation_stays`.
@Test func anEscapeCancelsAnArmedGradientEyedropperPick() {
    let model = Model()
    let store = model.stateStore
    #expect(!gradientStopPickEscapeIntercept(store: store), "unarmed, the Escape is not the pick's")
    store.setPanel(gradient, "selected_stop_index", 0)
    let r = events(model, gradient).click(shipped(gradient, "grad_eyedropper_button"))
    #expect(r.outcome != "refused", "\(r)")
    #expect((store.get(gradientPickingKey) as? Bool) == true, "the button arms the pick")
    #expect(gradientStopPickEscapeIntercept(store: store), "armed, the Escape is the pick's")
    #expect((store.get(gradientPickingKey) as? Bool) == false, "and it cancels the pick")
    #expect(!gradientStopPickEscapeIntercept(store: store), "the next Escape is ordinary")
}

@Test func aGradientAngleCommitIsClampedToItsDeclaredBounds() {
    let model = Model()
    let r = events(model, gradient).commit(shipped(gradient, "grad_angle_combo"), text: "500")
    #expect(number(r.value) == 180)
    #expect(number(model.stateStore.get("gradient_angle")) == 180)
}

// The combo's free entry (YamlPanelBodyView.renderComboBox's text field) commits
// the typed text through this same door, so a value that is NOT an option must
// commit here. Until 2026-11-09 the Swift combo was a menu of its options only,
// and the shipped Location combo declares none: 30 could not be committed in the
// Mac app at all (WIDGET_EVENTS.md, the Swift lines; level-2 gradient.stop_location).
@Test func aComboCommitsAValueThatIsNotOneOfItsOptions() {
    let model = Model()
    let combo = shipped(gradient, "grad_stop_location_combo")
    let options = (combo["options"] as? [Any]) ?? []
    #expect(!options.contains { "\(($0 as? [String: Any])?["value"] ?? $0)" == "30" },
            "the arm needs a value outside the options: \(options)")
    let r = events(model, gradient).commit(combo, text: "30")
    #expect(r.outcome == "committed" && r.behaviorsRun == 1, "\(r)")
    #expect(number(r.value) == 30)
    #expect(number(model.stateStore.get("gradient_stop_location")) == 30)
}

@Test func theGradientDitherPressFlipsTheBox() {
    let model = modelWithSelectedRect(stroke: nil)
    for expected in [true, false] {
        let r = events(model, gradient).press(shipped(gradient, "grad_dither_checkbox"))
        #expect(r.outcome == "committed" && !r.bindWritten && r.behaviorsRun == 1)
        #expect(model.stateStore.getPanel(gradient, "dither") as? Bool == expected)
        #expect(model.document.getElement([0, 0]).fillGradient?.dither == expected)
    }
}

// MARK: - Concepts: a foreach item reaches the native dispatch

@Test func aConceptParamCommitDispatchesNativelyWithItsItem() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let model = Model(document: Document(
        layers: [Layer(name: "L", children: [rect])], selectedLayer: 0, selection: []))
    let concepts = "concepts_panel_content"
    model.stateStore.initPanel(concepts, defaults: [:])
    model.stateStore.setPanel(concepts, "selected_concept", "regular_polygon")
    LayersPanel.dispatchYamlAction("place_concept_instance", model: model)
    guard case .live(.generated) = model.document.tryGetElement([0, 1]) else {
        Issue.record("the arm needs a placed, selected Generated at [0,1]"); return
    }
    // The shipped param editor: a number_input inside `foreach … as: p`, bound
    // to the item (`p.value`, not writable) with a `change` behavior whose
    // params read `p.name` and `event.value`.
    let editor: [String: Any] = {
        func find(_ node: Any?) -> [String: Any]? {
            if let d = node as? [String: Any] {
                if d["type"] as? String == "number_input",
                   (d["bind"] as? [String: Any])?["value"] as? String == "p.value" { return d }
                for v in d.values { if let f = find(v) { return f } }
            } else if let l = node as? [Any] {
                for v in l { if let f = find(v) { return f } }
            }
            return nil
        }
        return find(WorkspaceData.load()?.panel(concepts)?["content"]) ?? [:]
    }()
    #expect(!editor.isEmpty, "the shipped concepts param editor")
    var route = events(model, concepts)
    route.scope["p"] = ["name": "sides", "value": 6, "min": 3, "max": 12] as [String: Any]
    let r = route.commit(editor, text: "8")
    #expect(r.outcome == "committed" && !r.bindWritten && r.behaviorsRun == 1)
    let live = documentToTestJson(model.document)
    #expect(live.contains("\"sides\":8.0"), "set_concept_param tuned sides to 8: \(live)")
}

// MARK: - Dialogs and Character: the app's write host

@Test func aDialogBindWritesThroughTheOverlayClosure() {
    let model = Model()
    var written: [(String, String)] = []
    let route = PanelWidgetEvents(
        model: model, panelId: nil, scope: [:],
        onDialogWrite: { k, v in written.append((k, "\(v ?? "nil")")) })
    let widget: [String: Any] = [
        "type": "select", "bind": ["value": "dialog.k"],
        "options": [["value": "a"], ["value": "b"]],
    ]
    let r = route.commit(widget, text: "b")
    #expect(r.outcome == "committed" && r.bindWritten)
    #expect(written.count == 1 && written.first?.0 == "k" && written.first?.1 == "b",
            "writes: \(written)")
}

@Test func aBehaviorThatClosesTheDialogClosesTheOverlay() {
    let model = Model()
    model.stateStore.initDialog("d", defaults: ["k": "a"])
    var closed = 0
    let route = PanelWidgetEvents(model: model, panelId: nil, scope: [:],
                                  onDialogWrite: { k, v in model.stateStore.setDialog(k, v) },
                                  onDialogClosed: { closed += 1 })
    let widget: [String: Any] = [
        "type": "select", "bind": ["value": "dialog.k"],
        "options": [["value": "a"], ["value": "b"]],
        "behavior": [["event": "change", "effects": [["close_dialog": NSNull()]]]],
    ]
    let r = route.commit(widget, text: "b")
    #expect(r.behaviorsRun == 1 && model.stateStore.getDialogId() == nil)
    #expect(closed == 1, "the overlay heard the store close the dialog")
}

@Test func clearingCharacterLeadingWritesTheAutoValue() {
    let model = Model()
    let character = "character_panel_content"
    let route = events(model, character)
    model.stateStore.setPanel(character, "font_size", 20.0)
    let r = route.commit(shipped(character, "ch_leading"), text: "  ")
    #expect(r.outcome == "committed" && r.bindWritten && r.value == nil)
    #expect(number(model.stateStore.getPanel(character, "leading")) == 24,
            "font_size 20 x 1.2, with no text selected to read it from")
}

// MARK: - The headless host seam

@Test func aHostWriteReceivesTheFieldAndItsBoundGlobal() {
    let store = StateStore()
    store.initPanel("p", defaults: ["f": 1.0])
    store.setActivePanel("p")
    var calls: [String] = []
    let host = WidgetEvent.Host(writeBind: { scope, key, value, global in
        calls.append("\(scope).\(key)=\(value ?? "nil") global=\(global ?? "nil")")
    })
    let widget: [String: Any] = ["type": "number_input", "bind": ["value": "panel.f"]]
    let panel: [String: Any] = ["init": ["f": "state.g"]]
    let r = WidgetEvent.commit(widget: widget, text: "7", store: store, panel: panel, host: host)
    #expect(r.bindWritten)
    #expect(calls == ["panel.f=7.0 global=g"], "calls: \(calls)")
    #expect(number(store.getPanel("p", "f")) == 1, "the host owns the write")
    #expect(store.get("g") == nil)
}

@Test func aHostDispatchReceivesEvaluatedParamsAndTheScopesOwnNames() {
    let store = StateStore()
    store.initPanel("p", defaults: ["f": 1.0])
    store.setActivePanel("p")
    var got: [(String, [String: Any], [String: Any])] = []
    let host = WidgetEvent.Host(
        scope: ["item": ["name": "n1"], "panel": ["f": 99.0]],
        dispatch: { a, p, c in got.append((a, p, c)) })
    let widget: [String: Any] = [
        "type": "number_input", "bind": ["value": "panel.f"],
        "behavior": [["event": "commit", "action": "act",
                      "params": ["name": "item.name", "now": "panel.f",
                                 "v": "event.value", "gone": "nothing.here"]]],
    ]
    let r = WidgetEvent.commit(widget: widget, text: "5", store: store, panel: nil, host: host)
    #expect(r.behaviorsRun == 1 && got.count == 1)
    guard let (action, params, ctx) = got.first else { return }
    #expect(action == "act")
    #expect(params["name"] as? String == "n1", "a scope name reaches the params")
    #expect(number(params["now"]) == 5, "the store, not the scope's stale panel")
    #expect(number(params["v"]) == 5)
    #expect(params["gone"] is NSNull, "a null param stays a null: \(params)")
    #expect(ctx["panel"] == nil && ctx["item"] != nil && ctx["event"] != nil,
            "ctx keys: \(ctx.keys.sorted())")
}

// MARK: - The Layers type filter's pick (the bank's §1.3)

// The menu used to compute the next checked set natively, and SORTED it. The
// declared route (`list_toggle`, WIDGET_EVENTS.md "Picking a dropdown item")
// APPENDS, so the two stores disagreed on order from the first pick. These
// drive the shipped widget through the app's route, as the menu now does.

private func filterAfter(_ picks: [(String, Bool)], from initial: [String]) -> [String]? {
    let model = Model()
    let route = events(model, "layers_panel_content")
    model.stateStore.setPanel("layers_panel_content", "type_filter", initial)
    let widget = shipped("layers_panel_content", "lp_filter_button")
    for (value, alt) in picks {
        let r = route.pick(widget, value: value, alt: alt)
        #expect(r.outcome == "committed", "\(value) alt=\(alt): \(r.outcome) \(r.reason ?? "")")
    }
    return model.stateStore.getPanel("layers_panel_content", "type_filter") as? [String]
}

@Test func aPlainPickTogglesByTheDeclaredRouteAndKeepsItsOrder() {
    #expect(filterAfter([("circle", false)], from: ["path"]) == ["path", "circle"],
            "appended, not sorted")
    #expect(filterAfter([("path", false)], from: ["path", "text"]) == ["text"])
}

@Test func anAltPickSolosAndASecondRestoresEverything() {
    #expect(filterAfter([("text", true)], from: ["path", "circle"]) == ["text"])
    #expect(filterAfter([("text", true), ("text", true)], from: ["path"]) == [])
}

@Test func theAllItemRunsItsOwnActionAndClearsTheFilter() {
    #expect(filterAfter([("__all__", false)], from: ["path", "circle"]) == [])
}

@Test func anItemsCheckIsItsValueInTheDeclaredList() {
    let widget = shipped("layers_panel_content", "lp_filter_button")
    let scope: [String: Any] = ["panel": ["type_filter": ["path", "text"]]]
    #expect(WidgetEvent.itemChecked(widget: widget, value: "path", scope: scope) == true)
    #expect(WidgetEvent.itemChecked(widget: widget, value: "circle", scope: scope) == false)
    // No declared list: the check is UNKNOWN, not unchecked.
    #expect(WidgetEvent.itemChecked(widget: ["type": "dropdown"], value: "path", scope: scope) == nil)
    #expect(WidgetEvent.itemChecked(widget: widget, value: "path", scope: ["panel": [:]]) == nil)
}

// MARK: - Opacity: its two inputs run the Properties law (W2b-8's mapping)

@Test func anOpacityCommitSetsTheSelectionsOpacityFromPercent() {
    let model = modelWithSelectedRect()
    let r = events(model, "opacity_panel_content")
        .commit(shipped("opacity_panel_content", "op_opacity"), text: "50")
    #expect(r.outcome == "committed")
    #expect(model.document.getElement([0, 0]).opacity == 0.5, "the panel is percent; the element is 0-1")
}

@Test func aBlendModePickSetsTheSelectionsBlendMode() {
    let model = modelWithSelectedRect()
    let r = events(model, "opacity_panel_content")
        .commit(shipped("opacity_panel_content", "op_mode"), text: "screen")
    #expect(r.outcome == "committed")
    #expect(model.document.getElement([0, 0]).blendMode == .screen)
}

// MARK: - Gradient slider: the stops kind through the app's route

@Test func aSliderDragThroughTheAppRouteWritesTheDocumentOnceAtTheRelease() {
    // WIDGET_EVENTS.md §The stops kind, over the app's host: the gesture's
    // writes go through the panel-write host, and the release's `commit`
    // behavior (gradient_stops) reaches the selection through the gradient
    // platform effect. The render scope is re-taken before each gesture, as
    // a re-render would.
    let model = modelWithSelectedRect()
    model.stateStore.set("fill_on_top", true)
    let widget = shipped(gradient, "grad_slider")
    let locations = { model.document.getElement([0, 0]).fillGradient?.stops.map(\.location) }
    let before = locations()
    let press = events(model, gradient).gesture(widget, name: "press", params: ["index": 0, "location": 0])
    #expect(press.outcome == "committed")
    _ = events(model, gradient).gesture(widget, name: "drag", params: ["location": 30, "dy": 0])
    let shown = model.stateStore.getPanel(gradient, "stops") as? [[String: Any]]
    #expect(number(shown?.first?["location"]) == 30)
    #expect(locations() == before, "a drag does not write the document")
    let release = events(model, gradient).gesture(widget, name: "release", params: ["location": 35, "dy": 0])
    #expect(release.outcome == "committed" && release.behaviorsRun == 1)
    #expect(locations()?.first == 35)
    #expect(model.stateStore.getPanel(gradient, "stops__press") is NSNull)
}

@Test func theSliderPointIsPercentAlongTheBarAndDyFromItsCentre() {
    // Mirrors renderer.rs's arm: the bar's centre line is y = 22.
    #expect(gradientSliderPoint(CGPoint(x: 50, y: 22), width: 200) == (25, 0))
    #expect(gradientSliderPoint(CGPoint(x: 0, y: 43), width: 200) == (0, 21))
    #expect(gradientSliderPoint(CGPoint(x: 240, y: 0), width: 200) == (120, -22))
    #expect(gradientSliderPoint(CGPoint(x: 5, y: 22), width: 0) == (0, 0))
}

@Test func aMidpointDiamondTakesAPressInTheBandAboveTheBar() {
    // Mirrors renderer.rs's arm: a 200 pt slider, one diamond at x = 100,
    // drawn 10 pt rotated, its target the band above the bar, 14 pt wide.
    let at = { (x: CGFloat, y: CGFloat) in gradientSliderMidpointAt(CGPoint(x: x, y: y), width: 200, midpoints: [50]) }
    #expect(at(100, 7) == 0 && at(103, 10) == 0 && at(105, 1) == 0)
    #expect(at(93, 7) == 0 && at(107, 7) == 0)
    #expect(at(92.5, 7) == nil && at(107.5, 7) == nil)
    #expect(at(100, 14) == nil && at(100, 22) == nil && at(100, -0.5) == nil)
    #expect(gradientSliderMidpointAt(CGPoint(x: 0, y: 7), width: 0, midpoints: [50]) == nil)
}

@Test func overlappingDiamondTargetsGoToTheNearerDiamondBothWays() {
    // Diamonds at 2.5 % and 7.5 % of 200 pt: x = 5 and 15, 10 pt apart.
    let at = { (x: CGFloat) in gradientSliderMidpointAt(CGPoint(x: x, y: 7), width: 200, midpoints: [2.5, 7.5]) }
    #expect(at(5) == 0 && at(9.9) == 0 && at(10.1) == 1 && at(15) == 1)
    #expect(at(10) == 0, "equidistant: the first, as renderer.rs and Windows")
}

@Test func theSliderKeysAreTheKeyboardTablesNames() {
    // Mirrors renderer.rs's `slider_key`: the arrows, Home and End, and both
    // deletes (the Mac's delete key is Backspace, its forward delete is
    // Delete); anything else names nothing, and the slider sends no gesture.
    #expect(gradientSliderKey(.leftArrow) == "Left")
    #expect(gradientSliderKey(.rightArrow) == "Right")
    #expect(gradientSliderKey(.home) == "Home")
    #expect(gradientSliderKey(.end) == "End")
    #expect(gradientSliderKey(.delete) == "Backspace")
    #expect(gradientSliderKey(.deleteForward) == "Delete")
    #expect(gradientSliderKey(.upArrow) == nil)
    #expect(gradientSliderKey(KeyEquivalent("q")) == nil)
}

// MARK: - Opacity: the mask column runs its YAML (row 169 slice 1b)
//
// Make Mask and the link indicator had NATIVE intercepts in
// `YamlPanelBodyView.handleWidgetClick` that ran the Controller and never read
// the `doc.op` behaviors the YAML declares. Without them the click takes this
// route, with the scope the dock builds (`buildPanelBodyContext`), and Make
// Mask reads `panel.new_masks_clipping`, which the Mac keeps on the layout's
// `OpacityPanelState`, not in the store.

private let opacity = "opacity_panel_content"

private func opacityRoute(_ model: Model, clipping: Bool) -> PanelWidgetEvents {
    let ws = WorkspaceData.load()!
    let ctx = buildPanelBodyContext(ws: ws, model: model, contentId: opacity,
                                    opacityPanel: OpacityPanelState(newMasksClipping: clipping))
    return PanelWidgetEvents(model: model, panelId: opacity, scope: ctx)
}

private func firstMask(_ model: Model) -> (clip: Bool, invert: Bool, linked: Bool)? {
    guard let path = model.document.selection.first?.path,
          let m = model.document.getElement(path).mask else { return nil }
    return (m.clip, m.invert, m.linked)
}

@Test func makeMaskRunsItsYamlAndReadsTheLayoutsClippingPreference() {
    for clipping in [true, false] {
        let model = modelWithSelectedRect()
        #expect(firstMask(model) == nil, "the control: no mask before the click")
        let made = opacityRoute(model, clipping: clipping).click(shipped(opacity, "op_make_mask"))
        #expect(made.outcome == "committed", "the click ran: \(made)")
        #expect(firstMask(model).map { [$0.clip, $0.invert, $0.linked] } == [clipping, false, true],
                "Make Mask, clipping=\(clipping)")
        opacityRoute(model, clipping: clipping).click(shipped(opacity, "op_link_indicator"))
        #expect(firstMask(model).map { [$0.clip, $0.invert, $0.linked] } == [clipping, false, false],
                "the link indicator unlinks")
        opacityRoute(model, clipping: clipping).press(shipped(opacity, "op_clip"))
        #expect(firstMask(model).map { [$0.clip, $0.invert, $0.linked] } == [!clipping, false, false],
                "Clip flips the shown value")
        opacityRoute(model, clipping: clipping).press(shipped(opacity, "op_invert_mask"))
        #expect(firstMask(model).map { [$0.clip, $0.invert, $0.linked] } == [!clipping, true, false],
                "Invert Mask flips the shown value")
        opacityRoute(model, clipping: clipping).click(shipped(opacity, "op_make_mask"))
        #expect(firstMask(model) == nil, "a second click releases")
    }
}

@Test func theOpacityPreviewsRunTheirYamlOnTheMac() {
    // Row 169 slice 3: the previews' acts from their YAML, the Mac's route for
    // a placeholder's click (`behavior`), with the click's modifiers.
    let model = modelWithSelectedRect()
    opacityRoute(model, clipping: true).click(shipped(opacity, "op_make_mask"))
    let path = model.document.selection[0].path
    let click = { (w: String, shift: Bool, alt: Bool) in
        _ = opacityRoute(model, clipping: true).behavior(
            shipped(opacity, w), event: "click", modifiers: ["shift": shift, "alt": alt])
    }
    click("op_mask_preview", false, false)
    #expect(model.editingTarget == .mask(path), "a plain click edits the mask")
    click("op_preview", false, false)
    #expect(model.editingTarget == .content, "the content preview edits the content")
    click("op_mask_preview", true, false)
    #expect(model.document.getElement(path).mask?.disabled == true, "Shift toggles mask.disabled")
    #expect(model.editingTarget == .content, "and leaves the target")
    click("op_mask_preview", false, true)
    #expect(model.maskIsolationPath == path, "Alt isolates the mask")
    click("op_mask_preview", false, true)
    #expect(model.maskIsolationPath == nil, "Alt again exits isolation")
}

@Test func theMacPanelBodyHasNoNativeOpacityMaskIntercept() throws {
    let tests = (#filePath as NSString).deletingLastPathComponent
    let path = ((tests as NSString).appendingPathComponent("../../Sources/Interpreter/YamlPanelBodyView.swift") as NSString)
        .standardizingPath
    let src = try String(contentsOfFile: path, encoding: .utf8)
    #expect(src.count > 10_000, "the control: the view's source was read")
    for widget in ["op_make_mask", "op_link_indicator"] {
        let needle = "id == " + "\"" + widget + "\""
        #expect(!src.contains(needle), "a native intercept for \(widget) remains")
    }
    // The two previews were keyed on their ids in renderPlaceholder.
    #expect(!src.contains("id == " + "\"op_preview\" || id == " + "\"op_mask_preview\""),
            "a native intercept for the previews remains")
    // Clip and Invert Mask were keyed on their checkbox's bind.
    for bind in ["selection_mask_clip", "selection_mask_invert"] {
        let needle = "case " + "\"" + bind + "\":"
        #expect(!src.contains(needle), "a native intercept for \(bind) remains")
    }
}

// MARK: - Opacity: the chevron's slider (row 175)

@Test func theOpacityChevronRevealsASliderThatCommitsLikeTheField() {
    let model = modelWithSelectedRect()
    let route = opacityRoute(model, clipping: true)
    #expect(model.stateStore.getPanel(opacity, "slider_shown") as? Bool != true, "starts hidden")
    route.click(shipped(opacity, "op_disclosure"))
    #expect(model.stateStore.getPanel(opacity, "slider_shown") as? Bool == true, "the chevron reveals the row")
    // The view's slider path: `handleSliderWrite` → `commitPanelField`, terminal on release.
    commitPanelField(model: model, panelId: opacity, key: "opacity", value: 40.0, terminal: true)
    #expect(abs(model.document.getElement([0, 0]).opacity - 0.4) < 1e-9,
            "the slider's commit writes the selection's opacity")
}

// MARK: - A dialog that an action opens is shown once

/// The Boolean panel's buttons run their action by a `dispatch:` effect, others
/// by `action:`. Either way the view hears once of a dialog that it opened: of
/// the notice after an operation that left a text as it was, as well.
@Test func theViewHearsOnceOfADialogThatAButtonOpened() {
    func square(_ x: Double) -> Element { .rect(Rect(x: x, y: 0, width: 10, height: 10)) }
    func opened(_ children: [Element], _ widget: [String: Any], alt: Bool = false) -> [String?] {
        let model = Model(document: Document(layers: [Layer(name: "L", children: children)],
                                             selection: Selection(children.indices.map { ElementSelection.all([0, $0]) })))
        var heard: [String?] = []
        var route = PanelWidgetEvents(model: model, panelId: "boolean_panel_content")
        route.onDialogOpened = { heard.append(model.stateStore.getDialogId()) }
        route.click(widget, modifiers: ["alt": alt])
        return heard
    }
    let text = Element.text(Text(x: 0, y: 0, content: "a"))
    for op in ["union", "subtract_front", "intersection", "exclude"] {
        let button = shipped("boolean_panel_content", "boolean_\(op)_button")
        for alt in [false, true] {
            #expect(opened([text, square(0), square(5)], button, alt: alt) == ["boolean_left_out_notice"], "\(op), alt \(alt)")
            #expect(opened([square(0), square(5)], button, alt: alt) == [], "\(op), alt \(alt): nothing was left out")
        }
    }
    #expect(opened([square(0)], ["type": "button", "action": "open_boolean_options"]) == ["boolean_options"])
}
