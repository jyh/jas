import Testing
@testable import JasLib

/// Helper: create a Selection from element paths.
private func sel(_ paths: ElementPath...) -> Selection {
    paths.map { ElementSelection(path: $0) }
}

/// Helper: create a Selection with each path selected as a whole.
private func selAllCPs(_ doc: Document, _ paths: ElementPath...) -> Selection {
    paths.map { p in
        let _ = doc.getElement(p)
        return ElementSelection.all(p)
    }
}

/// Helper: extract the set of paths from a Selection.
private func selPaths(_ selection: Selection) -> Set<ElementPath> {
    Set(selection.map(\.path))
}

@Test func controllerDefaultDocument() {
    let ctrl = Controller()
    #expect(ctrl.model.filename.hasPrefix("Untitled-"))
    #expect(ctrl.document.layers.count == 1)
}

@Test func controllerInitialFilename() {
    let model = Model(filename: "Test")
    let ctrl = Controller(model: model)
    #expect(ctrl.model.filename == "Test")
}

@Test func controllerSetFilename() {
    let ctrl = Controller()
    ctrl.setFilename("New Name")
    #expect(ctrl.model.filename == "New Name")
}

@Test func controllerAddLayer() {
    let ctrl = Controller()
    let layer = Layer(name: "L1", children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10))])
    ctrl.addLayer(layer)
    #expect(ctrl.document.layers.count == 2)
    #expect(ctrl.document.layers[1].name == "L1")
}

@Test func controllerRemoveLayer() {
    let l1 = Layer(name: "A", children: [])
    let l2 = Layer(name: "B", children: [])
    let model = Model(document: Document(layers: [l1, l2]))
    let ctrl = Controller(model: model)
    ctrl.removeLayer(at: 0)
    #expect(ctrl.document.layers.count == 1)
    #expect(ctrl.document.layers[0].name == "B")
}

@Test func controllerRemoveLayerRemapsSelectionFocusAndUndo() {
    let mask = Mask(
        subtreeElement: .group(Group(children: [.rect(Rect(x: 0, y: 0, width: 5, height: 5, id: "m"))])),
        clip: true, invert: false, disabled: false, linked: true, unlinkTransform: nil
    )
    let r0 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "r0"))
    let r1 = Element.rect(Rect(x: 20, y: 0, width: 10, height: 10, mask: mask, id: "r1"))
    let doc = Document(
        layers: [Layer(name: "A", children: [r0]), Layer(name: "B", children: [r1])],
        selectedLayer: 1,
        selection: [ElementSelection.all([1, 0])]
    )
    let model = Model(document: doc)
    model.editingTarget = .mask([1, 0])
    model.maskIsolationPath = [1, 0]
    let marker: [String: Any] = ["__path__": [1, 0]]
    model.stateStore.initPanel("align_panel_content", defaults: [:])
    model.stateStore.set("align_key_object_path", marker)
    model.stateStore.setPanel("align_panel_content", "key_object_path", marker)
    let ctrl = Controller(model: model)
    ctrl.removeLayer(at: 0)
    #expect(model.document.selectedLayer == 0)
    #expect(model.document.selection.map(\.path) == [[0, 0]])
    #expect(model.editingTarget == .mask([0, 0]))
    #expect(model.maskIsolationPath == [0, 0])
    #expect(alignPathValue(model.stateStore.getPanel("align_panel_content", "key_object_path")) == [0, 0])
    model.undo()
    #expect(model.document.selectedLayer == 1)
    #expect(model.document.selection.map(\.path) == [[1, 0]])
    #expect(model.editingTarget == .mask([1, 0]))
    #expect(model.maskIsolationPath == [1, 0])
    #expect(alignPathValue(model.stateStore.getPanel("align_panel_content", "key_object_path")) == [1, 0])
}

@Test func controllerSetDocument() {
    let ctrl = Controller()
    ctrl.setDocument(Document(layers: []))
    #expect(ctrl.document.layers.count == 0)
}

@Test func controllerSetDocumentNotifiesModel() {
    let model = Model()
    let ctrl = Controller(model: model)
    var received: [Int] = []
    model.onDocumentChanged { doc in received.append(doc.layers.count) }
    ctrl.setDocument(Document(layers: []))
    #expect(received == [0])
}

// MARK: - Selection controller tests

private func makeSelectionCtrl() -> Controller {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let line1 = Element.line(Line(x1: 0, y1: 0, x2: 5, y2: 5))
    let line2 = Element.line(Line(x1: 1, y1: 1, x2: 2, y2: 2))
    let group = Element.group(Group(children: [line1, line2]))
    let layer = Layer(name: "L0", children: [rect, group])
    let doc = Document(layers: [layer])
    return Controller(model: Model(document: doc))
}

@Test func controllerSetSelection() {
    let ctrl = makeSelectionCtrl()
    let s = sel([0, 0])
    ctrl.setSelection(s)
    #expect(selPaths(ctrl.document.selection) == [[0, 0]])
}

@Test func controllerSetSelectionClears() {
    let ctrl = makeSelectionCtrl()
    ctrl.setSelection(sel([0, 0]))
    ctrl.setSelection([])
    #expect(ctrl.document.selection.isEmpty)
}

@Test func controllerSelectElementDirectChild() {
    let ctrl = makeSelectionCtrl()
    ctrl.selectElement([0, 0])
    #expect(selPaths(ctrl.document.selection) == [[0, 0]])
}

@Test func controllerSelectElementInGroup() {
    let ctrl = makeSelectionCtrl()
    ctrl.selectElement([0, 1, 0])
    // THE GROUP ALONE (§20, 2026-07-29). Clicking a child still selects the
    // group — that is what the artist sees, and it is unchanged. What changed
    // is that the group's SIBLINGS are no longer written into the selection
    // alongside it: that shape is what `copySelection` misreads as "copy the
    // group, then copy each member INTO the source".
    #expect(selPaths(ctrl.document.selection) == [[0, 1]])
    // THE 'AS IF' SURVIVES — every member's row is still marked in the panel.
    let sel = ctrl.document.selectedPaths
    #expect(pathIsSelectedOrUnder(sel, [0, 1, 0]) && pathIsSelectedOrUnder(sel, [0, 1, 1]),
            "both members' rows stay marked")
}

@Test func controllerSelectElementInGroupOtherChild() {
    let ctrl = makeSelectionCtrl()
    ctrl.selectElement([0, 1, 1])
    // THE GROUP ALONE (§20, 2026-07-29). Clicking a child still selects the
    // group — that is what the artist sees, and it is unchanged. What changed
    // is that the group's SIBLINGS are no longer written into the selection
    // alongside it: that shape is what `copySelection` misreads as "copy the
    // group, then copy each member INTO the source".
    #expect(selPaths(ctrl.document.selection) == [[0, 1]])
    // THE 'AS IF' SURVIVES — every member's row is still marked in the panel.
    let sel = ctrl.document.selectedPaths
    #expect(pathIsSelectedOrUnder(sel, [0, 1, 0]) && pathIsSelectedOrUnder(sel, [0, 1, 1]),
            "both members' rows stay marked")
}

@Test func controllerSelectElementNotifies() {
    let ctrl = makeSelectionCtrl()
    var count = 0
    ctrl.model.onDocumentChanged { _ in count += 1 }
    ctrl.selectElement([0, 0])
    #expect(count == 1)
}

@Test func controllerSelectElementLayerPath() {
    let ctrl = makeSelectionCtrl()
    ctrl.selectElement([0])
    #expect(selPaths(ctrl.document.selection) == [[0]])
}

// MARK: - Marquee selection tests

private func makeMarqueeCtrl() -> Controller {
    let rectFar = Element.rect(Rect(x: 100, y: 100, width: 10, height: 10))
    let line1 = Element.line(Line(x1: 0, y1: 0, x2: 5, y2: 5))
    let line2 = Element.line(Line(x1: 1, y1: 1, x2: 2, y2: 2))
    let group = Element.group(Group(children: [line1, line2]))
    let layer = Layer(name: "L0", children: [rectFar, group])
    return Controller(model: Model(document: Document(layers: [layer])))
}

@Test func selectRectHitsElement() {
    let ctrl = makeMarqueeCtrl()
    ctrl.selectRect(x: 99, y: 99, width: 12, height: 12)
    #expect(selPaths(ctrl.document.selection).contains([0, 0]))
}

@Test func selectRectMissesAll() {
    let ctrl = makeMarqueeCtrl()
    ctrl.selectRect(x: 200, y: 200, width: 10, height: 10)
    #expect(ctrl.document.selection.isEmpty)
}

/// A band that touches only part of a group still selects the group — the
/// marquee ASKS about members. §16.4 (RULED 2026-07-29) changed only its
/// ANSWER: the group alone, not the group and its members.
///
/// This test was `selectRectGroupExpansion` and required
/// `[[0,1], [0,1,0], [0,1,1]]`. The question it asks is unchanged and still
/// worth asking: the band here is 7x7 and misses `line1`'s far end entirely,
/// so a group only PARTIALLY covered must still come back.
@Test func selectRectSelectsAGroupItOnlyPartiallyCovers() {
    let ctrl = makeMarqueeCtrl()
    ctrl.selectRect(x: -1, y: -1, width: 7, height: 7)
    #expect(selPaths(ctrl.document.selection) == [[0, 1]])
}

@Test func selectRectReplacesPrevious() {
    let ctrl = makeMarqueeCtrl()
    ctrl.setSelection(sel([0, 0]))
    ctrl.selectRect(x: 200, y: 200, width: 10, height: 10)
    #expect(ctrl.document.selection.isEmpty)
}

/// A band over everything returns every TOP-LEVEL object, a group counting as
/// one (§16.3, extended to the marquee by §16.4).
///
/// This test previously required `[0,1,0]` and `[0,1,1]` — the group's members
/// — alongside the rect. It now requires their absence, which is the assertion
/// that matters: a selection holding both a group and its own members is the
/// shape `copySelection` misreads as "copy the group, then copy each member
/// into the source group".
@Test func selectRectMultipleElements() {
    let ctrl = makeMarqueeCtrl()
    ctrl.selectRect(x: -1, y: -1, width: 120, height: 120)
    let paths = selPaths(ctrl.document.selection)
    #expect(paths == [[0, 0], [0, 1]],
            "the rect and the group, each once and nothing under them; got \(paths)")
}

// MARK: - Precise geometric hit-testing tests

@Test func selectRectMissesDiagonalLineCorner() {
    let line = Element.line(Line(x1: 0, y1: 0, x2: 100, y2: 100))
    let layer = Layer(name: "L0", children: [line])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectRect(x: 80, y: 0, width: 20, height: 20)
    #expect(ctrl.document.selection.isEmpty)
}

@Test func selectRectHitsDiagonalLine() {
    let line = Element.line(Line(x1: 0, y1: 0, x2: 100, y2: 100))
    let layer = Layer(name: "L0", children: [line])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectRect(x: 40, y: 40, width: 20, height: 20)
    #expect(selPaths(ctrl.document.selection).contains([0, 0]))
}

@Test func selectRectStrokeOnlyRectInteriorMisses() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 100, height: 100))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectRect(x: 30, y: 30, width: 10, height: 10)
    #expect(ctrl.document.selection.isEmpty)
}

@Test func selectRectFilledRectInteriorHits() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 100, height: 100,
                                  fill: Fill(color: Color(r: 1, g: 0, b: 0))))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectRect(x: 30, y: 30, width: 10, height: 10)
    #expect(selPaths(ctrl.document.selection).contains([0, 0]))
}

// MARK: - D1: a marquee must not reach into a LOCKED layer

