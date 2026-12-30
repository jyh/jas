import Foundation
import Testing
@testable import JasLib

// MARK: - Selection → Properties panel X/Y/W/H (decision-5 Part B.1)
//
// The Properties panel shows the selection's EVALUATED bounding box: each
// element's geometric bbox mapped through its own + ancestor transforms,
// axis-aligned, unioned. Mirrors the Python selection_evaluated_bounds tests.

private func propModel(_ elements: [Element], selected: [ElementPath]) -> Model {
    let layer = Layer(children: elements)
    let selection: Selection = selected.map { ElementSelection.all($0) }
    return Model(document: Document(layers: [layer], selectedLayer: 0,
                                    selection: selection))
}

private func rectT(_ x: Double, _ y: Double, _ w: Double, _ h: Double,
                   _ t: Transform? = nil) -> Element {
    .rect(Rect(x: x, y: y, width: w, height: h, transform: t))
}

@Test func evalBoundsUntransformedRect() {
    let doc = propModel([rectT(10, 20, 30, 40)], selected: [[0, 0]]).document
    let b = selectionEvaluatedBounds(doc)
    #expect(b.x == 10 && b.y == 20 && b.width == 30 && b.height == 40)
}

@Test func evalBoundsScaledRectGrows() {
    let doc = propModel([rectT(10, 20, 30, 40, Transform.scale(2))],
                        selected: [[0, 0]]).document
    let b = selectionEvaluatedBounds(doc)
    #expect(b.x == 20 && b.y == 40 && b.width == 60 && b.height == 80)
}

@Test func evalBoundsTranslatedRectShifts() {
    let doc = propModel([rectT(10, 20, 30, 40, Transform.translate(5, 7))],
                        selected: [[0, 0]]).document
    let b = selectionEvaluatedBounds(doc)
    #expect(b.x == 15 && b.y == 27 && b.width == 30 && b.height == 40)
}

@Test func evalBoundsRotate90SwapsExtents() {
    // 10x20 rect rotated 90deg -> 20x10 bbox.
    let doc = propModel([rectT(0, 0, 10, 20, Transform.rotate(90))],
                        selected: [[0, 0]]).document
    let b = selectionEvaluatedBounds(doc)
    #expect(abs(b.width - 20) < 1e-6)
    #expect(abs(b.height - 10) < 1e-6)
}

@Test func evalBoundsUnionOfTwo() {
    let doc = propModel([rectT(0, 0, 10, 10), rectT(100, 0, 10, 10)],
                        selected: [[0, 0], [0, 1]]).document
    let b = selectionEvaluatedBounds(doc)
    #expect(b.x == 0 && b.y == 0 && b.width == 110 && b.height == 10)
}

@Test func evalBoundsEmptySelectionIsZero() {
    let doc = propModel([rectT(10, 20, 30, 40)], selected: []).document
    let b = selectionEvaluatedBounds(doc)
    #expect(b.x == 0 && b.y == 0 && b.width == 0 && b.height == 0)
}

@Test func propertiesOverridesWriteRoundedBbox() {
    let model = propModel([rectT(10, 20, 30, 40, Transform.scale(2))],
                          selected: [[0, 0]])
    let o = propertiesPanelLiveOverrides(model: model)
    #expect((o["prop_x"] as? Double) == 20)
    #expect((o["prop_y"] as? Double) == 40)
    #expect((o["prop_w"] as? Double) == 60)
    #expect((o["prop_h"] as? Double) == 80)
}

/// The panel's BODY draws the box over the stored panel (`shownPanelState`):
/// the test above asks the reader alone, this what the body is handed.
@Test func thePropertiesPanelsBodyShowsTheSelectionsBox() throws {
    let ws = try #require(WorkspaceData.load()), pid = "properties_panel_content"
    let model = propModel([rectT(10, 20, 30, 40)], selected: [[0, 0]])
    model.stateStore.initPanel(pid, defaults: ws.panelStateDefaults(pid))
    let ctx = buildPanelBodyContext(ws: ws, model: model, contentId: pid, opacityPanel: OpacityPanelState())
    let panel = try #require(ctx["panel"] as? [String: Any])
    #expect((panel["prop_x"] as? Double) == 10)
    #expect((panel["prop_h"] as? Double) == 40)
}

private func readFixture(_ rel: String) throws -> [String: Any] {
    let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
    let data = try Data(contentsOf: root.appendingPathComponent("test_fixtures/\(rel)"))
    return try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
}