// PER-PORT, and here is why: no shared conformance fixture can express
// this. Every document case in the cross-language corpus is seeded from
// a `setup_svg`, and the SVG codec does not persist `locked` at ALL --
// `Svg.swift` has zero occurrences of the token, so a layer parsed from
// SVG is always unlocked. The corpus is structurally blind to lock as a
// PRECONDITION (SCOPE-effective-locked.md §5, P2). Until the codec
// carries it, a locked-layer behaviour can only be pinned in-port, and
// jas_dioxus carries the mirror of these three in `controller.rs`.
//
// D1 itself (SCOPE-effective-locked.md §3): `selectFlat` skipped a layer
// only for `visibility == .invisible`; jas_dioxus `select_flat` skipped
// it for `layer.locked() || layer_vis == Visibility::Invisible`. So
// rubber-banding across a locked layer selected its contents here and
// not there.

/// Two layers, one rect each, side by side and both inside any marquee
/// large enough to cover them. Layer 0 is LOCKED, layer 1 is not.
private func makeLockedLayerCtrl(lockFirst: Bool) -> Controller {
    let locked = Layer(name: "Locked",
                       children: [.rect(Rect(x: 0, y: 0, width: 10, height: 10))],
                       locked: lockFirst)
    let open = Layer(name: "Open",
                     children: [.rect(Rect(x: 20, y: 0, width: 10, height: 10))])
    return Controller(model: Model(document: Document(layers: [locked, open])))
}

/// Positive control: with NOTHING locked the same marquee reaches both
/// rects. Without this the locked assertion below could pass for a
/// geometric reason and never see the guard at all.
@Test func selectRectReachesBothLayersWhenNothingIsLocked() {
    let ctrl = makeLockedLayerCtrl(lockFirst: false)
    ctrl.selectRect(x: -1, y: -1, width: 120, height: 120)
    #expect(selPaths(ctrl.document.selection) == [[0, 0], [1, 0]])
}

@Test func selectRectSkipsALockedLayerAndKeepsGoing() {
    let ctrl = makeLockedLayerCtrl(lockFirst: true)
    ctrl.selectRect(x: -1, y: -1, width: 120, height: 120)
    // Only the unlocked layer's rect. `[1, 0]` also proves the guard
    // CONTINUES rather than aborting the layer walk.
    #expect(selPaths(ctrl.document.selection) == [[1, 0]])
}

/// `selectPolygon` (the lasso) shares `selectFlat` with `selectRect`, so
/// it inherits the same guard -- asserted, not assumed.
@Test func selectPolygonSkipsALockedLayer() {
    let ctrl = makeLockedLayerCtrl(lockFirst: true)
    ctrl.selectPolygon(polygon: [(-1, -1), (120, -1), (120, 120), (-1, 120)])
    #expect(selPaths(ctrl.document.selection) == [[1, 0]])
}

// MARK: - Control point selection tests

@Test func selectControlPoint() {
    let line = Element.line(Line(x1: 10, y1: 20, x2: 50, y2: 60))
    let layer = Layer(name: "L0", children: [line])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectControlPoint(path: [0, 0], index: 1)
    #expect(ctrl.document.selection.count == 1)
    let es = ctrl.document.selection.first!
    #expect(es.path == [0, 0])
    #expect(es.kind == .partial(SortedCps([1])))
}

@Test func defaultElementSelectionFlags() {
    let ctrl = makeSelectionCtrl()
    ctrl.selectElement([0, 0])
    let es = ctrl.document.selection.first!
    // selectElement marks the element as a whole.
    #expect(es.kind == .all)
}

// MARK: - Direct selection tests

/// HANDLEPHANTOM, at the gesture. Twin of Rust's
/// `a_marquee_at_the_origin_does_not_grab_an_instance_drawn_elsewhere`.
/// The resolver-less `controlPointPositions` collapsed a symbol instance's four
/// corners onto (0,0), so every instance in the document answered a marquee
/// dropped near the origin.
@Test func aMarqueeAtTheOriginDoesNotGrabAnInstanceDrawnElsewhere() {
    let master = Element.rect(Rect(x: 200, y: 200, width: 10, height: 20, id: "m1"))
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    let doc = Document(layers: [Layer(name: "L0", children: [instance])],
                       symbols: [master])
    let ctrl = Controller(model: Model(document: doc))

    ctrl.directSelectRect(x: 0, y: 0, width: 5, height: 5)
    #expect(ctrl.document.selection.isEmpty,
            "nothing is drawn at the origin, so nothing may be selected there")

    ctrl.directSelectRect(x: 195, y: 195, width: 30, height: 40)
    #expect(ctrl.document.selection.count == 1,
            "the instance is selectable at the corners it really has")
}

/// The handles themselves: the selection BOX already resolved, so a selected
/// instance drew its box on the artwork with its four handles in the corner of
/// the document.
@Test func aSelectedInstanceGetsHandlesOnItsArtworkNotAtTheOrigin() {
    let master = Element.rect(Rect(x: 5, y: 7, width: 10, height: 20, id: "m1"))
    let instance = Element.live(.reference(ReferenceElem(
        target: ElementRef("m1"), name: nil, id: "i1")))
    let doc = Document(layers: [Layer(name: "L0", children: [instance])],
                       symbols: [master])

    let resolver = IdIndexResolver(index: rebuildIdIndex(doc))
    let cps = doc.layers[0].children[0].controlPointPositions(resolvedBy: resolver)
    #expect(cps.count == 4)
    #expect(cps[0] == (5, 7) && cps[1] == (15, 7)
            && cps[2] == (15, 27) && cps[3] == (5, 27),
            "the handles sit on the corners of the box the artist can see")
}


@Test func directSelectRectNoGroupExpansion() {
    let line1 = Element.line(Line(x1: 0, y1: 0, x2: 5, y2: 5))
    let line2 = Element.line(Line(x1: 50, y1: 50, x2: 55, y2: 55))
    let group = Element.group(Group(children: [line1, line2]))
    let layer = Layer(name: "L0", children: [group])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.directSelectRect(x: -1, y: -1, width: 7, height: 7)
    let paths = selPaths(ctrl.document.selection)
    #expect(paths.contains([0, 0, 0]))
    #expect(!paths.contains([0, 0, 1]))
}

@Test func directSelectRectSelectsOnlyHitCPs() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 100, height: 100))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.directSelectRect(x: -5, y: -5, width: 10, height: 10)
    #expect(ctrl.document.selection.count == 1)
    let es = ctrl.document.selection.first!
    #expect(es.path == [0, 0])
    #expect(es.kind == .partial(SortedCps([0])))
}

@Test func directSelectRectBodyOnlyYieldsPartialEmpty() {
    // The marquee covers the line's body (it crosses through
    // (40,40)–(60,60)) but neither endpoint is inside. The Direct
    // Selection tool must not promote "body intersects" to "every CP
    // selected" (which is what `.all` would mean) — the element is
    // selected with an empty CP set instead.
    let line = Element.line(Line(x1: 0, y1: 0, x2: 100, y2: 100))
    let layer = Layer(name: "L0", children: [line])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.directSelectRect(x: 40, y: 40, width: 20, height: 20)
    #expect(ctrl.document.selection.count == 1)
    let es = ctrl.document.selection.first!
    #expect(es.kind == .partial(SortedCps([])))
}

@Test func directSelectRectMissesElement() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.directSelectRect(x: 200, y: 200, width: 10, height: 10)
    #expect(ctrl.document.selection.isEmpty)
}

@Test func moveControlPointsPartialEmptyIsNoop() {
    // `moveControlPoints` on a Rect with `.partial([])` must return
    // the element unchanged — no position change and critically no
    // primitive-type change. Prior to the guard, the Rect would
    // fall through to the polygon-conversion branch (since
    // `isAll(4)` is false for an empty set) and be silently
    // converted to a Polygon at its original coordinates.
    let rect = Element.rect(Rect(x: 1, y: 2, width: 10, height: 20))
    let moved = rect.moveControlPoints(.partial(SortedCps([])), dx: 5, dy: 7)
    #expect(moved == rect)
    if case .rect = moved {} else {
        Issue.record("expected rect to stay a Rect, got \(moved)")
    }
}

// MARK: - Visibility / Hide / Show All

@Test func visibilityOrderingInvisibleLessOutlineLessPreview() {
    #expect(Visibility.invisible < Visibility.outline)
    #expect(Visibility.outline < Visibility.preview)
    #expect(min(Visibility.preview, Visibility.outline) == .outline)
    #expect(min(Visibility.outline, Visibility.invisible) == .invisible)
}

@Test func hideSelectionSetsInvisibleAndClearsSelection() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectElement([0, 0])
    ctrl.hideSelection()
    #expect(ctrl.document.selection.isEmpty)
    #expect(ctrl.document.getElement([0, 0]).visibility == .invisible)
}

@Test func hiddenElementNotSelectableViaRect() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectElement([0, 0])
    ctrl.hideSelection()
    ctrl.selectRect(x: -1, y: -1, width: 12, height: 12)
    let paths = selPaths(ctrl.document.selection)
    #expect(!paths.contains([0, 0]))
}

@Test func hiddenElementNotSelectableViaSelectElement() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectElement([0, 0])
    ctrl.hideSelection()
    ctrl.selectElement([0, 0])
    #expect(ctrl.document.selection.isEmpty)
}

@Test func invisibleGroupCapsChildren() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let g = Element.group(Group(children: [r]))
    let layer = Layer(name: "L0", children: [g])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectElement([0, 0])
    ctrl.hideSelection()
    let doc = ctrl.document
    // Group itself is Invisible
    #expect(doc.getElement([0, 0]).visibility == .invisible)
    // Child's own flag is unchanged
    #expect(doc.getElement([0, 0, 0]).visibility == .preview)
    // But effective visibility of child is Invisible
    #expect(doc.effectiveVisibility([0, 0, 0]) == .invisible)
}

@Test func showAllResetsAndSelectsNewlyShown() {
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let r2 = Element.rect(Rect(x: 50, y: 50, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r1, r2])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.setSelection([
        ElementSelection.all([0, 0]),
        ElementSelection.all([0, 1]),
    ])
    ctrl.hideSelection()
    ctrl.showAll()
    let doc = ctrl.document
    #expect(doc.getElement([0, 0]).visibility == .preview)
    #expect(doc.getElement([0, 1]).visibility == .preview)
    let paths = selPaths(doc.selection)
    #expect(paths.contains([0, 0]))
    #expect(paths.contains([0, 1]))
    #expect(paths.count == 2)
}

/// Of a hidden element in a hidden group only the group is selected. Rust:
/// `show_all_selects_the_outermost_that_it_shows`.
@Test func showAllSelectsTheOutermostThatItShows() {
    let hidden = Element.rect(Rect(x: 0, y: 0, width: 9, height: 9)).withVisibility(.invisible)
    let group = Element.group(Group(children: [hidden])).withVisibility(.invisible)
    let ctrl = Controller(model: Model(document: Document(layers: [Layer(name: "L0", children: [group, hidden])])))
    ctrl.showAll()
    #expect(ctrl.document.selection.map(\.path) == [[0, 0], [0, 1]])
}

@Test func showAllNothingHiddenLeavesEmptySelection() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.showAll()
    #expect(ctrl.document.selection.isEmpty)
}

// MARK: - Group selection tests

@Test func groupSelectRectNoGroupExpansion() {
    let line1 = Element.line(Line(x1: 0, y1: 0, x2: 5, y2: 5))
    let line2 = Element.line(Line(x1: 50, y1: 50, x2: 55, y2: 55))
    let group = Element.group(Group(children: [line1, line2]))
    let layer = Layer(name: "L0", children: [group])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.groupSelectRect(x: -1, y: -1, width: 7, height: 7)
    let paths = selPaths(ctrl.document.selection)
    #expect(paths.contains([0, 0, 0]))
    #expect(!paths.contains([0, 0, 1]))
}

@Test func groupSelectRectSelectsAllCPs() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 100, height: 100))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.groupSelectRect(x: -5, y: -5, width: 10, height: 10)
    #expect(ctrl.document.selection.count == 1)
    let es = ctrl.document.selection.first!
    #expect(es.kind == .all)
}

@Test func groupSelectRectMissesElement() {
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.groupSelectRect(x: 200, y: 200, width: 10, height: 10)
    #expect(ctrl.document.selection.isEmpty)
}

// MARK: - Extend (shift-toggle) selection tests

@Test func extendAddsNewElement() {
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let r2 = Element.rect(Rect(x: 50, y: 50, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r1, r2])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectRect(x: -1, y: -1, width: 12, height: 12)
    #expect(selPaths(ctrl.document.selection) == [[0, 0]])
    ctrl.selectRect(x: 49, y: 49, width: 12, height: 12, extend: true)
    #expect(selPaths(ctrl.document.selection) == [[0, 0], [0, 1]])
}

@Test func extendRemovesExistingElement() {
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let r2 = Element.rect(Rect(x: 50, y: 50, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r1, r2])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectRect(x: -1, y: -1, width: 70, height: 70)
    #expect(selPaths(ctrl.document.selection) == [[0, 0], [0, 1]])
    ctrl.selectRect(x: -1, y: -1, width: 12, height: 12, extend: true)
    #expect(selPaths(ctrl.document.selection) == [[0, 1]])
}

@Test func extendDirectSelect() {
    let l1 = Element.line(Line(x1: 0, y1: 0, x2: 5, y2: 5))
    let l2 = Element.line(Line(x1: 50, y1: 50, x2: 55, y2: 55))
    let layer = Layer(name: "L0", children: [l1, l2])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.directSelectRect(x: -1, y: -1, width: 7, height: 7)
    #expect(selPaths(ctrl.document.selection) == [[0, 0]])
    ctrl.directSelectRect(x: 49, y: 49, width: 7, height: 7, extend: true)
    #expect(selPaths(ctrl.document.selection) == [[0, 0], [0, 1]])
}

@Test func extendDirectSelectTogglesCPs() {
    // Rect at (0,0) size 10x10 — CPs at (0,0), (10,0), (10,10), (0,10)
    let r = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    // Direct select top-left corner CP 0 at (0,0)
    ctrl.directSelectRect(x: -1, y: -1, width: 2, height: 2)
    let sel0 = ctrl.document.selection.first { $0.path == [0, 0] }!
    #expect(sel0.kind == .partial(SortedCps([0])))
    // Shift-direct-select top-right corner CP 1 at (10,0) — should add CP
    ctrl.directSelectRect(x: 9, y: -1, width: 2, height: 2, extend: true)
    let sel1 = ctrl.document.selection.first { $0.path == [0, 0] }!
    #expect(sel1.kind == .partial(SortedCps([0, 1])))
    // Shift-direct-select top-left again — should remove CP 0, keep CP 1
    ctrl.directSelectRect(x: -1, y: -1, width: 2, height: 2, extend: true)
    let sel2 = ctrl.document.selection.first { $0.path == [0, 0] }!
    #expect(sel2.kind == .partial(SortedCps([1])))
}

@Test func extendGroupSelect() {
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let r2 = Element.rect(Rect(x: 50, y: 50, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r1, r2])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.groupSelectRect(x: -1, y: -1, width: 12, height: 12)
    #expect(selPaths(ctrl.document.selection) == [[0, 0]])
    ctrl.groupSelectRect(x: 49, y: 49, width: 12, height: 12, extend: true)
    #expect(selPaths(ctrl.document.selection) == [[0, 0], [0, 1]])
}

// MARK: - Control point positions tests

@Test func lineControlPointPositions() {
    let line = Element.line(Line(x1: 10, y1: 20, x2: 30, y2: 40))
    let cps = line.controlPointPositions
    #expect(cps.count == 2)
    #expect(cps[0] == (10, 20))
    #expect(cps[1] == (30, 40))
}

@Test func rectControlPointPositions() {
    let r = Element.rect(Rect(x: 5, y: 10, width: 20, height: 30))
    let cps = r.controlPointPositions
    #expect(cps.count == 4)
    #expect(cps[0] == (5, 10))
    #expect(cps[1] == (25, 10))
    #expect(cps[2] == (25, 40))
    #expect(cps[3] == (5, 40))
}

@Test func circleControlPointPositions() {
    let c = Element.ellipse(Ellipse(cx: 50, cy: 50, rx: 10, ry: 10))
    let cps = c.controlPointPositions
    #expect(cps.count == 4)
    #expect(cps[0] == (50, 40))
    #expect(cps[1] == (60, 50))
    #expect(cps[2] == (50, 60))
    #expect(cps[3] == (40, 50))
}

@Test func ellipseControlPointPositions() {
    let e = Element.ellipse(Ellipse(cx: 50, cy: 50, rx: 20, ry: 10))
    let cps = e.controlPointPositions
    #expect(cps.count == 4)
    #expect(cps[0] == (50, 40))
    #expect(cps[1] == (70, 50))
    #expect(cps[2] == (50, 60))
    #expect(cps[3] == (30, 50))
}

// MARK: - Move control points tests

@Test func moveLineBothCPs() {
    let line = Element.line(Line(x1: 10, y1: 20, x2: 30, y2: 40))
    let moved = line.moveControlPoints(.all, dx: 5, dy: -3)
    if case .line(let v) = moved {
        #expect(v.x1 == 15); #expect(v.y1 == 17)
        #expect(v.x2 == 35); #expect(v.y2 == 37)
    } else { Issue.record("Expected line") }
}

@Test func moveLineOneCP() {
    let line = Element.line(Line(x1: 0, y1: 0, x2: 10, y2: 10))
    let moved = line.moveControlPoints(.partial(SortedCps([1])), dx: 5, dy: 5)
    if case .line(let v) = moved {
        #expect(v.x1 == 0); #expect(v.y1 == 0)
        #expect(v.x2 == 15); #expect(v.y2 == 15)
    } else { Issue.record("Expected line") }
}

@Test func moveRectAllCPs() {
    let rect = Element.rect(Rect(x: 10, y: 20, width: 30, height: 40))
    let moved = rect.moveControlPoints(.all, dx: 5, dy: -5)
    if case .rect(let v) = moved {
        #expect(v.x == 15); #expect(v.y == 15)
        #expect(v.width == 30); #expect(v.height == 40)
    } else { Issue.record("Expected rect") }
}

@Test func moveRectOneCorner() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let moved = rect.moveControlPoints(.partial(SortedCps([2])), dx: 5, dy: 5)
    if case .polygon(let v) = moved {
        #expect(v.points.count == 4)
        #expect(v.points[0] == (0, 0))
        #expect(v.points[1] == (10, 0))
        #expect(v.points[2] == (15, 15))
        #expect(v.points[3] == (0, 10))
    } else { Issue.record("Expected polygon") }
}

@Test func moveCircleAllCPs() {
    let circle = Element.ellipse(Ellipse(cx: 50, cy: 50, rx: 10, ry: 10))
    let moved = circle.moveControlPoints(.all, dx: 10, dy: -10)
    if case .ellipse(let v) = moved {
        #expect(v.cx == 60); #expect(v.cy == 40); #expect(v.rx == 10)
    } else { Issue.record("Expected a round ellipse") }
}

@Test func moveEllipseAllCPs() {
    let ellipse = Element.ellipse(Ellipse(cx: 50, cy: 50, rx: 20, ry: 10))
    let moved = ellipse.moveControlPoints(.all, dx: -5, dy: 5)
    if case .ellipse(let v) = moved {
        #expect(v.cx == 45); #expect(v.cy == 55)
        #expect(v.rx == 20); #expect(v.ry == 10)
    } else { Issue.record("Expected ellipse") }
}

// MARK: - Move selection tests

@Test func moveSelectedLine() {
    let line = Element.line(Line(x1: 10, y1: 20, x2: 30, y2: 40))
    let layer = Layer(children: [line])
    let doc = Document(layers: [layer],
                          selection: [ElementSelection.all([0, 0])])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.moveSelection(dx: 5, dy: -3)
    if case .line(let v) = ctrl.document.layers[0].children[0] {
        #expect(v.x1 == 15); #expect(v.y1 == 17)
        #expect(v.x2 == 35); #expect(v.y2 == 37)
    } else { Issue.record("Expected line") }
}

/// A corner drag is a MULTI-SAMPLE gesture: the first sample promotes the
/// rounded Rect to a Polygon (ratified answer (3) flattens the rounding into
/// arc runs) and the second lands on the Polygon. Without the remap in
/// `moveSelection` the second sample would drag one arc point and shred the
/// corner. Twin of Rust's `rounded_rect_corner_drag_survives_a_second_sample`.
@Test func roundedRectCornerDragSurvivesASecondSample() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 100, height: 60, rx: 20, ry: 10))
    let doc = Document(layers: [Layer(children: [rect])],
                       selection: [ElementSelection(path: [0, 0], kind: .partial(SortedCps([1])))])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.moveSelection(dx: 10, dy: 0)
    ctrl.moveSelection(dx: 10, dy: 0)
    guard case .polygon(let p) = ctrl.document.layers[0].children[0] else {
        Issue.record("expected Polygon"); return
    }
    let n = p.points.count / 4
    #expect(n > 1, "the rounding should have flattened into arc runs")
    let reference = roundedRectCornerRuns(0, 0, 100, 60, 20, 10)
    for (i, want) in reference[1].enumerated() {
        let got = p.points[n + i]
        #expect(abs(got.0 - want.0 - 20) < 1e-9 && abs(got.1 - want.1) < 1e-9,
                "corner-1 point \(i): want \(want) + (20,0), got \(got)")
    }
    for (i, want) in reference[0].enumerated() {
        let got = p.points[i]
        #expect(abs(got.0 - want.0) < 1e-9 && abs(got.1 - want.1) < 1e-9,
                "corner-0 point \(i) moved: want \(want), got \(got)")
    }
}

@Test func moveSelectedRect() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 20, height: 10))
    let layer = Layer(children: [rect])
    let doc = Document(layers: [layer],
                          selection: [ElementSelection.all([0, 0])])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.moveSelection(dx: 10, dy: 10)
    if case .rect(let v) = ctrl.document.layers[0].children[0] {
        #expect(v.x == 10); #expect(v.y == 10)
        #expect(v.width == 20); #expect(v.height == 10)
    } else { Issue.record("Expected rect") }
}

@Test func movePartialCPs() {
    let line = Element.line(Line(x1: 0, y1: 0, x2: 10, y2: 10))
    let layer = Layer(children: [line])
    let doc = Document(layers: [layer],
                          selection: [ElementSelection.partial([0, 0], [0])])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.moveSelection(dx: 5, dy: 5)
    if case .line(let v) = ctrl.document.layers[0].children[0] {
        #expect(v.x1 == 5); #expect(v.y1 == 5)
        #expect(v.x2 == 10); #expect(v.y2 == 10)
    } else { Issue.record("Expected line") }
}

@Test func moveMultipleElements() {
    let line = Element.line(Line(x1: 0, y1: 0, x2: 10, y2: 10))
    let rect = Element.rect(Rect(x: 20, y: 20, width: 10, height: 10))
    let layer = Layer(children: [line, rect])
    let doc = Document(layers: [layer],
                          selection: [
                              ElementSelection.all([0, 0]),
                              ElementSelection.all([0, 1]),
                          ])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.moveSelection(dx: 3, dy: 4)
    if case .line(let v) = ctrl.document.layers[0].children[0] {
        #expect(v.x1 == 3); #expect(v.y1 == 4)
        #expect(v.x2 == 13); #expect(v.y2 == 14)
    } else { Issue.record("Expected line") }
    if case .rect(let v) = ctrl.document.layers[0].children[1] {
        #expect(v.x == 23); #expect(v.y == 24)
    } else { Issue.record("Expected rect") }
}