/// Several selected elements: a field is blank where they differ, in the
/// Character and the Object Properties panels (ruled 2026-12-29).
@MainActor @Test func severalElementsFollowTheSharedCases() throws {
    let cases = try #require(try readFixture("properties/several_elements.json")["cases"] as? [[String: Any]])
    #expect(cases.count >= 12)
    for c in cases {
        let name = try #require(c["name"] as? String)
        let drawn = try #require(c["elements"] as? [String]).joined()
        let doc = svgToDocument("<svg xmlns='http://www.w3.org/2000/svg'><g>\(drawn)</g></svg>")
        let model = Model(document: Document(
            layers: doc.layers, selectedLayer: 0,
            selection: try #require(c["select"] as? [Int]).map { ElementSelection.all([0, $0]) }))
        let panel = try #require(c["panel"] as? String)
        model.stateStore.initPanel("character_panel_content", defaults: [:])
        func ask(_ which: String) throws {
            for (key, want) in try #require(c[which] as? [String: Any], "\(name): \(which)") {
                let shown = panel == "opacity" ? shownPanelState("opacity_panel_content", model: model)
                    : panel == "character" ? characterPanelLiveOverrides(model: model) : propertiesPanelLiveOverrides(model: model)
                let got = try #require(shown?[key], "\(name): \(key)")
                let same: Bool
                switch got {
                case let on as Bool: same = on == (want as? Bool)
                case let n as Double: same = jsonNumber(want).map { abs($0 - n) < 0.01 } ?? false
                case let word as String: same = word == want as? String
                default: same = got is NSNull && want is NSNull
                }
                #expect(same, "\(name): \(key) shows \(got), want \(want)")
            }
        }
        try ask("shows")
        guard let commit = c["commit"] as? [Any] else { continue }
        commitPanelWidgetValue(model: model, panelId: "\(panel)_panel_content",
                               key: try #require(commit[0] as? String), value: commit[1])
        try ask("then")
    }
}

// MARK: - Part B.3: rotation / opacity / blend (one selected element)

@Test func propertiesAttrsFromFirstSelected() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10,
                                 opacity: 0.5,
                                 transform: Transform.rotate(90),
                                 blendMode: .multiply))
    let o = propertiesPanelLiveOverrides(model: propModel([rect], selected: [[0, 0]]))
    // Transform.rotate(90) is CW in SVG y-down space, so CCW display is -90.
    #expect(abs((o["prop_rotation"] as? Double ?? 0) + 90) < 0.01)
    #expect((o["prop_opacity"] as? Double) == 50)
    #expect((o["prop_blend"] as? String) == "multiply")
}

@Test func propertiesAttrsDefaultNoSelection() {
    let o = propertiesPanelLiveOverrides(model: propModel([rectT(0, 0, 10, 10)],
                                                          selected: []))
    #expect((o["prop_rotation"] as? Double) == 0)
    #expect((o["prop_opacity"] as? Double) == 100)
    #expect((o["prop_blend"] as? String) == "normal")
    #expect((o["prop_shear"] as? Double) == 0)
}

// MARK: - SHEAR-FIELD display (one selected element)

@Test func propertiesShearFromFirstSelected() {
    // T1: SHEAR_TOOL.md c = -tan(angle), so c=+1 reads -45 and shearMatrix(+30, "horizontal") reads +30.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10,
                                 transform: Transform(a: 1, b: 0, c: 1, d: 1,
                                                      e: 0, f: 0)))
    let o = propertiesPanelLiveOverrides(model: propModel([rect], selected: [[0, 0]]))
    #expect(abs((o["prop_shear"] as? Double ?? 0) + 45) < 0.01)
    let rect2 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10,
                                  transform: TransformApply.shearMatrix(angleDeg: 30, axis: "horizontal",
                                                                        axisAngleDeg: 0, rx: 5, ry: 5)))
    let o2 = propertiesPanelLiveOverrides(model: propModel([rect2], selected: [[0, 0]]))
    #expect(abs((o2["prop_shear"] as? Double ?? 0) - 30) < 0.01)
}

@Test func propertiesShearDefaultNoTransform() {
    let o = propertiesPanelLiveOverrides(model: propModel([rectT(0, 0, 10, 10)],
                                                          selected: [[0, 0]]))
    #expect((o["prop_shear"] as? Double) == 0)
}

// MARK: - RESOLVEDBOUNDS: an instance reports the box it OCCUPIES
//
// A symbol instance carries no coordinates of its own — its geometry is its
// master's, reached by id. `Element.geometricBounds` has no resolver, so it
// answered the zero box, and the Properties panel showed X/Y/W/H all zero for a
// shape plainly sitting elsewhere on the canvas.
//
// Worse in a group: the zero box is not absent, it is a phantom point AT THE
// ORIGIN that the children-union swallows, so a group holding one instance got
// a selection box reaching back to (0,0) across empty canvas.
//
// Twins of Rust's tests in document/evaluated_bounds.rs.

/// A master rect at (5,7,10,20) in `symbols`, one instance of it at [0,0].
private func docWithInstance() -> Document {
    let master = Element.rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1"))
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    return Document(layers: [Layer(children: [instance])], symbols: [master])
}