// MARK: - Copy selection tests

@Test func copySelectionDuplicatesElement() {
    let rect = Element.rect(Rect(x: 10, y: 20, width: 30, height: 40))
    let layer = Layer(name: "L0", children: [rect])
    let baseDoc = Document(layers: [layer])
    let doc = Document(layers: baseDoc.layers,
                          selection: selAllCPs(baseDoc, [0, 0]))
    let ctrl = Controller(model: Model(document: doc))
    ctrl.copySelection(dx: 5, dy: 5)
    #expect(ctrl.document.layers[0].children.count == 2)
    if case .rect(let orig) = ctrl.document.layers[0].children[0] {
        #expect(orig.x == 10); #expect(orig.y == 20)
    } else { Issue.record("Expected rect") }
    if case .rect(let copy) = ctrl.document.layers[0].children[1] {
        #expect(copy.x == 15); #expect(copy.y == 25)
    } else { Issue.record("Expected rect") }
}

@Test func copySelectionUpdatesSelectionToCopy() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [rect])
    let baseDoc = Document(layers: [layer])
    let doc = Document(layers: baseDoc.layers,
                          selection: selAllCPs(baseDoc, [0, 0]))
    let ctrl = Controller(model: Model(document: doc))
    ctrl.copySelection(dx: 1, dy: 1)
    let paths = selPaths(ctrl.document.selection)
    #expect(paths.contains([0, 1]))
    #expect(!paths.contains([0, 0]))
}

/// §19 (RULED 2026-07-28, JYH: *"yes document order"*) — the selection a
/// DUPLICATE leaves behind is in document order, and it names the COPIES.
/// Twin of Rust `copy_selection_of_two_elements_selects_both_copies_in_document_order`.
///
/// Four rects a b c d; duplicate the NON-CONTIGUOUS pair b=[0,1] and d=[0,3]
/// with dx=6. The descending walk is load-bearing and stays (inserting after
/// [0,1] shifts [0,3]), so the document that comes out is
///
///     [0,0] a@0  [0,1] b@10  [0,2] b'@16  [0,3] c@20  [0,4] d@30  [0,5] d'@36
///
/// and the two COPIES are at [0,2] and [0,5].
///
/// **Deliberately over-specified relative to §19.** The byproduct loop appended
/// `[0,4]` then `[0,2]`, and `[0,4]` is not merely mis-ORDERED — after the later
/// insertion at [0,1] shifted everything above it, `[0,4]` names **d, the
/// SOURCE**. Sorting stale paths gives a tidy ascending list of the wrong
/// elements, so order alone would pass on a half-fix. Order AND identity are
/// pinned, by path and by geometry.
@Test func copySelectionOfTwoElementsSelectsBothCopiesInDocumentOrder() {
    let rects = (0..<4).map { i in
        Element.rect(Rect(x: Double(i) * 10.0, y: 0, width: 5, height: 5))
    }
    let layer = Layer(name: "L0", children: rects)
    let baseDoc = Document(layers: [layer])
    let doc = Document(layers: baseDoc.layers,
                       selection: selAllCPs(baseDoc, [0, 1], [0, 3]))
    let ctrl = Controller(model: Model(document: doc))
    ctrl.copySelection(dx: 6, dy: 0)

    // The document grew by exactly the two copies, in document order.
    let xs: [Double] = ctrl.document.layers[0].children.map {
        if case .rect(let r) = $0 { return r.x }
        Issue.record("expected a Rect, got \($0)")
        return .nan
    }
    #expect(xs == [0, 10, 16, 20, 30, 36])

    // ORDER: ascending, i.e. document order — NOT the descending byproduct.
    let paths = ctrl.document.selection.map(\.path)
    #expect(paths == [[0, 2], [0, 5]],
            "the duplicate must leave its selection in DOCUMENT order")

    // IDENTITY: both selected paths must name the OFFSET copies (x=16, 36),
    // never a source (x=10, 30). This is the half a sort alone cannot fix.
    let selectedXs: [Double] = paths.map { p in
        if case .rect(let r) = ctrl.document.getElement(p) { return r.x }
        Issue.record("expected a Rect at \(p)")
        return .nan
    }
    #expect(selectedXs == [16, 36],
            "the selection must name the two COPIES, not a source")
}

@Test func copySelectionClearsId() {
    // A duplicated element must not inherit the source's stable id —
    // two elements cannot share an identity. The copy is born id-less
    // (lazy); the original keeps its id.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "rect-1"))
    let layer = Layer(name: "L0", children: [rect])
    let baseDoc = Document(layers: [layer])
    let doc = Document(layers: baseDoc.layers,
                          selection: selAllCPs(baseDoc, [0, 0]))
    let ctrl = Controller(model: Model(document: doc))
    ctrl.copySelection(dx: 20, dy: 0)
    // The original keeps its id.
    #expect(ctrl.document.getElement([0, 0]).id == "rect-1")
    // The copy must NOT inherit it.
    #expect(ctrl.document.getElement([0, 1]).id == nil)
}

@Test func copySelectionClearsIdRecursivelyInGroup() {
    // Duplicating a group clears ids on the group AND its descendants,
    // so no copied element shares identity with its source.
    let inner = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "inner-1"))
    let group = Element.group(Group(children: [inner], id: "group-1"))
    let layer = Layer(name: "L0", children: [group])
    let baseDoc = Document(layers: [layer])
    let doc = Document(layers: baseDoc.layers,
                          selection: selAllCPs(baseDoc, [0, 0]))
    let ctrl = Controller(model: Model(document: doc))
    ctrl.copySelection(dx: 20, dy: 0)
    // Copy of the group at [0,1]; its child at [0,1,0].
    #expect(ctrl.document.getElement([0, 1]).id == nil)
    #expect(ctrl.document.getElement([0, 1, 0]).id == nil)
    // Originals untouched.
    #expect(ctrl.document.getElement([0, 0]).id == "group-1")
    #expect(ctrl.document.getElement([0, 0, 0]).id == "inner-1")
}

@Test func assignIdStampsIdAtPath() {
    // assignId stamps the carried id onto the element at the path; the
    // element starts id-less (lazy default). Mirrors the reference's
    // assign_id_stamps_id_at_path.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [rect])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    #expect(ctrl.document.getElement([0, 0]).id == nil)
    ctrl.assignId([0, 0], id: "elem-1")
    #expect(ctrl.document.getElement([0, 0]).id == "elem-1")
}

// MARK: - Create reference (REFERENCE_GRAPH.md Phase 1b)

@Test func createReferenceStampsTargetAndInsertsReference() {
    // Target has no id -> createReference stamps targetId onto it and
    // appends a ReferenceElem (id refId, target = the stamped id).
    // Mirrors Rust create_reference_stamps_target_and_inserts_reference.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [rect])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.createReference([0, 0], targetId: "tgt-1", refId: "ref-1")
    let doc = ctrl.document
    #expect(doc.getElement([0, 0]).id == "tgt-1")
    if case .live(.reference(let re)) = doc.getElement([0, 1]) {
        #expect(re.id == "ref-1")
        #expect(re.target.id == "tgt-1")
    } else {
        Issue.record("expected a Reference at [0,1]")
    }
}

@Test func createReferenceKeepsExistingTargetId() {
    // Target already has an id -> it is NOT re-stamped; the reference
    // targets the existing id and targetId is ignored. Mirrors Rust
    // create_reference_keeps_existing_target_id.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "existing"))
    let layer = Layer(name: "L0", children: [rect])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.createReference([0, 0], targetId: "tgt-ignored", refId: "ref-1")
    let doc = ctrl.document
    #expect(doc.getElement([0, 0]).id == "existing")
    if case .live(.reference(let re)) = doc.getElement([0, 1]) {
        #expect(re.target.id == "existing")
    } else {
        Issue.record("expected a Reference at [0,1]")
    }
}

@Test func makeInstanceCreatesOffsetSelectedReference() {
    // "Make Instance" = createReference + moveSelection(24, 24) under a
    // single snapshot. After it: a reference targeting the source's id
    // exists, is offset by (24, 24) via its transform, and is the
    // selection. Source keeps its position. One undo restores the
    // pre-Make-Instance state. This pins the op composition the
    // Object-menu handler performs. Mirrors Rust
    // make_instance_creates_offset_selected_reference.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    // The just-added element is selected at [0,0] (kind=.all).
    // Make Instance = createReference + offset-move under ONE transaction
    // (mirrors the Object-menu handler / Rust with_txn), so the whole
    // composition is a single undo step.
    model.withTxn {
        ctrl.createReference([0, 0], targetId: "tgt-1", refId: "ref-1")
        ctrl.moveSelection(dx: pasteOffset, dy: pasteOffset)
    }
    var doc = model.document
    // Source rect untouched.
    if case .rect(let r) = doc.getElement([0, 0]) {
        #expect((r.x, r.y) == (0, 0))
    } else {
        Issue.record("expected source Rect at [0,0]")
    }
    // New reference at [0,1], targeting the source, offset by (24, 24).
    if case .live(.reference(let re)) = doc.getElement([0, 1]) {
        #expect(re.target.id == "tgt-1")
        #expect(re.id == "ref-1")
        let t = re.transform
        #expect(t != nil)
        #expect((t!.e, t!.f) == (pasteOffset, pasteOffset))
    } else {
        Issue.record("expected a Reference at [0,1]")
    }
    // The reference is the selection (whole-element).
    #expect(doc.selection.count == 1)
    let es = doc.selection.first
    #expect(es?.path == [0, 1])
    #expect(es?.kind == .all)
    // Single snapshot => one undo restores the pre-Make-Instance state
    // (just the source rect, no reference).
    model.undo()
    doc = model.document
    #expect(doc.tryGetElement([0, 1]) == nil)
    #expect(doc.tryGetElement([0, 0]) != nil)
}

// MARK: - Symbols P2 — operations (SYMBOLS.md §7)

@Test func makeSymbolPromotesAndLeavesInstance() {
    // An id-less element -> makeSymbol stamps masterId, moves the element into
    // doc.symbols as a master, and replaces it in place with an instance
    // (refId, target = masterId). Mirrors Rust
    // make_symbol_promotes_and_leaves_instance.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    let doc = ctrl.document
    // The master lives off-canvas in symbols, carrying masterId.
    #expect(doc.symbols.count == 1)
    #expect(doc.symbols[0].id == "m1")
    if case .rect = doc.symbols[0] {} else { Issue.record("expected a Rect master") }
    // The in-place element is now an instance targeting the master.
    if case .live(.reference(let re)) = doc.getElement([0, 0]) {
        #expect(re.id == "i1")
        #expect(re.target.id == "m1")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
}

@Test func makeSymbolKeepsExistingIdAsMasterKey() {
    // If the element already carries an id, that id is KEPT as the master key
    // and masterId is ignored (assign-on-create, like createReference).
    // Mirrors Rust make_symbol_keeps_existing_id_as_master_key.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "existing")))
    ctrl.makeSymbol([0, 0], masterId: "m1-ignored", refId: "i1")
    let doc = ctrl.document
    #expect(doc.symbols[0].id == "existing")
    if case .live(.reference(let re)) = doc.getElement([0, 0]) {
        #expect(re.target.id == "existing")
        #expect(re.id == "i1")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
}

@Test func makeSymbolInvalidPathIsNoop() {
    // Mirrors Rust make_symbol_invalid_path_is_noop.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 9], masterId: "m1", refId: "i1")
    // Symbols untouched, element unchanged.
    #expect(ctrl.document.symbols.isEmpty)
    if case .rect = ctrl.document.getElement([0, 0]) {} else {
        Issue.record("expected an unchanged Rect at [0,0]")
    }
}

// MARK: - RESOLVEDHIT: selection must see what the canvas draws
//
// A symbol instance is a ReferenceElem holding no geometry of its own
// (SYMBOLS.md §1): it re-resolves its master every paint. Paint had a
// resolver; hit-testing did not, so segmentsOfElement returned [] and bounds
// returned a zero box for every instance on the canvas. The artist sees the
// shape and cannot rubber-band it.
//
// DOCUMENT-CONTEXT by necessity: the shared algorithm corpus feeds
// elementIntersectsRect one standalone element with no document behind it, so
// it cannot express "an instance whose master is elsewhere in the document" at
// all — which is why the corpus never asked and all three ports agreed.
//
// Twins of Rust's marquee_selects_a_placed_symbol_instance and friends
// (document/controller.rs).

/// A master rect at (0,0,10,10) in `symbols`, one instance of it in the layer
/// tree, and nothing selected. The instance's own geometry is empty;
/// everything it occupies on canvas comes from resolving "m1".
private func symbolInstanceCtrl() -> Controller {
    let master = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "m1"))
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [master])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.placeInstance(masterId: "m1", refId: "i1")
    // placeInstance auto-selects; clear it so the marquee is the only thing
    // that can put the instance in the selection.
    ctrl.model.setDocumentForTest(ctrl.document.replacing(selection: []))
    return ctrl
}

@Test func marqueeSelectsAPlacedSymbolInstance() {
    let ctrl = symbolInstanceCtrl()
    ctrl.selectRect(x: -1, y: -1, width: 12, height: 12)
    #expect(selPaths(ctrl.document.selection) == [[0, 0]],
            "a marquee enclosing the resolved master must select the instance")
}

@Test func lassoSelectsAPlacedSymbolInstance() {
    let ctrl = symbolInstanceCtrl()
    ctrl.selectPolygon(polygon: [(-1, -1), (12, -1), (12, 12), (-1, 12)])
    #expect(selPaths(ctrl.document.selection) == [[0, 0]],
            "a lasso enclosing the resolved master must select the instance")
}

@Test func marqueeMissesASymbolInstanceItDoesNotCover() {
    // The repair must not degrade into "a reference is always hit".
    let ctrl = symbolInstanceCtrl()
    ctrl.selectRect(x: 100, y: 100, width: 10, height: 10)
    #expect(ctrl.document.selection.isEmpty,
            "a marquee far from the resolved geometry must not select it")
}

@Test func marqueeSkipsADanglingSymbolInstance() {
    // REFERENCE_GRAPH.md §3: an unresolvable target evaluates to empty. An
    // instance of a master that is not there occupies no canvas, so there is
    // nothing for a marquee to catch.
    let ctrl = Controller(model: Model(document: Document(layers: [Layer(name: "Layer", children: [])])))
    ctrl.placeInstance(masterId: "ghost", refId: "i1")
    ctrl.model.setDocumentForTest(ctrl.document.replacing(selection: []))
    ctrl.selectRect(x: -1000, y: -1000, width: 2000, height: 2000)
    #expect(ctrl.document.selection.isEmpty,
            "a dangling instance draws nothing and so catches nothing")
}

@Test func placeInstanceAppendsAndSelects() {
    // placeInstance appends a reference to the active layer and selects it.
    // Mirrors Rust place_instance_appends_and_selects.
    let master = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, id: "m1"))
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [master])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.placeInstance(masterId: "m1", refId: "i2")
    let out = ctrl.document
    // Appended as the only layer child (index 0).
    if case .live(.reference(let re)) = out.getElement([0, 0]) {
        #expect(re.target.id == "m1")
        #expect(re.id == "i2")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
    // The new instance is the selection (auto-select via addElement).
    #expect(out.selection.count == 1)
    #expect(out.selection.first?.path == [0, 0])
}

@Test func placeConceptInstanceAppendsGeneratedAndSelects() {
    // placeConceptInstance appends a Generated element (concept id + default
    // params) to the active layer and selects it (CONCEPTS.md §6).
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.placeConceptInstance(
        conceptId: "regular_polygon", params: ["sides": 6, "radius": 50], elemId: "g1")
    let out = ctrl.document
    if case .live(.generated(let g)) = out.getElement([0, 0]) {
        #expect(g.conceptId == "regular_polygon")
        #expect(g.id == "g1")
        #expect((g.params["sides"] as? Int) == 6)
    } else {
        Issue.record("expected a Generated at [0,0]")
    }
    #expect(out.selection.count == 1)
    #expect(out.selection.first?.path == [0, 0])
}

@Test func setConceptParamUpdatesInstanceAndRegenerates() {
    // Concepts panel Slice 2: changing a param on a placed Generated instance
    // rewrites params[name]=value, so it re-generates (CONCEPTS.md §6.4).
    // Mirrors Rust set_concept_param_updates_instance_and_regenerates.
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.placeConceptInstance(
        conceptId: "regular_polygon", params: ["sides": 6, "radius": 50], elemId: "g1")
    ctrl.setConceptParam([0, 0], name: "sides", value: 8)
    if case .live(.generated(let g)) = ctrl.document.getElement([0, 0]) {
        #expect((g.params["sides"] as? Double) == 8)
        // radius is untouched
        #expect((g.params["radius"] as? Int) == 50)
    } else {
        Issue.record("expected a Generated at [0,0]")
    }
}

@Test func applyConceptOperationMergesChanges() {
    // CONCEPTS.md §9: an operation's RESOLVED changes map is merged into the
    // Generated's params (only named params change; others untouched). Mirrors
    // Rust apply_concept_operation_merges_changes.
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.placeConceptInstance(
        conceptId: "regular_polygon", params: ["sides": 6, "radius": 50], elemId: "g1")
    // add_side resolves to { sides: 7 } at production time.
    ctrl.applyConceptOperation([0, 0], changes: ["sides": 7.0])
    if case .live(.generated(let g)) = ctrl.document.getElement([0, 0]) {
        #expect((g.params["sides"] as? Double) == 7)
        #expect((g.params["radius"] as? Int) == 50)
    } else {
        Issue.record("expected a Generated at [0,0]")
    }
}