/// A group holding that same instance plus a rect at (100,100,10,10).
private func docWithGroupHoldingInstance() -> Document {
    let master = Element.rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1"))
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    let sibling = Element.rect(Rect(x: 100, y: 100, width: 10, height: 10))
    let group = Element.group(Group(children: [instance, sibling]))
    return Document(layers: [Layer(children: [group])], symbols: [master])
}

private func expectBBox(_ got: BBox?, _ want: (Double, Double, Double, Double),
                        _ what: String, sourceLocation: SourceLocation = #_sourceLocation) {
    guard let g = got else {
        Issue.record("\(what): expected a box, got nil", sourceLocation: sourceLocation)
        return
    }
    #expect(abs(g.x - want.0) < 1e-9 && abs(g.y - want.1) < 1e-9
            && abs(g.width - want.2) < 1e-9 && abs(g.height - want.3) < 1e-9,
            "\(what): expected \(want), got \(g)", sourceLocation: sourceLocation)
}

@Test func aPlacedSymbolInstanceReportsTheBoxItOccupies() {
    // Measured before the repair: (0,0,0,0).
    expectBBox(elementEvaluatedBBox(docWithInstance(), [0, 0]),
               (5, 7, 10, 20), "instance")
}

@Test func aGroupHoldingAnInstanceIsNotStretchedBackToTheOrigin() {
    // Measured before the repair: (0,0,110,110).
    expectBBox(elementEvaluatedBBox(docWithGroupHoldingInstance(), [0, 0]),
               (5, 7, 105, 103), "group with instance")
}

@Test func aDanglingInstanceStillReportsNothing() {
    // REFERENCE_GRAPH.md §3: unresolvable evaluates to empty. It draws nothing,
    // so there is no honest box — and the zero box is what this function has
    // always returned for "nothing to show". Unchanged.
    var doc = docWithInstance()
    doc = Document(layers: doc.layers, symbols: [])
    expectBBox(elementEvaluatedBBox(doc, [0, 0]), (0, 0, 0, 0), "dangling instance")
}

@Test func aGroupOfOnlyDanglingInstancesDoesNotClaimTheOrigin() {
    // The union must SKIP what occupies nothing rather than fold in a point at
    // (0,0) — otherwise the group claims a corner nothing is drawn in.
    var doc = docWithGroupHoldingInstance()
    doc = Document(layers: doc.layers, symbols: [])
    expectBBox(elementEvaluatedBBox(doc, [0, 0]),
               (100, 100, 10, 10), "group whose instance is dangling")
}

@Test func theResolverlessMethodsKeepAnsweringZeroForAnInstance() {
    // The forbidden fix, pinned (same guard as CONTAINERPAINT and RESOLVEDHIT):
    // widening `bounds` / `geometricBounds` would make them answer a question
    // they cannot see. They stay resolver-less and stay AGREEING WITH EACH OTHER.
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    #expect(instance.bounds == (x: 0, y: 0, width: 0, height: 0))
    #expect(instance.geometricBounds == (x: 0, y: 0, width: 0, height: 0))
}

// MARK: - delete_empty_artboards: the derivation the action consumes
//
// Twins of Rust's tests in document/evaluated_bounds.rs. The action's semantics
// are ruled in its own actions.yaml description: intersection against the
// element tree, delete artboards with no intersecting geometry, preserve
// position 1 if all are empty.

private func abAt(_ id: String, _ x: Double, _ y: Double) -> Artboard {
    Artboard(id: id, name: id, x: x, y: y, width: 100, height: 100)
}

private func docWith(_ artboards: [Artboard], _ elements: [Element]) -> Document {
    Document(layers: [Layer(children: elements)], artboards: artboards)
}

private func rectAt(_ x: Double, _ y: Double) -> Element {
    .rect(Rect(x: x, y: y, width: 10, height: 10))
}

@Test func anArtboardHoldingArtworkIsNotDeletable() {
    #expect(deletableEmptyArtboardIds(docWith([abAt("a", 0, 0)], [rectAt(5, 5)])).isEmpty)
}

@Test func anArtboardHoldingNothingIsDeletable() {
    let doc = docWith([abAt("a", 0, 0), abAt("b", 500, 0)], [rectAt(5, 5)])
    #expect(deletableEmptyArtboardIds(doc) == ["b"])
}

@Test func whenEveryArtboardIsEmptyPositionOneSurvives() {
    // "preserving position 1 if all are empty" — a document must keep an
    // artboard, so emptying them all is a broken invariant, not a tidy-up.
    let doc = docWith([abAt("a", 0, 0), abAt("b", 500, 0), abAt("c", 900, 0)], [])
    #expect(deletableEmptyArtboardIds(doc) == ["b", "c"])
}