@Test func applyConceptOperationEmptyChangesIsNoop() {
    // An empty changes map mutates nothing (the no-op guard). Mirrors Rust
    // apply_concept_operation_empty_changes_is_noop.
    let doc = Document(layers: [Layer(name: "Layer", children: [])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.placeConceptInstance(
        conceptId: "regular_polygon", params: ["sides": 6, "radius": 50], elemId: "g1")
    ctrl.applyConceptOperation([0, 0], changes: [:])
    if case .live(.generated(let g)) = ctrl.document.getElement([0, 0]) {
        #expect((g.params["sides"] as? Int) == 6)
    } else {
        Issue.record("expected a Generated at [0,0]")
    }
}

@Test func promoteToConceptReplacesWithGenerated() {
    // CONCEPTS.md §10: promote replaces a raw element with a Generated instance
    // carrying the fitted params + the placement transform, while preserving the
    // original element's identity (id AND name). Mirrors Rust
    // promote_to_concept_replaces_with_generated.
    //
    // The name half is the one this battery could not make until 2026-07-27:
    // the fixture already carried `name: "my square"` and the assertions
    // stopped at `id`, so `promoteToConcept`'s hand-listed six-field rebuild
    // dropped the name and nothing said so. Rust's twin has asserted
    // `g.common.name == Some("my square")` the whole time.
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    let stroke = Stroke(color: Color(r: 0, g: 1, b: 0), width: 3.0)
    let poly = Element.polygon(Polygon(
        points: [(10, 0), (0, 10), (-10, 0), (0, -10)],
        fill: fill, stroke: stroke, name: "my square", id: "p1"))
    let doc = Document(layers: [Layer(name: "Layer", children: [poly])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.promoteToConcept(
        [0, 0], conceptId: "regular_polygon",
        params: ["sides": 4.0, "radius": 10.0],
        transform: Transform.translate(5, 7))

    guard case .live(.generated(let g)) = ctrl.document.getElement([0, 0]) else {
        Issue.record("expected a Generated at [0,0] after promote"); return
    }
    #expect(g.conceptId == "regular_polygon")
    #expect((g.params["sides"] as? Double) == 4)
    #expect((g.params["radius"] as? Double) == 10)
    // The placement transform is applied …
    #expect(g.transform == Transform.translate(5, 7))
    // … and the original identity preserved.
    #expect(g.id == "p1")
    #expect(g.name == "my square")
    // … and its paint: a promote re-describes the shape, it does not repaint
    // it (flask STATUS § 567: the fill was dropped).
    #expect(g.fill == fill && g.stroke == stroke, "the paint is kept")
}

@Test func promoteToConceptMissingPathIsNoop() {
    // A missing path is a no-op (the existing element is untouched). Mirrors Rust
    // promote_to_concept_missing_path_is_noop.
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let doc = Document(layers: [Layer(name: "Layer", children: [rect])], symbols: [])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.promoteToConcept(
        [9, 9], conceptId: "regular_polygon", params: [:], transform: .identity)
    // The rect at [0,0] is untouched; the missing path stays missing.
    if case .rect = ctrl.document.getElement([0, 0]) {} else {
        Issue.record("the rect at [0,0] should be untouched")
    }
    #expect(ctrl.document.tryGetElement([9, 9]) == nil)
}

@Test func placeInstanceDanglingMasterOk() {
    // It is fine if the master does not exist; the instance still appears
    // (renders empty until the master exists — dangling is handled).
    // Mirrors Rust place_instance_dangling_master_ok.
    let ctrl = Controller()
    ctrl.placeInstance(masterId: "ghost", refId: "i9")
    if case .live(.reference(let re)) = ctrl.document.getElement([0, 0]) {
        #expect(re.target.id == "ghost")
        #expect(re.id == "i9")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
}

@Test func detachReplacesInstanceWithIdlessCopy() {
    // makeSymbol then detach the instance -> the path holds an id-less copy of
    // the master geometry (NOT a reference); the master is untouched. Mirrors
    // Rust detach_replaces_instance_with_idless_copy.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 3, y: 4, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    ctrl.detach([0, 0])
    let doc = ctrl.document
    // No longer a reference: an independent rect copy.
    if case .rect(let r) = doc.getElement([0, 0]) {
        #expect((r.x, r.y) == (3, 4))
        #expect(r.id == nil)
    } else {
        Issue.record("expected an id-less Rect copy at [0,0]")
    }
    // The master still exists.
    #expect(doc.symbols.count == 1)
    #expect(doc.symbols[0].id == "m1")
}

@Test func detachAppliesInstanceTransformOverride() {
    // An instance with a transform offset -> the detached copy carries that
    // transform composed onto the master geometry. Mirrors Rust
    // detach_applies_instance_transform_override.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    // Move the instance (rides on the common transform).
    ctrl.selectElement([0, 0])
    ctrl.moveSelection(dx: 24, dy: 24)
    ctrl.detach([0, 0])
    let copy = ctrl.document.getElement([0, 0])
    let t = copy.transform
    #expect(t != nil)
    #expect((t!.e, t!.f) == (24, 24))
}

@Test func detachAppliesInstancePaintOverride() {
    // An instance with its own fill -> the detached copy adopts that fill.
    // Mirrors Rust detach_applies_instance_paint_override.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    // Override the instance's fill.
    let red = Fill(color: Color(r: 1, g: 0, b: 0))
    let newRef = withFill(ctrl.document.getElement([0, 0]), fill: red)
    ctrl.setDocument(ctrl.document.replaceElement([0, 0], with: newRef))
    ctrl.detach([0, 0])
    if case .rect(let r) = ctrl.document.getElement([0, 0]) {
        #expect(r.fill == red)
    } else {
        Issue.record("expected a Rect copy at [0,0]")
    }
}

@Test func detachNonReferenceIsNoop() {
    // A plain element (not a reference) -> detach is a no-op. Mirrors Rust
    // detach_non_reference_is_noop.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.detach([0, 0])
    if case .rect = ctrl.document.getElement([0, 0]) {} else {
        Issue.record("expected an unchanged Rect at [0,0]")
    }
}

@Test func detachUnresolvableTargetIsNoop() {
    // An instance whose target is missing -> detach leaves it as-is. Mirrors
    // Rust detach_unresolvable_target_is_noop.
    let ctrl = Controller()
    ctrl.placeInstance(masterId: "ghost", refId: "i1")
    ctrl.detach([0, 0])
    // Still a reference.
    if case .live(.reference(let re)) = ctrl.document.getElement([0, 0]) {
        #expect(re.target.id == "ghost")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
}

// MARK: - Symbols P4 — the instance `transform` field (SYMBOLS.md §4 / Fork F2)

@Test func setInstanceTransformSetsTheField() {
    // setInstanceTransform writes the given Transform into the instance's
    // `instanceTransform` field, leaving `transform` (the render CTM)
    // untouched — the two are independent. Mirrors Rust
    // set_instance_transform_sets_the_field.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    // Precondition: a fresh instance has no instance transform.
    if case .live(.reference(let re)) = ctrl.document.getElement([0, 0]) {
        #expect(re.instanceTransform == nil)
    } else {
        Issue.record("expected a Reference at [0,0]")
    }

    ctrl.setInstanceTransform([0, 0], transform: Transform.scale(2, 2))
    if case .live(.reference(let re)) = ctrl.document.getElement([0, 0]) {
        let t = re.instanceTransform
        #expect(t != nil)
        #expect((t!.a, t!.d) == (2, 2))
        #expect((t!.b, t!.c, t!.e, t!.f) == (0, 0, 0, 0))
        // The render CTM (`transform`) is left alone (still nil for a fresh
        // instance).
        #expect(re.transform == nil,
            "setInstanceTransform must not touch the render CTM")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
}

@Test func setInstanceTransformNonReferenceIsNoop() {
    // The element at `path` is a plain rect, not a reference -> no-op (no
    // crash, the rect is unchanged). Mirrors Rust
    // set_instance_transform_non_reference_is_noop.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.setInstanceTransform([0, 0], transform: Transform.scale(2, 2))
    if case .rect = ctrl.document.getElement([0, 0]) {} else {
        Issue.record("expected an unchanged Rect at [0,0]")
    }
}

@Test func detachComposesInstanceTransformField() {
    // An instance carrying BOTH a render CTM (a translate, on `transform`) AND
    // a non-nil instance `transform` field (a scale, on `instanceTransform`)
    // -> the detached copy composes both, in render order
    // (CTM ∘ instanceTransform), so detach drops neither. Mirrors Rust
    // detach_composes_instance_transform_field.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    // Render CTM = translate(24, 24).
    ctrl.selectElement([0, 0])
    ctrl.moveSelection(dx: 24, dy: 24)
    // Instance transform = scale(2, 2).
    ctrl.setInstanceTransform([0, 0], transform: Transform.scale(2, 2))
    ctrl.detach([0, 0])

    let copy = ctrl.document.getElement([0, 0])
    let t = copy.transform
    #expect(t != nil)
    // Expected = translate(24,24) ∘ scale(2,2) (the master copy has no own
    // transform, so the composition is exactly CTM * instance).
    let expected = Transform.translate(24, 24).multiply(Transform.scale(2, 2))
    #expect(abs(t!.a - expected.a) < 1e-9)
    #expect(abs(t!.b - expected.b) < 1e-9)
    #expect(abs(t!.c - expected.c) < 1e-9)
    #expect(abs(t!.d - expected.d) < 1e-9)
    #expect(abs(t!.e - expected.e) < 1e-9)
    #expect(abs(t!.f - expected.f) < 1e-9)
    // Concretely: scale 2, then translate 24.
    #expect((t!.a, t!.d) == (2, 2))
    #expect((t!.e, t!.f) == (24, 24))
}

@Test func redefineSwapsMasterAndMakesInstance() {
    // makeSymbol a rect (m1), add a separate circle, then redefine m1 from the
    // circle -> doc.symbols[m1] becomes the circle, and the circle's path
    // holds a new instance (refId) targeting m1. Mirrors Rust
    // redefine_swaps_master_and_makes_instance.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    // Add a circle at [0,1].
    ctrl.addElement(Element.ellipse(Ellipse(cx: 50, cy: 50, rx: 20, ry: 20,
                                          fill: Fill(color: Color(r: 0, g: 0, b: 0)))))
    ctrl.redefine(masterId: "m1", [0, 1], refId: "i2")
    let doc = ctrl.document
    // The master is now the circle, keyed by m1.
    #expect(doc.symbols.count == 1)
    if case .ellipse = doc.symbols[0] {} else { Issue.record("expected a Circle master") }
    #expect(doc.symbols[0].id == "m1")
    // The selection's path is now an instance of m1.
    if case .live(.reference(let re)) = doc.getElement([0, 1]) {
        #expect(re.target.id == "m1")
        #expect(re.id == "i2")
    } else {
        Issue.record("expected a Reference at [0,1]")
    }
    // The original instance still targets m1 (now resolves to the circle).
    if case .live(.reference(let re0)) = doc.getElement([0, 0]) {
        #expect(re0.target.id == "m1")
        #expect(re0.id == "i1")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
}

@Test func redefineUnknownMasterIsNoop() {
    // Mirrors Rust redefine_unknown_master_is_noop.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.redefine(masterId: "nope", [0, 0], refId: "i1")
    // No symbols created, element unchanged.
    #expect(ctrl.document.symbols.isEmpty)
    if case .rect = ctrl.document.getElement([0, 0]) {} else {
        Issue.record("expected an unchanged Rect at [0,0]")
    }
}

@Test func deleteSymbolRemovesMaster() {
    // makeSymbol a rect (m1), then deleteSymbol m1 -> doc.symbols is empty.
    // Mirrors Rust delete_symbol_removes_master.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    #expect(ctrl.document.symbols.count == 1)
    ctrl.deleteSymbol(masterId: "m1")
    #expect(ctrl.document.symbols.isEmpty)
}

@Test func deleteSymbolUnknownIdNoop() {
    // Deleting an id that is not a master leaves doc.symbols untouched.
    // Mirrors Rust delete_symbol_unknown_id_noop.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    ctrl.deleteSymbol(masterId: "ghost")
    #expect(ctrl.document.symbols.count == 1)
    #expect(ctrl.document.symbols[0].id == "m1")
}

@Test func deleteSymbolLeavesInstancesDangling() {
    // The instances are NOT removed; they stay in the layer, still targeting
    // the now-absent master id (dangling -> resolves to empty). Mirrors Rust
    // delete_symbol_leaves_instances_dangling.
    let model = Model(document: Document(layers: [Layer(name: "Layer 1", children: [])]))
    let ctrl = Controller(model: model)
    ctrl.addElement(Element.rect(Rect(x: 0, y: 0, width: 10, height: 10)))
    ctrl.makeSymbol([0, 0], masterId: "m1", refId: "i1")
    ctrl.deleteSymbol(masterId: "m1")
    let doc = ctrl.document
    #expect(doc.symbols.isEmpty)
    // The instance is still present, still targeting the absent master.
    if case .live(.reference(let re)) = doc.getElement([0, 0]) {
        #expect(re.target.id == "m1")
        #expect(re.id == "i1")
    } else {
        Issue.record("expected a Reference at [0,0]")
    }
}

// MARK: - Delete selection with nested groups

@Test func deleteSelectionSimple() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let circle = Element.ellipse(Ellipse(cx: 50, cy: 50, rx: 5, ry: 5))
    let layer = Layer(name: "L0", children: [rect, circle])
    let doc = Document(layers: [layer],
                          selection: sel([0, 0]))
    let doc2 = doc.deleteSelection()
    #expect(doc2.layers[0].children.count == 1)
    if case .ellipse = doc2.layers[0].children[0] { } else { Issue.record("Expected a round ellipse") }
    #expect(doc2.selection.isEmpty)
}

@Test func deleteSelectionInGroup() {
    let line1 = Element.line(Line(x1: 0, y1: 0, x2: 1, y2: 1))
    let line2 = Element.line(Line(x1: 2, y1: 2, x2: 3, y2: 3))
    let group = Element.group(Group(children: [line1, line2]))
    let layer = Layer(name: "L0", children: [group])
    let doc = Document(layers: [layer],
                          selection: sel([0, 0, 0]))
    let doc2 = doc.deleteSelection()
    if case .group(let g) = doc2.layers[0].children[0] {
        #expect(g.children.count == 1)
        #expect(g.children[0] == line2)
    } else { Issue.record("Expected group") }
}

@Test func deleteSelectionNestedGroup() {
    let line = Element.line(Line(x1: 0, y1: 0, x2: 1, y2: 1))
    let rect = Element.rect(Rect(x: 0, y: 0, width: 5, height: 5))
    let inner = Element.group(Group(children: [line, rect]))
    let outer = Element.group(Group(children: [inner]))
    let layer = Layer(name: "L0", children: [outer])
    let doc = Document(layers: [layer],
                          selection: sel([0, 0, 0, 1]))
    let doc2 = doc.deleteSelection()
    if case .group(let og) = doc2.layers[0].children[0],
       case .group(let ig) = og.children[0] {
        #expect(ig.children.count == 1)
        #expect(ig.children[0] == line)
    } else { Issue.record("Expected nested groups") }
}

@Test func deleteMultipleFromSameGroup() {
    let l1 = Element.line(Line(x1: 0, y1: 0, x2: 1, y2: 1))
    let l2 = Element.line(Line(x1: 2, y1: 2, x2: 3, y2: 3))
    let l3 = Element.line(Line(x1: 4, y1: 4, x2: 5, y2: 5))
    let group = Element.group(Group(children: [l1, l2, l3]))
    let layer = Layer(name: "L0", children: [group])
    let doc = Document(layers: [layer],
                          selection: sel([0, 0, 0], [0, 0, 2]))
    let doc2 = doc.deleteSelection()
    if case .group(let g) = doc2.layers[0].children[0] {
        #expect(g.children.count == 1)
        #expect(g.children[0] == l2)
    } else { Issue.record("Expected group") }
}

// MARK: - Fill/Stroke controller tests

@Test func setSelectionFillUpdatesRect() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [rect])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectElement([0, 0])
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    ctrl.setSelectionFill(fill)
    if case .rect(let r) = ctrl.document.getElement([0, 0]) {
        #expect(r.fill == fill)
    } else {
        Issue.record("Expected Rect element")
    }
}

@Test func setSelectionStrokeUpdatesLine() {
    let line = Element.line(Line(x1: 0, y1: 0, x2: 10, y2: 10))
    let layer = Layer(name: "L0", children: [line])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    ctrl.selectElement([0, 0])
    let stroke = Stroke(color: Color(r: 0, g: 1, b: 0), width: 3.0)
    ctrl.setSelectionStroke(stroke)
    if case .line(let l) = ctrl.document.getElement([0, 0]) {
        #expect(l.stroke == stroke)
    } else {
        Issue.record("Expected Line element")
    }
}

@Test func setSelectionFillNoSelectionIsNoop() {
    let rect = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [rect])
    let ctrl = Controller(model: Model(document: Document(layers: [layer])))
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    ctrl.setSelectionFill(fill)
    if case .rect(let r) = ctrl.document.getElement([0, 0]) {
        #expect(r.fill == nil)
    } else {
        Issue.record("Expected Rect element")
    }
}

@Test func fillSummaryNoSelection() {
    let ctrl = Controller()
    let summary = selectionFillSummary(ctrl.document)
    #expect(summary == .noSelection)
}

@Test func fillSummaryUniform() {
    let fill = Fill(color: Color(r: 1, g: 0, b: 0))
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: fill))
    let r2 = Element.rect(Rect(x: 20, y: 20, width: 10, height: 10, fill: fill))
    let layer = Layer(name: "L0", children: [r1, r2])
    let doc = Document(layers: [layer], selection: [
        ElementSelection.all([0, 0]),
        ElementSelection.all([0, 1]),
    ])
    let summary = selectionFillSummary(doc)
    #expect(summary == .uniform(fill))
}

@Test func fillSummaryMixed() {
    let fill1 = Fill(color: Color(r: 1, g: 0, b: 0))
    let fill2 = Fill(color: Color(r: 0, g: 1, b: 0))
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10, fill: fill1))
    let r2 = Element.rect(Rect(x: 20, y: 20, width: 10, height: 10, fill: fill2))
    let layer = Layer(name: "L0", children: [r1, r2])
    let doc = Document(layers: [layer], selection: [
        ElementSelection.all([0, 0]),
        ElementSelection.all([0, 1]),
    ])
    let summary = selectionFillSummary(doc)
    #expect(summary == .mixed)
}

@Test func strokeSummaryNoSelection() {
    let ctrl = Controller()
    let summary = selectionStrokeSummary(ctrl.document)
    #expect(summary == .noSelection)
}

@Test func strokeSummaryUniform() {
    let stroke = Stroke(color: Color(r: 0, g: 0, b: 0), width: 2.0)
    let l1 = Element.line(Line(x1: 0, y1: 0, x2: 10, y2: 10, stroke: stroke))
    let l2 = Element.line(Line(x1: 20, y1: 20, x2: 30, y2: 30, stroke: stroke))
    let layer = Layer(name: "L0", children: [l1, l2])
    let doc = Document(layers: [layer], selection: [
        ElementSelection.all([0, 0]),
        ElementSelection.all([0, 1]),
    ])
    let summary = selectionStrokeSummary(doc)
    #expect(summary == .uniform(stroke))
}

// MARK: - Opacity mask lifecycle (Phase 3b)

private func setupTwoRectSelection() -> Controller {
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let r2 = Element.rect(Rect(x: 20, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r1, r2])
    let doc = Document(layers: [layer], selection: [
        ElementSelection.all([0, 0]),
        ElementSelection.all([0, 1]),
    ])
    return Controller(model: Model(document: doc))
}

@Test func selectionHasMaskFalseForEmpty() {
    let ctrl = Controller()
    #expect(selectionHasMask(ctrl.document) == false)
}

@Test func selectionHasMaskFalseForUnmasked() {
    let ctrl = setupTwoRectSelection()
    #expect(selectionHasMask(ctrl.document) == false)
}

@Test func makeMaskCreatesMaskOnEverySelected() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    #expect(selectionHasMask(ctrl.document) == true)
    for es in ctrl.document.selection {
        let m = ctrl.document.getElement(es.path).mask
        #expect(m != nil)
        #expect(m?.clip == true)
        #expect(m?.invert == false)
        #expect(m?.disabled == false)
        #expect(m?.linked == true)
    }
}

@Test func makeMaskHonorsClipInvertArgs() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: false, invert: true)
    guard let first = ctrl.document.selection.first else {
        Issue.record("expected a selection"); return
    }
    let m = ctrl.document.getElement(first.path).mask
    #expect(m?.clip == false)
    #expect(m?.invert == true)
}

@Test func makeMaskIsIdempotent() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    ctrl.setMaskInvertOnSelection(true)
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    for es in ctrl.document.selection {
        let m = ctrl.document.getElement(es.path).mask
        #expect(m?.invert == true, "second make should not overwrite")
    }
}

@Test func releaseMaskClears() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    ctrl.releaseMaskOnSelection()
    #expect(selectionHasMask(ctrl.document) == false)
}

@Test func setMaskClipAndInvertPropagate() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    ctrl.setMaskClipOnSelection(false)
    ctrl.setMaskInvertOnSelection(true)
    for es in ctrl.document.selection {
        let m = ctrl.document.getElement(es.path).mask
        #expect(m?.clip == false)
        #expect(m?.invert == true)
    }
}

@Test func toggleMaskDisabledFlips() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    ctrl.toggleMaskDisabledOnSelection()
    for es in ctrl.document.selection {
        #expect(ctrl.document.getElement(es.path).mask?.disabled == true)
    }
    ctrl.toggleMaskDisabledOnSelection()
    for es in ctrl.document.selection {
        #expect(ctrl.document.getElement(es.path).mask?.disabled == false)
    }
}

@Test func toggleMaskLinkedFlipsAndCapturesTransform() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    ctrl.toggleMaskLinkedOnSelection()
    for es in ctrl.document.selection {
        let m = ctrl.document.getElement(es.path).mask
        #expect(m?.linked == false)
        #expect(m?.unlinkTransform == nil)  // Rects have no transform
    }
    ctrl.toggleMaskLinkedOnSelection()
    for es in ctrl.document.selection {
        let m = ctrl.document.getElement(es.path).mask
        #expect(m?.linked == true)
        #expect(m?.unlinkTransform == nil)
    }
}

@Test func firstMaskReturnsNilWhenFirstUnmasked() {
    let ctrl = setupTwoRectSelection()
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    var doc = ctrl.document
    let firstPath = doc.selection.first!.path
    let elem = doc.getElement(firstPath)
    doc = doc.replaceElement(firstPath, with: withMask(elem, mask: nil))
    ctrl.model.setDocumentForTest(doc)
    #expect(firstMask(ctrl.document) == nil)
    #expect(selectionHasMask(ctrl.document) == false)
}

// ── Mask editor routing (OPACITY.md §Preview interactions) ──

@Test func addElementMaskModeRoutesIntoMaskSubtree() {
    // Build a model with one rect masked, flip into mask-mode,
    // and add a second element. It should land inside the mask
    // subtree, not on the layer.
    let r1 = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let layer = Layer(name: "L0", children: [r1])
    let doc = Document(layers: [layer], selection: [ElementSelection.all([0, 0])])
    let ctrl = Controller(model: Model(document: doc))
    ctrl.makeMaskOnSelection(clip: true, invert: false)
    let maskPath = [0, 0]
    let layerCountBefore = ctrl.document.layers[0].children.count
    ctrl.model.editingTarget = .mask(maskPath)

    ctrl.addElement(Element.rect(Rect(x: 100, y: 100, width: 5, height: 5)))

    // Layer child count unchanged.
    #expect(ctrl.document.layers[0].children.count == layerCountBefore)
    // Mask subtree now has exactly one child: the rect we added.
    let elem = ctrl.document.getElement(maskPath)
    #expect(elem.mask != nil)
    guard case .group(let g) = elem.mask!.subtreeElement else {
        Issue.record("expected mask subtree to be a Group")
        return
    }
    #expect(g.children.count == 1)
    guard case .rect = g.children[0] else {
        Issue.record("expected added child to be a rect")
        return
    }
}

@Test func addElementMaskModeFallsBackWhenNoMask() {
    // editingTarget says .mask(path) but the element at path
    // has no mask — falls back to layer-append so the user's
    // stroke isn't lost.
    let ctrl = setupTwoRectSelection()
    let layerCountBefore = ctrl.document.layers[0].children.count
    ctrl.model.editingTarget = .mask([0, 0])
    ctrl.addElement(Element.rect(Rect(x: 100, y: 100, width: 5, height: 5)))
    #expect(ctrl.document.layers[0].children.count == layerCountBefore + 1)
}

@Test func addElementContentModeIgnoresEditingTarget() {
    // Sanity check that content-mode (the default) appends to
    // the layer as before.
    let ctrl = setupTwoRectSelection()
    let layerCountBefore = ctrl.document.layers[0].children.count
    ctrl.addElement(Element.rect(Rect(x: 100, y: 100, width: 5, height: 5)))
    #expect(ctrl.document.layers[0].children.count == layerCountBefore + 1)
}

// MARK: - A Boolean of shapes that wear different transforms

/// Twin of Rust's `a_survivor_whose_matrix_has_no_inverse_keeps_its_place`.
/// A square drawn 1e8 wide and scaled down to 10 by a matrix too small to
/// invert: the survivor drops the matrix and keeps the points where they are
/// seen. The shared cases (`actions/boolean.json`) cannot say this: their text
/// rounds a matrix to six decimals.
@Test func aSurvivorWhoseMatrixHasNoInverseKeepsItsPlace() {
    let tiny = Transform(a: 1e-7, b: 0, c: 0, d: 1e-7, e: 5, f: 0)
    #expect(tiny.inverse() == nil)
    let cutter = Element.rect(Rect(x: 0, y: 0, width: 10, height: 10))
    let survivor = Element.rect(Rect(x: 0, y: 0, width: 1e8, height: 1e8, transform: tiny))
    let doc = Document(layers: [Layer(name: "L0", children: [cutter, survivor])],
                       selection: [.all([0, 0]), .all([0, 1])])
    let ctrl = Controller(model: Model(document: doc))

    ctrl.applyDestructiveBoolean("subtract_back")

    let child = ctrl.document.layers[0].children[0]
    #expect(child.transform == nil)
    let b = child.bounds
    #expect(abs(b.x - 10) < 1e-6 && abs(b.y) < 1e-6 && abs(b.width - 5) < 1e-6 && abs(b.height - 10) < 1e-6, "\(b)")
}

// MARK: - PROFILESURVIVOR: a cut must not strip the survivor's stroke profile

/// Twin of Rust's `a_subtract_survivor_keeps_its_stroke_profile`.
/// EDIT_SEMANTICS_FREEZE.md §3.5 ("Boolean flatten, single-ring arm") rules the
/// demotion of a profiled survivor to `Polygon` a VIOLATION of §3.1, not an
/// amendment: per T1's representation term the 1 -> 1 arms emit the survivor's
/// own kind, or Path as the superset, never a lossy demotion.
@Test func aSubtractSurvivorKeepsItsStrokeProfile() {
    let survivor = Element.path(Path(
        d: [.moveTo(0, 0), .lineTo(10, 0), .lineTo(10, 10), .lineTo(0, 10), .closePath],
        fill: Fill(color: .black),
        stroke: Stroke(color: .black, width: 2.0),
        widthPoints: [StrokeWidthPoint(t: 0.5, widthLeft: 3.5, widthRight: 3.5)],
        strokeBrush: "b1",
        id: "survivor",
        fillRule: .nonzero))
    let cutter = Element.rect(Rect(x: 5, y: 0, width: 10, height: 10))
    let doc = Document(layers: [Layer(name: "L0", children: [survivor, cutter])],
                       selection: [.all([0, 0]), .all([0, 1])])
    let ctrl = Controller(model: Model(document: doc))

    ctrl.applyDestructiveBoolean("subtract_front")

    let out = ctrl.document.layers[0].children[0]
    guard case .path(let p) = out else {
        Issue.record("a survivor carrying a stroke profile must emit Path (the superset), never a lossy demotion")
        return
    }
    // One at each end of what is left of the old line, and all as wide as it
    // was there: 7 pt everywhere.
    #expect(p.widthPoints.first?.t == 0 && p.widthPoints.last?.t == 1, "\(p.widthPoints)")
    #expect(p.widthPoints.allSatisfy { $0.widthLeft == 3.5 && $0.widthRight == 3.5 },
            "the survivor's variable-width profile must survive the cut: \(p.widthPoints)")
    #expect(p.strokeBrush == "b1", "the survivor's brush must survive the cut")
}