@Test func anElementMerelyTouchingAnEdgeDoesNotOccupyTheArtboard() {
    // "b" spans x 500..600; the rect ends exactly at 500 and covers no area
    // inside it. Half-open, matching rectsIntersect.
    let doc = docWith([abAt("a", 0, 0), abAt("b", 500, 0)], [rectAt(490, 5)])
    #expect(deletableEmptyArtboardIds(doc) == ["b"])
}

@Test func aTransformedElementIsFoundWhereItIsDrawn() {
    // The whole reason this reads elementEvaluatedBBox and not `bounds`.
    let moved = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10,
                                  transform: Transform(a: 1, b: 0, c: 0, d: 1, e: 520, f: 20)))
    let doc = docWith([abAt("a", 0, 0), abAt("b", 500, 0)], [moved])
    #expect(deletableEmptyArtboardIds(doc) == ["a"])
}

/// Row 906(a): every half turn (`rotate(180)` from SVG, `180` typed, two
/// quarter turns in either direction, `-180` typed, and near-half-turn
/// rounding to `-180.00`) reads `+180` in the Properties panel.
@Test func halfTurnReadsPositive180() {
    func rotOf(_ t: Transform) -> Double? {
        let m = propModel([rectT(10, 20, 30, 40, t)], selected: [[0, 0]])
        return propertiesPanelLiveOverrides(model: m)["prop_rotation"] as? Double
    }

    // 1. SVG rotate(180)
    let rawSvgDoc = svgToDocument(
        #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="10" y="20" width="30" height="40" transform="rotate(180)"/></svg>"#
    )
    let svgDoc = Document(layers: rawSvgDoc.layers, selectedLayer: 0, selection: [ElementSelection.all([0, 0])])
    let svgRot = propertiesPanelLiveOverrides(model: Model(document: svgDoc))["prop_rotation"] as? Double
    #expect(svgRot == 180.0)

    // 2. 180 typed
    let mPos = propModel([rectT(10, 20, 30, 40)], selected: [[0, 0]])
    applyPropertiesField(controller: Controller(model: mPos), field: "rotation", value: 180.0)
    #expect((propertiesPanelLiveOverrides(model: mPos)["prop_rotation"] as? Double) == 180.0)

    // 3. Two quarter turns (CW and CCW)
    let tCw2 = Transform.rotate(90).multiply(Transform.rotate(90))
    let tCcw2 = Transform.rotate(-90).multiply(Transform.rotate(-90))
    #expect(rotOf(tCw2) == 180.0)
    #expect(rotOf(tCcw2) == 180.0)

    // 4. -180 typed
    let mNeg = propModel([rectT(10, 20, 30, 40)], selected: [[0, 0]])
    applyPropertiesField(controller: Controller(model: mNeg), field: "rotation", value: -180.0)
    #expect((propertiesPanelLiveOverrides(model: mNeg)["prop_rotation"] as? Double) == 180.0)

    // 5. Near-half-turn rounding to -180.00
    let tNear = Transform(a: -1, b: 1e-5, c: -1e-5, d: -1, e: 0, f: 0)
    #expect(rotOf(tNear) == 180.0)

    // Controls: 360 -> +0.0, other angles keep their sign.
    let r360 = rotOf(Transform.rotate(360)) ?? -1
    #expect(r360 == 0.0 && r360.sign == .plus)
    #expect(rotOf(Transform.rotate(90)) == -90.0)
    #expect(rotOf(Transform.rotate(-90)) == 90.0)
    #expect(rotOf(Transform.rotate(179)) == -179.0)
    #expect(rotOf(Transform.rotate(-179)) == 179.0)

    // 6. Multi-selection with two shapes at 180 deg: reads +180 and re-committing
    // 180 computes a 0 deg delta (exact identity, not a 360 deg turn).
    let rawMultiDoc = svgToDocument(
        #"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"><rect x="10" y="20" width="30" height="40" transform="rotate(180)"/><rect x="80" y="20" width="30" height="40" transform="rotate(180)"/></svg>"#
    )
    let multiDoc = Document(
        layers: rawMultiDoc.layers,
        selectedLayer: 0,
        selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 1])]
    )
    let mMulti = Model(document: multiDoc)
    #expect((propertiesPanelLiveOverrides(model: mMulti)["prop_rotation"] as? Double) == 180.0)
    let beforeT0 = mMulti.document.tryGetElement([0, 0])?.transform
    let beforeT1 = mMulti.document.tryGetElement([0, 1])?.transform
    applyPropertiesField(controller: Controller(model: mMulti), field: "rotation", value: 180.0)
    #expect((propertiesPanelLiveOverrides(model: mMulti)["prop_rotation"] as? Double) == 180.0)
    #expect(mMulti.document.tryGetElement([0, 0])?.transform == beforeT0)
    #expect(mMulti.document.tryGetElement([0, 1])?.transform == beforeT1)
}