/// Row 569: dragging N selected shapes must be O(N), not O(N²) from rebuilding
/// the layer/group children array on every element. Counted via
/// `Layer.childrenWriteCounter`, not wall-clock time.
@Test func movingManySelectedShapesIsLinear() {
    func makeRect(_ i: Int) -> Element {
        .rect(Rect(x: Double(i % 50) * 10.0, y: Double(i / 50) * 10.0, width: 6, height: 6))
    }

    func runLayer(_ n: Int) -> (calls: Int, elements: Int) {
        let children = (0..<n).map(makeRect)
        let selection = (0..<n).map { ElementSelection.all([0, $0]) }
        let doc = Document(layers: [Layer(name: "L0", children: children)], selection: selection)
        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        let counter = Layer.ChildrenWriteCounter()
        Layer.$childrenWriteCounter.withValue(counter) {
            _ = opApply(model, ctrl, ["op": "move_selection", "dx": 10.0, "dy": 5.0])
        }
        for i in 0..<n {
            guard case .rect(let r) = model.document.getElement([0, i]) else {
                Issue.record("expected rect at [0, \(i)]"); break
            }
            #expect(r.x == Double(i % 50) * 10.0 + 10.0)
            #expect(r.y == Double(i / 50) * 10.0 + 5.0)
        }
        return (counter.calls, counter.elements)
    }

    let small = runLayer(200)
    let large = runLayer(400)
    #expect(small.calls <= 2,
            "expected O(1) container writes for 200 shapes, got \(small.calls) calls (\(small.elements) elements)")
    #expect(large.calls == small.calls,
            "container write calls grew from \(small.calls) (n=200) to \(large.calls) (n=400)")
    #expect(large.elements <= 2 * 400,
            "expected O(N) copied child slots for 400 shapes, got \(large.elements)")

    func runGroup(_ n: Int) -> (calls: Int, elements: Int) {
        let group = Element.group(Group(children: (0..<n).map(makeRect)))
        let selection = (0..<n).map { ElementSelection.all([0, 0, $0]) }
        let doc = Document(layers: [Layer(name: "L0", children: [group])], selection: selection)
        let model = Model(document: doc)
        let ctrl = Controller(model: model)
        let counter = Layer.ChildrenWriteCounter()
        Layer.$childrenWriteCounter.withValue(counter) {
            ctrl.moveSelection(dx: 7.0, dy: -3.0)
        }
        for i in 0..<n {
            guard case .rect(let r) = model.document.getElement([0, 0, i]) else {
                Issue.record("expected rect at [0, 0, \(i)]"); break
            }
            #expect(r.x == Double(i % 50) * 10.0 + 7.0)
            #expect(r.y == Double(i / 50) * 10.0 - 3.0)
        }
        return (counter.calls, counter.elements)
    }

    let gSmall = runGroup(200)
    let gLarge = runGroup(400)
    #expect(gLarge.calls == gSmall.calls,
            "group write calls grew from \(gSmall.calls) (n=200) to \(gLarge.calls) (n=400)")
    #expect(gLarge.elements <= 2 * 400 + 4,
            "expected O(N) copied child slots in group for 400 shapes, got \(gLarge.elements)")
}

/// Row 856: marquee and lasso apply the same hidden/locked rule to
/// `TransformedElem` wrappers (around a shape or a group) as to plain `Group`s.
@Test func marqueeAndLassoSkipHiddenAndLockedInTransformedWrapper() {
    func makeRect(x: Double, locked: Bool = false, vis: Visibility = .preview) -> Element {
        .rect(Rect(x: x, y: 5, width: 10, height: 10,
                   fill: Fill(color: Color(r: 1, g: 0, b: 0)),
                   locked: locked, visibility: vis))
    }
    let r = makeRect(x: 5)
    let hid = makeRect(x: 5, vis: .invisible)
    let lock = makeRect(x: 5, locked: true)
    let seenFar = makeRect(x: 100)
    let scale2 = Transform.scale(2, 1)
    func wrap(_ child: Element) -> Element {
        .live(.transformed(TransformedElem(child: child, matrix: scale2, scaleStrokes: false)))
    }
    func grp(_ kids: [Element]) -> Element {
        .group(Group(children: kids))
    }
    func runBoth(_ elem: Element, _ rect: (Double, Double, Double, Double)) -> ([[Int]], [[Int]]) {
        let (rx, ry, rw, rh) = rect
        let poly = [(rx, ry), (rx + rw, ry), (rx + rw, ry + rh), (rx, ry + rh)]
        let doc = Document(layers: [Layer(children: [elem])])
        let m1 = Model(document: doc)
        Controller(model: m1).selectRect(x: rx, y: ry, width: rw, height: rh, extend: false)
        let m2 = Model(document: doc)
        Controller(model: m2).selectPolygon(polygon: poly, extend: false)
        return (m1.document.selection.map(\.path), m2.document.selection.map(\.path))
    }

    let (w1, w2) = runBoth(wrap(r), (0, 0, 40, 40))
    #expect(w1 == [[0, 0]] && w2 == [[0, 0]])
    let (h1, h2) = runBoth(wrap(hid), (0, 0, 40, 40))
    #expect(h1.isEmpty && h2.isEmpty)
    let (l1, l2) = runBoth(wrap(lock), (0, 0, 40, 40))
    #expect(l1.isEmpty && l2.isEmpty)
    let (n1, n2) = runBoth(wrap(wrap(hid)), (0, 0, 80, 40))
    #expect(n1.isEmpty && n2.isEmpty)

    let wgHid = wrap(grp([hid, seenFar]))
    let wgLock = wrap(grp([lock, seenFar]))
    let (gh1, gh2) = runBoth(wgHid, (0, 0, 40, 40))
    #expect(gh1.isEmpty && gh2.isEmpty)
    let (gv1, gv2) = runBoth(wgHid, (190, 0, 40, 40))
    #expect(gv1 == [[0, 0]] && gv2 == [[0, 0]])
    let (gl1, gl2) = runBoth(wgLock, (0, 0, 40, 40))
    #expect(gl1.isEmpty && gl2.isEmpty)
    let (glv1, glv2) = runBoth(wgLock, (190, 0, 40, 40))
    #expect(glv1 == [[0, 0]] && glv2 == [[0, 0]])

    let (gw1, gw2) = runBoth(grp([wrap(hid)]), (0, 0, 40, 40))
    #expect(gw1.isEmpty && gw2.isEmpty)
    let (gwl1, gwl2) = runBoth(grp([wrap(lock)]), (0, 0, 40, 40))
    #expect(gwl1.isEmpty && gwl2.isEmpty)
    let (pg1, pg2) = runBoth(grp([hid, seenFar]), (0, 0, 18, 40))
    #expect(pg1.isEmpty && pg2.isEmpty)
    let (pgl1, pgl2) = runBoth(grp([lock, seenFar]), (0, 0, 18, 40))
    #expect(pgl1.isEmpty && pgl2.isEmpty)
}

@Test func staleSelectionAndSelectedLayerCrashGuards() {
    let r0 = Element.rect(Rect(x: 0, y: 0, width: 20, height: 20, id: "r0"))
    let r1 = Element.rect(Rect(x: 30, y: 0, width: 20, height: 20, id: "r1"))

    // 1. deleteSelection skips stale paths, deletes valid ones, clears selection,
    // and clamps selectedLayer when the active last layer is deleted.
    let docStale = Document(
        layers: [Layer(name: "L1", children: [r0, r1])],
        selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 5])]
    )
    let afterDel = docStale.deleteSelection()
    #expect(afterDel.layers[0].children.count == 1)
    #expect(afterDel.layers[0].children[0].id == "r1")
    #expect(afterDel.selection.isEmpty)

    let docLastLayer = Document(
        layers: [Layer(name: "L1", children: [r0]), Layer(name: "L2", children: [r1])],
        selectedLayer: 1,
        selection: [ElementSelection.all([1]), ElementSelection.all([1, 0])]
    )
    let afterLayer = docLastLayer.deleteSelection()
    #expect(afterLayer.layers.count == 1)
    #expect(afterLayer.selectedLayer == 0)

    // 2. addElement clamps OOB selectedLayer and no-ops on empty layers.
    let mOob = Model(document: Document(layers: [Layer(name: "L1", children: [r0])], selectedLayer: 5))
    Controller(model: mOob).addElement(r1)
    #expect(mOob.document.selectedLayer == 0)
    #expect(mOob.document.layers[0].children.count == 2)

    let mEmpty = Model(document: Document(layers: [], selectedLayer: 0))
    Controller(model: mEmpty).addElement(r1)
    #expect(mEmpty.document.layers.isEmpty)

    // 3. Stale selection paths do not trap in selection verbs or mask/paint summaries.
    let staleOnly = Document(
        layers: [Layer(name: "L1", children: [r0])],
        selection: [ElementSelection.all([0, 5])]
    )
    #expect(firstMask(staleOnly) == nil)
    #expect(!selectionHasMask(staleOnly))
    #expect(selectionFillSummary(staleOnly) == .uniform(nil))
    #expect(selectionEffectiveStrokes(staleOnly).strokes.isEmpty)
    #expect(selectionPanelStrokes(staleOnly).strokes.isEmpty)

    let m = Model(document: Document(
        layers: [Layer(name: "L1", children: [r0])],
        selection: [ElementSelection.all([0, 0]), ElementSelection.all([0, 5])]
    ))
    let c = Controller(model: m)
    c.moveSelection(dx: 10, dy: 5)
    if case .rect(let moved) = m.document.getElement([0, 0]) {
        #expect(moved.x == 10)
    } else {
        Issue.record("expected rect at [0, 0]")
    }
    c.setSelectionFill(Fill(color: Color.rgb(r: 1, g: 0, b: 0, a: 1)))
    #expect(m.document.getElement([0, 0]).fill != nil)
    c.mapSelectionFill { _ in Fill(color: Color.rgb(r: 0, g: 1, b: 0, a: 1)) }
    #expect(m.document.getElement([0, 0]).fill != nil)
    c.setSelectionStroke(Stroke(color: Color.rgb(r: 0, g: 0, b: 1, a: 1), width: 2))
    #expect(m.document.getElement([0, 0]).stroke != nil)
    c.makeMaskOnSelection(clip: true, invert: false)
    #expect(m.document.getElement([0, 0]).mask != nil)
    c.toggleMaskDisabledOnSelection()
    #expect(m.document.getElement([0, 0]).mask?.disabled == true)
    c.toggleMaskLinkedOnSelection()
    #expect(m.document.getElement([0, 0]).mask?.linked == false)
    c.releaseMaskOnSelection()
    #expect(m.document.getElement([0, 0]).mask == nil)
    c.copySelection(dx: 5, dy: 5)
    #expect(m.document.layers[0].children.count == 2)
}

@Test func addElementWithStaleMaskTargetDoesNotTrap() {
    let r0 = Element.rect(Rect(x: 0, y: 0, width: 20, height: 20, id: "r0"))
    let r1 = Element.rect(Rect(x: 30, y: 0, width: 20, height: 20, id: "r1"))
    let m = Model(document: Document(layers: [Layer(name: "L1", children: [r0])]))
    m.editingTarget = .mask([0, 99])
    Controller(model: m).addElement(r1)
    #expect(m.document.layers[0].children.count == 2)
    #expect(m.document.layers[0].children[1].id == "r1")
}
